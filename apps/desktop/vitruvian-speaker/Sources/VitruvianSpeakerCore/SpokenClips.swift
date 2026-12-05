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

// What the AI voice actually said, kept for a while: for each announcement
// on this Mac, the audio as the server sent it, the audio the player
// rendered, and what happened (`clip.json`), so an announcement that
// sounded wrong can be looked at afterwards instead of guessed about.
// Only the newest `SpokenClipStore.keep` are kept; one flagged with
// "That one sounded wrong" moves to `flagged/` and stays until removed by
// hand. Recording never stops or delays speech: a failure to write is
// logged and the announcement goes on.

/// Who an announcement is for, read when a clip is recorded. Set by the
/// announcer around the speech, so the speaking code needs no new argument.
public enum SpokenClipContext {
    @TaskLocal public static var source: String?
}

/// Told by a player how playback is going: each buffer as it is heard, and
/// the audio it rendered (16-bit little-endian PCM at the voice's rate).
public protocol PlaybackObserving: AnyObject, Sendable {
    func bufferPlayed(frames: Int)
    func rendered(_ pcm: Data)
}

/// One announcement's record, as `clip.json`.
public struct SpokenClipRecord: Codable, Equatable, Sendable {
    /// A point of the playback timeline: `at` seconds after the speech
    /// began, `audio` seconds of it had been heard.
    public struct TimelinePoint: Codable, Equatable, Sendable {
        public var at: Double
        public var audio: Double
        public init(at: Double, audio: Double) {
            self.at = at
            self.audio = audio
        }
    }

    public enum Outcome: String, Codable, Sendable {
        case finished
        case timedOut = "timed_out"
        case interrupted
        case failed
        case cancelled
    }

    public var id: String
    /// Exactly what was sent to the voice.
    public var text: String
    public var voiceID: String
    public var voiceName: String
    public var model: String?
    /// The agent or app it was for ("Claude Code", "Courier", ...).
    public var source: String?
    public var started: Date
    /// Seconds from the request to the first audio, and how many seconds of
    /// audio a second the server was making then.
    public var firstAudioSeconds: Double?
    public var serverRate: Double?
    /// Seconds of audio the server sent, and the player rendered.
    public var receivedSeconds: Double
    public var renderedSeconds: Double
    /// Seconds from the start until playback finished or stopped.
    public var doneAfterSeconds: Double
    public var pauses: Int
    public var outcome: Outcome
    public var message: String?
    public var timeline: [TimelinePoint]
    public var flaggedAt: Date?

    enum CodingKeys: String, CodingKey {
        case id, text, model, source, started, pauses, outcome, message, timeline
        case voiceID = "voice_id"
        case voiceName = "voice_name"
        case firstAudioSeconds = "first_audio_seconds"
        case serverRate = "server_rate"
        case receivedSeconds = "received_seconds"
        case renderedSeconds = "rendered_seconds"
        case doneAfterSeconds = "done_after_seconds"
        case flaggedAt = "flagged_at"
    }
}

/// The clips folder, `<data>/spoken-clips`.
public struct SpokenClipStore: Sendable {
    public static let folderName = "spoken-clips"
    public static let flaggedFolderName = "flagged"
    public static let recordFileName = "clip.json"
    public static let receivedFileName = "received.wav"
    public static let renderedFileName = "output.wav"
    /// How many unflagged clips are kept.
    public static let keep = 20
    /// The most audio kept of one announcement, each way: ten minutes.
    public static let maxBytes = AIVoiceAudio.sampleRate * AIVoiceAudio.bytesPerSample * 600

    public let root: URL
    public let keep: Int
    let log: @Sendable (String) -> Void

    public init(root: URL, keep: Int = SpokenClipStore.keep,
                log: @escaping @Sendable (String) -> Void = { AIVoiceSpeaker.logger.notice("\($0, privacy: .public)") }) {
        self.root = root
        self.keep = keep
        self.log = log
    }

    public init(profile: VitruvianSpeakerProfile) {
        self.init(root: profile.dataFolderURL.appendingPathComponent(Self.folderName, isDirectory: true))
    }

    public var flaggedRoot: URL { root.appendingPathComponent(Self.flaggedFolderName, isDirectory: true) }
    var lockURL: URL { root.appendingPathComponent(".lock") }

    /// A recorder for one announcement, `started` now on `clock`.
    public func begin(text: String, voiceID: String, voiceName: String, model: String?, source: String?,
                      clock: AIVoiceClock = .system) -> SpokenClipRecorder {
        SpokenClipRecorder(store: self, id: Self.newID(at: clock.now()), text: text, voiceID: voiceID,
                           voiceName: voiceName, model: model, source: source, clock: clock)
    }

    /// Sorts by time: `20261205T064303.949Z-1a2b3c`.
    static func newID(at date: Date) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = TimeZone(identifier: "UTC")
        f.dateFormat = "yyyyMMdd'T'HHmmss.SSS'Z'"
        let suffix = String(UUID().uuidString.lowercased().replacingOccurrences(of: "-", with: "").prefix(6))
        return "\(f.string(from: date))-\(suffix)"
    }

    /// Writes one clip and trims the oldest unflagged ones past `keep`.
    func save(_ record: SpokenClipRecord, received: Data, rendered: Data) throws {
        try FileLock.withExclusiveLock(at: lockURL) {
            let folder = root.appendingPathComponent(record.id, isDirectory: true)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try Self.wav(received).write(to: folder.appendingPathComponent(Self.receivedFileName), options: .atomic)
            try Self.wav(rendered).write(to: folder.appendingPathComponent(Self.renderedFileName), options: .atomic)
            try Self.encode(record).write(to: folder.appendingPathComponent(Self.recordFileName), options: .atomic)
            try trimLocked()
        }
    }

    private func trimLocked() throws {
        let ids = unflaggedIDs()
        guard ids.count > keep else { return }
        for id in ids.prefix(ids.count - keep) {
            try FileManager.default.removeItem(at: root.appendingPathComponent(id, isDirectory: true))
        }
    }

    /// Whether a clip is kept that is not flagged yet: one "That one
    /// sounded wrong" can flag.
    public var hasClips: Bool { !unflaggedIDs().isEmpty }

    /// The unflagged clips' ids, oldest first.
    func unflaggedIDs() -> [String] { Self.clipIDs(in: root) }

    /// The flagged clips' ids, oldest first.
    func flaggedIDs() -> [String] { Self.clipIDs(in: flaggedRoot) }

    private static func clipIDs(in folder: URL) -> [String] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.filter { name in
            name != flaggedFolderName && !name.hasPrefix(".")
                && FileManager.default.fileExists(atPath: folder.appendingPathComponent(name).appendingPathComponent(recordFileName).path)
        }.sorted()
    }

    /// The unflagged clips, oldest first.
    public func list() -> [SpokenClipRecord] {
        unflaggedIDs().compactMap { record(at: root.appendingPathComponent($0, isDirectory: true)) }
    }

    /// The flagged clips, oldest first.
    public func flagged() -> [SpokenClipRecord] {
        flaggedIDs().compactMap { record(at: flaggedRoot.appendingPathComponent($0, isDirectory: true)) }
    }

    private func record(at folder: URL) -> SpokenClipRecord? {
        guard let data = try? Data(contentsOf: folder.appendingPathComponent(Self.recordFileName)) else { return nil }
        return try? Self.decoder.decode(SpokenClipRecord.self, from: data)
    }

    /// What flagging did.
    public enum FlagResult: Equatable, Sendable {
        /// The newest clip, now in `folder`.
        case flagged(SpokenClipRecord, folder: URL)
        /// The newest clip was flagged already.
        case alreadyFlagged(SpokenClipRecord, folder: URL)
        /// No clip has been recorded yet.
        case nothing
    }

    /// "That one sounded wrong": the newest clip, marked with `now` and
    /// moved to `flagged/`, where it is never trimmed. Pressed twice, it
    /// does not flag the one before.
    public func flagNewest(now: Date = Date()) throws -> FlagResult {
        try FileLock.withExclusiveLock(at: lockURL) {
            let newest = unflaggedIDs().last
            if let done = flaggedIDs().last, newest.map({ done > $0 }) ?? true,
               let record = record(at: flaggedRoot.appendingPathComponent(done, isDirectory: true)) {
                return .alreadyFlagged(record, folder: flaggedRoot.appendingPathComponent(done, isDirectory: true))
            }
            guard let id = newest else { return .nothing }
            let from = root.appendingPathComponent(id, isDirectory: true)
            guard var record = record(at: from) else { return .nothing }
            record.flaggedAt = now
            try Self.encode(record).write(to: from.appendingPathComponent(Self.recordFileName), options: .atomic)
            try FileManager.default.createDirectory(at: flaggedRoot, withIntermediateDirectories: true)
            let to = flaggedRoot.appendingPathComponent(id, isDirectory: true)
            try FileManager.default.moveItem(at: from, to: to)
            return .flagged(record, folder: to)
        }
    }

    /// The person-facing line for `result`.
    public static func message(for result: FlagResult) -> String {
        switch result {
        case .flagged(let record, let folder):
            return "Flagged the last AI-voice announcement (\(record.source ?? "unknown source"), \(record.started.formatted(date: .omitted, time: .shortened))). Saved in \(folder.path)."
        case .alreadyFlagged(_, let folder):
            return "The last AI-voice announcement is already flagged. It is in \(folder.path)."
        case .nothing:
            return "No AI-voice announcement has been recorded yet."
        }
    }

    static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        e.dateEncodingStrategy = .iso8601
        return e
    }()
    static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }()

    static func encode(_ record: SpokenClipRecord) throws -> Data { try encoder.encode(record) }

    /// `pcm` (16-bit mono at the voice's rate) as a WAV file.
    static func wav(_ pcm: Data) -> Data {
        GeminiSpeaker.wavHeader(pcmBytes: pcm.count, sampleRate: AIVoiceAudio.sampleRate) + pcm
    }
}

/// Collects one announcement while it plays; `finish` writes it once.
public final class SpokenClipRecorder: PlaybackObserving, @unchecked Sendable {
    private let lock = NSLock()
    private let store: SpokenClipStore
    private let clock: AIVoiceClock
    private var record: SpokenClipRecord
    private var received = Data()
    private var rendered = Data()
    private var playedFrames = 0
    private var saved = false

    init(store: SpokenClipStore, id: String, text: String, voiceID: String, voiceName: String,
         model: String?, source: String?, clock: AIVoiceClock) {
        self.store = store
        self.clock = clock
        record = SpokenClipRecord(
            id: id, text: text, voiceID: voiceID, voiceName: voiceName, model: model, source: source,
            started: clock.now(), firstAudioSeconds: nil, serverRate: nil, receivedSeconds: 0,
            renderedSeconds: 0, doneAfterSeconds: 0, pauses: 0, outcome: .finished, message: nil,
            timeline: [], flaggedAt: nil)
    }

    public var id: String { lock.withLock { record.id } }

    /// Audio as it came from the server.
    public func received(_ chunk: Data) {
        lock.withLock {
            guard received.count < SpokenClipStore.maxBytes else { return }
            received.append(chunk.prefix(SpokenClipStore.maxBytes - received.count))
        }
    }

    public func firstAudio(after seconds: Double, serverRate: Double?) {
        lock.withLock {
            record.firstAudioSeconds = seconds
            record.serverRate = serverRate
        }
    }

    public func paused() { lock.withLock { record.pauses += 1 } }

    public func bufferPlayed(frames: Int) {
        let at = clock.now()
        lock.withLock {
            playedFrames += frames
            record.timeline.append(.init(
                at: at.timeIntervalSince(record.started),
                audio: Double(playedFrames) / Double(AIVoiceAudio.sampleRate)))
        }
    }

    public func rendered(_ pcm: Data) {
        lock.withLock {
            guard rendered.count < SpokenClipStore.maxBytes else { return }
            rendered.append(pcm.prefix(SpokenClipStore.maxBytes - rendered.count))
        }
    }

    /// Writes the clip, once; a failure is logged, never thrown, so the
    /// announcement is not affected.
    public func finish(_ outcome: SpokenClipRecord.Outcome, message: String? = nil) {
        let now = clock.now()
        let snapshot: (SpokenClipRecord, Data, Data)? = lock.withLock {
            guard !saved else { return nil }
            saved = true
            record.outcome = outcome
            record.message = message
            record.doneAfterSeconds = now.timeIntervalSince(record.started)
            record.receivedSeconds = AIVoiceAudio.seconds(ofPCMBytes: received.count)
            record.renderedSeconds = AIVoiceAudio.seconds(ofPCMBytes: rendered.count)
            return (record, received, rendered)
        }
        guard let (record, received, rendered) = snapshot else { return }
        do {
            try store.save(record, received: received, rendered: rendered)
        } catch {
            store.log("AI voice: could not keep the spoken clip (\(error.localizedDescription)); the announcement is unaffected.")
        }
    }
}
