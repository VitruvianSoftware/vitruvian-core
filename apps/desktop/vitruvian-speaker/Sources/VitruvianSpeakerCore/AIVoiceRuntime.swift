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

import CryptoKit
import Darwin
import Foundation
import os

// The AI voice's private runtime (`<data>/ai-voice-runtime`): a Python
// environment made with uv from a hashed lock shipped in the program
// (`AIVoiceLock`), and mlx-audio's speech server on a Unix socket in a
// folder only this account can enter (`AIVoiceTransport`).
//
// One supervisor process per data folder owns the server
// (`AIVoiceSupervisor`, the hidden `--ai-voice-serve` command). The app and
// the extension each have their own data folder, so each has its own
// runtime, server and saved voices; only the one chosen speaks, and the
// other's supervisor stops when the choice moves away from it. Within one
// side, any process -- the long-lived app or extension, a short `--say` --
// starts the supervisor when it is not running and then talks to its
// server. Preparing (installing, then the first model download of about
// 3.5 GB) happens there, in the background, so no announcement ever waits
// for it: until the voice is ready, announcements use the Mac voice. At
// most one model is loaded at a time. The supervisor stops the server after
// 20 minutes without use, when the app that started it quits, and when
// asked.

// MARK: - Where the files are

public struct AIVoiceLayout: Sendable, Equatable {
    public let root: URL

    public init(root: URL) { self.root = root }
    public init(profile: VitruvianSpeakerProfile) { self.init(root: profile.aiVoiceRuntimeURL) }

    public var venv: URL { root.appendingPathComponent("venv", isDirectory: true) }
    public var python: URL { venv.appendingPathComponent("bin/python") }
    public var lockFile: URL { root.appendingPathComponent("requirements.lock") }
    /// The lock's digest, written once the install from it succeeded.
    public var installedMarker: URL { root.appendingPathComponent("installed.sha256") }
    public var statusFile: URL { root.appendingPathComponent("status.json") }
    public var serverFile: URL { root.appendingPathComponent("server.json") }
    /// Touched at each use; its age is the idle time.
    public var activityFile: URL { root.appendingPathComponent("last-used") }
    /// The model a client wants loaded next.
    public var wantedModelFile: URL { root.appendingPathComponent("wanted-model") }
    /// Held by the supervisor while it runs: one per data folder.
    public var supervisorLock: URL { root.appendingPathComponent("supervisor.lock") }
    /// The running supervisor's process id, so it can be stopped even
    /// while it is still installing, before there is a server.
    public var supervisorPIDFile: URL { root.appendingPathComponent("supervisor.pid") }
    public var logFolder: URL { root.appendingPathComponent("logs", isDirectory: true) }
    public var serverLog: URL { logFolder.appendingPathComponent("server.log") }
    /// The server's socket folder, mode 0700: only this account gets in.
    public var socketFolder: URL { root.appendingPathComponent("sock", isDirectory: true) }
    public static let socketName = "server.sock"
    /// The Python program that runs the server (`AIVoiceLauncher`).
    public var launcherFile: URL { root.appendingPathComponent("launcher.py") }
    public var installLog: URL { logFolder.appendingPathComponent("install.log") }
    /// Where a downloaded uv goes when none is installed.
    public var uvFolder: URL { root.appendingPathComponent("uv", isDirectory: true) }
}

// MARK: - Status

/// What the supervisor last said, as `status.json` holds it.
public struct AIVoiceStatus: Codable, Equatable, Sendable {
    public enum Phase: String, Codable, Sendable {
        case notInstalled = "not_installed"
        case preparing
        case ready
        case failed
        /// Installed, with no server running: it starts when next needed.
        case idle
        case unsupported
    }

    public var phase: Phase
    public var detail: String?
    public var updated: Date

    public init(phase: Phase, detail: String? = nil, updated: Date = Date()) {
        self.phase = phase
        self.detail = detail
        self.updated = updated
    }

    /// One line for Settings: Not installed / Preparing… / Ready / Error.
    public var line: String {
        switch phase {
        case .notInstalled: return "Not installed"
        case .preparing: return detail.map { "Preparing… \($0)" } ?? "Preparing…"
        case .ready: return "Ready"
        case .failed: return "Error: \(detail ?? "unknown")"
        case .idle: return "Installed; starts when next needed"
        case .unsupported: return AIVoicePlatform.unsupportedNote
        }
    }

    /// What `status.json` and a live supervisor add up to. A file left by
    /// a supervisor that is gone says nothing about now, except a failure.
    public static func believed(file: AIVoiceStatus?, supervisorAlive: Bool, installed: Bool, supported: Bool,
                                now: Date = Date()) -> AIVoiceStatus {
        guard supported else { return AIVoiceStatus(phase: .unsupported, updated: now) }
        if supervisorAlive, let file { return file }
        if supervisorAlive { return AIVoiceStatus(phase: .preparing, detail: "Starting", updated: now) }
        if let file, file.phase == .failed { return file }
        return AIVoiceStatus(phase: installed ? .idle : .notInstalled, updated: now)
    }
}

/// Where the server is, as `server.json` holds it.
public struct AIVoiceServerRecord: Codable, Equatable, Sendable {
    public var supervisorPID: Int32
    public var pythonPID: Int32
    public var started: Date

    /// Requests go over the socket; the host in the URL is never used.
    public static let baseURL = URL(string: "http://localhost/")!
    public var baseURL: URL { Self.baseURL }
}

// MARK: - When to stop

/// Stop the server after `idle` seconds without use (default 20 minutes).
public struct AIVoiceIdlePolicy: Sendable, Equatable {
    public static let defaultIdleSeconds: TimeInterval = 20 * 60

    public var idle: TimeInterval

    public init(idle: TimeInterval = AIVoiceIdlePolicy.defaultIdleSeconds) {
        self.idle = max(60, idle)
    }

    /// The later of the last use and the server's start: a server nobody
    /// has used yet counts from its start.
    public func lastActivity(used: Date?, started: Date) -> Date {
        guard let used else { return started }
        return max(used, started)
    }

    public func shouldStop(lastActivity: Date, now: Date) -> Bool {
        now.timeIntervalSince(lastActivity) >= idle
    }

    /// Seconds until it stops, at least zero.
    public func remaining(lastActivity: Date, now: Date) -> TimeInterval {
        max(0, idle - now.timeIntervalSince(lastActivity))
    }
}

// MARK: - Seams (protocols so tests run nothing)

/// Runs a program and returns its exit status. Throws `AIVoiceError.timedOut`
/// after `timeout`, having stopped it.
public protocol AIVoiceProcessRunning: Sendable {
    func run(_ executable: URL, _ arguments: [String], environment: [String: String],
             workingDirectory: URL?, log: URL?, timeout: TimeInterval) async throws -> Int32
}

/// Fetches a URL's bytes.
public protocol AIVoiceDownloading: Sendable {
    func download(_ url: URL, timeout: TimeInterval) async throws -> Data
}

/// Small requests to the local server.
public protocol AIVoiceHTTP: Sendable {
    func send(_ request: URLRequest) async throws -> (Data, Int)
}

/// Starts the supervisor, detached from this process.
public protocol AIVoiceLaunching: Sendable {
    func launchSupervisor(arguments: [String]) throws
}

// MARK: - uv

/// uv, which makes the Python environment. Found on this Mac, or downloaded
/// from uv's GitHub release and checked against a pinned SHA-256 before it
/// is ever run.
public enum AIVoiceUV {
    public static let version = "0.13.10"
    public static let downloadURL = URL(
        string: "https://github.com/astral-sh/uv/releases/download/0.13.10/uv-aarch64-apple-darwin.tar.gz")!
    /// From the release's own `digest` for `uv-aarch64-apple-darwin.tar.gz`.
    public static let sha256 = "e419bf07533bdbf48795fc793601c834dd79db57a8c49ce8e25cfe3a8639958d"

    /// Where uv may be, in order: each folder on `PATH`, `~/.local/bin`,
    /// Homebrew's `/opt/homebrew/bin`, then one this runtime downloaded.
    public static func candidates(path: String?, home: URL, layout: AIVoiceLayout) -> [URL] {
        var found: [URL] = (path ?? "").split(separator: ":").map {
            URL(fileURLWithPath: String($0)).appendingPathComponent("uv")
        }
        found.append(home.appendingPathComponent(".local/bin/uv"))
        found.append(URL(fileURLWithPath: "/opt/homebrew/bin/uv"))
        found.append(downloadedBinary(in: layout))
        return found
    }

    public static func locate(path: String?, home: URL, layout: AIVoiceLayout,
                              isExecutable: (String) -> Bool = { FileManager.default.isExecutableFile(atPath: $0) }) -> URL? {
        candidates(path: path, home: home, layout: layout).first { isExecutable($0.path) }
    }

    static func downloadedBinary(in layout: AIVoiceLayout) -> URL {
        layout.uvFolder.appendingPathComponent("uv-aarch64-apple-darwin/uv")
    }

    public static func sha256Hex(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    /// Throws unless `data` is exactly the pinned archive.
    public static func verify(_ data: Data, expected: String = sha256) throws {
        guard sha256Hex(data) == expected.lowercased() else { throw AIVoiceError.checksumMismatch }
    }

    /// Downloads uv's archive, checks it, and unpacks it into the runtime.
    /// Nothing from the download is run unless the checksum matched.
    public static func fetch(layout: AIVoiceLayout, downloader: AIVoiceDownloading,
                             runner: AIVoiceProcessRunning, expected: String = sha256) async throws -> URL {
        let data = try await downloader.download(downloadURL, timeout: 120)
        try verify(data, expected: expected)
        let fm = FileManager.default
        try? fm.removeItem(at: layout.uvFolder)
        try fm.createDirectory(at: layout.uvFolder, withIntermediateDirectories: true)
        let archive = layout.uvFolder.appendingPathComponent("uv.tar.gz")
        try data.write(to: archive, options: .atomic)
        let status = try await runner.run(
            URL(fileURLWithPath: "/usr/bin/tar"), ["-xzf", archive.path, "-C", layout.uvFolder.path],
            environment: [:], workingDirectory: layout.uvFolder, log: nil, timeout: 60)
        try? fm.removeItem(at: archive)
        let binary = downloadedBinary(in: layout)
        guard status == 0, fm.isExecutableFile(atPath: binary.path) else {
            throw AIVoiceError.install("could not unpack uv")
        }
        return binary
    }
}

// MARK: - Installing

/// Makes the Python environment from the shipped lock, with every package
/// pinned and checked against its hash (`--require-hashes`).
public struct AIVoiceInstaller: Sendable {
    public static let pythonVersion = "3.12"
    public static let venvTimeout: TimeInterval = 10 * 60
    public static let installTimeout: TimeInterval = 20 * 60

    public let layout: AIVoiceLayout
    let runner: AIVoiceProcessRunning
    let downloader: AIVoiceDownloading
    let environment: [String: String]
    let home: URL
    let lock: String

    public init(layout: AIVoiceLayout, runner: AIVoiceProcessRunning = SystemProcessRunner(),
                downloader: AIVoiceDownloading = URLSessionDownloader(),
                environment: [String: String] = ProcessInfo.processInfo.environment,
                home: URL = FileManager.default.homeDirectoryForCurrentUser, lock: String = AIVoiceLock.requirements) {
        self.layout = layout
        self.runner = runner
        self.downloader = downloader
        self.environment = environment
        self.home = home
        self.lock = lock
    }

    public var lockDigest: String { AIVoiceUV.sha256Hex(Data(lock.utf8)) }

    /// Installed from this lock: a changed lock (a new release) installs again.
    public var isInstalled: Bool {
        guard FileManager.default.fileExists(atPath: layout.python.path),
              let marker = try? String(contentsOf: layout.installedMarker, encoding: .utf8) else { return false }
        return marker.trimmingCharacters(in: .whitespacesAndNewlines) == lockDigest
    }

    /// The commands, in order, with uv at `uv`.
    public func commands(uv: URL) -> [[String]] {
        [
            [uv.path, "venv", "--python", Self.pythonVersion, "--clear", layout.venv.path],
            // Every pinned package has a wheel for macOS on Apple silicon
            // (checked with a dry run): nothing is ever built from source.
            [uv.path, "pip", "install", "--python", layout.python.path, "--require-hashes", "--only-binary", ":all:",
             "-r", layout.lockFile.path],
        ]
    }

    public func install(progress: @Sendable (String) -> Void = { _ in }) async throws {
        let fm = FileManager.default
        try fm.createDirectory(at: layout.logFolder, withIntermediateDirectories: true)
        try? fm.removeItem(at: layout.installedMarker)
        let uv: URL
        if let found = AIVoiceUV.locate(path: environment["PATH"], home: home, layout: layout) {
            uv = found
        } else {
            progress("Downloading uv \(AIVoiceUV.version)")
            uv = try await AIVoiceUV.fetch(layout: layout, downloader: downloader, runner: runner)
        }
        try Data(lock.utf8).write(to: layout.lockFile, options: .atomic)
        var env = environment
        env["UV_NO_PROGRESS"] = "1"
        let steps = commands(uv: uv)
        progress("Making the Python environment")
        try await step(steps[0], env: env, timeout: Self.venvTimeout)
        progress("Installing the speech model's software")
        try await step(steps[1], env: env, timeout: Self.installTimeout)
        try Data(lockDigest.utf8).write(to: layout.installedMarker, options: .atomic)
    }

    private func step(_ command: [String], env: [String: String], timeout: TimeInterval) async throws {
        let status = try await runner.run(
            URL(fileURLWithPath: command[0]), Array(command.dropFirst()), environment: env,
            workingDirectory: layout.root, log: layout.installLog, timeout: timeout)
        guard status == 0 else {
            throw AIVoiceError.install("\(URL(fileURLWithPath: command[0]).lastPathComponent) \(command[1]) exited with \(status); see \(layout.installLog.path)")
        }
    }
}

// MARK: - The client side, for every process

/// What any process asks of the runtime: its status, whether a model is
/// ready to speak, to start preparing, and to stop.
public struct AIVoiceRuntime: Sendable {
    public static let logger = Logger(subsystem: "com.vitruviansoftware.speaker", category: "ai-voice")
    public static let serveFlag = "--ai-voice-serve"

    public let layout: AIVoiceLayout
    public let supported: Bool
    /// Which side this runtime is: its supervisor stops when the other
    /// side is chosen.
    public let door: VitruvianSpeakerProfile.Door
    let http: AIVoiceHTTP
    let launcher: AIVoiceLaunching
    let home: URL
    let environment: [String: String]
    let lock: String

    public init(
        layout: AIVoiceLayout, supported: Bool = AIVoicePlatform.isSupported,
        door: VitruvianSpeakerProfile.Door = .app,
        http: AIVoiceHTTP? = nil, launcher: AIVoiceLaunching = SupervisorLauncher(),
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        lock: String = AIVoiceLock.requirements
    ) {
        self.layout = layout
        self.supported = supported
        self.door = door
        self.http = http ?? UnixSocketHTTP(layout: layout)
        self.launcher = launcher
        self.home = home
        self.environment = environment
        self.lock = lock
    }

    public init(profile: VitruvianSpeakerProfile) {
        self.init(layout: AIVoiceLayout(profile: profile), door: profile.door)
    }

    // MARK: The long-lived process

    private final class Owner: @unchecked Sendable {
        let lock = NSLock()
        var pid: Int32?
    }

    private static let owner = Owner()

    /// Called by the menu bar app and the extension's tool at start: a
    /// supervisor they start stops when they do.
    public static func markLongLivedProcess() {
        owner.lock.withLock { owner.pid = getpid() }
    }

    static var longLivedOwner: Int32? { owner.lock.withLock { owner.pid } }

    // MARK: State

    public var isInstalled: Bool {
        FileManager.default.fileExists(atPath: layout.python.path)
            && (try? String(contentsOf: layout.installedMarker, encoding: .utf8))?
                .trimmingCharacters(in: .whitespacesAndNewlines) == AIVoiceUV.sha256Hex(Data(lock.utf8))
    }

    public var supervisorAlive: Bool { LiveLock.isHeld(at: layout.supervisorLock) }

    public func status(now: Date = Date()) -> AIVoiceStatus {
        let file = (try? Data(contentsOf: layout.statusFile)).flatMap { try? Self.decoder.decode(AIVoiceStatus.self, from: $0) }
        return AIVoiceStatus.believed(file: file, supervisorAlive: supervisorAlive, installed: isInstalled,
                                      supported: supported, now: now)
    }

    public func serverRecord() -> AIVoiceServerRecord? {
        (try? Data(contentsOf: layout.serverFile)).flatMap { try? Self.decoder.decode(AIVoiceServerRecord.self, from: $0) }
    }

    /// Hugging Face's download cache, as huggingface_hub finds it (the
    /// server inherits the same environment): `HF_HUB_CACHE`, else
    /// `HF_HOME/hub`, else `XDG_CACHE_HOME/huggingface/hub`, else
    /// `~/.cache/huggingface/hub`.
    public static func hubCache(environment: [String: String], home: URL) -> URL {
        func set(_ key: String) -> String? {
            guard let value = environment[key], !value.isEmpty else { return nil }
            return (value as NSString).expandingTildeInPath
        }
        if let cache = set("HF_HUB_CACHE") { return URL(fileURLWithPath: cache, isDirectory: true) }
        if let hfHome = set("HF_HOME") { return URL(fileURLWithPath: hfHome, isDirectory: true).appendingPathComponent("hub") }
        if let xdg = set("XDG_CACHE_HOME") {
            return URL(fileURLWithPath: xdg, isDirectory: true).appendingPathComponent("huggingface/hub")
        }
        return home.appendingPathComponent(".cache/huggingface/hub")
    }

    /// Whether `model`, at its pinned revision, has finished downloading:
    /// starting from there takes seconds, not minutes.
    public func modelDownloaded(_ model: AIVoiceModel) -> Bool {
        let snapshot = Self.hubCache(environment: environment, home: home)
            .appendingPathComponent(model.cacheFolderName)
            .appendingPathComponent("snapshots")
            .appendingPathComponent(model.revision)
        return FileManager.default.fileExists(atPath: snapshot.appendingPathComponent("model.safetensors").path)
    }

    /// Marks the server as used now, so it is not stopped as idle.
    public func touch(now: Date = Date()) {
        let fm = FileManager.default
        if fm.fileExists(atPath: layout.activityFile.path) {
            try? fm.setAttributes([.modificationDate: now], ofItemAtPath: layout.activityFile.path)
        } else {
            try? fm.createDirectory(at: layout.root, withIntermediateDirectories: true)
            fm.createFile(atPath: layout.activityFile.path, contents: Data())
        }
    }

    // MARK: Starting, asking, stopping

    /// Asks for `model` to be loaded, starting the supervisor if none runs.
    /// Returns at once: preparing happens in the supervisor.
    public func start(model: AIVoiceModel, idle: TimeInterval = AIVoiceIdlePolicy.defaultIdleSeconds) throws {
        guard supported else { throw AIVoiceError.unsupported }
        try FileManager.default.createDirectory(at: layout.root, withIntermediateDirectories: true)
        try Data(model.id.utf8).write(to: layout.wantedModelFile, options: .atomic)
        touch()
        guard !supervisorAlive else { return }
        try launcher.launchSupervisor(arguments: Self.serveArguments(
            folder: layout.root, model: model, idle: idle, owner: Self.longLivedOwner, door: door))
    }

    /// The hidden command line that runs the supervisor.
    public static func serveArguments(folder: URL, model: AIVoiceModel, idle: TimeInterval, owner: Int32?,
                                      door: VitruvianSpeakerProfile.Door = .app) -> [String] {
        var args = [serveFlag, "--folder", folder.path, "--model", model.id, "--idle", String(Int(idle)), "--door", door.rawValue]
        if let owner { args += ["--owner", String(owner)] }
        return args
    }

    /// The server's address when it is up and has `model` loaded; nil
    /// otherwise. Asks the server, with a short time limit.
    public func readyServer(for model: AIVoiceModel) async -> URL? {
        guard supported, supervisorAlive, let record = serverRecord() else { return nil }
        var request = URLRequest(url: record.baseURL.appendingPathComponent("v1/models"), timeoutInterval: 1.5)
        request.httpMethod = "GET"
        guard let (data, code) = try? await http.send(request), code == 200,
              let loaded = Self.loadedModels(data), loaded.contains(model.id) else { return nil }
        return record.baseURL
    }

    /// Waits for `model` to be ready, saying what is happening. A failure
    /// the supervisor reports from now on ends the wait at once; one left
    /// from an earlier run only starts a new attempt.
    public func waitUntilReady(
        model: AIVoiceModel, timeout: TimeInterval, poll: TimeInterval = 1,
        progress: @Sendable (String) -> Void = { _ in }
    ) async throws -> URL {
        let began = Date()
        try start(model: model)
        let deadline = began.addingTimeInterval(timeout)
        var lastStart = began
        var said = ""
        while Date() < deadline {
            if let url = await readyServer(for: model) { return url }
            let now = status()
            if Self.isFreshFailure(now, since: began) { throw AIVoiceError.notReady(now.line) }
            if now.line != said {
                said = now.line
                progress(said)
            }
            // It stopped (or never started): start it again, giving a new
            // one time to take its lock first.
            if !supervisorAlive, now.phase != .preparing, Date().timeIntervalSince(lastStart) > 10 {
                try start(model: model)
                lastStart = Date()
            }
            try await Task.sleep(for: .seconds(poll))
        }
        throw AIVoiceError.timedOut
    }

    /// A failure written since `start`: it is about this attempt.
    public static func isFreshFailure(_ status: AIVoiceStatus, since start: Date) -> Bool {
        status.phase == .failed && status.updated >= start.addingTimeInterval(-1)
    }

    /// Stops the supervisor, which stops the server.
    public func stop() {
        guard supervisorAlive else { return }
        let recorded = (try? String(contentsOf: layout.supervisorPIDFile, encoding: .utf8))
            .flatMap { Int32($0.trimmingCharacters(in: .whitespacesAndNewlines)) }
        guard let pid = recorded ?? serverRecord()?.supervisorPID, pid > 1 else { return }
        kill(pid, SIGTERM)
    }

    /// The model ids in `GET /v1/models`' answer.
    public static func loadedModels(_ data: Data) -> [String]? {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let list = json["data"] as? [[String: Any]] else { return nil }
        return list.compactMap { $0["id"] as? String }
    }

    static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        e.dateEncodingStrategy = .iso8601
        return e
    }()

    static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }()
}

// MARK: - The real seams

/// `Process`, with a time limit, its output appended to `log`.
public struct SystemProcessRunner: AIVoiceProcessRunning {
    public init() {}

    public func run(_ executable: URL, _ arguments: [String], environment: [String: String],
                    workingDirectory: URL?, log: URL?, timeout: TimeInterval) async throws -> Int32 {
        let process = Process()
        process.executableURL = executable
        process.arguments = arguments
        process.environment = environment.isEmpty ? nil : environment
        if let workingDirectory { process.currentDirectoryURL = workingDirectory }
        process.standardInput = FileHandle.nullDevice
        if let log, let handle = Self.appendHandle(log) {
            handle.write(Data("\n$ \(executable.path) \(arguments.joined(separator: " "))\n".utf8))
            process.standardOutput = handle
            process.standardError = handle
        } else {
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
        }
        return try await withThrowingTaskGroup(of: Int32.self) { group in
            group.addTask {
                try await withTaskCancellationHandler {
                    try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Int32, Error>) in
                        process.terminationHandler = { cont.resume(returning: $0.terminationStatus) }
                        do { try process.run() } catch {
                            process.terminationHandler = nil
                            cont.resume(throwing: error)
                        }
                    }
                } onCancel: {
                    if process.isRunning { process.terminate() }
                }
            }
            group.addTask {
                try await Task.sleep(for: .seconds(timeout))
                throw AIVoiceError.timedOut
            }
            defer { group.cancelAll() }
            return try await group.next()!
        }
    }

    static func appendHandle(_ url: URL) -> FileHandle? {
        let fm = FileManager.default
        try? fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        if !fm.fileExists(atPath: url.path) { fm.createFile(atPath: url.path, contents: Data()) }
        guard let handle = try? FileHandle(forWritingTo: url) else { return nil }
        handle.seekToEndOfFile()
        return handle
    }
}

public struct URLSessionDownloader: AIVoiceDownloading {
    public init() {}

    public func download(_ url: URL, timeout: TimeInterval) async throws -> Data {
        let (data, response) = try await URLSession.shared.data(for: URLRequest(url: url, timeoutInterval: timeout))
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw AIVoiceError.install("downloading \(url.lastPathComponent) failed")
        }
        return data
    }
}

/// Starts this program again as the supervisor, in a session of its own,
/// so it outlives a short `--say` and a Ctrl-C in its terminal. Its exit is
/// noticed by a process source and reaped then, so no thread waits on it.
public struct SupervisorLauncher: AIVoiceLaunching {
    let program: String

    public init(program: String = AgentIntegration.runningExecutable()) {
        self.program = program
    }

    public func launchSupervisor(arguments: [String]) throws {
        _ = try Self.spawn(program: program, arguments: arguments)
    }

    private final class Watches: @unchecked Sendable {
        let lock = NSLock()
        var sources: [pid_t: DispatchSourceProcess] = [:]
    }

    private static let watches = Watches()

    /// Starts `program`, detached, and reaps it when it exits, then calls
    /// `onExit`.
    @discardableResult
    static func spawn(program: String, arguments: [String], onExit: @escaping @Sendable () -> Void = {}) throws -> pid_t {
        var attributes: posix_spawnattr_t?
        posix_spawnattr_init(&attributes)
        defer { posix_spawnattr_destroy(&attributes) }
        posix_spawnattr_setflags(&attributes, Int16(POSIX_SPAWN_SETSID | POSIX_SPAWN_CLOEXEC_DEFAULT))
        var actions: posix_spawn_file_actions_t?
        posix_spawn_file_actions_init(&actions)
        defer { posix_spawn_file_actions_destroy(&actions) }
        for fd: Int32 in [0, 1, 2] {
            posix_spawn_file_actions_addopen(&actions, fd, "/dev/null", fd == 0 ? O_RDONLY : O_WRONLY, 0)
        }
        let argv = [program] + arguments
        var cArgs = argv.map { strdup($0) } + [nil]
        defer { cArgs.forEach { free($0) } }
        var pid: pid_t = 0
        let result = posix_spawn(&pid, program, &actions, &attributes, &cArgs, environ)
        guard result == 0 else {
            throw AIVoiceError.server("could not start the AI voice supervisor (\(String(cString: strerror(result))))")
        }
        let child = pid
        let source = DispatchSource.makeProcessSource(identifier: child, eventMask: .exit, queue: .global(qos: .utility))
        let reap: @Sendable () -> Void = {
            var status: Int32 = 0
            guard waitpid(child, &status, WNOHANG) == child else { return }
            let source = watches.lock.withLock { watches.sources.removeValue(forKey: child) }
            source?.cancel()
            onExit()
        }
        source.setEventHandler(handler: reap)
        watches.lock.withLock { watches.sources[child] = source }
        source.resume()
        // It may have ended before the source was watching; waitpid reaps
        // it once, so only one of these goes on to `onExit`.
        reap()
        return child
    }
}
