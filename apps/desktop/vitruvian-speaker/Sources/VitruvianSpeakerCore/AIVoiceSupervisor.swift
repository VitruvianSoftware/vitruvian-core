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
        /// The model last asked for (`wanted-model`): loaded when nobody
        /// is waiting.
        public var wanted: AIVoiceModel
        /// The live claims (`AIVoiceTicket`), earliest first.
        public var waiters: [AIVoiceWaiter]
        public var stopRequested: String?

        public init(now: Date, lastUsed: Date? = nil, pythonRunning: Bool = true, ownerAlive: Bool? = nil,
                    chosen: VitruvianSpeakerProfile.Door? = nil, wanted: AIVoiceModel, waiters: [AIVoiceWaiter] = [],
                    stopRequested: String? = nil) {
            self.now = now
            self.lastUsed = lastUsed
            self.pythonRunning = pythonRunning
            self.ownerAlive = ownerAlive
            self.chosen = chosen
            self.wanted = wanted
            self.waiters = waiters
            self.stopRequested = stopRequested
        }
    }

    public let policy: AIVoiceIdlePolicy
    public let door: VitruvianSpeakerProfile.Door
    public let started: Date
    public private(set) var loaded: Set<AIVoiceModel> = []
    public private(set) var warming: AIVoiceModel?
    /// When the model in memory finished loading: the idle clock starts
    /// there, so installing and downloading never count as idle time.
    public private(set) var readySince: Date?
    /// The last tick that saw a live claim: an announcement holds one until
    /// it has finished speaking, however it ended, so the idle time counts
    /// from there and not from the last "used" mark, which an announcement
    /// that failed or was cut off never wrote at its end.
    public private(set) var lastClaimSeen: Date?
    public private(set) var stopped: Action?

    public init(policy: AIVoiceIdlePolicy, door: VitruvianSpeakerProfile.Door, started: Date) {
        self.policy = policy
        self.door = door
        self.started = started
    }

    /// What to do now.
    public mutating func tick(_ inputs: Inputs) -> [Action] {
        guard stopped == nil else { return [] }
        if !inputs.waiters.isEmpty { lastClaimSeen = inputs.now }
        if let reason = inputs.stopRequested { return [stop(reason, failed: false)] }
        if !inputs.pythonRunning { return [stop("the speech server stopped unexpectedly", failed: true)] }
        if inputs.ownerAlive == false { return [stop("the app that started it quit", failed: false)] }
        if let chosen = inputs.chosen, chosen != door {
            return [stop("the other Vitruvian Speaker is the one in use", failed: false)]
        }
        // Someone waiting (a first download can take longer than the idle
        // time) or speaking is use, and so is a model still loading
        // ("Prepare now" holds no process open while it downloads). The
        // idle time counts from the latest of the last use, the last claim
        // seen, and the moment the model became ready.
        let used = [inputs.lastUsed, lastClaimSeen].compactMap { $0 }.max()
        if inputs.waiters.isEmpty, warming == nil,
           policy.shouldStop(lastActivity: policy.lastActivity(used: used, started: readySince ?? started),
                             now: inputs.now) {
            return [stop("not used for \(Int(policy.idle / 60)) minutes", failed: false)]
        }
        let next = Self.next(loaded: loaded, wanted: inputs.wanted, waiters: inputs.waiters)
        guard warming == nil, !loaded.contains(next) else { return [] }
        warming = next
        return [.warm(next, unload: loaded.sorted { $0.rawValue < $1.rawValue })]
    }

    /// The model to have loaded. With nobody waiting, the one last asked
    /// for. Otherwise the earliest claim's model, first come first served:
    /// a loaded model stays while a claim on it is older than every claim
    /// on another model (a design or a speech in progress is not cut off),
    /// but claims on it that came after an older waiter do not keep it, so
    /// a stream of newer requests for the loaded model never starves that
    /// waiter. A client does not start on a loaded model while an older
    /// claim on another model waits (`AIVoiceRuntime.isQueuedBehind`), so
    /// it is not using the model when it is swapped out. Claims are
    /// ordered to the fraction of a second, and an exact tie goes to the
    /// loaded model (`AIVoiceWaiter.servedBefore`): a model in use is never
    /// swapped out for a tie.
    public static func next(loaded: Set<AIVoiceModel>, wanted: AIVoiceModel, waiters: [AIVoiceWaiter]) -> AIVoiceModel {
        waiters.min(by: { AIVoiceWaiter.servedBefore($0, $1, loaded: loaded) })?.model ?? wanted
    }

    /// `model` was unloaded from the server.
    public mutating func unloaded(_ model: AIVoiceModel) {
        loaded.remove(model)
    }

    /// `model` loaded at `now`: it is the one in memory, and the idle
    /// clock starts.
    public mutating func warmed(_ model: AIVoiceModel, at now: Date) {
        if warming == model { warming = nil }
        loaded = [model]
        readySince = now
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
        /// When `owner` started, as the app that launched this read it
        /// (`--owner-started`): an owner that quit before this supervisor
        /// looked, its id taken by another program, is still told apart.
        public var ownerStarted: Double?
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
                guard ["--folder", "--model", "--idle", "--owner", "--owner-started", "--door"].contains(args[i]),
                      values[args[i]] == nil else { return nil }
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
            if let started = values["--owner-started"] {
                guard options.owner != nil, let seconds = Double(started), seconds > 0 else { return nil }
                options.ownerStarted = seconds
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
    /// How long loading the listen-back check may hold up a cold start.
    public static let checkerLoadBound: TimeInterval = 10
    /// How often the loop looks again.
    public static let tick: TimeInterval = 1

    let options: Options
    let layout: AIVoiceLayout
    let installer: AIVoiceInstaller
    let runtime: AIVoiceRuntime
    let http: AIVoiceHTTP
    let doorFile: DoorFile
    let servers: AIVoiceServerLaunching
    let clock: AIVoiceClock
    let links: AIVoiceSocketLinks
    let watchesSignals: Bool
    let log: @Sendable (String) -> Void
    /// Whether to load the listen-back check (`AIVoiceListenBack`) beside
    /// the voice model: on a Mac with the memory for it.
    let listenBack: Bool
    /// Runs the check's first download, in the runtime's Python.
    let runner: AIVoiceProcessRunning
    /// The environment the server and the download run in, and that says
    /// where Hugging Face's cache is.
    let environment: [String: String]
    /// How long loading the check may hold up the voice on a cold start.
    let checkerLoadBoundSeconds: TimeInterval

    /// The app that started it (`--owner`), as it was when this
    /// supervisor started: a later process given the same id is not it.
    private let owner: ProcessIdentity?

    private let lock = NSLock()
    private var stopReason: String?
    private var core: AIVoiceSupervisorCore
    private var warmTask: Task<Void, Never>?
    /// Downloading (the first time) and loading the listen-back check; set
    /// once per server, after the first voice model is ready.
    private var checkerTask: Task<Void, Never>?
    /// Whether loading the check before the first voice model was tried
    /// (`loadCheckBeforeVoice`), and whether it loaded then.
    private var checkerTriedEarly = false
    private var checkerLoadedEarly = false
    /// Set as the server stops: no check is started after it.
    private var checkerClosed = false
    /// Where `server.log` ended when this server started: a failure is
    /// explained only from what this server wrote.
    private var logStart: UInt64 = 0

    /// `servers`, `installer`, `clock`, `links`, `watchesSignals`, `runner`
    /// and `environment` are for tests: a stand-in server process, an
    /// install already done, a loop that does not wait in real time, scratch
    /// link folders, no signal handlers taken from the test process, a
    /// stand-in for the check's download, and a scratch download cache.
    public init(options: Options, http: AIVoiceHTTP? = nil, doorFile: DoorFile = DoorFile(),
                installer: AIVoiceInstaller? = nil, servers: AIVoiceServerLaunching = PythonServerLauncher(),
                clock: AIVoiceClock = .system, links: AIVoiceSocketLinks = .standard, watchesSignals: Bool = true,
                listenBack: Bool = AIVoiceListenBack.fits(), runner: AIVoiceProcessRunning = SystemProcessRunner(),
                environment: [String: String] = ProcessInfo.processInfo.environment,
                checkerLoadBound: TimeInterval = AIVoiceSupervisor.checkerLoadBound,
                log: @escaping @Sendable (String) -> Void = { AIVoiceRuntime.logger.notice("\($0, privacy: .public)") }) {
        self.options = options
        self.layout = AIVoiceLayout(root: options.folder)
        self.installer = installer ?? AIVoiceInstaller(layout: layout)
        let http = http ?? UnixSocketHTTP(layout: layout)
        self.runtime = AIVoiceRuntime(layout: layout, door: options.door, http: http, environment: environment, clock: clock)
        self.http = http
        self.doorFile = doorFile
        self.servers = servers
        self.clock = clock
        self.links = links
        self.watchesSignals = watchesSignals
        self.listenBack = listenBack
        self.runner = runner
        self.environment = environment
        self.checkerLoadBoundSeconds = checkerLoadBound
        self.log = log
        self.core = AIVoiceSupervisorCore(policy: AIVoiceIdlePolicy(idle: options.idle), door: options.door, started: clock.now())
        self.owner = options.owner.flatMap { pid in
            options.ownerStarted.map { ProcessIdentity(pid: pid, started: $0) } ?? ProcessIdentity.of(pid)
        }
    }

    /// Whether the app that started it is still running; nil when no app
    /// did. Gone already at the start is gone.
    var ownerAlive: Bool? {
        guard options.owner != nil else { return nil }
        return owner?.isRunning ?? false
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
        let signals = watchesSignals ? watchSignals() : []
        defer { signals.forEach { $0.cancel() } }
        // Links to a socket folder that is gone (a data folder deleted) are
        // swept now; this runtime's own link goes when it stops.
        for removed in links.sweepDangling() { log("AI voice: removed the stale socket link \(removed).") }
        defer { links.remove(linkTo: layout.socketFolder) }

        write(.preparing, "Starting")
        if !installer.isInstalled {
            write(.preparing, "Installing the AI voice (first time only; a few minutes)")
            log("AI voice: installing into \(layout.root.path).")
            let finished = DoneBox()
            let installer = self.installer
            let say: @Sendable (String) -> Void = { [weak self] step in self?.write(.preparing, step) }
            let install = Task {
                defer { finished.set() }
                try await installer.install(progress: say)
            }
            // A quit, or the app that asked going away, stops the install too.
            while !finished.done {
                if ownerAlive == false { requestStop("the app that started it quit") }
                if stopping != nil { install.cancel() }
                try? await clock.sleep(0.25)
            }
            do {
                try await install.value
            } catch {
                if let reason = stopping {
                    write(.notInstalled, reason)
                    return 0
                }
                log("AI voice: install failed: \(error.localizedDescription)")
                return fail(error.localizedDescription)
            }
        }
        stopStaleServer()

        do {
            try Self.prepareSocketFolder(layout)
            try Data(AIVoiceLauncher.script.utf8).write(to: layout.launcherFile, options: .atomic)
        } catch {
            return fail("could not prepare the speech server: \(error.localizedDescription)")
        }
        let env = Self.serverEnvironment(environment)
        logStart = ((try? fm.attributesOfItem(atPath: layout.serverLog.path))?[.size] as? NSNumber)?.uint64Value ?? 0
        let python: AIVoiceServerProcess
        do {
            python = try servers.launch(layout: layout, arguments: Self.serverArguments(layout: layout, parent: getpid()),
                                        environment: env)
        } catch {
            return fail("the speech server did not start: \(error.localizedDescription)")
        }
        let record = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: python.pid, started: clock.now(),
                                         pythonStarted: ProcessIdentity.of(python.pid)?.started)
        try? AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile, options: .atomic)
        log("AI voice: speech server starting on \(layout.socketFolder.path) (pid \(python.pid)).")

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
        lock.withLock { warmTask }?.cancel()
        lock.withLock { () -> Task<Void, Never>? in
            checkerClosed = true
            return checkerTask
        }?.cancel()
        python.stop()
        try? fm.removeItem(at: layout.serverFile)
        guard case .stop(let reason, let failed) = outcome else { return 0 }
        log("AI voice: speech server stopped (\(reason)).")
        // A failure stays the status, with its reason, for Settings and for
        // anyone waiting on it, and holds off the next start for a while.
        if failed { return fail(reason) }
        write(.idle, reason)
        return 0
    }

    /// A failure: the status says why, and the next start waits out a
    /// back-off (`AIVoiceBackoff`). Exit status 1.
    private func fail(_ reason: String) -> Int32 {
        let backoff = AIVoiceBackoff.after(runtime.backoff(), reason: reason, now: clock.now())
        try? AIVoiceRuntime.encoder.encode(backoff).write(to: layout.backoffFile, options: .atomic)
        write(.failed, reason)
        return 1
    }

    /// The server's command line: the launcher, on the socket folder,
    /// watching this process.
    public static func serverArguments(layout: AIVoiceLayout, parent: Int32) -> [String] {
        ["-I", layout.launcherFile.path] + AIVoiceLauncher.arguments(socketFolder: layout.socketFolder, parent: parent)
    }

    // MARK: The loop

    private func supervise(python: AIVoiceServerProcess) async -> AIVoiceSupervisorCore.Action {
        while true {
            let used = (try? FileManager.default.attributesOfItem(atPath: layout.activityFile.path))?[.modificationDate] as? Date
            let wanted = (try? String(contentsOf: layout.wantedModelFile, encoding: .utf8))
                .flatMap { AIVoiceModel(rawValue: $0.trimmingCharacters(in: .whitespacesAndNewlines)) } ?? options.model
            let inputs = AIVoiceSupervisorCore.Inputs(
                now: clock.now(), lastUsed: used, pythonRunning: python.isRunning,
                ownerAlive: ownerAlive, chosen: doorFile.read()?.chosen,
                wanted: wanted, waiters: AIVoiceTicket.live(in: layout), stopRequested: stopping)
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
            try? await clock.sleep(Self.tick)
        }
    }

    /// Unloads `unload`, then loads `model`, in the background.
    private func startWarm(_ model: AIVoiceModel, unloading unload: [AIVoiceModel]) {
        write(.preparing, runtime.modelDownloaded(model)
            ? "Loading the voice model"
            : "Downloading the voice model (about 2.3 GB, first time only)")
        log("AI voice: loading \(model.id)\(unload.isEmpty ? "" : ", unloading \(unload.map(\.id).joined(separator: ", "))").")
        let http = self.http
        let layout = self.layout
        let logStart = self.logStart
        let clock = self.clock
        let task = Task { [weak self] in
            if let self, self.claimEarlyCheck(before: model) {
                await self.loadCheckBeforeVoice()
                // Stopped meanwhile: load nothing more.
                if Task.isCancelled { return }
            }
            let began = clock.now()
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
                    throw AIVoiceError.server(Self.loadFailure(code: code, body: data, serverLog: layout.serverLog, from: logStart))
                }
                guard let self else { return }
                self.lock.withLock { self.core.warmed(model, at: clock.now()) }
                self.runtime.clearBackoff()
                self.log(String(format: "AI voice: %@ ready after %.1f s.", model.id, clock.now().timeIntervalSince(began)))
                self.write(.ready, nil)
                self.startChecker()
            } catch {
                guard let self, !Task.isCancelled else { return }
                // The server's own reason, without "The AI voice server failed".
                let reason: String
                if case AIVoiceError.server(let why) = error { reason = why } else { reason = error.localizedDescription }
                self.log("AI voice: loading \(model.id) failed: \(reason)")
                _ = self.lock.withLock { self.core.warmFailed(model, reason: reason) }
            }
        }
        lock.withLock { warmTask = task }
    }

    /// Whether to load the listen-back check now, before the first voice
    /// model: once per server, on a Mac with the memory for it, when it and
    /// that voice model are both already on the disk (a voice still to
    /// download can take minutes, with the check held in memory all that
    /// time, so then the check loads after the voice as before). A client starts on the voice the moment the
    /// server lists it (`AIVoiceRuntime.readyServer`), so a check loaded
    /// after the voice misses the announcement that woke the server: it
    /// played whole, unchecked (2026-12-14, twice in one day). A first
    /// download still happens after the voice is ready (`startChecker`):
    /// it can take minutes, and no announcement waits on it.
    private func claimEarlyCheck(before model: AIVoiceModel) -> Bool {
        guard listenBack, runtime.listenBackDownloaded(), runtime.modelDownloaded(model) else { return false }
        return lock.withLock {
            guard !checkerTriedEarly, checkerTask == nil, !checkerClosed, stopReason == nil else { return false }
            checkerTriedEarly = true
            return true
        }
    }

    /// Loads the check, waiting at most `checkerLoadBoundSeconds` for it
    /// (about a second on the dev Mac). One that fails or takes longer is
    /// logged and left: the voice loads, the first announcement plays
    /// unchecked as it did before, and `startChecker` tries again once the
    /// voice is free.
    private func loadCheckBeforeVoice() async {
        let began = clock.now()
        var request = URLRequest(url: Self.modelURL(id: AIVoiceListenBack.modelID), timeoutInterval: checkerLoadBoundSeconds)
        request.httpMethod = "POST"
        do {
            let (data, code) = try await http.send(request)
            guard code == 200 else {
                throw AIVoiceError.server(Self.loadFailure(code: code, body: data, serverLog: layout.serverLog, from: logStart))
            }
            lock.withLock { checkerLoadedEarly = true }
            log(String(format: "AI voice: the listen-back check is ready after %.1f s, before the voice model.",
                       clock.now().timeIntervalSince(began)))
        } catch {
            guard !Task.isCancelled else { return }
            let reason: String
            if case AIVoiceError.server(let why) = error { reason = why } else { reason = error.localizedDescription }
            let waited = String(format: "%.1f", clock.now().timeIntervalSince(began))
            log("AI voice: the listen-back check did not load before the voice model after \(waited) s (\(reason)); "
                + "the first announcement plays unchecked, and the check is tried again once the voice is free.")
        }
    }

    /// Once per server, after the first voice model is ready, unless the
    /// check already loaded before it (`loadCheckBeforeVoice`): downloads
    /// the listen-back check the first time (in a process of its own, so the
    /// server goes on speaking meanwhile: loading a model that is not on the
    /// disk would hold up every request until the download ended), then
    /// loads it beside the voice model. Its failure is logged and changes
    /// nothing else: announcements play unchecked, as before.
    private func startChecker() {
        guard listenBack, !lock.withLock({ checkerLoadedEarly }) else { return }
        let http = self.http
        let layout = self.layout
        let runner = self.runner
        let clock = self.clock
        let environment = Self.serverEnvironment(self.environment)
        let downloaded = runtime.listenBackDownloaded()
        // Made under the same lock that a stop takes, so a stop either sees
        // this task (and cancels it) or this never starts it.
        lock.withLock {
            guard checkerTask == nil, !checkerClosed, stopReason == nil else { return }
            checkerTask = Task { [weak self] in
                let began = clock.now()
                do {
                    if !downloaded {
                        try Task.checkCancellation()
                        self?.write(.ready, "downloading the listen-back check (\(AIVoiceListenBack.downloadNote))")
                        self?.log("AI voice: downloading the listen-back check \(AIVoiceListenBack.modelID).")
                        let status = try await runner.run(
                            layout.python, Self.checkerDownloadArguments, environment: environment,
                            workingDirectory: layout.root, log: layout.listenBackLog, timeout: Self.warmTimeout)
                        guard status == 0 else {
                            throw AIVoiceError.server("its download exited with \(status); see \(layout.listenBackLog.path)")
                        }
                    }
                    // Loading takes the server about a second, during which it
                    // answers nothing else: wait until no announcement is
                    // waiting on the voice or speaking in it.
                    while !AIVoiceTicket.live(in: layout).isEmpty {
                        try await clock.sleep(Self.tick)
                    }
                    try Task.checkCancellation()
                    // An earlier load that ran past its bound may have
                    // finished on the server after all: it is not loaded twice.
                    if await Self.isListed(AIVoiceListenBack.modelID, http: http) {
                        self?.log("AI voice: the listen-back check is ready (it finished loading after its bound).")
                        return
                    }
                    var request = URLRequest(url: Self.modelURL(id: AIVoiceListenBack.modelID), timeoutInterval: 5 * 60)
                    request.httpMethod = "POST"
                    let (data, code) = try await http.send(request)
                    guard code == 200 else {
                        throw AIVoiceError.server(Self.loadFailure(code: code, body: data, serverLog: layout.serverLog))
                    }
                    guard let self, !Task.isCancelled else { return }
                    self.log(String(format: "AI voice: the listen-back check is ready after %.1f s.", clock.now().timeIntervalSince(began)))
                    if !downloaded, self.runtime.statusFile()?.phase == .ready { self.write(.ready, nil) }
                } catch {
                    guard let self, !Task.isCancelled else { return }
                    let reason: String
                    if case AIVoiceError.server(let why) = error { reason = why } else { reason = error.localizedDescription }
                    self.log("AI voice: the listen-back check did not load (\(reason)); announcements play unchecked.")
                    if !downloaded, self.runtime.statusFile()?.phase == .ready { self.write(.ready, nil) }
                }
            }
        }
    }

    /// The runtime's Python, asked to fetch the check at its pinned
    /// revision exactly as the server would (`get_model_path`), into the
    /// same Hugging Face cache.
    static let checkerDownloadArguments = [
        "-I", "-c",
        "import sys; from mlx_audio.utils import get_model_path; get_model_path(sys.argv[1], revision=sys.argv[2])",
        AIVoiceListenBack.modelID, AIVoiceListenBack.revision,
    ]

    /// The environment the server and the check's download run with.
    static func serverEnvironment(_ base: [String: String]) -> [String: String] {
        var env = base
        env["PYTHONUNBUFFERED"] = "1"
        env["HF_HUB_DISABLE_TELEMETRY"] = "1"
        return env
    }

    /// Why a load failed, in words a person can act on. The server's own
    /// answer when it says more than its status (`{"detail": ...}`, or
    /// text other than the stock "Internal Server Error"); otherwise the
    /// last error this server wrote to `server.log` (from `offset` on: a
    /// failure of an earlier run is not this one's), such as a Python
    /// exception's last line; and only then the bare status.
    public static func loadFailure(code: Int, body: Data, serverLog: URL, from offset: UInt64 = 0) -> String {
        let text = String(decoding: body.prefix(2_000), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        if let json = try? JSONSerialization.jsonObject(with: body) as? [String: Any] {
            for key in ["detail", "error", "message"] {
                if let said = json[key] as? String, !said.isEmpty { return "HTTP \(code): \(clipped(said))" }
                if let said = (json[key] as? [String: Any])?["message"] as? String, !said.isEmpty {
                    return "HTTP \(code): \(clipped(said))"
                }
            }
        }
        let stock = HTTPURLResponse.localizedString(forStatusCode: code).lowercased()
        let saysNothing = text.isEmpty || text.lowercased() == stock || text.lowercased() == "internal server error"
            || text.hasPrefix("{")
        if !saysNothing { return "HTTP \(code): \(clipped(text))" }
        if let line = lastError(inLog: serverLog, from: offset) { return "HTTP \(code): \(line)" }
        return "HTTP \(code): \(text.isEmpty ? stock : clipped(text)); see \(serverLog.path)"
    }

    /// The last line in the log's tail (from `offset`) that names an error:
    /// a Python exception's last line (`ValueError: ...`,
    /// `huggingface_hub.errors.LocalEntryNotFoundError: ...`), else an
    /// `ERROR` line that is not uvicorn's "Exception in ASGI application".
    static func lastError(inLog url: URL, from offset: UInt64) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        let end = (try? handle.seekToEnd()) ?? 0
        let start = max(offset <= end ? offset : 0, end > 64 * 1024 ? end - 64 * 1024 : 0)
        try? handle.seek(toOffset: start)
        guard let data = try? handle.readToEnd() else { return nil }
        let lines = String(decoding: data, as: UTF8.self)
            .replacingOccurrences(of: "\u{1B}\\[[0-9;]*m", with: "", options: .regularExpression)
            .components(separatedBy: .newlines)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
        let exception = #"^[A-Za-z_][A-Za-z0-9_.]*(Error|Exception|Interrupt|Exit|Warning)(:.*)?$"#
        if let line = lines.last(where: { $0.range(of: exception, options: .regularExpression) != nil }) {
            return clipped(line)
        }
        if let line = lines.last(where: { $0.hasPrefix("ERROR") && !$0.contains("Exception in ASGI application") }) {
            return clipped(line)
        }
        return nil
    }

    private static func clipped(_ text: String) -> String {
        let one = text.replacingOccurrences(of: "\n", with: " ")
        return one.count > 300 ? String(one.prefix(300)) + "…" : one
    }

    /// Whether the server lists `id` as loaded (`GET /v1/models`).
    static func isListed(_ id: String, http: AIVoiceHTTP) async -> Bool {
        var request = URLRequest(url: AIVoiceServerRecord.baseURL.appendingPathComponent("v1/models"), timeoutInterval: 5)
        request.httpMethod = "GET"
        guard let (data, code) = try? await http.send(request), code == 200,
              let loaded = AIVoiceRuntime.loadedModels(data) else { return false }
        return loaded.contains(id)
    }

    private func markUnloaded(_ model: AIVoiceModel) {
        lock.withLock { core.unloaded(model) }
    }

    /// `/v1/models?model_name=<id>`: POST loads it, DELETE unloads it.
    public static func modelURL(_ model: AIVoiceModel) -> URL { modelURL(id: model.id) }

    public static func modelURL(id: String) -> URL {
        var components = URLComponents(url: AIVoiceServerRecord.baseURL.appendingPathComponent("v1/models"),
                                       resolvingAgainstBaseURL: false)!
        components.queryItems = [URLQueryItem(name: "model_name", value: id)]
        return components.url!
    }

    private func waitForServer(python: AIVoiceServerProcess) async -> Bool {
        let deadline = clock.now().addingTimeInterval(Self.startTimeout)
        while clock.now() < deadline, python.isRunning, stopping == nil {
            var request = URLRequest(url: AIVoiceServerRecord.baseURL, timeoutInterval: 2)
            request.httpMethod = "GET"
            if let (_, code) = try? await http.send(request), code == 200 { return true }
            try? await clock.sleep(0.5)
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
    /// this runtime's launcher and socket folder, and it started when the
    /// record says (a record from before releases wrote the start goes by
    /// the command line alone). A reused id is left alone.
    ///
    /// `readingArguments` reads a process's command line; a test gives a
    /// stand-in for a process that has the server's.
    func stopStaleServer(readingArguments: (Int32) -> [String]? = AIVoiceSupervisor.processArguments) {
        guard let record = runtime.serverRecord() else { return }
        if Self.isAlive(record.pythonPID),
           record.pythonStarted.map({ ProcessIdentity.of(record.pythonPID)?.started == $0 }) ?? true,
           Self.isOurServer(arguments: readingArguments(record.pythonPID), layout: layout) {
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

    /// The server, for the exit handler: an `exit()` that is not this
    /// class's own (the command line's time limit) still stops it. Kept
    /// with its start, so a server that already ended (and was reaped, its
    /// id free for another program) is not "stopped" by signalling
    /// whatever has its id now.
    nonisolated(unsafe) private static var child: ProcessIdentity?
    nonisolated(unsafe) private static var exitHookInstalled = false

    static func rememberChild(_ pid: Int32) {
        rememberChild(ProcessIdentity.of(pid))
    }

    /// `rememberChild(_:)` by identity: a test's, to name a process as it
    /// was at some earlier start.
    static func rememberChild(_ identity: ProcessIdentity?) {
        child = identity
        if identity != nil, !exitHookInstalled {
            exitHookInstalled = true
            atexit { AIVoiceSupervisor.exitCleanup() }
        }
    }

    /// Stops the remembered server, if it is still that server: run at
    /// `exit()`.
    static func exitCleanup() {
        if let child, child.isRunning { kill(child.pid, SIGTERM) }
        child = nil
    }

    static func terminate(_ process: Process) {
        guard process.isRunning else { return }
        let identity = ProcessIdentity.of(process.processIdentifier)
        process.terminate()
        let deadline = Date().addingTimeInterval(5)
        while process.isRunning, Date() < deadline { usleep(100_000) }
        // Still that same server: it may have ended and been reaped just now,
        // its id free for another program.
        if process.isRunning, let identity, identity.isRunning { kill(identity.pid, SIGKILL) }
    }

    /// Whether a process of ours has `pid` and is running: one this user may
    /// signal, and not a zombie (ended, only waiting to be reaped). EPERM
    /// ("not yours") is someone else's process, so not the one we mean,
    /// though it may hold an id one of ours once had.
    public static func isAlive(_ pid: Int32) -> Bool {
        kill(pid, 0) == 0 && ProcessIdentity.of(pid) != nil
    }
}

// MARK: - The server process

/// The running speech server, as the supervisor sees it.
public protocol AIVoiceServerProcess: AnyObject, Sendable {
    var pid: Int32 { get }
    var isRunning: Bool { get }
    /// Stops it: asks, waits up to five seconds, then kills it.
    func stop()
}

/// Starts the speech server.
public protocol AIVoiceServerLaunching: Sendable {
    func launch(layout: AIVoiceLayout, arguments: [String], environment: [String: String]) throws -> AIVoiceServerProcess
}

/// The runtime's Python with the launcher, its output appended to
/// `server.log`. Remembered for the exit handler until it is stopped.
public struct PythonServerLauncher: AIVoiceServerLaunching {
    public init() {}

    public func launch(layout: AIVoiceLayout, arguments: [String], environment: [String: String]) throws -> AIVoiceServerProcess {
        let python = Process()
        python.executableURL = layout.python
        python.arguments = arguments
        python.currentDirectoryURL = layout.root
        python.environment = environment
        python.standardInput = FileHandle.nullDevice
        let logHandle = SystemProcessRunner.appendHandle(layout.serverLog)
        python.standardOutput = logHandle ?? FileHandle.nullDevice
        python.standardError = logHandle ?? FileHandle.nullDevice
        try python.run()
        AIVoiceSupervisor.rememberChild(python.processIdentifier)
        return PythonServer(python)
    }
}

final class PythonServer: AIVoiceServerProcess, @unchecked Sendable {
    private let process: Process

    init(_ process: Process) { self.process = process }

    var pid: Int32 { process.processIdentifier }
    var isRunning: Bool { process.isRunning }

    func stop() {
        AIVoiceSupervisor.terminate(process)
        AIVoiceSupervisor.rememberChild(0)
    }
}
