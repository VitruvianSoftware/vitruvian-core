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

/// Which side of a call a piece of audio came from.
public enum MeetingTrack: String, Codable, Equatable, Sendable, CaseIterable {
    /// The Mac's microphone: the person recording ("You").
    case microphone
    /// Everything the Mac plays, through a Core Audio process tap ("Them").
    case system
}

public enum MeetingStatus: String, Codable, Equatable, Sendable {
    case recording
    case processing
    case ready
    case failed
    /// Scribe stopped (quit, crashed or was updated) while the meeting was recording.
    case interrupted
}

/// Speaker keys a segment carries. Names shown to the person come from the meeting's
/// `speakerNames`, falling back to `MeetingSpeaker.defaultName(for:)`.
public enum MeetingSpeaker {
    public static let you = "you"
    public static let them = "them"

    public static func remote(_ number: Int) -> String { "speaker\(number)" }
    public static func room(_ number: Int) -> String { "room\(number)" }

    public static func defaultName(for key: String) -> String {
        if key == you { return "You" }
        if key == them { return "Them" }
        if key.hasPrefix("speaker"), let n = Int(key.dropFirst("speaker".count)) { return "Speaker \(n)" }
        if key.hasPrefix("room"), let n = Int(key.dropFirst("room".count)) { return "Room \(n)" }
        return key
    }
}

/// One transcribed piece of one track.
public struct MeetingSegment: Codable, Equatable, Sendable, Identifiable {
    public var id: Int64
    public var meetingID: String
    public var track: MeetingTrack
    public var startMs: Int64
    public var endMs: Int64
    public var text: String
    /// A speaker key (`MeetingSpeaker`); nil means the track's default, "you" or "them".
    public var speaker: String?
    /// Hidden from the transcript: the microphone heard the call through the speakers.
    public var isEcho: Bool

    public init(id: Int64, meetingID: String, track: MeetingTrack, startMs: Int64, endMs: Int64,
                text: String, speaker: String? = nil, isEcho: Bool = false) {
        self.id = id
        self.meetingID = meetingID
        self.track = track
        self.startMs = startMs
        self.endMs = endMs
        self.text = text
        self.speaker = speaker
        self.isEcho = isEcho
    }

    public var speakerKey: String {
        if let speaker, !speaker.isEmpty { return speaker }
        return track == .microphone ? MeetingSpeaker.you : MeetingSpeaker.them
    }
}

/// A segment not yet stored.
public struct NewMeetingSegment: Equatable, Sendable {
    public var track: MeetingTrack
    public var startMs: Int64
    public var endMs: Int64
    public var text: String
    public var speaker: String?
    public var isEcho: Bool

    public init(track: MeetingTrack, startMs: Int64, endMs: Int64, text: String,
                speaker: String? = nil, isEcho: Bool = false) {
        self.track = track
        self.startMs = startMs
        self.endMs = endMs
        self.text = text
        self.speaker = speaker
        self.isEcho = isEcho
    }
}

public struct MeetingActionItem: Codable, Equatable, Sendable {
    public var task: String
    public var owner: String?
    public var due: String?

    public init(task: String, owner: String? = nil, due: String? = nil) {
        self.task = task
        self.owner = owner
        self.due = due
    }
}

public struct MeetingChapter: Codable, Equatable, Sendable {
    public var startMs: Int64
    public var title: String
    public var summary: String?

    public init(startMs: Int64, title: String, summary: String? = nil) {
        self.startMs = startMs
        self.title = title
        self.summary = summary
    }
}

/// What a notes provider wrote about a meeting.
public struct MeetingNotes: Codable, Equatable, Sendable {
    public var title: String
    public var summary: String
    public var keyPoints: [String]
    public var decisions: [String]
    public var actionItems: [MeetingActionItem]
    public var chapters: [MeetingChapter]
    /// `SummaryProviderKind` raw value of who wrote them.
    public var provider: String
    public var model: String?
    public var generatedAt: Date

    public init(title: String = "", summary: String = "", keyPoints: [String] = [], decisions: [String] = [],
                actionItems: [MeetingActionItem] = [], chapters: [MeetingChapter] = [],
                provider: String, model: String? = nil, generatedAt: Date) {
        self.title = title
        self.summary = summary
        self.keyPoints = keyPoints
        self.decisions = decisions
        self.actionItems = actionItems
        self.chapters = chapters
        self.provider = provider
        self.model = model
        self.generatedAt = generatedAt
    }

    public var isEmpty: Bool {
        summary.isEmpty && keyPoints.isEmpty && decisions.isEmpty && actionItems.isEmpty && chapters.isEmpty
    }
}

/// A recorded meeting. Stored as JSON beside its segments, so fields can be added freely.
public struct MeetingRecord: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var title: String
    /// "default", "app", "notes" or "user": a user's title is never replaced by notes.
    public var titleSource: String
    public var startedAt: Date
    public var endedAt: Date?
    public var status: MeetingStatus
    /// The processing step under way, shown while `status == .processing`.
    public var stage: String?
    /// The call app the meeting was detected in, if any (for example "Zoom").
    public var app: String?
    public var modelID: String
    public var language: String?
    public var speakerNames: [String: String]
    public var notes: MeetingNotes?
    public var notesError: String?
    public var speakersError: String?
    public var exportError: String?
    public var error: String?
    /// Audio files, relative to the meetings folder.
    public var micAudio: String?
    public var systemAudio: String?
    public var exportPath: String?
    public var echoSuppressed: Int
    public var diarizationModel: String?
    /// Distinct remote speakers the diarizer found (0 when it did not run).
    public var remoteSpeakerCount: Int
    /// Who else the calendar event invited, when the meeting was named from one.
    public var attendees: [String]
    /// The calendar event it was named from (EventKit's identifier).
    public var calendarEvent: String?

    public init(id: String = UUID().uuidString.lowercased(), title: String, titleSource: String = "default",
                startedAt: Date, endedAt: Date? = nil, status: MeetingStatus = .recording, stage: String? = nil,
                app: String? = nil, modelID: String, language: String? = nil,
                speakerNames: [String: String] = [:], notes: MeetingNotes? = nil, notesError: String? = nil,
                speakersError: String? = nil, exportError: String? = nil, error: String? = nil,
                micAudio: String? = nil, systemAudio: String? = nil, exportPath: String? = nil,
                echoSuppressed: Int = 0, diarizationModel: String? = nil, remoteSpeakerCount: Int = 0,
                attendees: [String] = [], calendarEvent: String? = nil) {
        self.id = id
        self.title = title
        self.titleSource = titleSource
        self.startedAt = startedAt
        self.endedAt = endedAt
        self.status = status
        self.stage = stage
        self.app = app
        self.modelID = modelID
        self.language = language
        self.speakerNames = speakerNames
        self.notes = notes
        self.notesError = notesError
        self.speakersError = speakersError
        self.exportError = exportError
        self.error = error
        self.micAudio = micAudio
        self.systemAudio = systemAudio
        self.exportPath = exportPath
        self.echoSuppressed = echoSuppressed
        self.diarizationModel = diarizationModel
        self.remoteSpeakerCount = remoteSpeakerCount
        self.attendees = attendees
        self.calendarEvent = calendarEvent
    }

    private enum CodingKeys: String, CodingKey {
        case id, title, titleSource, startedAt, endedAt, status, stage, app, modelID, language, speakerNames
        case notes, notesError, speakersError, exportError, error, micAudio, systemAudio, exportPath
        case echoSuppressed, diarizationModel, remoteSpeakerCount, attendees, calendarEvent
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        title = try c.decodeIfPresent(String.self, forKey: .title) ?? "Meeting"
        titleSource = try c.decodeIfPresent(String.self, forKey: .titleSource) ?? "default"
        startedAt = try c.decode(Date.self, forKey: .startedAt)
        endedAt = try c.decodeIfPresent(Date.self, forKey: .endedAt)
        status = (try? c.decodeIfPresent(MeetingStatus.self, forKey: .status)) ?? .ready
        stage = try c.decodeIfPresent(String.self, forKey: .stage)
        app = try c.decodeIfPresent(String.self, forKey: .app)
        modelID = try c.decodeIfPresent(String.self, forKey: .modelID) ?? ""
        language = try c.decodeIfPresent(String.self, forKey: .language)
        speakerNames = try c.decodeIfPresent([String: String].self, forKey: .speakerNames) ?? [:]
        notes = try? c.decodeIfPresent(MeetingNotes.self, forKey: .notes)
        notesError = try c.decodeIfPresent(String.self, forKey: .notesError)
        speakersError = try c.decodeIfPresent(String.self, forKey: .speakersError)
        exportError = try c.decodeIfPresent(String.self, forKey: .exportError)
        error = try c.decodeIfPresent(String.self, forKey: .error)
        micAudio = try c.decodeIfPresent(String.self, forKey: .micAudio)
        systemAudio = try c.decodeIfPresent(String.self, forKey: .systemAudio)
        exportPath = try c.decodeIfPresent(String.self, forKey: .exportPath)
        echoSuppressed = try c.decodeIfPresent(Int.self, forKey: .echoSuppressed) ?? 0
        diarizationModel = try c.decodeIfPresent(String.self, forKey: .diarizationModel)
        remoteSpeakerCount = try c.decodeIfPresent(Int.self, forKey: .remoteSpeakerCount) ?? 0
        attendees = (try? c.decodeIfPresent([String].self, forKey: .attendees)) ?? []
        calendarEvent = try? c.decodeIfPresent(String.self, forKey: .calendarEvent)
    }

    public var durationMs: Int64 {
        guard let endedAt else { return 0 }
        return max(0, Int64((endedAt.timeIntervalSince(startedAt) * 1000).rounded()))
    }

    public func speakerName(_ key: String) -> String {
        if let name = speakerNames[key]?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty {
            return name
        }
        return MeetingSpeaker.defaultName(for: key)
    }

    /// The default title for a meeting that has not been named yet, such as "Zoom call, Dec 12 10:30".
    public static func defaultTitle(startedAt: Date, app: String?, calendar: Calendar = .current,
                                    locale: Locale = Locale(identifier: "en_US_POSIX")) -> String {
        let formatter = DateFormatter()
        formatter.calendar = calendar
        formatter.timeZone = calendar.timeZone
        formatter.locale = locale
        formatter.dateFormat = "MMM d HH:mm"
        let when = formatter.string(from: startedAt)
        if let app, !app.isEmpty { return "\(app) call, \(when)" }
        return "Meeting, \(when)"
    }
}

/// One search result: a matching segment and the meeting it belongs to.
public struct MeetingSearchHit: Equatable, Sendable {
    public let meeting: MeetingRecord
    public let segment: MeetingSegment

    public init(meeting: MeetingRecord, segment: MeetingSegment) {
        self.meeting = meeting
        self.segment = segment
    }
}
