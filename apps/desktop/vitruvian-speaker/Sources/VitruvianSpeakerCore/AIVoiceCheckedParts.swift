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

import AVFoundation
import Foundation

// Playing an announcement's parts only once each has passed the listen-back
// check (`AIVoiceListenBack`). Each part's audio is collected whole, written
// down by the server, and compared with the part's words. One that fails is
// made again, once; one that fails again is said in the Mac voice instead,
// rendered to audio and played in its place in the same stream, so the rest
// of the announcement goes on in the AI voice. The next part is made and
// checked while the one before it plays: the server makes audio several times
// faster than it is spoken, so normally nothing waits. Only the first part is
// waited for, and it is kept short for that (`AIVoiceTextParts.checkedParts`).

/// Writes down what a part's audio says.
public protocol AIVoiceListening: Sendable {
    /// Whether the check is loaded on the server at `base`.
    func isReady(base: URL) async -> Bool
    /// The words in `pcm` (16-bit mono at the voice's rate), with times.
    func transcribe(_ pcm: Data, base: URL) async throws -> [AIVoiceListenBack.HeardWord]
}

/// The AI voice's own server, which loads the check beside the voice model.
public struct ServerListening: AIVoiceListening {
    /// How long a part's transcription may take. It takes well under a
    /// second; past this the part plays unchecked rather than wait.
    public static let timeout: TimeInterval = 15

    let http: AIVoiceHTTP

    public init(http: AIVoiceHTTP) { self.http = http }

    public func isReady(base: URL) async -> Bool {
        var request = URLRequest(url: base.appendingPathComponent("v1/models"), timeoutInterval: 1.5)
        request.httpMethod = "GET"
        guard let (data, code) = try? await http.send(request), code == 200,
              let loaded = AIVoiceRuntime.loadedModels(data) else { return false }
        return loaded.contains(AIVoiceListenBack.modelID)
    }

    public func transcribe(_ pcm: Data, base: URL) async throws -> [AIVoiceListenBack.HeardWord] {
        let (data, code) = try await http.send(
            AIVoiceListenBack.transcriptionRequest(base: base, pcm: pcm, timeout: Self.timeout))
        guard code == 200 else { throw AIVoiceError.server("the listen-back check answered HTTP \(code)") }
        guard let words = AIVoiceListenBack.heardWords(fromTranscription: data) else {
            throw AIVoiceError.server("the listen-back check's answer could not be read")
        }
        return words
    }
}

/// Which Mac voice says a part the AI voice could not. Set by the announcer
/// around the speech; nil takes the best installed US English voice.
public enum AIVoiceFallbackContext {
    @TaskLocal public static var macVoice: String?
}

/// Says text in the Mac voice into audio, not out loud.
public protocol MacVoiceRendering: Sendable {
    /// `text` in the Mac voice `voiceID` (as `LocalSpeaker` chooses it), as
    /// 16-bit mono PCM at the AI voice's rate.
    func render(_ text: String, voiceID: String) async throws -> Data
}

/// `AVSpeechSynthesizer.write`, converted to the AI voice's format. Its
/// buffers come on the main run loop, which the app, the extension's tool
/// and the command line all keep running.
public struct SystemMacVoiceRenderer: MacVoiceRendering {
    public init() {}

    public func render(_ text: String, voiceID: String) async throws -> Data {
        let choice = LocalSpeaker.chooseVoice(requested: voiceID, from: SystemSpeechSynthesizer().installedVoices())
        let (samples, rate) = try await RenderJob.system().run(text: text, voiceID: choice.voice?.id)
        guard !samples.isEmpty else { throw AIVoiceError.noAudio }
        return try Self.pcm16(samples, rate: rate)
    }

    /// Mono float samples at `rate` as 16-bit PCM at the AI voice's rate.
    static func pcm16(_ samples: [Float], rate: Double) throws -> Data {
        guard let source = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false),
              let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: Double(AIVoiceAudio.sampleRate),
                                         channels: 1, interleaved: true),
              let converter = AVAudioConverter(from: source, to: target),
              let input = AVAudioPCMBuffer(pcmFormat: source, frameCapacity: AVAudioFrameCount(samples.count)) else {
            throw AIVoiceError.noAudio
        }
        input.frameLength = AVAudioFrameCount(samples.count)
        samples.withUnsafeBufferPointer { input.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }
        let capacity = AVAudioFrameCount(Double(samples.count) * target.sampleRate / rate) + 1024
        guard let output = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: capacity) else { throw AIVoiceError.noAudio }
        var given = false
        var failure: NSError?
        let status = converter.convert(to: output, error: &failure) { _, outStatus in
            if given {
                outStatus.pointee = .endOfStream
                return nil
            }
            given = true
            outStatus.pointee = .haveData
            return input
        }
        guard status != .error, let data = output.int16ChannelData else {
            throw failure ?? AIVoiceError.noAudio
        }
        return Data(bytes: data[0], count: Int(output.frameLength) * AIVoiceAudio.bytesPerSample)
    }
}

/// One rendering: the samples so far and the waiter, resumed exactly once,
/// when the synthesizer hands over its last (empty) buffer or the waiting
/// task is cancelled. `synthesize` and `stop` are the synthesizer's: the
/// system's in use, a stand-in in tests.
final class RenderJob: @unchecked Sendable {
    typealias Synthesize = @Sendable (_ text: String, _ voiceID: String?,
                                      _ onBuffer: @escaping @Sendable (AVAudioBuffer) -> Void) -> Void

    private let lock = NSLock()
    private let synthesize: Synthesize
    private let stop: @Sendable () -> Void
    private var continuation: CheckedContinuation<([Float], Double), Error>?
    private var samples: [Float] = []
    private var rate: Double = 22_050
    private var done = false

    init(synthesize: @escaping Synthesize, stop: @escaping @Sendable () -> Void) {
        self.synthesize = synthesize
        self.stop = stop
    }

    /// `AVSpeechSynthesizer.write`, kept alive for as long as the job.
    static func system() -> RenderJob {
        let box = SynthesizerBox()
        return RenderJob(synthesize: { text, voiceID, onBuffer in
            let utterance = AVSpeechUtterance(string: text)
            if let voiceID, let voice = AVSpeechSynthesisVoice(identifier: voiceID) { utterance.voice = voice }
            box.synthesizer.write(utterance) { onBuffer($0) }
        }, stop: { box.synthesizer.stopSpeaking(at: .immediate) })
    }

    /// The samples and their rate once the synthesizer has handed over the
    /// last buffer. A cancellation, before or during, throws
    /// `CancellationError`; buffers after it are dropped.
    func run(text: String, voiceID: String?) async throws -> ([Float], Double) {
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (cont: CheckedContinuation<([Float], Double), Error>) in
                start(text: text, voiceID: voiceID, continuation: cont)
            }
        } onCancel: {
            cancel()
        }
    }

    private func start(text: String, voiceID: String?, continuation: CheckedContinuation<([Float], Double), Error>) {
        // A cancellation that came first: nothing is synthesized at all.
        let cancelled: Bool = lock.withLock {
            if done { return true }
            self.continuation = continuation
            return false
        }
        if cancelled {
            continuation.resume(throwing: CancellationError())
            return
        }
        synthesize(text, voiceID) { [self] buffer in
            guard let pcm = buffer as? AVAudioPCMBuffer else { return }
            if pcm.frameLength == 0 {
                finish(nil)
                return
            }
            append(pcm)
        }
    }

    private func append(_ pcm: AVAudioPCMBuffer) {
        let frames = Int(pcm.frameLength)
        var chunk = [Float](repeating: 0, count: frames)
        if let floats = pcm.floatChannelData {
            for i in 0..<frames { chunk[i] = floats[0][i] }
        } else if let ints = pcm.int16ChannelData {
            for i in 0..<frames { chunk[i] = Float(ints[0][i]) / 32768 }
        } else {
            return
        }
        lock.withLock {
            guard !done else { return }
            rate = pcm.format.sampleRate
            samples += chunk
        }
    }

    private func cancel() {
        finish(CancellationError())
        stop()
    }

    private func finish(_ error: Error?) {
        let (cont, result): (CheckedContinuation<([Float], Double), Error>?, ([Float], Double)) = lock.withLock {
            let cont = continuation
            continuation = nil
            done = true
            return (cont, (samples, rate))
        }
        if let error { cont?.resume(throwing: error) } else { cont?.resume(returning: result) }
    }
}

/// The system synthesizer, held by the closures that use it.
private final class SynthesizerBox: @unchecked Sendable {
    let synthesizer = AVSpeechSynthesizer()
}

// MARK: - The checked stream

/// What the speaker needs to check its parts: who listens, on which server,
/// who says a part in the Mac voice and in which voice, and how long each
/// part may take to be made and checked before it plays anyway.
struct AIVoiceListenBackSetup: Sendable {
    let listener: AIVoiceListening
    let base: URL
    let renderer: MacVoiceRendering
    let macVoice: String
    /// The longest a Mac-voice rendering may take, and never past the
    /// part's deadline, before the closer of the AI voice's attempts plays
    /// instead.
    var renderTimeout: TimeInterval = 10
    /// How long the first part may take to be made and checked before it
    /// plays unchecked, as it arrives (`AIVoiceListenBack.firstPartWait`).
    var firstPartWait: TimeInterval = AIVoiceListenBack.firstPartWait
    /// A later part must be settled this long before the audio already
    /// handed on runs out; otherwise it plays unchecked, as it arrives.
    var margin: TimeInterval = 0.5
    /// The voice's speed, which sizes the estimate of how much audio a
    /// part will be, to see early when it cannot be made in time.
    var wordsPerSecond: Double = LocalSpeaker.wordsPerSecond
}

extension AIVoiceSpeaker {
    /// Pieces of this many bytes (0.32 s) go to the player, as the server's
    /// own pieces did, so playback and its record keep the same grain.
    static let checkedPieceBytes = 15_360

    /// The parts' audio one after another, as one stream. Each part plays
    /// once it is settled (`settle`): made whole, checked, made again or
    /// said in the Mac voice. The next part is settled as soon as the last
    /// piece of the one before it is handed on, long before that one has
    /// been heard. Each part has a deadline: the first, `firstPartWait`
    /// after the start; a later one, `margin` before the audio handed on so
    /// far would run out (`CheckedReading.playsUntil`). A part not settled by then plays as it arrives,
    /// unchecked, as every part did before the check, so a slow server
    /// (another program using the GPU, a slower Mac) never adds a gap. A
    /// part that fails fails the stream, as unchecked parts do. `cancel()`
    /// closes the part being read and asks for no more.
    static func checked(_ parts: [AIVoiceSpeechPart], texts: [String], setup: AIVoiceListenBackSetup,
                        streamer: AIVoiceStreaming, progress: AudioProgress, clock: AIVoiceClock,
                        log: @escaping @Sendable (String) -> Void,
                        recorder: SpokenClipRecorder?) -> AIVoiceAudioStream {
        let current = CheckedCurrent()
        let reading = CheckedReading()
        let began = clock.now()
        let stream = AsyncThrowingStream<Data, Error>(unfolding: {
            while true {
                if !reading.pending.isEmpty { return reading.take(at: clock.now()) }
                if let (feed, offset) = reading.streaming {
                    if let more = try await feed.next(from: offset, clock: clock) {
                        let piece = Data(more.prefix(checkedPieceBytes))
                        reading.streaming = (feed, offset + piece.count)
                        return reading.hand(piece, at: clock.now())
                    }
                    if feed.ranOnBytes != nil { recorder?.ranOn(cutAt: AIVoiceAudio.seconds(ofPCMBytes: reading.total)) }
                    reading.streaming = nil
                    continue
                }
                guard reading.next < parts.count else { return nil }
                guard !current.isCancelled else { throw CancellationError() }
                // Nothing handed on yet (the first part, or only empty parts
                // so far): the first part's wait, from the start.
                let deadline = reading.playsUntil.map { $0.addingTimeInterval(-setup.margin) }
                    ?? began.addingTimeInterval(setup.firstPartWait)
                let settled = try await settle(reading.next, parts: parts, texts: texts, setup: setup, streamer: streamer,
                                               deadline: deadline, current: current, progress: progress, clock: clock,
                                               log: log)
                recorder?.listenedBack(settled.record)
                reading.next += 1
                switch settled.play {
                case .whole(let pcm, let ranOnBytes):
                    if let cut = ranOnBytes { recorder?.ranOn(cutAt: AIVoiceAudio.seconds(ofPCMBytes: reading.total + cut)) }
                    reading.queue(pcm, pieceBytes: checkedPieceBytes)
                case .asItArrives(let feed):
                    reading.streaming = (feed, 0)
                }
            }
        })
        return AIVoiceAudioStream(stream, onCancel: { current.cancel() })
    }

    /// One part, settled: what plays, and what the check found.
    struct SettledPart {
        enum Play {
            /// This audio, whole; `ranOnBytes` when it was cut at its allowance.
            case whole(Data, ranOnBytes: Int?)
            /// This attempt, as it arrives: it was not ready to check in time.
            case asItArrives(PartFeed)
        }

        var play: Play
        var record: SpokenClipRecord.ListenBackPart
    }

    /// The check's deadline passed.
    private struct NotInTime: Error {}

    /// Makes part `index`, checks it, and makes it again once if it failed;
    /// a second failure is rendered in the Mac voice. By `deadline` the part
    /// must be settled: an attempt not made by then plays as it arrives, and
    /// one made but not checked by then plays as made, both unchecked. A
    /// second attempt is still asked for when the deadline has passed: it
    /// then plays as it arrives, as every part did before the check, which
    /// is better than the first, known to be wrong. When the check cannot run
    /// (an error from it, not a failing score), the part plays as made. When
    /// the Mac voice cannot render it by the deadline, the closer of the two
    /// attempts plays.
    static func settle(_ index: Int, parts: [AIVoiceSpeechPart], texts: [String], setup: AIVoiceListenBackSetup,
                       streamer: AIVoiceStreaming, deadline: Date, current: CheckedCurrent, progress: AudioProgress,
                       clock: AIVoiceClock, log: @escaping @Sendable (String) -> Void) async throws -> SettledPart {
        let part = parts[index]
        let text = texts[index]
        let label = "part \(index + 1) of \(parts.count)"
        var attempts: [(made: MadePart, score: AIVoiceListenBack.Score?)] = []
        var records: [SpokenClipRecord.ListenBackPart.Attempt] = []
        func settled(_ play: SettledPart.Play, _ outcome: SpokenClipRecord.ListenBackPart.Outcome) -> SettledPart {
            SettledPart(play: play, record: .init(part: index + 1, text: text, attempts: records, outcome: outcome))
        }
        let expected = AIVoiceSpeed.estimatedSeconds(for: text, wordsPerSecond: setup.wordsPerSecond)
        for attempt in 1...2 {
            let audio = streamer.stream(part.request)
            let limit = Int((part.allowance * Double(AIVoiceAudio.sampleRate)).rounded()) * AIVoiceAudio.bytesPerSample
            let feed = PartFeed(audio: audio, limit: limit, progress: progress, began: clock.now())
            guard current.set(feed) else { throw CancellationError() }
            guard try await feed.waitWhole(until: deadline, expectedSeconds: expected, clock: clock) else {
                log("AI voice: \(label) was not made in time to check; playing it as it arrives.")
                records.append(.init(seconds: AIVoiceAudio.seconds(ofPCMBytes: feed.pcm.count), ranOn: false, errorRate: nil,
                                     longestMiss: nil, unexplainedSeconds: nil, heard: nil, failure: nil,
                                     checkSeconds: nil, error: "not made in time to check"))
                return settled(.asItArrives(feed), .notInTime)
            }
            let made = MadePart(pcm: feed.pcm, ranOnBytes: feed.ranOnBytes)
            let began = clock.now()
            let score: AIVoiceListenBack.Score
            do {
                let remaining = deadline.timeIntervalSince(began)
                guard remaining > 0 else { throw NotInTime() }
                let heard = try await withThrowingTaskGroup(of: [AIVoiceListenBack.HeardWord].self) { group in
                    group.addTask { try await setup.listener.transcribe(made.pcm, base: setup.base) }
                    group.addTask {
                        try await clock.sleep(remaining)
                        throw NotInTime()
                    }
                    defer { group.cancelAll() }
                    return try await group.next()!
                }
                score = AIVoiceListenBack.score(text: text, heard: heard, seconds: AIVoiceAudio.seconds(ofPCMBytes: made.pcm.count))
            } catch is CancellationError {
                throw CancellationError()
            } catch is NotInTime {
                log("AI voice: \(label) could not be checked in time; playing it unchecked.")
                records.append(.init(made: made, score: nil, checkSeconds: clock.now().timeIntervalSince(began),
                                     error: "not checked in time"))
                return settled(.whole(made.pcm, ranOnBytes: made.ranOnBytes), .notInTime)
            } catch {
                if Task.isCancelled { throw CancellationError() }
                log("AI voice: the listen-back check could not run on \(label) (\(error.localizedDescription)); playing it unchecked.")
                records.append(.init(made: made, score: nil, checkSeconds: clock.now().timeIntervalSince(began),
                                     error: error.localizedDescription))
                return settled(.whole(made.pcm, ranOnBytes: made.ranOnBytes), .unchecked)
            }
            records.append(.init(made: made, score: score, checkSeconds: clock.now().timeIntervalSince(began)))
            attempts.append((made, score))
            if score.passed {
                if attempt > 1 { log("AI voice: \(label) passed the listen-back check when made again.") }
                return settled(.whole(made.pcm, ranOnBytes: made.ranOnBytes), attempt == 1 ? .passed : .retried)
            }
            log("AI voice: \(label) failed the listen-back check (\(score.failure ?? "")); "
                + (attempt == 1 ? "making it again." : "the Mac voice says it."))
        }
        // The Mac voice too must be ready by the part's deadline, or the audio
        // before it would run out and leave a gap: past it, the closer of the
        // two attempts plays instead.
        let budget = min(setup.renderTimeout, deadline.timeIntervalSince(clock.now()))
        do {
            guard budget > 0 else { throw AIVoiceError.timedOut }
            let pcm = try await withThrowingTaskGroup(of: Data.self) { group in
                group.addTask { try await setup.renderer.render(text, voiceID: setup.macVoice) }
                group.addTask {
                    try await clock.sleep(budget)
                    throw AIVoiceError.timedOut
                }
                defer { group.cancelAll() }
                return try await group.next()!
            }
            return settled(.whole(pcm, ranOnBytes: nil), .macVoice)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            if Task.isCancelled { throw CancellationError() }
            log("AI voice: the Mac voice could not say \(label) (\(error.localizedDescription)); playing the closer attempt.")
            let closest = attempts.min { closeness($0.score) < closeness($1.score) }!
            return settled(.whole(closest.made.pcm, ranOnBytes: closest.made.ranOnBytes), .closestAttempt)
        }
    }

    /// Lower is closer to the words: what was wrong, plus a word's worth for
    /// each unexplained second.
    static func closeness(_ score: AIVoiceListenBack.Score?) -> Double {
        guard let score else { return .infinity }
        return score.errorRate * Double(max(1, score.words)) + score.unexplainedSeconds * 2.5
    }

    /// One attempt's audio, whole, cut at the part's allowance.
    struct MadePart {
        var pcm: Data
        /// Where it was cut, when more came past the allowance.
        var ranOnBytes: Int?
    }
}

/// One request's audio, read in the background as it arrives and kept, cut
/// at the part's allowance (past which it hangs up, so the server stops
/// making it). It can be waited on whole, or read as it comes.
final class PartFeed: @unchecked Sendable {
    /// How often a wait looks again.
    static let poll: TimeInterval = 0.02

    private let lock = NSLock()
    private var data = Data()
    private var finished = false
    private var failure: Error?
    private var cut: Int?
    private var task: Task<Void, Never>?
    private let audio: AIVoiceAudioStream
    let began: Date

    init(audio: AIVoiceAudioStream, limit: Int, progress: AudioProgress, began: Date) {
        self.audio = audio
        self.began = began
        task = Task { [self] in
            do {
                for try await chunk in audio {
                    if !chunk.isEmpty { progress.markArrived() }
                    if append(chunk, limit: limit) {
                        audio.cancel()
                        break
                    }
                }
                finish(nil)
            } catch {
                finish(error)
            }
        }
    }

    /// Adds `chunk`; true when it went past `limit` (and was cut there).
    private func append(_ chunk: Data, limit: Int) -> Bool {
        lock.withLock {
            data.append(chunk)
            guard data.count > limit else { return false }
            data = Data(data.prefix(limit))
            cut = limit
            return true
        }
    }

    private func finish(_ error: Error?) {
        lock.withLock {
            finished = true
            failure = error
        }
    }

    /// The audio so far, in whole samples.
    var pcm: Data {
        lock.withLock { Data(data.prefix(data.count - data.count % AIVoiceAudio.bytesPerSample)) }
    }

    /// Where it was cut at its allowance; nil when it was not.
    var ranOnBytes: Int? { lock.withLock { cut } }

    /// Waits for all of it; false at `deadline`, or as soon as the rate it
    /// arrives at (after its first second) says `expectedSeconds` of audio
    /// cannot all come by then. Throws what the stream threw.
    func waitWhole(until deadline: Date, expectedSeconds: Double, clock: AIVoiceClock) async throws -> Bool {
        while true {
            let (done, error, bytes) = lock.withLock { (finished, failure, data.count) }
            if let error { throw error }
            if done { return true }
            let now = clock.now()
            if now >= deadline { return false }
            let elapsed = now.timeIntervalSince(began)
            let seconds = AIVoiceAudio.seconds(ofPCMBytes: bytes)
            if elapsed >= 1, seconds > 0, began.addingTimeInterval(expectedSeconds * elapsed / seconds) > deadline {
                return false
            }
            try await clock.sleep(Self.poll)
        }
    }

    /// The audio from `offset` on, in whole samples, as soon as there is
    /// some; nil once all of it has been read. Throws what the stream threw.
    func next(from offset: Int, clock: AIVoiceClock) async throws -> Data? {
        while true {
            let (chunk, done, error): (Data, Bool, Error?) = lock.withLock {
                let whole = data.count - data.count % AIVoiceAudio.bytesPerSample
                return (whole > offset ? data.subdata(in: offset..<whole) : Data(), finished, failure)
            }
            if !chunk.isEmpty { return chunk }
            if let error { throw error }
            if done { return nil }
            try await clock.sleep(Self.poll)
        }
    }

    func cancel() {
        task?.cancel()
        audio.cancel()
    }
}

/// Where `checked` is: the next part to settle, the pieces of the one
/// settled last not yet handed on, the part playing as it arrives, the bytes
/// handed on so far, and when what was handed on will have been heard if it
/// plays as soon as it may (a piece that came late starts when it came).
/// Used by its one reader only.
private final class CheckedReading: @unchecked Sendable {
    var next = 0
    var pending: [Data] = []
    var streaming: (PartFeed, Int)?
    var total = 0
    var playsUntil: Date?

    func queue(_ pcm: Data, pieceBytes: Int) {
        var at = 0
        while at < pcm.count {
            let end = min(pcm.count, at + pieceBytes)
            pending.append(Data(pcm[pcm.startIndex + at..<pcm.startIndex + end]))
            at = end
        }
    }

    func take(at now: Date) -> Data { hand(pending.removeFirst(), at: now) }

    func hand(_ piece: Data, at now: Date) -> Data {
        playsUntil = max(playsUntil ?? now, now).addingTimeInterval(AIVoiceAudio.seconds(ofPCMBytes: piece.count))
        total += piece.count
        return piece
    }
}

/// The attempt being read, where a cancellation can reach it.
final class CheckedCurrent: @unchecked Sendable {
    private let lock = NSLock()
    private var feed: PartFeed?
    private var cancelled = false

    var isCancelled: Bool { lock.withLock { cancelled } }

    /// False, and `feed` closed, once cancelled. The attempt before is
    /// closed when a new one starts (it has been read in full, or dropped).
    func set(_ feed: PartFeed) -> Bool {
        let (refused, previous): (Bool, PartFeed?) = lock.withLock {
            if cancelled { return (true, nil) }
            let previous = self.feed
            self.feed = feed
            return (false, previous)
        }
        previous?.cancel()
        if refused { feed.cancel() }
        return !refused
    }

    func cancel() {
        let feed: PartFeed? = lock.withLock {
            cancelled = true
            return self.feed
        }
        feed?.cancel()
    }
}

extension SpokenClipRecord.ListenBackPart.Attempt {
    init(made: AIVoiceSpeaker.MadePart, score: AIVoiceListenBack.Score?, checkSeconds: Double, error: String? = nil) {
        self.init(seconds: AIVoiceAudio.seconds(ofPCMBytes: made.pcm.count), ranOn: made.ranOnBytes != nil,
                  errorRate: score.map { ($0.errorRate * 1000).rounded() / 1000 }, longestMiss: score?.longestMiss,
                  unexplainedSeconds: score?.unexplainedSeconds, heard: score?.heard, failure: score?.failure,
                  checkSeconds: (checkSeconds * 1000).rounded() / 1000, error: error)
    }
}
