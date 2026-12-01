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

import Foundation
import Testing
@testable import VitruvianSpeakerCore

// Smooth playback of the AI voice. The server makes the audio while it is
// sent, and on a busy Mac that is slower than speech: measured on an M4 Max
// under a heavy build, 9.8 s of speech took 18.3 s to make (0.54x), and
// playing each piece as it landed left about 29 gaps. These tests run the
// real `AIVoiceSpeaker.play` over a stream and a clock made up here: the
// stream moves the clock just before it hands over each piece, so every
// arrival time is exact and nothing sleeps or waits.

/// A clock that only moves when the test says so.
private final class TickClock: @unchecked Sendable {
    private let lock = NSLock()
    private var time = Date(timeIntervalSince1970: 1_800_000_000)
    let start: Date
    init() { start = time }
    var now: Date { lock.withLock { time } }
    func advance(_ seconds: TimeInterval) { lock.withLock { time += seconds } }
    /// Seconds since the clock was made.
    var elapsed: TimeInterval { now.timeIntervalSince(start) }
}

/// A player that notes when each piece was handed over, on the test clock.
private final class TimedPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private let clock: TickClock
    private var _pieces: [(at: TimeInterval, seconds: Double)] = []
    private var _stopped = false
    init(clock: TickClock) { self.clock = clock }
    var pieces: [(at: TimeInterval, seconds: Double)] { lock.withLock { _pieces } }
    var stopped: Bool { lock.withLock { _stopped } }
    var bytes: Int { pieces.reduce(0) { $0 + Int($1.seconds * Double(AIVoiceAudio.sampleRate * AIVoiceAudio.bytesPerSample)) } }
    func enqueue(_ pcm: Data) throws {
        let piece = (clock.elapsed, AIVoiceAudio.seconds(ofPCMBytes: pcm.count))
        lock.withLock { _pieces.append(piece) }
    }
    func finish() async throws {}
    func stop() { lock.withLock { _stopped = true } }

    /// When the player runs out of audio: the length of each silence between
    /// one piece ending and the next being handed over, as a speaker that
    /// plays what it has, in order, at normal speed would leave.
    var gaps: [TimeInterval] {
        var gaps: [TimeInterval] = []
        var playsUntil: TimeInterval?
        for piece in pieces {
            if let until = playsUntil, piece.at > until + 0.001 { gaps.append(piece.at - until) }
            playsUntil = max(playsUntil ?? piece.at, piece.at) + piece.seconds
        }
        return gaps
    }
}

/// Counts, from 0.
private final class Counter: @unchecked Sendable {
    private let lock = NSLock()
    private var n = 0
    func next() -> Int { lock.withLock { defer { n += 1 }; return n } }
}

/// The server's audio: each piece moves `clock` on by `after` seconds
/// (what the server took to make it) and is `seconds` of 24 kHz speech.
/// Pull-based, so a piece's time is set only when the player asks for it.
private func timedStream(_ script: [(after: TimeInterval, seconds: Double)], on clock: TickClock,
                         thenFailing failure: Error? = nil) -> AIVoiceAudioStream {
    let counter = Counter()
    return AIVoiceAudioStream(AsyncThrowingStream<Data, Error>(unfolding: {
        let i = counter.next()
        guard i < script.count else {
            if let failure { throw failure }
            return nil
        }
        clock.advance(script[i].after)
        return Data(count: Int(script[i].seconds * Double(AIVoiceAudio.sampleRate * AIVoiceAudio.bytesPerSample)))
    }))
}

/// `count` pieces of 0.32 s (what the server sends: `streaming_interval`),
/// each arriving `gap` seconds after the last.
private func pieces(_ count: Int, every gap: TimeInterval) -> [(after: TimeInterval, seconds: Double)] {
    Array(repeating: (gap, 0.32), count: count)
}

/// Text that should take 10 s to say by `LocalSpeaker.estimatedSeconds`;
/// the 31 pieces of 0.32 s a test sends are 9.92 s of it.
private let tenSeconds = Array(repeating: "word", count: 25).joined(separator: " ")

private let realTime = 0.32  // seconds of audio per piece

private final class Starts: @unchecked Sendable {
    private let lock = NSLock()
    private var _at: [TimeInterval] = []
    var at: [TimeInterval] { lock.withLock { _at } }
    func add(_ t: TimeInterval) { lock.withLock { _at.append(t) } }
}

private func play(_ stream: AIVoiceAudioStream, text: String = tenSeconds, on clock: TickClock,
                  into player: TimedPlayer, starts: Starts = Starts(),
                  log: @escaping @Sendable (String) -> Void = { _ in },
                  progress: AudioProgress = AudioProgress()) async throws {
    try await AIVoiceSpeaker.play(stream, makePlayer: { player }, text: text,
                                  started: { _ in starts.add(clock.elapsed) }, log: log,
                                  progress: progress, clock: { clock.now })
}

// MARK: - When it plays

@Suite struct AIVoiceSmoothPlaybackTests {
    @Test func theTextUsedHereIsTenSeconds() {
        #expect(LocalSpeaker.estimatedSeconds(for: tenSeconds) == 10)
    }

    /// The measured case: half as fast as speech. Once playback starts it
    /// never waits for audio, so the speech has no gaps, and it starts after
    /// a wait, not on the first piece.
    @Test func aServerSlowerThanSpeechLeavesNoGapsOnceItPlays() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let starts = Starts()
        // 0.32 s of speech every 0.64 s: 0.5x real time.
        try await play(timedStream(pieces(31, every: realTime / 0.5), on: clock), on: clock, into: player, starts: starts)
        #expect(player.gaps.isEmpty, "gaps after it started: \(player.gaps)")
        #expect(player.bytes == 31 * 15_360, "all of it played")
        let first = try #require(player.pieces.first)
        #expect(first.at > 4, "it waited to build a cushion before the first word, not 0.15 s")
        #expect(first.at < 14, "and not for the whole 19.8 s it took to make")
        #expect(first.at < clock.elapsed - 6, "it spoke while the rest was still being made")
        #expect(starts.at == [first.at], "told once, as the first audio plays")
    }

    /// A server comfortably faster than speech keeps the short wait: the
    /// first piece plays as soon as the second shows how fast they come.
    @Test func aFastServerStartsAfterTheSmallPrebuffer() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        try await play(timedStream(pieces(31, every: realTime / 3), on: clock), on: clock, into: player)
        let first = try #require(player.pieces.first)
        #expect(first.at <= 2 * realTime / 3 + 0.001, "started on the second piece")
        #expect(first.seconds <= 2 * realTime + 0.001, "with no more than two pieces held")
        #expect(player.gaps.isEmpty)
        #expect(player.pieces.count > 20, "the rest followed piece by piece, not all at the end")
    }

    /// The time before the first audio (the model starting to speak) is not
    /// the speed it is made at: a fast server that is slow to begin is
    /// still fast.
    @Test func aSlowBeginningIsNotASlowServer() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        var script = pieces(31, every: realTime / 3)
        script[0].after = 5
        try await play(timedStream(script, on: clock), on: clock, into: player)
        let first = try #require(player.pieces.first)
        #expect(first.at <= 5 + 2 * realTime / 3 + 0.001, "it did not add a cushion for the delay")
        #expect(player.gaps.isEmpty)
    }

    /// Audio that is only just as fast as speech gets a small cushion, not
    /// the fast start's, because the least slip would be heard.
    @Test func aServerOnlyJustFasterThanSpeechGetsASmallCushion() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        try await play(timedStream(pieces(31, every: realTime / 1.05), on: clock), on: clock, into: player)
        #expect(player.gaps.isEmpty, "gaps: \(player.gaps)")
        let first = try #require(player.pieces.first)
        #expect(first.seconds > 2 * realTime, "more than the fast start's two pieces were held")
    }

    /// A server that stalls after playback began runs dry once, and the
    /// pieces that follow are held until there is a cushion for the rest:
    /// one pause, where playing each piece as it landed would leave one
    /// gap per piece.
    @Test func runningDryBuffersOnceNotForEveryPiece() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let messages = EventLog()
        // Fast to begin with (4x), then slow (0.4x) for the rest.
        let script = pieces(6, every: realTime / 4) + pieces(25, every: realTime / 0.4)
        try await play(timedStream(script, on: clock), on: clock, into: player, log: { messages.add($0) })
        #expect(player.gaps.count == 1, "one pause: \(player.gaps)")
        #expect(player.bytes == 31 * 15_360)
        #expect(messages.events.filter { $0.contains("ran dry") }.count == 1)
        #expect(messages.events.last?.contains("paused 1 time") == true)
    }

    @Test func playbackIsNotHeldBackForeverOnAVerySlowServer() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        // 0.05x: the whole thing would take over three minutes.
        try await play(timedStream(pieces(31, every: realTime / 0.05), on: clock), on: clock, into: player)
        let first = try #require(player.pieces.first)
        let firstAudio = realTime / 0.05
        #expect(first.at - firstAudio < AIVoicePacing.standard.maxWait + 2 * realTime / 0.05,
                "it gave up waiting after \(AIVoicePacing.standard.maxWait) s and played what it had")
        #expect(first.at < clock.elapsed / 2)
    }

    @Test func theEndOfTheStreamAlwaysPlaysWhatIsHeld() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let progress = AudioProgress()
        // Slow, and over before a cushion for ten seconds of speech was held.
        try await play(timedStream(pieces(3, every: realTime / 0.2), on: clock), on: clock, into: player, progress: progress)
        #expect(player.pieces.count == 1, "all at once, at the end")
        #expect(player.bytes == 3 * 15_360)
        #expect(progress.playing)
    }

    /// Audio that was never played was never heard: a failure while it is
    /// still held leaves the Mac voice to say it, and is not an interruption.
    @Test func aFailureWhileHoldingAudioBackIsNotAnInterruption() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let progress = AudioProgress()
        await #expect(throws: AIVoiceError.server("gone")) {
            try await play(timedStream(pieces(1, every: 0.5), on: clock, thenFailing: AIVoiceError.server("gone")),
                           on: clock, into: player, progress: progress)
        }
        #expect(progress.arrived)
        #expect(!progress.playing, "nothing was played, so the Mac voice says it all")
        #expect(player.pieces.isEmpty)
    }

    @Test func aFailureAfterPlaybackStartedStopsThePlayer() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let progress = AudioProgress()
        await #expect(throws: AIVoiceError.server("gone")) {
            try await play(timedStream(pieces(6, every: realTime / 3), on: clock, thenFailing: AIVoiceError.server("gone")),
                           on: clock, into: player, progress: progress)
        }
        #expect(progress.playing)
        #expect(player.stopped)
    }
}

// MARK: - The numbers

@Suite struct AIVoicePacerTests {
    private let t0 = Date(timeIntervalSince1970: 1_800_000_000)

    @Test func theSpeedIsNotKnownFromOnePiece() throws {
        var pacer = AIVoicePacer(estimate: 10)
        pacer.arrive(0.32, at: t0)
        #expect(pacer.rate(at: t0) == nil)
        #expect(!pacer.mayPlay(held: 0.32, resuming: false, at: t0))
        pacer.arrive(0.32, at: t0.addingTimeInterval(0.64))
        let rate = try #require(pacer.rate(at: t0.addingTimeInterval(0.64)))
        #expect(abs(rate - 0.5) < 1e-4, "0.32 s of audio in the 0.64 s after the first")
    }

    @Test func aCushionCoversWhatTheRestTakesToMakeLessWhatItTakesToPlay() {
        var pacer = AIVoicePacer(estimate: 10.32)
        pacer.arrive(0.32, at: t0)
        pacer.arrive(0.32, at: t0.addingTimeInterval(0.64))
        // 0.64 s in; 9.68 s to come at 0.5x with a fifth's margin: 9.68 * (2.4 - 1) + 0.3.
        let cushion = pacer.cushion(at: t0.addingTimeInterval(0.64))
        #expect(abs((cushion ?? 0) - (9.68 * 1.4 + 0.3)) < 1e-3)
    }

    @Test func noCushionIsNeededWhenItIsMadeComfortablyFasterThanItIsSaid() {
        var pacer = AIVoicePacer(estimate: 10)
        pacer.arrive(0.32, at: t0)
        pacer.arrive(0.32, at: t0.addingTimeInterval(0.1))
        #expect(pacer.cushion(at: t0.addingTimeInterval(0.1)) == 0)
        #expect(pacer.mayPlay(held: 0.64, resuming: false, at: t0.addingTimeInterval(0.1)))
        #expect(!pacer.mayPlay(held: 0.1, resuming: false, at: t0.addingTimeInterval(0.1)), "but not under the 0.15 s prebuffer")
        #expect(!pacer.mayPlay(held: 0.4, resuming: true, at: t0.addingTimeInterval(0.1)), "and after running dry, not under 0.6 s")
    }

    @Test func withoutMeasuringItPlaysAfterThePrebufferAlone() {
        var pacer = AIVoicePacer(pacing: .fixedPrebuffer, estimate: 10)
        pacer.arrive(0.32, at: t0)
        #expect(pacer.mayPlay(held: 0.32, resuming: false, at: t0))
        #expect(!pacer.mayPlay(held: 0.1, resuming: false, at: t0))
        pacer.scheduled(0.32, at: t0)
        #expect(!pacer.ranDry(at: t0.addingTimeInterval(60)), "it never holds audio back")
    }

    @Test func audioThatComesAllAtOnceIsFast() {
        var pacer = AIVoicePacer(estimate: 10)
        pacer.arrive(0.32, at: t0)
        pacer.arrive(0.32, at: t0)
        #expect(pacer.rate(at: t0) == .infinity)
    }

    @Test func theRecentSpeedCountsWhenItIsSlowerThanTheWholeStream() throws {
        var pacer = AIVoicePacer(estimate: 20)
        var t = t0
        pacer.arrive(0.32, at: t)
        for _ in 0..<10 { t += 0.08; pacer.arrive(0.32, at: t) }   // 4x for a second
        for _ in 0..<8 { t += 0.8; pacer.arrive(0.32, at: t) }     // then 0.4x
        let rate = try #require(pacer.rate(at: t))
        #expect(rate < 0.5, "not the 1x the whole stream averages")
    }

    @Test func playingEndsWhenWhatWasHandedOverIsPlayed() {
        var pacer = AIVoicePacer(estimate: 10)
        #expect(!pacer.ranDry(at: t0), "nothing has played, so nothing ran dry")
        pacer.scheduled(1, at: t0)
        pacer.scheduled(1, at: t0.addingTimeInterval(0.5))   // queued behind the first
        #expect(!pacer.ranDry(at: t0.addingTimeInterval(1.99)))
        #expect(pacer.ranDry(at: t0.addingTimeInterval(2.1)))
    }

    @Test func aTextThatRunsLongIsNotTakenForOneThatIsDone() {
        var pacer = AIVoicePacer(estimate: 1)
        pacer.arrive(3, at: t0)
        #expect(pacer.remaining >= 1, "a third more than has come so far")
    }
}
