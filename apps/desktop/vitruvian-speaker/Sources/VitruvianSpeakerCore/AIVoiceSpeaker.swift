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

/// The audio, piece by piece, as the server sends it.
public protocol AIVoiceStreaming: Sendable {
    func stream(_ request: URLRequest) -> AsyncThrowingStream<Data, Error>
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

    public let runtime: AIVoiceRuntime
    public let store: AIVoiceStore
    let streamer: AIVoiceStreaming
    let makePlayer: @Sendable () throws -> PCMStreamPlaying
    let coldStartWait: TimeInterval
    let log: @Sendable (String) -> Void

    public init(
        runtime: AIVoiceRuntime, store: AIVoiceStore,
        streamer: AIVoiceStreaming = URLSessionPCMStreamer(),
        makePlayer: @escaping @Sendable () throws -> PCMStreamPlaying = { try EnginePCMPlayer() },
        coldStartWait: TimeInterval = AIVoiceSpeaker.coldStartWait,
        log: @escaping @Sendable (String) -> Void = { AIVoiceSpeaker.logger.notice("\($0, privacy: .public)") }
    ) {
        self.runtime = runtime
        self.store = store
        self.streamer = streamer
        self.makePlayer = makePlayer
        self.coldStartWait = coldStartWait
        self.log = log
    }

    /// The AI voice of `profile`'s data folder.
    public init(profile: VitruvianSpeakerProfile) {
        self.init(runtime: AIVoiceRuntime(profile: profile), store: AIVoiceStore(profile: profile))
    }

    public func speak(_ text: String, voiceID: String, started: @escaping @Sendable (Double) async -> Void) async throws {
        guard runtime.supported else { throw AIVoiceError.unsupported }
        let choice = AIVoiceChoice.resolve(voiceID, saved: store.list())
        guard let model = choice.model, let body = AIVoiceRequest.speech(text, choice: choice, store: store) else {
            throw AIVoiceError.voiceNotFound(voiceID)
        }
        let base = try await server(for: model)
        runtime.touch()
        let request = try AIVoiceRequest.urlRequest(base: base, body: body, timeout: LocalSpeaker.timeLimit(for: text))
        log("Speaking on this Mac in the AI voice \(choice.displayName).")
        let limit = LocalSpeaker.timeLimit(for: text)
        let streamer = self.streamer
        let makePlayer = self.makePlayer
        let log = self.log
        // A backstop, as for the Mac voice: a stream or an output that never
        // ends must not wedge the caller.
        try await withThrowingTaskGroup(of: Void.self) { group in
            group.addTask {
                try await Self.play(streamer.stream(request), makePlayer: makePlayer, text: text,
                                    started: started, log: log)
            }
            group.addTask {
                try await Task.sleep(for: .seconds(limit))
                throw AIVoiceError.timedOut
            }
            defer { group.cancelAll() }
            try await group.next()
        }
        runtime.touch()
    }

    /// The server, when it is ready for `model`. Otherwise asks for it and,
    /// only when it can start from the disk, waits a little; else throws
    /// "Preparing the AI voice", and the caller speaks in the Mac voice.
    func server(for model: AIVoiceModel) async throws -> URL {
        if let base = await runtime.readyServer(for: model) { return base }
        try runtime.start(model: model)
        guard runtime.isInstalled, runtime.modelDownloaded(model), coldStartWait > 0 else {
            throw AIVoiceError.notReady("Preparing the AI voice")
        }
        let deadline = Date().addingTimeInterval(coldStartWait)
        while Date() < deadline {
            try await Task.sleep(for: .milliseconds(250))
            if let base = await runtime.readyServer(for: model) { return base }
            if runtime.status().phase == .failed { break }
        }
        throw AIVoiceError.notReady("Preparing the AI voice (the server is still starting)")
    }

    /// Plays `chunks` as they arrive and returns when all of it was heard.
    /// Pieces are played in whole samples: an odd byte waits for the next.
    static func play(
        _ chunks: AsyncThrowingStream<Data, Error>, makePlayer: () throws -> PCMStreamPlaying, text: String,
        started: @Sendable (Double) async -> Void, log: @Sendable (String) -> Void, clock: () -> Date = Date.init
    ) async throws {
        let began = clock()
        let box = PlayerBox()
        var carry = Data()
        var bytes = 0
        do {
            try await withTaskCancellationHandler {
                for try await chunk in chunks {
                    carry.append(chunk)
                    let whole = carry.count - carry.count % AIVoiceAudio.bytesPerSample
                    guard whole > 0 else { continue }
                    let piece = carry.prefix(whole)
                    carry = Data(carry.dropFirst(whole))
                    if box.player == nil {
                        log(String(format: "AI voice: first audio after %.2f s.", clock().timeIntervalSince(began)))
                        await started(LocalSpeaker.estimatedSeconds(for: text))
                        try box.set(makePlayer())
                    }
                    try box.player?.enqueue(Data(piece))
                    bytes += piece.count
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
        log(String(format: "AI voice: %.1f s of audio, done after %.1f s.",
                   AIVoiceAudio.seconds(ofPCMBytes: bytes), clock().timeIntervalSince(began)))
    }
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

// MARK: - The real stream

/// `URLSession.bytes`, gathered into pieces of about a tenth of a second.
public struct URLSessionPCMStreamer: AIVoiceStreaming {
    /// 0.1 s of 24 kHz 16-bit mono.
    static let pieceBytes = 4_800

    public init() {}

    public func stream(_ request: URLRequest) -> AsyncThrowingStream<Data, Error> {
        AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    let (bytes, response) = try await LoopbackHTTP.session.bytes(for: request)
                    let code = (response as? HTTPURLResponse)?.statusCode ?? 0
                    if code != 200 {
                        var body = Data()
                        for try await byte in bytes {
                            body.append(byte)
                            if body.count > 2_000 { break }
                        }
                        throw AIVoiceError.server("HTTP \(code): \(String(decoding: body, as: UTF8.self))")
                    }
                    var piece = Data()
                    piece.reserveCapacity(Self.pieceBytes)
                    for try await byte in bytes {
                        piece.append(byte)
                        if piece.count >= Self.pieceBytes {
                            continuation.yield(piece)
                            piece = Data()
                            piece.reserveCapacity(Self.pieceBytes)
                        }
                    }
                    if !piece.isEmpty { continuation.yield(piece) }
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: error)
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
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
