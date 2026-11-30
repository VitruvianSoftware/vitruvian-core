// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import Darwin
import Foundation
import os

// The process that owns the AI voice server (the hidden `--ai-voice-serve`
// command, started by `AIVoiceRuntime.start`). It installs the runtime if
// need be, starts mlx-audio's server on a free loopback port as its child,
// loads the model a client asked for, and stops the server when it has
// gone unused for the idle time, when the app that started it is gone, or
// when it is told to (SIGTERM). One runs per data folder: it holds
// `supervisor.lock` for as long as it runs.

public final class AIVoiceSupervisor: @unchecked Sendable {
    public struct Options: Equatable, Sendable {
        public var folder: URL
        public var model: AIVoiceModel
        public var idle: TimeInterval
        /// The long-lived app or extension that started it: when that
        /// process is gone, the server stops too.
        public var owner: Int32?

        public init(folder: URL, model: AIVoiceModel, idle: TimeInterval = AIVoiceIdlePolicy.defaultIdleSeconds, owner: Int32? = nil) {
            self.folder = folder
            self.model = model
            self.idle = idle
            self.owner = owner
        }

        /// What follows `--ai-voice-serve`; nil when it does not read.
        public static func parse(_ args: [String]) -> Options? {
            guard args.count.isMultiple(of: 2) else { return nil }
            var values: [String: String] = [:]
            var i = 0
            while i < args.count {
                guard ["--folder", "--model", "--idle", "--owner"].contains(args[i]), values[args[i]] == nil else { return nil }
                values[args[i]] = args[i + 1]
                i += 2
            }
            guard let folder = values["--folder"], folder.hasPrefix("/"),
                  let modelID = values["--model"], let model = AIVoiceModel(rawValue: modelID) else { return nil }
            var options = Options(folder: URL(fileURLWithPath: folder, isDirectory: true), model: model)
            if let idle = values["--idle"] {
                guard let seconds = TimeInterval(idle), seconds > 0 else { return nil }
                options.idle = seconds
            }
            if let owner = values["--owner"] {
                guard let pid = Int32(owner), pid > 0 else { return nil }
                options.owner = pid
            }
            return options
        }
    }

    /// How long the server may take to answer after it starts.
    public static let startTimeout: TimeInterval = 180
    /// How long the first load of a model may take, its download included.
    public static let warmTimeout: TimeInterval = 45 * 60
    /// Browsers on this Mac may not call the server: no page's origin is this.
    static let allowedOrigin = "http://localhost.invalid"

    let options: Options
    let layout: AIVoiceLayout
    let installer: AIVoiceInstaller
    let runtime: AIVoiceRuntime
    let http: AIVoiceHTTP
    let policy: AIVoiceIdlePolicy
    let log: @Sendable (String) -> Void

    private let lock = NSLock()
    private var stopReason: String?
    private var warming: Task<Void, Never>?
    private var warmingModel: String?
    private var loaded: Set<String> = []

    public init(options: Options, http: AIVoiceHTTP = LoopbackHTTP(),
                log: @escaping @Sendable (String) -> Void = { AIVoiceRuntime.logger.notice("\($0, privacy: .public)") }) {
        self.options = options
        self.layout = AIVoiceLayout(root: options.folder)
        self.installer = AIVoiceInstaller(layout: layout)
        self.runtime = AIVoiceRuntime(layout: layout, http: http)
        self.http = http
        self.policy = AIVoiceIdlePolicy(idle: options.idle)
        self.log = log
    }

    /// Asks it to stop, saying why.
    public func requestStop(_ reason: String) {
        lock.withLock { if stopReason == nil { stopReason = reason } }
    }

    private var stopping: String? { lock.withLock { stopReason } }

    /// Runs until the server stops. Exit status 0, or 1 when it failed.
    public func run() async -> Int32 {
        let fm = FileManager.default
        try? fm.createDirectory(at: layout.logFolder, withIntermediateDirectories: true)
        guard let held = try? LiveLock.hold(at: layout.supervisorLock) else {
            log("AI voice: another supervisor already runs for \(layout.root.path).")
            return 0
        }
        defer { held.release() }
        try? Data(String(getpid()).utf8).write(to: layout.supervisorPIDFile, options: .atomic)
        defer { try? fm.removeItem(at: layout.supervisorPIDFile) }
        let signals = watchSignals()
        defer { signals.forEach { $0.cancel() } }

        write(.preparing, "Starting")
        if !installer.isInstalled {
            write(.preparing, "Installing the AI voice (first time only; a few minutes)")
            log("AI voice: installing into \(layout.root.path).")
            let installer = self.installer
            let finished = DoneBox()
            let install = Task { [weak self] in
                defer { finished.set() }
                try await installer.install { step in self?.write(.preparing, step) }
            }
            // A quit, or the app that asked going away, stops the install too.
            while !finished.done {
                if let owner = options.owner, !Self.isAlive(owner) { requestStop("the app that started it quit") }
                if stopping != nil { install.cancel() }
                try? await Task.sleep(for: .milliseconds(250))
            }
            do {
                try await install.value
            } catch {
                if let reason = stopping {
                    write(.notInstalled, reason)
                    return 0
                }
                log("AI voice: install failed: \(error.localizedDescription)")
                write(.failed, error.localizedDescription)
                return 1
            }
        }
        stopStaleServer()

        let port: Int
        do {
            port = try Self.freeLoopbackPort()
        } catch {
            write(.failed, "no free port for the speech server")
            return 1
        }
        let python = Process()
        python.executableURL = layout.python
        python.arguments = Self.serverArguments(port: port, logFolder: layout.logFolder)
        python.currentDirectoryURL = layout.root
        var env = ProcessInfo.processInfo.environment
        env["PYTHONUNBUFFERED"] = "1"
        env["HF_HUB_DISABLE_TELEMETRY"] = "1"
        python.environment = env
        python.standardInput = FileHandle.nullDevice
        let logHandle = SystemProcessRunner.appendHandle(layout.serverLog)
        python.standardOutput = logHandle ?? FileHandle.nullDevice
        python.standardError = logHandle ?? FileHandle.nullDevice
        let started = Date()
        do {
            try python.run()
        } catch {
            write(.failed, "the speech server did not start: \(error.localizedDescription)")
            return 1
        }
        let record = AIVoiceServerRecord(port: port, supervisorPID: getpid(), pythonPID: python.processIdentifier, started: started)
        try? AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile, options: .atomic)
        log("AI voice: speech server starting on 127.0.0.1:\(port) (pid \(python.processIdentifier)).")

        write(.preparing, "Starting the speech server")
        let healthy = await waitForServer(record.baseURL, python: python)
        var exitStatus: Int32 = 0
        if healthy {
            exitStatus = await supervise(record: record, python: python, started: started)
        } else if stopping == nil {
            write(.failed, "the speech server did not answer; see \(layout.serverLog.path)")
            exitStatus = 1
        }
        warming?.cancel()
        Self.terminate(python)
        try? fm.removeItem(at: layout.serverFile)
        if exitStatus == 0 {
            write(.idle, stopping)
            log("AI voice: speech server stopped (\(stopping ?? "done")).")
        }
        return exitStatus
    }

    /// The server's command line.
    public static func serverArguments(port: Int, logFolder: URL) -> [String] {
        ["-m", "mlx_audio.server", "--host", "127.0.0.1", "--port", String(port),
         "--allowed-origins", allowedOrigin, "--log-dir", logFolder.path]
    }

    // MARK: The loop

    private func supervise(record: AIVoiceServerRecord, python: Process, started: Date) async -> Int32 {
        while true {
            if stopping != nil { return 0 }
            if !python.isRunning {
                write(.failed, "the speech server stopped unexpectedly; see \(layout.serverLog.path)")
                return 1
            }
            if let owner = options.owner, !Self.isAlive(owner) {
                requestStop("the app that started it quit")
                return 0
            }
            let used = (try? FileManager.default.attributesOfItem(atPath: layout.activityFile.path))?[.modificationDate] as? Date
            if policy.shouldStop(lastActivity: policy.lastActivity(used: used, started: started), now: Date()) {
                requestStop("not used for \(Int(policy.idle / 60)) minutes")
                return 0
            }
            warmIfWanted(base: record.baseURL)
            try? await Task.sleep(for: .seconds(1))
        }
    }

    /// Loads the model a client asked for, once, in the background.
    private func warmIfWanted(base: URL) {
        let wanted = (try? String(contentsOf: layout.wantedModelFile, encoding: .utf8))
            .flatMap { AIVoiceModel(rawValue: $0.trimmingCharacters(in: .whitespacesAndNewlines)) } ?? options.model
        let claimed: Bool = lock.withLock {
            guard warmingModel == nil, !loaded.contains(wanted.id) else { return false }
            warmingModel = wanted.id
            return true
        }
        guard claimed else { return }
        let store = AIVoiceStore(root: layout.root.deletingLastPathComponent().appendingPathComponent("ai-voices"))
        guard let body = AIVoiceRequest.warmUp(wanted, store: store, saved: store.list()) else {
            lock.withLock {
                _ = loaded.insert(wanted.id)
                warmingModel = nil
            }
            return
        }
        let anyLoaded = lock.withLock { !loaded.isEmpty }
        write(anyLoaded ? .ready : .preparing, runtime.modelDownloaded(wanted)
            ? "Loading the voice model"
            : "Downloading the voice model (about 3.5 GB, first time only)")
        log("AI voice: loading \(wanted.id).")
        let http = self.http
        let task = Task { [weak self] in
            let began = Date()
            do {
                let request = try AIVoiceRequest.urlRequest(base: base, body: body, timeout: Self.warmTimeout)
                let (data, code) = try await http.send(request)
                guard code == 200, !data.isEmpty else {
                    throw AIVoiceError.server(String(data: data.prefix(300), encoding: .utf8) ?? "HTTP \(code)")
                }
                guard let self else { return }
                self.lock.withLock {
                    _ = self.loaded.insert(wanted.id)
                    self.warmingModel = nil
                }
                self.log(String(format: "AI voice: %@ ready after %.1f s.", wanted.id, Date().timeIntervalSince(began)))
                self.write(.ready, nil)
            } catch {
                guard let self, !Task.isCancelled else { return }
                self.log("AI voice: loading \(wanted.id) failed: \(error.localizedDescription)")
                self.write(.failed, "loading the voice model failed: \(error.localizedDescription)")
                self.requestStop("loading the model failed")
            }
        }
        lock.withLock { warming = task }
    }

    private func waitForServer(_ base: URL, python: Process) async -> Bool {
        let deadline = Date().addingTimeInterval(Self.startTimeout)
        while Date() < deadline, python.isRunning, stopping == nil {
            var request = URLRequest(url: base, timeoutInterval: 2)
            request.httpMethod = "GET"
            if let (_, code) = try? await http.send(request), code == 200 { return true }
            try? await Task.sleep(for: .milliseconds(500))
        }
        return false
    }

    // MARK: Pieces

    private func write(_ phase: AIVoiceStatus.Phase, _ detail: String?) {
        let status = AIVoiceStatus(phase: phase, detail: detail)
        try? AIVoiceRuntime.encoder.encode(status).write(to: layout.statusFile, options: .atomic)
    }

    private func watchSignals() -> [DispatchSourceSignal] {
        [SIGTERM, SIGINT, SIGHUP].map { sig in
            signal(sig, SIG_IGN)
            let source = DispatchSource.makeSignalSource(signal: sig, queue: .global())
            source.setEventHandler { [weak self] in self?.requestStop("asked to stop") }
            source.resume()
            return source
        }
    }

    /// A server left by a supervisor that was killed: stopped, if it is
    /// still a Python process.
    private func stopStaleServer() {
        guard let record = runtime.serverRecord() else { return }
        if Self.isAlive(record.pythonPID), Self.processName(record.pythonPID)?.lowercased().hasPrefix("python") == true {
            kill(record.pythonPID, SIGTERM)
        }
        try? FileManager.default.removeItem(at: layout.serverFile)
    }

    private final class DoneBox: @unchecked Sendable {
        private let lock = NSLock()
        private var _done = false
        var done: Bool { lock.withLock { _done } }
        func set() { lock.withLock { _done = true } }
    }

    static func terminate(_ process: Process) {
        guard process.isRunning else { return }
        process.terminate()
        let deadline = Date().addingTimeInterval(5)
        while process.isRunning, Date() < deadline { usleep(100_000) }
        if process.isRunning { kill(process.processIdentifier, SIGKILL) }
    }

    static func isAlive(_ pid: Int32) -> Bool {
        kill(pid, 0) == 0 || errno == EPERM
    }

    static func processName(_ pid: Int32) -> String? {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid]
        guard sysctl(&mib, 4, &info, &size, nil, 0) == 0, size > 0 else { return nil }
        return withUnsafeBytes(of: info.kp_proc.p_comm) { raw in
            String(decoding: raw.prefix(while: { $0 != 0 }), as: UTF8.self)
        }
    }

    /// A port the system has just handed out on 127.0.0.1.
    static func freeLoopbackPort() throws -> Int {
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else { throw AIVoiceError.server("no socket") }
        defer { close(fd) }
        var addr = sockaddr_in()
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_port = 0
        addr.sin_addr.s_addr = inet_addr("127.0.0.1")
        var length = socklen_t(MemoryLayout<sockaddr_in>.size)
        let bound = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, length) }
        }
        guard bound == 0 else { throw AIVoiceError.server("no free port") }
        let named = withUnsafeMutablePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { getsockname(fd, $0, &length) }
        }
        guard named == 0 else { throw AIVoiceError.server("no free port") }
        return Int(UInt16(bigEndian: addr.sin_port))
    }
}
