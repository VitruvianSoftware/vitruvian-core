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

/// The sweep that finishes a chat delete cut short (`VitruvianCodeStorageSweep`),
/// against real files and a real SQLite index in a throwaway home.
@MainActor
final class StorageSweepTests: XCTestCase {
    private var home = ""
    private let files = FileManager.default
    private let twoHoursAgo = Date().addingTimeInterval(-2 * 60 * 60)

    override func setUp() {
        home = NSTemporaryDirectory() + "vitruvian-code-sweep-tests-\(UUID().uuidString)"
        try? files.createDirectory(atPath: home, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? files.removeItem(atPath: home)
    }

    private let sqlite: VitruvianCodeStorageSweep.Sqlite = { database, sql, readsRows in
        VitruvianCodeEngine.runSqliteProcess(database, sql, readsRows)
    }

    private func run(_ sql: String, on database: String) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        process.arguments = [database, sql]
        process.standardOutput = FileHandle.nullDevice
        try? process.run()
        process.waitUntilExit()
    }

    /// agy's data folder with an index holding `rows` (id, folders worked in).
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
        }
        run(sql, on: database)
        return (database, conversations)
    }

    /// A conversation's three files, last changed at `modified`.
    private func makeConversationFiles(_ id: String, in conversations: String, modified: Date) {
        for suffix in [".db", ".db-wal", ".db-shm"] {
            let path = conversations + "/" + id + suffix
            files.createFile(atPath: path, contents: Data("x".utf8))
            try? files.setAttributes([.modificationDate: modified], ofItemAtPath: path)
        }
    }

    private func names(in folder: String) -> [String] {
        ((try? files.contentsOfDirectory(atPath: folder)) ?? []).sorted()
    }

    /// The delete was cut short after the row went: the files are left.
    /// The sweep removes them, and the live chat's files are untouched.
    func testAnInterruptedDeleteIsFinishedByTheSweep() async throws {
        let index = try makeIndex(rows: [("live-1", [])])
        makeConversationFiles("live-1", in: index.conversations, modified: twoHoursAgo)
        makeConversationFiles("gone-1", in: index.conversations, modified: twoHoursAgo)

        let report = await VitruvianCodeStorageSweep.run(home: home, sqlite: sqlite)

        XCTAssertEqual(names(in: index.conversations), ["live-1.db", "live-1.db-shm", "live-1.db-wal"])
        XCTAssertEqual(report.removedFiles.map { ($0 as NSString).lastPathComponent },
                       ["gone-1.db", "gone-1.db-shm", "gone-1.db-wal"])
    }

    /// The real delete, stopped between its two steps: the row is taken
    /// out but the app goes before the files are removed. The next sweep
    /// leaves nothing of that chat, and the other chat is as it was.
    func testADeleteStoppedBeforeItsFilesLeavesNothingAfterTheSweep() async throws {
        let index = try makeIndex(rows: [("keep-1", []), ("doomed", [])])
        makeConversationFiles("keep-1", in: index.conversations, modified: twoHoursAgo)
        makeConversationFiles("doomed", in: index.conversations, modified: twoHoursAgo)
        var environment = VitruvianCodeEngine.Environment.live
        environment.home = home
        environment.removeFile = { _ in }   // the app stopped here

        XCTAssertTrue(VitruvianCodeEngine.deleteSession(id: "doomed", provider: .antigravity,
                                                         environment: environment))
        XCTAssertTrue(names(in: index.conversations).contains("doomed.db"), "the files were left behind")

        _ = await VitruvianCodeStorageSweep.run(home: home, sqlite: sqlite)

        XCTAssertEqual(names(in: index.conversations), ["keep-1.db", "keep-1.db-shm", "keep-1.db-wal"])
    }

    /// A conversation agy is creating right now may have its files before
    /// its row: files changed within the grace period are left.
    func testRecentFilesWithNoRowAreLeftAlone() async throws {
        let index = try makeIndex(rows: [("live-1", [])])
        makeConversationFiles("live-1", in: index.conversations, modified: twoHoursAgo)
        makeConversationFiles("new-1", in: index.conversations, modified: Date())

        let report = await VitruvianCodeStorageSweep.run(home: home, sqlite: sqlite)

        XCTAssertEqual(report.removedFiles, [])
        XCTAssertTrue(names(in: index.conversations).contains("new-1.db"))
    }

    /// A conversation named in either of agy's indexes is kept, wherever
    /// its files are.
    func testAConversationNamedByTheOtherIndexIsKept() async throws {
        let first = try makeIndex(rows: [("a-1", [])])
        try makeIndex(".gemini/antigravity-cli", rows: [("b-1", [])])
        makeConversationFiles("a-1", in: first.conversations, modified: twoHoursAgo)
        makeConversationFiles("b-1", in: first.conversations, modified: twoHoursAgo)

        let report = await VitruvianCodeStorageSweep.run(home: home, sqlite: sqlite)

        XCTAssertEqual(report.removedFiles, [])
        XCTAssertEqual(names(in: first.conversations).count, 6)
    }

    /// An index that cannot be read is not an empty one: nothing goes.
    func testAnUnreadableIndexRemovesNothing() async throws {
        let data = home + "/.gemini/antigravity"
        try files.createDirectory(atPath: data + "/conversations", withIntermediateDirectories: true)
        try "not a database".write(toFile: data + "/conversation_summaries.db", atomically: true, encoding: .utf8)
        makeConversationFiles("gone-1", in: data + "/conversations", modified: twoHoursAgo)

        let report = await VitruvianCodeStorageSweep.run(home: home, sqlite: sqlite)

        XCTAssertEqual(report, VitruvianCodeStorageSweep.Report())
        XCTAssertEqual(names(in: data + "/conversations").count, 3)
    }

    /// An index with no rows, or one that leaves most of the folder
    /// unreferenced, looks like agy rebuilding it: nothing goes.
    func testAnEmptyOrMostlyMissingIndexRemovesNothing() async throws {
        let index = try makeIndex(rows: [])
        makeConversationFiles("gone-1", in: index.conversations, modified: twoHoursAgo)
        var report = await VitruvianCodeStorageSweep.run(home: home, sqlite: sqlite)
        XCTAssertEqual(report.removedFiles, [])

        run("INSERT INTO conversation_summaries VALUES ('live-1', '[]');", on: index.database)
        makeConversationFiles("live-1", in: index.conversations, modified: twoHoursAgo)
        for n in 2...5 { makeConversationFiles("gone-\(n)", in: index.conversations, modified: twoHoursAgo) }
        report = await VitruvianCodeStorageSweep.run(home: home, sqlite: sqlite)
        XCTAssertEqual(report.removedFiles, [], "5 of 6 unreferenced is not an interrupted delete")
        XCTAssertEqual(names(in: index.conversations).count, 18)
    }

    /// Only `<id>.db`, `-wal` and `-shm` regular files in the conversations
    /// folder are ever touched: not other files there, not a link, and
    /// nothing outside it.
    func testOnlyConversationFilesInTheConversationsFolderAreTouched() async throws {
        let index = try makeIndex(rows: [("live-1", [])])
        makeConversationFiles("live-1", in: index.conversations, modified: twoHoursAgo)
        let outside = home + "/elsewhere.db"
        files.createFile(atPath: outside, contents: Data("x".utf8))
        let bystanders = [index.conversations + "/gone-1.pb", index.conversations + "/gone-1.db.bak", outside]
        for path in bystanders {
            files.createFile(atPath: path, contents: Data("x".utf8))
            try files.setAttributes([.modificationDate: twoHoursAgo], ofItemAtPath: path)
        }
        try files.createSymbolicLink(atPath: index.conversations + "/linked.db", withDestinationPath: outside)

        _ = await VitruvianCodeStorageSweep.run(home: home, sqlite: sqlite)

        for path in bystanders { XCTAssertTrue(files.fileExists(atPath: path), path) }
        XCTAssertNotNil(try? files.destinationOfSymbolicLink(atPath: index.conversations + "/linked.db"))
    }

    /// A chat worktree no chat uses is reported, and kept, as T3 Code's
    /// `reportOrphanWorktrees` does. One a chat uses, a new one, and a
    /// worktree that is not a chat's are not reported.
    func testOrphanChatWorktreesAreReportedButKept() async throws {
        let repository = home + "/repo"
        let root = repository + "-worktrees"
        for name in ["antigravity-cli-chat-3", "antigravity-cli-chat-4", "antigravity-cli-chat-5",
                     "claude-code-chat-6", "fix-auth"] {
            try files.createDirectory(atPath: root + "/" + name, withIntermediateDirectories: true)
            if name != "antigravity-cli-chat-5" {
                try files.setAttributes([.modificationDate: twoHoursAgo], ofItemAtPath: root + "/" + name)
            }
        }
        let used = (root + "/antigravity-cli-chat-4" as NSString).standardizingPath
        let index = try makeIndex(rows: [("live-1", [used])])
        makeConversationFiles("live-1", in: index.conversations, modified: twoHoursAgo)

        let report = await VitruvianCodeStorageSweep.run(
            home: home, liveWorktrees: [root + "/claude-code-chat-6"], sqlite: sqlite)

        XCTAssertEqual(report.orphanWorktrees.map { ($0 as NSString).lastPathComponent }, ["antigravity-cli-chat-3"])
        XCTAssertTrue(files.fileExists(atPath: root + "/antigravity-cli-chat-3"), "reported, never removed")
    }
}
