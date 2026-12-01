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
                  progress: AudioProgress = AudioProgress(), timeLimit: TimeInterval? = nil) async throws {
    try await AIVoiceSpeaker.play(stream, makePlayer: { player }, text: text,
                                  started: { _ in starts.add(clock.elapsed) }, log: log,
                                  progress: progress, timeLimit: timeLimit, clock: clock.clock)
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
        try await play(timedStream(speechPieces(31, every: realTime / 0.5), on: clock), on: clock, into: player, starts: starts)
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
        try await play(timedStream(speechPieces(31, every: realTime / 3), on: clock), on: clock, into: player)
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
        var script = speechPieces(31, every: realTime / 3)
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
        try await play(timedStream(speechPieces(31, every: realTime / 1.05), on: clock), on: clock, into: player)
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
        let script = speechPieces(6, every: realTime / 4) + speechPieces(25, every: realTime / 0.4)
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
        try await play(timedStream(speechPieces(31, every: realTime / 0.05), on: clock), on: clock, into: player)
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
        try await play(timedStream(speechPieces(3, every: realTime / 0.2), on: clock), on: clock, into: player, progress: progress)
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
            try await play(timedStream(speechPieces(1, every: 0.5), on: clock, thenFailing: AIVoiceError.server("gone")),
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
            try await play(timedStream(speechPieces(6, every: realTime / 3), on: clock, thenFailing: AIVoiceError.server("gone")),
                           on: clock, into: player, progress: progress)
        }
        #expect(progress.playing)
        #expect(player.stopped)
    }
}

// MARK: - Long texts, wrong estimates, stalls, the time limits

@Suite struct AIVoiceLongSpeechTests {
    /// The common case, a sentence or two (10 to 20 s of speech), is
    /// gap-free at half speed, and starts well inside the 30 s cap on the
    /// first word: the cushion for all of it is made no faster than that.
    @Test(arguments: [10.0, 20.0])
    func aShortTextAtHalfSpeedHasNoGapsAndStartsUnderTheCap(seconds: Double) async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let script = speechPieces(seconds: seconds, at: 0.5)
        try await play(timedStream(script, on: clock), text: text(takingSeconds: seconds), on: clock, into: player)
        #expect(player.gaps.isEmpty, "\(player.gaps.count) gaps, \(player.gaps.reduce(0, +)) s of silence")
        #expect(player.bytes == script.count * 15_360)
        let first = try #require(player.pieces.first)
        #expect(first.at <= 30, "the first word came at \(first.at) s")
        #expect(first.at < clock.elapsed - seconds / 4, "and it still spoke while the rest was being made")
    }

    /// The product decision: the first word is never waited for beyond 30 s,
    /// however long the text. A 60 s announcement at half speed would take
    /// about 71 s to be gap-free; instead it starts by 30 s and, when that
    /// cushion (15 s of speech) runs out, takes one pause with a cushion for
    /// the rest, not a stutter.
    @Test func aLongTextAtHalfSpeedStartsByTheCapAndPausesOnce() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let messages = EventLog()
        let script = speechPieces(seconds: 60, at: 0.5)
        try await play(timedStream(script, on: clock), text: text(takingSeconds: 60), on: clock, into: player,
                       log: { messages.add($0) })
        let first = try #require(player.pieces.first)
        #expect(first.at <= 30 + 0.64, "the first word came at \(first.at) s")
        #expect(first.at > 20, "with the cushion it had by then")
        #expect(player.gaps.count == 1, "one pause, not a stutter: \(player.gaps)")
        // The trade-off, in numbers: the 120 s the server needs for 60 s of
        // speech cannot be hidden, only placed. 30 s of it is before the
        // first word (the cap) and about 36 s is a pause 60 s in, when the
        // 15 s cushion has run out: 66 s of silence in all, against the 60 s
        // there has to be.
        let pause = try #require(player.gaps.first)
        #expect(abs(pause - 36) < 1.5, "the pause is \(pause) s")
        #expect(abs(first.at + pause - 66) < 3, "silence in all: \(first.at + pause) s")
        #expect(messages.events.filter { $0.contains("ran dry") }.count == 1)
        #expect(player.bytes == script.count * 15_360)
    }

    /// The cap is on the first word; a pause after the audio ran dry may
    /// wait for as long as the text needs, up to the longer ceiling.
    @Test func theLongestWaitGrowsWithTheTextUpToItsCeilings() {
        func limit(_ estimate: Double, starting: Bool) -> TimeInterval {
            AIVoicePacer(estimate: estimate).holdLimit(starting: starting)
        }
        #expect(limit(1, starting: false) == 15, "never under 15 s")
        #expect(limit(10, starting: false) == 15)
        #expect(limit(20, starting: false) == 30)
        #expect(limit(60, starting: false) == 90)
        #expect(limit(500, starting: false) == AIVoicePacing.standard.maxWaitCeiling)
        #expect(limit(10, starting: true) == 15)
        #expect(limit(20, starting: true) == 30)
        #expect(limit(60, starting: true) == 30, "the first word is not waited for past the cap")
        #expect(limit(500, starting: true) == 30)
    }

    @Test func theCapOnTheFirstWordIsThirtySeconds() {
        #expect(AIVoicePacing.standard.maxStartWait == 30)
    }

    /// The first word is due 30 s after the speech began, not 30 s after the
    /// first audio, which on a busy Mac can itself be late.
    @Test func theCapIsCountedFromTheStartOfTheSpeech() {
        let t0 = Date(timeIntervalSince1970: 1_800_000_000)
        var pacer = AIVoicePacer(estimate: 60, began: t0)
        pacer.arrive(0.32, at: t0.addingTimeInterval(10))
        #expect(pacer.deadline == t0.addingTimeInterval(30))
        pacer.scheduled(0.32, at: t0.addingTimeInterval(30))
        pacer.beginWaiting(at: t0.addingTimeInterval(50))
        #expect(pacer.deadline == t0.addingTimeInterval(50 + 90), "after it ran dry, the longer wait counts from there")
    }

    /// The wait is also cut so that the speech can be heard before the time
    /// limit ends it: playback has to start by the limit less what it takes
    /// to say. Without the cut this would start at 12 s, and be cut off.
    @Test func theWaitNeverRunsPastWhatTheTimeLimitLeavesForTheSpeech() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let limit = 20.0
        try await play(timedStream(speechPieces(31, every: 0.64), on: clock), on: clock, into: player, timeLimit: limit)
        let latest = limit - (10 + 5)
        let first = try #require(player.pieces.first)
        #expect(first.at <= latest + 0.64, "started by \(latest) s (and the piece in flight), not at \(first.at)")
        #expect(first.at > 1, "but it did wait for a cushion")
    }
}

@Suite struct AIVoiceEstimateTests {
    /// Real speech by the Velvet voice on James's Mac: 29 words took 9.8 s,
    /// 2.96 words a second. The estimate is words / 2.5, so it is a little
    /// long for that voice, which errs the safe way: a cushion for audio
    /// that is not coming is a short extra wait, a cushion too small is a gap.
    @Test func theEstimateIsNotShortOfRealSpeech() {
        let spoken = "Done. I fixed the two flaky Speaker tests, the pull request is green, and it is now in the merge queue. Nothing else needs your attention right now."
        let estimate = LocalSpeaker.estimatedSeconds(for: spoken)
        #expect(estimate >= 9.8, "an estimate under what it took would underfill the cushion: \(estimate)")
        #expect(estimate <= 9.8 * 1.25, "and not so far over that every wait is much longer than needed: \(estimate)")
    }

    /// An estimate 20% under: the cushion is a little short, so at most one
    /// small pause, and all of it plays.
    @Test func anEstimateTwentyPercentLowDoesNotCauseManyGaps() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let script = speechPieces(31, every: 0.64)  // 9.92 s
        try await play(timedStream(script, on: clock), text: text(takingSeconds: 8), on: clock, into: player)
        #expect(player.gaps.count <= 1, "\(player.gaps)")
        #expect(player.bytes == script.count * 15_360)
    }

    /// An estimate well under what the speech turns out to be: at least one
    /// pause is unavoidable (the cushion was sized for the audio that was
    /// expected), but only one, because once more has come than the estimate
    /// the rest is assumed to be half as long again as what is known, and
    /// the pause waits for that. The speech here is twice (9.9 s) and four
    /// times (19.8 s) the 4.8 s that was estimated; at four times, a cushion
    /// for only a third of what was known left two pauses.
    @Test(arguments: [31, 62])
    func anEstimateWellUnderTheSpeechCostsAtMostOnePause(pieceCount: Int) async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let script = speechPieces(pieceCount, every: 0.64)
        try await play(timedStream(script, on: clock), text: text(takingSeconds: 4.8), on: clock, into: player)
        #expect(player.gaps.count <= 1, "\(player.gaps)")
        #expect(player.bytes == script.count * 15_360)
    }
}

@Suite struct AIVoiceStallTests {
    /// The server goes silent after the audio ran dry once: what is held is
    /// still played when the time it may be held back for is up (a timer on
    /// the clock), not only if another piece comes, which it never does.
    @Test func heldAudioIsPlayedWhenTheServerGoesSilentAfterAnUnderrun() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let ended = Flag()
        let messages = EventLog()
        // 6 fast pieces, then 4 slow ones (the audio runs dry, and what comes next is held), then nothing.
        let script = speechPieces(6, every: 0.08) + speechPieces(4, every: 0.8)
        let stream = timedStream(script, on: clock, stalling: ended)
        let task = Task { try await play(stream, on: clock, into: player, log: { messages.add($0) }) }
        // Wait for what was held to reach the player after the dry spell.
        for await _ in player.handedOver where player.pieces.reduce(0, { $0 + $1.seconds }) > 10 * 0.32 - 0.001 { break }
        #expect(!ended.isSet, "it played the held audio while the server was still silent")
        task.cancel()
        _ = await task.result
        #expect(messages.events.contains { $0.contains("nothing more came") })
        let heard = player.pieces.reduce(0) { $0 + $1.seconds }
        #expect(abs(heard - 10 * 0.32) < 0.001, "all ten pieces that came were played, not just the first: \(heard) s")
    }

    /// The deadline moves as audio arrives (the speech is taken to be at least
    /// as long as what has come, so the time left for it shrinks), so the
    /// timer is set again. A timer left as it was set at the first piece would
    /// fire at 12 s; the sixth piece has made it due at 11.08 s, which is
    /// when a server that then goes silent has its audio played.
    @Test func theTimerIsSetAgainWhenTheDeadlineMovesWithArrivingAudio() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let ended = Flag()
        // A one-word text (1 s), 18 s to speak it, audio at a fifth of real time, six pieces, then silence.
        let stream = timedStream(speechPieces(6, every: 1.6), on: clock, stalling: ended)
        let task = Task { try await play(stream, text: "x", on: clock, into: player, timeLimit: 18) }
        for await _ in player.handedOver { break }
        #expect(!ended.isSet)
        task.cancel()
        _ = await task.result
        let first = try #require(player.pieces.first)
        // 18 s less (1.92 s of audio + 5 s) for it to be heard in.
        #expect(abs(first.at - 11.08) < 0.01, "played at \(first.at) s")
    }

    /// The same silence before playback ever started.
    @Test func heldAudioIsPlayedWhenTheServerGoesSilentBeforeItStarted() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        let ended = Flag()
        let stream = timedStream(speechPieces(3, every: 0.64), on: clock, stalling: ended)
        let task = Task { try await play(stream, on: clock, into: player) }
        for await _ in player.handedOver { break }
        #expect(!ended.isSet, "it played what it held while the server was still silent")
        task.cancel()
        _ = await task.result
        #expect(player.bytes == 3 * 15_360)
    }
}

// MARK: - The numbers

@Suite struct AIVoicePacerTests {
    private let t0 = Date(timeIntervalSince1970: 1_800_000_000)

    @Test func theSpeedIsNotKnownFromOnePiece() throws {
        var pacer = AIVoicePacer(estimate: 10, began: t0)
        pacer.arrive(0.32, at: t0)
        #expect(pacer.rate(at: t0) == nil)
        #expect(!pacer.mayPlay(held: 0.32, resuming: false, at: t0))
        pacer.arrive(0.32, at: t0.addingTimeInterval(0.64))
        let rate = try #require(pacer.rate(at: t0.addingTimeInterval(0.64)))
        #expect(abs(rate - 0.5) < 1e-4, "0.32 s of audio in the 0.64 s after the first")
    }

    @Test func aCushionCoversWhatTheRestTakesToMakeLessWhatItTakesToPlay() {
        var pacer = AIVoicePacer(estimate: 10.32, began: t0)
        pacer.arrive(0.32, at: t0)
        pacer.arrive(0.32, at: t0.addingTimeInterval(0.64))
        // 0.64 s in; 9.68 s to come at 0.5x with a fifth's margin: 9.68 * (2.4 - 1) + 0.3.
        let cushion = pacer.cushion(at: t0.addingTimeInterval(0.64))
        #expect(abs((cushion ?? 0) - (9.68 * 1.4 + 0.3)) < 1e-3)
    }

    @Test func noCushionIsNeededWhenItIsMadeComfortablyFasterThanItIsSaid() {
        var pacer = AIVoicePacer(estimate: 10, began: t0)
        pacer.arrive(0.32, at: t0)
        pacer.arrive(0.32, at: t0.addingTimeInterval(0.1))
        #expect(pacer.cushion(at: t0.addingTimeInterval(0.1)) == 0)
        #expect(pacer.mayPlay(held: 0.64, resuming: false, at: t0.addingTimeInterval(0.1)))
        #expect(!pacer.mayPlay(held: 0.1, resuming: false, at: t0.addingTimeInterval(0.1)), "but not under the 0.15 s prebuffer")
        #expect(!pacer.mayPlay(held: 0.4, resuming: true, at: t0.addingTimeInterval(0.1)), "and after running dry, not under 0.6 s")
    }

    @Test func withoutMeasuringItPlaysAfterThePrebufferAlone() {
        var pacer = AIVoicePacer(pacing: .fixedPrebuffer, estimate: 10, began: t0)
        pacer.arrive(0.32, at: t0)
        #expect(pacer.mayPlay(held: 0.32, resuming: false, at: t0))
        #expect(!pacer.mayPlay(held: 0.1, resuming: false, at: t0))
        pacer.scheduled(0.32, at: t0)
        #expect(!pacer.ranDry(at: t0.addingTimeInterval(60)), "it never holds audio back")
    }

    @Test func audioThatComesAllAtOnceIsFast() {
        var pacer = AIVoicePacer(estimate: 10, began: t0)
        pacer.arrive(0.32, at: t0)
        pacer.arrive(0.32, at: t0)
        #expect(pacer.rate(at: t0) == .infinity)
    }

    @Test func theRecentSpeedCountsWhenItIsSlowerThanTheWholeStream() throws {
        var pacer = AIVoicePacer(estimate: 20, began: t0)
        var t = t0
        pacer.arrive(0.32, at: t)
        for _ in 0..<10 { t += 0.08; pacer.arrive(0.32, at: t) }   // 4x for a second
        for _ in 0..<8 { t += 0.8; pacer.arrive(0.32, at: t) }     // then 0.4x
        let rate = try #require(pacer.rate(at: t))
        #expect(rate < 0.5, "not the 1x the whole stream averages")
    }

    @Test func playingEndsWhenWhatWasHandedOverIsPlayed() {
        var pacer = AIVoicePacer(estimate: 10, began: t0)
        #expect(!pacer.ranDry(at: t0), "nothing has played, so nothing ran dry")
        pacer.scheduled(1, at: t0)
        pacer.scheduled(1, at: t0.addingTimeInterval(0.5))   // queued behind the first
        #expect(!pacer.ranDry(at: t0.addingTimeInterval(1.99)))
        #expect(pacer.ranDry(at: t0.addingTimeInterval(2.1)))
    }

    /// More audio has come than was estimated, so the time left to hear it in
    /// is already gone: the deadline is in the past and nothing is held back
    /// (each piece plays as it lands). Holding more back would only cut more
    /// of the speech off.
    @Test func whenTheTimeLimitCanNoLongerBeMetNothingIsHeldBack() throws {
        func dryPacer(timeLimit: TimeInterval?) -> (AIVoicePacer, Date) {
            var pacer = AIVoicePacer(estimate: 1, began: t0, timeLimit: timeLimit)
            var t = t0
            for _ in 0..<7 { t += 1.6; pacer.arrive(0.32, at: t) }   // 2.24 s of a 1 s text, at a fifth of real time, 11.2 s in
            pacer.scheduled(0.32, at: t)
            pacer.beginWaiting(at: t)
            return (pacer, t)
        }
        let (limited, t) = dryPacer(timeLimit: 18)
        #expect(try #require(limited.deadline) < t, "the deadline is already past")
        #expect(limited.mayPlay(held: 0.32, resuming: true, at: t), "so it plays what it has, with no cushion")
        let (unlimited, later) = dryPacer(timeLimit: nil)
        #expect(!unlimited.mayPlay(held: 0.32, resuming: true, at: later), "with no limit it would hold the audio back for a cushion")
    }

    /// Played through: after the audio ran dry once and was held for a
    /// cushion, a second dry spell comes when the deadline is already past,
    /// and from then on each piece plays as it lands, not held back for a
    /// pause that could only end in the speech being cut off.
    @Test func afterTheTimeLimitCanNoLongerBeMetPiecesPlayAsTheyLand() async throws {
        let clock = TickClock()
        let player = TimedPlayer(clock: clock)
        // A one-word text (1 s) with 18 s to say it in; the speech runs to 9.9 s at half speed.
        try await play(timedStream(speechPieces(31, every: 0.64), on: clock), text: "x", on: clock, into: player, timeLimit: 18)
        #expect(player.bytes == 31 * 15_360)
        let gaps = player.gaps
        #expect(gaps.first ?? 0 > 1, "one pause for a cushion while there was time: \(gaps)")
        #expect(gaps.count >= 5, "then the stutter: \(gaps)")
        #expect(gaps.dropFirst().allSatisfy { $0 < 0.33 }, "none of them a pause for a cushion: \(gaps)")
    }

    /// The estimate is a guess, so some audio is always taken to be coming:
    /// at least half a second, whether the estimate is nearly used up or
    /// already passed. Without it the cushion for the last audio would be
    /// nothing, and the audio would run dry just before the end.
    @Test func atLeastHalfASecondIsAlwaysTakenToBeStillComing() {
        var nearlyUsedUp = AIVoicePacer(estimate: 10, began: t0)
        nearlyUsedUp.arrive(9.9, at: t0)
        #expect(nearlyUsedUp.remaining == 0.5, "the estimate says 0.1 s")
        var passed = AIVoicePacer(estimate: 0.2, began: t0)
        passed.arrive(0.32, at: t0)
        #expect(passed.remaining == 0.5, "a text of 0.2 s has had 0.32 s")
        var plenty = AIVoicePacer(estimate: 10, began: t0)
        plenty.arrive(2, at: t0)
        #expect(plenty.remaining == 8, "and the estimate is used as it is when it says more")
    }

    @Test func aTextThatRunsLongIsNotTakenForOneThatIsDone() {
        var pacer = AIVoicePacer(estimate: 1, began: t0)
        pacer.arrive(3, at: t0)
        #expect(pacer.remaining >= 1.5, "half as much again as has come so far")
    }

    @Test func theDeadlineIsTheHoldLimitUnlessTheTimeLimitComesFirst() {
        var pacer = AIVoicePacer(estimate: 10, began: t0, timeLimit: nil)
        #expect(pacer.deadline == nil, "no audio, no wait")
        pacer.arrive(0.32, at: t0.addingTimeInterval(1))
        #expect(pacer.deadline == t0.addingTimeInterval(1 + 15))
        var limited = AIVoicePacer(estimate: 10, began: t0, timeLimit: 25)
        limited.arrive(0.32, at: t0.addingTimeInterval(1))
        #expect(limited.deadline == t0.addingTimeInterval(25 - (10 + 5)), "time left for 10 s of speech and a margin")
    }
}
