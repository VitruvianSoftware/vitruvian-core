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

#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif
import Foundation

public enum ClaudeQuotaReader {
    public struct Summary: Equatable, Sendable {
        public let windows: [QuotaWindow]
        public let plan: String?

        public init(windows: [QuotaWindow], plan: String?) {
            self.windows = windows
            self.plan = plan
        }
    }

    public static let optOutKeys = [
        "DISABLE_TELEMETRY",
        "DISABLE_ERROR_REPORTING",
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    ]
    public static let networkKeys = [
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "NODE_EXTRA_CA_CERTS",
    ]

    private final class TimedOutFlag: @unchecked Sendable {
        private let lock = NSLock()
        private var flag = false

        func mark() {
            lock.withLock { flag = true }
        }

        var value: Bool {
            lock.withLock { flag }
        }
    }

    public static func findClaudeExecutable(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        searchPath: String? = ProcessInfo.processInfo.environment["PATH"]
    ) -> URL? {
        var folders: [String] = [
            home.appending(path: ".local/bin", directoryHint: .isDirectory).path,
            home.appending(path: ".claude/local", directoryHint: .isDirectory).path,
            "/opt/homebrew/bin",
            "/usr/local/bin",
        ]
        if let searchPath {
            for entry in searchPath.split(separator: ":").map(String.init) where entry.hasPrefix("/") {
                if !folders.contains(entry) {
                    folders.append(entry)
                }
            }
        }
        folders += toolFolders(home: home)

        let fm = FileManager.default
        for folder in folders {
            let candidate = URL(fileURLWithPath: folder, isDirectory: true)
                .appending(path: "claude", directoryHint: .notDirectory)
            var isDir: ObjCBool = false
            if fm.fileExists(atPath: candidate.path, isDirectory: &isDir),
               !isDir.boolValue,
               fm.isExecutableFile(atPath: candidate.path) {
                return candidate
            }
        }
        return nil
    }

    private static func toolFolders(home: URL) -> [String] {
        let fnmRoots = [
            home.appending(path: "Library/Application Support/fnm", directoryHint: .isDirectory).path,
            home.appending(path: ".local/share/fnm", directoryHint: .isDirectory).path,
            home.appending(path: ".fnm", directoryHint: .isDirectory).path,
        ]
        var folders = [
            home.appending(path: ".volta/bin", directoryHint: .isDirectory).path,
        ]
        folders += fnmRoots.map { $0 + "/aliases/default/bin" }
        folders += newestVersionDirs(in: home.appending(path: ".nvm/versions/node", directoryHint: .isDirectory).path)
            .map { $0 + "/bin" }
        folders += fnmRoots.flatMap { root in
            newestVersionDirs(in: root + "/node-versions").map { $0 + "/installation/bin" }
        }
        folders += newestVersionDirs(in: home.appending(path: ".asdf/installs/nodejs", directoryHint: .isDirectory).path)
            .map { $0 + "/bin" }
        folders += newestVersionDirs(in: home.appending(path: ".local/share/mise/installs/node", directoryHint: .isDirectory).path)
            .map { $0 + "/bin" }
        folders += [
            home.appending(path: ".bun/bin", directoryHint: .isDirectory).path,
            home.appending(path: "Library/pnpm", directoryHint: .isDirectory).path,
            home.appending(path: ".local/share/pnpm", directoryHint: .isDirectory).path,
            home.appending(path: ".npm-global/bin", directoryHint: .isDirectory).path,
        ]
        return folders
    }

    private static func newestVersionDirs(in folder: String) -> [String] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder)) ?? []
        return names.compactMap { name -> (version: [Int], path: String)? in
            let trimmed = name.hasPrefix("v") ? String(name.dropFirst()) : name
            let parts = trimmed.split(separator: ".").map { Int($0) }
            guard !parts.isEmpty, !parts.contains(nil) else { return nil }
            return (parts.compactMap { $0 }, folder + "/" + name)
        }
        .sorted { $1.version.lexicographicallyPrecedes($0.version) }
        .map(\.path)
    }

    public static func cliEnvironment(
        base: [String: String] = ProcessInfo.processInfo.environment,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> [String: String] {
        var env = base.filter { key, _ in
            optOutKeys.contains(key)
                || key == "CLAUDE_CONFIG_DIR"
                || (!key.hasPrefix("CLAUDE_") && !key.hasPrefix("ANTHROPIC_"))
        }
        env.removeValue(forKey: "CLAUDECODE")
        env["HOME"] = home.path
        env["DISABLE_AUTOUPDATER"] = "1"

        var pathParts: [String] = []
        if let existing = base["PATH"], !existing.isEmpty {
            pathParts.append(contentsOf: existing.split(separator: ":").map(String.init).filter { !$0.isEmpty })
        }
        for folder in [
            home.appending(path: ".local/bin", directoryHint: .isDirectory).path,
            "/opt/homebrew/bin",
            "/usr/local/bin",
        ] + toolFolders(home: home) where !pathParts.contains(folder) {
            pathParts.append(folder)
        }
        env["PATH"] = pathParts.joined(separator: ":")

        let configDir = env["CLAUDE_CONFIG_DIR"].flatMap { $0.isEmpty ? nil : URL(fileURLWithPath: $0, isDirectory: true) }
            ?? home.appending(path: ".claude", directoryHint: .isDirectory)
        let settingsURL = configDir.appending(path: "settings.json", directoryHint: .notDirectory)
        if let data = try? Data(contentsOf: settingsURL),
           let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
           let settingsEnv = json["env"] as? [String: Any] {
            for key in optOutKeys + networkKeys {
                switch settingsEnv[key] {
                case let text as String:
                    env[key] = text
                case let number as NSNumber:
                    env[key] = number.isJSONBoolean
                        ? (number.boolValue ? "true" : "false")
                        : number.stringValue
                default:
                    break
                }
            }
        }
        return env
    }

    public static func parseUsageResponse(_ data: Data, observed: Date = Date()) -> Summary? {
        guard let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else {
            return nil
        }
        if let response = json["response"] as? [String: Any],
           let inner = response["response"] as? [String: Any] {
            return parseUsageResponse(inner, observed: observed)
        }
        return parseUsageResponse(json, observed: observed)
    }

    public static func parseUsageResponse(_ result: [String: Any], observed: Date = Date()) -> Summary? {
        guard result["rate_limits_available"] as? Bool == true,
              let limits = result["rate_limits"] as? [String: Any] else {
            return nil
        }

        func makeWindow(
            id: String,
            label: String,
            shortLabel: String,
            kind: QuotaWindow.Kind,
            minutes: Int,
            scope: String?,
            from window: [String: Any],
            percentKey: String
        ) -> QuotaWindow? {
            guard let number = window[percentKey] as? NSNumber,
                  !number.isJSONBoolean,
                  number.doubleValue.isFinite else {
                return nil
            }
            let resetsRaw = window["resets_at"].flatMap { $0 is NSNull ? nil : $0 }
            let resetsAt = (resetsRaw as? String).flatMap(AgentTelemetryCoding.parseISO8601)
            if resetsRaw != nil {
                guard let resetsAt, resetsAt > observed else { return nil }
            }
            return QuotaWindow(
                id: id,
                label: label,
                shortLabel: shortLabel,
                kind: kind,
                minutes: minutes,
                scope: scope,
                usedPercent: min(100, max(0, number.doubleValue)),
                resetsAt: resetsAt
            )
        }

        var windows: [QuotaWindow] = []
        var seen: Set<String> = []
        var seenScopes: Set<String> = []

        for entry in (limits["limits"] as? [Any] ?? []).compactMap({ $0 as? [String: Any] }) {
            let group = entry["group"] as? String
            let itemKind = entry["kind"] as? String ?? ""
            let spec: (id: String, label: String, shortLabel: String, kind: QuotaWindow.Kind, minutes: Int, scope: String?)
            if group == "session" || itemKind.contains("five_hour") || itemKind.contains("session") {
                spec = ("claude.fh", "Session", "Claude 5 h", .session, 300, nil)
            } else if group == "weekly" {
                if (entry["scope"] == nil || entry["scope"] is NSNull) && itemKind != "weekly_scoped" {
                    spec = ("claude.sd", "Weekly · all models", "Claude 7 d", .weekly, 10_080, nil)
                } else {
                    guard let scope = entry["scope"] as? [String: Any],
                          let model = scope["model"] as? [String: Any],
                          let name = (model["display_name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                          !name.isEmpty else {
                        continue
                    }
                    let slug = String(name.lowercased().map { $0.isLetter || $0.isNumber ? $0 : "-" })
                    spec = ("claude-weekly-scoped-\(slug)", "Weekly · \(name)", "\(name) 7 d", .weekly, 10_080, name)
                }
            } else {
                continue
            }

            if !seen.contains(spec.id),
               let window = makeWindow(
                   id: spec.id,
                   label: spec.label,
                   shortLabel: spec.shortLabel,
                   kind: spec.kind,
                   minutes: spec.minutes,
                   scope: spec.scope,
                   from: entry,
                   percentKey: "percent"
               ) {
                seen.insert(spec.id)
                if let scope = spec.scope {
                    seenScopes.insert(scope.lowercased())
                }
                windows.append(window)
            }
        }

        let legacy: [(String, String, String, String, QuotaWindow.Kind, Int, String?)] = [
            ("five_hour", "claude.fh", "Session", "Claude 5 h", .session, 300, nil),
            ("seven_day", "claude.sd", "Weekly · all models", "Claude 7 d", .weekly, 10_080, nil),
            ("seven_day_opus", "claude.so", "Weekly · Opus", "Opus 7 d", .weekly, 10_080, "Opus"),
            ("seven_day_sonnet", "claude.sn", "Weekly · Sonnet", "Sonnet 7 d", .weekly, 10_080, "Sonnet"),
        ]
        for (key, id, label, shortLabel, kind, minutes, scope) in legacy where !seen.contains(id) {
            if let scope, seenScopes.contains(scope.lowercased()) {
                continue
            }
            if let entry = limits[key] as? [String: Any],
               let window = makeWindow(
                   id: id,
                   label: label,
                   shortLabel: shortLabel,
                   kind: kind,
                   minutes: minutes,
                   scope: scope,
                   from: entry,
                   percentKey: "utilization"
               ) {
                seen.insert(id)
                if let scope {
                    seenScopes.insert(scope.lowercased())
                }
                windows.append(window)
            }
        }

        let ordered = windows.filter { $0.kind == .session }
            + windows.filter { $0.kind != .session && $0.scope == nil }
            + windows.filter { $0.kind != .session && $0.scope != nil }
        guard !ordered.isEmpty else { return nil }

        let rawPlan = (result["subscription_type"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        let plan = rawPlan.flatMap { text -> String? in
            guard !text.isEmpty else { return nil }
            return text.prefix(1).uppercased() + text.dropFirst()
        }
        return Summary(windows: ordered, plan: plan)
    }

    public static func probeViaCLI(
        executable: URL? = nil,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        searchPath: String? = ProcessInfo.processInfo.environment["PATH"],
        timeout: TimeInterval = 20.0,
        observed: Date? = nil
    ) -> Summary? {
        guard let cli = executable ?? findClaudeExecutable(home: home, searchPath: searchPath) else {
            return nil
        }

        let process = Process()
        process.executableURL = cli
        process.arguments = [
            "--print",
            "--input-format", "stream-json",
            "--output-format", "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--tools", "",
            "--strict-mcp-config",
            "--mcp-config", "{\"mcpServers\":{}}",
            "--setting-sources", "",
            "--settings", "{\"disableAllHooks\":true}",
        ]
        process.environment = cliEnvironment(home: home)
        let stdinPipe = Pipe()
        let stdoutPipe = Pipe()
        process.standardInput = stdinPipe
        process.standardOutput = stdoutPipe
        process.standardError = FileHandle.nullDevice

        do {
            try process.run()
        } catch {
            return nil
        }

        let pid = process.processIdentifier
        let timedOut = TimedOutFlag()
        let timeoutItem = DispatchWorkItem {
            timedOut.mark()
            kill(pid, SIGTERM)
            DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + 0.5) {
                kill(pid, SIGKILL)
            }
        }
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout, execute: timeoutItem)

        defer {
            timeoutItem.cancel()
            try? stdinPipe.fileHandleForWriting.close()
            if process.isRunning {
                kill(pid, SIGTERM)
                DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + 0.3) {
                    kill(pid, SIGKILL)
                }
            }
            process.waitUntilExit()
        }

        var buffer = Data()

        func nextLine() -> Data? {
            while !timedOut.value {
                if let newline = buffer.firstIndex(of: 0x0A) {
                    let line = Data(buffer[..<newline])
                    buffer.removeSubrange(...newline)
                    return line
                }
                let chunk = stdoutPipe.fileHandleForReading.availableData
                if chunk.isEmpty {
                    if !buffer.isEmpty {
                        let tail = buffer
                        buffer.removeAll()
                        return tail
                    }
                    return nil
                }
                buffer.append(chunk)
            }
            return nil
        }

        func ask(id: String, request: [String: Any]) -> [String: Any]? {
            let envelope: [String: Any] = [
                "type": "control_request",
                "request_id": id,
                "request": request,
            ]
            guard let payload = try? JSONSerialization.data(withJSONObject: envelope) else {
                return nil
            }
            var line = payload
            line.append(0x0A)
            do {
                try stdinPipe.fileHandleForWriting.write(contentsOf: line)
            } catch {
                return nil
            }

            while let rawLine = nextLine() {
                guard !rawLine.isEmpty,
                      let msg = (try? JSONSerialization.jsonObject(with: rawLine)) as? [String: Any],
                      msg["type"] as? String == "control_response",
                      let response = msg["response"] as? [String: Any],
                      response["request_id"] as? String == id else {
                    continue
                }
                guard response["subtype"] as? String == "success" else {
                    return nil
                }
                return response["response"] as? [String: Any] ?? [:]
            }
            return nil
        }

        guard ask(id: "1", request: ["subtype": "initialize"]) != nil,
              let result = ask(id: "2", request: ["subtype": "get_usage", "skip_behaviors": true]) else {
            return nil
        }
        return parseUsageResponse(result, observed: observed ?? Date())
    }
}
