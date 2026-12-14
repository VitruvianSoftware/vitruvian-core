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

/// What a recording meeting needs to know, fixed when it starts.
public struct MeetingLiveConfig: Sendable {
    public var meetingID: String
    public var startedAt: Date
    public var modelPath: String
    public var vadModelPath: String?
    public var language: String?
    public var removeFillerWords: Bool
    public var suppressEcho: Bool
    /// WAV files for the two tracks; nil records no audio for that track.
    public var micAudioURL: URL?
    public var systemAudioURL: URL?

    public init(meetingID: String, startedAt: Date, modelPath: String, vadModelPath: String?, language: String?,
                removeFillerWords: Bool, suppressEcho: Bool, micAudioURL: URL?, systemAudioURL: URL?) {
        self.meetingID = meetingID
        self.startedAt = startedAt
        self.modelPath = modelPath
        self.vadModelPath = vadModelPath
        self.language = language
        self.removeFillerWords = removeFillerWords
        self.suppressEcho = suppressEcho
        self.micAudioURL = micAudioURL
        self.systemAudioURL = systemAudioURL
    }
}

/// How a finished recording went.
public struct MeetingLiveSummary: Equatable, Sendable {
    public var segments: Int
    public var echoes: Int
    public var heardSystemAudio: Bool
    public var micSamples: Int64
    public var systemSamples: Int64
    public var failures: Int
}

/// One meeting while it records: both tracks to WAV and to the pause segmenter, each piece
/// transcribed in order by the meeting's own worker, each segment stored as it arrives.
///
/// Audio arrives on the capture threads; transcription, echo checks and storage happen on one
/// serial queue; `onUpdate` is called there and the caller hops to its own thread.
public final class MeetingLiveSession: @unchecked Sendable {
    public let config: MeetingLiveConfig
    private let store: MeetingStoring
    private let engine: TranscriptionEngine
    private let microphone: AudioCapturing
    private let system: SystemAudioCapturing?
    private let clock: @Sendable () -> Date
    private let onUpdate: @Sendable (MeetingLiveEvent) -> Void

    private let queue = DispatchQueue(label: "dev.vitruvian.scribe.meeting.transcribe", qos: .userInitiated)
    private let micTrack: Track
    private let systemTrack: Track
    private let pendingLock = NSLock()
    private var pendingCount = 0
    /// Call-audio segments stored so far (under `pendingLock`).
    private var systemSegments = 0

    /// Speakers named during the call: the diarizer runs on its own worker and queue, so
    /// transcription never waits for it. Everything below is under `speakerLock`.
    private let speakerQueue = DispatchQueue(label: "dev.vitruvian.scribe.meeting.speakers", qos: .utility)
    private let speakerLock = NSLock()
    private var speakerModelPath: String?
    private var speakerEngine: TranscriptionEngine?
    private var speakerBusy = false
    private var speakersStopped = false
    private var lastSpeakerRun: Date?
    private var segmentsAtLastSpeakerRun = 0
    // Only on `speakerQueue`.
    private var speakerTracker = LiveSpeakerTracker()
    private var labeledWholeCall = false
    private var speakerFailures = 0

    /// How much of the end of the call each live speaker pass looks at.
    public static let speakerWindow: TimeInterval = 240
    /// How often a live speaker pass may run, while new call speech keeps arriving.
    public static let speakerInterval: TimeInterval = 20
    /// Call audio needed before the first pass.
    public static let speakerMinimumAudio: TimeInterval = 10

    // Only on `queue`.
    private var recentMic: [MeetingSegment] = []
    private var recentSystem: [MeetingSegment] = []
    private var stored = 0
    private var echoes = 0
    private var failures = 0
    private var consecutiveFailures = 0

    /// Keeps the timeline: a track's samples count from its first audio, placed on the
    /// meeting's clock, with gaps (a device change, a stall) padded with silence.
    private final class Track: @unchecked Sendable {
        let kind: MeetingTrack
        let lock = NSLock()
        var writer: WAVTrackWriter?
        var segmenter = UtteranceSegmenter()
        var origin: Date?
        var originMs: Int64 = 0
        var samples: Int64 = 0
        var open = true

        init(kind: MeetingTrack, writer: WAVTrackWriter?) {
            self.kind = kind
            self.writer = writer
        }
    }

    public init(config: MeetingLiveConfig, store: MeetingStoring, engine: TranscriptionEngine,
                microphone: AudioCapturing, system: SystemAudioCapturing?,
                clock: @escaping @Sendable () -> Date = { Date() },
                onUpdate: @escaping @Sendable (MeetingLiveEvent) -> Void) throws {
        self.config = config
        self.store = store
        self.engine = engine
        self.microphone = microphone
        self.system = system
        self.clock = clock
        self.onUpdate = onUpdate
        micTrack = Track(kind: .microphone, writer: try config.micAudioURL.map { try WAVTrackWriter(url: $0) })
        systemTrack = Track(kind: .system, writer: try config.systemAudioURL.map { try WAVTrackWriter(url: $0) })
    }

    /// Pieces waiting for the speech model.
    public var backlog: Int { pendingLock.withLock { pendingCount } }

    public var heardSystemAudio: Bool { system?.heardSound ?? false }

    /// Starts both tracks. Answers the microphone's name and whether call audio is being
    /// recorded (a refused tap still leaves the microphone running).
    public func start(microphoneUID: String?) throws -> (microphone: String, systemAudio: Bool, systemError: String?) {
        let micName = try microphone.startCapture(deviceUID: microphoneUID) { [weak self] chunk in
            guard let self else { return }
            self.receive(chunk, on: self.micTrack)
        }
        var systemRunning = false
        var systemError: String?
        if let system {
            do {
                try system.start { [weak self] chunk in
                    guard let self else { return }
                    self.receive(chunk, on: self.systemTrack)
                }
                systemRunning = true
            } catch {
                systemError = error.localizedDescription
                systemTrack.lock.withLock { systemTrack.open = false }
            }
        } else {
            systemTrack.lock.withLock { systemTrack.open = false }
        }
        return (micName, systemRunning, systemError)
    }

    /// Names the call's voices while it records, with the diarizer's own worker.
    public func enableLiveSpeakers(modelPath: String, engine: TranscriptionEngine) {
        speakerLock.withLock {
            speakerModelPath = modelPath
            speakerEngine = engine
        }
    }

    public var liveSpeakersEnabled: Bool { speakerLock.withLock { speakerEngine != nil } }

    /// Runs a speaker pass over the last few minutes of call audio, when live speakers are on,
    /// none is running, the last ran `speakerInterval` ago and new call speech has been
    /// transcribed since. Answers whether it started one.
    @discardableResult
    public func refreshSpeakers() -> Bool {
        guard let url = config.systemAudioURL else { return false }
        let (samples, originMs, open) = systemTrack.lock.withLock {
            (systemTrack.samples, systemTrack.originMs, systemTrack.open)
        }
        let segmentCount = pendingLock.withLock { systemSegments }
        let now = clock()
        let enoughAudio = Double(samples) >= Self.speakerMinimumAudio * Double(MeetingUtterance.sampleRate)
        let job: (modelPath: String, engine: TranscriptionEngine)? = speakerLock.withLock {
            guard open, enoughAudio, !speakersStopped, !speakerBusy, let path = speakerModelPath,
                  let engine = speakerEngine, segmentCount > segmentsAtLastSpeakerRun else { return nil }
            if let last = lastSpeakerRun, now.timeIntervalSince(last) < Self.speakerInterval { return nil }
            speakerBusy = true
            lastSpeakerRun = now
            segmentsAtLastSpeakerRun = segmentCount
            return (path, engine)
        }
        guard let job else { return false }
        speakerQueue.async { [self] in
            defer { speakerLock.withLock { speakerBusy = false } }
            labelSpeakers(audio: url, samples: samples, originMs: originMs, modelPath: job.modelPath, engine: job.engine)
        }
        return true
    }

    /// Stops both tracks, transcribes what is left, closes the WAVs and calls `completion`
    /// on the transcription queue once every piece is stored and no speaker pass is running.
    public func stop(completion: @escaping @Sendable (MeetingLiveSummary) -> Void) {
        speakerLock.withLock { speakersStopped = true }
        _ = microphone.stopCapture()
        system?.stop()
        var tails: [(MeetingUtterance, Int64, MeetingTrack)] = []
        var micSamples: Int64 = 0
        var systemSamples: Int64 = 0
        for track in [micTrack, systemTrack] {
            let (tail, originMs, count): (MeetingUtterance?, Int64, Int64) = track.lock.withLock {
                track.open = false
                let last = track.segmenter.flush()
                _ = try? track.writer?.finish()
                track.writer = nil
                return (last, track.originMs, track.samples)
            }
            if let tail { tails.append((tail, originMs, track.kind)) }
            if track.kind == .microphone { micSamples = count } else { systemSamples = count }
        }
        for (utterance, originMs, kind) in tails {
            enqueue(utterance, originMs: originMs, kind: kind)
        }
        let heard = heardSystemAudio
        let micCount = micSamples
        let systemCount = systemSamples
        queue.async { [self] in
            // A pass still running must not write speakers over what processing writes next.
            speakerQueue.sync {}
            completion(MeetingLiveSummary(segments: stored, echoes: echoes, heardSystemAudio: heard,
                                          micSamples: micCount, systemSamples: systemCount,
                                          failures: failures))
        }
    }

    // MARK: Audio threads

    private func receive(_ chunk: [Float], on track: Track) {
        guard !chunk.isEmpty else { return }
        let now = clock()
        let startedAt = config.startedAt
        let (pieces, originMs): ([MeetingUtterance], Int64) = track.lock.withLock {
            guard track.open else { return ([], 0) }
            let chunkSeconds = Double(chunk.count) / Double(MeetingUtterance.sampleRate)
            if track.origin == nil {
                let origin = now.addingTimeInterval(-chunkSeconds)
                track.origin = origin
                track.originMs = max(0, Int64((origin.timeIntervalSince(startedAt) * 1_000).rounded()))
            }
            var out: [MeetingUtterance] = []
            if let origin = track.origin {
                let expected = Double(track.samples) / Double(MeetingUtterance.sampleRate) + chunkSeconds
                let gap = now.timeIntervalSince(origin) - expected
                if gap > 1.0 {
                    let silence = [Float](repeating: 0, count: Int(gap * Double(MeetingUtterance.sampleRate)))
                    track.writer?.append(silence)
                    track.samples += Int64(silence.count)
                    out += track.segmenter.append(silence)
                }
            }
            track.writer?.append(chunk)
            track.samples += Int64(chunk.count)
            out += track.segmenter.append(chunk)
            return (out, track.originMs)
        }
        for piece in pieces {
            enqueue(piece, originMs: originMs, kind: track.kind)
        }
    }

    // MARK: Transcription queue

    private func enqueue(_ piece: MeetingUtterance, originMs: Int64, kind: MeetingTrack) {
        pendingLock.withLock { pendingCount += 1 }
        queue.async { [self] in
            defer { pendingLock.withLock { pendingCount = max(0, pendingCount - 1) } }
            transcribe(piece, originMs: originMs, kind: kind)
        }
    }

    private func transcribe(_ piece: MeetingUtterance, originMs: Int64, kind: MeetingTrack) {
        let raw: String
        do {
            raw = try engine.transcribeBatch(modelPath: config.modelPath, pcm: piece.samples,
                                             language: config.language, useVad: config.vadModelPath != nil,
                                             vadModelPath: config.vadModelPath)
            consecutiveFailures = 0
        } catch {
            failures += 1
            consecutiveFailures += 1
            if consecutiveFailures == 3 {
                onUpdate(.problem("Live transcription is failing: \(error.localizedDescription)"))
            }
            return
        }
        let text = TextPostProcessor.clean(raw, removeFillerWords: config.removeFillerWords)
        guard !text.isEmpty else { return }

        var segment = NewMeetingSegment(track: kind, startMs: originMs + piece.startMs,
                                        endMs: originMs + piece.endMs, text: text)
        if config.suppressEcho, kind == .microphone {
            segment.isEcho = EchoFilter.isEcho(Self.span(segment), heard: recentSystem.map { Self.span($0) })
        }
        guard let saved = try? store.appendSegment(meetingID: config.meetingID, segment) else { return }
        stored += 1
        if kind == .system { pendingLock.withLock { systemSegments += 1 } }
        if saved.isEcho { echoes += 1 }

        var hidden: [MeetingSegment] = []
        if config.suppressEcho, kind == .system {
            // A microphone piece transcribed before this one may repeat it.
            let heard = (recentSystem + [saved]).map { Self.span($0) }
            for (index, mic) in recentMic.enumerated() where !mic.isEcho && EchoFilter.isEcho(Self.span(mic), heard: heard) {
                recentMic[index].isEcho = true
                hidden.append(recentMic[index])
            }
            if !hidden.isEmpty {
                try? store.updateSegments(hidden)
                echoes += hidden.count
            }
        }

        if kind == .microphone {
            recentMic.append(saved)
        } else {
            recentSystem.append(saved)
        }
        let horizon = saved.endMs - 180_000
        recentMic.removeAll { $0.endMs < horizon }
        recentSystem.removeAll { $0.endMs < horizon }
        onUpdate(.segment(saved, hidden: hidden.map(\.id)))
    }

    // MARK: Speaker queue

    private func labelSpeakers(audio url: URL, samples: Int64, originMs: Int64, modelPath: String,
                               engine: TranscriptionEngine) {
        let rate = Int64(MeetingUtterance.sampleRate)
        let start = max(0, samples - Int64(Self.speakerWindow) * rate)
        let window = FileManager.default.temporaryDirectory
            .appendingPathComponent("scribe-live-speakers-\(UUID().uuidString).wav")
        defer { try? FileManager.default.removeItem(at: window) }
        let turns: [WorkerSpeakerSegment]
        do {
            let writer = try WAVTrackWriter(url: window)
            writer.append(try WAVTrackWriter.readSamples(from: url, start: start, count: samples - start))
            try writer.finish()
            turns = try engine.diarize(modelPath: modelPath, audioPath: window.path)
            speakerFailures = 0
        } catch {
            speakerFailures += 1
            if speakerFailures == 3 {
                onUpdate(.problem("Naming speakers during the call is failing: \(error.localizedDescription)"))
            }
            return
        }
        let windowStartMs = originMs + start * 1_000 / rate
        let windowEndMs = originMs + samples * 1_000 / rate
        speakerTracker.merge(windowTurns: turns, windowStartMs: windowStartMs, windowEndMs: windowEndMs)
        // One voice keeps the track's own name ("Them"), as after the call.
        guard speakerTracker.speakerCount >= 2, !speakerLock.withLock({ speakersStopped }),
              let all = try? store.segments(meetingID: config.meetingID) else { return }
        // The first time a second voice turns up, the whole call so far is relabelled, so the
        // first voice's early lines get a number too; after that only the window's.
        let fromMs = labeledWholeCall ? windowStartMs - 1_000 : Int64.min
        labeledWholeCall = true
        let call = all.filter { $0.track == .system && $0.endMs > fromMs && $0.startMs < windowEndMs }
        let assignment = SpeakerAssigner.assign(call.map { (startMs: $0.startMs, endMs: $0.endMs) },
                                                turns: speakerTracker.turns)
        var changed: [MeetingSegment] = []
        for (segment, speaker) in zip(call, assignment) {
            guard let speaker else { continue }
            let key = MeetingSpeaker.remote(speaker)
            if segment.speaker != key {
                var relabelled = segment
                relabelled.speaker = key
                changed.append(relabelled)
            }
        }
        guard !changed.isEmpty, (try? store.updateSegments(changed)) != nil else { return }
        onUpdate(.speakers(changed))
    }

    private static func span(_ segment: NewMeetingSegment) -> EchoFilter.Span {
        EchoFilter.Span(startMs: segment.startMs, endMs: segment.endMs, text: segment.text)
    }

    private static func span(_ segment: MeetingSegment) -> EchoFilter.Span {
        EchoFilter.Span(startMs: segment.startMs, endMs: segment.endMs, text: segment.text)
    }
}

/// What a recording meeting reports as it goes.
public enum MeetingLiveEvent: Equatable, Sendable {
    /// A new segment, and the ids of earlier microphone segments it showed to be echoes.
    case segment(MeetingSegment, hidden: [Int64])
    /// Call segments a live speaker pass gave a speaker.
    case speakers([MeetingSegment])
    case problem(String)
}
