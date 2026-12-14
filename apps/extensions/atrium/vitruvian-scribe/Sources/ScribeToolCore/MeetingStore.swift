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
import SQLite3

/// Where meetings live: their database and one folder of audio per meeting.
public protocol MeetingStoring: AnyObject, Sendable {
    var folder: URL { get }
    func save(_ meeting: MeetingRecord) throws
    func meeting(id: String) throws -> MeetingRecord?
    /// Newest first.
    func meetings(since: Date?, limit: Int) throws -> [MeetingRecord]
    @discardableResult
    func appendSegment(meetingID: String, _ segment: NewMeetingSegment) throws -> MeetingSegment
    /// Ordered by start time.
    func segments(meetingID: String) throws -> [MeetingSegment]
    /// Writes each segment's speaker, echo flag and text back by id.
    func updateSegments(_ segments: [MeetingSegment]) throws
    func replaceSegments(meetingID: String, with segments: [NewMeetingSegment]) throws
    /// Segments whose text holds every word of `query`, newest meetings first.
    func search(_ query: String, since: Date?, limit: Int) throws -> [MeetingSearchHit]
    func deleteMeeting(id: String) throws
}

extension MeetingStoring {
    /// A meeting by full id, unique id prefix, or "latest".
    public func resolve(_ reference: String) throws -> MeetingRecord? {
        let ref = reference.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if ref.isEmpty || ref == "latest" || ref == "last" {
            return try meetings(since: nil, limit: 1).first
        }
        if let exact = try meeting(id: ref) { return exact }
        let matches = try meetings(since: nil, limit: 10_000).filter { $0.id.hasPrefix(ref) }
        return matches.count == 1 ? matches[0] : nil
    }

    public func audioFolder(for meetingID: String) -> URL {
        folder.appendingPathComponent("audio", isDirectory: true).appendingPathComponent(meetingID, isDirectory: true)
    }

    public func audioURL(_ relative: String?) -> URL? {
        guard let relative, !relative.isEmpty else { return nil }
        return folder.appendingPathComponent(relative)
    }
}

/// `meetings/meetings.sqlite`: one row per meeting (its record as JSON) and one per segment.
public final class SQLiteMeetingStore: MeetingStoring, @unchecked Sendable {
    public let folder: URL
    private let lock = NSLock()
    private var db: OpaquePointer?

    private static let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)

    /// The default location under Scribe's data folder.
    public static func folder(inDataFolder dataFolder: URL) -> URL {
        dataFolder.appendingPathComponent("meetings", isDirectory: true)
    }

    public init(folder: URL) throws {
        self.folder = folder
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: 0o700])
        let url = folder.appendingPathComponent("meetings.sqlite")
        var handle: OpaquePointer?
        let rc = sqlite3_open_v2(url.path, &handle,
                                 SQLITE_OPEN_CREATE | SQLITE_OPEN_READWRITE | SQLITE_OPEN_FULLMUTEX, nil)
        guard rc == SQLITE_OK, let handle else {
            let msg = handle.flatMap { String(cString: sqlite3_errmsg($0)) } ?? "sqlite3_open_v2 failed"
            if let handle { sqlite3_close(handle) }
            throw Self.error(Int(rc), msg)
        }
        db = handle
        sqlite3_busy_timeout(handle, 5_000)
        try exec("""
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS meetings (
                id TEXT PRIMARY KEY,
                started_at REAL NOT NULL,
                record TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_meetings_started ON meetings(started_at DESC);
            CREATE TABLE IF NOT EXISTS segments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                meeting_id TEXT NOT NULL,
                track TEXT NOT NULL,
                start_ms INTEGER NOT NULL,
                end_ms INTEGER NOT NULL,
                speaker TEXT,
                echo INTEGER NOT NULL DEFAULT 0,
                text TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_segments_meeting ON segments(meeting_id, start_ms);
            """)
    }

    deinit {
        if let db { sqlite3_close(db) }
    }

    // MARK: Meetings

    public func save(_ meeting: MeetingRecord) throws {
        let json = try Self.encode(meeting)
        try lock.withLock {
            let stmt = try prepare("""
                INSERT INTO meetings (id, started_at, record) VALUES (?, ?, ?)
                ON CONFLICT(id) DO UPDATE SET started_at = excluded.started_at, record = excluded.record;
                """)
            defer { sqlite3_finalize(stmt) }
            bind(stmt, 1, meeting.id)
            sqlite3_bind_double(stmt, 2, meeting.startedAt.timeIntervalSince1970)
            bind(stmt, 3, json)
            try step(stmt)
        }
    }

    public func meeting(id: String) throws -> MeetingRecord? {
        try lock.withLock {
            let stmt = try prepare("SELECT record FROM meetings WHERE id = ?;")
            defer { sqlite3_finalize(stmt) }
            bind(stmt, 1, id)
            guard sqlite3_step(stmt) == SQLITE_ROW else { return nil }
            return Self.decode(column(stmt, 0))
        }
    }

    public func meetings(since: Date?, limit: Int) throws -> [MeetingRecord] {
        try lock.withLock {
            let stmt = try prepare("""
                SELECT record FROM meetings WHERE started_at >= ? ORDER BY started_at DESC LIMIT ?;
                """)
            defer { sqlite3_finalize(stmt) }
            sqlite3_bind_double(stmt, 1, since?.timeIntervalSince1970 ?? -1)
            sqlite3_bind_int(stmt, 2, Int32(max(1, min(limit, 100_000))))
            var out: [MeetingRecord] = []
            while sqlite3_step(stmt) == SQLITE_ROW {
                if let record = Self.decode(column(stmt, 0)) { out.append(record) }
            }
            return out
        }
    }

    public func deleteMeeting(id: String) throws {
        try lock.withLock {
            try execUnlocked("BEGIN IMMEDIATE;")
            do {
                for sql in ["DELETE FROM segments WHERE meeting_id = ?;", "DELETE FROM meetings WHERE id = ?;"] {
                    let stmt = try prepare(sql)
                    defer { sqlite3_finalize(stmt) }
                    bind(stmt, 1, id)
                    try step(stmt)
                }
                try execUnlocked("COMMIT;")
            } catch {
                try? execUnlocked("ROLLBACK;")
                throw error
            }
        }
    }

    // MARK: Segments

    @discardableResult
    public func appendSegment(meetingID: String, _ segment: NewMeetingSegment) throws -> MeetingSegment {
        try lock.withLock {
            try insertUnlocked(meetingID: meetingID, segment)
        }
    }

    private func insertUnlocked(meetingID: String, _ segment: NewMeetingSegment) throws -> MeetingSegment {
        let stmt = try prepare("""
            INSERT INTO segments (meeting_id, track, start_ms, end_ms, speaker, echo, text)
            VALUES (?, ?, ?, ?, ?, ?, ?);
            """)
        defer { sqlite3_finalize(stmt) }
        bind(stmt, 1, meetingID)
        bind(stmt, 2, segment.track.rawValue)
        sqlite3_bind_int64(stmt, 3, segment.startMs)
        sqlite3_bind_int64(stmt, 4, segment.endMs)
        bind(stmt, 5, segment.speaker)
        sqlite3_bind_int(stmt, 6, segment.isEcho ? 1 : 0)
        bind(stmt, 7, segment.text)
        try step(stmt)
        return MeetingSegment(id: sqlite3_last_insert_rowid(db), meetingID: meetingID, track: segment.track,
                              startMs: segment.startMs, endMs: segment.endMs, text: segment.text,
                              speaker: segment.speaker, isEcho: segment.isEcho)
    }

    public func segments(meetingID: String) throws -> [MeetingSegment] {
        try lock.withLock {
            let stmt = try prepare("""
                SELECT id, meeting_id, track, start_ms, end_ms, speaker, echo, text
                FROM segments WHERE meeting_id = ? ORDER BY start_ms, id;
                """)
            defer { sqlite3_finalize(stmt) }
            bind(stmt, 1, meetingID)
            var out: [MeetingSegment] = []
            while sqlite3_step(stmt) == SQLITE_ROW {
                out.append(segmentRow(stmt))
            }
            return out
        }
    }

    public func updateSegments(_ segments: [MeetingSegment]) throws {
        guard !segments.isEmpty else { return }
        try lock.withLock {
            try execUnlocked("BEGIN IMMEDIATE;")
            do {
                for segment in segments {
                    let stmt = try prepare("UPDATE segments SET speaker = ?, echo = ?, text = ? WHERE id = ?;")
                    defer { sqlite3_finalize(stmt) }
                    bind(stmt, 1, segment.speaker)
                    sqlite3_bind_int(stmt, 2, segment.isEcho ? 1 : 0)
                    bind(stmt, 3, segment.text)
                    sqlite3_bind_int64(stmt, 4, segment.id)
                    try step(stmt)
                }
                try execUnlocked("COMMIT;")
            } catch {
                try? execUnlocked("ROLLBACK;")
                throw error
            }
        }
    }

    public func replaceSegments(meetingID: String, with segments: [NewMeetingSegment]) throws {
        try lock.withLock {
            try execUnlocked("BEGIN IMMEDIATE;")
            do {
                let stmt = try prepare("DELETE FROM segments WHERE meeting_id = ?;")
                bind(stmt, 1, meetingID)
                do {
                    try step(stmt)
                } catch {
                    sqlite3_finalize(stmt)
                    throw error
                }
                sqlite3_finalize(stmt)
                for segment in segments {
                    _ = try insertUnlocked(meetingID: meetingID, segment)
                }
                try execUnlocked("COMMIT;")
            } catch {
                try? execUnlocked("ROLLBACK;")
                throw error
            }
        }
    }

    public func search(_ query: String, since: Date?, limit: Int) throws -> [MeetingSearchHit] {
        let words = query.lowercased()
            .components(separatedBy: CharacterSet.alphanumerics.inverted)
            .filter { !$0.isEmpty }
        guard !words.isEmpty else { return [] }
        let rows: [(MeetingSegment, MeetingRecord)] = try lock.withLock {
            var sql = """
                SELECT s.id, s.meeting_id, s.track, s.start_ms, s.end_ms, s.speaker, s.echo, s.text, m.record
                FROM segments s JOIN meetings m ON m.id = s.meeting_id
                WHERE s.echo = 0 AND m.started_at >= ?
                """
            for _ in words { sql += " AND lower(s.text) LIKE ? ESCAPE '\\'" }
            sql += " ORDER BY m.started_at DESC, s.start_ms LIMIT ?;"
            let stmt = try prepare(sql)
            defer { sqlite3_finalize(stmt) }
            sqlite3_bind_double(stmt, 1, since?.timeIntervalSince1970 ?? -1)
            var index: Int32 = 2
            for word in words {
                bind(stmt, index, "%" + Self.likeEscaped(word) + "%")
                index += 1
            }
            sqlite3_bind_int(stmt, index, Int32(max(1, min(limit, 1_000))))
            var out: [(MeetingSegment, MeetingRecord)] = []
            while sqlite3_step(stmt) == SQLITE_ROW {
                if let record = Self.decode(column(stmt, 8)) {
                    out.append((segmentRow(stmt), record))
                }
            }
            return out
        }
        return rows.map { MeetingSearchHit(meeting: $0.1, segment: $0.0) }
    }

    // MARK: SQLite plumbing (call with `lock` held)

    static func likeEscaped(_ text: String) -> String {
        var out = ""
        for ch in text {
            if ch == "%" || ch == "_" || ch == "\\" { out.append("\\") }
            out.append(ch)
        }
        return out
    }

    private func segmentRow(_ stmt: OpaquePointer) -> MeetingSegment {
        MeetingSegment(
            id: sqlite3_column_int64(stmt, 0),
            meetingID: column(stmt, 1),
            track: MeetingTrack(rawValue: column(stmt, 2)) ?? .system,
            startMs: sqlite3_column_int64(stmt, 3),
            endMs: sqlite3_column_int64(stmt, 4),
            text: column(stmt, 7),
            speaker: sqlite3_column_type(stmt, 5) == SQLITE_NULL ? nil : column(stmt, 5),
            isEcho: sqlite3_column_int(stmt, 6) != 0
        )
    }

    private func column(_ stmt: OpaquePointer, _ index: Int32) -> String {
        sqlite3_column_text(stmt, index).map { String(cString: $0) } ?? ""
    }

    private func bind(_ stmt: OpaquePointer, _ index: Int32, _ value: String?) {
        if let value {
            sqlite3_bind_text(stmt, index, value, -1, Self.transient)
        } else {
            sqlite3_bind_null(stmt, index)
        }
    }

    private func prepare(_ sql: String) throws -> OpaquePointer {
        guard let db else { throw Self.error(Int(SQLITE_MISUSE), "meetings database is closed") }
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
            throw Self.error(Int(sqlite3_errcode(db)), String(cString: sqlite3_errmsg(db)))
        }
        return stmt
    }

    private func step(_ stmt: OpaquePointer) throws {
        let rc = sqlite3_step(stmt)
        guard rc == SQLITE_DONE || rc == SQLITE_ROW else {
            let msg = db.map { String(cString: sqlite3_errmsg($0)) } ?? "sqlite3_step failed"
            throw Self.error(Int(rc), msg)
        }
    }

    private func exec(_ sql: String) throws {
        try lock.withLock { try execUnlocked(sql) }
    }

    private func execUnlocked(_ sql: String) throws {
        guard let db else { throw Self.error(Int(SQLITE_MISUSE), "meetings database is closed") }
        var errMsg: UnsafeMutablePointer<CChar>?
        let rc = sqlite3_exec(db, sql, nil, nil, &errMsg)
        if rc != SQLITE_OK {
            let text = errMsg.map { String(cString: $0) } ?? "sqlite3_exec failed"
            if let errMsg { sqlite3_free(errMsg) }
            throw Self.error(Int(rc), text)
        }
    }

    private static func error(_ code: Int, _ message: String) -> NSError {
        NSError(domain: "VitruvianScribe.Meetings", code: code, userInfo: [NSLocalizedDescriptionKey: message])
    }

    private static func encode(_ meeting: MeetingRecord) throws -> String {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .millisecondsSince1970
        encoder.outputFormatting = [.sortedKeys]
        return String(decoding: try encoder.encode(meeting), as: UTF8.self)
    }

    private static func decode(_ json: String) -> MeetingRecord? {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .millisecondsSince1970
        return try? decoder.decode(MeetingRecord.self, from: Data(json.utf8))
    }
}

extension FileManager {
    /// Moves `url` to the Trash, where the person can still get it back. Only macOS has a
    /// Trash; elsewhere this throws instead of deleting.
    func trash(_ url: URL) throws {
        #if os(macOS)
        try trashItem(at: url, resultingItemURL: nil)
        #else
        throw CocoaError(.featureUnsupported)
        #endif
    }
}
