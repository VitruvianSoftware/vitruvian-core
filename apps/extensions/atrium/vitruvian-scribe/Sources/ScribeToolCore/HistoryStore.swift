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

/// A saved dictation transcript entry.
public struct TranscriptEntry: Equatable, Identifiable, Sendable {
    public let id: Int64
    public let createdAt: Date
    public let modelID: String
    public let durationMs: Int
    public let text: String

    public init(id: Int64, createdAt: Date, modelID: String, durationMs: Int, text: String) {
        self.id = id
        self.createdAt = createdAt
        self.modelID = modelID
        self.durationMs = durationMs
        self.text = text
    }
}

public protocol TranscriptStoring: Sendable {
    @discardableResult
    func append(text: String, modelID: String, durationMs: Int, at date: Date) throws -> TranscriptEntry
    func recent(limit: Int) throws -> [TranscriptEntry]
    func latest() throws -> TranscriptEntry?
    func delete(id: Int64) throws
    func clear() throws
}

/// Local SQLite transcript history stored in `<dataFolder>/history.sqlite`.
public final class SQLiteHistoryStore: TranscriptStoring, @unchecked Sendable {
    private let dbURL: URL
    private let maxEntries: Int
    private let lock = NSLock()
    private var db: OpaquePointer?

    private static let sqliteTransient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)

    public init(databaseURL: URL, maxEntries: Int = 200) throws {
        self.dbURL = databaseURL
        self.maxEntries = max(1, maxEntries)
        try FileManager.default.createDirectory(at: databaseURL.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        var handle: OpaquePointer?
        let rc = sqlite3_open_v2(databaseURL.path, &handle,
                                 SQLITE_OPEN_CREATE | SQLITE_OPEN_READWRITE | SQLITE_OPEN_FULLMUTEX, nil)
        guard rc == SQLITE_OK, let handle else {
            let msg = handle.flatMap { String(cString: sqlite3_errmsg($0)) } ?? "sqlite3_open_v2 failed"
            if let handle { sqlite3_close(handle) }
            throw NSError(domain: "VitruvianScribe.SQLite", code: Int(rc),
                          userInfo: [NSLocalizedDescriptionKey: msg])
        }
        self.db = handle
        try execute("""
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS transcripts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at REAL NOT NULL,
                model_id TEXT NOT NULL,
                duration_ms INTEGER NOT NULL,
                text TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_transcripts_created ON transcripts(created_at DESC);
            """)
    }

    deinit {
        if let db {
            sqlite3_close(db)
        }
    }

    @discardableResult
    public func append(text: String, modelID: String, durationMs: Int, at date: Date = Date()) throws -> TranscriptEntry {
        try lock.withLock {
            guard let db else { throw closedError() }
            let sql = "INSERT INTO transcripts (created_at, model_id, duration_ms, text) VALUES (?, ?, ?, ?);"
            var stmt: OpaquePointer?
            guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
                throw lastError(db)
            }
            defer { sqlite3_finalize(stmt) }
            sqlite3_bind_double(stmt, 1, date.timeIntervalSince1970)
            sqlite3_bind_text(stmt, 2, modelID, -1, Self.sqliteTransient)
            sqlite3_bind_int(stmt, 3, Int32(durationMs))
            sqlite3_bind_text(stmt, 4, text, -1, Self.sqliteTransient)
            guard sqlite3_step(stmt) == SQLITE_DONE else {
                throw lastError(db)
            }
            let rowID = sqlite3_last_insert_rowid(db)

            // Prune oldest entries beyond maxEntries.
            let pruneSQL = """
                DELETE FROM transcripts WHERE id NOT IN (
                    SELECT id FROM transcripts ORDER BY id DESC LIMIT ?
                );
                """
            var pruneStmt: OpaquePointer?
            if sqlite3_prepare_v2(db, pruneSQL, -1, &pruneStmt, nil) == SQLITE_OK, let pruneStmt {
                sqlite3_bind_int(pruneStmt, 1, Int32(maxEntries))
                _ = sqlite3_step(pruneStmt)
                sqlite3_finalize(pruneStmt)
            }

            return TranscriptEntry(id: rowID, createdAt: date, modelID: modelID,
                                   durationMs: durationMs, text: text)
        }
    }

    public func recent(limit: Int = 20) throws -> [TranscriptEntry] {
        try lock.withLock {
            guard let db else { throw closedError() }
            let sql = """
                SELECT id, created_at, model_id, duration_ms, text
                FROM transcripts
                ORDER BY id DESC
                LIMIT ?;
                """
            var stmt: OpaquePointer?
            guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
                throw lastError(db)
            }
            defer { sqlite3_finalize(stmt) }
            sqlite3_bind_int(stmt, 1, Int32(max(1, limit)))
            var entries: [TranscriptEntry] = []
            while sqlite3_step(stmt) == SQLITE_ROW {
                let id = sqlite3_column_int64(stmt, 0)
                let ts = sqlite3_column_double(stmt, 1)
                let model = sqlite3_column_text(stmt, 2).map { String(cString: $0) } ?? ""
                let duration = Int(sqlite3_column_int(stmt, 3))
                let text = sqlite3_column_text(stmt, 4).map { String(cString: $0) } ?? ""
                entries.append(TranscriptEntry(id: id, createdAt: Date(timeIntervalSince1970: ts),
                                               modelID: model, durationMs: duration, text: text))
            }
            return entries
        }
    }

    public func latest() throws -> TranscriptEntry? {
        try recent(limit: 1).first
    }

    public func delete(id: Int64) throws {
        try lock.withLock {
            guard let db else { throw closedError() }
            let sql = "DELETE FROM transcripts WHERE id = ?;"
            var stmt: OpaquePointer?
            guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
                throw lastError(db)
            }
            defer { sqlite3_finalize(stmt) }
            sqlite3_bind_int64(stmt, 1, id)
            guard sqlite3_step(stmt) == SQLITE_DONE else {
                throw lastError(db)
            }
        }
    }

    public func clear() throws {
        try lock.withLock {
            try executeUnlocked("DELETE FROM transcripts;")
        }
    }

    private func execute(_ sql: String) throws {
        try lock.withLock {
            try executeUnlocked(sql)
        }
    }

    private func executeUnlocked(_ sql: String) throws {
        guard let db else { throw closedError() }
        var errMsg: UnsafeMutablePointer<CChar>?
        let rc = sqlite3_exec(db, sql, nil, nil, &errMsg)
        if rc != SQLITE_OK {
            let text = errMsg.map { String(cString: $0) } ?? "sqlite3_exec failed"
            if let errMsg { sqlite3_free(errMsg) }
            throw NSError(domain: "VitruvianScribe.SQLite", code: Int(rc),
                          userInfo: [NSLocalizedDescriptionKey: text])
        }
    }

    private func lastError(_ db: OpaquePointer) -> NSError {
        NSError(domain: "VitruvianScribe.SQLite", code: Int(sqlite3_errcode(db)),
                userInfo: [NSLocalizedDescriptionKey: String(cString: sqlite3_errmsg(db))])
    }

    private func closedError() -> NSError {
        NSError(domain: "VitruvianScribe.SQLite", code: Int(SQLITE_MISUSE),
                userInfo: [NSLocalizedDescriptionKey: "SQLite connection closed"])
    }
}
