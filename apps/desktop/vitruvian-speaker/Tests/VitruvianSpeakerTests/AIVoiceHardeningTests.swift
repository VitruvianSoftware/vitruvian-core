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

// The AI voice's hardening (PR #5639 review): failures that stay visible,
// one model at a time, no replay after audio was heard, a first-audio time
// limit, the Unix socket, the door, process lifetimes, and the supervisor's
// decisions. Nothing here starts Python or touches the network; the one
// socket is a stand-in server in a scratch folder.

private func scratch() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("aiv-\(UUID().uuidString.prefix(8))", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private final class Launches: AIVoiceLaunching, @unchecked Sendable {
    private let lock = NSLock()
    private var _count = 0
    var count: Int { lock.withLock { _count } }
    func launchSupervisor(arguments: [String]) throws { lock.withLock { _count += 1 } }
}

/// A server that answers `GET /v1/models` with `loaded`.
private struct ModelsServer: AIVoiceHTTP {
    var loaded: [AIVoiceModel]
    func send(_ request: URLRequest) async throws -> (Data, Int) {
        let list = loaded.map { ["id": $0.id] }
        return (try JSONSerialization.data(withJSONObject: ["object": "list", "data": list]), 200)
    }
}

private struct NoServer: AIVoiceHTTP {
    func send(_ request: URLRequest) async throws -> (Data, Int) { throw URLError(.cannotConnectToHost) }
}

private struct Streamer: AIVoiceStreaming {
    let make: @Sendable () -> AsyncThrowingStream<Data, Error>
    func stream(_ request: URLRequest) -> AIVoiceAudioStream { AIVoiceAudioStream(make()) }
}

/// A clock that only moves when it is slept on, so a wait of minutes
/// runs at once. `onSleep` is told the sleep's number, from 1.
final class FakeAIVoiceClock: @unchecked Sendable {
    private let lock = NSLock()
    private var time: Date
    private var count = 0
    private var hook: (@Sendable (Int) -> Void)?

    init(_ start: Date = Date()) { time = start }

    var now: Date { lock.withLock { time } }
    var sleeps: Int { lock.withLock { count } }
    func onSleep(_ hook: @escaping @Sendable (Int) -> Void) { lock.withLock { self.hook = hook } }

    var clock: AIVoiceClock {
        AIVoiceClock(now: { self.now }, sleep: { seconds in
            let (n, hook) = self.lock.withLock { () -> (Int, (@Sendable (Int) -> Void)?) in
                self.time += seconds
                self.count += 1
                return (self.count, self.hook)
            }
            hook?(n)
            await Task.yield()
        })
    }
}

private final class Player: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var _pieces: [Data] = []
    var pieces: [Data] { lock.withLock { _pieces } }
    private(set) var stopped = false
    func enqueue(_ pcm: Data) throws { lock.withLock { _pieces.append(pcm) } }
    func finish() async throws {}
    func stop() { stopped = true }
}

private final class ScriptedAIVoice: AIVoiceSpeaking, @unchecked Sendable {
    let error: Error
    init(_ error: Error) { self.error = error }
    func speak(_ text: String, voiceID: String, started: @escaping @Sendable (Double) async -> Void) async throws {
        await started(1)
        throw error
    }
}

/// A runtime whose supervisor looks alive (this test holds its lock) with
/// `loaded` in its server.
private func liveRuntime(_ root: URL, loaded: [AIVoiceModel]) throws -> (AIVoiceRuntime, LiveLock) {
    let layout = AIVoiceLayout(root: root)
    let held = try LiveLock.hold(at: layout.supervisorLock)
    let record = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: getpid(), started: Date())
    try AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile)
    let runtime = AIVoiceRuntime(layout: layout, supported: true, http: ModelsServer(loaded: loaded),
                                 launcher: Launches(), home: root, environment: [:])
    return (runtime, held)
}

private func announcerConfig() -> SpeakerConfig {
    var c = SpeakerConfig()
    c.speakHome = false
    c.speakLocal = true
    c.pauseMedia = false
    c.localEngine = .ai
    return c
}

// MARK: - The supervisor's decisions

@Suite struct AIVoiceSupervisorCoreTests {
    let start = Date(timeIntervalSince1970: 2_000_000)

    func core(door: VitruvianSpeakerProfile.Door = .app) -> AIVoiceSupervisorCore {
        AIVoiceSupervisorCore(policy: AIVoiceIdlePolicy(), door: door, started: start)
    }

    @Test func itLoadsTheWantedModelOnce() {
        var c = core()
        #expect(c.tick(.init(now: start, wanted: .stock)) == [.warm(.stock, unload: [])])
        #expect(c.tick(.init(now: start, wanted: .stock)).isEmpty, "already loading")
        c.warmed(.stock, at: start)
        #expect(c.tick(.init(now: start, wanted: .stock)).isEmpty, "already loaded")
    }

    @Test func aFailedLoadStopsWithItsReasonAsAFailure() {
        var c = core()
        _ = c.tick(.init(now: start, wanted: .stock))
        let action = c.warmFailed(.stock, reason: "offline")
        #expect(action == .stop(reason: "loading the voice model failed: offline", failed: true))
        #expect(c.stopped == action)
        #expect(c.tick(.init(now: start, wanted: .stock, stopRequested: "asked")).isEmpty, "the failure is not replaced")
    }

    @Test func atMostOneModelIsLoadedAndSwitchingBackLoadsItAgain() {
        var c = core()
        _ = c.tick(.init(now: start, wanted: .design))
        c.warmed(.design, at: start)
        // After designing: the model that speaks saved voices replaces it.
        #expect(c.tick(.init(now: start, wanted: .clone)) == [.warm(.clone, unload: [.design])])
        c.unloaded(.design)
        #expect(c.loaded.isEmpty, "an unloaded model is no longer counted")
        c.warmed(.clone, at: start)
        #expect(c.loaded == [.clone])
        // A second design loads the design model again: it is not still
        // counted as loaded after it was unloaded.
        #expect(c.tick(.init(now: start, wanted: .design)) == [.warm(.design, unload: [.clone])])
        c.unloaded(.clone)
        c.warmed(.design, at: start)
        #expect(c.loaded == [.design])
    }

    @Test func itStopsWhenIdleWhenItsAppQuitsOrItsServerDies() {
        var idle = core()
        #expect(idle.tick(.init(now: start.addingTimeInterval(5 * 60), wanted: .stock))
                == [.stop(reason: "not used for 5 minutes", failed: false)])
        var used = core()
        #expect(used.tick(.init(now: start.addingTimeInterval(5 * 60), lastUsed: start.addingTimeInterval(60), wanted: .stock))
                == [.warm(.stock, unload: [])])
        var owner = core()
        #expect(owner.tick(.init(now: start, ownerAlive: false, wanted: .stock))
                == [.stop(reason: "the app that started it quit", failed: false)])
        var dead = core()
        #expect(dead.tick(.init(now: start, pythonRunning: false, wanted: .stock))
                == [.stop(reason: "the speech server stopped unexpectedly", failed: true)])
        var asked = core()
        #expect(asked.tick(.init(now: start, wanted: .stock, stopRequested: "asked to stop"))
                == [.stop(reason: "asked to stop", failed: false)])
    }

    /// "Prepare now" holds no claim open while the model downloads: a
    /// load in progress is use, however long it takes, and the idle time
    /// counts from when the model became ready, not from the start.
    @Test func aLoadInProgressIsNotIdleAndTheIdleClockStartsWhenReady() {
        var c = core()
        #expect(c.tick(.init(now: start, wanted: .stock)) == [.warm(.stock, unload: [])])
        let downloaded = start.addingTimeInterval(40 * 60)
        #expect(c.tick(.init(now: downloaded, lastUsed: start, wanted: .stock)).isEmpty, "not stopped while it loads")
        c.warmed(.stock, at: downloaded)
        #expect(c.readySince == downloaded)
        #expect(c.tick(.init(now: downloaded.addingTimeInterval(4 * 60), lastUsed: start, wanted: .stock)).isEmpty,
                "the install and download did not count as idle")
        #expect(c.tick(.init(now: downloaded.addingTimeInterval(5 * 60), lastUsed: start, wanted: .stock))
                == [.stop(reason: "not used for 5 minutes", failed: false)])
    }

    /// An announcement is use for as long as it holds its claim, and the
    /// idle time counts from when the claim ended, not from when it began.
    /// On 2026-12-14 an announcement that started at 17:45:10 held its claim
    /// until it timed out at 17:49:50; it wrote no "used" mark at the end (a
    /// failed one never did), and the server stopped as idle at 17:50:11,
    /// 21 s later, counting from the start.
    @Test func theIdleClockCountsFromWhenTheLastClaimEnded() {
        var c = core()
        _ = c.tick(.init(now: start, wanted: .stock))
        c.warmed(.stock, at: start)
        let speaking = AIVoiceWaiter(model: .stock, pid: 4242, since: start)
        let ended = start.addingTimeInterval(280)
        #expect(c.tick(.init(now: ended, lastUsed: start, wanted: .stock, waiters: [speaking])).isEmpty,
                "in use while the claim is held")
        #expect(c.tick(.init(now: start.addingTimeInterval(301), lastUsed: start, wanted: .stock)).isEmpty,
                "21 s after the announcement ended is not five idle minutes")
        #expect(c.tick(.init(now: ended.addingTimeInterval(299), lastUsed: start, wanted: .stock)).isEmpty)
        #expect(c.tick(.init(now: ended.addingTimeInterval(300), lastUsed: start, wanted: .stock))
                == [.stop(reason: "not used for 5 minutes", failed: false)])
    }

    @Test func itStopsWhenTheOtherSideIsChosen() {
        var app = core(door: .app)
        #expect(app.tick(.init(now: start, chosen: .extension, wanted: .stock))
                == [.stop(reason: "the other Vitruvian Speaker is the one in use", failed: false)])
        var mine = core(door: .app)
        #expect(mine.tick(.init(now: start, chosen: .app, wanted: .stock)) == [.warm(.stock, unload: [])])
        var nobody = core(door: .extension)
        #expect(nobody.tick(.init(now: start, chosen: nil, wanted: .stock)) == [.warm(.stock, unload: [])])
    }
}

// MARK: - Waiting on a failure

@Suite struct AIVoiceWaitTests {
    /// On a clock that moves only when the wait sleeps: the failure
    /// written after the third look ends the wait at the fourth, not at the
    /// 30 s limit (600 looks). No real time is measured.
    @Test func aFreshFailureEndsTheWaitAtOnce() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let held = try LiveLock.hold(at: layout.supervisorLock)
        defer { held.release() }
        let fake = FakeAIVoiceClock()
        fake.onSleep { n in
            guard n == 3 else { return }
            let failed = AIVoiceStatus(phase: .failed, detail: "loading the voice model failed: offline", updated: fake.now)
            try? AIVoiceRuntime.encoder.encode(failed).write(to: layout.statusFile)
        }
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServer(), launcher: Launches(), home: root,
                                     environment: [:], clock: fake.clock)
        await #expect(throws: AIVoiceError.notReady("Error: loading the voice model failed: offline")) {
            _ = try await runtime.waitUntilReady(model: .stock, timeout: 30, poll: 0.05)
        }
        #expect(fake.sleeps == 3, "it ended at the failure")
    }

    @Test func aStaleFailureOnlyStartsANewAttempt() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let fake = FakeAIVoiceClock()
        let old = AIVoiceStatus(phase: .failed, detail: "offline", updated: fake.now.addingTimeInterval(-3600))
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try AIVoiceRuntime.encoder.encode(old).write(to: layout.statusFile)
        let launches = Launches()
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServer(), launcher: launches, home: root,
                                     environment: [:], clock: fake.clock)
        await #expect(throws: AIVoiceError.timedOut) {
            _ = try await runtime.waitUntilReady(model: .stock, timeout: 30, poll: 1)
        }
        #expect(launches.count >= 2, "a supervisor was started, and started again when none came up")
        #expect(AIVoiceRuntime.isFreshFailure(old, since: Date()) == false)
        #expect(AIVoiceRuntime.isFreshFailure(AIVoiceStatus(phase: .failed), since: Date().addingTimeInterval(-5)))
    }
}

// MARK: - Speaking

@Suite struct AIVoiceSpeakingRulesTests {
    /// A stream that never sends audio ends with the first-audio error,
    /// not the whole speech time limit's `.timedOut`. The clock's sleeps
    /// return at once, so nothing here waits in real time.
    @Test func noFirstAudioInTimeGivesUpQuickly() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root, loaded: [.stock])
        defer { held.release() }
        let fake = FakeAIVoiceClock()
        let speaker = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            streamer: Streamer { AsyncThrowingStream { _ in } }, makePlayer: { Player() },
            firstAudioTimeout: 0.3, clock: fake.clock, log: { _ in })
        await #expect(throws: AIVoiceError.firstAudioTimedOut(0.3)) {
            try await speaker.speak("Hello there.", voiceID: "aiden") { _ in }
        }
        #expect(fake.sleeps == 1, "it gave up after the first-audio wait alone")
    }

    /// Through `speak`, with its first-audio and speech time limits on the
    /// same clock: a 60 s announcement at half speed has its first word by
    /// the 30 s cap (not given up on as having no audio, which only asks for
    /// it to arrive), one pause when the cushion runs out, and is heard in
    /// full before the speech time limit.
    @Test func aLongAnnouncementAtHalfSpeedIsNotCutOffByTheTimeLimits() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root, loaded: [.stock])
        defer { held.release() }
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        // Aiden measured at 3.04 words a second; the estimate is made 15% slower.
        let spoken = text(takingSeconds: 60, at: 3.04)
        let script = speechPieces(seconds: 60, at: 0.5)
        let streamer = ScriptShares(script, of: spoken, on: clock)
        let speaker = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            streamer: streamer, makePlayer: { player }, clock: clock.clock, log: { _ in })
        let limit = AIVoiceSpeed.timeLimit(for: spoken, wordsPerSecond: AIVoiceSpeed.wordsPerSecond(measured: 3.04))
        try await speaker.speak(spoken, voiceID: "aiden") { _ in }
        let first = try #require(player.pieces.first)
        #expect(first.at > AIVoiceSpeaker.firstAudioTimeout, "it waited past the first-audio limit")
        #expect(first.at <= 30 + 0.64, "but not past the cap on the first word")
        #expect(try #require(player.endsAt) < limit, "and it was heard in full before the time limit (\(limit) s)")
        #expect(player.gaps.count == 1, "with one pause: \(player.gaps)")
        let pause = try #require(player.gaps.first)
        // The estimate (70.6 s, for speech that takes 60 s) is made long on
        // purpose, so the cushion is larger and the pause longer than the 36 s
        // an exact estimate would give.
        #expect(abs(pause - 48) < 2, "of about 48 s, 60 s in: \(pause) s")
        #expect(player.bytes == script.count * 15_360)
        #expect(!player.stopped)
    }

    /// 120 s of speech at half speed takes 240 s to make, and `speak` allows
    /// 280 s. The first word is at the 30 s cap, the audio runs dry about
    /// 60 s in, and the cut for the time limit falls at 280 - (120 + 5) = 155 s
    /// (the speech, and 5 s over), by which what is held is enough for the
    /// rest, so it plays through to about 246 s. With a reserve of 1.25 times the speech the cut
    /// fell at 127 s, before that cushion was ready, and every piece after it
    /// played as it landed: 73 gaps and 89 s of silence. One pause is about
    /// 95 s long; no pause, with the start capped, is not possible.
    @Test func aVeryLongAnnouncementAtHalfSpeedPausesOnceAndIsNotCutOff() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root, loaded: [.stock])
        defer { held.release() }
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let spoken = text(takingSeconds: 120, at: 3.04)
        let script = speechPieces(seconds: 120, at: 0.5)
        let speaker = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            streamer: ScriptShares(script, of: spoken, on: clock), makePlayer: { player },
            clock: clock.clock, log: { _ in })
        let limit = AIVoiceSpeed.timeLimit(for: spoken, wordsPerSecond: AIVoiceSpeed.wordsPerSecond(measured: 3.04))
        #expect(limit == 280)
        try await speaker.speak(spoken, voiceID: "aiden") { _ in }
        let first = try #require(player.pieces.first)
        #expect(first.at <= 30 + 0.64)
        #expect(player.gaps.count == 1, "\(player.gaps.count) pauses, \(player.gaps.reduce(0, +)) s of silence: \(player.gaps.prefix(5))")
        let pause = try #require(player.gaps.first)
        #expect(abs(pause - 104) < 3, "the pause is \(pause) s")
        let ends = try #require(player.endsAt)
        #expect(ends < limit - 15, "it ends at \(ends) s, with room before the \(limit) s limit")
        #expect(player.bytes == script.count * 15_360)
        #expect(!player.stopped)
    }

    /// The same cut, through `speak`, which is what hands `play` the time
    /// limit. A one-word text (estimated at 1 s, so a limit of 18 s) whose
    /// speech turns out much longer, arriving at a fifth of real time: the
    /// more has arrived, the less time is left to hear it in, so playback
    /// is due at 11.2 s, when the seventh piece lands. With no limit passed
    /// it would wait for the hold limit and start at 17.6 s.
    @Test func speakPassesTheTimeLimitSoTheCutBinds() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root, loaded: [.stock])
        defer { held.release() }
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let script = speechPieces(20, every: 1.6)
        let speaker = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            streamer: Streamer { timedStream(script, on: clock).base }, makePlayer: { player },
            clock: clock.clock, log: { _ in })
        // The speech time limit ends this one; how it ends is not the point.
        _ = try? await speaker.speak("x", voiceID: "aiden") { _ in }
        #expect(LocalSpeaker.timeLimit(for: "x") == 18)
        let first = try #require(player.pieces.first)
        #expect(first.at <= 11.2 + 0.01, "started at \(first.at) s")
        #expect(first.at > 9, "and not at once: it did hold the audio back")
    }

    /// A voice told to speak slowly ("Fireside"): its reference clip has 20
    /// words in 10 s, 2.0 words a second, so 60 s of its speech is 120 words,
    /// which the Mac voice's 2.5 words a second would call 48 s and the
    /// voice's own speed, less the 15% safety, calls 70.6 s. On a 60 s text
    /// at half speed that is the difference between one pause and a stutter.
    @Test func aSlowSavedVoiceOnALongTextAtHalfSpeedPausesAtMostOnce() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root, loaded: [.clone])
        defer { held.release() }
        let store = AIVoiceStore(root: root.appendingPathComponent("ai-voices"))
        let transcript = Array(repeating: "slow", count: 20).joined(separator: " ")
        let reference = AIVoiceClip.wav(int16: [Int16](repeating: 0, count: 10 * AIVoiceAudio.sampleRate))
        let voice = try store.save(name: "Fireside", transcript: transcript, source: .designed, wav: reference)
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let script = speechPieces(seconds: 60, at: 0.5)
        let spoken = text(takingSeconds: 60, at: 2.0)
        let speaker = AIVoiceSpeaker(
            runtime: runtime, store: store, streamer: ScriptShares(script, of: spoken, on: clock),
            makePlayer: { player }, clock: clock.clock, log: { _ in })
        try await speaker.speak(spoken, voiceID: voice.id) { _ in }
        #expect(player.gaps.count <= 1, "\(player.gaps.count) pauses, \(player.gaps.reduce(0, +)) s of silence")
        #expect(player.bytes == script.count * 15_360)
        let first = try #require(player.pieces.first)
        #expect(first.at <= 30 + 0.64)
        #expect(try #require(player.endsAt) < 3 * 70.6 + 15, "heard in full before the voice's own time limit")
    }

    /// Serena speaks 2.54 words a second, near the Mac voice's 2.5. A voice
    /// 10% slower than measured (and, at the edge of the safe range, 15%
    /// slower) on long texts at half speed has one pause at most, not the
    /// stutter an estimate that is only a few percent long gave. (At 120 s,
    /// 20% slower would take longer than the 280 s allowed, whatever is
    /// estimated.)
    @Test func aVoiceTenPercentSlowerThanMeasuredStillPausesAtMostOnce() async throws {
        for (seconds, factor) in [(60.0, 0.9), (60.0, 0.85), (120.0, 0.9)] {
            let root = try scratch()
            let (runtime, held) = try liveRuntime(root, loaded: [.stock])
            defer { held.release() }
            let clock = TickClock()
            let player = TimedPlayer(clock: clock)
            // Text that is `seconds` at Serena's measured speed; spoken `factor` times as fast.
            let spoken = text(takingSeconds: seconds, at: 2.54)
            let script = speechPieces(seconds: seconds / factor, at: 0.5)
            let speaker = AIVoiceSpeaker(
                runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                streamer: ScriptShares(script, of: spoken, on: clock), makePlayer: { player },
                clock: clock.clock, log: { _ in })
            let label = "\(seconds) s at \(factor) of Serena's speed"
            try await speaker.speak(spoken, voiceID: "serena") { _ in }
            #expect(player.gaps.count <= 1, "\(label): \(player.gaps.count) pauses, \(player.gaps.reduce(0, +)) s of silence")
            #expect(player.bytes == script.count * 15_360, "\(label)")
            #expect(!player.stopped, "\(label)")
        }
    }

    @Test func aFailureAfterAudioWasHeardIsAnInterruption() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root, loaded: [.stock])
        defer { held.release() }
        let player = Player()
        let speaker = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            streamer: Streamer {
                AsyncThrowingStream { c in
                    c.yield(Data(count: 9_600))
                    c.finish(throwing: AIVoiceError.server("gone"))
                }
            }, makePlayer: { player }, pacing: .fixedPrebuffer, log: { _ in })
        await #expect(throws: AIVoiceError.interrupted("The AI voice server failed: gone")) {
            try await speaker.speak("Hello there.", voiceID: "aiden") { _ in }
        }
        #expect(player.stopped)
    }

    /// The fixed wait (no measuring of the server's speed): the first piece
    /// is played only once 0.15 s are held, and the rest follow as they come.
    /// The clock does not move, so the timer that plays held audio once it
    /// has waited long enough never fires: on the system clock a busy
    /// machine could reach it between the first piece and the second (#5749).
    @Test func withoutMeasuringPlaybackWaitsForTheShortPrebuffer() async throws {
        let player = Player()
        let started = EventLog()
        let clock = TickClock()
        try await AIVoiceSpeaker.play(
            AIVoiceAudioStream(AsyncThrowingStream { c in
                for _ in 0..<4 { c.yield(Data(count: 4_800)) }
                c.finish()
            }), makePlayer: { player }, text: "x", started: { _ in started.add("started") }, log: { _ in },
            pacing: .fixedPrebuffer, clock: clock.clock)
        #expect(player.pieces.map(\.count) == [9_600, 4_800, 4_800],
                "the first 4,800 bytes are under the 7,200 prebuffer, so they waited for the second")
        #expect(started.events == ["started"])
        #expect(AIVoiceSpeaker.prebufferBytes == 7_200, "0.15 s of 24 kHz 16-bit mono")
        #expect(AIVoicePacing.fixedPrebuffer.prebuffer == AIVoiceAudio.seconds(ofPCMBytes: AIVoiceSpeaker.prebufferBytes))
    }

    @Test func theAnnouncerDoesNotReplayAnInterruptedAnnouncement() async {
        let log = EventLog(), messages = EventLog()
        let local = FakeLocal(log: log)
        let announcer = Announcer(home: FakeHome(log: log), local: local, media: FakeMedia(log: log),
                                  ai: ScriptedAIVoice(AIVoiceError.interrupted("gone")), aiSupported: true,
                                  log: { messages.add($0) })
        let outcome = await announcer.announce("Hello there.", config: announcerConfig(), force: true)
        #expect(outcome == .announced(home: .off, local: .spoken, phone: .off))
        #expect(!log.has("local:start"), "the Mac voice does not say it all again")
        #expect(messages.events.contains { $0.contains("not repeating it") })
    }

    @Test func aCancelledAnnouncementSaysNothingMore() async {
        let log = EventLog(), messages = EventLog()
        let local = FakeLocal(log: log)
        let announcer = Announcer(home: FakeHome(log: log), local: local, media: FakeMedia(log: log),
                                  ai: ScriptedAIVoice(CancellationError()), aiSupported: true,
                                  log: { messages.add($0) })
        let outcome = await announcer.announce("Hello there.", config: announcerConfig(), force: true)
        #expect(outcome == .announced(home: .off, local: .failed("Cancelled."), phone: .off))
        #expect(!log.has("local:start"))
    }
}

/// Records what is sent, answering the design request with a WAV, and the
/// live claims in `layout` when the request came.
private final class DesignServer: AIVoiceHTTP, @unchecked Sendable {
    private let lock = NSLock()
    private var _methods: [String] = []
    private var _claims: [[AIVoiceModel]] = []
    let layout: AIVoiceLayout?
    /// Seconds of audio in the sample it answers with.
    let sampleSeconds: Int
    init(layout: AIVoiceLayout? = nil, sampleSeconds: Int = 5) {
        self.layout = layout
        self.sampleSeconds = sampleSeconds
    }
    var methods: [String] { lock.withLock { _methods } }
    var claims: [[AIVoiceModel]] { lock.withLock { _claims } }
    func send(_ request: URLRequest) async throws -> (Data, Int) {
        let live = layout.map { AIVoiceTicket.live(in: $0).map(\.model) } ?? []
        lock.withLock {
            _methods.append(request.httpMethod ?? "GET")
            _claims.append(live)
        }
        return (AIVoiceClip.wav(int16: Array(repeating: 500, count: 24_000 * sampleSeconds)), 200)
    }
}

@Suite struct AIVoiceDesignTests {
    /// The design command leaves models to the supervisor: it sends no
    /// unload of its own (which the supervisor would not know of, so a
    /// second design would wait for a model never loaded again), and asks
    /// for the model that speaks saved voices.
    @Test func designingAsksTheSupervisorRatherThanUnloading() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root.appendingPathComponent("rt"), loaded: [.design])
        defer { held.release() }
        let server = DesignServer()
        let store = AIVoiceStore(root: root.appendingPathComponent("ai-voices"))
        let out = await AIVoiceCommands.design(name: "Narrator", description: "deep", runtime: runtime, store: store,
                                               http: server, progress: { _ in })
        #expect(out.exitCode == 0, "\(out.stderr)")
        #expect(server.methods == ["POST"])
        #expect(try String(contentsOf: runtime.layout.wantedModelFile, encoding: .utf8) == AIVoiceModel.clone.id)
        #expect(store.list().count == 1)
        #expect(out.stdout.last == "Choose it in Settings, or: " + AIVoiceCommands.applyHint(voiceID: store.list()[0].id),
                "the hint it prints is the one --apply is tested to accept")
    }

    /// A description that asks for very slow speech can make the fixed
    /// reference sentence run past 20 s. Nobody gave a clip, so the message
    /// is about the design, not "give a clip of up to 20 seconds"; and
    /// nothing is saved.
    @Test func aDesignedSampleOverTwentySecondsSaysSoInTermsOfTheDesign() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root.appendingPathComponent("rt"), loaded: [.design])
        defer { held.release() }
        let store = AIVoiceStore(root: root.appendingPathComponent("ai-voices"))
        let out = await AIVoiceCommands.design(name: "Fireside", description: "speaks very, very slowly", runtime: runtime,
                                               store: store, http: DesignServer(sampleSeconds: 25), progress: { _ in })
        #expect(out.exitCode != 0)
        let message = out.stderr.joined(separator: "\n")
        #expect(message.contains("designed voice's sample came out 25.0 seconds long"), "\(message)")
        #expect(message.contains("different description"), "\(message)")
        #expect(!message.contains("Give a clip"), "it must not ask for a clip: \(message)")
        #expect(store.list().isEmpty)
    }

    /// The same for a sample too short to copy a voice from: nobody gave a
    /// clip, so the message must not say "The clip is ...".
    @Test func aDesignedSampleUnderThreeSecondsSaysSoInTermsOfTheDesign() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root.appendingPathComponent("rt"), loaded: [.design])
        defer { held.release() }
        let store = AIVoiceStore(root: root.appendingPathComponent("ai-voices"))
        let out = await AIVoiceCommands.design(name: "Terse", description: "curt", runtime: runtime,
                                               store: store, http: DesignServer(sampleSeconds: 2), progress: { _ in })
        #expect(out.exitCode != 0)
        let message = out.stderr.joined(separator: "\n")
        #expect(message.contains("designed voice's sample came out only 2.0 seconds long"), "\(message)")
        #expect(message.contains("different description"), "\(message)")
        #expect(!message.contains("The clip is"), "\(message)")
        #expect(store.list().isEmpty)
    }

    /// The design holds its claim on the design model while the clip is
    /// made, not only while it waits for the model: otherwise a stock
    /// announcement meanwhile could have it swapped out mid-design.
    @Test func theDesignModelIsClaimedWhileTheClipIsMade() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root.appendingPathComponent("rt"), loaded: [.design])
        defer { held.release() }
        let server = DesignServer(layout: runtime.layout)
        let out = await AIVoiceCommands.design(name: "Narrator", description: "deep", runtime: runtime,
                                               store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                                               http: server, progress: { _ in })
        #expect(out.exitCode == 0, "\(out.stderr)")
        #expect(server.claims == [[.design]], "claimed while designing")
        #expect(AIVoiceTicket.live(in: runtime.layout).isEmpty, "and let go after")
    }
}

// MARK: - The socket

@Suite struct AIVoiceSocketTests {
    @Test func responsesAreReadChunkedByLengthOrToTheClose() throws {
        var chunked = AIVoiceHTTPParser()
        var body = Data()
        for part in ["HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nab", "cd\r\n3;x=1\r\nefg\r\n0\r\n\r\n"] {
            body += try chunked.feed(Data(part.utf8)).reduce(Data(), +)
        }
        #expect(chunked.status == 200)
        #expect(chunked.isComplete)
        #expect(String(decoding: body, as: UTF8.self) == "abcdefg")

        var sized = AIVoiceHTTPParser()
        let pieces = try sized.feed(Data("HTTP/1.1 404 Not Found\r\nContent-Length: 5\r\n\r\nnope!extra".utf8))
        #expect(sized.status == 404)
        #expect(pieces.reduce(Data(), +) == Data("nope!".utf8))
        #expect(sized.isComplete)

        var closing = AIVoiceHTTPParser()
        _ = try closing.feed(Data("HTTP/1.1 200 OK\r\n\r\nab".utf8))
        #expect(try closing.finish() == [])

        var cut = AIVoiceHTTPParser()
        _ = try cut.feed(Data("HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc".utf8))
        #expect(throws: AIVoiceHTTPParser.ParseError.truncated) { try cut.finish() }
        var junk = AIVoiceHTTPParser()
        #expect(throws: AIVoiceHTTPParser.ParseError.self) { try junk.feed(Data("SSH-2.0\r\n\r\n".utf8)) }
    }

    @Test func requestsAreWrittenForOneUseOfTheConnection() throws {
        var request = URLRequest(url: URL(string: "http://localhost/v1/models?model_name=a%2Fb")!)
        request.httpMethod = "POST"
        request.httpBody = Data("{}".utf8)
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let text = String(decoding: AIVoiceHTTPParser.requestBytes(request), as: UTF8.self)
        #expect(text == "POST /v1/models?model_name=a%2Fb HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}")
    }

    /// The client against a stand-in server on a Unix socket in a scratch
    /// folder: a streamed answer, and an error answer.
    @Test func theClientTalksHTTPOverTheSocket() async throws {
        let folder = try scratch()
        let path = folder.appendingPathComponent("s").path
        let server = socket(AF_UNIX, SOCK_STREAM, 0)
        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutableBytes(of: &addr.sun_path) { raw in for (i, b) in path.utf8.enumerated() { raw[i] = b } }
        addr.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        let bound = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(server, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
        }
        try #require(bound == 0, "bind \(String(cString: strerror(errno)))")
        listen(server, 4)
        defer { close(server) }
        let answers = [
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n\u{1}\u{2}\r\n2\r\n\u{3}\u{4}\r\n0\r\n\r\n",
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 4\r\n\r\nbad!",
        ]
        let requests = EventLog()
        Thread {
            for answer in answers {
                let client = accept(server, nil, nil)
                guard client >= 0 else { return }
                var buffer = [UInt8](repeating: 0, count: 4096)
                let n = read(client, &buffer, buffer.count)
                if n > 0 { requests.add(String(decoding: buffer[0..<n], as: UTF8.self)) }
                _ = answer.utf8CString.withUnsafeBufferPointer { write(client, $0.baseAddress, answer.utf8.count) }
                close(client)
            }
        }.start()
        let http = UnixSocketHTTP(folder: folder, name: "s")
        var request = URLRequest(url: URL(string: "http://localhost/v1/audio/speech")!, timeoutInterval: 5)
        request.httpMethod = "POST"
        request.httpBody = Data("{}".utf8)
        var audio = Data()
        for try await piece in http.stream(request) { audio.append(piece) }
        #expect(audio == Data([1, 2, 3, 4]))
        #expect(requests.events.first?.hasPrefix("POST /v1/audio/speech HTTP/1.1\r\n") == true)
        await #expect(throws: AIVoiceError.server("HTTP 400: bad!")) {
            for try await _ in http.stream(request) {}
        }
        // Nothing listening: a clear failure, not a hang.
        let nobody = UnixSocketHTTP(folder: folder, name: "missing")
        await #expect(throws: AIVoiceError.self) { _ = try await nobody.send(request) }
    }

    @Test func aDeepDataFolderIsReachedThroughAShortPrivateLink() throws {
        let root = try scratch()
        let deep = root.appendingPathComponent(String(repeating: "deep-folder/", count: 8) + "sock", isDirectory: true)
        try FileManager.default.createDirectory(at: deep, withIntermediateDirectories: true)
        // The test's temporary folder is deep too: the short fallback is used.
        let shared = URL(fileURLWithPath: "/tmp/aiv-test-\(UUID().uuidString.prefix(8))", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: shared) }
        let path = try UnixSocketHTTP.socketPath(folder: deep, name: "server.sock", temporary: deep, shared: shared)
        #expect(path.utf8.count < 104)
        #expect(path.hasPrefix(shared.path + "/"))
        #expect(URL(fileURLWithPath: path).deletingLastPathComponent().resolvingSymlinksInPath().path
                == deep.resolvingSymlinksInPath().path)
        #expect(try FileManager.default.attributesOfItem(atPath: shared.path)[.posixPermissions] as? Int == 0o700)
        #expect(try UnixSocketHTTP.socketPath(folder: deep, name: "server.sock", temporary: deep, shared: shared) == path,
                "the link is reused")
        // A folder someone else could enter is refused.
        try FileManager.default.setAttributes([.posixPermissions: 0o777], ofItemAtPath: shared.path)
        #expect(throws: AIVoiceError.self) {
            try UnixSocketHTTP.socketPath(folder: root.appendingPathComponent(String(repeating: "x", count: 120)),
                                          name: "server.sock", temporary: deep, shared: shared)
        }
        let short = URL(fileURLWithPath: "/tmp/s", isDirectory: true)
        #expect(try UnixSocketHTTP.socketPath(folder: short, name: "server.sock", temporary: deep, shared: shared) == "/tmp/s/server.sock")
    }

    @Test func theServerHasNoTCPPortAndOnlyOurAccountCanReachIt() throws {
        let layout = AIVoiceLayout(root: URL(fileURLWithPath: "/data/rt"))
        let args = AIVoiceSupervisor.serverArguments(layout: layout, parent: 77)
        #expect(args.prefix(4) == ["-I", "/data/rt/launcher.py", "/data/rt/sock", "77"])
        #expect(!args.contains("--port") && !args.contains("--host"))
        let script = AIVoiceLauncher.script
        #expect(script.contains(#"uvicorn.run(server.app, uds="server.sock""#))
        #expect(!script.contains("port="), "no TCP listener")
        #expect(script.contains("CORSMiddleware"), "the CORS layer is removed")
        #expect(script.contains("mx.set_cache_limit"), "caps the MLX Metal buffer pool")
        #expect(script.contains("mx.clear_cache()"), "clears MLX Metal cache after requests and unloads")
        #expect(script.contains("ClearCacheMiddleware"), "uses a pure ASGI middleware so streaming audio is not buffered")
        #expect(script.hasPrefix("# Vitruvian Speaker's AI voice server."), "the raw string keeps no stray indent")

        let root = try scratch()
        let real = AIVoiceLayout(root: root)
        try FileManager.default.createDirectory(at: real.socketFolder, withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: 0o755])
        try Data().write(to: real.socketFolder.appendingPathComponent(AIVoiceLayout.socketName))
        try AIVoiceSupervisor.prepareSocketFolder(real)
        let mode = try FileManager.default.attributesOfItem(atPath: real.socketFolder.path)[.posixPermissions] as? Int
        #expect(mode == 0o700)
        #expect(!FileManager.default.fileExists(atPath: real.socketFolder.appendingPathComponent(AIVoiceLayout.socketName).path))
    }

    @Test func onlyThePinnedModelRevisionsAreLoaded() {
        let args = AIVoiceLauncher.arguments(socketFolder: URL(fileURLWithPath: "/s"), parent: 1)
        #expect(args.contains("mlx-community/Qwen3-TTS-12Hz-1.7B-CustomVoice-4bit=f35faf19b0cc2160865af64ecf0f22f83d335135"))
        #expect(args.contains("mlx-community/Qwen3-TTS-12Hz-1.7B-Base-4bit=37e955a1deb861c088ae5f3a67043185f3d1a60c"))
        #expect(args.contains("mlx-community/Qwen3-TTS-12Hz-1.7B-VoiceDesign-4bit=5c390979e4b93af5f2932f90742ca99c7dd04687"))
        #expect(AIVoiceLauncher.script.contains("get_model_path(name, revision=revision)"))
        #expect(AIVoiceLauncher.script.contains("is not a model Vitruvian Speaker uses"))
        // The listen-back check: pinned too, named as the check, and loaded
        // by the speech-to-text loader (a snapshot path carries no model name).
        #expect(args[2] == "mlx-community/parakeet-tdt-0.6b-v3")
        #expect(args.contains("mlx-community/parakeet-tdt-0.6b-v3=ed2b7e8c15f9aaa0b5772e2efb986255eaef7e15"))
        #expect(AIVoiceLauncher.script.contains(#"load_stt(path, model_type="parakeet")"#))
        #expect(AIVoiceLauncher.script.contains("model.set_dtype(mx.bfloat16)"))
    }
}

// MARK: - Processes

@Suite struct AIVoiceProcessRunnerTests {
    /// A run cancelled before its process starts never starts it (the
    /// listen-back check's download is run so, and a stop can come first).
    @Test func aRunCancelledFirstNeverStartsItsProcess() async throws {
        let root = try scratch()
        let marker = root.appendingPathComponent("ran")
        let task = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await SystemProcessRunner().run(URL(fileURLWithPath: "/usr/bin/touch"), [marker.path], environment: [:],
                                                       workingDirectory: nil, log: nil, timeout: 30)
        }
        await #expect(throws: CancellationError.self) { _ = try await task.value }
        try await Task.sleep(for: .milliseconds(200))
        #expect(!FileManager.default.fileExists(atPath: marker.path))
    }
}

@Suite struct AIVoiceProcessTests {
    @Test func theServerWatchesItsSupervisor() {
        #expect(AIVoiceLauncher.script.contains("os.getppid() != parent"))
        #expect(AIVoiceLauncher.script.contains("os._exit(0)"))
    }

    @Test func aStaleServerIsStoppedOnlyWhenItIsOurs() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let stand = Process()
        stand.executableURL = URL(fileURLWithPath: "/bin/sh")
        // The shell says when it is running, so its arguments are read only
        // once they are its own: a sleep could end, on a busy machine,
        // before the child was the shell at all (#5749).
        stand.arguments = ["-c", "echo running; sleep 30; true", layout.launcherFile.path, layout.socketFolder.path]
        let said = Pipe()
        stand.standardOutput = said
        try stand.run()
        defer { stand.terminate() }
        let line = said.fileHandleForReading.readData(ofLength: 8)
        #expect(String(decoding: line, as: UTF8.self) == "running\n")
        let args = AIVoiceSupervisor.processArguments(stand.processIdentifier)
        #expect(AIVoiceSupervisor.isOurServer(arguments: args, layout: layout))
        #expect(!AIVoiceSupervisor.isOurServer(arguments: args, layout: AIVoiceLayout(root: root.appendingPathComponent("other"))))
        // This test process is a Python-free stranger at a "reused" id.
        #expect(!AIVoiceSupervisor.isOurServer(arguments: AIVoiceSupervisor.processArguments(getpid()), layout: layout))
        #expect(!AIVoiceSupervisor.isOurServer(arguments: nil, layout: layout))
    }

    @Test func aLaunchedSupervisorIsReapedWithoutAWaitingThread() async throws {
        let exited = EventLog()
        let pid = try SupervisorLauncher.spawn(program: "/usr/bin/true", arguments: []) { exited.add("exit") }
        await until { exited.has("exit") }
        #expect(exited.events == ["exit"])
        #expect(kill(pid, 0) == -1 && errno == ESRCH, "reaped: no zombie is left")
    }

    /// macOS can report a child's exit a moment before it can be reaped, so
    /// a look without waiting finds nothing then. Here a look without
    /// waiting never finds it: the exit is still seen, because the exit
    /// event waits for the child. Checking without waiting there missed a
    /// few exits in every few thousand under load.
    @Test func anExitReportedBeforeTheChildCanBeReapedIsStillSeen() async throws {
        let exited = EventLog()
        let looks = EventLog()
        let pid = try SupervisorLauncher.spawn(
            program: "/usr/bin/true", arguments: [],
            reapChild: { child, wait in
                looks.add(wait ? "wait" : "look")
                return wait ? SupervisorLauncher.reapChild(child, wait: true) : 0
            }
        ) { exited.add("exit") }
        await until { exited.has("exit") }
        #expect(exited.events == ["exit"])
        // Both happen, in either order: the exit event comes on a queue of
        // its own and can arrive before the look at the start (seen once in
        // 60 copies at once).
        #expect(looks.events.sorted() == ["look", "wait"],
                "one look at the start, in case the child already ended, and one wait on the exit event: \(looks.events)")
        #expect(kill(pid, 0) == -1 && errno == ESRCH, "reaped: no zombie is left")
    }

    /// Many supervisors ending at once are each reaped and each seen to end.
    /// Checking without waiting when the exit was reported missed a few in
    /// every few thousand under load: the exit can be reported a moment
    /// before the child can be reaped.
    @Test func manySupervisorsEndingAtOnceAreAllSeen() async throws {
        let count = 300
        let exited = EventLog()
        for _ in 0..<count {
            try SupervisorLauncher.spawn(program: "/usr/bin/true", arguments: []) { exited.add("exit") }
        }
        // Each exit is reported only after its child was reaped. (No check by
        // process id here: with 300 just ended, one may already be reused.)
        await until { exited.events.count == count }
        #expect(exited.events.count == count)
    }

    @Test func twoLooksAtTheLockAtOnceDoNotSeeAHolder() throws {
        let root = try scratch()
        let url = root.appendingPathComponent("supervisor.lock")
        FileManager.default.createFile(atPath: url.path, contents: Data())
        // Another process looking at the same moment.
        let other = open(url.path, O_RDONLY)
        defer { close(other) }
        #expect(flock(other, LOCK_SH | LOCK_NB) == 0)
        #expect(!LiveLock.isHeld(at: url), "a look is not a holder")
        flock(other, LOCK_UN)
        let held = try LiveLock.hold(at: url)
        #expect(LiveLock.isHeld(at: url))
        held.release()
    }
}

// MARK: - Installing and the download cache

@Suite struct AIVoiceInstallAndCacheTests {
    @Test func everyPackageComesAsABuiltWheel() throws {
        let root = try scratch()
        let installer = AIVoiceInstaller(layout: AIVoiceLayout(root: root), environment: [:], home: root, lock: "x")
        let install = installer.commands(uv: URL(fileURLWithPath: "/bin/uv"))[1]
        let at = try #require(install.firstIndex(of: "--only-binary"))
        #expect(install[at + 1] == ":all:")
    }

    @Test func theDownloadCacheIsFoundWhereHuggingFaceLooks() {
        let home = URL(fileURLWithPath: "/Users/x")
        #expect(AIVoiceRuntime.hubCache(environment: [:], home: home).path == "/Users/x/.cache/huggingface/hub")
        #expect(AIVoiceRuntime.hubCache(environment: ["XDG_CACHE_HOME": "/c"], home: home).path == "/c/huggingface/hub")
        #expect(AIVoiceRuntime.hubCache(environment: ["XDG_CACHE_HOME": "/c", "HF_HOME": "/h"], home: home).path == "/h/hub")
        #expect(AIVoiceRuntime.hubCache(environment: ["HF_HOME": "/h", "HF_HUB_CACHE": "/hub"], home: home).path == "/hub")
        #expect(AIVoiceRuntime.hubCache(environment: ["HF_HOME": ""], home: home).path == "/Users/x/.cache/huggingface/hub")
    }

    @Test func aModelInACustomCacheIsFound() throws {
        let root = try scratch()
        let snapshot = root.appendingPathComponent("hub/\(AIVoiceModel.clone.cacheFolderName)/snapshots/\(AIVoiceModel.clone.revision)")
        try FileManager.default.createDirectory(at: snapshot, withIntermediateDirectories: true)
        try Data().write(to: snapshot.appendingPathComponent("model.safetensors"))
        let runtime = AIVoiceRuntime(layout: AIVoiceLayout(root: root), http: NoServer(), launcher: Launches(),
                                     home: URL(fileURLWithPath: "/nowhere"), environment: ["HF_HUB_CACHE": root.appendingPathComponent("hub").path])
        #expect(runtime.modelDownloaded(.clone))
        #expect(!runtime.modelDownloaded(.stock))
    }
}
