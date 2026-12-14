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

import ColabGPU
import Foundation

public struct MeetingProcessingError: Error, LocalizedError, Equatable {
    public let message: String

    public init(_ message: String) {
        self.message = message
    }

    public var errorDescription: String? { message }
}

/// What happens to a meeting after it stops, and the "do it again" actions: find speakers,
/// write notes, export Markdown, shrink or drop the audio. Each step that fails records its
/// error on the meeting and the rest still run.
public struct MeetingProcessor: Sendable {
    public enum Step: String, Sendable, CaseIterable {
        case speakers
        case notes
        case export
        case audio
    }

    public let store: MeetingStoring
    public let catalog: ModelCatalog
    public let resolver: ModelResolver
    public let settings: MeetingSettings
    public let secrets: SecretStore
    public let makeEngine: @Sendable () -> TranscriptionEngine
    public let makeGenerator: @Sendable (SummaryProviderKind, MeetingSettings, SecretStore) throws
        -> any MeetingTextGenerating
    public let appleIntelligenceAvailable: @Sendable () -> Bool
    public let clock: @Sendable () -> Date
    public let home: URL

    public init(store: MeetingStoring, catalog: ModelCatalog, resolver: ModelResolver, settings: MeetingSettings,
                secrets: SecretStore, makeEngine: @escaping @Sendable () -> TranscriptionEngine,
                makeGenerator: @escaping @Sendable (SummaryProviderKind, MeetingSettings, SecretStore) throws
                    -> any MeetingTextGenerating = { kind, settings, secrets in
                        try MeetingNotesProviders.generator(for: kind, settings: settings, secrets: secrets)
                    },
                appleIntelligenceAvailable: @escaping @Sendable () -> Bool = { AppleIntelligence.isAvailable },
                clock: @escaping @Sendable () -> Date = { Date() },
                home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        self.store = store
        self.catalog = catalog
        self.resolver = resolver
        self.settings = settings
        self.secrets = secrets
        self.makeEngine = makeEngine
        self.makeGenerator = makeGenerator
        self.appleIntelligenceAvailable = appleIntelligenceAvailable
        self.clock = clock
        self.home = home
    }

    /// The steps a meeting gets when it stops, from the settings.
    public func stepsAfterRecording() -> [Step] {
        var steps: [Step] = [.speakers]
        if settings.autoSummarize { steps.append(.notes) }
        if settings.autoExport { steps.append(.export) }
        steps.append(.audio)
        return steps
    }

    /// Runs `steps` in order and answers the meeting as saved.
    @discardableResult
    public func run(meetingID: String, steps: [Step],
                    progress: @escaping @Sendable (String) -> Void = { _ in }) async -> MeetingRecord? {
        guard var meeting = (try? store.meeting(id: meetingID)) ?? nil else { return nil }
        let finalStatus: MeetingStatus = meeting.status == .interrupted ? .interrupted : .ready
        meeting.status = .processing
        for step in steps {
            if Task.isCancelled { break }
            switch step {
            case .speakers:
                guard !settings.diarizationModel.isEmpty else { continue }
                stage(&meeting, "Identifying speakers…", progress)
                do {
                    try identifySpeakers(&meeting)
                } catch {
                    meeting.speakersError = error.localizedDescription
                }
            case .notes:
                // Off, or Automatic on a Mac without Apple Intelligence: no notes, and no error.
                guard MeetingNotesProviders.effectiveKind(settings, appleIntelligenceAvailable: appleIntelligenceAvailable())
                    != nil else { continue }
                stage(&meeting, "Writing notes…", progress)
                do {
                    try await writeNotes(&meeting, progress: progress)
                } catch {
                    meeting.notesError = error.localizedDescription
                }
            case .export:
                stage(&meeting, "Exporting Markdown…", progress)
                do {
                    _ = try export(&meeting)
                } catch {
                    meeting.exportError = error.localizedDescription
                }
            case .audio:
                stage(&meeting, settings.keepAudio ? "Compressing audio…" : "Removing audio…", progress)
                tidyAudio(&meeting)
            }
        }
        meeting.status = finalStatus
        meeting.stage = nil
        try? store.save(meeting)
        return meeting
    }

    private func stage(_ meeting: inout MeetingRecord, _ text: String, _ progress: @Sendable (String) -> Void) {
        meeting.stage = text
        try? store.save(meeting)
        progress(text)
    }

    // MARK: Speakers

    public func identifySpeakers(_ meeting: inout MeetingRecord) throws {
        guard !settings.diarizationModel.isEmpty else { return }
        guard let model = catalog.model(id: settings.diarizationModel) else {
            throw MeetingProcessingError("Unknown speaker model \(settings.diarizationModel)")
        }
        guard let resolved = resolver.resolve(model) else {
            throw MeetingProcessingError(
                "Download the speaker model (\(model.name), \(model.sizeLabel)) in Scribe Settings to separate voices")
        }
        let engine = makeEngine()
        defer { engine.shutdown() }
        var segments = try store.segments(meetingID: meeting.id)
        var changed: [MeetingSegment] = []

        func label(_ track: MeetingTrack, audio: String?, key: (Int) -> String) throws -> Int? {
            guard let url = store.audioURL(audio), FileManager.default.fileExists(atPath: url.path) else { return nil }
            let indices = segments.indices.filter { segments[$0].track == track }
            guard !indices.isEmpty else { return 0 }
            let wav = try MeetingAudioFiles.wavForAnalysis(url)
            defer { if wav.isTemporary { try? FileManager.default.removeItem(at: wav.url) } }
            let turns = try engine.diarize(modelPath: resolved.url.path, audioPath: wav.url.path)
            let assignment = SpeakerAssigner.assign(
                indices.map { (startMs: segments[$0].startMs, endMs: segments[$0].endMs) }, turns: turns)
            let (labels, count) = SpeakerAssigner.renumber(assignment)
            for (k, i) in indices.enumerated() {
                // One voice keeps the track's own name ("Them", "You").
                let newKey: String? = count >= 2 ? labels[k].map(key) : nil
                if segments[i].speaker != newKey {
                    segments[i].speaker = newKey
                    changed.append(segments[i])
                }
            }
            return count
        }

        guard let remote = try label(.system, audio: meeting.systemAudio, key: MeetingSpeaker.remote) else {
            throw MeetingProcessingError("This meeting has no call audio to separate speakers in")
        }
        meeting.remoteSpeakerCount = remote
        if settings.diarizeMicrophone {
            _ = try label(.microphone, audio: meeting.micAudio, key: MeetingSpeaker.room)
        }
        try store.updateSegments(changed)
        meeting.diarizationModel = model.id
        meeting.speakersError = nil
    }

    // MARK: Notes

    public func writeNotes(_ meeting: inout MeetingRecord,
                           progress: @escaping @Sendable (String) -> Void = { _ in }) async throws {
        guard let kind = MeetingNotesProviders.effectiveKind(settings, appleIntelligenceAvailable: appleIntelligenceAvailable())
        else {
            if settings.summaryProvider == .off {
                throw MeetingNotesError.unavailable("Meeting notes are turned off in Scribe Settings › Meetings")
            }
            throw MeetingNotesError.unavailable(
                "Apple Intelligence isn't available on this Mac: choose who writes notes in Scribe Settings › Meetings")
        }
        let generator = try makeGenerator(kind, settings, secrets)
        let segments = try store.segments(meetingID: meeting.id)
        let model = settings.summaryModel(for: kind)
        let notes = try await MeetingNotesWriter.write(meeting: meeting, segments: segments, generator: generator,
                                                       provider: kind, model: model.isEmpty ? nil : model,
                                                       now: clock(), progress: progress)
        meeting.notes = notes
        meeting.notesError = nil
        // A title the person typed, or the calendar event's, says more than one guessed.
        if meeting.titleSource != "user", meeting.titleSource != "calendar", !notes.title.isEmpty {
            meeting.title = notes.title
            meeting.titleSource = "notes"
        }
    }

    // MARK: Export

    /// Writes the meeting's Markdown into the export folder (replacing its own earlier file,
    /// so a new title renames it) and answers the file.
    @discardableResult
    public func export(_ meeting: inout MeetingRecord) throws -> URL {
        let fm = FileManager.default
        let folder = settings.exportFolderURL(home: home)
        try fm.createDirectory(at: folder, withIntermediateDirectories: true)
        let segments = try store.segments(meetingID: meeting.id)
        let previous = meeting.exportPath.map { URL(fileURLWithPath: $0) }
        let url = MeetingFormat.uniqueURL(in: folder, fileName: MeetingFormat.exportFileName(meeting: meeting),
                                          existing: previous)
        try MeetingFormat.markdown(meeting: meeting, segments: segments)
            .write(to: url, atomically: true, encoding: .utf8)
        if let previous, previous.standardizedFileURL != url.standardizedFileURL,
           previous.deletingLastPathComponent().standardizedFileURL == folder.standardizedFileURL {
            try? fm.removeItem(at: previous)
        }
        meeting.exportPath = url.path
        meeting.exportError = nil
        return url
    }

    // MARK: Audio

    public func tidyAudio(_ meeting: inout MeetingRecord) {
        let fm = FileManager.default
        if !settings.keepAudio {
            try? fm.removeItem(at: store.audioFolder(for: meeting.id))
            meeting.micAudio = nil
            meeting.systemAudio = nil
            return
        }
        guard settings.compressAudio else { return }
        func compressed(_ relative: String?) -> String? {
            guard let relative, relative.lowercased().hasSuffix(".wav"), let url = store.audioURL(relative),
                  fm.fileExists(atPath: url.path) else { return relative }
            guard let out = try? MeetingAudioFiles.compress(url) else { return relative }
            return (relative as NSString).deletingPathExtension + "." + out.pathExtension
        }
        meeting.micAudio = compressed(meeting.micAudio)
        meeting.systemAudio = compressed(meeting.systemAudio)
    }

    // MARK: Colab

    /// Replaces the call-audio half of the transcript with a Colab (whisperX + pyannote)
    /// transcription of it, keeping the microphone half. Colab's speakers become Speaker 1, 2, …
    public func applyColabTranscript(_ result: ColabBatchTranscriptResult, to meeting: inout MeetingRecord) throws {
        let kept = try store.segments(meetingID: meeting.id)
            .filter { $0.track == .microphone }
            .map { NewMeetingSegment(track: $0.track, startMs: $0.startMs, endMs: $0.endMs, text: $0.text,
                                     speaker: $0.speaker, isEcho: $0.isEcho) }
        var numbers: [String: Int] = [:]
        let remote: [NewMeetingSegment] = result.segments.compactMap { segment -> NewMeetingSegment? in
            let text = segment.text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else { return nil }
            var key: String?
            if let speaker = segment.speaker, !speaker.isEmpty {
                let n = numbers[speaker] ?? (numbers.count + 1)
                numbers[speaker] = n
                key = MeetingSpeaker.remote(n)
            }
            return NewMeetingSegment(track: .system, startMs: Int64(segment.start * 1_000),
                                     endMs: Int64(segment.end * 1_000), text: text, speaker: key)
        }
        try store.replaceSegments(meetingID: meeting.id, with: kept + remote)
        meeting.remoteSpeakerCount = numbers.count
        meeting.diarizationModel = result.modelID
        meeting.speakersError = nil
    }

    // MARK: Retention

    /// Moves meetings older than the retention setting to the Trash: their audio folder, with a
    /// Markdown copy of the transcript inside, goes to the Trash; the rows are deleted. Answers
    /// how many went.
    @discardableResult
    public func applyRetention(now: Date) -> Int {
        guard settings.retention != .forever,
              let all = try? store.meetings(since: nil, limit: 100_000) else { return 0 }
        var removed = 0
        let fm = FileManager.default
        for meeting in settings.retention.expired(all, now: now) {
            let folder = store.audioFolder(for: meeting.id)
            do {
                try fm.createDirectory(at: folder, withIntermediateDirectories: true)
                let segments = (try? store.segments(meetingID: meeting.id)) ?? []
                try MeetingFormat.markdown(meeting: meeting, segments: segments)
                    .write(to: folder.appendingPathComponent("transcript.md"), atomically: true, encoding: .utf8)
                try fm.trash(folder)
                try store.deleteMeeting(id: meeting.id)
                removed += 1
            } catch {
                continue
            }
        }
        return removed
    }
}
