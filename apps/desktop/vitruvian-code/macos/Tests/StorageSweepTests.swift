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

import XCTest
@testable import VitruvianCodeCore

/// Recorded chat deletes and the sweep that finishes them
/// (`VitruvianCodeStorageSweep`), against real files and a real SQLite index
/// in a throwaway home.
@MainActor
final class StorageSweepTests: XCTestCase {
    private var home = ""
    private var state = ""
    private let files = FileManager.default

    override func setUp() {
        home = NSTemporaryDirectory() + "vitruvian-code-sweep-tests-\(UUID().uuidString)"
        state = home + "/state"
        try? files.createDirectory(atPath: state, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? files.removeItem(atPath: home)
    }

    private let sqlite: VitruvianCodeStorageSweep.Sqlite = { database, sql, readsRows in
        VitruvianCodeEngine.runSqliteProcess(database, sql, readsRows)
    }

    private func run(_ sql: String, on database: String) -> String {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        process.arguments = [database, sql]
        let output = Pipe()
        process.standardOutput = output
        try? process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// agy's data folder with an index holding `rows` (id, folders worked in),
    /// and each row's three files.
    @discardableResult
    private func makeIndex(_ folder: String = ".gemini/antigravity",
                           rows: [(String, [String])]) throws -> (database: String, conversations: String) {
        let data = home + "/" + folder
        let conversations = data + "/conversations"
        try files.createDirectory(atPath: conversations, withIntermediateDirectories: true)
        let database = data + "/conversation_summaries.db"
        var sql = "CREATE TABLE conversation_summaries (conversation_id TEXT PRIMARY KEY, workspace_uris TEXT NOT NULL DEFAULT '[]');"
        for (id, folders) in rows {
            let uris = "[" + folders.map { "\"file://\($0)\"" }.joined(separator: ",") + "]"
            sql += "INSERT INTO conversation_summaries VALUES (\(VitruvianCodeSessionSummary.sqlQuoted(id)), "
                + "\(VitruvianCodeSessionSummary.sqlQuoted(uris)));"
            makeFiles(id, in: conversations)
        }
        _ = run(sql, on: database)
        return (database, conversations)
    }

    private func makeFiles(_ id: String, in conversations: String) {
        for suffix in [".db", ".db-wal", ".db-shm"] {
            files.createFile(atPath: conversations + "/" + id + suffix, contents: Data("x".utf8))
        }
    }

    private func rows(_ database: String) -> [String] {
        run("SELECT conversation_id FROM conversation_summaries ORDER BY conversation_id;", on: database)
            .split(separator: "\n").map(String.init)
    }

    private func names(in folder: String) -> [String] {
        ((try? files.contentsOfDirectory(atPath: folder)) ?? []).sorted()
    }

    private var recordPath: String { VitruvianCodeStorageSweep.pendingDeletesPath(stateDirectory: state) }

    private func record(_ entries: [VitruvianCodeStorageSweep.PendingDelete]) throws {
        try VitruvianCodeStorageSweep.encode(entries).write(toFile: recordPath, atomically: true, encoding: .utf8)
    }

    private func recorded() -> [VitruvianCodeStorageSweep.PendingDelete] {
        VitruvianCodeStorageSweep.decode(try? String(contentsOfFile: recordPath, encoding: .utf8)) ?? []
    }

    private func environment() -> VitruvianCodeEngine.Environment {
        var environment = VitruvianCodeEngine.Environment.live
        environment.home = home
        environment.stateDirectory = state
        return environment
    }

    private func sweep() async -> VitruvianCodeStorageSweep.Report {
        await VitruvianCodeStorageSweep.run(home: home, stateDirectory: state, sqlite: sqlite)
    }

    // MARK: - A delete is recorded first

    /// The delete writes its entry before it touches agy's index, and
    /// clears it once the row and files are gone.
    func testADeleteIsRecordedBeforeTheRowGoesAndClearedAfter() throws {
        let index = try makeIndex(rows: [("live-1", []), ("doomed", [])])
        var env = environment()
        var recordWhenRowWent: [VitruvianCodeStorageSweep.PendingDelete] = []
        let realSqlite = env.runSqlite
        env.runSqlite = { [unowned self] database, sql, reads in
            if sql.hasPrefix("DELETE") { recordWhenRowWent = self.recorded() }
            return realSqlite(database, sql, reads)
        }

        XCTAssertTrue(VitruvianCodeEngine.deleteSession(id: "doomed", provider: .antigravity, environment: env))

        XCTAssertEqual(recordWhenRowWent, [.init(id: "doomed", index: index.database)], "recorded before the row went")
        XCTAssertEqual(recorded(), [], "cleared after")
        XCTAssertEqual(rows(index.database), ["live-1"])
        XCTAssertEqual(names(in: index.conversations), ["live-1.db", "live-1.db-shm", "live-1.db-wal"])
    }

    /// agy can index one chat in both of its data folders (seen on
    /// 2026-11-30: the desktop app's index and the CLI's both held the
    /// chat, and its files were in the CLI's folder). A delete takes the row
    /// and the files out of every folder, not only the first.
    func testADeleteCoversEveryAgyDataFolder() throws {
        let desktop = try makeIndex(".gemini/antigravity", rows: [("live-1", []), ("doomed", [])])
        let cli = try makeIndex(".gemini/antigravity-cli", rows: [("live-2", []), ("doomed", [])])

        XCTAssertTrue(VitruvianCodeEngine.deleteSession(id: "doomed", provider: .antigravity, environment: environment()))

        XCTAssertEqual(rows(desktop.database), ["live-1"])
        XCTAssertEqual(rows(cli.database), ["live-2"], "the CLI's index row goes too")
        XCTAssertEqual(names(in: desktop.conversations), ["live-1.db", "live-1.db-shm", "live-1.db-wal"])
        XCTAssertEqual(names(in: cli.conversations), ["live-2.db", "live-2.db-shm", "live-2.db-wal"],
                       "the CLI's conversation files go too")
        XCTAssertEqual(recorded(), [])
    }

    /// If one folder's index is locked, the other is still deleted, and the
    /// locked one stays in the record for the sweep to finish.
    func testALockedSecondIndexIsLeftForTheSweep() async throws {
        let desktop = try makeIndex(".gemini/antigravity", rows: [("doomed", [])])
        let cli = try makeIndex(".gemini/antigravity-cli", rows: [("doomed", [])])
        var env = environment()
        let realSqlite = env.runSqlite
        env.runSqlite = { database, sql, reads in
            sql.hasPrefix("DELETE") && database == cli.database ? nil : realSqlite(database, sql, reads)
        }

        XCTAssertTrue(VitruvianCodeEngine.deleteSession(id: "doomed", provider: .antigravity, environment: env))
        XCTAssertEqual(rows(desktop.database), [])
        XCTAssertEqual(rows(cli.database), ["doomed"])
        XCTAssertEqual(recorded(), [.init(id: "doomed", index: cli.database)])

        let report = await sweep()

        XCTAssertEqual(report.finishedDeletes, ["doomed"])
        XCTAssertEqual(rows(cli.database), [])
        XCTAssertEqual(names(in: cli.conversations), [])
        XCTAssertEqual(recorded(), [])
    }

    /// With no record written, nothing is deleted.
    func testADeleteThatCannotBeRecordedDeletesNothing() throws {
        let index = try makeIndex(rows: [("doomed", [])])
        var env = environment()
        env.writePrivateFile = { _, _ in false }

        XCTAssertFalse(VitruvianCodeEngine.deleteSession(id: "doomed", provider: .antigravity, environment: env))
        XCTAssertEqual(rows(index.database), ["doomed"])
        XCTAssertEqual(names(in: index.conversations).count, 3)
    }

    // MARK: - An interrupted delete, at each step, is finished

    /// Stopped after step 1 (recorded, row and files still there).
    func testStoppedAfterRecordingIsFinished() async throws {
        let index = try makeIndex(rows: [("live-1", []), ("doomed", [])])
        try record([.init(id: "doomed", index: index.database)])

        let report = await sweep()

        XCTAssertEqual(report.finishedDeletes, ["doomed"])
        XCTAssertEqual(rows(index.database), ["live-1"])
        XCTAssertEqual(names(in: index.conversations), ["live-1.db", "live-1.db-shm", "live-1.db-wal"])
        XCTAssertEqual(recorded(), [])
    }

    /// Stopped after step 2, for real: the delete records, takes the row
    /// out, and the app goes before the files and the entry.
    func testStoppedAfterTheRowWentIsFinished() async throws {
        let index = try makeIndex(rows: [("live-1", []), ("doomed", [])])
        var env = environment()
        env.removeFile = { _ in }                 // the app stopped here...
        var writes = 0
        let realWrite = env.writePrivateFile
        env.writePrivateFile = { path, text in    // ...so the entry is never cleared
            writes += 1
            return writes == 1 ? realWrite(path, text) : false
        }
        XCTAssertTrue(VitruvianCodeEngine.deleteSession(id: "doomed", provider: .antigravity, environment: env))
        XCTAssertEqual(rows(index.database), ["live-1"])
        XCTAssertTrue(names(in: index.conversations).contains("doomed.db"), "the files were left behind")
        XCTAssertEqual(recorded().map(\.id), ["doomed"])

        let report = await sweep()

        XCTAssertEqual(report.finishedDeletes, ["doomed"])
        XCTAssertEqual(names(in: index.conversations), ["live-1.db", "live-1.db-shm", "live-1.db-wal"])
        XCTAssertEqual(recorded(), [])
    }

    /// Stopped after step 3 (row and files gone, entry still there).
    func testStoppedBeforeTheEntryWasClearedIsFinished() async throws {
        let index = try makeIndex(rows: [("live-1", [])])
        try record([.init(id: "doomed", index: index.database)])

        let report = await sweep()

        XCTAssertEqual(report.finishedDeletes, ["doomed"])
        XCTAssertEqual(recorded(), [])
        XCTAssertEqual(rows(index.database), ["live-1"])
    }

    /// A locked index keeps the entry for the next sweep and removes no file.
    func testALockedIndexKeepsTheEntryForLater() async throws {
        let index = try makeIndex(rows: [("doomed", [])])
        try record([.init(id: "doomed", index: index.database)])

        let report = await VitruvianCodeStorageSweep.run(home: home, stateDirectory: state,
                                                         sqlite: { _, _, _ in nil })

        XCTAssertEqual(report.finishedDeletes, [])
        XCTAssertEqual(names(in: index.conversations).count, 3)
        XCTAssertEqual(recorded().map(\.id), ["doomed"])
    }

    // MARK: - Nothing unrecorded is removed

    /// A file no index row names but no recorded delete covers either (it
    /// may be agy's own) is reported, never removed.
    func testAnUnrecordedOrphanIsReportedNotRemoved() async throws {
        let index = try makeIndex(rows: [("live-1", [])])
        makeFiles("stray-1", in: index.conversations)

        let report = await sweep()

        XCTAssertEqual(report.removedFiles, [])
        XCTAssertEqual(report.unrecordedOrphanFiles.map { ($0 as NSString).lastPathComponent },
                       ["stray-1.db", "stray-1.db-shm", "stray-1.db-wal"])
        XCTAssertEqual(names(in: index.conversations).count, 6, "every file is still there")
    }

    /// An entry that names a file outside agy's indexes, or an id that is
    /// not a plain name, is ignored.
    func testAnEntryOutsideAgysIndexesIsIgnored() async throws {
        let index = try makeIndex(rows: [("live-1", [])])
        let elsewhere = home + "/elsewhere"
        try files.createDirectory(atPath: elsewhere + "/conversations", withIntermediateDirectories: true)
        makeFiles("victim", in: elsewhere + "/conversations")
        try record([.init(id: "victim", index: elsewhere + "/conversation_summaries.db"),
                    .init(id: "../live-1", index: index.database)])

        let report = await sweep()

        XCTAssertEqual(report.finishedDeletes, [])
        XCTAssertEqual(names(in: elsewhere + "/conversations").count, 3)
        XCTAssertEqual(names(in: index.conversations).count, 3)
    }

    /// A chat worktree no chat uses is reported, and kept, as T3 Code's
    /// `reportOrphanWorktrees` does. One a chat uses, a new one, and a
    /// worktree that is not a chat's are not reported.
    func testOrphanChatWorktreesAreReportedButKept() async throws {
        let repository = home + "/repo"
        let root = repository + "-worktrees"
        let twoHoursAgo = Date().addingTimeInterval(-2 * 60 * 60)
        for name in ["antigravity-cli-chat-3", "antigravity-cli-chat-4", "antigravity-cli-chat-5",
                     "claude-code-chat-6", "fix-auth"] {
            try files.createDirectory(atPath: root + "/" + name, withIntermediateDirectories: true)
            if name != "antigravity-cli-chat-5" {
                try files.setAttributes([.modificationDate: twoHoursAgo], ofItemAtPath: root + "/" + name)
            }
        }
        let used = (root + "/antigravity-cli-chat-4" as NSString).standardizingPath
        try makeIndex(rows: [("live-1", [used])])

        let report = await VitruvianCodeStorageSweep.run(
            home: home, stateDirectory: state, liveWorktrees: [root + "/claude-code-chat-6"], sqlite: sqlite)

        XCTAssertEqual(report.orphanWorktrees.map { ($0 as NSString).lastPathComponent }, ["antigravity-cli-chat-3"])
        XCTAssertTrue(files.fileExists(atPath: root + "/antigravity-cli-chat-3"), "reported, never removed")
    }
}
