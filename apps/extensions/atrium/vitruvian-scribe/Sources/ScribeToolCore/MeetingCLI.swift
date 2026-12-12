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

/// Reading meetings from the command line and from agents: shared by `--meetings` and `--mcp`.
public enum MeetingQuery {
    /// `7d`, `24h`, `2w`, `30m`, or a date (`2026-12-01`, ISO 8601), relative to `now`.
    public static func parseSince(_ text: String, now: Date) -> Date? {
        let trimmed = text.trimmingCharacters(in: .whitespaces).lowercased()
        guard !trimmed.isEmpty else { return nil }
        if let unit = trimmed.last, let value = Double(trimmed.dropLast()), value >= 0 {
            let seconds: Double?
            switch unit {
            case "m": seconds = value * 60
            case "h": seconds = value * 3_600
            case "d": seconds = value * 86_400
            case "w": seconds = value * 7 * 86_400
            default: seconds = nil
            }
            if let seconds { return now.addingTimeInterval(-seconds) }
        }
        let iso = ISO8601DateFormatter()
        if let date = iso.date(from: text) { return date }
        let day = DateFormatter()
        day.locale = Locale(identifier: "en_US_POSIX")
        day.dateFormat = "yyyy-MM-dd"
        return day.date(from: trimmed)
    }

    static func isoLocal(_ date: Date) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd'T'HH:mm:ssZZZZZ"
        return formatter.string(from: date)
    }

    /// One line per meeting, as Hex's `list_meetings` writes them.
    public static func listLine(_ meeting: MeetingRecord, store: MeetingStoring) -> String {
        let segments = (try? store.segments(meetingID: meeting.id)) ?? []
        let turns = MeetingFormat.turns(segments, meeting: meeting)
        let speakers = MeetingFormat.speakerNames(turns)
        var line = "- \(meeting.id) · \"\(meeting.title)\" · \(isoLocal(meeting.startedAt))"
        line += " · \(MeetingFormat.duration(meeting.durationMs)) · \(meeting.status.rawValue)"
        line += " · \(turns.count) turns"
        if !speakers.isEmpty { line += " · participants: \(speakers.joined(separator: ", "))" }
        if let app = meeting.app { line += " (\(app))" }
        line += " · notes: \(meeting.notes == nil ? "no" : "yes")"
        return line
    }

    /// Turns between `from` and `to`, as `[mm:ss] Name: text` lines.
    public static func transcriptLines(meeting: MeetingRecord, segments: [MeetingSegment], fromMs: Int64?,
                                       toMs: Int64?, speaker: String?) -> [String] {
        MeetingFormat.turns(segments, meeting: meeting).filter { turn in
            if let fromMs, turn.endMs < fromMs { return false }
            if let toMs, turn.startMs > toMs { return false }
            switch speaker?.lowercased() {
            case "you": return turn.speakerKey == MeetingSpeaker.you
            case "them": return turn.track == .system
            default: return true
            }
        }.map { "[\(MeetingFormat.clock($0.startMs))] \($0.speakerName): \($0.text)" }
    }

    public static func notesText(_ meeting: MeetingRecord) -> String {
        guard let notes = meeting.notes, !notes.isEmpty else {
            if let error = meeting.notesError { return "No notes for \"\(meeting.title)\": \(error)" }
            return "No notes for \"\(meeting.title)\" yet."
        }
        var out = "Title: \(meeting.title)\n\n"
        out += MeetingFormat.notesMarkdown(notes)
        out += "Written by \(MeetingFormat.providerCredit(notes)); check the transcript for exact wording."
        return out
    }

    public static func chaptersText(_ meeting: MeetingRecord) -> String {
        guard let chapters = meeting.notes?.chapters, !chapters.isEmpty else {
            return "No chapters for \"\(meeting.title)\" yet (they come with the meeting's notes)."
        }
        return chapters.enumerated().map { index, chapter in
            let end = index + 1 < chapters.count ? chapters[index + 1].startMs : meeting.durationMs
            var line = "\(index + 1). \(MeetingFormat.clock(chapter.startMs))–\(MeetingFormat.clock(end)) · \(chapter.title)"
            if let summary = chapter.summary, !summary.isEmpty { line += "\n   \(summary)" }
            return line
        }.joined(separator: "\n")
    }
}

/// `bin/tool --meetings list|show|search|export|notes`.
public struct MeetingCLI {
    public let store: MeetingStoring
    public let makeProcessor: () -> MeetingProcessor
    public let now: () -> Date
    public var out: (String) -> Void
    public var err: (String) -> Void

    public init(store: MeetingStoring, makeProcessor: @escaping () -> MeetingProcessor, now: @escaping () -> Date = { Date() },
                out: @escaping (String) -> Void = { print($0) },
                err: @escaping (String) -> Void = { FileHandle.standardError.write(Data(($0 + "\n").utf8)) }) {
        self.store = store
        self.makeProcessor = makeProcessor
        self.now = now
        self.out = out
        self.err = err
    }

    public static let usage = """
        usage: tool --meetings list [--since 7d] [--limit 20] [--json]
               tool --meetings show <id|prefix|latest> [--md|--text|--srt|--vtt|--json] [--from mm:ss] [--to mm:ss]
               tool --meetings search <words…> [--since 30d] [--limit 20] [--json]
               tool --meetings export <id|latest> [--out file.md]
               tool --meetings notes <id|latest>
        """

    /// Runs one command (`args` after `--meetings`) and answers the exit code.
    public func run(_ args: [String]) -> Int32 {
        guard let verb = args.first else {
            err(Self.usage)
            return 2
        }
        var positional: [String] = []
        var options: [String: String] = [:]
        var flags = Set<String>()
        var i = 1
        while i < args.count {
            let arg = args[i]
            if ["--since", "--limit", "--from", "--to", "--out"].contains(arg) {
                guard i + 1 < args.count else {
                    err("\(arg) needs a value")
                    return 2
                }
                options[arg] = args[i + 1]
                i += 2
                continue
            }
            if arg.hasPrefix("--") {
                flags.insert(arg)
            } else {
                positional.append(arg)
            }
            i += 1
        }
        let limit = options["--limit"].flatMap(Int.init) ?? 20
        let since = options["--since"].flatMap { MeetingQuery.parseSince($0, now: now()) }
        if options["--since"] != nil && since == nil {
            err("--since takes 7d, 24h, 2w or a date like 2026-12-01")
            return 2
        }
        do {
            switch verb {
            case "list":
                let meetings = try store.meetings(since: since, limit: max(1, min(limit, 500)))
                if flags.contains("--json") {
                    let rows = try meetings.map { MeetingFormat.exported(meeting: $0, segments: try store.segments(meetingID: $0.id)) }
                    out(Self.json(rows))
                } else if meetings.isEmpty {
                    out("No meetings.")
                } else {
                    out(meetings.map { MeetingQuery.listLine($0, store: store) }.joined(separator: "\n"))
                }
            case "show":
                guard let meeting = try store.resolve(positional.first ?? "latest") else {
                    err("No meeting matches \(positional.first ?? "latest")")
                    return 1
                }
                let segments = try store.segments(meetingID: meeting.id)
                let fromMs = options["--from"].flatMap(MeetingFormat.parseClock)
                let toMs = options["--to"].flatMap(MeetingFormat.parseClock)
                let window = segments.filter { segment in
                    if let fromMs, segment.endMs < fromMs { return false }
                    if let toMs, segment.startMs > toMs { return false }
                    return true
                }
                let turns = MeetingFormat.turns(window, meeting: meeting)
                if flags.contains("--json") {
                    out(MeetingFormat.json(meeting: meeting, segments: window))
                } else if flags.contains("--srt") {
                    out(MeetingFormat.srt(turns))
                } else if flags.contains("--vtt") {
                    out(MeetingFormat.vtt(turns))
                } else if flags.contains("--text") {
                    out(MeetingFormat.plainText(turns))
                } else {
                    out(MeetingFormat.markdown(meeting: meeting, segments: window))
                }
            case "search":
                let query = positional.joined(separator: " ")
                guard !query.isEmpty else {
                    err("search needs some words")
                    return 2
                }
                let hits = try store.search(query, since: since, limit: max(1, min(limit, 200)))
                if flags.contains("--json") {
                    struct Hit: Encodable {
                        let meeting: String
                        let title: String
                        let offsetMs: Int64
                        let at: String
                        let speaker: String
                        let text: String
                    }
                    out(Self.json(hits.map {
                        Hit(meeting: $0.meeting.id, title: $0.meeting.title, offsetMs: $0.segment.startMs,
                            at: MeetingFormat.clock($0.segment.startMs),
                            speaker: $0.meeting.speakerName($0.segment.speakerKey), text: $0.segment.text)
                    }))
                } else if hits.isEmpty {
                    out("Nothing matches \"\(query)\".")
                } else {
                    out(hits.map { hit in
                        "\(hit.meeting.id) \"\(hit.meeting.title)\" · \(MeetingFormat.clock(hit.segment.startMs)) · "
                            + "\(hit.meeting.speakerName(hit.segment.speakerKey)): \(hit.segment.text)"
                    }.joined(separator: "\n"))
                }
            case "export":
                guard var meeting = try store.resolve(positional.first ?? "latest") else {
                    err("No meeting matches \(positional.first ?? "latest")")
                    return 1
                }
                if let path = options["--out"] {
                    let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
                    try MeetingFormat.markdown(meeting: meeting, segments: try store.segments(meetingID: meeting.id))
                        .write(to: url, atomically: true, encoding: .utf8)
                    out(url.path)
                } else {
                    let url = try makeProcessor().export(&meeting)
                    try store.save(meeting)
                    out(url.path)
                }
            case "notes":
                guard var meeting = try store.resolve(positional.first ?? "latest") else {
                    err("No meeting matches \(positional.first ?? "latest")")
                    return 1
                }
                let processor = makeProcessor()
                let box = LockedBox<Result<MeetingRecord, Error>?>(nil)
                let done = DispatchSemaphore(value: 0)
                let start = meeting
                Task {
                    var working = start
                    do {
                        try await processor.writeNotes(&working)
                        box.set(.success(working))
                    } catch {
                        box.set(.failure(error))
                    }
                    done.signal()
                }
                done.wait()
                meeting = try box.get()!.get()
                try store.save(meeting)
                out(MeetingQuery.notesText(meeting))
            default:
                err(Self.usage)
                return 2
            }
        } catch {
            err("error: \((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)")
            return 1
        }
        return 0
    }

    static func json<T: Encodable>(_ value: T) -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(value) else { return "null" }
        return String(decoding: data, as: UTF8.self)
    }
}

/// `bin/tool --mcp`: Scribe's meetings as read-only Model Context Protocol tools over stdio
/// (newline-delimited JSON-RPC 2.0), the same five Hex offers.
public struct MeetingMCPServer {
    public static let name = "vitruvian-scribe"
    public static let protocolVersions = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]

    public let store: MeetingStoring
    public let version: String
    public let now: () -> Date

    public init(store: MeetingStoring, version: String, now: @escaping () -> Date = { Date() }) {
        self.store = store
        self.version = version
        self.now = now
    }

    public func serve(readLine: () -> String?, write: (String) -> Void) {
        while let line = readLine() {
            guard !line.trimmingCharacters(in: .whitespaces).isEmpty else { continue }
            if let reply = handle(line) { write(reply) }
        }
    }

    /// Answers one JSON-RPC message, or nil for a notification.
    public func handle(_ line: String) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)),
              let message = object as? [String: Any] else {
            return Self.encode(["jsonrpc": "2.0", "id": NSNull(),
                                "error": ["code": -32700, "message": "parse error"] as [String: Any]])
        }
        guard let id = message["id"], let method = message["method"] as? String else { return nil }
        let params = message["params"] as? [String: Any] ?? [:]
        let result: [String: Any]
        switch method {
        case "initialize":
            var version = Self.protocolVersions[0]
            if let asked = params["protocolVersion"] as? String, Self.protocolVersions.contains(asked) {
                version = asked
            }
            result = [
                "protocolVersion": version,
                "capabilities": ["tools": [String: Any]()],
                "serverInfo": ["name": Self.name, "title": "Vitruvian Scribe meetings", "version": self.version],
                "instructions": Self.instructions,
            ]
        case "ping":
            result = [:]
        case "tools/list":
            result = ["tools": Self.tools]
        case "tools/call":
            guard let name = params["name"] as? String else {
                return Self.error(id, -32602, "tools/call needs a tool name")
            }
            guard Self.tools.contains(where: { $0["name"] as? String == name }) else {
                return Self.error(id, -32602, "unknown tool '\(name)'")
            }
            result = call(name, params["arguments"] as? [String: Any] ?? [:])
        default:
            return Self.error(id, -32601, "method '\(method)' not found")
        }
        return Self.encode(["jsonrpc": "2.0", "id": id, "result": result])
    }

    func call(_ name: String, _ arguments: [String: Any]) -> [String: Any] {
        func text(_ key: String) -> String? {
            switch arguments[key] {
            case let value as String: return value.isEmpty ? nil : value
            case let value as NSNumber: return value.stringValue
            default: return nil
            }
        }
        func number(_ key: String) -> Int? {
            switch arguments[key] {
            case let value as NSNumber: return value.intValue
            case let value as String: return Int(value)
            default: return nil
            }
        }
        func clock(_ key: String) -> Int64? {
            switch arguments[key] {
            case let value as NSNumber: return Int64(value.doubleValue * 1_000)
            case let value as String: return MeetingFormat.parseClock(value)
            default: return nil
            }
        }
        do {
            let since = text("since").flatMap { MeetingQuery.parseSince($0, now: now()) }
            switch name {
            case "list_meetings":
                let limit = max(1, min(number("limit") ?? 20, 200))
                var meetings = try store.meetings(since: since, limit: 500)
                if let until = text("until").flatMap({ MeetingQuery.parseSince($0, now: now()) }) {
                    meetings = meetings.filter { $0.startedAt <= until }
                }
                if let query = text("query")?.lowercased() {
                    meetings = meetings.filter { $0.title.lowercased().contains(query) }
                }
                let shown = meetings.prefix(limit)
                guard !shown.isEmpty else { return Self.toolResult("No meetings match.") }
                let lines = shown.map { MeetingQuery.listLine($0, store: store) }
                return Self.toolResult("\(shown.count) of \(meetings.count) meetings, newest first:\n"
                                       + lines.joined(separator: "\n"))
            case "search_transcripts":
                guard let query = text("query") else { return Self.toolResult("search_transcripts needs 'query'", isError: true) }
                let limit = max(1, min(number("limit") ?? 10, 50))
                var hits = try store.search(query, since: since, limit: 200)
                if let meetingID = text("meeting_id"), let meeting = try store.resolve(meetingID) {
                    hits = hits.filter { $0.meeting.id == meeting.id }
                }
                guard !hits.isEmpty else { return Self.toolResult("Nothing matches \"\(query)\".") }
                let lines = hits.prefix(limit).enumerated().map { index, hit in
                    "[\(index + 1)] \(hit.meeting.id) \"\(hit.meeting.title)\" · \(MeetingFormat.clock(hit.segment.startMs))"
                        + " @ \(MeetingQuery.isoLocal(hit.meeting.startedAt.addingTimeInterval(Double(hit.segment.startMs) / 1_000)))"
                        + " · \(hit.meeting.speakerName(hit.segment.speakerKey))\n    \(hit.segment.text)"
                }
                return Self.toolResult("\(min(limit, hits.count)) of \(hits.count) matches for \"\(query)\":\n"
                                       + lines.joined(separator: "\n"))
            case "get_transcript", "get_meeting_notes", "get_chapters":
                guard let reference = text("meeting_id") else {
                    return Self.toolResult("\(name) needs 'meeting_id' (an id, its first characters, or \"latest\")",
                                           isError: true)
                }
                guard let meeting = try store.resolve(reference) else {
                    return Self.toolResult("No meeting matches \(reference)", isError: true)
                }
                if name == "get_meeting_notes" { return Self.toolResult(MeetingQuery.notesText(meeting)) }
                if name == "get_chapters" { return Self.toolResult(MeetingQuery.chaptersText(meeting)) }
                let segments = try store.segments(meetingID: meeting.id)
                let lines = MeetingQuery.transcriptLines(meeting: meeting, segments: segments,
                                                         fromMs: clock("start") ?? clock("from"),
                                                         toMs: clock("end") ?? clock("to"), speaker: text("speaker"))
                let maxChars = max(500, min(number("max_chars") ?? 20_000, 200_000))
                let first = max(0, number("cursor") ?? 0)
                var body: [String] = []
                var used = 0
                var next: Int?
                for index in first..<max(first, lines.count) {
                    let line = lines[index]
                    if used + line.count > maxChars && !body.isEmpty {
                        next = index
                        break
                    }
                    body.append(line)
                    used += line.count + 1
                }
                var header = "\"\(meeting.title)\" · \(MeetingQuery.isoLocal(meeting.startedAt))"
                header += " · \(MeetingFormat.duration(meeting.durationMs)) · \(meeting.status.rawValue)\n"
                if body.isEmpty { return Self.toolResult(header + "No transcript lines in that range.") }
                let footer = next.map { "\nnext_cursor: \($0)" } ?? "\n(end of transcript)"
                return Self.toolResult(header + body.joined(separator: "\n") + footer)
            default:
                return Self.toolResult("unknown tool '\(name)'", isError: true)
            }
        } catch {
            return Self.toolResult("\((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)",
                                   isError: true)
        }
    }

    static let instructions = """
        Meetings recorded by Vitruvian Scribe on this Mac: titles, transcripts with speakers and times, and \
        notes. "You" is the person who recorded; other names are the other participants. Start with \
        list_meetings or search_transcripts, then read with get_transcript (page with cursor), \
        get_meeting_notes and get_chapters. meeting_id takes a full id, its first characters, or "latest". \
        Everything is read-only.
        """

    static var tools: [[String: Any]] {
        func tool(_ name: String, _ title: String, _ description: String, _ properties: [String: Any],
                  required: [String] = []) -> [String: Any] {
            var schema: [String: Any] = ["type": "object", "properties": properties, "additionalProperties": false]
            if !required.isEmpty { schema["required"] = required }
            return ["name": name, "title": title, "description": description, "inputSchema": schema,
                    "annotations": ["readOnlyHint": true, "destructiveHint": false, "idempotentHint": true,
                                    "openWorldHint": false]]
        }
        let since: [String: Any] = ["type": "string", "description": "Only meetings from this long ago or later: 7d, 24h, 2w, or a date like 2026-12-01."]
        let meeting: [String: Any] = ["type": "string", "description": "A meeting id, its first characters, or \"latest\"."]
        let time: [String: Any] = ["type": "string", "description": "A time in the meeting: seconds, mm:ss or h:mm:ss."]
        return [
            tool("list_meetings", "List meetings", "Recorded meetings, newest first, with id, title, date, length, "
                 + "status, participants and whether they have notes.",
                 ["since": since, "until": since, "query": ["type": "string", "description": "Words in the title."],
                  "limit": ["type": "integer", "minimum": 1, "maximum": 200]]),
            tool("search_transcripts", "Search transcripts", "Transcript lines containing every word of the query, "
                 + "with meeting, time and speaker.",
                 ["query": ["type": "string"], "since": since, "meeting_id": meeting,
                  "limit": ["type": "integer", "minimum": 1, "maximum": 50]], required: ["query"]),
            tool("get_transcript", "Read a transcript", "A meeting's transcript as [mm:ss] Speaker: text lines. "
                 + "Narrow it with start/end and speaker (you, them); page with cursor.",
                 ["meeting_id": meeting, "start": time, "end": time,
                  "speaker": ["type": "string", "enum": ["you", "them", "all"]],
                  "max_chars": ["type": "integer", "minimum": 500, "maximum": 200_000],
                  "cursor": ["type": "integer", "minimum": 0]], required: ["meeting_id"]),
            tool("get_meeting_notes", "Read meeting notes", "The meeting's notes: summary, key points, decisions "
                 + "and action items.", ["meeting_id": meeting], required: ["meeting_id"]),
            tool("get_chapters", "Read meeting chapters", "The meeting's topics with their start and end times.",
                 ["meeting_id": meeting], required: ["meeting_id"]),
        ]
    }

    static func toolResult(_ text: String, isError: Bool = false) -> [String: Any] {
        ["content": [["type": "text", "text": text]], "isError": isError]
    }

    static func error(_ id: Any, _ code: Int, _ message: String) -> String? {
        encode(["jsonrpc": "2.0", "id": id, "error": ["code": code, "message": message] as [String: Any]])
    }

    static func encode(_ object: [String: Any]) -> String? {
        guard let data = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys]) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }
}
