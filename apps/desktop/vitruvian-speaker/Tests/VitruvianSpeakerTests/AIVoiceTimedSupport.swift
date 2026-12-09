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

// Made-up time for the tests of the AI voice's pacing: a clock that moves
// only when a test (or the stream it hands over) moves it, a player that
// notes when each piece reached it, and a stream whose pieces arrive at set
// times. Nothing here sleeps or waits in real time.

/// A clock that only moves when the test says so. A sleep ends when the
/// clock reaches its time, or at once once `idle()` was called (nothing
/// else is going to move it).
final class TickClock: @unchecked Sendable {
    private struct Sleeper {
        let id: Int
        let wake: Date
        let continuation: CheckedContinuation<Void, Error>
    }

    private let lock = NSLock()
    private var time = Date(timeIntervalSince1970: 1_800_000_000)
    private var sleepers: [Sleeper] = []
    private var nextID = 0
    private var idling = false
    let start: Date
    init() { start = time }

    var now: Date { lock.withLock { time } }
    /// Seconds since the clock was made.
    var elapsed: TimeInterval { now.timeIntervalSince(start) }

    func advance(_ seconds: TimeInterval) {
        let due: [Sleeper] = lock.withLock {
            time += seconds
            let due = sleepers.filter { $0.wake <= time }
            sleepers.removeAll { $0.wake <= time }
            return due
        }
        for sleeper in due { sleeper.continuation.resume() }
    }

    /// From now on, and for every sleep already begun, a sleep ends at once
    /// with the clock moved to its time.
    func idle() {
        let due: [Sleeper] = lock.withLock {
            idling = true
            let due = sleepers.sorted { $0.wake < $1.wake }
            if let last = due.last { time = max(time, last.wake) }
            sleepers.removeAll()
            return due
        }
        for sleeper in due { sleeper.continuation.resume() }
    }

    private func sleep(_ seconds: TimeInterval) async throws {
        let id: Int = lock.withLock { defer { nextID += 1 }; return nextID }
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
                enum Outcome { case wait, now, cancelled }
                let outcome: Outcome = lock.withLock {
                    if Task.isCancelled { return .cancelled }
                    if idling { time += max(0, seconds); return .now }
                    if seconds <= 0 { return .now }
                    sleepers.append(Sleeper(id: id, wake: time.addingTimeInterval(seconds), continuation: continuation))
                    return .wait
                }
                switch outcome {
                case .wait: break
                case .now: continuation.resume()
                case .cancelled: continuation.resume(throwing: CancellationError())
                }
            }
        } onCancel: {
            let gone: Sleeper? = lock.withLock {
                guard let i = sleepers.firstIndex(where: { $0.id == id }) else { return nil }
                return sleepers.remove(at: i)
            }
            gone?.continuation.resume(throwing: CancellationError())
        }
    }

    var clock: AIVoiceClock {
        AIVoiceClock(now: { self.now }, sleep: { try await self.sleep($0) })
    }
}

/// A player that notes when each piece was handed over, on the test clock.
final class TimedPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private let clock: TickClock
    private var _pieces: [(at: TimeInterval, seconds: Double)] = []
    private var _stopped = false
    /// One signal for each piece handed over.
    let handedOver: AsyncStream<Void>
    private let signal: AsyncStream<Void>.Continuation

    init(clock: TickClock) {
        self.clock = clock
        (handedOver, signal) = AsyncStream.makeStream(of: Void.self)
    }

    var pieces: [(at: TimeInterval, seconds: Double)] { lock.withLock { _pieces } }
    var stopped: Bool { lock.withLock { _stopped } }
    var bytes: Int { pieces.reduce(0) { $0 + Int(($1.seconds * Double(AIVoiceAudio.sampleRate * AIVoiceAudio.bytesPerSample)).rounded()) } }
    func enqueue(_ pcm: Data) throws {
        let piece = (clock.elapsed, AIVoiceAudio.seconds(ofPCMBytes: pcm.count))
        lock.withLock { _pieces.append(piece) }
        signal.yield()
    }
    func finish() async throws {}
    func stop() { lock.withLock { _stopped = true } }

    /// When the last piece handed over has been played, by the same model.
    var endsAt: TimeInterval? {
        var until: TimeInterval?
        for piece in pieces { until = max(until ?? piece.at, piece.at) + piece.seconds }
        return until
    }

    /// The length of each silence between one piece ending and the next being
    /// handed over, as a speaker that plays what it has, in order, at normal
    /// speed would leave.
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

private final class PieceCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var n = 0
    func next() -> Int { lock.withLock { defer { n += 1 }; return n } }
}

/// Set when something happened, readable from anywhere.
final class Flag: @unchecked Sendable {
    private let lock = NSLock()
    private var _set = false
    var isSet: Bool { lock.withLock { _set } }
    func set() { lock.withLock { _set = true } }
}

/// The server's audio: each piece moves `clock` on by `after` seconds
/// (what the server took to make it) and is `seconds` of 24 kHz speech.
/// Pull-based, so a piece's time is set only when the player asks for it.
/// After the last piece it fails with `failure`, or ends; with `stalling`
/// it instead goes silent: the clock is let run free (nothing else moves
/// it), and the stream stays silent until cancelled: it ends only after an
/// hour, which no test reaches (`ended` says whether it did).
func timedStream(_ script: [(after: TimeInterval, seconds: Double)], on clock: TickClock,
                 thenFailing failure: Error? = nil, stalling ended: Flag? = nil) -> AIVoiceAudioStream {
    let counter = PieceCounter()
    return AIVoiceAudioStream(AsyncThrowingStream<Data, Error>(unfolding: {
        let i = counter.next()
        guard i < script.count else {
            if let failure { throw failure }
            if let ended {
                // Silent until cancelled: `ended` is set only if nothing ever
                // cancels the stream, so a check of it can't race a real timer.
                clock.idle()
                try await Task.sleep(for: .seconds(3600))
                ended.set()
            }
            return nil
        }
        clock.advance(script[i].after)
        return Data(count: Int((script[i].seconds * Double(AIVoiceAudio.sampleRate * AIVoiceAudio.bytesPerSample)).rounded()))
    }))
}

/// The server's audio for an announcement that goes as several requests
/// (`AIVoiceTextParts`): `script` is the whole announcement's audio, and
/// each request is answered, in order, with the share of it that its
/// `input`'s words are of `text`'s, as a `timedStream`. Read one after
/// another, the shares are the whole script, at the same times.
final class ScriptShares: AIVoiceStreaming, @unchecked Sendable {
    private let lock = NSLock()
    private let script: [(after: TimeInterval, seconds: Double)]
    private let clock: TickClock
    private let total: Int
    private var words = 0
    private var cursor = 0

    init(_ script: [(after: TimeInterval, seconds: Double)], of text: String, on clock: TickClock) {
        self.script = script
        self.clock = clock
        total = AnnouncementTiming.spokenWords(in: text)
    }

    func stream(_ request: URLRequest) -> AIVoiceAudioStream {
        let body = (try? JSONSerialization.jsonObject(with: request.httpBody ?? Data())) as? [String: Any]
        let input = body?["input"] as? String ?? ""
        let share: [(after: TimeInterval, seconds: Double)] = lock.withLock {
            words += AnnouncementTiming.spokenWords(in: input)
            let end = words >= total ? script.count : Int((Double(script.count) * Double(words) / Double(total)).rounded())
            defer { cursor = max(cursor, end) }
            return Array(script[cursor..<max(cursor, end)])
        }
        return timedStream(share, on: clock)
    }
}

/// `count` pieces of 0.32 s (what the server sends: `streaming_interval`),
/// each arriving `gap` seconds after the last.
func speechPieces(_ count: Int, every gap: TimeInterval) -> [(after: TimeInterval, seconds: Double)] {
    Array(repeating: (gap, 0.32), count: count)
}

/// Pieces making `seconds` of speech (to the nearest piece), made at `speed`
/// times real time.
func speechPieces(seconds: Double, at speed: Double) -> [(after: TimeInterval, seconds: Double)] {
    speechPieces(Int((seconds / 0.32).rounded()), every: 0.32 / speed)
}

/// Text of as many words as `wordsPerSecond` makes `seconds` of speech (the
/// Mac voice's 2.5 by default, which is what `LocalSpeaker.estimatedSeconds`
/// uses).
func text(takingSeconds seconds: Double, at wordsPerSecond: Double = LocalSpeaker.wordsPerSecond) -> String {
    Array(repeating: "word", count: Int((seconds * wordsPerSecond).rounded())).joined(separator: " ")
}

/// A voice library with nothing in it, for tests of what does not depend on the voices.
let noAIVoices = AIVoiceStore(root: URL(fileURLWithPath: "/nonexistent/ai-voices"))
