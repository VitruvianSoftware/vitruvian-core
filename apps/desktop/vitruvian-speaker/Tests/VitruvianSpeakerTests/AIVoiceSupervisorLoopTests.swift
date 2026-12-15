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
import Testing
@testable import VitruvianSpeakerCore

// The AI voice's second QA round (PR #5639): every waiter gets its model
// when requests cross, a cancel that stays a cancel through the socket, a
// failed load that says why, a back-off after a failure, the supervisor's
// loop run end to end against a stand-in server process and server, and
// its socket links cleaned up. Nothing starts Python; no wait here is
// measured against the wall clock.

private func scratch() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("aivl-\(UUID().uuidString.prefix(8))", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private final class CountingLauncher: AIVoiceLaunching, @unchecked Sendable {
    private let lock = NSLock()
    private var _count = 0
    var count: Int { lock.withLock { _count } }
    func launchSupervisor(arguments: [String]) throws { lock.withLock { _count += 1 } }
}

private struct NoServerHere: AIVoiceHTTP {
    func send(_ request: URLRequest) async throws -> (Data, Int) { throw URLError(.cannotConnectToHost) }
}

/// mlx-audio's server as the supervisor uses it: `GET /` answers, POST
/// and DELETE on `/v1/models?model_name=` load and unload, `GET /v1/models`
/// lists what is loaded. Loading a model in `failing` answers as the real
/// server does on an exception: a bare 500 "Internal Server Error". The
/// first load of a model in `slowOnce` takes longer than the request
/// allows: it answers nothing, and the request times out. One in
/// `slowButLoadsOnce` times out too, but the server goes on and loads it,
/// as mlx-audio does when the client hangs up mid-load.
private final class StandInModelServer: AIVoiceHTTP, @unchecked Sendable {
    private let lock = NSLock()
    private var loaded: [String] = []
    private var _calls: [String] = []
    private var slow: Set<String>
    private var slowButLoads: Set<String>
    let failing: Set<AIVoiceModel>
    let failingIDs: Set<String>

    init(failing: Set<AIVoiceModel> = [], failingIDs: Set<String> = [], slowOnce: Set<String> = [],
         slowButLoadsOnce: Set<String> = [], loaded: [AIVoiceModel] = []) {
        self.slowButLoads = slowButLoadsOnce
        self.failing = failing
        self.failingIDs = failingIDs
        self.slow = slowOnce
        self.loaded = loaded.map(\.id)
    }

    var calls: [String] { lock.withLock { _calls } }
    /// The models loaded, in order.
    var loads: [String] { calls.filter { $0.hasPrefix("POST ") }.map { String($0.dropFirst(5)) } }
    var unloads: [String] { calls.filter { $0.hasPrefix("DELETE ") }.map { String($0.dropFirst(7)) } }

    func send(_ request: URLRequest) async throws -> (Data, Int) {
        guard let url = request.url else { return (Data(), 400) }
        let method = request.httpMethod ?? "GET"
        let model = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "model_name" }?.value
        switch (method, url.path, model) {
        case ("GET", "/", _), ("GET", "", _):
            return (Data("{}".utf8), 200)
        case ("GET", "/v1/models", nil):
            let list = lock.withLock { loaded.map { ["id": $0] } }
            return (try JSONSerialization.data(withJSONObject: ["object": "list", "data": list]), 200)
        case ("POST", "/v1/models", let model?):
            lock.withLock { _calls.append("POST \(model)") }
            if lock.withLock({ slow.remove(model) != nil }) {
                try await Task.sleep(for: .seconds(request.timeoutInterval))
                throw URLError(.timedOut)
            }
            if lock.withLock({ slowButLoads.remove(model) != nil }) {
                try await Task.sleep(for: .seconds(request.timeoutInterval))
                lock.withLock { loaded.append(model) }
                throw URLError(.timedOut)
            }
            if failing.contains(where: { $0.id == model }) || failingIDs.contains(model) {
                return (Data("Internal Server Error".utf8), 500)
            }
            lock.withLock { loaded.append(model) }
            return (Data("{}".utf8), 200)
        case ("DELETE", "/v1/models", let model?):
            lock.withLock {
                _calls.append("DELETE \(model)")
                loaded.removeAll { $0 == model }
            }
            return (Data("{}".utf8), 200)
        default:
            return (Data(), 404)
        }
    }
}

/// The speech server process: running until stopped. Its id is beyond any
/// real process id, so nothing is ever signalled. `onLaunch` stands in for
/// what Python writes to `server.log`.
private final class StandInServerProcess: AIVoiceServerProcess, @unchecked Sendable {
    private let lock = NSLock()
    private var running = true
    let pid: Int32 = Int32.max - 7
    var isRunning: Bool { lock.withLock { running } }
    func stop() { lock.withLock { running = false } }
}

private final class StandInServerLauncher: AIVoiceServerLaunching, @unchecked Sendable {
    let process = StandInServerProcess()
    let onLaunch: @Sendable (AIVoiceLayout) -> Void
    private let lock = NSLock()
    private var _launches: [[String]] = []
    var launches: [[String]] { lock.withLock { _launches } }

    init(onLaunch: @escaping @Sendable (AIVoiceLayout) -> Void = { _ in }) { self.onLaunch = onLaunch }

    func launch(layout: AIVoiceLayout, arguments: [String], environment: [String: String]) throws -> AIVoiceServerProcess {
        lock.withLock { _launches.append(arguments) }
        onLaunch(layout)
        return process
    }
}

/// The listen-back check's download: records what it was asked to run,
/// what the status said meanwhile, and does `effect` (what the download
/// leaves on the disk).
private final class StandInDownload: AIVoiceProcessRunning, @unchecked Sendable {
    struct Run { let executable: URL; let arguments: [String]; let environment: [String: String]; let log: URL? }
    private let lock = NSLock()
    private var _runs: [Run] = []
    private var _statusDuring: AIVoiceStatus?
    private var _cancelled = false
    let effect: @Sendable (Run) -> Void
    /// Runs until cancelled, as a long download does.
    let blocking: Bool
    init(blocking: Bool = false, effect: @escaping @Sendable (Run) -> Void) {
        self.blocking = blocking
        self.effect = effect
    }
    var runs: [Run] { lock.withLock { _runs } }
    var statusDuring: AIVoiceStatus? { lock.withLock { _statusDuring } }
    var cancelled: Bool { lock.withLock { _cancelled } }

    func run(_ executable: URL, _ arguments: [String], environment: [String: String],
             workingDirectory: URL?, log: URL?, timeout: TimeInterval) async throws -> Int32 {
        let run = Run(executable: executable, arguments: arguments, environment: environment, log: log)
        let status = workingDirectory.flatMap { try? Data(contentsOf: AIVoiceLayout(root: $0).statusFile) }
            .flatMap { try? AIVoiceRuntime.decoder.decode(AIVoiceStatus.self, from: $0) }
        lock.withLock {
            _runs.append(run)
            _statusDuring = status
        }
        effect(run)
        if blocking {
            do {
                while true { try await Task.sleep(for: .milliseconds(10)) }
            } catch {
                lock.withLock { _cancelled = true }
                throw error
            }
        }
        return 0
    }
}

/// A runtime folder that reads as installed, for an installer built on
/// lock `"x"`.
private func installedLayout(_ root: URL) throws -> (AIVoiceLayout, AIVoiceInstaller) {
    let layout = AIVoiceLayout(root: root)
    let installer = AIVoiceInstaller(layout: layout, environment: [:], home: root, lock: "x")
    try FileManager.default.createDirectory(at: layout.python.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data().write(to: layout.python)
    try Data(installer.lockDigest.utf8).write(to: layout.installedMarker)
    return (layout, installer)
}

/// A Hugging Face cache under `root` holding the listen-back check and
/// `voices` at their pinned revisions, as finished downloads leave them.
private func downloadedCheck(_ root: URL, voices: [AIVoiceModel] = AIVoiceModel.allCases) throws -> URL {
    let cache = root.appendingPathComponent("hub")
    let pinned = [(AIVoiceListenBack.cacheFolderName, AIVoiceListenBack.revision)] + voices.map { ($0.cacheFolderName, $0.revision) }
    for (folder, revision) in pinned {
        let snapshot = cache.appendingPathComponent(folder).appendingPathComponent("snapshots").appendingPathComponent(revision)
        try FileManager.default.createDirectory(at: snapshot, withIntermediateDirectories: true)
        try Data().write(to: snapshot.appendingPathComponent("model.safetensors"))
    }
    return cache
}

/// A loop that sleeps a few milliseconds where it would sleep a second.
private let fastClock = AIVoiceClock(now: { Date() }, sleep: { _ in try await Task.sleep(for: .milliseconds(5)) })

/// Whether a symbolic link itself is there, dangling or not (`fileExists`
/// follows the link, so it is false for any dangling one).
private func linkExists(_ link: URL) -> Bool {
    var info = stat()
    return lstat(link.path, &info) == 0 && info.st_mode & S_IFMT == S_IFLNK
}

private func readStatus(_ layout: AIVoiceLayout) -> AIVoiceStatus? {
    (try? Data(contentsOf: layout.statusFile)).flatMap { try? AIVoiceRuntime.decoder.decode(AIVoiceStatus.self, from: $0) }
}

private func supervisor(_ root: URL, model: AIVoiceModel, server: StandInModelServer, launcher: StandInServerLauncher,
                        installer: AIVoiceInstaller, links: AIVoiceSocketLinks) -> AIVoiceSupervisor {
    AIVoiceSupervisor(
        options: .init(folder: root, model: model), http: server,
        doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
        servers: launcher, clock: fastClock, links: links, watchesSignals: false, listenBack: false, log: { _ in })
}

// MARK: - Every waiter gets its model

@Suite struct AIVoiceWaitersTests {
    let t0 = Date(timeIntervalSince1970: 3_000_000)

    func core() -> AIVoiceSupervisorCore {
        AIVoiceSupervisorCore(policy: AIVoiceIdlePolicy(), door: .app, started: t0)
    }

    /// QA's race: a design waits, then a stock announcement asks for the
    /// stock model (the last writer of `wanted-model`). The design is
    /// loaded first and kept while its claim lasts; the stock model follows.
    @Test func aDesignWaiterIsServedWhenAStockStartComesJustAfter() {
        var c = core()
        let design = AIVoiceWaiter(model: .design, pid: 1, since: t0)
        #expect(c.tick(.init(now: t0, wanted: .stock, waiters: [design])) == [.warm(.design, unload: [])])
        c.warmed(.design, at: t0)
        #expect(c.tick(.init(now: t0, wanted: .stock, waiters: [design])).isEmpty, "not swapped out while it is claimed")
        #expect(c.tick(.init(now: t0, wanted: .stock, waiters: [])) == [.warm(.stock, unload: [.design])],
                "the stock model once the design is done")
    }

    @Test func waitersAreServedEarliestFirstAndAClaimedModelStays() {
        let design = AIVoiceWaiter(model: .design, pid: 1, since: t0)
        let stock = AIVoiceWaiter(model: .stock, pid: 2, since: t0.addingTimeInterval(1))
        let speaking = AIVoiceWaiter(model: .stock, pid: 3, since: t0.addingTimeInterval(-1))
        #expect(AIVoiceSupervisorCore.next(loaded: [], wanted: .clone, waiters: [stock, design]) == .design)
        #expect(AIVoiceSupervisorCore.next(loaded: [.stock], wanted: .clone, waiters: [stock, design, speaking]) == .stock,
                "a loaded model claimed since before the other waiter stays")
        #expect(AIVoiceSupervisorCore.next(loaded: [.clone], wanted: .clone, waiters: []) == .clone)
        var c = core()
        #expect(c.tick(.init(now: t0, wanted: .clone, waiters: [stock, design])) == [.warm(.design, unload: [])])
        c.warmed(.design, at: t0)
        // The design is done; the stock waiter is next, not the wish.
        #expect(c.tick(.init(now: t0, wanted: .clone, waiters: [stock])) == [.warm(.stock, unload: [.design])])
    }

    /// A first download can take longer than the idle time: while someone
    /// waits, the server is in use and is not stopped as idle. The idle
    /// time then counts from when the claim ended, not from when it began.
    @Test func aWaiterKeepsTheServerFromStoppingAsIdle() {
        var c = core()
        let later = t0.addingTimeInterval(30 * 60)
        let design = AIVoiceWaiter(model: .design, pid: 1, since: t0)
        _ = c.tick(.init(now: t0, wanted: .design, waiters: [design]))
        c.warmed(.design, at: t0)
        #expect(c.tick(.init(now: later, wanted: .design, waiters: [design])).isEmpty)
        #expect(c.tick(.init(now: later.addingTimeInterval(1), wanted: .design, waiters: [])).isEmpty,
                "not stopped the moment the claim ends")
        #expect(c.tick(.init(now: later.addingTimeInterval(5 * 60), wanted: .design, waiters: []))
                == [.stop(reason: "not used for 5 minutes", failed: false)])
    }

    @Test func aWaitHoldsItsClaimOnlyWhileItWaits() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let fake = FakeAIVoiceClock()
        let seen = EventLog()
        fake.onSleep { n in
            if n == 1 { seen.add(AIVoiceTicket.live(in: layout).map(\.model.id).joined(separator: ",")) }
        }
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: CountingLauncher(),
                                     home: root, environment: [:], clock: fake.clock)
        await #expect(throws: AIVoiceError.timedOut) {
            _ = try await runtime.waitUntilReady(model: .design, timeout: 5, poll: 1)
        }
        #expect(seen.events == [AIVoiceModel.design.id])
        #expect(AIVoiceTicket.live(in: layout).isEmpty, "released when the wait ended")
    }

    /// An announcement waiting for its model to load from the disk is a
    /// waiter too: without its claim, a design finishing meanwhile asked for
    /// the clone model last, and the announcement fell back to the Mac
    /// voice after its 20 s wait (seen live).
    @Test func anAnnouncementClaimsItsModelWhileItWaitsForIt() async throws {
        let root = try scratch()
        let (layout, _) = try installedLayout(root.appendingPathComponent("rt"))
        let hub = root.appendingPathComponent("hub")
        let snapshot = hub.appendingPathComponent("\(AIVoiceModel.stock.cacheFolderName)/snapshots/\(AIVoiceModel.stock.revision)")
        try FileManager.default.createDirectory(at: snapshot, withIntermediateDirectories: true)
        try Data().write(to: snapshot.appendingPathComponent("model.safetensors"))
        let fake = FakeAIVoiceClock()
        let seen = EventLog()
        fake.onSleep { n in
            if n == 1 { seen.add(AIVoiceTicket.live(in: layout).map(\.model.id).joined(separator: ",")) }
        }
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: CountingLauncher(),
                                     home: root, environment: ["HF_HUB_CACHE": hub.path], lock: "x", clock: fake.clock)
        let speaker = AIVoiceSpeaker(runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                                     makePlayer: { RecordingPlayer() }, clock: fake.clock, log: { _ in })
        await #expect(throws: AIVoiceError.notReady("Preparing the AI voice (the server is still starting)")) {
            try await speaker.speak("Hello there.", voiceID: "aiden") { _ in }
        }
        #expect(seen.events == [AIVoiceModel.stock.id], "claimed while it waited")
        #expect(AIVoiceTicket.live(in: layout).isEmpty, "and let go when it gave up")
    }

    @Test func aClaimFromAProcessThatIsGoneOrStaleIsDropped() throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let mine = AIVoiceTicket(layout: layout, model: .stock, refreshing: false)
        let gone = AIVoiceTicket(layout: layout, model: .design, pid: Int32.max - 7, refreshing: false)
        let stale = AIVoiceTicket(layout: layout, model: .clone, refreshing: false)
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(-120)], ofItemAtPath: stale.url.path)
        #expect(AIVoiceTicket.live(in: layout).map(\.model) == [.stock])
        #expect(!FileManager.default.fileExists(atPath: gone.url.path))
        #expect(!FileManager.default.fileExists(atPath: stale.url.path))
        mine.release()
        #expect(AIVoiceTicket.live(in: layout).isEmpty)
    }

    /// An older waiter is not starved by newer claims on the loaded model:
    /// a speech that began before it keeps the model, but announcements
    /// that keep arriving after it do not, so it is loaded next.
    @Test func anOlderWaiterIsNotStarvedByNewerClaimsOnTheLoadedModel() {
        var c = core()
        let speaking = AIVoiceWaiter(model: .stock, pid: 1, since: t0.addingTimeInterval(-1))
        #expect(c.tick(.init(now: t0, wanted: .stock, waiters: [speaking])) == [.warm(.stock, unload: [])])
        c.warmed(.stock, at: t0)
        let design = AIVoiceWaiter(model: .design, pid: 2, since: t0)
        let next = AIVoiceWaiter(model: .stock, pid: 3, since: t0.addingTimeInterval(5))
        #expect(c.tick(.init(now: t0.addingTimeInterval(1), wanted: .stock, waiters: [speaking, design, next])).isEmpty,
                "the speech in progress is not cut off")
        let later = AIVoiceWaiter(model: .stock, pid: 4, since: t0.addingTimeInterval(9))
        #expect(c.tick(.init(now: t0.addingTimeInterval(10), wanted: .stock, waiters: [design, next, later]))
                == [.warm(.design, unload: [.stock])], "the older design waiter is next, whatever came after it")
    }

    /// The client half of that: a process whose claim is behind an older
    /// claim on another model does not start on its model even though it is
    /// loaded (it is about to be swapped out); the Mac voice speaks.
    @Test func anAnnouncementBehindAnOlderWaiterDoesNotStartOnTheLoadedModel() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let held = try LiveLock.hold(at: layout.supervisorLock)
        defer { held.release() }
        let record = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: getpid(), started: Date())
        try AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile)
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: StandInModelServer(loaded: [.stock]),
                                     launcher: CountingLauncher(), home: root, environment: [:])
        let mine = runtime.hold(.stock, refreshing: false)
        defer { mine.release() }
        #expect(await runtime.readyServer(for: .stock) != nil)
        #expect(!runtime.isQueuedBehind(mine))
        let design = AIVoiceTicket(layout: layout, model: .design, now: mine.waiter.since.addingTimeInterval(-1), refreshing: false)
        defer { design.release() }
        #expect(runtime.isQueuedBehind(mine), "an older design claim is served first")
        let newer = AIVoiceTicket(layout: layout, model: .clone, now: mine.waiter.since.addingTimeInterval(1), refreshing: false)
        defer { newer.release() }
        let speaker = AIVoiceSpeaker(runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                                     makePlayer: { RecordingPlayer() }, log: { _ in })
        await #expect(throws: AIVoiceError.notReady("Preparing the AI voice")) {
            try await speaker.speak("Hello there.", voiceID: "aiden") { _ in }
        }
        await #expect(throws: AIVoiceError.timedOut) {
            _ = try await runtime.waitUntilReady(model: .stock, timeout: 0.05, poll: 0.01)
        }
    }

    /// The heartbeat keeps a claim fresh, and puts back one dropped as
    /// stale (the Mac slept past its lifetime) while its holder lives.
    /// After `release` nothing puts it back.
    @Test func theHeartbeatRefreshesAClaimAndRewritesOneDroppedAsStale() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let ticket = AIVoiceTicket(layout: layout, model: .design, refreshing: true, refreshEvery: 0.02)
        let fm = FileManager.default
        func touched() -> Date? { (try? fm.attributesOfItem(atPath: ticket.url.path))?[.modificationDate] as? Date }
        try fm.setAttributes([.modificationDate: Date().addingTimeInterval(-50)], ofItemAtPath: ticket.url.path)
        await until { (touched().map { Date().timeIntervalSince($0) } ?? 99) < 10 }  // refreshed

        // Asleep past the lifetime: the supervisor dropped it as stale.
        #expect(AIVoiceTicket.live(in: layout, now: Date().addingTimeInterval(120)).isEmpty)
        await until { AIVoiceTicket.live(in: layout) == [ticket.waiter] }  // written again, unchanged

        ticket.release()
        await ticket.heartbeatStopped()
        #expect(!fm.fileExists(atPath: ticket.url.path), "not put back after release")
        #expect(AIVoiceTicket.live(in: layout).isEmpty)
    }

    /// "Prepare now" (Settings, the extension's page) holds a claim while it
    /// prepares, as `--ai-voice-prepare` does, and lets go when it is done.
    @Test func prepareNowHoldsAClaimUntilItIsDone() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let fake = FakeAIVoiceClock()
        let seen = EventLog()
        let launcher = CountingLauncher()
        fake.onSleep { n in
            if n == 1 { seen.add(AIVoiceTicket.live(in: layout).map(\.model.id).joined(separator: ",") + " \(launcher.count)") }
        }
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try AIVoiceRuntime.encoder.encode(AIVoiceBackoff.after(nil, reason: "r", now: fake.now)).write(to: layout.backoffFile)
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: launcher,
                                     home: root, environment: [:], clock: fake.clock)
        let preparing = try runtime.prepareInBackground(model: .design)
        #expect(launcher.count >= 1, "started at once")
        #expect(runtime.backoff() == nil, "whatever the back-off said")
        await preparing.value
        #expect(seen.events == ["\(AIVoiceModel.design.id) 1"], "claimed while it prepared, started once")
        #expect(AIVoiceTicket.live(in: layout).isEmpty, "and let go when the wait ended")
    }

    // MARK: Ties (PR #5650 QA)

    /// QA's tie: a speech on the loaded stock model, and a claim on the
    /// clone model (whose id sorts first) made later in the same second.
    /// Cut to whole seconds the two tied, the clone claim won on its id,
    /// and the stock model was unloaded mid-speech. Kept to the fraction of
    /// a second, the speech's earlier claim keeps its model, on the
    /// supervisor's side and the client's. The file keeps the precise value
    /// beside the whole-second one an older release reads.
    @Test func sameSecondClaimsAreOrderedToTheFractionOfASecond() throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let speaking = AIVoiceTicket(layout: layout, model: .stock, now: t0.addingTimeInterval(0.2), refreshing: false)
        let clone = AIVoiceTicket(layout: layout, model: .clone, now: t0.addingTimeInterval(0.4), refreshing: false)
        defer { speaking.release(); clone.release() }
        #expect(AIVoiceModel.clone.rawValue < AIVoiceModel.stock.rawValue, "the clone model's id sorts first")

        let live = AIVoiceTicket.live(in: layout)
        #expect(live.map(\.model) == [.stock, .clone], "the earlier claim first")
        #expect(AIVoiceSupervisorCore.next(loaded: [.stock], wanted: .stock, waiters: live) == .stock)
        var c = core()
        #expect(c.tick(.init(now: t0, wanted: .stock, waiters: [live[0]])) == [.warm(.stock, unload: [])])
        c.warmed(.stock, at: t0)
        #expect(c.tick(.init(now: t0.addingTimeInterval(1), wanted: .stock, waiters: live)).isEmpty,
                "the speech's model is not swapped out")
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: CountingLauncher(),
                                     home: root, environment: [:])
        #expect(!runtime.isQueuedBehind(speaking), "the client agrees: the speech goes on")
        #expect(runtime.isQueuedBehind(clone))

        let json = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: clone.url)) as? [String: Any])
        #expect(abs(clone.waiter.order - (t0.timeIntervalSince1970 + 0.4)) < 0.001, "to the fraction of a second")
        #expect(json["sinceExact"] as? Double == clone.waiter.order, "the precise value, as this process orders by it")
        #expect(live.map(\.order) == [speaking.waiter.order, clone.waiter.order], "read back as is")
        #expect(json["since"] as? String == "1970-02-04T17:20:00Z", "and the whole second an older release reads")
    }

    /// A claim an older release wrote (no `sinceExact`) still reads, in the
    /// order of its whole second.
    @Test func aClaimFromAnOlderReleaseStillReads() throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        try FileManager.default.createDirectory(at: layout.requestsFolder, withIntermediateDirectories: true)
        let old = #"{"model":"\#(AIVoiceModel.design.id)","pid":\#(getpid()),"since":"1970-02-04T17:20:00Z"}"#
        try Data(old.utf8).write(to: layout.requestsFolder.appendingPathComponent("old.json"))
        let newer = AIVoiceTicket(layout: layout, model: .stock, now: t0.addingTimeInterval(0.5), refreshing: false)
        defer { newer.release() }
        let live = AIVoiceTicket.live(in: layout)
        #expect(live.map(\.model) == [.design, .stock])
        #expect(live.first?.sinceExact == nil && live.first?.order == t0.timeIntervalSince1970)
    }

    /// An exact tie, to the fraction of a second, goes to the model that is
    /// loaded: a model in use is never swapped out for a tie. With nothing
    /// loaded, the model id decides, the same on every side.
    @Test func anExactTieGoesToTheLoadedModel() {
        let speaking = AIVoiceWaiter(model: .stock, pid: 1, since: t0)
        let clone = AIVoiceWaiter(model: .clone, pid: 2, since: t0)
        #expect(AIVoiceSupervisorCore.next(loaded: [.stock], wanted: .stock, waiters: [clone, speaking]) == .stock)
        #expect(AIVoiceSupervisorCore.next(loaded: [.stock], wanted: .stock, waiters: [speaking, clone]) == .stock)
        #expect(AIVoiceSupervisorCore.next(loaded: [], wanted: .stock, waiters: [speaking, clone]) == .clone)
        var c = core()
        #expect(c.tick(.init(now: t0, wanted: .stock, waiters: [speaking])) == [.warm(.stock, unload: [])])
        c.warmed(.stock, at: t0)
        #expect(c.tick(.init(now: t0, wanted: .stock, waiters: [speaking, clone])).isEmpty, "not swapped out for a tie")
    }

    /// The client half of the tie: a process whose model the server has
    /// loaded is not queued behind a claim on another model made at the
    /// very same moment, so it starts (it would otherwise wait on a swap
    /// the supervisor never makes, until its time limit).
    @Test func aClientOnTheLoadedModelIsNotQueuedBehindATie() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let held = try LiveLock.hold(at: layout.supervisorLock)
        defer { held.release() }
        let record = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: getpid(), started: Date())
        try AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile)
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: StandInModelServer(loaded: [.stock]),
                                     launcher: CountingLauncher(), home: root, environment: [:])
        let now = Date()
        let mine = AIVoiceTicket(layout: layout, model: .stock, now: now, refreshing: false)
        let clone = AIVoiceTicket(layout: layout, model: .clone, now: now, refreshing: false)
        defer { mine.release(); clone.release() }
        #expect(mine.waiter.order == clone.waiter.order, "an exact tie")
        #expect(runtime.isQueuedBehind(mine), "on its own the model id would put the clone claim first")
        #expect(!runtime.isQueuedBehind(mine, modelLoaded: true), "but its model is the one loaded")
        // Ready at once; the limit only guards a hang (2 s raced a busy machine:
        // the deadline is checked before the first look).
        let url = try await runtime.waitUntilReady(model: .stock, timeout: waitLeftSeconds(), poll: 0.01, holding: mine, started: true)
        #expect(url == AIVoiceServerRecord.baseURL)
        let speaker = AIVoiceSpeaker(runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                                     makePlayer: { RecordingPlayer() }, log: { _ in })
        #expect(try await speaker.server(for: .stock, holding: mine) == AIVoiceServerRecord.baseURL)
    }

    @Test func designAndPrepareWaitOnlyMinutesWhenNothingMustDownload() throws {
        let root = try scratch()
        let (layout, _) = try installedLayout(root)
        let hub = root.appendingPathComponent("hub")
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: CountingLauncher(),
                                     home: root, environment: ["HF_HUB_CACHE": hub.path], lock: "x")
        #expect(runtime.waitLimit(for: .design) == AIVoiceRuntime.downloadWait)
        let snapshot = hub.appendingPathComponent("\(AIVoiceModel.design.cacheFolderName)/snapshots/\(AIVoiceModel.design.revision)")
        try FileManager.default.createDirectory(at: snapshot, withIntermediateDirectories: true)
        try Data().write(to: snapshot.appendingPathComponent("model.safetensors"))
        #expect(runtime.waitLimit(for: .design) == 5 * 60)
        #expect(AIVoiceRuntime.downloadWait <= 45 * 60)
    }
}

// MARK: - A deliberate stop ends a prepare (PR #5650 QA)

/// "Prepare now", `--ai-voice-prepare` and a design wait with `force`. A
/// supervisor that stopped on purpose (the other Vitruvian Speaker chosen,
/// a quit or SIGTERM, the app that started it gone, idle) ends the wait
/// with its reason; it used to be started again every 10 s until the 5 or
/// 45 minute limit. Only one that went away without a word is started
/// again, a few times at most. On a clock that moves only when the wait
/// sleeps; nothing here waits in real time.
@Suite struct AIVoicePrepareStopTests {
    /// The running supervisor, seen by the wait at its first looks, that
    /// at look `at` writes `phase` with `reason` (or nothing: a crash) and
    /// lets go of its lock.
    private func supervisorThatStops(_ layout: AIVoiceLayout, _ fake: FakeAIVoiceClock, at look: Int,
                                     writing status: AIVoiceStatus.Phase?, reason: String) throws {
        try FileManager.default.createDirectory(at: layout.root, withIntermediateDirectories: true)
        try AIVoiceRuntime.encoder.encode(AIVoiceStatus(phase: .preparing, detail: "Downloading the voice model", updated: fake.now))
            .write(to: layout.statusFile)
        let held = try LiveLock.hold(at: layout.supervisorLock)
        fake.onSleep { n in
            guard n == look else { return }
            if let status {
                try? AIVoiceRuntime.encoder.encode(AIVoiceStatus(phase: status, detail: reason, updated: fake.now))
                    .write(to: layout.statusFile)
            }
            held.release()
        }
    }

    @Test(arguments: zip(
        [AIVoiceStatus.Phase.idle, .idle, .idle, .idle, .notInstalled],
        ["the other Vitruvian Speaker is the one in use", "asked to stop", "the app that started it quit",
         "not used for 5 minutes", "asked to stop"]))
    func aDeliberateStopEndsTheWaitWithItsReason(phase: AIVoiceStatus.Phase, reason: String) async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
        let fake = FakeAIVoiceClock()
        try supervisorThatStops(layout, fake, at: 3, writing: phase, reason: reason)
        let launcher = CountingLauncher()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: launcher,
                                     home: root, environment: [:], clock: fake.clock)
        await #expect(throws: AIVoiceError.notReady("The AI voice stopped: \(reason)")) {
            _ = try await runtime.waitUntilReady(model: .stock, poll: 1, force: true)
        }
        #expect(launcher.count == 0, "not started again")
        #expect(fake.sleeps == 3, "it ended at the stop, not at the time limit")
    }

    /// A supervisor seen running in this wait goes away without writing a
    /// reason (a crash), and the status file still holds an `idle` stop from
    /// ten minutes before the wait began. That old stop is not this one's
    /// reason: the wait starts the supervisor again rather than ending.
    @Test func aStopWrittenBeforeTheWaitIsNotTheReasonACrashedOneGives() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
        let fake = FakeAIVoiceClock()
        try supervisorThatStops(layout, fake, at: 3, writing: nil, reason: "")
        try AIVoiceRuntime.encoder.encode(AIVoiceStatus(phase: .idle, detail: "asked to stop",
                                                        updated: fake.now.addingTimeInterval(-600)))
            .write(to: layout.statusFile)
        let launcher = CountingLauncher()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: launcher,
                                     home: root, environment: [:], clock: fake.clock)
        await #expect(throws: AIVoiceError.timedOut) {
            _ = try await runtime.waitUntilReady(model: .stock, timeout: 30, poll: 1, force: true)
        }
        #expect(launcher.count >= 1, "started again, not ended by the ten-minute-old stop")
    }

    /// Settings' and the extension's Prepare now: the door moves to the
    /// other Vitruvian Speaker, its supervisor stops, and the prepare ends
    /// there, its claim let go, instead of restarting it until the 45
    /// minute limit.
    @Test func prepareNowEndsWhenTheDoorMovesAway() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
        let fake = FakeAIVoiceClock()
        try supervisorThatStops(layout, fake, at: 3, writing: .idle, reason: "the other Vitruvian Speaker is the one in use")
        let launcher = CountingLauncher()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: launcher,
                                     home: root, environment: [:], clock: fake.clock)
        let preparing = try runtime.prepareInBackground(model: .stock)
        await preparing.value
        #expect(launcher.count == 0, "the running supervisor was asked; none was started, then or after it stopped")
        #expect(fake.sleeps == 3)
        #expect(AIVoiceTicket.live(in: layout).isEmpty, "the claim was let go")
    }

    /// `--ai-voice-prepare` shares the wait: it fails with the reason.
    @Test func theCommandLinePrepareEndsWithTheReason() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
        let fake = FakeAIVoiceClock()
        try supervisorThatStops(layout, fake, at: 2, writing: .idle, reason: "asked to stop")
        let launcher = CountingLauncher()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: launcher,
                                     home: root, environment: [:], clock: fake.clock)
        let output = await AIVoiceCommands.prepare(voiceID: "aiden", runtime: runtime,
                                                   store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                                                   progress: { _ in })
        #expect(output == .failure("The AI voice stopped: asked to stop"))
        #expect(launcher.count == 0)
    }

    /// A supervisor that went away without a word (it crashed, leaving its
    /// last status) is started again, but only `unexpectedRestarts` times:
    /// then the wait says so instead of restarting until the limit.
    @Test func anUnexpectedExitIsRestartedAFewTimesAtMost() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
        let fake = FakeAIVoiceClock()
        try supervisorThatStops(layout, fake, at: 3, writing: nil, reason: "")
        let launcher = CountingLauncher()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: launcher,
                                     home: root, environment: [:], clock: fake.clock)
        await #expect(throws: AIVoiceError.notReady(
            "The AI voice did not stay running after 3 restarts; see \(layout.serverLog.path)")) {
            _ = try await runtime.waitUntilReady(model: .stock, poll: 1, force: true)
        }
        #expect(launcher.count == AIVoiceRuntime.unexpectedRestarts, "started again after the crash, a few times")
        #expect(fake.sleeps < 60, "not every 10 s until the 45 minute limit")
    }

    /// A stop written by an earlier run (before this wait) is not this
    /// supervisor's: with none seen running, the wait starts one.
    @Test func anEarlierRunsStopIsNotThisOnes() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
        let fake = FakeAIVoiceClock()
        try FileManager.default.createDirectory(at: layout.root, withIntermediateDirectories: true)
        try AIVoiceRuntime.encoder.encode(AIVoiceStatus(phase: .idle, detail: "asked to stop", updated: fake.now))
            .write(to: layout.statusFile)
        let launcher = CountingLauncher()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: launcher,
                                     home: root, environment: [:], clock: fake.clock)
        await #expect(throws: AIVoiceError.timedOut) {
            _ = try await runtime.waitUntilReady(model: .stock, timeout: 5, poll: 1, force: true)
        }
        #expect(launcher.count == 1, "started, not ended by the old stop")
    }
}

// MARK: - The loop, end to end

@Suite struct AIVoiceSupervisorLoopTests {
    /// The supervisor run against a stand-in server process and server:
    /// it sweeps a dead socket link, starts the server, serves a design
    /// waiter although a stock start came after it, loads the stock model
    /// when the design is done, stops when asked, and removes its link.
    @Test func itServesEveryWaiterThenStopsAndCleansUp() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let linkFolder = links.folders[0]
        try FileManager.default.createDirectory(at: linkFolder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let ours = linkFolder.appendingPathComponent(UnixSocketHTTP.linkName(for: layout.socketFolder))
        try FileManager.default.createDirectory(at: layout.socketFolder, withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: ours, withDestinationURL: layout.socketFolder)
        let deadLink = linkFolder.appendingPathComponent(UnixSocketHTTP.linkName(for: root.appendingPathComponent("deleted")))
        try FileManager.default.createSymbolicLink(atPath: deadLink.path, withDestinationPath: root.appendingPathComponent("deleted").path)
        #expect(linkExists(deadLink), "the dead link is there before the supervisor starts")

        let server = StandInModelServer()
        let launcher = StandInServerLauncher()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: server, launcher: CountingLauncher(),
                                     home: root, environment: [:], lock: "x")
        // A design is waiting; a stock announcement asked just after it.
        let design = runtime.hold(.design)
        try runtime.start(model: .design)
        try runtime.start(model: .stock)
        let sup = supervisor(layout.root, model: .design, server: server, launcher: launcher, installer: installer, links: links)
        let running = Task { await sup.run() }

        await until { server.loads.count >= 1 }
        #expect(server.loads.first == AIVoiceModel.design.id, "the waiter's model, not the last one asked for")
        await until { readStatus(layout)?.phase == .ready }
        #expect(await runtime.readyServer(for: .design) != nil, "the design waiter finds its model")
        #expect(!linkExists(deadLink), "a link to a deleted folder was swept at start")
        #expect(linkExists(ours), "a live link is kept while it runs")

        design.release()
        await until { server.loads.count >= 2 }
        #expect(server.loads == [AIVoiceModel.design.id, AIVoiceModel.stock.id])
        #expect(server.unloads == [AIVoiceModel.design.id], "one model at a time")
        await until { readStatus(layout)?.phase == .ready }

        sup.requestStop("asked to stop")
        #expect(await running.value == 0)
        #expect(launcher.launches.count == 1)
        #expect(launcher.launches.first?.prefix(2) == ["-I", layout.launcherFile.path])
        #expect(!launcher.process.isRunning, "the server process was stopped")
        #expect(readStatus(layout)?.phase == .idle)
        #expect(readStatus(layout)?.detail == "asked to stop")
        #expect(!FileManager.default.fileExists(atPath: layout.serverFile.path))
        #expect(!FileManager.default.fileExists(atPath: layout.supervisorPIDFile.path))
        #expect(!LiveLock.isHeld(at: layout.supervisorLock))
        #expect((try? FileManager.default.destinationOfSymbolicLink(atPath: ours.path)) == nil, "its own link is removed")
    }

    /// QA's race end to end: a design asks first (starting the
    /// supervisor), a stock announcement's start lands just after it, before
    /// the supervisor's first look, and the design's wait still completes.
    @Test func aDesignWaitCompletesWhenAStockStartLandsJustAfterIt() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let server = StandInModelServer()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: server, launcher: CountingLauncher(),
                                     home: root, environment: [:], lock: "x", clock: fastClock)
        // The limit only guards a hang: 120 s ran out once at 60 copies at once,
        // where a single wait took up to two minutes.
        let waiting = Task { try await runtime.waitUntilReady(model: .design, timeout: waitLeftSeconds(), poll: 0.01) }
        await until { !AIVoiceTicket.live(in: layout).isEmpty }
        try runtime.start(model: .stock)
        let sup = supervisor(layout.root, model: .design, server: server, launcher: StandInServerLauncher(),
                             installer: installer, links: links)
        let running = Task { await sup.run() }
        defer { sup.requestStop("test over") }
        _ = try await waiting.value
        #expect(server.loads.first == AIVoiceModel.design.id)
        sup.requestStop("test over")
        #expect(await running.value == 0)
    }

    /// After the voice model is ready, the listen-back check is downloaded
    /// the first time (by the runtime's Python, in a process of its own, so
    /// the server goes on speaking), and then loaded beside the voice model.
    /// The status stays ready throughout, saying it is downloading.
    @Test func theListenBackCheckIsDownloadedThenLoadedBesideTheVoice() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = root.appendingPathComponent("hub")
        let server = StandInModelServer()
        let download = StandInDownload { _ in
            // What the download leaves: the pinned snapshot.
            let snapshot = cache.appendingPathComponent(AIVoiceListenBack.cacheFolderName)
                .appendingPathComponent("snapshots").appendingPathComponent(AIVoiceListenBack.revision)
            try? FileManager.default.createDirectory(at: snapshot, withIntermediateDirectories: true)
            try? Data().write(to: snapshot.appendingPathComponent("model.safetensors"))
        }
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: true, runner: download, environment: ["HF_HUB_CACHE": cache.path], log: { _ in })
        let running = Task { await sup.run() }
        await until { server.loads.count >= 2 }
        #expect(server.loads == [AIVoiceModel.stock.id, AIVoiceListenBack.modelID], "the voice first, then the check")
        #expect(server.unloads.isEmpty, "the check is loaded beside the voice, not instead of it")
        let ran = try #require(download.runs.first)
        #expect(download.runs.count == 1)
        #expect(ran.executable == layout.python)
        #expect(ran.arguments.suffix(2) == [AIVoiceListenBack.modelID, AIVoiceListenBack.revision])
        #expect(ran.arguments.contains { $0.contains("get_model_path(sys.argv[1], revision=sys.argv[2])") })
        #expect(ran.environment["HF_HUB_CACHE"] == cache.path, "into the same cache the server reads")
        #expect(download.statusDuring?.phase == .ready, "the voice speaks while the check downloads")
        #expect(download.statusDuring?.line.contains("downloading the listen-back check") == true)
        await until { readStatus(layout)?.detail == nil }
        #expect(readStatus(layout)?.line == "Ready")
        sup.requestStop("test over")
        #expect(await running.value == 0)
    }

    /// The check is loaded only once nobody is waiting on the voice or
    /// speaking in it (loading holds the server up for about a second), and
    /// a stop during its download stops the download.
    @Test func theCheckWaitsForAQuietServerAndAStopEndsItsDownload() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = root.appendingPathComponent("hub")
        let server = StandInModelServer()
        let download = StandInDownload(blocking: true) { _ in }
        let speaking = AIVoiceRuntime(layout: layout, supported: true, http: server, home: root, environment: [:], lock: "x")
            .hold(.stock)
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: true, runner: download, environment: ["HF_HUB_CACHE": cache.path], log: { _ in })
        let running = Task { await sup.run() }
        await until { download.runs.count == 1 }
        #expect(server.loads == [AIVoiceModel.stock.id], "the voice loaded; the check is still downloading")
        sup.requestStop("asked to stop")
        #expect(await running.value == 0)
        await until { download.cancelled }
        #expect(download.cancelled, "the stop reached the download")
        #expect(readStatus(layout)?.phase == .idle, "no stale downloading line after the stop")
        #expect(server.loads == [AIVoiceModel.stock.id], "nothing loaded after the stop")
        speaking.release()
    }

    /// The announcement that wakes the server is checked too: with the
    /// check already downloaded, it is loaded first, as part of warming,
    /// so by the time the voice model answers (which is when a waiting
    /// announcement starts) the check answers as well. A later swap of the
    /// voice model does not load it again or unload it.
    @Test func aDownloadedCheckIsLoadedBeforeTheVoiceSoTheWakingAnnouncementIsChecked() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = try downloadedCheck(root)
        let server = StandInModelServer()
        let download = StandInDownload { _ in }
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: server, launcher: CountingLauncher(),
                                     home: root, environment: [:], lock: "x", clock: fastClock)
        // The waking announcement: it holds its claim from before the
        // server starts until it has spoken.
        let speaking = runtime.hold(.stock)
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: true, runner: download, environment: ["HF_HUB_CACHE": cache.path], log: { _ in })
        let running = Task { await sup.run() }
        defer { sup.requestStop("test over") }
        let base = try await runtime.waitUntilReady(model: .stock, timeout: waitLeftSeconds(), poll: 0.01,
                                                    holding: speaking)
        #expect(await ServerListening(http: server).isReady(base: base),
                "the check answers as soon as the voice does, while the announcement still holds its claim")
        #expect(server.loads == [AIVoiceListenBack.modelID, AIVoiceModel.stock.id], "the check first, then the voice")
        #expect(download.runs.isEmpty, "already downloaded")

        // A design swaps the voice model; the check stays, and is loaded once.
        speaking.release()
        let design = runtime.hold(.design)
        try runtime.start(model: .design)
        await until { server.loads.count >= 3 }
        try await Task.sleep(for: .milliseconds(100))
        #expect(server.loads == [AIVoiceListenBack.modelID, AIVoiceModel.stock.id, AIVoiceModel.design.id])
        #expect(server.unloads == [AIVoiceModel.stock.id], "the check is not unloaded with the voice model")
        design.release()
        sup.requestStop("test over")
        #expect(await running.value == 0)
    }

    /// A check that takes longer than the short bound to load is given up
    /// on: the voice loads and the announcement plays unchecked, as it did
    /// before. It is tried again only once nobody is waiting on the voice
    /// or speaking in it (loading holds the server up), as before.
    @Test func aCheckSlowerThanTheBoundIsLeftUntilTheVoiceIsFree() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = try downloadedCheck(root)
        let server = StandInModelServer(slowOnce: [AIVoiceListenBack.modelID])
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: server, home: root, environment: [:], lock: "x")
        let speaking = runtime.hold(.stock)
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: true, runner: StandInDownload { _ in }, environment: ["HF_HUB_CACHE": cache.path],
            checkerLoadBound: 0.05, log: { _ in })
        let running = Task { await sup.run() }
        defer { sup.requestStop("test over") }
        await until { readStatus(layout)?.phase == .ready }
        try await Task.sleep(for: .milliseconds(200))
        #expect(server.loads == [AIVoiceListenBack.modelID, AIVoiceModel.stock.id],
                "the check was given up on and the voice loaded; not tried again while an announcement holds the voice")
        #expect(await runtime.readyServer(for: .stock) != nil, "the voice answers")
        speaking.release()
        await until { server.loads.count >= 3 }
        #expect(server.loads == [AIVoiceListenBack.modelID, AIVoiceModel.stock.id, AIVoiceListenBack.modelID])
        sup.requestStop("test over")
        #expect(await running.value == 0)
    }

    /// The check is loaded first only when the voice model is on the disk
    /// too: a voice still to download can take minutes, and the check
    /// would sit in memory all that time. Then it loads after the voice,
    /// as before.
    @Test func aVoiceStillToDownloadIsLoadedBeforeTheCheck() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = try downloadedCheck(root, voices: [])
        let server = StandInModelServer()
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: true, runner: StandInDownload { _ in }, environment: ["HF_HUB_CACHE": cache.path], log: { _ in })
        let running = Task { await sup.run() }
        defer { sup.requestStop("test over") }
        await until { server.loads.count >= 2 }
        #expect(server.loads == [AIVoiceModel.stock.id, AIVoiceListenBack.modelID])
        sup.requestStop("test over")
        #expect(await running.value == 0)
    }

    /// A load that ran past the bound may still finish on the server (it
    /// goes on after the client hangs up). Then the check is there, and it
    /// is not asked for a second time.
    @Test func aCheckThatLoadedAfterTheBoundIsNotLoadedAgain() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = try downloadedCheck(root)
        let server = StandInModelServer(slowButLoadsOnce: [AIVoiceListenBack.modelID])
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: true, runner: StandInDownload { _ in }, environment: ["HF_HUB_CACHE": cache.path],
            checkerLoadBound: 0.05, log: { _ in })
        let running = Task { await sup.run() }
        defer { sup.requestStop("test over") }
        await until { readStatus(layout)?.phase == .ready }
        try await Task.sleep(for: .milliseconds(300))
        #expect(server.loads == [AIVoiceListenBack.modelID, AIVoiceModel.stock.id], "no second load of the check")
        sup.requestStop("test over")
        #expect(await running.value == 0)
    }

    /// A stop while the check is loading ends the warm there: the voice is
    /// not loaded after it, and the status says why it stopped.
    @Test func aStopWhileTheCheckLoadsLoadsNothingMore() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = try downloadedCheck(root)
        let server = StandInModelServer(slowOnce: [AIVoiceListenBack.modelID])
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: true, runner: StandInDownload { _ in }, environment: ["HF_HUB_CACHE": cache.path],
            checkerLoadBound: 600, log: { _ in })
        let running = Task { await sup.run() }
        await until { server.loads == [AIVoiceListenBack.modelID] }
        sup.requestStop("asked to stop")
        #expect(await running.value == 0)
        try await Task.sleep(for: .milliseconds(200))
        #expect(server.loads == [AIVoiceListenBack.modelID], "the voice was not loaded after the stop")
        #expect(readStatus(layout)?.phase == .idle)
        #expect(readStatus(layout)?.detail == "asked to stop")
    }

    /// On a Mac without the memory for the check, nothing changes: only
    /// the voice is loaded, though the check is on the disk.
    @Test func withoutTheMemoryForItTheCheckIsNeverLoaded() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = try downloadedCheck(root)
        let server = StandInModelServer()
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: false, runner: StandInDownload { _ in }, environment: ["HF_HUB_CACHE": cache.path], log: { _ in })
        let running = Task { await sup.run() }
        await until { readStatus(layout)?.phase == .ready }
        try await Task.sleep(for: .milliseconds(100))
        #expect(server.loads == [AIVoiceModel.stock.id])
        sup.requestStop("test over")
        #expect(await running.value == 0)
    }

    /// A check that will not load changes nothing else: the server keeps
    /// running with the voice, and nothing is downloaded when it is there.
    @Test func aCheckThatWillNotLoadLeavesTheVoiceRunning() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let cache = try downloadedCheck(root)
        let server = StandInModelServer(failingIDs: [AIVoiceListenBack.modelID])
        let download = StandInDownload { _ in }
        let sup = AIVoiceSupervisor(
            options: .init(folder: layout.root, model: .stock), http: server,
            doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")), installer: installer,
            servers: StandInServerLauncher(), clock: fastClock, links: links, watchesSignals: false,
            listenBack: true, runner: download, environment: ["HF_HUB_CACHE": cache.path], log: { _ in })
        let running = Task { await sup.run() }
        await until { server.loads.count >= 3 }
        try await Task.sleep(for: .milliseconds(100))
        #expect(server.loads == [AIVoiceListenBack.modelID, AIVoiceModel.stock.id, AIVoiceListenBack.modelID],
                "tried before the voice, then once more when the voice was free, as before")
        #expect(download.runs.isEmpty, "already downloaded")
        #expect(readStatus(layout)?.phase == .ready)
        #expect(await AIVoiceRuntime(layout: layout, supported: true, http: server, home: root, environment: [:], lock: "x")
            .readyServer(for: .stock) != nil, "the voice still answers")
        sup.requestStop("test over")
        #expect(await running.value == 0, "stopped as asked, not as failed")
    }

    /// A model that loads clears the back-off an earlier failure left, so
    /// the next failure waits a minute again, not twice as long.
    @Test func aSuccessfulLoadClearsTheBackoff() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        let earlier = AIVoiceBackoff.after(AIVoiceBackoff.after(nil, reason: "r", now: Date()), reason: "r", now: Date())
        try AIVoiceRuntime.encoder.encode(earlier).write(to: layout.backoffFile)
        let server = StandInModelServer()
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let sup = supervisor(layout.root, model: .stock, server: server, launcher: StandInServerLauncher(),
                             installer: installer, links: links)
        let running = Task { await sup.run() }
        await until { readStatus(layout)?.phase == .ready }
        #expect(!FileManager.default.fileExists(atPath: layout.backoffFile.path), "cleared once the model loaded")
        sup.requestStop("test over")
        #expect(await running.value == 0)
    }

    /// The failure is explained only from what this run wrote: an earlier
    /// run's error at the end of the log is not this failure's reason.
    @Test func aFailureIsNotExplainedByAnEarlierRunsError() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        try FileManager.default.createDirectory(at: layout.logFolder, withIntermediateDirectories: true)
        try Data("Traceback (most recent call last):\nOldError: from an earlier run\n".utf8).write(to: layout.serverLog)
        let launcher = StandInServerLauncher { layout in
            let handle = try? FileHandle(forWritingTo: layout.serverLog)
            _ = try? handle?.seekToEnd()
            handle?.write(Data("INFO:     Started server process [4242]\n".utf8))
            try? handle?.close()
        }
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let sup = supervisor(layout.root, model: .stock, server: StandInModelServer(failing: [.stock]), launcher: launcher,
                             installer: installer, links: links)
        #expect(await sup.run() == 1)
        #expect(readStatus(layout)?.detail
                == "loading the voice model failed: HTTP 500: Internal Server Error; see \(layout.serverLog.path)")
    }

    /// A model that cannot load: the status names the error the server
    /// wrote to its log (not "HTTP 500: Internal Server Error", and not an
    /// earlier run's error), the run fails, and a back-off is left behind.
    @Test func aFailedLoadSaysWhyAndLeavesABackoff() async throws {
        let root = try scratch()
        let (layout, installer) = try installedLayout(root.appendingPathComponent("rt"))
        try FileManager.default.createDirectory(at: layout.logFolder, withIntermediateDirectories: true)
        try Data("Traceback (most recent call last):\nOldError: from an earlier run\n".utf8).write(to: layout.serverLog)
        let launcher = StandInServerLauncher { layout in
            let handle = try? FileHandle(forWritingTo: layout.serverLog)
            _ = try? handle?.seekToEnd()
            handle?.write(Data("""
            INFO:     Started server process [4242]
            ERROR:    Exception in ASGI application
            Traceback (most recent call last):
              File "mlx_audio/server.py", line 210, in load_model
            ValueError: [metal::malloc] Attempting to allocate 9663676416 bytes which is greater than the maximum allowed buffer size
            INFO:     127.0.0.1 - "POST /v1/models HTTP/1.1" 500 Internal Server Error

            """.utf8))
            try? handle?.close()
        }
        let server = StandInModelServer(failing: [.stock])
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let sup = supervisor(layout.root, model: .stock, server: server, launcher: launcher, installer: installer, links: links)
        #expect(await sup.run() == 1)
        let status = try #require(readStatus(layout))
        #expect(status.phase == .failed)
        #expect(status.detail == "loading the voice model failed: HTTP 500: ValueError: [metal::malloc] Attempting to allocate 9663676416 bytes which is greater than the maximum allowed buffer size")
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: server, launcher: CountingLauncher(),
                                     home: root, environment: [:], lock: "x")
        let backoff = try #require(runtime.backoff())
        #expect(backoff.failures == 1)
        #expect(backoff.blocks(Date()))
        #expect(!launcher.process.isRunning)
    }
}

// MARK: - Saying why a load failed

@Suite struct AIVoiceLoadFailureTests {
    @Test func theServersOwnWordsComeFirstThenItsLogThenTheStatus() throws {
        let root = try scratch()
        let log = root.appendingPathComponent("server.log")
        try Data("OSError: an earlier run\nINFO: ok\n".utf8).write(to: log)
        let earlier = UInt64(try Data(contentsOf: log).count)
        let handle = try FileHandle(forWritingTo: log)
        _ = try handle.seekToEnd()
        handle.write(Data("Traceback (most recent call last):\n  File \"x.py\"\n\u{1B}[31mhuggingface_hub.errors.LocalEntryNotFoundError: Cannot find the requested files in the disk cache\u{1B}[0m\nINFO: 500\n".utf8))
        try handle.close()

        #expect(AIVoiceSupervisor.loadFailure(code: 500, body: Data(#"{"detail":"is not a model Vitruvian Speaker uses"}"#.utf8), serverLog: log)
                == "HTTP 500: is not a model Vitruvian Speaker uses")
        #expect(AIVoiceSupervisor.loadFailure(code: 503, body: Data("model busy".utf8), serverLog: log) == "HTTP 503: model busy")
        #expect(AIVoiceSupervisor.loadFailure(code: 500, body: Data("Internal Server Error".utf8), serverLog: log, from: earlier)
                == "HTTP 500: huggingface_hub.errors.LocalEntryNotFoundError: Cannot find the requested files in the disk cache")
        // This run's last error, not its first.
        let two = root.appendingPathComponent("two.log")
        try Data("OSError: an earlier run\n".utf8).write(to: two)
        let start = UInt64(try Data(contentsOf: two).count)
        let more = try FileHandle(forWritingTo: two)
        _ = try more.seekToEnd()
        more.write(Data("RuntimeError: a first try\nERROR: retrying\nMemoryError: the one that ended it\nINFO: 500\n".utf8))
        try more.close()
        #expect(AIVoiceSupervisor.loadFailure(code: 500, body: Data("Internal Server Error".utf8), serverLog: two, from: start)
                == "HTTP 500: MemoryError: the one that ended it")
        #expect(AIVoiceSupervisor.lastError(inLog: two, from: UInt64(try Data(contentsOf: two).count)) == nil,
                "nothing after the offset, nothing found")
        #expect(AIVoiceSupervisor.lastError(inLog: two, from: 1 << 40) == "MemoryError: the one that ended it",
                "an offset past the end (the log was replaced) reads it all")
        let quiet = root.appendingPathComponent("quiet.log")
        try Data("INFO: nothing wrong here\n".utf8).write(to: quiet)
        #expect(AIVoiceSupervisor.loadFailure(code: 500, body: Data("Internal Server Error".utf8), serverLog: quiet)
                == "HTTP 500: Internal Server Error; see \(quiet.path)")
    }
}

// MARK: - The back-off after a failure

@Suite struct AIVoiceBackoffTests {
    let now = Date(timeIntervalSince1970: 4_000_000)

    @Test func theWaitGrowsWithEachFailureToHalfAnHour() {
        let first = AIVoiceBackoff.after(nil, reason: "r", now: now)
        #expect(first.failures == 1 && first.until == now.addingTimeInterval(60))
        let second = AIVoiceBackoff.after(first, reason: "r", now: now)
        #expect(second.until == now.addingTimeInterval(120))
        var many = second
        for _ in 0..<20 { many = AIVoiceBackoff.after(many, reason: "r", now: now) }
        #expect(many.until == now.addingTimeInterval(30 * 60))
        #expect(first.blocks(now.addingTimeInterval(59)) && !first.blocks(now.addingTimeInterval(60)))
        #expect(first.line(now: now) == "The AI voice failed (r); it tries again in 1 min, or now with Prepare")
    }

    /// While the back-off lasts an announcement starts nothing: the Mac
    /// voice speaks at once. Asking to prepare starts it anyway and clears
    /// the back-off; once it has run out, an announcement starts it again.
    @Test func duringTheBackoffAnnouncementsUseTheMacVoiceAndPrepareOverridesIt() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
        try FileManager.default.createDirectory(at: layout.root, withIntermediateDirectories: true)
        let fake = FakeAIVoiceClock(now)
        let backoff = AIVoiceBackoff.after(nil, reason: "loading the voice model failed: out of memory", now: now)
        try AIVoiceRuntime.encoder.encode(backoff).write(to: layout.backoffFile)
        let launcher = CountingLauncher()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServerHere(), launcher: launcher,
                                     home: root, environment: [:], clock: fake.clock)

        let log = EventLog(), messages = EventLog()
        var config = SpeakerConfig()
        config.speakHome = false
        config.speakLocal = true
        config.pauseMedia = false
        config.localEngine = .ai
        let speaker = AIVoiceSpeaker(runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                                     makePlayer: { throw AIVoiceError.noAudio }, clock: fake.clock, log: { _ in })
        let announcer = Announcer(home: FakeHome(log: log), local: FakeLocal(log: log), media: FakeMedia(log: log),
                                  ai: speaker, aiSupported: true, log: { messages.add($0) })
        let outcome = await announcer.announce("Hello there.", config: config, force: true)
        #expect(outcome == .announced(home: .off, local: .spoken, phone: .off))
        #expect(log.has("local:start"), "the Mac voice spoke")
        #expect(launcher.count == 0, "no supervisor, no Python, during the back-off")
        #expect(messages.events.contains { $0.contains("it tries again in 1 min") })

        try runtime.start(model: .stock, force: true)
        #expect(launcher.count == 1, "prepare starts it at once")
        #expect(runtime.backoff() == nil, "and clears the back-off")

        try AIVoiceRuntime.encoder.encode(backoff).write(to: layout.backoffFile)
        try await fake.clock.sleep(61)
        try runtime.start(model: .stock)
        #expect(launcher.count == 2, "after the back-off an announcement starts it again")
    }
}

// MARK: - Socket links

@Suite struct AIVoiceSocketLinkCleanupTests {
    /// Only this account's own links are touched: a dead one named as ours
    /// is swept, a live one stays until its own runtime removes it, and a
    /// file of another name, or anything in a folder others can enter, is
    /// left alone.
    @Test func onlyOurOwnDeadLinksAreSwept() throws {
        let root = try scratch()
        let links = AIVoiceSocketLinks(temporary: root.appendingPathComponent("tmp"), shared: root.appendingPathComponent("shared"))
        let fm = FileManager.default
        let mine = links.folders[0], open = links.folders[1]
        try fm.createDirectory(at: mine, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        try fm.createDirectory(at: open, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o755])
        let live = root.appendingPathComponent("live-sock", isDirectory: true)
        try fm.createDirectory(at: live, withIntermediateDirectories: true)
        let gone = root.appendingPathComponent("gone-sock").path
        func link(_ folder: URL, _ name: String, to target: String) throws -> URL {
            let url = folder.appendingPathComponent(name)
            try fm.createSymbolicLink(atPath: url.path, withDestinationPath: target)
            return url
        }
        let liveLink = try link(mine, UnixSocketHTTP.linkName(for: live), to: live.path)
        let deadLink = try link(mine, "0123456789abcdef", to: gone)
        let staging = try link(mine, ".0123456789abcdef-ABCDEF12", to: gone)
        let foreign = try link(mine, "not-ours", to: gone)
        let elsewhere = try link(open, "fedcba9876543210", to: gone)

        let removed = links.sweepDangling()
        #expect(Set(removed) == [deadLink.path, staging.path])
        func exists(_ url: URL) -> Bool { (try? fm.destinationOfSymbolicLink(atPath: url.path)) != nil }
        #expect(exists(liveLink) && exists(foreign) && exists(elsewhere))

        links.remove(linkTo: root.appendingPathComponent("other", isDirectory: true))
        #expect(exists(liveLink), "a link to another folder is not ours to remove")
        links.remove(linkTo: live)
        #expect(!exists(liveLink))
    }
}

// MARK: - A cancel is a cancel, through the socket

/// A server on a Unix socket that answers each connection with `answer`
/// and then keeps it open until the client closes it, like a server that
/// is still generating.
private final class HoldingServer: @unchecked Sendable {
    let folder: URL
    let name = "s"
    let accepted = EventLog()
    private let fd: Int32

    init(answer: Data) throws {
        folder = try scratch()
        let path = folder.appendingPathComponent(name).path
        fd = socket(AF_UNIX, SOCK_STREAM, 0)
        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutableBytes(of: &addr.sun_path) { raw in for (i, b) in path.utf8.enumerated() { raw[i] = b } }
        addr.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        let bound = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
        }
        try #require(bound == 0, "bind \(String(cString: strerror(errno)))")
        listen(fd, 4)
        let fd = self.fd, accepted = self.accepted
        Thread {
            while true {
                let client = accept(fd, nil, nil)
                guard client >= 0 else { return }
                var buffer = [UInt8](repeating: 0, count: 4096)
                _ = read(client, &buffer, buffer.count)
                accepted.add("request")
                answer.withUnsafeBytes { raw in _ = write(client, raw.baseAddress, raw.count) }
                // Held open until the client hangs up.
                while read(client, &buffer, buffer.count) > 0 {}
                accepted.add("hung up")
                Darwin.close(client)
            }
        }.start()
    }

    /// No limit on how long a read waits: these tests are about a cancel,
    /// and with the suite run 60 times at once the request's own limit could
    /// run out before the cancel came (#5749).
    var http: UnixSocketHTTP { UnixSocketHTTP(folder: folder, name: name, idleLimit: .infinity) }

    func close() { Darwin.close(fd) }
}

private final class RecordingPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var bytes = 0
    var received: Int { lock.withLock { bytes } }
    func enqueue(_ pcm: Data) throws { lock.withLock { bytes += pcm.count } }
    func finish() async throws {}
    func stop() {}
}

/// Waits, when told to finish, for the server to see the hang-up.
private final class HangUpPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var bytes = 0
    private var hungUp = false
    let server: HoldingServer
    init(server: HoldingServer) { self.server = server }
    var received: Int { lock.withLock { bytes } }
    var hungUpAtFinish: Bool { lock.withLock { hungUp } }
    func enqueue(_ pcm: Data) throws { lock.withLock { bytes += pcm.count } }
    func finish() async throws {
        await until({ server.accepted.has("hung up") }, within: .seconds(60))
        let seen = server.accepted.has("hung up")
        lock.withLock { hungUp = seen }
    }
    func stop() {}
}

@Suite struct AIVoiceCancelTests {
    let request: URLRequest = {
        var r = URLRequest(url: URL(string: "http://localhost/v1/audio/speech")!, timeoutInterval: 60)
        r.httpMethod = "POST"
        r.httpBody = Data("{}".utf8)
        return r
    }()

    @Test func cancellingAStreamThrowsCancellation() async throws {
        let server = try HoldingServer(answer: Data("HTTP/1.1 200 OK\r\n\r\nabc".utf8))
        defer { server.close() }
        let pieces = EventLog()
        let task = Task {
            for try await _ in server.http.stream(request) { pieces.add("piece") }
        }
        await until { pieces.has("piece") }
        task.cancel()
        await #expect(throws: CancellationError.self) { try await task.value }
    }

    /// Audio past the text's length limit closes the server's stream at the
    /// cut: the server sees the hang-up while the speech is still finishing,
    /// so it stops making audio. Dropping the reader alone does not hang up.
    @Test func audioPastTheLengthLimitHangsUpOnTheServer() async throws {
        // 0.2 s of audio, then held open like a server still generating.
        let server = try HoldingServer(answer: Data("HTTP/1.1 200 OK\r\n\r\n".utf8) + Data(count: 9_600))
        defer { server.close() }
        let player = HangUpPlayer(server: server)
        try await AIVoiceSpeaker.play(
            server.http.stream(request), makePlayer: { player }, text: "Ran on.", started: { _ in },
            log: { _ in }, pacing: .fixedPrebuffer, runOnLimit: 0.1)
        #expect(player.hungUpAtFinish, "the server saw the hang-up before the speech finished")
        #expect(player.received == 4_800, "0.1 s played")
    }

    @Test func cancellingASendThrowsCancellation() async throws {
        let server = try HoldingServer(answer: Data("HTTP/1.1 200 OK\r\n\r\nabc".utf8))
        defer { server.close() }
        let task = Task { try await server.http.send(request) }
        await until { server.accepted.has("request") }
        task.cancel()
        await #expect(throws: CancellationError.self) { _ = try await task.value }
    }

    /// QA saw a cancel during playback reported as spoken: the speech now
    /// throws `CancellationError`, so the announcer reports it cancelled.
    @Test func cancellingDuringPlaybackIsNotSpoken() async throws {
        let server = try HoldingServer(answer: Data("HTTP/1.1 200 OK\r\n\r\n".utf8) + Data(count: 9_600))
        defer { server.close() }
        let root = try scratch()
        let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
        try FileManager.default.createDirectory(at: layout.root, withIntermediateDirectories: true)
        let held = try LiveLock.hold(at: layout.supervisorLock)
        defer { held.release() }
        let record = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: getpid(), started: Date())
        try AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile)
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: StandInModelServer(loaded: [.stock]),
                                     launcher: CountingLauncher(), home: root, environment: [:])
        let player = RecordingPlayer()
        // A clock that does not move: the speech's own waits (for the first
        // audio, its time limit) cannot run out before the cancel comes.
        let clock = TickClock()
        let speaker = AIVoiceSpeaker(runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                                     streamer: server.http, makePlayer: { player }, clock: clock.clock,
                                     pacing: .fixedPrebuffer, log: { _ in })
        let task = Task { try await speaker.speak("Hello there, this is a longer sentence.", voiceID: "aiden") { _ in } }
        await until { player.received > 0 }
        task.cancel()
        await #expect(throws: CancellationError.self) { try await task.value }
    }
}
