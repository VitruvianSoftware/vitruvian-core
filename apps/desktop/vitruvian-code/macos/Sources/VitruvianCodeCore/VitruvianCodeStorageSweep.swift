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

/// Finishes chat deletes that were cut short, the way T3 Code's
/// `StorageCleanup.sweep` does (pingdotgg/t3code, apps/server/src/storageCleanup.ts).
///
/// Deleting an agy conversation takes its row out of the index first: that
/// is the lasting record that the chat is gone, and the list is read from
/// it. Its three files (`<id>.db`, `-wal`, `-shm`) are removed after. If the
/// app quits or crashes between the two, the files would stay forever. This
/// sweep is the step that finishes the job later: it runs once at launch and
/// after each delete, off the main thread, and removes the files of any
/// conversation no index row names any more.
///
/// It is careful in the ways a sweep of someone else's folder must be:
/// - It only looks in the `conversations` folder beside an index, and only
///   at `<id>.db`, `<id>.db-wal` and `<id>.db-shm` regular files.
/// - If any index cannot be read, nothing is removed: a failed read is not
///   an empty one.
/// - Files touched within the last hour are left alone, so a conversation
///   agy is creating right now (files written, row not yet) is never taken.
/// - An index with no rows at all, or one that would leave a large share of
///   the folder unreferenced, looks like agy rebuilding it rather than an
///   interrupted delete, so the folder is left as it is.
///
/// Chat worktrees (`<repo>-worktrees/<provider>-chat-<n>`) that no chat uses
/// are only reported in the log, never removed, as T3 Code's
/// `reportOrphanWorktrees` does: they may hold work.
public enum VitruvianCodeStorageSweep {
    /// How old a file or folder must be before the sweep will act on it or
    /// report it. T3 Code's `ORPHAN_WORKTREE_GRACE_MS` is the same hour.
    public static let grace: TimeInterval = 60 * 60

    /// Runs one SQL query and gives back its rows as `sqlite3 -json` prints
    /// them, or nil if it failed.
    public typealias Sqlite = @Sendable (_ database: String, _ sql: String, _ readsRows: Bool) async -> Data?

    public struct Report: Sendable, Equatable {
        /// Full paths of the files removed.
        public var removedFiles: [String] = []
        /// Full paths of chat worktrees no chat uses. Kept, only reported.
        public var orphanWorktrees: [String] = []
        public init(removedFiles: [String] = [], orphanWorktrees: [String] = []) {
            self.removedFiles = removedFiles
            self.orphanWorktrees = orphanWorktrees
        }
    }

    private static let log = Logger(subsystem: "com.vitruviansoftware.vitruvian-code", category: "storage-sweep")
    private static let suffixes = [".db", ".db-wal", ".db-shm"]

    /// One sweep under `home`. `liveWorktrees` are worktrees a chat open in
    /// this process uses; `repositories` are folders whose `-worktrees`
    /// sibling should be looked in besides those agy's index names.
    public static func run(home: String, liveWorktrees: [String] = [], repositories: [String] = [],
                           now: Date = Date(), grace: TimeInterval = grace, sqlite: Sqlite) async -> Report {
        let dataFolders = VitruvianCodeSessionSummary.antigravityDataDirectories
            .map { (home as NSString).appendingPathComponent($0) }
        let indexed = dataFolders.filter {
            FileManager.default.fileExists(atPath: ($0 as NSString).appendingPathComponent("conversation_summaries.db"))
        }
        guard !indexed.isEmpty else { return Report() }

        // Every index is read before anything is removed: a conversation
        // may be named by either one, and one that cannot be read stops it.
        var referenced: Set<String> = []
        var workspaces: [String]? = []
        for folder in indexed {
            let index = (folder as NSString).appendingPathComponent("conversation_summaries.db")
            guard let ids = await referencedIDs(index: index, sqlite: sqlite) else {
                log.notice("sweep skipped: could not read \(index, privacy: .public)")
                return Report()
            }
            referenced.formUnion(ids)
            if let paths = await workspacePaths(index: index, sqlite: sqlite) {
                workspaces?.append(contentsOf: paths)
            } else {
                workspaces = nil
            }
        }

        var report = Report()
        if !referenced.isEmpty {
            let cutoff = now.addingTimeInterval(-grace)
            for folder in indexed {
                report.removedFiles += removeOrphans(
                    in: (folder as NSString).appendingPathComponent("conversations"),
                    referenced: referenced, cutoff: cutoff)
            }
        } else {
            log.notice("sweep skipped: the conversation index has no rows")
        }
        // With an index whose folders could not be read, which chats use a
        // worktree is not known, so none is reported.
        if let workspaces {
            report.orphanWorktrees = orphanChatWorktrees(
                referenced: workspaces + liveWorktrees, repositories: repositories,
                cutoff: now.addingTimeInterval(-grace))
            for path in report.orphanWorktrees {
                log.notice("kept chat worktree no chat uses: \(path, privacy: .public)")
            }
        }
        return report
    }

    // MARK: - Conversation files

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

    private static func removeOrphans(in conversations: String, referenced: Set<String>, cutoff: Date) -> [String] {
        let files = FileManager.default
        guard let names = try? files.contentsOfDirectory(atPath: conversations) else { return [] }
        var groups: [String: [String]] = [:]
        for name in names {
            guard let suffix = suffixes.first(where: { name.hasSuffix($0) }) else { continue }
            let id = String(name.dropLast(suffix.count))
            guard VitruvianCodeSessionSummary.isPlainName(id) else { continue }
            groups[id, default: []].append(name)
        }
        let orphans = groups.keys.filter { !referenced.contains($0) }.sorted()
        // One interrupted delete leaves one conversation behind. Many at once
        // means the index is not telling the whole story (being rebuilt, or a
        // different agy's), so nothing is taken.
        guard orphans.count <= max(3, groups.count / 4) else {
            log.notice("sweep skipped \(conversations, privacy: .public): \(orphans.count) of \(groups.count) conversations unreferenced")
            return []
        }
        var removed: [String] = []
        for id in orphans {
            let paths = groups[id, default: []].map { (conversations as NSString).appendingPathComponent($0) }
            // Every file must be a plain, settled file, or none is touched.
            let settled = paths.allSatisfy { path in
                guard let attributes = try? files.attributesOfItem(atPath: path),
                      attributes[.type] as? FileAttributeType == .typeRegular,
                      let modified = attributes[.modificationDate] as? Date else { return false }
                return modified <= cutoff
            }
            guard settled else { continue }
            for path in paths.sorted() where (try? files.removeItem(atPath: path)) != nil {
                log.info("removed leftover conversation file \(path, privacy: .public)")
                removed.append(path)
            }
        }
        return removed
    }

    // MARK: - Chat worktrees

    /// Every folder the index records a conversation as working in, or nil
    /// if any row could not be read.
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
