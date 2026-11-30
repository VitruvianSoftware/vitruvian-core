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
// need be, starts mlx-audio's server on a Unix socket as its child (through
// `AIVoiceLauncher`), loads the model a client asked for -- one at a time,
// unloading any other first -- and stops the server when it has gone unused
// for the idle time, when the app that started it is gone, when the other
// Vitruvian Speaker is chosen, when a model fails to load (saying why), or
// when it is told to (SIGTERM). One runs per data folder: it holds
// `supervisor.lock` for as long as it runs. What it decides is
// `AIVoiceSupervisorCore`; this class only does it.

// MARK: - What it decides (pure, tested)

public struct AIVoiceSupervisorCore: Equatable, Sendable {
    public enum Action: Equatable, Sendable {
        /// Unload `unload` (to keep one model in memory), then load `model`.
        case warm(AIVoiceModel, unload: [AIVoiceModel])
        /// Stop the server. `failed` keeps the reason as the status, an
        /// error, and exits 1; otherwise the status becomes idle.
        case stop(reason: String, failed: Bool)
    }

    /// What the loop sees on each tick.
    public struct Inputs: Equatable, Sendable {
        public var now: Date
        public var lastUsed: Date?
        public var pythonRunning: Bool
        /// nil when no app started it.
        public var ownerAlive: Bool?
        /// Which Vitruvian Speaker the person chose; nil when nobody has.
        public var chosen: VitruvianSpeakerProfile.Door?
        public var wanted: AIVoiceModel
        public var stopRequested: String?

        public init(now: Date, lastUsed: Date? = nil, pythonRunning: Bool = true, ownerAlive: Bool? = nil,
                    chosen: VitruvianSpeakerProfile.Door? = nil, wanted: AIVoiceModel, stopRequested: String? = nil) {
            self.now = now
            self.lastUsed = lastUsed
            self.pythonRunning = pythonRunning
            self.ownerAlive = ownerAlive
            self.chosen = chosen
            self.wanted = wanted
            self.stopRequested = stopRequested
        }
    }

    public let policy: AIVoiceIdlePolicy
    public let door: VitruvianSpeakerProfile.Door
    public let started: Date
    public private(set) var loaded: Set<AIVoiceModel> = []
    public private(set) var warming: AIVoiceModel?
    public private(set) var stopped: Action?

    public init(policy: AIVoiceIdlePolicy, door: VitruvianSpeakerProfile.Door, started: Date) {
        self.policy = policy
        self.door = door
        self.started = started
    }

    /// What to do now.
    public mutating func tick(_ inputs: Inputs) -> [Action] {
        guard stopped == nil else { return [] }
        if let reason = inputs.stopRequested { return [stop(reason, failed: false)] }
        if !inputs.pythonRunning { return [stop("the speech server stopped unexpectedly", failed: true)] }
        if inputs.ownerAlive == false { return [stop("the app that started it quit", failed: false)] }
        if let chosen = inputs.chosen, chosen != door {
            return [stop("the other Vitruvian Speaker is the one in use", failed: false)]
        }
        if policy.shouldStop(lastActivity: policy.lastActivity(used: inputs.lastUsed, started: started), now: inputs.now) {
            return [stop("not used for \(Int(policy.idle / 60)) minutes", failed: false)]
        }
        guard warming == nil, !loaded.contains(inputs.wanted) else { return [] }
        warming = inputs.wanted
        return [.warm(inputs.wanted, unload: loaded.sorted { $0.rawValue < $1.rawValue })]
    }

    /// `model` was unloaded from the server.
    public mutating func unloaded(_ model: AIVoiceModel) {
        loaded.remove(model)
    }

    /// `model` loaded: it is the one in memory.
    public mutating func warmed(_ model: AIVoiceModel) {
        if warming == model { warming = nil }
        loaded = [model]
    }

    /// `model` did not load: the server stops, and the reason stays.
    public mutating func warmFailed(_ model: AIVoiceModel, reason: String) -> Action {
        if warming == model { warming = nil }
        return stop("loading the voice model failed: \(reason)", failed: true)
    }

    /// Stops, once.
    public mutating func stop(_ reason: String, failed: Bool) -> Action {
        if let stopped { return stopped }
        let action = Action.stop(reason: reason, failed: failed)
        stopped = action
        return action
    }
}

// MARK: - Doing it

public final class AIVoiceSupervisor: @unchecked Sendable {
    public struct Options: Equatable, Sendable {
        public var folder: URL
        public var model: AIVoiceModel
        public var idle: TimeInterval
        /// The long-lived app or extension that started it: when that
        /// process is gone, the server stops too.
        public var owner: Int32?
        /// Which side's runtime this is.
        public var door: VitruvianSpeakerProfile.Door

        public init(folder: URL, model: AIVoiceModel, idle: TimeInterval = AIVoiceIdlePolicy.defaultIdleSeconds,
                    owner: Int32? = nil, door: VitruvianSpeakerProfile.Door = .app) {
            self.folder = folder
            self.model = model
            self.idle = idle
            self.owner = owner
            self.door = door
        }

        /// What follows `--ai-voice-serve`; nil when it does not read.
        public static func parse(_ args: [String]) -> Options? {
            guard args.count.isMultiple(of: 2) else { return nil }
            var values: [String: String] = [:]
            var i = 0
            while i < args.count {
                guard ["--folder", "--model", "--idle", "--owner", "--door"].contains(args[i]), values[args[i]] == nil else { return nil }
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
            if let door = values["--door"] {
                guard let side = VitruvianSpeakerProfile.Door(rawValue: door) else { return nil }
                options.door = side
            }
            return options
        }
    }

    /// How long the server may take to answer after it starts.
    public static let startTimeout: TimeInterval = 180
    /// How long the first load of a model may take, its download included.
    public static let warmTimeout: TimeInterval = 45 * 60

    let options: Options
    let layout: AIVoiceLayout
    let installer: AIVoiceInstaller
    let runtime: AIVoiceRuntime
    let http: AIVoiceHTTP
    let doorFile: DoorFile
    let log: @Sendable (String) -> Void

    private let lock = NSLock()
    private var stopReason: String?
    private var core: AIVoiceSupervisorCore
    private var warmTask: Task<Void, Never>?

    public init(options: Options, http: AIVoiceHTTP? = nil, doorFile: DoorFile = DoorFile(),
                log: @escaping @Sendable (String) -> Void = { AIVoiceRuntime.logger.notice("\($0, privacy: .public)") }) {
        self.options = options
        self.layout = AIVoiceLayout(root: options.folder)
        self.installer = AIVoiceInstaller(layout: layout)
        let http = http ?? UnixSocketHTTP(layout: layout)
        self.runtime = AIVoiceRuntime(layout: layout, door: options.door, http: http)
        self.http = http
        self.doorFile = doorFile
        self.log = log
        self.core = AIVoiceSupervisorCore(policy: AIVoiceIdlePolicy(idle: options.idle), door: options.door, started: Date())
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
            let finished = DoneBox()
            let installer = self.installer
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

        do {
            try Self.prepareSocketFolder(layout)
            try Data(AIVoiceLauncher.script.utf8).write(to: layout.launcherFile, options: .atomic)
        } catch {
            write(.failed, "could not prepare the speech server: \(error.localizedDescription)")
            return 1
        }
        let python = Process()
        python.executableURL = layout.python
        python.arguments = Self.serverArguments(layout: layout, parent: getpid())
        python.currentDirectoryURL = layout.root
        var env = ProcessInfo.processInfo.environment
        env["PYTHONUNBUFFERED"] = "1"
        env["HF_HUB_DISABLE_TELEMETRY"] = "1"
        python.environment = env
        python.standardInput = FileHandle.nullDevice
        let logHandle = SystemProcessRunner.appendHandle(layout.serverLog)
        python.standardOutput = logHandle ?? FileHandle.nullDevice
        python.standardError = logHandle ?? FileHandle.nullDevice
        do {
            try python.run()
        } catch {
            write(.failed, "the speech server did not start: \(error.localizedDescription)")
            return 1
        }
        Self.rememberChild(python.processIdentifier)
        defer { Self.rememberChild(0) }
        let record = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: python.processIdentifier, started: Date())
        try? AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile, options: .atomic)
        log("AI voice: speech server starting on \(layout.socketFolder.path) (pid \(python.processIdentifier)).")

        write(.preparing, "Starting the speech server")
        var outcome: AIVoiceSupervisorCore.Action
        if await waitForServer(python: python) {
            outcome = await supervise(python: python)
        } else {
            outcome = lock.withLock {
                stopReason.map { core.stop($0, failed: false) }
                    ?? core.stop("the speech server did not answer; see \(layout.serverLog.path)", failed: true)
            }
        }
        warmTask?.cancel()
        Self.terminate(python)
        try? fm.removeItem(at: layout.serverFile)
        guard case .stop(let reason, let failed) = outcome else { return 0 }
        log("AI voice: speech server stopped (\(reason)).")
        // A failure stays the status, with its reason, for Settings and for
        // anyone waiting on it.
        write(failed ? .failed : .idle, reason)
        return failed ? 1 : 0
    }

    /// The server's command line: the launcher, on the socket folder,
    /// watching this process.
    public static func serverArguments(layout: AIVoiceLayout, parent: Int32) -> [String] {
        ["-I", layout.launcherFile.path] + AIVoiceLauncher.arguments(socketFolder: layout.socketFolder, parent: parent)
    }

    // MARK: The loop

    private func supervise(python: Process) async -> AIVoiceSupervisorCore.Action {
        while true {
            let used = (try? FileManager.default.attributesOfItem(atPath: layout.activityFile.path))?[.modificationDate] as? Date
            let wanted = (try? String(contentsOf: layout.wantedModelFile, encoding: .utf8))
                .flatMap { AIVoiceModel(rawValue: $0.trimmingCharacters(in: .whitespacesAndNewlines)) } ?? options.model
            let inputs = AIVoiceSupervisorCore.Inputs(
                now: Date(), lastUsed: used, pythonRunning: python.isRunning,
                ownerAlive: options.owner.map(Self.isAlive), chosen: doorFile.read()?.chosen,
                wanted: wanted, stopRequested: stopping)
            let actions = lock.withLock { core.tick(inputs) }
            for action in actions {
                switch action {
                case .stop:
                    return action
                case .warm(let model, let unload):
                    startWarm(model, unloading: unload)
                }
            }
            if let failure = lock.withLock({ core.stopped }) { return failure }
            try? await Task.sleep(for: .seconds(1))
        }
    }

    /// Unloads `unload`, then loads `model`, in the background.
    private func startWarm(_ model: AIVoiceModel, unloading unload: [AIVoiceModel]) {
        write(.preparing, runtime.modelDownloaded(model)
            ? "Loading the voice model"
            : "Downloading the voice model (about 3.5 GB, first time only)")
        log("AI voice: loading \(model.id)\(unload.isEmpty ? "" : ", unloading \(unload.map(\.id).joined(separator: ", "))").")
        let http = self.http
        let task = Task { [weak self] in
            let began = Date()
            do {
                for other in unload {
                    var request = URLRequest(url: Self.modelURL(other), timeoutInterval: 30)
                    request.httpMethod = "DELETE"
                    _ = try await http.send(request)
                    self?.markUnloaded(other)
                }
                var request = URLRequest(url: Self.modelURL(model), timeoutInterval: Self.warmTimeout)
                request.httpMethod = "POST"
                let (data, code) = try await http.send(request)
                guard code == 200 else {
                    throw AIVoiceError.server("HTTP \(code): \(String(decoding: data.prefix(300), as: UTF8.self))")
                }
                guard let self else { return }
                self.lock.withLock { self.core.warmed(model) }
                self.log(String(format: "AI voice: %@ ready after %.1f s.", model.id, Date().timeIntervalSince(began)))
                self.write(.ready, nil)
            } catch {
                guard let self, !Task.isCancelled else { return }
                self.log("AI voice: loading \(model.id) failed: \(error.localizedDescription)")
                _ = self.lock.withLock { self.core.warmFailed(model, reason: error.localizedDescription) }
            }
        }
        lock.withLock { warmTask = task }
    }

    private func markUnloaded(_ model: AIVoiceModel) {
        lock.withLock { core.unloaded(model) }
    }

    /// `/v1/models?model_name=<id>`: POST loads it, DELETE unloads it.
    public static func modelURL(_ model: AIVoiceModel) -> URL {
        var components = URLComponents(url: AIVoiceServerRecord.baseURL.appendingPathComponent("v1/models"),
                                       resolvingAgainstBaseURL: false)!
        components.queryItems = [URLQueryItem(name: "model_name", value: model.id)]
        return components.url!
    }

    private func waitForServer(python: Process) async -> Bool {
        let deadline = Date().addingTimeInterval(Self.startTimeout)
        while Date() < deadline, python.isRunning, stopping == nil {
            var request = URLRequest(url: AIVoiceServerRecord.baseURL, timeoutInterval: 2)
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

    /// The socket's folder, made 0700 whatever was there, with no old socket.
    static func prepareSocketFolder(_ layout: AIVoiceLayout) throws {
        let fm = FileManager.default
        try fm.createDirectory(at: layout.socketFolder, withIntermediateDirectories: true,
                               attributes: [.posixPermissions: 0o700])
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: layout.socketFolder.path)
        try? fm.removeItem(at: layout.socketFolder.appendingPathComponent(AIVoiceLayout.socketName))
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

    /// A server left by a supervisor that was killed, stopped -- but only
    /// when the process at that id is still ours: its command line names
    /// this runtime's launcher and socket folder. A reused id is left alone.
    private func stopStaleServer() {
        guard let record = runtime.serverRecord() else { return }
        if Self.isAlive(record.pythonPID),
           Self.isOurServer(arguments: Self.processArguments(record.pythonPID), layout: layout) {
            kill(record.pythonPID, SIGTERM)
        }
        try? FileManager.default.removeItem(at: layout.serverFile)
    }

    /// Whether `arguments` (a process's command line) are this runtime's
    /// server.
    public static func isOurServer(arguments: [String]?, layout: AIVoiceLayout) -> Bool {
        guard let arguments else { return false }
        return arguments.contains(layout.launcherFile.path) && arguments.contains(layout.socketFolder.path)
    }

    /// A process's command line (`KERN_PROCARGS2`); nil when it cannot be
    /// read.
    public static func processArguments(_ pid: Int32) -> [String]? {
        var mib: [Int32] = [CTL_KERN, KERN_PROCARGS2, pid]
        var size = 0
        guard sysctl(&mib, 3, nil, &size, nil, 0) == 0, size > MemoryLayout<Int32>.size else { return nil }
        var buffer = [UInt8](repeating: 0, count: size)
        guard sysctl(&mib, 3, &buffer, &size, nil, 0) == 0 else { return nil }
        let argc = buffer.withUnsafeBytes { Int($0.load(as: Int32.self)) }
        var i = MemoryLayout<Int32>.size
        // The executable's path, then padding, then argv.
        while i < size, buffer[i] != 0 { i += 1 }
        while i < size, buffer[i] == 0 { i += 1 }
        var args: [String] = []
        while args.count < argc, i < size {
            let start = i
            while i < size, buffer[i] != 0 { i += 1 }
            args.append(String(decoding: buffer[start..<i], as: UTF8.self))
            i += 1
        }
        return args
    }

    private final class DoneBox: @unchecked Sendable {
        private let lock = NSLock()
        private var _done = false
        var done: Bool { lock.withLock { _done } }
        func set() { lock.withLock { _done = true } }
    }

    // MARK: The child, even at exit

    /// The server's process id, for the exit handler: an `exit()` that is
    /// not this class's own (the command line's time limit) still stops it.
    nonisolated(unsafe) private static var childPID: Int32 = 0
    nonisolated(unsafe) private static var exitHookInstalled = false

    static func rememberChild(_ pid: Int32) {
        childPID = pid
        if pid != 0, !exitHookInstalled {
            exitHookInstalled = true
            atexit { AIVoiceSupervisor.exitCleanup() }
        }
    }

    /// Stops the remembered server: run at `exit()`.
    static func exitCleanup() {
        let pid = childPID
        if pid > 0 { kill(pid, SIGTERM) }
        childPID = 0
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
}
