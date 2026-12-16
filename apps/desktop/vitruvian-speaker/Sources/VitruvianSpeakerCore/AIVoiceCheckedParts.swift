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
// rendered to audio as it plays in its place in the same stream, so the rest
// of the announcement goes on in the AI voice. Audio the check judged babble
// never plays: when the Mac voice fails too, a take plays only up to where
// its words stopped matching, or the part is left out (`lastResort`). The next part is made and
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
    /// 16-bit mono PCM at the AI voice's rate, piece by piece as the
    /// synthesizer makes it. It throws `MacVoiceError` when the synthesizer
    /// makes nothing; `cancel()` stops it.
    func stream(_ text: String, voiceID: String) -> AIVoiceAudioStream
}

/// Why the Mac voice could not say a part.
public enum MacVoiceError: LocalizedError, Equatable {
    /// The synthesizer ended, or went quiet, without making any audio.
    case noAudio
    /// No audio came within this many seconds of asking.
    case noAudioInTime(Double)

    public var errorDescription: String? {
        switch self {
        case .noAudio: return "The Mac voice made no audio."
        case .noAudioInTime(let seconds): return String(format: "The Mac voice made no audio within %.1f s.", seconds)
        }
    }
}

/// `AVSpeechSynthesizer.write`, converted to the AI voice's format as it
/// comes. Its buffers and its "finished" come on the main run loop, which the
/// app, the extension's tool and the command line all keep running. It makes
/// speech about twice as fast as it is spoken (measured 2026-12-15 on the dev
/// Mac: 27 s of a part in 13 s, with the first audio after 0.5 s), so a part
/// plays as it is made and the made part is never waited for whole.
public struct SystemMacVoiceRenderer: MacVoiceRendering {
    public init() {}

    public func stream(_ text: String, voiceID: String) -> AIVoiceAudioStream {
        let choice = LocalSpeaker.chooseVoice(requested: voiceID, from: SystemSpeechSynthesizer().installedVoices())
        return Self.stream(RenderJob.system(), text: text, voiceID: choice.voice?.id)
    }

    /// `job`'s samples as the AI voice's PCM, as they come.
    static func stream(_ job: RenderJob, text: String, voiceID: String?) -> AIVoiceAudioStream {
        AIVoiceAudioStream.make { c in
            let resampler = PCM16Resampler()
            c.onTermination = { _ in job.cancel() }
            job.start(text: text, voiceID: voiceID, onSamples: { samples, rate in
                do {
                    let pcm = try resampler.convert(samples, rate: rate)
                    if !pcm.isEmpty { c.yield(pcm) }
                } catch {
                    c.finish(throwing: error)
                }
            }, onEnd: { error in
                if let error {
                    c.finish(throwing: error)
                    return
                }
                if let tail = try? resampler.flush(), !tail.isEmpty { c.yield(tail) }
                c.finish()
            })
        }
    }

    /// Mono float samples at `rate` as 16-bit PCM at the AI voice's rate.
    static func pcm16(_ samples: [Float], rate: Double) throws -> Data {
        let resampler = PCM16Resampler()
        return try resampler.convert(samples, rate: rate) + resampler.flush()
    }
}

/// Mono float samples to 16-bit PCM at the AI voice's rate, a piece at a
/// time: one converter for the whole rendering, so the pieces join without a
/// seam. Used by one rendering's buffers, which come one after another.
final class PCM16Resampler: @unchecked Sendable {
    private let lock = NSLock()
    private var converter: AVAudioConverter?
    private var rate: Double = 0
    private let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: Double(AIVoiceAudio.sampleRate),
                                       channels: 1, interleaved: true)!

    /// What `samples` make so far; the converter may hold a few back until
    /// the next piece or `flush`.
    func convert(_ samples: [Float], rate: Double) throws -> Data {
        guard !samples.isEmpty else { return Data() }
        return try lock.withLock {
            var out = Data()
            if converter == nil || rate != self.rate {
                if converter != nil { out += try drain(nil) }
                guard let source = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1,
                                                 interleaved: false),
                      let made = AVAudioConverter(from: source, to: target) else { throw AIVoiceError.noAudio }
                converter = made
                self.rate = rate
            }
            guard let input = AVAudioPCMBuffer(pcmFormat: converter!.inputFormat,
                                               frameCapacity: AVAudioFrameCount(samples.count)) else { throw AIVoiceError.noAudio }
            input.frameLength = AVAudioFrameCount(samples.count)
            samples.withUnsafeBufferPointer { input.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }
            return out + (try drain(input))
        }
    }

    /// The rest the converter held back, at the end.
    func flush() throws -> Data {
        try lock.withLock { converter == nil ? Data() : try drain(nil) }
    }

    /// Runs the converter over `input` (nil: the end of the stream).
    private func drain(_ input: AVAudioPCMBuffer?) throws -> Data {
        guard let converter else { return Data() }
        let frames = Double(input?.frameLength ?? 0)
        let capacity = AVAudioFrameCount(frames * target.sampleRate / rate) + 4096
        var given = false
        var out = Data()
        while true {
            guard let output = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: capacity) else { throw AIVoiceError.noAudio }
            var failure: NSError?
            let status = converter.convert(to: output, error: &failure) { _, outStatus in
                guard let input, !given else {
                    outStatus.pointee = input == nil ? .endOfStream : .noDataNow
                    return nil
                }
                given = true
                outStatus.pointee = .haveData
                return input
            }
            if status == .error { throw failure ?? AIVoiceError.noAudio }
            if let data = output.int16ChannelData, output.frameLength > 0 {
                out.append(Data(bytes: data[0], count: Int(output.frameLength) * AIVoiceAudio.bytesPerSample))
            }
            // A full buffer: there is more to take.
            guard status == .haveData, output.frameLength == output.frameCapacity else { break }
        }
        return out
    }
}

/// One rendering: hands on the samples of each buffer as the synthesizer
/// hands it over, and ends exactly once: when the synthesizer says it has
/// finished (on macOS 27 the empty last buffer `write` once ended with no
/// longer comes, and a rendering that waited for it never ended), when that
/// empty buffer does come, when it goes quiet (with what it made, or
/// `MacVoiceError.noAudio` when it made nothing), or when it is cancelled. `synthesize` and `stop` are the synthesizer's: the system's in
/// use, a stand-in in tests.
final class RenderJob: @unchecked Sendable {
    typealias Synthesize = @Sendable (_ text: String, _ voiceID: String?,
                                      _ onBuffer: @escaping @Sendable (AVAudioBuffer) -> Void,
                                      _ onFinish: @escaping @Sendable () -> Void) -> Void
    typealias OnSamples = @Sendable (_ samples: [Float], _ rate: Double) -> Void
    typealias OnEnd = @Sendable (_ error: Error?) -> Void

    /// How long the synthesizer may hand over nothing since its last
    /// buffer before the rendering ends: they come every few milliseconds
    /// while it speaks.
    static let quietLimit: TimeInterval = 5
    /// How long it may take to hand over the first. About half a second
    /// (measured 2026-12-15), but several on a Mac busy building and
    /// speaking; whoever waits on the rendering gives up sooner when it
    /// must (`AIVoiceListenBackSetup.macVoiceStartWait`).
    static let firstAudioLimit: TimeInterval = 30

    private let lock = NSLock()
    /// Keeps the samples and the end in order: no samples after the end.
    private let delivery = NSRecursiveLock()
    private let synthesize: Synthesize
    private let stop: @Sendable () -> Void
    private let quietLimit: TimeInterval
    private let firstAudioLimit: TimeInterval
    private let finishGrace: TimeInterval
    private let finishCap: TimeInterval
    private var onSamples: OnSamples?
    private var onEnd: OnEnd?
    private var made = 0
    private var lastHeard = Date()
    private var done = false
    private var watch: Task<Void, Never>?

    init(synthesize: @escaping Synthesize, stop: @escaping @Sendable () -> Void,
         quietLimit: TimeInterval = RenderJob.quietLimit, firstAudioLimit: TimeInterval = RenderJob.firstAudioLimit,
         finishGrace: TimeInterval = RenderJob.finishGrace, finishCap: TimeInterval = RenderJob.finishCap) {
        self.finishGrace = finishGrace
        self.finishCap = finishCap
        self.synthesize = synthesize
        self.stop = stop
        self.quietLimit = quietLimit
        self.firstAudioLimit = firstAudioLimit
    }

    /// `AVSpeechSynthesizer.write`, kept alive for as long as the job, with
    /// its delegate saying when it has finished. The job's callbacks hold
    /// the job weakly, so the synthesizer holding them does not keep it.
    /// Stopping goes to the main thread, where its buffers come.
    static func system() -> RenderJob {
        let box = SynthesizerBox()
        return RenderJob(synthesize: { text, voiceID, onBuffer, onFinish in
            let utterance = AVSpeechUtterance(string: text)
            if let voiceID, let voice = AVSpeechSynthesisVoice(identifier: voiceID) { utterance.voice = voice }
            box.setFinished(onFinish)
            box.synthesizer.delegate = box
            box.synthesizer.write(utterance) { onBuffer($0) }
        }, stop: { DispatchQueue.main.async { box.synthesizer.stopSpeaking(at: .immediate) } })
    }

    /// After "finished", the rendering ends once no buffer has come for
    /// this long: nothing promises the last ones come before it (on the dev
    /// Mac none came after), and any that keep coming are taken, for at most
    /// `finishCap`.
    static let finishGrace: TimeInterval = 0.15
    static let finishCap: TimeInterval = 2

    /// Starts it. `onSamples` gets each buffer's samples and their rate;
    /// `onEnd` comes once, last: nil when it finished, an error when it
    /// made nothing or was cancelled (`CancellationError`).
    func start(text: String, voiceID: String?, onSamples: @escaping OnSamples, onEnd: @escaping OnEnd) {
        let cancelled: Bool = lock.withLock {
            if done { return true }
            self.onSamples = onSamples
            self.onEnd = onEnd
            lastHeard = Date()
            return false
        }
        // A cancellation that came first: nothing is synthesized at all.
        if cancelled {
            onEnd(CancellationError())
            return
        }
        let watch = Task { [weak self, quietLimit, firstAudioLimit] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(min(0.25, quietLimit / 4)))
                guard let self else { return }
                let (quiet, made): (Bool, Int) = self.lock.withLock {
                    let limit = self.made > 0 ? quietLimit : firstAudioLimit
                    return (Date().timeIntervalSince(self.lastHeard) > limit, self.made)
                }
                if quiet {
                    self.finish(made > 0 ? nil : MacVoiceError.noAudio)
                    self.stop()
                    return
                }
            }
        }
        // Ended meanwhile (a cancel): no need to watch.
        let ended: Bool = lock.withLock {
            self.watch = watch
            return done
        }
        if ended { watch.cancel() }
        synthesize(text, voiceID, { [weak self] buffer in
            guard let self, let pcm = buffer as? AVAudioPCMBuffer else { return }
            if pcm.frameLength == 0 {
                finish(nil)
                return
            }
            append(pcm)
        }, { [weak self] in
            self?.finishWhenQuiet(since: Date())
        })
    }

    /// Stops it: `onEnd` gets `CancellationError` unless it already ended.
    func cancel() {
        finish(CancellationError())
        stop()
    }

    /// The whole rendering at once: its samples and their rate.
    func run(text: String, voiceID: String?) async throws -> ([Float], Double) {
        let collected = Collected()
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
                start(text: text, voiceID: voiceID, onSamples: { collected.add($0, rate: $1) }, onEnd: { error in
                    if let error { cont.resume(throwing: error) } else { cont.resume() }
                })
            }
        } onCancel: {
            cancel()
        }
        return collected.all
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
        delivery.withLock {
            let deliver: OnSamples? = lock.withLock {
                guard !done else { return nil }
                made += frames
                lastHeard = Date()
                return onSamples
            }
            deliver?(chunk, pcm.format.sampleRate)
        }
    }

    /// Ends once no buffer has come for `finishGrace`, looking again as
    /// long as they keep coming, but no later than `finishCap` after
    /// "finished" (`since`).
    private func finishWhenQuiet(since: Date) {
        DispatchQueue.global().asyncAfter(deadline: .now() + finishGrace) { [weak self] in
            guard let self else { return }
            let quiet: Bool = self.lock.withLock { Date().timeIntervalSince(self.lastHeard) >= self.finishGrace }
            if quiet || Date().timeIntervalSince(since) >= self.finishCap {
                self.finish(nil)
                self.stop()
            } else {
                self.finishWhenQuiet(since: since)
            }
        }
    }

    private func finish(_ error: Error?) {
        let end: OnEnd? = lock.withLock {
            guard !done else { return nil }
            done = true
            let end = onEnd
            onEnd = nil
            onSamples = nil
            return end
        }
        guard let end else { return }
        lock.withLock { watch }?.cancel()
        // After any samples being handed on: the end comes last.
        delivery.withLock {}
        end(error)
    }
}

/// The samples of a whole rendering.
private final class Collected: @unchecked Sendable {
    private let lock = NSLock()
    private var samples: [Float] = []
    private var rate: Double = 22_050
    func add(_ chunk: [Float], rate: Double) {
        lock.withLock {
            samples += chunk
            self.rate = rate
        }
    }
    var all: ([Float], Double) { lock.withLock { (samples, rate) } }
}

/// The system synthesizer, held by the closures that use it, and its
/// delegate, which says when it has finished.
private final class SynthesizerBox: NSObject, AVSpeechSynthesizerDelegate, @unchecked Sendable {
    let synthesizer = AVSpeechSynthesizer()
    private let lock = NSLock()
    private var finished: (@Sendable () -> Void)?

    func setFinished(_ finished: @escaping @Sendable () -> Void) { lock.withLock { self.finished = finished } }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        lock.withLock { finished }?()
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) {
        lock.withLock { finished }?()
    }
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
    /// How long the Mac voice may take to start, counted from when it is
    /// asked, when the part's deadline comes sooner. It starts in about half
    /// a second; past this it is given up on and the last resort plays
    /// (`AIVoiceSpeaker.lastResort`).
    var macVoiceStartWait: TimeInterval = 3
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
                    if let error = feed.lateError, var record = reading.lastRecord {
                        // The Mac voice stopped part way: what it said played,
                        // and the record says the rest was lost.
                        let why = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                        log("AI voice: the Mac voice stopped part way through part \(record.part) (\(why)); going on.")
                        record.macVoiceError = "stopped part way: " + why
                        recorder?.listenedBack(record)
                    }
                    reading.streaming = nil
                    continue
                }
                guard reading.next < parts.count else { return nil }
                guard !current.isCancelled else { throw CancellationError() }
                // Nothing handed on yet (the first part, or only empty parts
                // so far): the first part's wait, from the start. After a
                // part left out, which plays nothing, the audio before it may
                // already have run out: the next has the first part's wait
                // again, so it is still checked.
                var deadline = reading.playsUntil.map { $0.addingTimeInterval(-setup.margin) }
                    ?? began.addingTimeInterval(setup.firstPartWait)
                if let restart = reading.leftOutAt {
                    deadline = max(deadline, restart.addingTimeInterval(setup.firstPartWait))
                    reading.leftOutAt = nil
                }
                let settled = try await settle(reading.next, parts: parts, texts: texts, setup: setup, streamer: streamer,
                                               deadline: deadline, current: current, progress: progress, clock: clock,
                                               log: log)
                recorder?.listenedBack(settled.record)
                reading.lastRecord = settled.record
                reading.next += 1
                switch settled.play {
                case .whole(let pcm, let ranOnBytes):
                    if let cut = ranOnBytes { recorder?.ranOn(cutAt: AIVoiceAudio.seconds(ofPCMBytes: reading.total + cut)) }
                    if pcm.isEmpty { reading.leftOutAt = clock.now() }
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
    /// a second failure is said in the Mac voice. By `deadline` the part
    /// must be settled: a first attempt not made by then plays as it
    /// arrives, and one made but not checked by then plays as made, both
    /// unchecked, as every part did before the check. When the check cannot
    /// run on it (an error from it, not a failing score), it plays as made.
    /// A second attempt is the exception: the first was judged wrong, so one
    /// that cannot be checked (not made or checked in time, or the check
    /// failing to run) never plays unchecked; the Mac voice says the part.
    /// The Mac voice plays as soon as it has audio, as it is made; when it
    /// has none by the deadline (or `macVoiceStartWait`, when that is later),
    /// or fails, `lastResort` decides.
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
        // Why the second take could not be checked, when it could not.
        func uncheckedRetake(_ why: String, _ record: SpokenClipRecord.ListenBackPart.Attempt) {
            log("AI voice: \(label) was made again but \(why); not playing it unchecked, the Mac voice says it.")
            records.append(record)
        }
        takes: for attempt in 1...2 {
            let audio = streamer.stream(part.request)
            let limit = Int((part.allowance * Double(AIVoiceAudio.sampleRate)).rounded()) * AIVoiceAudio.bytesPerSample
            let feed = PartFeed(audio: audio, limit: limit, progress: progress, began: clock.now())
            guard current.set(feed) else { throw CancellationError() }
            guard try await feed.waitWhole(until: deadline, expectedSeconds: expected, clock: clock) else {
                let record = SpokenClipRecord.ListenBackPart.Attempt(
                    seconds: AIVoiceAudio.seconds(ofPCMBytes: feed.pcm.count), ranOn: false, errorRate: nil,
                    longestMiss: nil, unexplainedSeconds: nil, heard: nil, failure: nil, checkSeconds: nil,
                    error: "not made in time to check")
                if attempt > 1 {
                    uncheckedRetake("not in time to check it", record)
                    break takes
                }
                log("AI voice: \(label) was not made in time to check; playing it as it arrives.")
                records.append(record)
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
                let record = SpokenClipRecord.ListenBackPart.Attempt(
                    made: made, score: nil, checkSeconds: clock.now().timeIntervalSince(began), error: "not checked in time")
                if attempt > 1 {
                    uncheckedRetake("it could not be checked in time", record)
                    break takes
                }
                log("AI voice: \(label) could not be checked in time; playing it unchecked.")
                records.append(record)
                return settled(.whole(made.pcm, ranOnBytes: made.ranOnBytes), .notInTime)
            } catch {
                if Task.isCancelled { throw CancellationError() }
                let record = SpokenClipRecord.ListenBackPart.Attempt(
                    made: made, score: nil, checkSeconds: clock.now().timeIntervalSince(began),
                    error: error.localizedDescription)
                if attempt > 1 {
                    uncheckedRetake("the check could not run on it (\(error.localizedDescription))", record)
                    break takes
                }
                log("AI voice: the listen-back check could not run on \(label) (\(error.localizedDescription)); playing it unchecked.")
                records.append(record)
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
        // Both takes failed (or the second could not be checked): the Mac
        // voice says the part. It is made about twice as fast as it is
        // spoken, so it plays as it is made, as soon as it has audio; the
        // player keeps it queued behind any audio still playing.
        // Asked when it is asked for, not when its stream is set up.
        let asked = clock.now()
        let mac = PartFeed(audio: setup.renderer.stream(text, voiceID: setup.macVoice), limit: .max, progress: progress,
                           began: asked, endOnLateError: true)
        guard current.set(mac) else { throw CancellationError() }
        let macError: Error
        do {
            let startBy = max(deadline, mac.began.addingTimeInterval(setup.macVoiceStartWait))
            guard try await mac.waitForAudio(until: startBy, clock: clock) else {
                throw MacVoiceError.noAudioInTime((startBy.timeIntervalSince(mac.began) * 10).rounded() / 10)
            }
            return settled(.asItArrives(mac), .macVoice)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            if Task.isCancelled { throw CancellationError() }
            macError = error
        }
        mac.cancel()
        return lastResort(label: label, attempts: attempts, macError: macError, log: log) { play, outcome, cut in
            var result = settled(play, outcome)
            result.record.macVoiceError = (macError as? LocalizedError)?.errorDescription ?? macError.localizedDescription
            result.record.playedAttempt = cut?.attempt
            result.record.cutAtSeconds = cut?.seconds
            return result
        }
    }

    /// The least a failed take must still say right, before the words
    /// stopped matching, to be played up to there: half the part's words.
    /// Less is a fragment that tells the listener nothing they can use.
    static let leastCleanShare = 0.5
    /// How far past the last word heard right a cut take still plays, so
    /// that word's end is not clipped: Parakeet's word ends come a little
    /// early. Never past the start of the next word heard, which is not
    /// one of the part's.
    static let cutPad: TimeInterval = 0.15
    /// The fade at a cut, so it does not click.
    static let cutFade: TimeInterval = 0.03

    /// When the Mac voice could not say a part either. Never the audio the
    /// check judged babble: of the two takes, the one that said more of the
    /// part right before its words stopped matching plays only up to there
    /// (`Score.cleanSeconds`), when that is at least `leastCleanShare` of
    /// the part; otherwise the part is left out. A short spoken note in its
    /// place would need the Mac voice, which just failed, so it is silence;
    /// the clip's record says which (`cut_attempt` or `skipped`).
    static func lastResort(label: String, attempts: [(made: MadePart, score: AIVoiceListenBack.Score?)], macError: Error,
                           log: @Sendable (String) -> Void,
                           settled: (SettledPart.Play, SpokenClipRecord.ListenBackPart.Outcome,
                                     (attempt: Int, seconds: Double)?) -> SettledPart) -> SettledPart {
        let why = (macError as? LocalizedError)?.errorDescription ?? macError.localizedDescription
        let best = attempts.enumerated().compactMap { n, attempt -> (Int, MadePart, AIVoiceListenBack.Score)? in
            guard let score = attempt.score, score.cleanWords > 0,
                  Double(score.cleanWords) >= Double(score.words) * leastCleanShare else { return nil }
            return (n + 1, attempt.made, score)
        }.max { $0.2.cleanWords < $1.2.cleanWords }
        guard let (number, made, score) = best else {
            log("AI voice: the Mac voice could not say \(label) (\(why)), and neither take said half of it before "
                + "its words stopped matching; leaving it out.")
            return settled(.whole(Data(), ranOnBytes: nil), .skipped, nil)
        }
        let seconds = min(score.seconds, score.cleanSeconds + cutPad, score.nextHeardStart ?? .infinity)
        let pcm = cut(made.pcm, at: seconds)
        let rounded = (AIVoiceAudio.seconds(ofPCMBytes: pcm.count) * 100).rounded() / 100
        log("AI voice: the Mac voice could not say \(label) (\(why)); playing take \(number) up to where its words "
            + String(format: "stopped matching (%.1f of %.1f s, %d of %d words).", rounded, score.seconds,
                     score.cleanWords, score.words))
        return settled(.whole(pcm, ranOnBytes: nil), .cutAttempt, (number, rounded))
    }

    /// `pcm` up to `seconds`, in whole samples, faded out over `cutFade`.
    static func cut(_ pcm: Data, at seconds: Double) -> Data {
        let samples = min(pcm.count / AIVoiceAudio.bytesPerSample, Int(seconds * Double(AIVoiceAudio.sampleRate)))
        var out = Data(pcm.prefix(samples * AIVoiceAudio.bytesPerSample))
        let fade = min(samples, Int(cutFade * Double(AIVoiceAudio.sampleRate)))
        guard fade > 0 else { return out }
        out.withUnsafeMutableBytes { raw in
            for i in 0..<fade {
                let at = (samples - fade + i) * AIVoiceAudio.bytesPerSample
                let value = Int16(littleEndian: raw.loadUnaligned(fromByteOffset: at, as: Int16.self))
                let scaled = Int16(Double(value) * Double(fade - 1 - i) / Double(fade))
                raw.storeBytes(of: scaled.littleEndian, toByteOffset: at, as: Int16.self)
            }
        }
        return out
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

    /// Whether an error after some audio only ends it, as if it had
    /// finished, rather than failing whatever reads it: for the Mac voice,
    /// the last resort, whose failing part way through must not end the
    /// whole announcement.
    private let endOnLateError: Bool

    init(audio: AIVoiceAudioStream, limit: Int, progress: AudioProgress, began: Date, endOnLateError: Bool = false) {
        self.audio = audio
        self.began = began
        self.endOnLateError = endOnLateError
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

    /// The error that ended it after some audio, when `endOnLateError`
    /// turned it into an end.
    var lateError: Error? {
        lock.withLock { endOnLateError && !data.isEmpty && !(failure is CancellationError) ? failure : nil }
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

    /// Waits for its first audio: true once there is some, false at
    /// `deadline`. Throws what the stream threw, or `MacVoiceError.noAudio`
    /// when it ended with none.
    func waitForAudio(until deadline: Date, clock: AIVoiceClock) async throws -> Bool {
        while true {
            let (done, error, bytes) = lock.withLock { (finished, failure, data.count) }
            if bytes >= AIVoiceAudio.bytesPerSample { return true }
            if let error { throw error }
            if done { throw MacVoiceError.noAudio }
            if clock.now() >= deadline { return false }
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
            if let error {
                if endOnLateError, offset > 0, !(error is CancellationError) { return nil }
                throw error
            }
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
    /// When a part was left out, for the next part's deadline.
    var leftOutAt: Date?
    /// The record of the part settled last.
    var lastRecord: SpokenClipRecord.ListenBackPart?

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
