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
import os

// Speaking in the AI voice: the announcement goes to the local server,
// which streams 24 kHz PCM back while it is still generating, and each
// piece plays as it arrives. A long announcement goes as several requests,
// a few sentences each (`AIVoiceTextParts`), played back to back as one.
// When the listen-back check is loaded on the server (`AIVoiceListenBack`),
// each part plays only once it has been made whole and checked
// (`AIVoiceCheckedParts`); otherwise it plays as it arrives, as before.
// Any failure throws, and the announcer then speaks in the Mac voice, so
// this Mac is never silent.

/// Says text in an AI voice and returns once it has finished playing.
public protocol AIVoiceSpeaking: Sendable {
    /// `started` is told roughly how long the speech will be just before
    /// the first audio plays, so a media pause can be held for it.
    func speak(_ text: String, voiceID: String, started: @escaping @Sendable (Double) async -> Void) async throws
}

/// The audio, piece by piece, as the server sends it. Reading it in a
/// cancelled task throws `CancellationError`.
public protocol AIVoiceStreaming: Sendable {
    func stream(_ request: URLRequest) -> AIVoiceAudioStream
}

/// Plays 16-bit mono 24 kHz PCM as it is handed over.
public protocol PCMStreamPlaying: AnyObject, Sendable {
    func enqueue(_ pcm: Data) throws
    /// Returns once everything handed over has been heard.
    func finish() async throws
    func stop()
    /// Tells `observer` how playback goes (`SpokenClipRecorder`). A player
    /// that cannot says nothing.
    func observe(_ observer: PlaybackObserving)
}

extension PCMStreamPlaying {
    public func observe(_ observer: PlaybackObserving) {}
}

public struct AIVoiceSpeaker: AIVoiceSpeaking {
    public static let logger = Logger(subsystem: "com.vitruviansoftware.speaker", category: "ai-voice")

    /// When the runtime is installed and the model already downloaded but
    /// the server is not running (stopped as idle), how long an
    /// announcement waits for it to start before the Mac voice speaks.
    /// Starting from the disk takes seconds; a download is never waited for.
    public static let coldStartWait: TimeInterval = 20
    /// How long the server may take to send the first audio.
    public static let firstAudioTimeout: TimeInterval = 15

    /// The least audio held before playback starts, when the server is
    /// comfortably faster than speech: 0.15 s. A slower server gets a longer
    /// wait, sized from how fast its audio arrives (`AIVoicePacing`).
    public static let prebufferBytes = 7_200

    public let runtime: AIVoiceRuntime
    public let store: AIVoiceStore
    let streamer: AIVoiceStreaming
    let remoteStreamer: AIVoiceStreaming
    let activeColabSession: @Sendable () -> ColabTTSSessionInfo?
    let makePlayer: @Sendable () throws -> PCMStreamPlaying
    let coldStartWait: TimeInterval
    let firstAudioTimeout: TimeInterval
    let clock: AIVoiceClock
    let pacing: AIVoicePacing
    let log: @Sendable (String) -> Void
    /// Where each announcement's clip is kept; nil keeps none.
    let clips: SpokenClipStore?
    /// Writes down what each part says before it plays; nil checks nothing.
    let listener: AIVoiceListening?
    /// Says a part that failed the check twice in the Mac voice.
    let renderer: MacVoiceRendering
    /// How long the first part may take to be made and checked before it
    /// plays unchecked (`AIVoiceListenBack.firstPartWait`).
    let firstPartWait: TimeInterval

    public init(
        runtime: AIVoiceRuntime, store: AIVoiceStore,
        streamer: AIVoiceStreaming? = nil,
        remoteStreamer: AIVoiceStreaming = LoopbackHTTPStreamer(),
        colabSessionURL: URL? = nil,
        activeColabSession: (@Sendable () -> ColabTTSSessionInfo?)? = nil,
        makePlayer: @escaping @Sendable () throws -> PCMStreamPlaying = { try EnginePCMPlayer() },
        coldStartWait: TimeInterval = AIVoiceSpeaker.coldStartWait,
        firstAudioTimeout: TimeInterval = AIVoiceSpeaker.firstAudioTimeout,
        clock: AIVoiceClock = .system,
        pacing: AIVoicePacing = .standard,
        log: @escaping @Sendable (String) -> Void = { AIVoiceSpeaker.logger.notice("\($0, privacy: .public)") },
        clips: SpokenClipStore? = nil,
        listener: AIVoiceListening? = nil,
        renderer: MacVoiceRendering = SystemMacVoiceRenderer(),
        firstPartWait: TimeInterval = AIVoiceListenBack.firstPartWait
    ) {
        self.runtime = runtime
        self.store = store
        self.streamer = streamer ?? UnixSocketHTTP(layout: runtime.layout)
        self.remoteStreamer = remoteStreamer
        if let activeColabSession {
            self.activeColabSession = activeColabSession
        } else if let colabSessionURL {
            self.activeColabSession = { ColabTTSSessionManager.loadActiveSession(at: colabSessionURL) }
        } else {
            self.activeColabSession = { nil }
        }
        self.makePlayer = makePlayer
        self.coldStartWait = coldStartWait
        self.firstAudioTimeout = firstAudioTimeout
        self.clock = clock
        self.pacing = pacing
        self.log = log
        self.clips = clips
        self.listener = listener
        self.renderer = renderer
        self.firstPartWait = firstPartWait
    }

    /// The AI voice of `profile`'s data folder. Only with `keepsClips`
    /// does it keep spoken clips there (and then only when the announcer
    /// says so, `SpokenClipContext.keep`): a speaker made without asking
    /// for it, as a test's is, never writes to a real data folder. It
    /// checks each part when its server has the listen-back check loaded;
    /// on a Mac without the memory for the check it never asks.
    public init(profile: VitruvianSpeakerProfile, keepsClips: Bool = false) {
        let runtime = AIVoiceRuntime(profile: profile)
        self.init(runtime: runtime, store: AIVoiceStore(profile: profile),
                  colabSessionURL: profile.colabTTSSessionURL,
                  clips: keepsClips ? SpokenClipStore(profile: profile) : nil,
                  listener: AIVoiceListenBack.fits() ? ServerListening(http: UnixSocketHTTP(layout: runtime.layout)) : nil)
    }

    /// Speaks `text`. Throws when the Mac voice should say it instead: not
    /// ready, no audio in time, a failure before anything was heard. A
    /// failure after audio was heard throws `.interrupted`, which the
    /// announcer does not repeat. A cancellation throws `CancellationError`.
    ///
    /// When the announcer asks for it, every attempt keeps a clip from its
    /// first moment, so "That one sounded wrong" always means this one: one
    /// that falls back to the Mac voice is kept as such, with no audio.
    public func speak(_ text: String, voiceID: String, started: @escaping @Sendable (Double) async -> Void) async throws {
        let recorder = SpokenClipContext.keep
            ? clips?.begin(text: text, voiceID: voiceID, source: SpokenClipContext.source, clock: clock) : nil
        // The clip's number goes back to the announcer, for the history.
        defer {
            if let recorder, recorder.sequence > 0 { SpokenClipContext.clip?.set(recorder.sequence) }
        }
        do {
            try await speak(text, voiceID: voiceID, started: started, recorder: recorder)
            recorder?.finish(.finished)
        } catch is CancellationError {
            recorder?.finish(.cancelled)
            throw CancellationError()
        } catch AIVoiceError.interrupted(let why) {
            recorder?.finish(.interrupted, message: why)
            throw AIVoiceError.interrupted(why)
        } catch {
            recorder?.finish(.fellBack, message: Self.fellBack(error))
            throw error
        }
    }

    /// The record's words for an attempt the Mac voice said instead.
    static func fellBack(_ error: Error) -> String {
        "fell back to the Mac voice: \(error.localizedDescription)"
    }

    private func speak(_ text: String, voiceID: String, started: @escaping @Sendable (Double) async -> Void,
                       recorder: SpokenClipRecorder?) async throws {
        let choice = AIVoiceChoice.resolve(voiceID, saved: store.list())

        // Opt-in Colab work-session remote TTS takes precedence when active,
        // non-expired, and backed by a live tunnel PID (also unlocking Intel Macs).
        if let colabSession = activeColabSession() {
            do {
                try await speakOverColab(
                    text,
                    voiceID: voiceID,
                    choice: choice,
                    session: colabSession,
                    started: started,
                    recorder: recorder
                )
                return
            } catch is CancellationError {
                throw CancellationError()
            } catch let error as AIVoiceError {
                if case .interrupted = error { throw error }
                if case .voiceNotFound = error { throw error }
                log("Colab TTS failed before first audio (\(error.localizedDescription)); falling back.")
                if !runtime.supported {
                    throw error
                }
            } catch {
                log("Colab TTS failed before first audio (\(error.localizedDescription)); falling back.")
                if !runtime.supported {
                    throw error
                }
            }
        }

        guard runtime.supported else { throw AIVoiceError.unsupported }
        // A long text goes as several requests, a few sentences each
        // (`AIVoiceTextParts`); a short one as one, as it always has.
        var texts = AIVoiceTextParts.parts(of: text)
        var bodies = texts.compactMap { AIVoiceRequest.speech($0, choice: choice, store: store) }
        guard let model = choice.model, bodies.count == texts.count else {
            throw AIVoiceError.voiceNotFound(voiceID)
        }
        // While it waits for the server and while it speaks, this claim
        // has the supervisor load this model and keep it loaded, even if a
        // design asks for another meanwhile.
        let claim = runtime.hold(model)
        defer { claim.release() }
        let base = try await server(for: model, holding: claim)
        runtime.touch()
        // With the listen-back check loaded, the first part is kept short,
        // since it is made and checked whole before anything plays.
        var listenBack: AIVoiceListenBackSetup?
        if let listener, await listener.isReady(base: base) {
            listenBack = AIVoiceListenBackSetup(listener: listener, base: base, renderer: renderer,
                                                macVoice: AIVoiceFallbackContext.macVoice ?? "",
                                                firstPartWait: firstPartWait,
                                                wordsPerSecond: AIVoiceSpeed.wordsPerSecond(for: choice, store: store))
            texts = AIVoiceTextParts.checkedParts(of: text)
            bodies = texts.compactMap { AIVoiceRequest.speech($0, choice: choice, store: store) }
            guard bodies.count == texts.count else { throw AIVoiceError.voiceNotFound(voiceID) }
        }
        // How long this voice takes, from the voice itself, sizes the wait
        // and the time limit alike.
        let speed = AIVoiceSpeed.wordsPerSecond(for: choice, store: store)
        let measured = AIVoiceSpeed.measuredWordsPerSecond(of: choice, store: store)
        // The time limit is the whole text's, as before; each part asks for
        // no more audio than its own allowance (`max_tokens`), and the
        // playback also stops there, in case a server makes more.
        let allowance = AIVoiceSpeed.allowance(for: text, measuredWordsPerSecond: measured).seconds
        let limit = AIVoiceSpeed.timeLimit(for: text, wordsPerSecond: speed, allowance: allowance)
        let parts = try zip(texts, bodies).map { part, body in
            AIVoiceSpeechPart(
                request: try AIVoiceRequest.urlRequest(base: base, body: body, timeout: limit),
                allowance: AIVoiceSpeed.allowance(for: part, measuredWordsPerSecond: measured).seconds)
        }
        log("Speaking on this Mac in the AI voice \(choice.displayName)\(Self.inParts(parts.count))"
            + (listenBack == nil ? "." : ", each part checked before it plays."))
        recorder?.describe(voiceName: choice.displayName, model: model.id)
        try await streamAndPlay(
            parts: parts,
            streamer: streamer,
            text: text,
            started: started,
            speed: speed,
            limit: limit,
            recorder: recorder,
            listenBack: listenBack.map { ($0, texts) }
        )
        runtime.touch()
    }

    /// " in N parts" for a text sent as more than one request; nothing for one.
    static func inParts(_ count: Int) -> String { count > 1 ? " in \(count) parts" : "" }

    private func speakOverColab(
        _ text: String,
        voiceID: String,
        choice: AIVoiceChoice,
        session: ColabTTSSessionInfo,
        started: @escaping @Sendable (Double) async -> Void,
        recorder: SpokenClipRecorder?
    ) async throws {
        guard let base = session.baseURL, LoopbackHTTPStreamer.isLoopbackURL(base) else {
            throw AIVoiceError.server("Colab TTS session has an invalid loopback URL.")
        }
        // The same parts as on this Mac: the remote server runs the same
        // model, which loses its place on a long text the same way.
        let texts = AIVoiceTextParts.parts(of: text)
        var bodies: [[String: Any]] = []
        for part in texts {
            guard let body = try AIVoiceRequest.remoteSpeech(part, choice: choice, store: store, model: session.model) else {
                throw AIVoiceError.voiceNotFound(voiceID)
            }
            bodies.append(body)
        }
        let speed = AIVoiceSpeed.wordsPerSecond(for: choice, store: store)
        let measured = AIVoiceSpeed.measuredWordsPerSecond(of: choice, store: store)
        let allowance = AIVoiceSpeed.allowance(for: text, measuredWordsPerSecond: measured).seconds
        let limit = AIVoiceSpeed.timeLimit(for: text, wordsPerSecond: speed, allowance: allowance)
        let parts = try zip(texts, bodies).map { part, body in
            AIVoiceSpeechPart(
                request: try AIVoiceRequest.urlRequest(base: base, body: body, timeout: limit),
                allowance: AIVoiceSpeed.allowance(for: part, measuredWordsPerSecond: measured).seconds)
        }
        log("Speaking via Colab TTS (\(session.accelerator.shortLabel), \(session.model.rawValue)) in voice \(choice.displayName)\(Self.inParts(parts.count)).")
        recorder?.describe(voiceName: choice.displayName, model: session.model.rawValue)
        try await streamAndPlay(
            parts: parts,
            streamer: remoteStreamer,
            text: text,
            started: started,
            speed: speed,
            limit: limit,
            recorder: recorder
        )
    }

    private func streamAndPlay(
        parts: [AIVoiceSpeechPart],
        streamer: AIVoiceStreaming,
        text: String,
        started: @escaping @Sendable (Double) async -> Void,
        speed: Double,
        limit: TimeInterval,
        recorder: SpokenClipRecorder?,
        listenBack: (setup: AIVoiceListenBackSetup, texts: [String])? = nil
    ) async throws {
        let makePlayer = self.makePlayer
        let log = self.log
        let firstAudio = min(firstAudioTimeout, limit)
        let clock = self.clock
        let pacing = self.pacing
        let progress = AudioProgress()
        do {
            try await withThrowingTaskGroup(of: Void.self) { group in
                group.addTask {
                    // One part plays exactly as a whole text always has, cut
                    // at its allowance by the playback. Several play as one
                    // stream, through one player, each part cut at its own
                    // allowance as it arrives (`joined`).
                    let audio: AIVoiceAudioStream
                    let runOnLimit: TimeInterval?
                    if let listenBack {
                        // Each part cut at its own allowance, checked, and
                        // handed on only once settled (`checked`).
                        audio = Self.checked(parts, texts: listenBack.texts, setup: listenBack.setup, streamer: streamer,
                                             progress: progress, clock: clock, log: log, recorder: recorder)
                        runOnLimit = nil
                    } else if parts.count == 1 {
                        audio = streamer.stream(parts[0].request)
                        runOnLimit = parts[0].allowance
                    } else {
                        audio = Self.joined(parts, streamer: streamer, log: log, recorder: recorder)
                        runOnLimit = nil
                    }
                    try await Self.play(audio, makePlayer: makePlayer, text: text,
                                        started: started, log: log, progress: progress,
                                        pacing: pacing, timeLimit: limit, wordsPerSecond: speed,
                                        runOnLimit: runOnLimit, clock: clock,
                                        recorder: recorder)
                }
                // A wedged server must not hold the speech lock: no audio
                // within `firstAudio` gives up; then a backstop, as for the
                // Mac voice, for a stream or output that never ends.
                group.addTask {
                    try await clock.sleep(firstAudio)
                    if !progress.arrived { throw AIVoiceError.firstAudioTimedOut(firstAudio) }
                    try await clock.sleep(max(0, limit - firstAudio))
                    throw AIVoiceError.timedOut
                }
                defer { group.cancelAll() }
                try await group.next()
            }
        } catch is CancellationError {
            throw CancellationError()
        } catch let error as AIVoiceError {
            if case .interrupted = error { throw error }
            if case .timedOut = error, progress.playing { recorder?.timedOutWhilePlaying() }
            throw progress.playing ? AIVoiceError.interrupted(error.localizedDescription) : error
        } catch {
            throw progress.playing ? AIVoiceError.interrupted(error.localizedDescription) : error
        }
    }

    /// The parts' audio one after another, as one stream. Each part is
    /// asked for the moment the one before it has all been read, and the
    /// playback reads as fast as the server sends (it never waits on what
    /// has been heard), so the next part is asked for long before the one
    /// before it has been heard: the server makes audio several times faster
    /// than it is spoken, and there is no gap. The parts are asked for one at
    /// a time, not all at once: the server makes one at a time, and a second
    /// request would only slow the first.
    ///
    /// Each part is cut at its own allowance: audio past it is dropped, that
    /// part's stream is closed (which hangs up, so the server stops making
    /// it), the clip is marked as having run on, and the next part is asked
    /// for. Every part ends on a whole sample. A part that fails fails the
    /// whole stream. `cancel()` closes the part being read and asks for no more.
    static func joined(_ parts: [AIVoiceSpeechPart], streamer: AIVoiceStreaming,
                       log: @escaping @Sendable (String) -> Void,
                       recorder: SpokenClipRecorder?) -> AIVoiceAudioStream {
        let current = CurrentPart()
        let reading = JoinedReading()
        let bytesPerSample = AIVoiceAudio.bytesPerSample
        // Read by one reader, one piece at a time, so `reading` is never
        // touched by two at once.
        let stream = AsyncThrowingStream<Data, Error>(unfolding: {
            while true {
                if reading.part == nil {
                    guard reading.next < parts.count else { return nil }
                    guard !current.isCancelled else { throw CancellationError() }
                    let audio = streamer.stream(parts[reading.next].request)
                    guard current.set(audio) else { throw CancellationError() }
                    reading.start(audio)
                }
                guard var part = reading.part else { continue }
                let chunk = try await part.iterator.next()
                reading.part = part
                guard let chunk else {
                    reading.endPart()
                    continue
                }
                part.carry.append(chunk)
                let whole = part.carry.count - part.carry.count % bytesPerSample
                guard whole > 0 else {
                    reading.part = part
                    continue
                }
                var piece = Data(part.carry.prefix(whole))
                part.carry = Data(part.carry.dropFirst(whole))
                let limitBytes = Int((parts[reading.next].allowance * Double(AIVoiceAudio.sampleRate)).rounded()) * bytesPerSample
                let over = part.passed + piece.count > limitBytes
                if over { piece = Data(piece.prefix(max(0, limitBytes - part.passed))) }
                part.passed += piece.count
                reading.part = part
                reading.total += piece.count
                if over {
                    part.audio.cancel()
                    let at = AIVoiceAudio.seconds(ofPCMBytes: reading.total)
                    log(String(format: "AI voice: part %d of %d ran past its length limit (%.1f s); cut at %.1f s.",
                               reading.next + 1, parts.count, AIVoiceAudio.seconds(ofPCMBytes: part.passed), at))
                    recorder?.ranOn(cutAt: at)
                    reading.endPart()
                }
                if !piece.isEmpty { return piece }
            }
        })
        return AIVoiceAudioStream(stream, onCancel: { current.cancel() })
    }

    /// The server, when it is ready for `model`. Otherwise asks for it and,
    /// only when it can start from the disk, waits a little; else throws
    /// "Preparing the AI voice", and the caller speaks in the Mac voice.
    /// After a failure, while its back-off lasts, `start` throws at once
    /// and nothing is started. A loaded model is not used while an older
    /// claim on another model waits (`claim` is queued behind it): the
    /// supervisor serves that one first and swaps this model out.
    func server(for model: AIVoiceModel, holding claim: AIVoiceTicket) async throws -> URL {
        let runtime = self.runtime
        func ready() async -> URL? {
            guard let base = await runtime.readyServer(for: model),
                  !runtime.isQueuedBehind(claim, modelLoaded: true) else { return nil }
            return base
        }
        if let base = await ready() { return base }
        try runtime.start(model: model)
        guard runtime.isInstalled, runtime.modelDownloaded(model), coldStartWait > 0 else {
            throw AIVoiceError.notReady("Preparing the AI voice")
        }
        let deadline = clock.now().addingTimeInterval(coldStartWait)
        while clock.now() < deadline {
            try await clock.sleep(0.25)
            if let base = await ready() { return base }
            if runtime.status().phase == .failed { break }
        }
        throw AIVoiceError.notReady("Preparing the AI voice (the server is still starting)")
    }

    /// What the playing loop is told, one at a time, so that nothing it
    /// decides is raced: a piece of audio, the end of the stream, a failure,
    /// or that the time audio may be held back until has come.
    private enum PlaybackEvent: Sendable {
        case chunk(Data)
        case end
        case failed(Error)
        case deadline(Int)
    }

    /// Plays `chunks` as they arrive and returns when all of it was heard.
    ///
    /// Playback does not start with the first piece. It starts once the
    /// audio held covers what the server still has to make, judged from how
    /// fast the audio is arriving (`AIVoicePacer`): at once, after the short
    /// `prebuffer`, when the server is comfortably faster than speech; later,
    /// with a longer cushion, when it is slower. If playback still runs dry,
    /// the next pieces are held until there is a cushion again, so there is
    /// one pause rather than a stutter. Held audio is played at the end of
    /// the stream, and also when the time it may be held back for is up,
    /// even if no more audio comes (a timer on `clock`). `timeLimit` is the
    /// speech's own time limit; audio is never held back past the point
    /// where it could no longer be heard in full before it. Pieces are
    /// played in whole samples: an odd byte waits for the next. With
    /// `runOnLimit`, no audio past that many seconds is played. When more
    /// arrives, the stream is cancelled (which hangs up on the server, so it
    /// stops making it) and the clip is kept as `ranOn`; audio that ends
    /// exactly at the limit is logged as having reached it, nothing more.
    static func play(
        _ chunks: AIVoiceAudioStream, makePlayer: () throws -> PCMStreamPlaying, text: String,
        started: @Sendable (Double) async -> Void, log: @Sendable (String) -> Void,
        progress: AudioProgress = AudioProgress(), pacing: AIVoicePacing = .standard,
        timeLimit: TimeInterval? = nil, wordsPerSecond: Double = LocalSpeaker.wordsPerSecond,
        runOnLimit: TimeInterval? = nil,
        clock: AIVoiceClock = .system, recorder: SpokenClipRecorder? = nil
    ) async throws {
        let began = clock.now()
        let box = PlayerBox()
        let estimate = AIVoiceSpeed.estimatedSeconds(for: text, wordsPerSecond: wordsPerSecond)
        var pacer = AIVoicePacer(pacing: pacing, estimate: estimate, began: began, timeLimit: timeLimit)
        var carry = Data()
        var held = Data()
        var bytes = 0
        var pauses = 0
        var dry = false
        // Whole-sample bytes let through, and the most that may be.
        var passed = 0
        let limitBytes = runOnLimit.map {
            Int(($0 * Double(AIVoiceAudio.sampleRate)).rounded()) * AIVoiceAudio.bytesPerSample
        }
        var cut = false

        // The audio is read one piece at a time, each when asked for, in a
        // task of its own, so that the loop below can also be woken by the
        // timer and never reads the clock after a later piece moved it.
        let (events, sink) = AsyncStream.makeStream(of: PlaybackEvent.self)
        let (demand, wantMore) = AsyncStream.makeStream(of: Void.self)
        let reader = Task {
            var iterator = chunks.makeAsyncIterator()
            for await _ in demand {
                do {
                    guard let chunk = try await iterator.next() else {
                        sink.yield(.end)
                        return
                    }
                    sink.yield(.chunk(chunk))
                } catch {
                    sink.yield(.failed(error))
                    return
                }
            }
        }
        var timer: Task<Void, Never>?
        var armedFor: Date?
        var generation = 0
        func cleanUp() {
            reader.cancel()
            timer?.cancel()
            wantMore.finish()
            sink.finish()
        }

        /// Audio is being held back: wake the loop when it may be no longer.
        /// Called again as audio arrives, since the deadline moves with it;
        /// the timer is set again only when it did.
        func armTimer() {
            guard let due = pacer.deadline, due != armedFor || timer == nil else { return }
            timer?.cancel()
            generation += 1
            armedFor = due
            let mine = generation
            let delay = max(0, due.timeIntervalSince(clock.now()))
            timer = Task {
                do { try await clock.sleep(delay) } catch { return }
                sink.yield(.deadline(mine))
            }
        }
        func stopWaiting() {
            timer?.cancel()
            timer = nil
            armedFor = nil
            generation += 1
        }
        func hand(_ pcm: Data) throws {
            try box.player?.enqueue(pcm)
            bytes += pcm.count
            pacer.scheduled(AIVoiceAudio.seconds(ofPCMBytes: pcm.count), at: clock.now())
        }
        func begin(timedOut: Bool = false) async throws {
            stopWaiting()
            let now = clock.now()
            recorder?.firstAudio(after: now.timeIntervalSince(began), serverRate: pacer.rate(at: now))
            log(String(format: "AI voice: first audio after %.2f s; playing with %.1f s held%@%@.",
                       now.timeIntervalSince(began), AIVoiceAudio.seconds(ofPCMBytes: held.count),
                       pacer.rate(at: now).map { String(format: ", the server making %.2f s of audio a second", $0) } ?? "",
                       timedOut ? ", as long as it can be held back" : ""))
            await started(estimate)
            let player = try makePlayer()
            if let recorder { player.observe(recorder) }
            try box.set(player)
            progress.markPlaying()
            try hand(held)
            held = Data()
        }
        func resume() throws {
            stopWaiting()
            dry = false
            try hand(held)
            held = Data()
        }
        /// True when the audio ran past `runOnLimit`: read no more.
        func handle(_ chunk: Data) async throws -> Bool {
            let now = clock.now()
            if !chunk.isEmpty { progress.markArrived() }
            recorder?.received(chunk)
            carry.append(chunk)
            let whole = carry.count - carry.count % AIVoiceAudio.bytesPerSample
            guard whole > 0 else { return false }
            var piece = Data(carry.prefix(whole))
            carry = Data(carry.dropFirst(whole))
            if let limitBytes, passed + piece.count > limitBytes {
                piece = Data(piece.prefix(max(0, limitBytes - passed)))
                cut = true
            }
            passed += piece.count
            guard !piece.isEmpty else { return cut }
            // Whether the audio ran out before this piece came: that pause
            // has happened; hold what comes until it need not happen again.
            if box.player != nil, !dry, pacer.ranDry(at: now) {
                dry = true
                pauses += 1
                recorder?.paused()
                pacer.beginWaiting(at: now)
                log(String(format: "AI voice: ran dry %.1f s in; holding the audio until there is a cushion.",
                           now.timeIntervalSince(began)))
            }
            pacer.arrive(AIVoiceAudio.seconds(ofPCMBytes: piece.count), at: now)
            if box.player != nil, !dry {
                try hand(piece)
                return cut
            }
            held.append(piece)
            guard pacer.mayPlay(held: AIVoiceAudio.seconds(ofPCMBytes: held.count), resuming: dry, at: now) else {
                armTimer()
                return cut
            }
            if dry { try resume() } else { try await begin() }
            return cut
        }

        do {
            try await withTaskCancellationHandler {
                wantMore.yield(())
                loop: for await event in events {
                    switch event {
                    case .failed(let error):
                        throw error
                    case .end:
                        break loop
                    case .deadline(let issued):
                        // Stale when what it was for has already been played.
                        guard issued == generation, !held.isEmpty else { continue }
                        if dry {
                            log(String(format: "AI voice: nothing more came in %.1f s; playing what is held.",
                                       clock.now().timeIntervalSince(began)))
                            try resume()
                        } else if box.player == nil {
                            try await begin(timedOut: true)
                        }
                    case .chunk(let chunk):
                        if try await handle(chunk) {
                            // Ran past the allowance: close the stream, so the
                            // server stops making it, and ask for no more.
                            chunks.cancel()
                            reader.cancel()
                            wantMore.finish()
                            break loop
                        }
                        wantMore.yield(())
                    }
                }
                // Otherwise the loop ends early only when this task was cancelled.
                try Task.checkCancellation()
                // Only audio that arrived past the allowance is known to have
                // run on; audio that merely filled it may be the server's
                // own stop at `max_tokens`, or the end of the words.
                if cut {
                    let at = AIVoiceAudio.seconds(ofPCMBytes: passed)
                    log(String(format: "AI voice: more audio came past its length limit; cut at %.1f s.", at))
                    recorder?.ranOn(cutAt: at)
                } else if let limitBytes, passed >= limitBytes {
                    log(String(format: "AI voice: reached its length limit at %.1f s.",
                               AIVoiceAudio.seconds(ofPCMBytes: passed)))
                }
                if !held.isEmpty {
                    if box.player == nil { try await begin() } else { try resume() }
                }
                guard let player = box.player else { throw AIVoiceError.noAudio }
                try await player.finish()
            } onCancel: {
                box.stop()
                chunks.cancel()
                reader.cancel()
                wantMore.finish()
                sink.finish()
            }
        } catch {
            // However it failed (the player too), the request being read is
            // closed, so the server stops making audio nobody will hear.
            chunks.cancel()
            cleanUp()
            box.stop()
            throw error
        }
        cleanUp()
        log(String(format: "AI voice: %.1f s of audio, done after %.1f s%@.",
                   AIVoiceAudio.seconds(ofPCMBytes: bytes), clock.now().timeIntervalSince(began),
                   pauses == 0 ? "" : ", paused \(pauses) time\(pauses == 1 ? "" : "s") to catch up"))
    }
}

/// One request of an announcement, and the most audio it may bring, in seconds.
struct AIVoiceSpeechPart: Sendable {
    let request: URLRequest
    let allowance: TimeInterval
}

/// Where `joined` is in its parts: the part being read, how much of it
/// has passed, and how much of all of them. Used by its one reader only.
private final class JoinedReading: @unchecked Sendable {
    struct Part {
        let audio: AIVoiceAudioStream
        var iterator: AIVoiceAudioStream.AsyncIterator
        var carry = Data()
        var passed = 0
    }

    var part: Part?
    var next = 0
    var total = 0

    func start(_ audio: AIVoiceAudioStream) { part = Part(audio: audio, iterator: audio.makeAsyncIterator()) }

    func endPart() {
        part = nil
        next += 1
    }
}

/// The part being read, where a cancellation can reach it.
private final class CurrentPart: @unchecked Sendable {
    private let lock = NSLock()
    private var audio: AIVoiceAudioStream?
    private var cancelled = false

    var isCancelled: Bool { lock.withLock { cancelled } }

    /// False, and `audio` closed, once cancelled.
    func set(_ audio: AIVoiceAudioStream) -> Bool {
        let refused: Bool = lock.withLock {
            if cancelled { return true }
            self.audio = audio
            return false
        }
        if refused { audio.cancel() }
        return !refused
    }

    func cancel() {
        let audio: AIVoiceAudioStream? = lock.withLock {
            cancelled = true
            return self.audio
        }
        audio?.cancel()
    }
}

/// Whether audio has come from the server, and whether any has played.
final class AudioProgress: @unchecked Sendable {
    private let lock = NSLock()
    private var _arrived = false
    private var _playing = false
    var arrived: Bool { lock.withLock { _arrived } }
    var playing: Bool { lock.withLock { _playing } }
    func markArrived() { lock.withLock { _arrived = true } }
    func markPlaying() { lock.withLock { _playing = true } }
}

/// The player, once there is one, where a cancellation can reach it.
private final class PlayerBox: @unchecked Sendable {
    private let lock = NSLock()
    private var _player: PCMStreamPlaying?
    private var cancelled = false

    var player: PCMStreamPlaying? { lock.withLock { _player } }

    func set(_ player: PCMStreamPlaying) throws {
        let refused: Bool = lock.withLock {
            if cancelled { return true }
            _player = player
            return false
        }
        if refused {
            player.stop()
            throw CancellationError()
        }
    }

    func stop() {
        let player: PCMStreamPlaying? = lock.withLock {
            cancelled = true
            return _player
        }
        player?.stop()
    }
}

// MARK: - The real player

/// `AVAudioEngine` with one player node, fed 32-bit float buffers made from
/// the 16-bit PCM, waited on through each buffer's played-back callback.
public final class EnginePCMPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let engine = AVAudioEngine()
    private let node = AVAudioPlayerNode()
    private let format: AVAudioFormat
    private let lock = NSLock()
    private var pending = 0
    private var finished = false
    private var stopped = false
    private var waiter: CheckedContinuation<Void, Error>?
    private var observer: PlaybackObserving?

    public init() throws {
        guard let format = AVAudioFormat(
            commonFormat: .pcmFormatFloat32, sampleRate: Double(AIVoiceAudio.sampleRate),
            channels: AVAudioChannelCount(AIVoiceAudio.channels), interleaved: false) else {
            throw AIVoiceError.noAudio
        }
        self.format = format
        engine.attach(node)
        engine.connect(node, to: engine.mainMixerNode, format: format)
        engine.prepare()
        try engine.start()
        node.play()
    }

    public func enqueue(_ pcm: Data) throws {
        let frames = pcm.count / AIVoiceAudio.bytesPerSample
        guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)),
              let out = buffer.floatChannelData?[0] else { return }
        buffer.frameLength = AVAudioFrameCount(frames)
        Self.convert(pcm, frames: frames, into: out)
        let accepted: Bool = lock.withLock {
            guard !stopped else { return false }
            pending += 1
            return true
        }
        guard accepted else { throw CancellationError() }
        node.scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { [weak self] _ in
            self?.bufferPlayed(frames: frames)
        }
    }

    /// `frames` samples of 16-bit little-endian `pcm` as floats from -1 to
    /// just under 1, the format the player node is fed.
    static func convert(_ pcm: Data, frames: Int, into out: UnsafeMutablePointer<Float>) {
        pcm.withUnsafeBytes { raw in
            for i in 0..<frames {
                let sample = Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))
                out[i] = Float(sample) / 32768
            }
        }
    }

    /// Tells `observer` as each buffer is heard, from the played-back
    /// callbacks: nothing runs on the audio render thread.
    public func observe(_ observer: PlaybackObserving) {
        lock.withLock { self.observer = observer }
    }

    private func bufferPlayed(frames: Int) {
        lock.withLock { observer }?.bufferPlayed(frames: frames)
        let done: CheckedContinuation<Void, Error>? = lock.withLock {
            pending -= 1
            guard finished, pending <= 0 else { return nil }
            let w = waiter
            waiter = nil
            return w
        }
        done?.resume()
    }

    public func finish() async throws {
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            let resumeNow: Bool = lock.withLock {
                finished = true
                if stopped || pending <= 0 { return true }
                waiter = cont
                return false
            }
            if resumeNow { cont.resume() }
        }
        teardown()
    }

    public func stop() {
        let w: CheckedContinuation<Void, Error>? = lock.withLock {
            stopped = true
            let w = waiter
            waiter = nil
            return w
        }
        teardown()
        w?.resume(throwing: CancellationError())
    }

    private func teardown() {
        node.stop()
        engine.stop()
    }

    deinit { engine.stop() }
}
