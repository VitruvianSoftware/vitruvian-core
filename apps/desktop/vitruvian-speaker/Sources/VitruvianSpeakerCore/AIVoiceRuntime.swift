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
// 2.3 GB) happens there, in the background, so no announcement ever waits
// for it: until the voice is ready, announcements use the Mac voice. At
// most one model is loaded at a time. The supervisor stops the server after
// 5 minutes without use, when the app that started it quits, and when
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
    /// The model a client last asked for: what stays loaded when nobody is
    /// waiting (`AIVoiceTicket` holds a waiter's claim).
    public var wantedModelFile: URL { root.appendingPathComponent("wanted-model") }
    /// One file per process waiting on, or using, a model (`AIVoiceTicket`).
    public var requestsFolder: URL { root.appendingPathComponent("requests", isDirectory: true) }
    /// After a failure: when the supervisor may be started again
    /// (`AIVoiceBackoff`).
    public var backoffFile: URL { root.appendingPathComponent("retry-after.json") }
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
    /// The listen-back check's first download (`AIVoiceListenBack`).
    public var listenBackLog: URL { logFolder.appendingPathComponent("listen-back.log") }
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
        case .ready: return detail.map { "Ready; \($0)" } ?? "Ready"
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
    /// When the server process started (`ProcessIdentity.started`), so a
    /// later program given its id is never taken for it. Absent in a record
    /// an older release wrote.
    public var pythonStarted: Double?

    public init(supervisorPID: Int32, pythonPID: Int32, started: Date, pythonStarted: Double? = nil) {
        self.supervisorPID = supervisorPID
        self.pythonPID = pythonPID
        self.started = started
        self.pythonStarted = pythonStarted
    }

    /// Requests go over the socket; the host in the URL is never used.
    public static let baseURL = URL(string: "http://localhost/")!
    public var baseURL: URL { Self.baseURL }
}

// MARK: - When to stop

/// Stop the server after `idle` seconds without use (default 5 minutes).
public struct AIVoiceIdlePolicy: Sendable, Equatable {
    public static let defaultIdleSeconds: TimeInterval = 5 * 60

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

// MARK: - Waiters

/// One process waiting on a model, or using it: `requests/<id>.json`.
public struct AIVoiceWaiter: Codable, Equatable, Sendable {
    public var model: AIVoiceModel
    public var pid: Int32
    /// When it started waiting, to the whole second (ISO 8601, as every
    /// release has written it, so an older reader still reads the claim).
    public var since: Date
    /// The same moment to the fraction of a second (seconds since 1970).
    /// Claims are served in this order: cut to whole seconds, two claims
    /// made in the same second were ordered by model id, and a speech
    /// could have its model swapped out under it. Absent in a claim an
    /// older release wrote; `since` stands in.
    public var sinceExact: Double?
    /// When the waiting process started (`ProcessIdentity.started`), so a
    /// later process given the same id does not keep the claim alive.
    /// Absent in a claim an older release wrote; the id alone stands in.
    public var started: Double?

    public init(model: AIVoiceModel, pid: Int32, since: Date) {
        self.model = model
        self.pid = pid
        self.since = since
        self.sinceExact = since.timeIntervalSince1970
        self.started = ProcessIdentity.of(pid)?.started
    }

    /// The moment it is served by: `sinceExact`, else `since`.
    public var order: Double { sinceExact ?? since.timeIntervalSince1970 }

    /// Whether `a` is served before `b`: the earlier claim first. On an
    /// exact tie a claim on a model in `loaded` goes first, so a model in
    /// use is never swapped out for a tie; then the model id. The
    /// supervisor passes the model it has loaded; a client passes its own
    /// model once the server says it is loaded (`isQueuedBehind`), so both
    /// sides reach the same order from the same files.
    public static func servedBefore(_ a: AIVoiceWaiter, _ b: AIVoiceWaiter, loaded: Set<AIVoiceModel> = []) -> Bool {
        if a.order != b.order { return a.order < b.order }
        let aLoaded = loaded.contains(a.model), bLoaded = loaded.contains(b.model)
        if aLoaded != bLoaded { return aLoaded }
        return a.model.rawValue < b.model.rawValue
    }
}

extension AIVoiceModel: Codable {}

/// A process's claim on a model, as a file in `requests/`. The supervisor
/// loads the model of every live claim in turn, earliest first, and does
/// not unload a model while a claim on it older than every other waiter is
/// live, so a design and a stock announcement that arrive together each get
/// theirs (the single `wanted-model` file let the last writer win, and the
/// other waited until its time limit). A claim is refreshed every few
/// seconds while it is held; one whose process is gone, or that has not
/// been refreshed for a minute, is ignored and removed. A claim removed
/// that way while its process lives (the Mac slept past the minute) is
/// written again, unchanged, at the next refresh.
public final class AIVoiceTicket: @unchecked Sendable {
    public static let refreshEvery: TimeInterval = 5
    public static let lifetime: TimeInterval = 60

    public let url: URL
    public let waiter: AIVoiceWaiter
    private let state: State
    private var heartbeat: Task<Void, Never>?

    /// Shared with the heartbeat, which must not keep the ticket alive:
    /// whether it was released, under a lock that also covers each write,
    /// so a refresh can never put back a claim just released.
    private final class State: @unchecked Sendable {
        let lock = NSLock()
        var released = false
    }

    /// Writes the claim. With `refreshing`, a task touches it every
    /// `refreshEvery` seconds until `release`, and writes it again if it is
    /// gone.
    public init(layout: AIVoiceLayout, model: AIVoiceModel, now: Date = Date(), pid: Int32 = getpid(),
                refreshing: Bool = true, refreshEvery: TimeInterval = AIVoiceTicket.refreshEvery) {
        // As the file holds it, read back, so this process orders claims
        // by exactly the values the supervisor reads.
        let made = AIVoiceWaiter(model: model, pid: pid, since: now)
        waiter = (try? AIVoiceRuntime.encoder.encode(made)).flatMap { try? AIVoiceRuntime.decoder.decode(AIVoiceWaiter.self, from: $0) } ?? made
        url = layout.requestsFolder.appendingPathComponent("\(UUID().uuidString).json")
        state = State()
        Self.write(waiter, to: url)
        guard refreshing else { return }
        let url = self.url, waiter = self.waiter, state = self.state
        heartbeat = Task.detached(priority: .utility) {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(refreshEvery))
                if Task.isCancelled { break }
                Self.refresh(waiter, at: url, state: state)
            }
        }
    }

    private static func write(_ waiter: AIVoiceWaiter, to url: URL) {
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? AIVoiceRuntime.encoder.encode(waiter).write(to: url, options: .atomic)
    }

    /// Touches the claim, or writes it again when it was dropped as stale.
    private static func refresh(_ waiter: AIVoiceWaiter, at url: URL, state: State) {
        state.lock.withLock {
            guard !state.released else { return }
            let fm = FileManager.default
            if fm.fileExists(atPath: url.path) {
                try? fm.setAttributes([.modificationDate: Date()], ofItemAtPath: url.path)
            } else {
                write(waiter, to: url)
            }
        }
    }

    /// Lets go of the claim: the model may be unloaded now.
    public func release() {
        let first: Bool = state.lock.withLock {
            guard !state.released else { return false }
            state.released = true
            try? FileManager.default.removeItem(at: url)
            return true
        }
        if first { heartbeat?.cancel() }
    }

    deinit { release() }

    /// Returns once the heartbeat has ended (at once without one). Call it
    /// after `release()`: before, the heartbeat runs on and this waits
    /// forever. Once it returns, nothing can write the claim back. For tests.
    func heartbeatStopped() async { await heartbeat?.value }

    /// The live claims in `layout`'s `requests/`; stale ones are removed.
    /// A claim is live while its process is: the same process, when the
    /// claim says when it started (`startTime` reads that now).
    public static func live(in layout: AIVoiceLayout, now: Date = Date(),
                            isAlive: (Int32) -> Bool = AIVoiceSupervisor.isAlive,
                            startTime: (Int32) -> Double? = { ProcessIdentity.of($0)?.started }) -> [AIVoiceWaiter] {
        let fm = FileManager.default
        guard let names = try? fm.contentsOfDirectory(atPath: layout.requestsFolder.path) else { return [] }
        var found: [AIVoiceWaiter] = []
        for name in names where name.hasSuffix(".json") {
            let file = layout.requestsFolder.appendingPathComponent(name)
            let touched = (try? fm.attributesOfItem(atPath: file.path))?[.modificationDate] as? Date
            guard let data = try? Data(contentsOf: file),
                  let waiter = try? AIVoiceRuntime.decoder.decode(AIVoiceWaiter.self, from: data),
                  let touched, now.timeIntervalSince(touched) < lifetime, isAlive(waiter.pid),
                  waiter.started.map({ startTime(waiter.pid) == $0 }) ?? true else {
                try? fm.removeItem(at: file)
                continue
            }
            found.append(waiter)
        }
        return found.sorted { AIVoiceWaiter.servedBefore($0, $1) }
    }
}

// MARK: - After a failure

/// How long to leave the supervisor stopped after it failed (a model that
/// cannot load, an install that cannot finish): announcements speak in the
/// Mac voice at once meanwhile, instead of each starting the supervisor and
/// Python again only to fail the same way. The wait doubles with each
/// failure in a row, from a minute to at most half an hour; a success
/// clears it, and asking to prepare (`--ai-voice-prepare`, Prepare now, a
/// design) starts at once whatever it says.
public struct AIVoiceBackoff: Codable, Equatable, Sendable {
    public static let firstWait: TimeInterval = 60
    public static let longestWait: TimeInterval = 30 * 60

    public var failures: Int
    public var until: Date
    public var reason: String

    public init(failures: Int, until: Date, reason: String) {
        self.failures = failures
        self.until = until
        self.reason = reason
    }

    /// The back-off after one more failure.
    public static func after(_ previous: AIVoiceBackoff?, reason: String, now: Date) -> AIVoiceBackoff {
        let failures = (previous?.failures ?? 0) + 1
        let wait = min(longestWait, firstWait * pow(2, Double(min(failures - 1, 16))))
        return AIVoiceBackoff(failures: failures, until: now.addingTimeInterval(wait), reason: reason)
    }

    public func blocks(_ now: Date) -> Bool { now < until }

    /// Why an announcement is not trying it now.
    public func line(now: Date) -> String {
        let minutes = Int((until.timeIntervalSince(now) / 60).rounded(.up))
        return "The AI voice failed (\(reason)); it tries again in \(max(1, minutes)) min, or now with Prepare"
    }
}

// MARK: - Time

/// The time and the waiting, so a test can run a wait without waiting.
public struct AIVoiceClock: Sendable {
    public var now: @Sendable () -> Date
    public var sleep: @Sendable (TimeInterval) async throws -> Void

    public init(now: @escaping @Sendable () -> Date, sleep: @escaping @Sendable (TimeInterval) async throws -> Void) {
        self.now = now
        self.sleep = sleep
    }

    public static let system = AIVoiceClock(now: { Date() }, sleep: { try await Task.sleep(for: .seconds($0)) })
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
    let clock: AIVoiceClock

    public init(
        layout: AIVoiceLayout, supported: Bool = AIVoicePlatform.isSupported,
        door: VitruvianSpeakerProfile.Door = .app,
        http: AIVoiceHTTP? = nil, launcher: AIVoiceLaunching = SupervisorLauncher(),
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        lock: String = AIVoiceLock.requirements,
        clock: AIVoiceClock = .system
    ) {
        self.layout = layout
        self.supported = supported
        self.door = door
        self.http = http ?? UnixSocketHTTP(layout: layout)
        self.launcher = launcher
        self.home = home
        self.environment = environment
        self.lock = lock
        self.clock = clock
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
        AIVoiceStatus.believed(file: statusFile(), supervisorAlive: supervisorAlive, installed: isInstalled,
                               supported: supported, now: now)
    }

    /// `status.json` as the supervisor last wrote it, live or not.
    public func statusFile() -> AIVoiceStatus? {
        (try? Data(contentsOf: layout.statusFile)).flatMap { try? Self.decoder.decode(AIVoiceStatus.self, from: $0) }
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
        downloaded(folder: model.cacheFolderName, revision: model.revision)
    }

    /// Whether the listen-back check (`AIVoiceListenBack`), at its pinned
    /// revision, has finished downloading.
    public func listenBackDownloaded() -> Bool {
        downloaded(folder: AIVoiceListenBack.cacheFolderName, revision: AIVoiceListenBack.revision)
    }

    private func downloaded(folder: String, revision: String) -> Bool {
        let snapshot = Self.hubCache(environment: environment, home: home)
            .appendingPathComponent(folder)
            .appendingPathComponent("snapshots")
            .appendingPathComponent(revision)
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
    /// Returns at once: preparing happens in the supervisor. After a
    /// failure, the supervisor is not started again until its back-off ends
    /// (`AIVoiceBackoff`): this throws `.notReady` saying so, and the
    /// announcer speaks in the Mac voice at once. `force` (asking to
    /// prepare) clears the back-off and starts it now.
    public func start(model: AIVoiceModel, idle: TimeInterval = AIVoiceIdlePolicy.defaultIdleSeconds,
                      force: Bool = false) throws {
        guard supported else { throw AIVoiceError.unsupported }
        try FileManager.default.createDirectory(at: layout.root, withIntermediateDirectories: true)
        try Data(model.id.utf8).write(to: layout.wantedModelFile, options: .atomic)
        touch()
        guard !supervisorAlive else { return }
        if force {
            clearBackoff()
        } else if let backoff = backoff(), backoff.blocks(clock.now()) {
            throw AIVoiceError.notReady(backoff.line(now: clock.now()))
        }
        try launcher.launchSupervisor(arguments: Self.serveArguments(
            folder: layout.root, model: model, idle: idle, owner: Self.longLivedOwner, door: door))
    }

    /// The back-off the last failure left; nil when there is none.
    public func backoff() -> AIVoiceBackoff? {
        (try? Data(contentsOf: layout.backoffFile)).flatMap { try? Self.decoder.decode(AIVoiceBackoff.self, from: $0) }
    }

    public func clearBackoff() {
        try? FileManager.default.removeItem(at: layout.backoffFile)
    }

    /// A claim on `model` while this process waits on it or uses it: the
    /// supervisor will not unload it until `release`, unless an older
    /// claim on another model was waiting first.
    public func hold(_ model: AIVoiceModel, refreshing: Bool = true) -> AIVoiceTicket {
        AIVoiceTicket(layout: layout, model: model, now: clock.now(), refreshing: refreshing)
    }

    /// Whether a claim on another model is served before `ticket`: that
    /// one goes first, so `ticket`'s holder must not start on its model
    /// even when it is loaded now (it is about to be swapped out).
    /// `modelLoaded`: the server says `ticket`'s model is the one loaded,
    /// which wins an exact tie, as it does in the supervisor
    /// (`AIVoiceWaiter.servedBefore`).
    public func isQueuedBehind(_ ticket: AIVoiceTicket, modelLoaded: Bool = false) -> Bool {
        let loaded: Set<AIVoiceModel> = modelLoaded ? [ticket.waiter.model] : []
        return AIVoiceTicket.live(in: layout).contains { waiter in
            waiter.model != ticket.waiter.model && AIVoiceWaiter.servedBefore(waiter, ticket.waiter, loaded: loaded)
        }
    }

    /// "Prepare now" in Settings and on the extension's page: starts the
    /// supervisor at once (clearing a back-off, as `--ai-voice-prepare`
    /// does), and holds a claim on `model` in the background until it is
    /// ready, fails, or the wait runs out, so the model asked for is loaded
    /// even when other requests come meanwhile. A deliberate stop (the
    /// other Vitruvian Speaker chosen, a quit) ends it with that reason,
    /// logged; it does not start the supervisor again (`waitUntilReady`).
    /// Throws what `start` throws.
    @discardableResult
    public func prepareInBackground(model: AIVoiceModel, poll: TimeInterval = 1) throws -> Task<Void, Never> {
        let claim = hold(model)
        do {
            try start(model: model, force: true)
        } catch {
            claim.release()
            throw error
        }
        let runtime = self
        return Task.detached(priority: .utility) {
            defer { claim.release() }
            do {
                _ = try await runtime.waitUntilReady(model: model, poll: poll, force: true, holding: claim, started: true)
            } catch {
                Self.logger.notice("AI voice: Prepare now ended: \(error.localizedDescription, privacy: .public)")
            }
        }
    }

    /// How long to wait for `model`: a few minutes when the runtime is
    /// installed and the model downloaded (loading from the disk takes
    /// seconds), longer only when it must install or download first.
    public func waitLimit(for model: AIVoiceModel) -> TimeInterval {
        isInstalled && modelDownloaded(model) ? Self.loadWait : Self.downloadWait
    }

    public static let loadWait: TimeInterval = 5 * 60
    public static let downloadWait: TimeInterval = 45 * 60

    /// The hidden command line that runs the supervisor.
    public static func serveArguments(folder: URL, model: AIVoiceModel, idle: TimeInterval, owner: Int32?,
                                      door: VitruvianSpeakerProfile.Door = .app) -> [String] {
        var args = [serveFlag, "--folder", folder.path, "--model", model.id, "--idle", String(Int(idle)), "--door", door.rawValue]
        if let owner {
            args += ["--owner", String(owner)]
            if let started = ProcessIdentity.of(owner)?.started { args += ["--owner-started", String(started)] }
        }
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

    /// How many times a wait starts the supervisor again after it went
    /// away unexpectedly (a crash, or a start that never came up).
    public static let unexpectedRestarts = 3

    /// Waits for `model` to be ready, saying what is happening, holding a
    /// claim on it (`ticket`, or one of its own released on return) so the
    /// supervisor loads it even when another process asks for another
    /// model meanwhile. A failure the supervisor reports from now on ends
    /// the wait at once; one left from an earlier run only starts a new
    /// attempt. So does a deliberate stop of a supervisor seen running in
    /// this wait (the other Vitruvian Speaker chosen, a quit or SIGTERM,
    /// the app that started it gone, idle): it ends the wait with that
    /// reason instead of starting it again, which with `force` once
    /// restarted it every 10 s until the time limit. A supervisor that went
    /// away without saying why is started again, at most
    /// `unexpectedRestarts` times. `timeout` defaults to `waitLimit(for:)`.
    /// `started`: the caller already started the supervisor.
    public func waitUntilReady(
        model: AIVoiceModel, timeout: TimeInterval? = nil, poll: TimeInterval = 1, force: Bool = false,
        holding ticket: AIVoiceTicket? = nil, started: Bool = false, progress: @Sendable (String) -> Void = { _ in }
    ) async throws -> URL {
        let began = clock.now()
        let limit = timeout ?? waitLimit(for: model)
        let claim = ticket ?? hold(model)
        defer { if ticket == nil { claim.release() } }
        if !started { try start(model: model, force: force) }
        let deadline = began.addingTimeInterval(limit)
        var lastStart = began
        var restarts = 0
        var sawAlive = false
        var said = ""
        while clock.now() < deadline {
            if let url = await readyServer(for: model), !isQueuedBehind(claim, modelLoaded: true) { return url }
            let alive = supervisorAlive
            if alive { sawAlive = true }
            let now = status()
            if Self.isFreshFailure(now, since: began) { throw AIVoiceError.notReady(now.line) }
            // One seen running in this wait stopped on purpose: that is the
            // answer, not a reason to start another.
            if !alive, sawAlive, let reason = Self.deliberateStop(statusFile(), since: began) {
                throw AIVoiceError.notReady("The AI voice stopped: \(reason)")
            }
            if now.line != said {
                said = now.line
                progress(said)
            }
            // It went away without saying why (or never came up): start it
            // again, a few times at most, giving a new one time to take its
            // lock first.
            if !alive, clock.now().timeIntervalSince(lastStart) > 10 {
                guard restarts < Self.unexpectedRestarts else {
                    throw AIVoiceError.notReady(
                        "The AI voice did not stay running after \(restarts) restarts; see \(layout.serverLog.path)")
                }
                try start(model: model, force: force)
                restarts += 1
                sawAlive = false
                lastStart = clock.now()
            }
            try await clock.sleep(poll)
        }
        throw AIVoiceError.timedOut
    }

    /// The reason a supervisor gave when it stopped on purpose since
    /// `start`: it left `idle` (or `not_installed`, stopped while
    /// installing) with its reason. nil for anything else, such as a crash,
    /// which leaves the last `preparing` or `ready` behind.
    public static func deliberateStop(_ file: AIVoiceStatus?, since start: Date) -> String? {
        guard let file, file.phase == .idle || file.phase == .notInstalled,
              file.updated >= start.addingTimeInterval(-1) else { return nil }
        return file.detail ?? "it was stopped"
    }

    /// A failure written since `start`: it is about this attempt.
    public static func isFreshFailure(_ status: AIVoiceStatus, since start: Date) -> Bool {
        status.phase == .failed && status.updated >= start.addingTimeInterval(-1)
    }

    /// Stops the supervisor, which stops the server.
    public func stop() {
        stop(readingArguments: AIVoiceSupervisor.processArguments)
    }

    /// `stop()`, reading a process's command line with `readingArguments`:
    /// a test's stand-in for a process that has the supervisor's.
    func stop(readingArguments: (Int32) -> [String]?) {
        guard supervisorAlive else { return }
        let recorded = (try? String(contentsOf: layout.supervisorPIDFile, encoding: .utf8))
            .flatMap { Int32($0.trimmingCharacters(in: .whitespacesAndNewlines)) }
        guard let pid = recorded ?? serverRecord()?.supervisorPID, pid > 1,
              Self.isOurSupervisor(arguments: readingArguments(pid), layout: layout) else { return }
        kill(pid, SIGTERM)
    }

    /// Whether `arguments` (a process's command line) are this folder's
    /// supervisor: the serve flag, with this folder after `--folder`. The
    /// id in `supervisor.pid` may belong to another program by now.
    public static func isOurSupervisor(arguments: [String]?, layout: AIVoiceLayout) -> Bool {
        guard let arguments, arguments.contains(serveFlag),
              let at = arguments.firstIndex(of: "--folder"), at + 1 < arguments.count else { return false }
        return arguments[at + 1] == layout.root.path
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
        // A cancellation can land before the process starts: then it is
        // never started; one that lands after is a terminate.
        let state = ProcessStart()
        return try await withThrowingTaskGroup(of: Int32.self) { group in
            group.addTask {
                try await withTaskCancellationHandler {
                    try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Int32, Error>) in
                        process.terminationHandler = { cont.resume(returning: $0.terminationStatus) }
                        guard state.begin() else {
                            process.terminationHandler = nil
                            cont.resume(throwing: CancellationError())
                            return
                        }
                        do { try process.run() } catch {
                            process.terminationHandler = nil
                            cont.resume(throwing: error)
                        }
                        if state.started() { process.terminate() }
                    }
                } onCancel: {
                    if state.cancel(), process.isRunning { process.terminate() }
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

    /// Whether the process may start, and whether a cancellation came.
    private final class ProcessStart: @unchecked Sendable {
        private let lock = NSLock()
        private var cancelled = false
        private var running = false

        /// False when cancelled already: do not start it.
        func begin() -> Bool { lock.withLock { !cancelled } }

        /// It started: true when a cancellation came meanwhile (stop it).
        func started() -> Bool {
            lock.withLock {
                running = true
                return cancelled
            }
        }

        /// A cancellation: true when it is running (stop it).
        func cancel() -> Bool {
            lock.withLock {
                cancelled = true
                return running
            }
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
    ///
    /// `reapChild` reaps one child, waiting or not; a test gives one that
    /// never finds the child without waiting, which macOS sometimes does
    /// just after reporting the exit.
    static func spawn(
        program: String, arguments: [String],
        reapChild: @escaping @Sendable (_ child: pid_t, _ wait: Bool) -> pid_t = SupervisorLauncher.reapChild,
        onExit: @escaping @Sendable () -> Void = {}
    ) throws -> pid_t {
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
        // `wait` false checks without waiting. The exit event waits: macOS
        // can report the exit a moment before the child can be reaped, and a
        // check then finds nothing, with no second event to try again. Once
        // in a few hundred exits under load the supervisor was never reaped
        // and its exit never seen. The child has exited by then, so the wait
        // is short.
        let reap: @Sendable (_ wait: Bool) -> Void = { wait in
            guard reapChild(child, wait) == child else { return }
            // Only this child's own source: once reaped, its id can be
            // given to a new child at once, with a source of its own.
            watches.lock.withLock {
                if watches.sources[child] === source { watches.sources.removeValue(forKey: child) }
            }
            source.cancel()
            onExit()
        }
        source.setEventHandler { reap(true) }
        watches.lock.withLock { watches.sources[child] = source }
        source.resume()
        // It may have ended before the source was watching; waitpid reaps
        // it once, so only one of these goes on to `onExit`.
        reap(false)
        return child
    }

    /// Reaps `child` once: `waitpid`, retried when a signal interrupts it.
    /// Returns `child` when it was reaped now.
    static func reapChild(_ child: pid_t, wait: Bool) -> pid_t {
        var status: Int32 = 0
        var reaped = waitpid(child, &status, wait ? 0 : WNOHANG)
        while reaped == -1 && errno == EINTR { reaped = waitpid(child, &status, wait ? 0 : WNOHANG) }
        return reaped
    }
}
