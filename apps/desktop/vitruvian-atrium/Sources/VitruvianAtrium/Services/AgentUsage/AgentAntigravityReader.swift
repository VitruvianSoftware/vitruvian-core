// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import AgentTelemetry
import Foundation
import SQLite3
import VitruvianAtriumCore
import VitruvianAtriumDesign

/// Reads Antigravity session telemetry from `~/.gemini/antigravity/.telemetry_state.json`
/// and conversation metadata from `conversation_summaries.db`, and delegates live
/// quota probing to the shared `AgentTelemetry.AntigravityQuotaReader`.
package enum AgentAntigravityReader {
    package static let telemetryStateFile = ".telemetry_state.json"
    package static let conversationDBFile = "conversation_summaries.db"

    private final class CacheState: @unchecked Sendable {
        let lock = NSLock()
        var lastDBMtime: time_t = 0
        var lastDBSize: off_t = -1
        var lastStateMtime: time_t = 0
        var lastStateSize: off_t = -1
        var cachedProjects: [String: String] = [:]
    }

    private static let cache = CacheState()

    package static func resetCache() {
        cache.lock.withLock {
            cache.lastDBMtime = 0
            cache.lastDBSize = -1
            cache.lastStateMtime = 0
            cache.lastStateSize = -1
            cache.cachedProjects = [:]
        }
        AgentTelemetry.AntigravityQuotaReader.resetCache()
    }

    // MARK: - Telemetry & History Reading

    /// Reads conversation IDs to workspace project names from `conversation_summaries.db`.
    package static func readProjects(from dbURL: URL) -> [String: String] {
        var db: OpaquePointer?
        defer { sqlite3_close(db) }
        guard sqlite3_open_v2(dbURL.path, &db, SQLITE_OPEN_READONLY | SQLITE_OPEN_NOMUTEX, nil) == SQLITE_OK else {
            return [:]
        }
        sqlite3_busy_timeout(db, 1000)

        let query = "SELECT conversation_id, workspace_uris FROM conversation_summaries"
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_prepare_v2(db, query, -1, &stmt, nil) == SQLITE_OK else {
            return [:]
        }

        var projects: [String: String] = [:]
        while sqlite3_step(stmt) == SQLITE_ROW {
            guard let convIDCol = sqlite3_column_text(stmt, 0) else { continue }
            let convID = String(cString: convIDCol)
            var project = "Workspace"
            if let urisCol = sqlite3_column_text(stmt, 1) {
                let urisText = String(cString: urisCol)
                project = extractProject(from: urisText)
            }
            projects[convID] = project
        }
        return projects
    }

    /// Extracts project directory name from workspace_uris text (JSON or plain URI).
    package static func extractProject(from urisText: String) -> String {
        var uriString = urisText
        if urisText.hasPrefix("[") && urisText.hasSuffix("]") {
            if let data = urisText.data(using: .utf8),
               let array = (try? JSONSerialization.jsonObject(with: data)) as? [String],
               let first = array.first {
                uriString = first
            }
        }
        if uriString.hasPrefix("file://") {
            uriString = String(uriString.dropFirst(7))
        }
        while uriString.hasSuffix("/") {
            uriString.removeLast()
        }
        let name = (uriString as NSString).lastPathComponent
        return name.isEmpty ? "Workspace" : AgentLogParser.projectName(name)
    }

    /// Parses telemetry state JSON data into records.
    package static func parseTelemetryState(_ data: Data, projects: [String: String]) -> [AgentUsageRecord] {
        guard let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: [String: Any]] else {
            return []
        }

        var records: [AgentUsageRecord] = []
        for (transcriptPath, item) in json {
            guard let tokensObj = item["tokens"] as? [String: Any] else { continue }
            let input = AgentLogParser.int(tokensObj["input"])
            let output = AgentLogParser.int(tokensObj["output"])
            let cached = AgentLogParser.int(tokensObj["cached"])
            let thinking = AgentLogParser.int(tokensObj["thinking"])
            let model = (item["model"] as? String) ?? "gemini-3.7-flash"
            let turns = AgentLogParser.int(item["turns"])
            let mtime = (item["mtime"] as? NSNumber)?.doubleValue ?? Date().timeIntervalSince1970

            var convID = "unknown"
            if let brainRange = transcriptPath.range(of: "/brain/") {
                let after = transcriptPath[brainRange.upperBound...]
                if let slash = after.firstIndex(of: "/") {
                    convID = String(after[..<slash])
                } else {
                    convID = String(after)
                }
            }

            let project = projects[convID] ?? "Workspace"
            let tokens = AgentTokens(input: input, cacheRead: cached, output: output, reasoning: thinking)
            let billable = AgentBillable(tokens: tokens)
            let priced = AgentPricing.cost(billable, model: model)

            let record = AgentUsageRecord(
                provider: .antigravity,
                date: Date(timeIntervalSince1970: mtime),
                model: model,
                project: project,
                session: convID,
                requests: max(1, turns),
                tokens: tokens,
                cost: priced.cost,
                savings: priced.savings
            )
            records.append(record)
        }
        return records
    }

    /// Reads telemetry state and conversation DB, applying usage records to the store.
    /// Returns true if changes were applied to store, false if unchanged or unneeded.
    @discardableResult
    package static func read(store: AgentUsageStore, enabled: Set<AgentProvider>, home: URL, now: Date) -> Bool {
        guard enabled.contains(.antigravity) else { return false }
        let base = home.appending(path: ".gemini/antigravity", directoryHint: .isDirectory)
        let dbURL = base.appending(path: conversationDBFile, directoryHint: .notDirectory)
        let stateURL = base.appending(path: telemetryStateFile, directoryHint: .notDirectory)

        var stateInfo = stat()
        guard stat(stateURL.path, &stateInfo) == 0 else { return false }

        var shouldRead = false
        var currentProjects: [String: String] = [:]

        cache.lock.withLock {
            var dbInfo = stat()
            if stat(dbURL.path, &dbInfo) == 0 {
                if dbInfo.st_mtimespec.tv_sec != cache.lastDBMtime || dbInfo.st_size != cache.lastDBSize {
                    cache.lastDBMtime = dbInfo.st_mtimespec.tv_sec
                    cache.lastDBSize = dbInfo.st_size
                    cache.cachedProjects = readProjects(from: dbURL)
                }
            } else {
                cache.lastDBMtime = 0
                cache.lastDBSize = -1
                cache.cachedProjects = [:]
            }
            currentProjects = cache.cachedProjects

            if stateInfo.st_mtimespec.tv_sec <= cache.lastStateMtime && stateInfo.st_size == cache.lastStateSize {
                shouldRead = false
            } else {
                cache.lastStateMtime = stateInfo.st_mtimespec.tv_sec
                cache.lastStateSize = stateInfo.st_size
                shouldRead = true
            }
        }

        guard shouldRead else { return false }
        guard let data = try? Data(contentsOf: stateURL), !data.isEmpty else { return false }
        let records = parseTelemetryState(data, projects: currentProjects)
        guard !records.isEmpty else { return false }

        for record in records {
            let billable = AgentBillable(tokens: record.tokens)
            let key = "antigravity:\(record.session):\(record.model)"
            let entry: AgentLogEntry = .usage(key: key, record: record, billable: billable)
            store.apply([entry], file: record.session, provider: .antigravity, tracksTurns: false, modified: record.date, now: now)
        }
        return true
    }

    // MARK: - Live Quota Probe (Shared via AgentTelemetry)

    /// Locates the `agy` CLI executable for querying live Antigravity quota.
    package static func findAgyExecutable(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        searchPath: String? = ProcessInfo.processInfo.environment["PATH"]
    ) -> URL? {
        AgentTelemetry.AntigravityQuotaReader.findAgyExecutable(home: home, searchPath: searchPath)
    }

    /// Environment for running `agy usage --json`, ensuring GUI launches include standard CLI paths.
    package static func cliEnvironment(
        base: [String: String] = ProcessInfo.processInfo.environment,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> [String: String] {
        AgentTelemetry.AntigravityQuotaReader.cliEnvironment(base: base, home: home)
    }

    /// Probes live quota limits by invoking `agy usage --json`.
    package static func probeViaCLI(
        executable: URL? = nil,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        searchPath: String? = ProcessInfo.processInfo.environment["PATH"],
        timeout: TimeInterval = 15.0,
        observed: Date? = nil
    ) -> AgentLimits? {
        let now = observed ?? Date()
        guard let windows = AgentTelemetry.AntigravityQuotaReader.probeViaCLI(
            executable: executable,
            home: home,
            searchPath: searchPath,
            timeout: timeout,
            observed: now
        ) else {
            return nil
        }
        return toAgentLimits(windows, observed: now)
    }

    /// Queries live Antigravity quota limits via the shared `AgentTelemetry` reader.
    package static func probeQuota(
        force: Bool = false,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> AgentLimits? {
        guard let windows = AgentTelemetry.AntigravityQuotaReader.probeQuota(force: force, home: home) else {
            return nil
        }
        return toAgentLimits(windows, observed: Date())
    }

    /// Parses `agy usage --json` or `RetrieveUserQuotaSummary` JSON payloads into `AgentLimits`.
    package static func parseQuotaResponse(_ data: Data, observed: Date) -> AgentLimits? {
        guard let windows = AgentTelemetry.AntigravityQuotaReader.parseQuotaResponse(data, observed: observed) else {
            return nil
        }
        return toAgentLimits(windows, observed: observed)
    }

    /// Returns the account identity and plan tier badge for Antigravity.
    package static func probeIdentity(email: String? = nil, planTier: String? = "Google AI Ultra") -> AgentIdentity {
        AgentIdentity(email: email, planTier: planTier)
    }

    private static func toAgentLimits(_ windows: [AgentTelemetry.QuotaWindow], observed: Date) -> AgentLimits? {
        let mapped = windows.map { window in
            let kind: AgentLimitWindow.Kind
            switch window.kind {
            case .session: kind = .session
            case .weekly: kind = .weekly
            case .other: kind = .other
            }
            return AgentLimitWindow(
                id: window.id,
                kind: kind,
                minutes: window.minutes,
                scope: window.scope,
                usedPercent: window.usedPercent,
                resetsAt: window.resetsAt
            )
        }
        guard !mapped.isEmpty else { return nil }
        return AgentLimits(provider: .antigravity, windows: mapped, observedAt: observed, source: .account)
    }
}
