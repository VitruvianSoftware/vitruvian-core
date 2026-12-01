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
//
// Shared by the standalone Vitruvian Code app and the Code feature of the
// Vitruvian desktop app. Written for Vitruvian and released under MIT by its
// copyright holder on 2026-10-09 (apps/desktop/vitruvian-atrium/UPSTREAM.md).

import Foundation
import os

/// Finishes chat deletes that were cut short, the way T3 Code does
/// (pingdotgg/t3code: `planThreadDeletion` in
/// apps/server/src/orchestration-v2/ThreadDeletion.ts records the delete
/// first, and `StorageCleanup.sweep` in apps/server/src/storageCleanup.ts
/// finishes the cleanup later).
///
/// A delete goes in four steps, and an interruption after any of them is
/// finished by the next sweep:
/// 1. the chat's id is written to a record of
///    pending deletes in this app's own state folder (`pendingDeletesFile`),
///    once for each of agy's indexes on this Mac;
/// 2. its row is taken out of each index;
/// 3. its three files (`<id>.db`, `-wal`, `-shm`) are removed from the
///    `conversations` folder beside each index whose row went;
/// 4. its entry is taken out of the record.
///
/// The sweep runs once at launch and after each delete, off the main
/// thread. It only finishes deletes in the record: for each one it takes the
/// row out if it is still there, removes those three files, and clears the
/// entry. It never removes a file whose id is not in the record: agy's
/// folder is another app's data, and "no index row names it" cannot tell an
/// interrupted delete of ours from a file agy wrote itself. Such files, and
/// chat worktrees no chat uses, are only reported in the log, as T3 Code's
/// `reportOrphanWorktrees` does.
public enum VitruvianCodeStorageSweep {
    /// How old a chat worktree must be before it is reported. T3 Code's
    /// `ORPHAN_WORKTREE_GRACE_MS` is the same hour.
    public static let worktreeGrace: TimeInterval = 60 * 60

    /// The record of pending deletes, in this app's state folder.
    public static let pendingDeletesFile = "pending-chat-deletes.json"

    /// Runs one SQL statement and gives back what it printed, or nil if it failed.
    public typealias Sqlite = @Sendable (_ database: String, _ sql: String, _ readsRows: Bool) async -> Data?

    /// One delete in the record: the chat's id and the index it was in.
    public struct PendingDelete: Codable, Sendable, Equatable {
        public var id: String
        public var index: String
        public init(id: String, index: String) {
            self.id = id
            self.index = index
        }
    }

    public struct Report: Sendable, Equatable {
        /// Ids of recorded deletes the sweep finished.
        public var finishedDeletes: [String] = []
        /// Full paths of the files it removed for them.
        public var removedFiles: [String] = []
        /// Conversation files no index row names and no recorded delete
        /// covers. Kept, only reported.
        public var unrecordedOrphanFiles: [String] = []
        /// Chat worktrees no chat uses. Kept, only reported.
        public var orphanWorktrees: [String] = []
        public init(finishedDeletes: [String] = [], removedFiles: [String] = [],
                    unrecordedOrphanFiles: [String] = [], orphanWorktrees: [String] = []) {
            self.finishedDeletes = finishedDeletes
            self.removedFiles = removedFiles
            self.unrecordedOrphanFiles = unrecordedOrphanFiles
            self.orphanWorktrees = orphanWorktrees
        }
    }

    private static let log = Logger(subsystem: "com.vitruviansoftware.vitruvian-code", category: "storage-sweep")
    static let suffixes = [".db", ".db-wal", ".db-shm"]
    /// Every read-change-write of the record holds this, so a delete on the
    /// main thread and a sweep in the background never lose each other's entries.
    private static let recordLock = NSLock()

    // MARK: - The record

    public static func pendingDeletesPath(stateDirectory: String) -> String {
        (stateDirectory as NSString).appendingPathComponent(pendingDeletesFile)
    }

    public static func decode(_ text: String?) -> [PendingDelete]? {
        guard let text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return [] }
        return try? JSONDecoder().decode([PendingDelete].self, from: Data(text.utf8))
    }

    public static func encode(_ entries: [PendingDelete]) -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return (try? encoder.encode(entries)).map { String(decoding: $0, as: UTF8.self) } ?? "[]"
    }

    /// Changes the record through `read` and `write`, under the record's
    /// lock. Returns whether the change was written. A record that cannot be
    /// read as one is left as it is.
    @discardableResult
    static func updateRecord(path: String, read: (String) -> String?, write: (String, String) -> Bool,
                             _ change: (inout [PendingDelete]) -> Void) -> Bool {
        recordLock.lock()
        defer { recordLock.unlock() }
        guard var entries = decode(read(path)) else { return false }
        let before = entries
        change(&entries)
        if entries == before { return true }
        return write(path, encode(entries))
    }

    /// The record through the real file system, for the sweep.
    private static func readRecordFile(_ path: String) -> String? {
        try? String(contentsOfFile: path, encoding: .utf8)
    }

    private static func writeRecordFile(_ path: String, _ text: String) -> Bool {
        VitruvianCodeEngine.writePrivateFile(path, text)
    }

    // MARK: - The sweep

    /// The indexes a recorded delete may name: agy's, under `home`. An entry
    /// naming any other file is ignored, so the record can never point the
    /// sweep outside agy's conversation folders.
    static func knownIndexes(home: String) -> [String] {
        VitruvianCodeSessionSummary.antigravityDataDirectories
            .map { (home as NSString).appendingPathComponent($0 + "/conversation_summaries.db") }
    }

    /// One sweep. `stateDirectory` holds the record; `liveWorktrees` are
    /// worktrees a chat open in this process uses; `repositories` are folders
    /// whose `-worktrees` sibling is looked in besides those agy's index names.
    public static func run(home: String, stateDirectory: String, liveWorktrees: [String] = [],
                           repositories: [String] = [], now: Date = Date(), sqlite: Sqlite) async -> Report {
        var report = Report()
        let recordPath = pendingDeletesPath(stateDirectory: stateDirectory)
        let known = knownIndexes(home: home)
        let pending: [PendingDelete]
        let decoded = recordLock.withLock { decode(readRecordFile(recordPath)) }
        if let decoded {
            pending = decoded
        } else {
            log.error("pending deletes record unreadable, left as it is: \(recordPath, privacy: .public)")
            pending = []
        }

        // Finish each recorded delete: row (if still there), then files.
        var finished: [PendingDelete] = []
        for entry in pending {
            guard VitruvianCodeSessionSummary.isPlainName(entry.id), known.contains(entry.index) else {
                log.error("ignored a pending delete that does not name a chat in agy's index: \(entry.id, privacy: .public)")
                continue
            }
            if FileManager.default.fileExists(atPath: entry.index),
               await sqlite(entry.index, VitruvianCodeSessionSummary.deleteStatement(id: entry.id), false) == nil {
                continue  // index locked or unreadable: tried again next sweep
            }
            let conversations = ((entry.index as NSString).deletingLastPathComponent as NSString)
                .appendingPathComponent("conversations")
            var left = false
            for suffix in suffixes {
                let path = (conversations as NSString).appendingPathComponent(entry.id + suffix)
                guard FileManager.default.fileExists(atPath: path) else { continue }
                if (try? FileManager.default.removeItem(atPath: path)) != nil {
                    report.removedFiles.append(path)
                    log.info("finished an interrupted delete: removed \(path, privacy: .public)")
                } else {
                    left = true
                }
            }
            if !left { finished.append(entry) }
        }
        if !finished.isEmpty {
            updateRecord(path: recordPath, read: readRecordFile, write: writeRecordFile) { entries in
                entries.removeAll { finished.contains($0) }
            }
            report.finishedDeletes = finished.map(\.id)
        }

        // Report, never remove, what no index row names.
        let indexes = known.filter { FileManager.default.fileExists(atPath: $0) }
        var referenced: Set<String> = []
        var workspaces: [String]? = []
        var indexesRead = !indexes.isEmpty
        for index in indexes {
            guard let ids = await referencedIDs(index: index, sqlite: sqlite) else { indexesRead = false; break }
            referenced.formUnion(ids)
            if let paths = await workspacePaths(index: index, sqlite: sqlite) {
                workspaces?.append(contentsOf: paths)
            } else {
                workspaces = nil
            }
        }
        if indexesRead {
            let stillPending = Set(pending.map(\.id)).subtracting(finished.map(\.id))
            for index in indexes {
                let conversations = ((index as NSString).deletingLastPathComponent as NSString)
                    .appendingPathComponent("conversations")
                for (id, paths) in conversationFiles(in: conversations).sorted(by: { $0.key < $1.key })
                where !referenced.contains(id) && !stillPending.contains(id) {
                    report.unrecordedOrphanFiles += paths
                }
            }
            for path in report.unrecordedOrphanFiles {
                log.notice("kept conversation file no chat or recorded delete names: \(path, privacy: .public)")
            }
            if let workspaces {
                report.orphanWorktrees = orphanChatWorktrees(
                    referenced: workspaces + liveWorktrees, repositories: repositories,
                    cutoff: now.addingTimeInterval(-worktreeGrace))
                for path in report.orphanWorktrees {
                    log.notice("kept chat worktree no chat uses: \(path, privacy: .public)")
                }
            }
        }
        return report
    }

    // MARK: - Reading agy's index

    /// The ids the index names, or nil if it could not be read.
    static func referencedIDs(index: String, sqlite: Sqlite) async -> Set<String>? {
        guard let data = await sqlite(index, "SELECT conversation_id FROM conversation_summaries;", true),
              let rows = jsonRows(data) else { return nil }
        var ids = Set(rows.compactMap { $0["conversation_id"] as? String })
        // Nested conversations are recorded here too in agy's own index; an
        // index without the table (an older agy) is fine.
        if let data = await sqlite(index, "SELECT conversation_id, parent_id FROM conversation_parents;", true),
           let rows = jsonRows(data) {
            for row in rows {
                for key in ["conversation_id", "parent_id"] {
                    if let id = row[key] as? String { ids.insert(id) }
                }
            }
        }
        return ids
    }

    /// `sqlite3 -json` prints nothing at all for no rows.
    static func jsonRows(_ data: Data) -> [[String: Any]]? {
        if String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return [] }
        return (try? JSONSerialization.jsonObject(with: data)) as? [[String: Any]]
    }

    /// `<id>.db`, `-wal` and `-shm` files in a conversations folder, by id.
    static func conversationFiles(in conversations: String) -> [String: [String]] {
        guard let names = try? FileManager.default.contentsOfDirectory(atPath: conversations) else { return [:] }
        var groups: [String: [String]] = [:]
        for name in names.sorted() {
            guard let suffix = suffixes.first(where: { name.hasSuffix($0) }) else { continue }
            let id = String(name.dropLast(suffix.count))
            guard VitruvianCodeSessionSummary.isPlainName(id) else { continue }
            groups[id, default: []].append((conversations as NSString).appendingPathComponent(name))
        }
        return groups
    }

    /// Every folder the index records a conversation as working in, or nil
    /// if the rows could not be read.
    static func workspacePaths(index: String, sqlite: Sqlite) async -> [String]? {
        guard let data = await sqlite(index, "SELECT workspace_uris FROM conversation_summaries;", true),
              let rows = jsonRows(data) else { return nil }
        var paths: [String] = []
        for row in rows {
            guard let text = row["workspace_uris"] as? String, let bytes = text.data(using: .utf8),
                  let uris = (try? JSONSerialization.jsonObject(with: bytes)) as? [String] else { continue }
            paths += uris.compactMap { URL(string: $0) }.filter(\.isFileURL).map(\.path)
        }
        return paths
    }

    // MARK: - Chat worktrees

    /// Whether a folder name is one this app gives a chat's worktree:
    /// `<provider>-chat-<turn>` (`createWorktree(taskName: "chat-<turn>")`), or `chat-<turn>`.
    static func isChatWorktreeName(_ name: String) -> Bool {
        name.range(of: "(^|-)chat-[0-9]+$", options: .regularExpression) != nil
    }

    static func orphanChatWorktrees(referenced: [String], repositories: [String], cutoff: Date) -> [String] {
        let used = referenced.map { ($0 as NSString).standardizingPath }
        var roots: [String] = []
        for path in used + repositories.map({ ($0 as NSString).standardizingPath }) {
            let parent = (path as NSString).deletingLastPathComponent
            let root = parent.hasSuffix("-worktrees") ? parent : path + "-worktrees"
            if !roots.contains(root) { roots.append(root) }
        }
        let files = FileManager.default
        var orphans: [String] = []
        for root in roots {
            guard let names = try? files.contentsOfDirectory(atPath: root) else { continue }
            for name in names.sorted() where isChatWorktreeName(name) {
                let path = (root as NSString).appendingPathComponent(name)
                guard let attributes = try? files.attributesOfItem(atPath: path),
                      attributes[.type] as? FileAttributeType == .typeDirectory,
                      let modified = attributes[.modificationDate] as? Date, modified <= cutoff,
                      !used.contains(where: { $0 == path || $0.hasPrefix(path + "/") })
                else { continue }
                orphans.append(path)
            }
        }
        return orphans
    }
}
