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
// piece plays as it arrives. Any failure throws, and the announcer then
// speaks in the Mac voice, so this Mac is never silent.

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
    let makePlayer: @Sendable () throws -> PCMStreamPlaying
    let coldStartWait: TimeInterval
    let firstAudioTimeout: TimeInterval
    let clock: AIVoiceClock
    let pacing: AIVoicePacing
    let log: @Sendable (String) -> Void

    public init(
        runtime: AIVoiceRuntime, store: AIVoiceStore,
        streamer: AIVoiceStreaming? = nil,
        makePlayer: @escaping @Sendable () throws -> PCMStreamPlaying = { try EnginePCMPlayer() },
        coldStartWait: TimeInterval = AIVoiceSpeaker.coldStartWait,
        firstAudioTimeout: TimeInterval = AIVoiceSpeaker.firstAudioTimeout,
        clock: AIVoiceClock = .system,
        pacing: AIVoicePacing = .standard,
        log: @escaping @Sendable (String) -> Void = { AIVoiceSpeaker.logger.notice("\($0, privacy: .public)") }
    ) {
        self.runtime = runtime
        self.store = store
        self.streamer = streamer ?? UnixSocketHTTP(layout: runtime.layout)
        self.makePlayer = makePlayer
        self.coldStartWait = coldStartWait
        self.firstAudioTimeout = firstAudioTimeout
        self.clock = clock
        self.pacing = pacing
        self.log = log
    }

    /// The AI voice of `profile`'s data folder.
    public init(profile: VitruvianSpeakerProfile) {
        self.init(runtime: AIVoiceRuntime(profile: profile), store: AIVoiceStore(profile: profile))
    }

    /// Speaks `text`. Throws when the Mac voice should say it instead: not
    /// ready, no audio in time, a failure before anything was heard. A
    /// failure after audio was heard throws `.interrupted`, which the
    /// announcer does not repeat. A cancellation throws `CancellationError`.
    public func speak(_ text: String, voiceID: String, started: @escaping @Sendable (Double) async -> Void) async throws {
        guard runtime.supported else { throw AIVoiceError.unsupported }
        let choice = AIVoiceChoice.resolve(voiceID, saved: store.list())
        guard let model = choice.model, let body = AIVoiceRequest.speech(text, choice: choice, store: store) else {
            throw AIVoiceError.voiceNotFound(voiceID)
        }
        // While it waits for the server and while it speaks, this claim
        // has the supervisor load this model and keep it loaded, even if a
        // design asks for another meanwhile.
        let claim = runtime.hold(model)
        defer { claim.release() }
        let base = try await server(for: model, holding: claim)
        runtime.touch()
        let limit = LocalSpeaker.timeLimit(for: text)
        let request = try AIVoiceRequest.urlRequest(base: base, body: body, timeout: limit)
        log("Speaking on this Mac in the AI voice \(choice.displayName).")
        let streamer = self.streamer
        let makePlayer = self.makePlayer
        let log = self.log
        let firstAudio = min(firstAudioTimeout, limit)
        let clock = self.clock
        let pacing = self.pacing
        let progress = AudioProgress()
        do {
            try await withThrowingTaskGroup(of: Void.self) { group in
                group.addTask {
                    try await Self.play(streamer.stream(request), makePlayer: makePlayer, text: text,
                                        started: started, log: log, progress: progress,
                                        pacing: pacing, clock: clock.now)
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
            throw progress.playing ? AIVoiceError.interrupted(error.localizedDescription) : error
        } catch {
            throw progress.playing ? AIVoiceError.interrupted(error.localizedDescription) : error
        }
        runtime.touch()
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

    /// Plays `chunks` as they arrive and returns when all of it was heard.
    ///
    /// Playback does not start with the first piece. It starts once the
    /// audio held covers what the server still has to make, judged from how
    /// fast the audio is arriving (`AIVoicePacer`): at once, after the short
    /// `prebuffer`, when the server is comfortably faster than speech; later,
    /// with a longer cushion, when it is slower. If playback still runs dry,
    /// the next pieces are held until there is a cushion again, so there is
    /// one pause rather than a stutter. The end of the stream always plays
    /// what is held. Pieces are played in whole samples: an odd byte waits
    /// for the next.
    static func play(
        _ chunks: AIVoiceAudioStream, makePlayer: () throws -> PCMStreamPlaying, text: String,
        started: @Sendable (Double) async -> Void, log: @Sendable (String) -> Void,
        progress: AudioProgress = AudioProgress(), prebuffer: Int = AIVoiceSpeaker.prebufferBytes,
        pacing: AIVoicePacing? = nil, clock: () -> Date = Date.init
    ) async throws {
        let began = clock()
        let box = PlayerBox()
        let estimate = LocalSpeaker.estimatedSeconds(for: text)
        var chosen = pacing ?? .standard
        if pacing == nil { chosen.prebuffer = AIVoiceAudio.seconds(ofPCMBytes: prebuffer) }
        var pacer = AIVoicePacer(pacing: chosen, estimate: estimate)
        var carry = Data()
        var held = Data()
        var bytes = 0
        var pauses = 0
        func hand(_ pcm: Data) throws {
            try box.player?.enqueue(pcm)
            bytes += pcm.count
            pacer.scheduled(AIVoiceAudio.seconds(ofPCMBytes: pcm.count), at: clock())
        }
        func begin() async throws {
            let now = clock()
            log(String(format: "AI voice: first audio after %.2f s; playing with %.1f s held%@.",
                       now.timeIntervalSince(began), AIVoiceAudio.seconds(ofPCMBytes: held.count),
                       pacer.rate(at: now).map { String(format: ", the server making %.2f s of audio a second", $0) } ?? ""))
            await started(estimate)
            try box.set(makePlayer())
            progress.markPlaying()
            try hand(held)
            held = Data()
        }
        func resume() throws {
            try hand(held)
            held = Data()
        }
        var dry = false
        do {
            try await withTaskCancellationHandler {
                for try await chunk in chunks {
                    let now = clock()
                    if !chunk.isEmpty { progress.markArrived() }
                    carry.append(chunk)
                    let whole = carry.count - carry.count % AIVoiceAudio.bytesPerSample
                    guard whole > 0 else { continue }
                    let piece = Data(carry.prefix(whole))
                    carry = Data(carry.dropFirst(whole))
                    // Whether the audio ran out before this piece came: that
                    // pause has happened; hold what comes until it need not
                    // happen again.
                    if box.player != nil, !dry, pacer.ranDry(at: now) {
                        dry = true
                        pauses += 1
                        pacer.beginWaiting(at: now)
                        log(String(format: "AI voice: ran dry %.1f s in; holding the audio until there is a cushion.",
                                   now.timeIntervalSince(began)))
                    }
                    pacer.arrive(AIVoiceAudio.seconds(ofPCMBytes: piece.count), at: now)
                    if box.player != nil, !dry {
                        try hand(piece)
                        continue
                    }
                    held.append(piece)
                    let heldSeconds = AIVoiceAudio.seconds(ofPCMBytes: held.count)
                    guard pacer.mayPlay(held: heldSeconds, resuming: dry, at: now) else { continue }
                    if dry {
                        dry = false
                        try resume()
                    } else {
                        try await begin()
                    }
                }
                if !held.isEmpty {
                    if box.player == nil { try await begin() } else { try resume() }
                }
                guard let player = box.player else { throw AIVoiceError.noAudio }
                try await player.finish()
            } onCancel: {
                box.stop()
            }
        } catch {
            box.stop()
            throw error
        }
        log(String(format: "AI voice: %.1f s of audio, done after %.1f s%@.",
                   AIVoiceAudio.seconds(ofPCMBytes: bytes), clock().timeIntervalSince(began),
                   pauses == 0 ? "" : ", paused \(pauses) time\(pauses == 1 ? "" : "s") to catch up"))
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
        pcm.withUnsafeBytes { raw in
            for i in 0..<frames {
                let sample = Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))
                out[i] = Float(sample) / 32768
            }
        }
        let accepted: Bool = lock.withLock {
            guard !stopped else { return false }
            pending += 1
            return true
        }
        guard accepted else { throw CancellationError() }
        node.scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { [weak self] _ in
            self?.bufferPlayed()
        }
    }

    private func bufferPlayed() {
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
