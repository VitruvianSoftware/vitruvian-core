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

import Darwin
import Foundation

// What the AI voice said, kept for a while so an announcement that sounded
// wrong can be looked at instead of guessed about. Every AI-voice attempt
// gets a numbered folder in `<data>/spoken-clips/` the moment it begins
// (`clip.json`, status "playing"); when it ends the folder is replaced, in
// one atomic swap, by the finished record and `received.wav`, the audio
// as it played: the server's audio, and, when the listen-back check
// (`AIVoiceListenBack`) had a part said in the Mac voice, that part in it;
// what each part's check heard is in the record. An attempt that fell back to the Mac voice
// keeps its record with no audio. Only the newest `keep` are kept; one
// flagged with "That one sounded wrong" moves to `flagged/` (the newest
// `keepFlagged` are kept). Order is a sequence number taken under the lock,
// never the clock. Folders are 0700 and files 0600; the setting
// `keep_spoken_clips` turns all of it off. Recording never stops or
// delays speech: a failure is logged and the announcement goes on.

/// What an announcement in progress tells the AI voice about itself. Set by
/// the announcer around the speech, so the speaking code needs no new
/// argument. Off by default: nothing is kept unless the announcer says so.
public enum SpokenClipContext {
    /// The agent or app it is for ("Claude Code", "Courier", ...).
    @TaskLocal public static var source: String?
    /// Whether to keep a clip (`keep_spoken_clips`).
    @TaskLocal public static var keep = false
    /// Where the clip kept for this announcement is reported back, so its
    /// history entry can name it (`AnnounceOutcome.clipID`).
    @TaskLocal public static var clip: SpokenClipBox?
}

/// The sequence number of the clip one announcement kept, once saved.
public final class SpokenClipBox: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Int?
    public init() {}
    public var id: Int? { lock.withLock { value } }
    func set(_ id: Int) { lock.withLock { value = id } }
}

/// Told by a player as each buffer is heard (its played-back callback, on
/// the player's own queue, never the audio render thread).
public protocol PlaybackObserving: AnyObject, Sendable {
    func bufferPlayed(frames: Int)
}

/// One attempt's record, as `clip.json`.
public struct SpokenClipRecord: Codable, Equatable, Sendable {
    /// A point of the playback timeline: `at` seconds after the attempt
    /// began, `audio` seconds of it had been heard.
    public struct TimelinePoint: Codable, Equatable, Sendable {
        public var at: Double
        public var audio: Double
        public init(at: Double, audio: Double) {
            self.at = at
            self.audio = audio
        }
    }

    public enum Status: String, Codable, Sendable {
        case playing
        case done
        /// Still "playing" past `SpokenClipStore.staleAfter`: the program
        /// stopped, or its last save failed. Trimmed and flagged like a done one.
        case abandoned
    }

    public enum Outcome: String, Codable, Sendable {
        case finished
        case timedOut = "timed_out"
        case interrupted
        case cancelled
        /// Nothing was heard in the AI voice: the Mac voice said it.
        case fellBack = "fell_back"
        /// More audio came than the text's length limit
        /// (`AIVoiceSpeed.allowance`): it was cut there and the rest dropped.
        case ranOn = "ran_on"
    }

    /// The folder's name: `sequence`, zero-padded.
    public var id: String
    /// Taken under the lock; orders the clips whatever the clock says.
    public var sequence: Int
    public var status: Status
    /// Exactly what was sent to the voice.
    public var text: String
    public var voiceID: String
    public var voiceName: String?
    public var model: String?
    public var source: String?
    public var started: Date
    /// Seconds from the request to the first audio, and how many seconds of
    /// audio a second the server was making then.
    public var firstAudioSeconds: Double?
    public var serverRate: Double?
    /// Seconds of audio the server sent, and how much of it `received.wav`
    /// keeps (less only when it ran past `SpokenClipStore.maxBytes`).
    public var receivedSeconds: Double
    public var keptSeconds: Double
    public var truncated: Bool
    /// Seconds from the start until it finished or stopped.
    public var doneAfterSeconds: Double?
    public var pauses: Int
    public var outcome: Outcome?
    public var message: String?
    public var timeline: [TimelinePoint]
    public var flaggedAt: Date?
    /// Flagged while still playing: applied when it is saved.
    public var flagPendingAt: Date?
    /// What the listen-back check found, part by part; nil when it did not
    /// run (not loaded, or a clip from before it).
    public var listenBack: [ListenBackPart]?

    /// One part's listen-back check: each attempt's score, and what played.
    public struct ListenBackPart: Codable, Equatable, Sendable {
        public enum Outcome: String, Codable, Sendable {
            /// The first attempt passed and played.
            case passed
            /// The first failed; the second passed and played.
            case retried
            /// Both failed; the Mac voice said the part.
            case macVoice = "mac_voice"
            /// The check could not run; the part played as made.
            case unchecked
            /// The part was not made and checked by its deadline (the first
            /// part's wait, or before the audio before it ran out): it
            /// played unchecked, as it arrived or as made, so nothing waited.
            case notInTime = "not_in_time"
            /// Both failed and the Mac voice could not say it in time: the
            /// attempt closer to the words played, whole. Speaker 1.55 and
            /// before; kept so their clips still read.
            case closestAttempt = "closest_attempt"
            /// Both failed and the Mac voice could not say it: the take that
            /// said more of it right played only up to where its words
            /// stopped matching (`playedAttempt`, `cutAtSeconds`).
            case cutAttempt = "cut_attempt"
            /// Both failed, the Mac voice could not say it, and neither take
            /// said half of it right: nothing played in its place.
            case skipped
        }

        public struct Attempt: Codable, Equatable, Sendable {
            /// The audio's length, and whether more came past its allowance.
            public var seconds: Double
            public var ranOn: Bool
            /// The score (`AIVoiceListenBack.Score`); nil when the check could not run.
            public var errorRate: Double?
            public var longestMiss: Int?
            public var unexplainedSeconds: Double?
            /// What the check heard, as compared.
            public var heard: String?
            /// Why it failed; nil when it passed.
            public var failure: String?
            /// How long the check took.
            public var checkSeconds: Double?
            /// Why the check could not run.
            public var error: String?

            public init(seconds: Double, ranOn: Bool, errorRate: Double?, longestMiss: Int?,
                        unexplainedSeconds: Double?, heard: String?, failure: String?, checkSeconds: Double?,
                        error: String?) {
                self.seconds = seconds
                self.ranOn = ranOn
                self.errorRate = errorRate
                self.longestMiss = longestMiss
                self.unexplainedSeconds = unexplainedSeconds
                self.heard = heard
                self.failure = failure
                self.checkSeconds = checkSeconds
                self.error = error
            }

            enum CodingKeys: String, CodingKey {
                case seconds, heard, failure, error
                case ranOn = "ran_on"
                case errorRate = "error_rate"
                case longestMiss = "longest_miss"
                case unexplainedSeconds = "unexplained_seconds"
                case checkSeconds = "check_seconds"
            }
        }

        /// Counted from 1.
        public var part: Int
        public var text: String
        public var attempts: [Attempt]
        public var outcome: Outcome
        /// Why the Mac voice could not say it, when it was asked to.
        public var macVoiceError: String?
        /// The take that played cut (counted from 1), and how much of it.
        public var playedAttempt: Int?
        public var cutAtSeconds: Double?

        public init(part: Int, text: String, attempts: [Attempt], outcome: Outcome, macVoiceError: String? = nil,
                    playedAttempt: Int? = nil, cutAtSeconds: Double? = nil) {
            self.part = part
            self.text = text
            self.attempts = attempts
            self.outcome = outcome
            self.macVoiceError = macVoiceError
            self.playedAttempt = playedAttempt
            self.cutAtSeconds = cutAtSeconds
        }

        enum CodingKeys: String, CodingKey {
            case part, text, attempts, outcome
            case macVoiceError = "mac_voice_error"
            case playedAttempt = "played_attempt"
            case cutAtSeconds = "cut_at_seconds"
        }
    }

    enum CodingKeys: String, CodingKey {
        case id, sequence, status, text, model, source, started, truncated, pauses, outcome, message, timeline
        case voiceID = "voice_id"
        case voiceName = "voice_name"
        case firstAudioSeconds = "first_audio_seconds"
        case serverRate = "server_rate"
        case receivedSeconds = "received_seconds"
        case keptSeconds = "kept_seconds"
        case doneAfterSeconds = "done_after_seconds"
        case flaggedAt = "flagged_at"
        case flagPendingAt = "flag_pending_at"
        case listenBack = "listen_back"
    }
}

/// The clips folder, `<data>/spoken-clips`.
public struct SpokenClipStore: Sendable {
    public static let folderName = "spoken-clips"
    public static let flaggedFolderName = "flagged"
    public static let recordFileName = "clip.json"
    public static let receivedFileName = "received.wav"
    /// How many unflagged clips are kept.
    public static let keep = 20
    /// How many flagged clips are kept.
    public static let keepFlagged = 100
    /// The most audio kept of one announcement: ten minutes.
    public static let maxBytes = AIVoiceAudio.sampleRate * AIVoiceAudio.bytesPerSample * 600
    /// A half-written folder this old is swept away.
    public static let staleAfter: TimeInterval = 60 * 60
    static let tempPrefix = ".tmp-"
    static let sequenceFileName = ".sequence"
    /// Written when an attempt's record could not be started: the highest
    /// sequence number then, so a flag after it flags nothing rather than
    /// the clip before.
    static let unkeptFileName = ".last-unkept"
    static let abandonedMessage = "abandoned: it never finished (the program stopped, or its last save failed)"
    static let folderMode = 0o700
    static let fileMode = 0o600

    public let root: URL
    /// The broadcast history, read when flagging: an announcement heard on
    /// this Mac after the newest clip ended was not kept (`flagNewest`).
    public let historyURL: URL?
    public let keep: Int
    public let keepFlagged: Int
    public let maxBytes: Int
    let log: @Sendable (String) -> Void
    /// Called before each file is written, with its name: a test makes a
    /// write fail part-way with it.
    let beforeWrite: (@Sendable (String) throws -> Void)?

    public init(root: URL, historyURL: URL? = nil, keep: Int = SpokenClipStore.keep,
                keepFlagged: Int = SpokenClipStore.keepFlagged,
                maxBytes: Int = SpokenClipStore.maxBytes,
                log: @escaping @Sendable (String) -> Void = { AIVoiceSpeaker.logger.notice("\($0, privacy: .public)") },
                beforeWrite: (@Sendable (String) throws -> Void)? = nil) {
        self.root = root
        self.historyURL = historyURL
        self.keep = keep
        self.keepFlagged = keepFlagged
        self.maxBytes = maxBytes
        self.log = log
        self.beforeWrite = beforeWrite
    }

    /// `profile`'s, in its data folder, checked against its history.
    public init(profile: VitruvianSpeakerProfile) {
        self.init(root: profile.dataFolderURL.appendingPathComponent(Self.folderName, isDirectory: true),
                  historyURL: profile.historyURL)
    }

    public var flaggedRoot: URL { root.appendingPathComponent(Self.flaggedFolderName, isDirectory: true) }
    var lockURL: URL { root.appendingPathComponent(".lock") }

    /// A recorder for one attempt. Its record is written at once, status
    /// "playing", so it is the newest clip from now on; a failure to write
    /// is logged and the recorder tries again when it finishes.
    public func begin(text: String, voiceID: String, source: String?,
                      clock: AIVoiceClock = .system) -> SpokenClipRecorder {
        let recorder = SpokenClipRecorder(store: self, text: text, voiceID: voiceID, source: source, clock: clock)
        recorder.start()
        return recorder
    }

    // MARK: Writing (all under the lock)

    private func locked<T>(_ body: () throws -> T) throws -> T {
        try FileLock.withExclusiveLock(at: lockURL, directoryPermissions: Self.folderMode) {
            try? FileManager.default.setAttributes([.posixPermissions: Self.folderMode], ofItemAtPath: root.path)
            return try body()
        }
    }

    /// The next sequence number: past every one stored or in use.
    private func nextSequence() throws -> Int {
        let file = root.appendingPathComponent(Self.sequenceFileName)
        let stored = (try? String(contentsOf: file, encoding: .utf8))
            .flatMap { Int($0.trimmingCharacters(in: .whitespacesAndNewlines)) } ?? 0
        let used = (Self.sequences(in: root) + Self.sequences(in: flaggedRoot)).max() ?? 0
        let next = max(stored, used) + 1
        try writeFile(Data("\(next)\n".utf8), to: file)
        return next
    }

    static func folderName(for sequence: Int) -> String { String(format: "%010d", sequence) }

    /// The numbered clips in `folder`, by sequence; nil for anything else.
    private static func sequences(in folder: URL) -> [Int] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.compactMap { $0.count == 10 && $0.allSatisfy(\.isASCIIDigit) ? Int($0) : nil }
    }

    /// The complete clips in `folder` (with a record), oldest first.
    private static func complete(in folder: URL) -> [Int] {
        sequences(in: folder).filter {
            FileManager.default.fileExists(atPath: folder.appendingPathComponent(folderName(for: $0))
                .appendingPathComponent(recordFileName).path)
        }.sorted()
    }

    /// Writes `data` to `url` as a new file (0600), replacing it in one rename.
    private func writeFile(_ data: Data, to url: URL) throws {
        try beforeWrite?(url.lastPathComponent)
        let temp = url.deletingLastPathComponent().appendingPathComponent(".\(url.lastPathComponent).\(UUID().uuidString)")
        guard FileManager.default.createFile(atPath: temp.path, contents: data,
                                             attributes: [.posixPermissions: Self.fileMode]) else {
            throw CocoaError(.fileWriteUnknown, userInfo: [NSFilePathErrorKey: url.path])
        }
        guard rename(temp.path, url.path) == 0 else {
            let error = POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
            try? FileManager.default.removeItem(at: temp)
            throw error
        }
    }

    /// A folder of `files` made whole beside `final`, then put in its place
    /// in one step: renamed in when new, swapped in when one is there. A
    /// failure part-way leaves a `.tmp-` folder, which `sweep` removes.
    private func install(_ files: [(String, Data)], at final: URL) throws {
        let temp = root.appendingPathComponent("\(Self.tempPrefix)\(final.lastPathComponent)-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: temp, withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: Self.folderMode])
        for (name, data) in files {
            try beforeWrite?(name)
            guard FileManager.default.createFile(atPath: temp.appendingPathComponent(name).path, contents: data,
                                                 attributes: [.posixPermissions: Self.fileMode]) else {
                throw CocoaError(.fileWriteUnknown, userInfo: [NSFilePathErrorKey: temp.appendingPathComponent(name).path])
            }
        }
        if FileManager.default.fileExists(atPath: final.path) {
            guard renamex_np(temp.path, final.path, UInt32(RENAME_SWAP)) == 0 else {
                throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
            }
            try? FileManager.default.removeItem(at: temp)  // the old one, swapped out
        } else {
            guard rename(temp.path, final.path) == 0 else {
                throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
            }
        }
    }

    /// Writes the attempt's first record and returns it with its number.
    /// On a failure it leaves `.last-unkept`, so a flag does not fall on
    /// the clip before this one.
    func start(_ record: SpokenClipRecord) throws -> SpokenClipRecord {
        do {
            return try locked {
                var record = record
                record.sequence = try nextSequence()
                record.id = Self.folderName(for: record.sequence)
                try install([(Self.recordFileName, Self.encode(record))], at: root.appendingPathComponent(record.id))
                try tidyLocked()
                return record
            }
        } catch {
            noteUnkept()
            throw error
        }
    }

    /// The highest sequence number stored or in use.
    private func highestSequence() -> Int {
        let stored = (try? String(contentsOf: root.appendingPathComponent(Self.sequenceFileName), encoding: .utf8))
            .flatMap { Int($0.trimmingCharacters(in: .whitespacesAndNewlines)) } ?? 0
        return max(stored, (Self.sequences(in: root) + Self.sequences(in: flaggedRoot)).max() ?? 0)
    }

    private static let memoryLock = NSLock()
    nonisolated(unsafe) private static var unkeptInMemory: [String: Int] = [:]
    private var memoryKey: String { root.standardizedFileURL.path }

    /// What this process remembers of an attempt it could not keep here:
    /// the marker cannot be written when nothing can (a full disk).
    private func unkeptRemembered() -> Int? { Self.memoryLock.withLock { Self.unkeptInMemory[memoryKey] } }

    /// Records that an attempt could not be kept: in this process's memory
    /// always, and in `.last-unkept` when it can be written.
    private func noteUnkept() {
        let highWater = highestSequence()
        Self.memoryLock.withLock {
            Self.unkeptInMemory[memoryKey] = max(Self.unkeptInMemory[memoryKey] ?? 0, highWater)
        }
        let write = {
            let line = "\(highestSequence())\n\(ISO8601DateFormatter().string(from: Date()))\n"
            try writeFile(Data(line.utf8), to: root.appendingPathComponent(Self.unkeptFileName))
        }
        do { try locked(write) } catch { try? write() }
    }

    /// The sequence number `.last-unkept` holds; nil when there is none.
    private func unkeptHighWater() -> Int? {
        (try? String(contentsOf: root.appendingPathComponent(Self.unkeptFileName), encoding: .utf8))?
            .split(separator: "\n").first.flatMap { Int($0) }
    }

    /// Writes the finished record (and the audio, if any came). A flag set
    /// while it played is applied: the clip goes to `flagged/`. Returns the
    /// record as saved.
    @discardableResult
    func save(_ finished: SpokenClipRecord, received: Data) throws -> SpokenClipRecord {
        try locked {
            var record = finished
            if record.sequence == 0 {
                record.sequence = try nextSequence()
                record.id = Self.folderName(for: record.sequence)
            }
            let final = root.appendingPathComponent(record.id)
            if let pending = Self.read(at: final)?.flagPendingAt {
                record.flagPendingAt = nil
                record.flaggedAt = pending
            }
            var files = [(Self.recordFileName, try Self.encode(record))]
            if !received.isEmpty { files.append((Self.receivedFileName, Self.wav(received))) }
            try install(files, at: final)
            if record.flaggedAt != nil { try moveToFlaggedLocked(final) }
            try tidyLocked()
            return record
        }
    }

    private func moveToFlaggedLocked(_ folder: URL) throws {
        try FileManager.default.createDirectory(at: flaggedRoot, withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: Self.folderMode])
        try FileManager.default.moveItem(at: folder, to: flaggedRoot.appendingPathComponent(folder.lastPathComponent))
    }

    /// Keeps the newest `keep` (and `keepFlagged` flagged), and sweeps
    /// half-written folders older than `staleAfter`.
    private func tidyLocked() throws {
        try abandonStaleLocked()
        for (folder, limit) in [(root, keep), (flaggedRoot, keepFlagged)] {
            let clips = Self.complete(in: folder)
            for sequence in clips.dropLast(limit) {
                try FileManager.default.removeItem(at: folder.appendingPathComponent(Self.folderName(for: sequence)))
            }
            sweep(folder)
        }
    }

    private func sweep(_ folder: URL) {
        let fm = FileManager.default
        let complete = Set(Self.complete(in: folder).map(Self.folderName(for:)))
        let names = (try? fm.contentsOfDirectory(atPath: folder.path)) ?? []
        for name in names where name.hasPrefix(Self.tempPrefix) || Self.isTempFile(name)
            || (name.count == 10 && name.allSatisfy(\.isASCIIDigit) && !complete.contains(name)) {
            removeIfStale(folder.appendingPathComponent(name))
        }
        // A file write's leftover inside a clip's folder.
        for clip in complete {
            let inside = folder.appendingPathComponent(clip)
            for name in (try? fm.contentsOfDirectory(atPath: inside.path)) ?? [] where Self.isTempFile(name) {
                removeIfStale(inside.appendingPathComponent(name))
            }
        }
    }

    /// `writeFile`'s temporary name: `.<name>.<UUID>`.
    static func isTempFile(_ name: String) -> Bool {
        guard name.hasPrefix("."), name.count > 38 else { return false }
        let uuid = String(name.suffix(36))
        return name.dropLast(36).hasSuffix(".") && UUID(uuidString: uuid) != nil
    }

    private func isStale(_ url: URL) -> Bool {
        guard let changed = (try? FileManager.default.attributesOfItem(atPath: url.path))?[.modificationDate] as? Date
        else { return false }
        return changed < Date().addingTimeInterval(-Self.staleAfter)
    }

    private func removeIfStale(_ url: URL) {
        if isStale(url) { try? FileManager.default.removeItem(at: url) }
    }

    /// A clip "playing" for longer than `staleAfter` never finished: it is
    /// marked abandoned (with what audio it has) so it is trimmed like any
    /// other, and a flag waiting on it is applied.
    private func abandonStaleLocked() throws {
        for sequence in Self.complete(in: root) {
            let folder = root.appendingPathComponent(Self.folderName(for: sequence))
            guard var record = Self.read(at: folder), record.status == .playing,
                  isStale(folder.appendingPathComponent(Self.recordFileName)) else { continue }
            Self.abandon(&record)
            if let pending = record.flagPendingAt {
                record.flagPendingAt = nil
                record.flaggedAt = pending
            }
            try writeFile(Self.encode(record), to: folder.appendingPathComponent(Self.recordFileName))
            if record.flaggedAt != nil { try moveToFlaggedLocked(folder) }
        }
    }

    private static func abandon(_ record: inout SpokenClipRecord) {
        record.status = .abandoned
        record.message = record.message ?? abandonedMessage
    }

    // MARK: Reading

    /// Whether there is a clip "That one sounded wrong" could flag.
    public var hasClips: Bool { !Self.complete(in: root).isEmpty }

    /// The unflagged clips, oldest first.
    public func list() -> [SpokenClipRecord] {
        Self.complete(in: root).compactMap { Self.read(at: root.appendingPathComponent(Self.folderName(for: $0))) }
    }

    /// The flagged clips, oldest first.
    public func flagged() -> [SpokenClipRecord] {
        Self.complete(in: flaggedRoot).compactMap {
            Self.read(at: flaggedRoot.appendingPathComponent(Self.folderName(for: $0)))
        }
    }

    private static func read(at folder: URL) -> SpokenClipRecord? {
        guard let data = try? Data(contentsOf: folder.appendingPathComponent(recordFileName)) else { return nil }
        return try? decoder.decode(SpokenClipRecord.self, from: data)
    }

    // MARK: Flagging

    /// What flagging did.
    public enum FlagResult: Equatable, Sendable {
        /// The newest clip, now in `folder`.
        case flagged(SpokenClipRecord, folder: URL)
        /// The newest is still playing: it is kept in `flagged/` when it ends.
        case willFlag(SpokenClipRecord)
        /// The newest was flagged already.
        case alreadyFlagged(SpokenClipRecord)
        /// No clip has been kept yet.
        case nothing
        /// The last announcement could not be kept: nothing was flagged.
        case unkept
        /// The last announcement heard on this Mac kept no clip.
        case noClip

        /// Whether the latest announcement is (or will be) in `flagged/`.
        public var flagsSomething: Bool {
            switch self {
            case .flagged, .willFlag, .alreadyFlagged: return true
            case .nothing, .unkept, .noClip: return false
            }
        }
    }

    /// "That one sounded wrong": the newest clip, marked with `now` and
    /// moved to `flagged/`. Still playing, it is marked to be moved when it
    /// is saved. Pressed twice, it never flags the one before.
    public func flagNewest(now: Date = Date()) throws -> FlagResult {
        try locked {
            let newest = [Self.complete(in: root).last, Self.complete(in: flaggedRoot).last].compactMap { $0 }.max()
            let highest = (Self.sequences(in: root) + Self.sequences(in: flaggedRoot)).max() ?? 0
            let unkept = [unkeptHighWater(), unkeptRemembered()].compactMap { $0 }.max()
            if let unkept, unkept >= highest { return .unkept }
            switch historyTarget(newest: newest) {
            case .refuse: return .noClip
            case .clip(let sequence): return try flagLocked(sequence, now: now)
            case .newest: break
            }
            guard let sequence = newest else { return .nothing }
            return try flagLocked(sequence, now: now)
        }
    }

    /// Flags the clip `sequence`: already flagged, waiting for it to finish,
    /// or moved to `flagged/` now.
    private func flagLocked(_ sequence: Int, now: Date) throws -> FlagResult {
            let name = Self.folderName(for: sequence)
            if let done = Self.read(at: flaggedRoot.appendingPathComponent(name)) { return .alreadyFlagged(done) }
            let folder = root.appendingPathComponent(name)
            guard var record = Self.read(at: folder) else { return .nothing }
            if record.status == .playing, isStale(folder.appendingPathComponent(Self.recordFileName)) {
                Self.abandon(&record)
                record.flagPendingAt = nil
            }
            if record.status == .playing {
                if record.flagPendingAt != nil { return .alreadyFlagged(record) }
                record.flagPendingAt = now
                try writeFile(Self.encode(record), to: folder.appendingPathComponent(Self.recordFileName))
                return .willFlag(record)
            }
            record.flaggedAt = now
            try writeFile(Self.encode(record), to: folder.appendingPathComponent(Self.recordFileName))
            try moveToFlaggedLocked(folder)
            try tidyLocked()
            return .flagged(record, folder: flaggedRoot.appendingPathComponent(folder.lastPathComponent))
    }

    private enum HistoryTarget {
        /// The newest announcement heard here named its clip: flag that one.
        case clip(Int)
        /// It was heard here after the newest clip began and kept no clip.
        case refuse
        /// Nothing heard here since the newest clip began: flag the newest.
        case newest
    }

    /// Which clip the newest announcement heard on this Mac was, from the
    /// history: by the clip it names, never by timing. An entry with no
    /// clip, after the newest clip began, was not in the AI voice or could
    /// not be saved. An entry from before the newest clip began (an older
    /// one, or the one before a clip still playing) leaves the newest.
    private func historyTarget(newest: Int?) -> HistoryTarget {
        guard let historyURL,
              let entry = BroadcastHistory(fileURL: historyURL).load()
                .filter({ $0.targetName.contains("This Mac") }).max(by: { $0.timestamp < $1.timestamp })
        else { return .newest }
        if let id = entry.clipID {
            let name = Self.folderName(for: id)
            let kept = Self.read(at: root.appendingPathComponent(name)) ?? Self.read(at: flaggedRoot.appendingPathComponent(name))
            if kept != nil, newest.map({ id >= $0 }) ?? true { return .clip(id) }
            if kept == nil, newest.map({ id >= $0 }) ?? true { return .refuse }
        }
        guard let newest else { return .refuse }
        let name = Self.folderName(for: newest)
        guard let latest = Self.read(at: root.appendingPathComponent(name))
            ?? Self.read(at: flaggedRoot.appendingPathComponent(name)) else { return .newest }
        if entry.clipID == nil, entry.timestamp > latest.started { return .refuse }
        return .newest
    }

    /// "the announcement from 12:03 AM: "Five registry surfaces are…"":
    /// which one, so a person can tell if it is the one they meant.
    public static func describe(_ record: SpokenClipRecord) -> String {
        let words = record.text.split(whereSeparator: \.isWhitespace)
        let head = words.prefix(5).joined(separator: " ") + (words.count > 5 ? "…" : "")
        return "the announcement from \(record.started.formatted(date: .omitted, time: .shortened)): \"\(head)\""
    }

    /// The person-facing line for `result`.
    public static func message(for result: FlagResult) -> String {
        switch result {
        case .flagged(let record, _):
            return "Flagged \(describe(record))."
        case .willFlag(let record):
            return "Flagged \(describe(record)), still playing. It will be kept when it finishes saving; if it can't be saved, it is marked abandoned within an hour."
        case .alreadyFlagged(let record):
            return "Already flagged: \(describe(record))."
        case .nothing:
            return "No AI-voice announcement has been kept yet."
        case .unkept:
            return "The last announcement couldn't be kept, so nothing was flagged."
        case .noClip:
            return "The last announcement on this Mac has no kept clip (it was not in the AI voice, or it could not be saved), so nothing was flagged."
        }
    }

    // MARK: Formats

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

    /// `pcm` (16-bit mono at the voice's rate) as a WAV file, in whole
    /// samples: a stray last byte is left out.
    static func wav(_ pcm: Data) -> Data {
        let whole = pcm.prefix(pcm.count - pcm.count % AIVoiceAudio.bytesPerSample)
        return GeminiSpeaker.wavHeader(pcmBytes: whole.count, sampleRate: AIVoiceAudio.sampleRate) + whole
    }
}

/// Collects one attempt; `finish` writes it once.
public final class SpokenClipRecorder: PlaybackObserving, @unchecked Sendable {
    private let lock = NSLock()
    private let store: SpokenClipStore
    private let clock: AIVoiceClock
    private var record: SpokenClipRecord
    private var received = Data()
    private var receivedBytes = 0
    private var playedFrames = 0
    private var timedOut = false
    private var ranOnAt: Double?
    private var saved = false

    init(store: SpokenClipStore, text: String, voiceID: String, source: String?, clock: AIVoiceClock) {
        self.store = store
        self.clock = clock
        record = SpokenClipRecord(
            id: "", sequence: 0, status: .playing, text: text, voiceID: voiceID, voiceName: nil, model: nil,
            source: source, started: clock.now(), firstAudioSeconds: nil, serverRate: nil, receivedSeconds: 0,
            keptSeconds: 0, truncated: false, doneAfterSeconds: nil, pauses: 0, outcome: nil, message: nil,
            timeline: [], flaggedAt: nil, flagPendingAt: nil, listenBack: nil)
    }

    /// The folder's name once written; empty before.
    public var id: String { lock.withLock { record.id } }
    /// Its sequence number once written; 0 before.
    public var sequence: Int { lock.withLock { record.sequence } }

    func start() {
        let first = lock.withLock { record }
        do {
            let written = try store.start(first)
            lock.withLock {
                record.id = written.id
                record.sequence = written.sequence
            }
        } catch {
            store.log("AI voice: could not start keeping the spoken clip (\(error.localizedDescription)); the announcement is unaffected.")
        }
    }

    /// The voice and model, once the voice is resolved.
    public func describe(voiceName: String, model: String) {
        lock.withLock {
            record.voiceName = voiceName
            record.model = model
        }
    }

    /// Audio as it came from the server; past `maxBytes` it is counted, not kept.
    public func received(_ chunk: Data) {
        lock.withLock {
            receivedBytes += chunk.count
            guard received.count < store.maxBytes else { return }
            received.append(chunk.prefix(store.maxBytes - received.count))
        }
    }

    public func firstAudio(after seconds: Double, serverRate: Double?) {
        lock.withLock {
            record.firstAudioSeconds = seconds
            record.serverRate = serverRate
        }
    }

    public func paused() { lock.withLock { record.pauses += 1 } }

    /// The speech's time limit ended it.
    public func timedOutWhilePlaying() { lock.withLock { timedOut = true } }

    /// One part's listen-back check, in the order the parts play.
    /// What the check found for a part; a second record for the same part
    /// replaces the first.
    public func listenedBack(_ part: SpokenClipRecord.ListenBackPart) {
        lock.withLock {
            var parts = record.listenBack ?? []
            if let at = parts.firstIndex(where: { $0.part == part.part }) { parts[at] = part } else { parts.append(part) }
            record.listenBack = parts
        }
    }

    /// More audio came than the length limit; it was cut `seconds` in.
    public func ranOn(cutAt seconds: Double) { lock.withLock { ranOnAt = seconds } }

    /// The record's words for audio cut at the length limit.
    static func ranOnMessage(_ seconds: Double) -> String {
        String(format: "more audio came past its length limit; cut at %.1f s", seconds)
    }

    public func bufferPlayed(frames: Int) {
        let at = clock.now()
        lock.withLock {
            playedFrames += frames
            record.timeline.append(.init(
                at: at.timeIntervalSince(record.started),
                audio: Double(playedFrames) / Double(AIVoiceAudio.sampleRate)))
        }
    }

    /// Writes the clip, once; a failure is logged, never thrown, so the
    /// announcement is not affected. An interruption by the time limit is
    /// kept as timed out, and one that finished after more audio came past
    /// its length limit as ran on.
    public func finish(_ outcome: SpokenClipRecord.Outcome, message: String? = nil) {
        let now = clock.now()
        let snapshot: (SpokenClipRecord, Data)? = lock.withLock {
            guard !saved else { return nil }
            saved = true
            record.status = .done
            if outcome == .interrupted && timedOut {
                record.outcome = .timedOut
                record.message = message
            } else if outcome == .finished, let ranOnAt {
                record.outcome = .ranOn
                record.message = message ?? Self.ranOnMessage(ranOnAt)
            } else {
                record.outcome = outcome
                record.message = message
            }
            record.doneAfterSeconds = now.timeIntervalSince(record.started)
            record.receivedSeconds = AIVoiceAudio.seconds(ofPCMBytes: receivedBytes)
            let kept = received.count - received.count % AIVoiceAudio.bytesPerSample
            record.keptSeconds = AIVoiceAudio.seconds(ofPCMBytes: kept)
            record.truncated = receivedBytes > received.count
            return (record, received)
        }
        guard let (record, received) = snapshot else { return }
        do {
            let saved = try store.save(record, received: received)
            lock.withLock {
                self.record.id = saved.id
                self.record.sequence = saved.sequence
            }
        } catch {
            store.log("AI voice: could not keep the spoken clip (\(error.localizedDescription)); the announcement is unaffected.")
        }
    }
}

extension Character {
    fileprivate var isASCIIDigit: Bool { isASCII && isNumber }
}
