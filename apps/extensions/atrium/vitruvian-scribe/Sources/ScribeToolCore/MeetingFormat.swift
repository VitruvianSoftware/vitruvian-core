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

/// A speaker's turn: neighbouring segments of one speaker joined for reading.
public struct MeetingTurn: Equatable, Sendable {
    public var speakerKey: String
    public var speakerName: String
    public var track: MeetingTrack
    public var startMs: Int64
    public var endMs: Int64
    public var text: String
}

/// Turns, times, and every export format.
public enum MeetingFormat {
    /// Segments of one speaker less than this apart are one turn (Hex's 3 s).
    public static let turnGapMs: Int64 = 3_000

    /// `mm:ss`, with minutes past 59 (`113:03`), as Hex writes it.
    public static func clock(_ ms: Int64) -> String {
        let total = max(0, ms) / 1_000
        return String(format: "%02lld:%02lld", total / 60, total % 60)
    }

    /// `h:mm:ss` for an hour or more, `m:ss` below.
    public static func duration(_ ms: Int64) -> String {
        let total = max(0, ms) / 1_000
        let h = total / 3_600, m = (total % 3_600) / 60, s = total % 60
        return h > 0 ? String(format: "%lld:%02lld:%02lld", h, m, s) : String(format: "%lld:%02lld", m, s)
    }

    /// `HH:MM:SS` + `sep` + `mmm` for subtitles.
    public static func subtitleTime(_ ms: Int64, separator: String) -> String {
        let v = max(0, ms)
        let h = v / 3_600_000, m = (v % 3_600_000) / 60_000, s = (v % 60_000) / 1_000, f = v % 1_000
        return String(format: "%02lld:%02lld:%02lld", h, m, s) + separator + String(format: "%03lld", f)
    }

    /// Parses `ss`, `mm:ss` or `h:mm:ss` (as the CLI, the MCP server and notes' chapters write them).
    public static func parseClock(_ text: String) -> Int64? {
        let parts = text.trimmingCharacters(in: .whitespaces).split(separator: ":").map(String.init)
        guard !parts.isEmpty, parts.count <= 3 else { return nil }
        var seconds: Double = 0
        for part in parts {
            guard let value = Double(part), value >= 0 else { return nil }
            seconds = seconds * 60 + value
        }
        return Int64((seconds * 1_000).rounded())
    }

    public static func turns(_ segments: [MeetingSegment], meeting: MeetingRecord,
                             includeEchoes: Bool = false) -> [MeetingTurn] {
        var out: [MeetingTurn] = []
        let ordered = segments
            .filter { (includeEchoes || !$0.isEcho) && !$0.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
            .sorted { ($0.startMs, $0.id) < ($1.startMs, $1.id) }
        for segment in ordered {
            let key = segment.speakerKey
            let text = segment.text.trimmingCharacters(in: .whitespacesAndNewlines)
            if var last = out.last, last.speakerKey == key, segment.startMs - last.endMs <= turnGapMs {
                last.text += " " + text
                last.endMs = max(last.endMs, segment.endMs)
                out[out.count - 1] = last
            } else {
                out.append(MeetingTurn(speakerKey: key, speakerName: meeting.speakerName(key), track: segment.track,
                                       startMs: segment.startMs, endMs: segment.endMs, text: text))
            }
        }
        return out
    }

    /// Speaker names in the order they first speak.
    public static func speakerNames(_ turns: [MeetingTurn]) -> [String] {
        var seen = Set<String>()
        return turns.compactMap { seen.insert($0.speakerName).inserted ? $0.speakerName : nil }
    }

    // MARK: Plain text

    /// `[mm:ss] Name: text`, one turn a line: what notes providers read.
    public static func plainText(_ turns: [MeetingTurn]) -> String {
        turns.map { "[\(clock($0.startMs))] \($0.speakerName): \($0.text)" }.joined(separator: "\n")
    }

    // MARK: Markdown

    public static func markdown(meeting: MeetingRecord, segments: [MeetingSegment],
                                timeZone: TimeZone = .current) -> String {
        let turns = Self.turns(segments, meeting: meeting)
        var md = "# \(oneLine(meeting.title))\n\n"
        md += "- **Date:** \(longDate(meeting.startedAt, timeZone: timeZone))\n"
        md += "- **Duration:** \(duration(meeting.durationMs))\n"
        if let app = meeting.app, !app.isEmpty { md += "- **App:** \(app)\n" }
        let names = speakerNames(turns)
        if !names.isEmpty { md += "- **Speakers:** \(names.joined(separator: ", "))\n" }
        if !meeting.attendees.isEmpty {
            md += "- **Invited:** \(meeting.attendees.map(oneLine).joined(separator: ", "))\n"
        }
        md += "\n"

        if let notes = meeting.notes, !notes.isEmpty {
            md += "<!-- scribe:notes -->\n"
            md += notesMarkdown(notes)
            md += "_Notes written by \(providerCredit(notes)); the transcript below has the details._\n"
            md += "<!-- /scribe:notes -->\n\n"
        }

        md += "## Transcript\n\n"
        if turns.isEmpty {
            md += "_No speech was transcribed._\n"
        } else {
            for turn in turns {
                md += "**\(turn.speakerName)** · \(clock(turn.startMs))\n\(turn.text)\n\n"
            }
        }
        return md.trimmingCharacters(in: .whitespacesAndNewlines) + "\n"
    }

    /// The notes sections alone (summary, key points, decisions, action items, chapters).
    public static func notesMarkdown(_ notes: MeetingNotes) -> String {
        var md = ""
        if !notes.summary.isEmpty { md += "## Summary\n\n\(notes.summary)\n\n" }
        if !notes.keyPoints.isEmpty {
            md += "## Key points\n\n" + notes.keyPoints.map { "- \(oneLine($0))" }.joined(separator: "\n") + "\n\n"
        }
        if !notes.decisions.isEmpty {
            md += "## Decisions\n\n" + notes.decisions.map { "- \(oneLine($0))" }.joined(separator: "\n") + "\n\n"
        }
        if !notes.actionItems.isEmpty {
            md += "## Action items\n\n"
            md += notes.actionItems.map { item in
                var line = "- [ ] "
                if let owner = item.owner, !owner.isEmpty { line += "**\(oneLine(owner)):** " }
                line += oneLine(item.task)
                if let due = item.due, !due.isEmpty { line += " (due \(oneLine(due)))" }
                return line
            }.joined(separator: "\n") + "\n\n"
        }
        if !notes.chapters.isEmpty {
            md += "## Chapters\n\n"
            md += notes.chapters.map { chapter in
                var line = "- \(clock(chapter.startMs)) \(oneLine(chapter.title))"
                if let summary = chapter.summary, !summary.isEmpty { line += " — \(oneLine(summary))" }
                return line
            }.joined(separator: "\n") + "\n\n"
        }
        return md
    }

    public static func providerCredit(_ notes: MeetingNotes) -> String {
        let kind = SummaryProviderKind(rawValue: notes.provider)
        switch kind {
        case .appleIntelligence, .automatic:
            return "Apple Intelligence on this Mac"
        case .some(let kind):
            let name = kind.title.components(separatedBy: " (").first ?? kind.title
            if let model = notes.model, !model.isEmpty { return "\(name) (\(model))" }
            return name
        case .none:
            return notes.provider
        }
    }

    // MARK: Subtitles

    public static func srt(_ turns: [MeetingTurn]) -> String {
        turns.enumerated().map { index, turn in
            "\(index + 1)\n\(subtitleTime(turn.startMs, separator: ",")) --> "
                + "\(subtitleTime(max(turn.endMs, turn.startMs + 500), separator: ","))\n"
                + "\(turn.speakerName): \(subtitleText(turn.text))\n"
        }.joined(separator: "\n")
    }

    public static func vtt(_ turns: [MeetingTurn]) -> String {
        "WEBVTT\n\n" + turns.map { turn in
            let voice = turn.speakerName.replacingOccurrences(of: ">", with: "")
            return "\(subtitleTime(turn.startMs, separator: ".")) --> "
                + "\(subtitleTime(max(turn.endMs, turn.startMs + 500), separator: "."))\n"
                + "<v \(escapeVTT(voice))>\(escapeVTT(subtitleText(turn.text)))\n"
        }.joined(separator: "\n")
    }

    private static func subtitleText(_ text: String) -> String {
        oneLine(text).replacingOccurrences(of: "-->", with: "->")
    }

    private static func escapeVTT(_ text: String) -> String {
        text.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
    }

    // MARK: JSON

    public struct ExportedMeeting: Codable, Equatable, Sendable {
        public struct Line: Codable, Equatable, Sendable {
            public let start: String
            public let startMs: Int64
            public let endMs: Int64
            public let speaker: String
            public let source: String
            public let text: String
        }

        public let version: Int
        public let id: String
        public let title: String
        public let startedAt: Date
        public let durationMs: Int64
        public let app: String?
        public let status: String
        public let speakers: [String]
        public let notes: MeetingNotes?
        public let transcript: [Line]
    }

    public static func exported(meeting: MeetingRecord, segments: [MeetingSegment]) -> ExportedMeeting {
        let turns = Self.turns(segments, meeting: meeting)
        return ExportedMeeting(
            version: 1, id: meeting.id, title: meeting.title, startedAt: meeting.startedAt,
            durationMs: meeting.durationMs, app: meeting.app, status: meeting.status.rawValue,
            speakers: speakerNames(turns), notes: meeting.notes,
            transcript: turns.map {
                ExportedMeeting.Line(start: clock($0.startMs), startMs: $0.startMs, endMs: $0.endMs,
                                     speaker: $0.speakerName, source: $0.track.rawValue, text: $0.text)
            }
        )
    }

    public static func json(meeting: MeetingRecord, segments: [MeetingSegment]) -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(exported(meeting: meeting, segments: segments)) else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }

    // MARK: Files

    /// `YYYY-MM-DD HHmm Title.md`: the title stripped of `/\:*?"<>|` and kept under 80 characters.
    public static func exportFileName(meeting: MeetingRecord, timeZone: TimeZone = .current) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = timeZone
        formatter.dateFormat = "yyyy-MM-dd HHmm"
        var title = oneLine(meeting.title)
        for ch in ["/", "\\", ":", "*", "?", "\"", "<", ">", "|"] {
            title = title.replacingOccurrences(of: ch, with: "-")
        }
        title = title.trimmingCharacters(in: CharacterSet(charactersIn: ". ").union(.whitespaces))
        if title.count > 80 {
            let cut = String(title.prefix(80))
            if let space = cut.lastIndex(of: " "), cut.distance(from: cut.startIndex, to: space) > 40 {
                title = String(cut[..<space])
            } else {
                title = cut
            }
        }
        if title.isEmpty { title = "Meeting" }
        return "\(formatter.string(from: meeting.startedAt)) \(title).md"
    }

    /// `name`, or `name (2)`, `name (3)`… the first that does not exist in `folder`.
    public static func uniqueURL(in folder: URL, fileName: String, existing: URL? = nil) -> URL {
        let fm = FileManager.default
        let first = folder.appendingPathComponent(fileName)
        if first == existing || !fm.fileExists(atPath: first.path) { return first }
        let base = (fileName as NSString).deletingPathExtension
        let ext = (fileName as NSString).pathExtension
        var n = 2
        while true {
            let candidate = folder.appendingPathComponent(ext.isEmpty ? "\(base) (\(n))" : "\(base) (\(n)).\(ext)")
            if candidate == existing || !fm.fileExists(atPath: candidate.path) { return candidate }
            n += 1
        }
    }

    static func oneLine(_ text: String) -> String {
        text.components(separatedBy: .newlines)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")
    }

    static func longDate(_ date: Date, timeZone: TimeZone) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = timeZone
        formatter.dateFormat = "EEEE, MMMM d, yyyy, h:mm a"
        return formatter.string(from: date)
    }
}
