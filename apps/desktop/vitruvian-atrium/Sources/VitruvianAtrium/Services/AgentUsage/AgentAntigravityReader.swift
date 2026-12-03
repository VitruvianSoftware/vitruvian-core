// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Darwin
import Foundation
import SQLite3
import VitruvianAtriumCore
import VitruvianAtriumDesign

/// Reads Antigravity session telemetry from `~/.gemini/antigravity/.telemetry_state.json`
/// and conversation metadata from `conversation_summaries.db`, and probes the local
/// Antigravity language_server daemon for live quota limits.
package enum AgentAntigravityReader {
    package static let telemetryStateFile = ".telemetry_state.json"
    package static let conversationDBFile = "conversation_summaries.db"

    private struct DaemonConnection: Sendable {
        let pid: Int32
        let port: Int
        let token: String
        let discoveredAt: Date
    }

    private final class CacheState: @unchecked Sendable {
        let lock = NSLock()
        var lastDBMtime: time_t = 0
        var lastDBSize: off_t = -1
        var lastStateMtime: time_t = 0
        var lastStateSize: off_t = -1
        var cachedProjects: [String: String] = [:]

        var cachedConnection: DaemonConnection?
        var lastProbeDate: Date = .distantPast
        var cachedLimits: AgentLimits?
    }

    private static let cache = CacheState()

    package static func resetCache() {
        cache.lock.withLock {
            cache.lastDBMtime = 0
            cache.lastDBSize = -1
            cache.lastStateMtime = 0
            cache.lastStateSize = -1
            cache.cachedProjects = [:]
            cache.cachedConnection = nil
            cache.lastProbeDate = .distantPast
            cache.cachedLimits = nil
        }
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

    // MARK: - Live Quota Probe

    /// Locates the `agy` CLI executable for querying live Antigravity quota.
    package static func findAgyExecutable(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        searchPath: String? = ProcessInfo.processInfo.environment["PATH"]
    ) -> URL? {
        var folders: [String] = [
            home.appending(path: ".local/bin").path,
            "/opt/homebrew/bin",
            "/usr/local/bin"
        ]
        if let searchPath {
            for entry in searchPath.split(separator: ":").map(String.init) where entry.hasPrefix("/") {
                if !folders.contains(entry) {
                    folders.append(entry)
                }
            }
        }
        let fm = FileManager.default
        for folder in folders {
            let candidate = URL(fileURLWithPath: folder, isDirectory: true).appending(path: "agy", directoryHint: .notDirectory)
            var isDir: ObjCBool = false
            if fm.fileExists(atPath: candidate.path, isDirectory: &isDir),
               !isDir.boolValue,
               fm.isExecutableFile(atPath: candidate.path) {
                return candidate
            }
        }
        return nil
    }

    /// Environment for running `agy usage --json`, ensuring GUI launches include standard CLI paths.
    package static func cliEnvironment(
        base: [String: String] = ProcessInfo.processInfo.environment,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> [String: String] {
        var env = base
        env["HOME"] = home.path
        var pathParts: [String] = [
            home.appending(path: ".local/bin").path,
            "/opt/homebrew/bin",
            "/usr/local/bin"
        ]
        if let existing = base["PATH"], !existing.isEmpty {
            for entry in existing.split(separator: ":").map(String.init) where !entry.isEmpty {
                if !pathParts.contains(entry) {
                    pathParts.append(entry)
                }
            }
        }
        env["PATH"] = pathParts.joined(separator: ":")
        return env
    }

    /// Probes live quota limits by invoking `agy usage --json`.
    package static func probeViaCLI(
        executable: URL? = nil,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        searchPath: String? = ProcessInfo.processInfo.environment["PATH"],
        timeout: TimeInterval = 15.0,
        observed: Date? = nil
    ) -> AgentLimits? {
        guard let cli = executable ?? findAgyExecutable(home: home, searchPath: searchPath) else {
            return nil
        }
        let result = BoundedProcessRunner.runInNewSession(
            cli.path,
            ["usage", "--json"],
            timeout: timeout,
            maxOutputBytes: 256 * 1024,
            environment: cliEnvironment(home: home)
        )
        guard !result.timedOut, result.status == 0, !result.output.isEmpty else {
            return nil
        }
        return parseQuotaResponse(result.output, observed: observed ?? Date())
    }

    /// Queries live Antigravity quota limits, preferring `agy usage --json` and falling back
    /// to the local `language_server` daemon when `agy` is unavailable.
    /// Results are cached and throttled to at most once every 25 seconds unless forced.
    package static func probeQuota(
        force: Bool = false,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> AgentLimits? {
        let now = Date()
        let (shouldProbe, connection) = cache.lock.withLock { () -> (Bool, DaemonConnection?) in
            if !force && now.timeIntervalSince(cache.lastProbeDate) < 25.0 {
                return (false, nil)
            }
            return (true, cache.cachedConnection)
        }

        if !shouldProbe {
            return cache.lock.withLock { cache.cachedLimits }
        }

        if let limits = probeViaCLI(home: home) {
            cache.lock.withLock {
                cache.lastProbeDate = Date()
                cache.cachedLimits = limits
            }
            return limits
        }

        // Check if cached connection PID is still alive via kill(pid, 0)
        if let conn = connection, kill(conn.pid, 0) == 0 {
            if let limits = fetchQuotaSummary(port: conn.port, token: conn.token, timeout: 3.0) {
                cache.lock.withLock {
                    cache.lastProbeDate = Date()
                    cache.cachedLimits = limits
                }
                return limits
            } else {
                cache.lock.withLock {
                    cache.cachedConnection = nil
                }
            }
        }

        // Subprocess discovery of language_server
        guard let (pid, token) = findLanguageServer() else {
            cache.lock.withLock {
                cache.lastProbeDate = Date()
                cache.cachedConnection = nil
            }
            return nil
        }
        guard let port = findListeningPort(for: pid) else {
            cache.lock.withLock {
                cache.lastProbeDate = Date()
                cache.cachedConnection = nil
            }
            return nil
        }

        let newConn = DaemonConnection(pid: pid, port: port, token: token, discoveredAt: Date())
        cache.lock.withLock {
            cache.cachedConnection = newConn
        }

        if let limits = fetchQuotaSummary(port: port, token: token, timeout: 3.0) {
            cache.lock.withLock {
                cache.lastProbeDate = Date()
                cache.cachedLimits = limits
            }
            return limits
        } else {
            cache.lock.withLock {
                cache.lastProbeDate = Date()
            }
            return nil
        }
    }

    /// Finds the running `language_server` process and extracts the CSRF token.
    package static func findLanguageServer() -> (pid: Int32, token: String)? {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/ps")
        process.arguments = ["-ww", "-eo", "pid,command"]
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice

        do {
            try process.run()
        } catch {
            return nil
        }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()

        guard let output = String(data: data, encoding: .utf8) else { return nil }
        for line in output.components(separatedBy: "\n") {
            guard line.contains("language_server") else { continue }
            let token: String?
            if let tokenRange = line.range(of: "--csrf_token ") {
                let rest = line[tokenRange.upperBound...].trimmingCharacters(in: .whitespaces)
                token = rest.components(separatedBy: " ").first
            } else if let tokenRange = line.range(of: "--extension_server_csrf_token ") {
                let rest = line[tokenRange.upperBound...].trimmingCharacters(in: .whitespaces)
                token = rest.components(separatedBy: " ").first
            } else {
                token = nil
            }
            guard let token, !token.isEmpty else { continue }

            let trimmed = line.trimmingCharacters(in: .whitespaces)
            let parts = trimmed.components(separatedBy: .whitespaces).filter { !$0.isEmpty }
            if let first = parts.first, let pid = Int32(first) {
                return (pid, token)
            }
        }
        return nil
    }

    /// Runs lsof to find the listening TCP port for the given PID.
    package static func findListeningPort(for pid: Int32) -> Int? {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/sbin/lsof")
        process.arguments = ["-a", "-p", "\(pid)", "-iTCP", "-sTCP:LISTEN", "-P", "-n"]
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice

        do {
            try process.run()
        } catch {
            return nil
        }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()

        guard let output = String(data: data, encoding: .utf8) else { return nil }
        for line in output.components(separatedBy: "\n") {
            guard line.contains("LISTEN") else { continue }
            let parts = line.components(separatedBy: .whitespaces).filter { !$0.isEmpty }
            for part in parts {
                if let colon = part.lastIndex(of: ":") {
                    let portStr = String(part[part.index(after: colon)...])
                    if let port = Int(portStr) {
                        return port
                    }
                }
            }
        }
        return nil
    }

    /// Makes HTTPS POST to local language server to retrieve quota summary.
    package static func fetchQuotaSummary(port: Int, token: String, timeout: TimeInterval = 3.0) -> AgentLimits? {
        guard let url = URL(string: "https://127.0.0.1:\(port)/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary") else {
            return nil
        }

        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("1", forHTTPHeaderField: "Connect-Protocol-Version")
        request.setValue(token, forHTTPHeaderField: "X-Codeium-Csrf-Token")
        request.httpBody = Data("{}".utf8)
        request.timeoutInterval = timeout

        let config = URLSessionConfiguration.ephemeral
        let delegate = InsecureCertificateDelegate()
        let session = URLSession(configuration: config, delegate: delegate, delegateQueue: nil)

        let semaphore = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var responseData: Data?

        let task = session.dataTask(with: request) { data, response, error in
            defer { semaphore.signal() }
            guard error == nil, let http = response as? HTTPURLResponse, http.statusCode == 200, let data else {
                return
            }
            responseData = data
        }
        task.resume()

        _ = semaphore.wait(timeout: .now() + timeout)
        guard let responseData else { return nil }
        return parseQuotaResponse(responseData, observed: Date())
    }

    /// Parses `agy usage --json` or `RetrieveUserQuotaSummary` JSON payloads into `AgentLimits`.
    package static func parseQuotaResponse(_ data: Data, observed: Date) -> AgentLimits? {
        let parsedObject: Any?
        if let direct = try? JSONSerialization.jsonObject(with: data) {
            parsedObject = direct
        } else if let start = data.firstIndex(of: 0x7B),
                  let end = data.lastIndex(of: 0x7D),
                  start < end {
            parsedObject = try? JSONSerialization.jsonObject(with: data[start...end])
        } else {
            parsedObject = nil
        }

        guard let json = parsedObject as? [String: Any] else {
            return nil
        }

        let groups: [[String: Any]]?
        if let commandGroups = ((json["command"] as? [String: Any])?["data"] as? [String: Any])?["groups"] as? [[String: Any]] {
            groups = commandGroups
        } else if let responseGroups = (json["response"] as? [String: Any])?["groups"] as? [[String: Any]] {
            groups = responseGroups
        } else {
            groups = json["groups"] as? [[String: Any]]
        }

        guard let groups else {
            return nil
        }

        var windows: [AgentLimitWindow] = []
        for group in groups {
            let groupName = (group["displayName"] as? String) ?? (group["name"] as? String)
            guard let buckets = group["buckets"] as? [[String: Any]] else { continue }
            for bucket in buckets {
                guard let bucketId = (bucket["bucketId"] as? String) ?? (bucket["id"] as? String) else { continue }
                guard let rawRemaining = (bucket["remaining_fraction"] as? NSNumber)?.doubleValue
                    ?? (bucket["remainingFraction"] as? NSNumber)?.doubleValue else {
                    continue
                }
                let remainingFraction = max(0.0, min(1.0, rawRemaining))
                let resetTimeStr = (bucket["reset_time"] as? String) ?? (bucket["resetTime"] as? String) ?? ""
                let resetsAt = AgentTimestamp.parse(resetTimeStr).flatMap { $0.timeIntervalSince1970 > 0 ? $0 : nil }

                let windowTag = (bucket["window"] as? String)?.lowercased() ?? ""
                let isWeekly = windowTag == "weekly" || bucketId.lowercased().contains("weekly")
                let kind: AgentLimitWindow.Kind = isWeekly ? .weekly : .session
                let minutes = isWeekly ? 10080 : 300
                let usedPercent = max(0.0, min(100.0, (1.0 - remainingFraction) * 100.0))

                // gemini-weekly and gemini-5h are primary plan-wide limits (scope: nil)
                // so NotchAgentLimitsCard and chosenLimit can directly display and focus them.
                let isPrimary = bucketId.contains("gemini-weekly") || bucketId.contains("gemini-5h")
                let scope: String? = isPrimary ? nil : (bucketId.contains("3p") ? "Claude/GPT" : groupName)

                let window = AgentLimitWindow(
                    id: bucketId,
                    kind: kind,
                    minutes: minutes,
                    scope: scope,
                    usedPercent: usedPercent,
                    resetsAt: resetsAt
                )
                windows.append(window)
            }
        }

        windows.sort { a, b in
            func rank(_ id: String) -> Int {
                if id.contains("gemini-5h") { return 0 }
                if id.contains("gemini-weekly") { return 1 }
                if id.contains("3p-5h") { return 2 }
                if id.contains("3p-weekly") { return 3 }
                return 4
            }
            let ra = rank(a.id), rb = rank(b.id)
            return ra != rb ? ra < rb : a.id < b.id
        }

        guard !windows.isEmpty else { return nil }
        return AgentLimits(provider: .antigravity, windows: windows, observedAt: observed, source: .account)
    }

    /// Returns the account identity and plan tier badge for Antigravity.
    package static func probeIdentity(email: String? = nil, planTier: String? = "Google AI Ultra") -> AgentIdentity {
        AgentIdentity(email: email, planTier: planTier)
    }

    private final class InsecureCertificateDelegate: NSObject, URLSessionDelegate, Sendable {
        func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
                        completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
            if challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
               let serverTrust = challenge.protectionSpace.serverTrust {
                completionHandler(.useCredential, URLCredential(trust: serverTrust))
            } else {
                completionHandler(.performDefaultHandling, nil)
            }
        }
    }
}
