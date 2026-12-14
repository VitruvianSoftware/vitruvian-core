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
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

public enum AntigravityQuotaReader {
    private struct DaemonConnection: Sendable {
        let pid: Int32
        let port: Int
        let token: String
        let discoveredAt: Date
    }

    private final class CacheState: @unchecked Sendable {
        let lock = NSLock()
        var cachedConnection: DaemonConnection?
        var lastProbeDate: Date = .distantPast
        var cachedWindows: [QuotaWindow]?
    }

    private final class LockedData: @unchecked Sendable {
        private let lock = NSLock()
        private let maxBytes: Int
        private var data = Data()

        init(maxBytes: Int = 512 * 1024) {
            self.maxBytes = maxBytes
        }

        func append(_ chunk: Data) {
            lock.withLock {
                let remaining = max(0, maxBytes - data.count)
                if remaining > 0 {
                    data.append(chunk.prefix(remaining))
                }
            }
        }

        func set(_ value: Data?) {
            lock.withLock {
                data = value ?? Data()
            }
        }

        func snapshot() -> Data {
            lock.withLock { data }
        }
    }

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

    private final class InsecureCertificateDelegate: NSObject, URLSessionDelegate, Sendable {
        func urlSession(
            _ session: URLSession,
            didReceive challenge: URLAuthenticationChallenge,
            completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
        ) {
            #if canImport(Darwin)
            if challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
               let serverTrust = challenge.protectionSpace.serverTrust {
                completionHandler(.useCredential, URLCredential(trust: serverTrust))
                return
            }
            #endif
            completionHandler(.performDefaultHandling, nil)
        }
    }

    private static let cache = CacheState()

    public static func resetCache() {
        cache.lock.withLock {
            cache.cachedConnection = nil
            cache.lastProbeDate = .distantPast
            cache.cachedWindows = nil
        }
    }

    public static func findAgyExecutable(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        searchPath: String? = ProcessInfo.processInfo.environment["PATH"]
    ) -> URL? {
        var folders: [String] = [
            home.appending(path: ".local/bin", directoryHint: .isDirectory).path,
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
        let fm = FileManager.default
        for folder in folders {
            let candidate = URL(fileURLWithPath: folder, isDirectory: true)
                .appending(path: "agy", directoryHint: .notDirectory)
            var isDir: ObjCBool = false
            if fm.fileExists(atPath: candidate.path, isDirectory: &isDir),
               !isDir.boolValue,
               fm.isExecutableFile(atPath: candidate.path) {
                return candidate
            }
        }
        return nil
    }

    public static func cliEnvironment(
        base: [String: String] = ProcessInfo.processInfo.environment,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> [String: String] {
        var env = base
        env["HOME"] = home.path
        var pathParts: [String] = [
            home.appending(path: ".local/bin", directoryHint: .isDirectory).path,
            "/opt/homebrew/bin",
            "/usr/local/bin",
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

    public static func probeViaCLI(
        executable: URL? = nil,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        searchPath: String? = ProcessInfo.processInfo.environment["PATH"],
        timeout: TimeInterval = 15.0,
        observed: Date? = nil
    ) -> [QuotaWindow]? {
        guard let cli = executable ?? findAgyExecutable(home: home, searchPath: searchPath) else {
            return nil
        }
        let result = runBounded(
            executablePath: cli.path,
            arguments: ["usage", "--json"],
            environment: cliEnvironment(home: home),
            timeout: timeout,
            maxOutputBytes: 256 * 1024
        )
        guard !result.timedOut, result.status == 0, !result.output.isEmpty else {
            return nil
        }
        return parseQuotaResponse(result.output, observed: observed ?? Date())
    }

    public static func probeQuota(
        force: Bool = false,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> [QuotaWindow]? {
        let now = Date()
        let (shouldProbe, connection) = cache.lock.withLock { () -> (Bool, DaemonConnection?) in
            if !force && now.timeIntervalSince(cache.lastProbeDate) < 25.0 {
                return (false, nil)
            }
            return (true, cache.cachedConnection)
        }

        if !shouldProbe {
            return cache.lock.withLock { cache.cachedWindows }
        }

        if let windows = probeViaCLI(home: home) {
            cache.lock.withLock {
                cache.lastProbeDate = Date()
                cache.cachedWindows = windows
            }
            return windows
        }

        if let conn = connection, kill(conn.pid, 0) == 0 {
            if let windows = fetchQuotaSummary(port: conn.port, token: conn.token, timeout: 3.0) {
                cache.lock.withLock {
                    cache.lastProbeDate = Date()
                    cache.cachedWindows = windows
                }
                return windows
            } else {
                cache.lock.withLock {
                    cache.cachedConnection = nil
                }
            }
        }

        guard let (pid, token) = findLanguageServer(),
              let port = findListeningPort(for: pid) else {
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

        if let windows = fetchQuotaSummary(port: port, token: token, timeout: 3.0) {
            cache.lock.withLock {
                cache.lastProbeDate = Date()
                cache.cachedWindows = windows
            }
            return windows
        }

        cache.lock.withLock {
            cache.lastProbeDate = Date()
        }
        return nil
    }

    public static func findLanguageServer() -> (pid: Int32, token: String)? {
        let result = runBounded(
            executablePath: "/bin/ps",
            arguments: ["-ww", "-eo", "pid,command"],
            environment: nil,
            timeout: 3.0,
            maxOutputBytes: 512 * 1024
        )
        guard !result.timedOut, let output = String(data: result.output, encoding: .utf8) else {
            return nil
        }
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
            let parts = line.trimmingCharacters(in: .whitespaces)
                .components(separatedBy: .whitespaces)
                .filter { !$0.isEmpty }
            if let first = parts.first, let pid = Int32(first) {
                return (pid, token)
            }
        }
        return nil
    }

    public static func findListeningPort(for pid: Int32) -> Int? {
        let result = runBounded(
            executablePath: "/usr/sbin/lsof",
            arguments: ["-a", "-p", "\(pid)", "-iTCP", "-sTCP:LISTEN", "-P", "-n"],
            environment: nil,
            timeout: 3.0,
            maxOutputBytes: 256 * 1024
        )
        guard !result.timedOut, let output = String(data: result.output, encoding: .utf8) else {
            return nil
        }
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

    public static func fetchQuotaSummary(
        port: Int,
        token: String,
        timeout: TimeInterval = 3.0
    ) -> [QuotaWindow]? {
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

        let session = URLSession(
            configuration: .ephemeral,
            delegate: InsecureCertificateDelegate(),
            delegateQueue: nil
        )
        defer { session.finishTasksAndInvalidate() }

        let semaphore = DispatchSemaphore(value: 0)
        let box = LockedData()
        let hasResponse = TimedOutFlag()

        let task = session.dataTask(with: request) { data, response, error in
            defer { semaphore.signal() }
            guard error == nil,
                  let http = response as? HTTPURLResponse,
                  http.statusCode == 200,
                  let data else {
                return
            }
            box.set(data)
            hasResponse.mark()
        }
        task.resume()

        _ = semaphore.wait(timeout: .now() + timeout)
        guard hasResponse.value else { return nil }
        return parseQuotaResponse(box.snapshot(), observed: Date())
    }

    public static func parseQuotaResponse(_ data: Data, observed: Date = Date()) -> [QuotaWindow]? {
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

        guard let groups else { return nil }

        var windows: [QuotaWindow] = []
        for group in groups {
            let groupName = (group["displayName"] as? String) ?? (group["name"] as? String)
            guard let buckets = group["buckets"] as? [[String: Any]] else { continue }
            for bucket in buckets {
                guard let bucketId = (bucket["bucketId"] as? String) ?? (bucket["id"] as? String) else {
                    continue
                }
                guard let rawRemaining = numericValue(bucket["remaining_fraction"])
                    ?? numericValue(bucket["remainingFraction"]) else {
                    continue
                }
                let remainingFraction = max(0.0, min(1.0, rawRemaining))
                let resetTimeStr = (bucket["reset_time"] as? String) ?? (bucket["resetTime"] as? String) ?? ""
                let resetsAt = AgentTelemetryCoding.parseISO8601(resetTimeStr)

                let windowTag = (bucket["window"] as? String)?.lowercased() ?? ""
                let isWeekly = windowTag == "weekly" || bucketId.lowercased().contains("weekly")
                let kind: QuotaWindow.Kind = isWeekly ? .weekly : .session
                let minutes = isWeekly ? 10_080 : 300
                let usedPercent = max(0.0, min(100.0, (1.0 - remainingFraction) * 100.0))

                let label: String
                let shortLabel: String
                let scope: String?
                if bucketId.contains("gemini-5h") {
                    label = "Gemini 5-hour"
                    shortLabel = "Gemini 5 h"
                    scope = nil
                } else if bucketId.contains("gemini-weekly") {
                    label = "Gemini weekly"
                    shortLabel = "Gemini 7 d"
                    scope = nil
                } else if bucketId.contains("3p-5h") {
                    label = "Claude/GPT 5-hour"
                    shortLabel = "Claude/GPT 5 h"
                    scope = "Claude/GPT"
                } else if bucketId.contains("3p-weekly") {
                    label = "Claude/GPT weekly"
                    shortLabel = "Claude/GPT 7 d"
                    scope = "Claude/GPT"
                } else {
                    let rawName = (bucket["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
                    let fallback = (rawName?.isEmpty == false ? rawName : nil) ?? groupName ?? bucketId
                    label = fallback
                    shortLabel = fallback
                    scope = bucketId.contains("3p") ? "Claude/GPT" : groupName
                }

                windows.append(
                    QuotaWindow(
                        id: bucketId,
                        label: label,
                        shortLabel: shortLabel,
                        kind: kind,
                        minutes: minutes,
                        scope: scope,
                        usedPercent: usedPercent,
                        resetsAt: resetsAt
                    )
                )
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
            let ra = rank(a.id)
            let rb = rank(b.id)
            return ra != rb ? ra < rb : a.id < b.id
        }

        return windows.isEmpty ? nil : windows
    }

    private static func numericValue(_ raw: Any?) -> Double? {
        guard let number = raw as? NSNumber,
              !number.isJSONBoolean,
              number.doubleValue.isFinite else {
            return nil
        }
        return number.doubleValue
    }

    private static func runBounded(
        executablePath: String,
        arguments: [String],
        environment: [String: String]?,
        timeout: TimeInterval,
        maxOutputBytes: Int
    ) -> (status: Int32, output: Data, timedOut: Bool) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executablePath)
        process.arguments = arguments
        if let environment {
            process.environment = environment
        }
        process.standardInput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        let pipe = Pipe()
        process.standardOutput = pipe

        let buffer = LockedData(maxBytes: maxOutputBytes)
        let semaphore = DispatchSemaphore(value: 0)
        let timedOut = TimedOutFlag()

        pipe.fileHandleForReading.readabilityHandler = { handle in
            let chunk = handle.availableData
            if !chunk.isEmpty {
                buffer.append(chunk)
            }
        }
        process.terminationHandler = { _ in
            semaphore.signal()
        }

        do {
            try process.run()
        } catch {
            pipe.fileHandleForReading.readabilityHandler = nil
            return (-1, Data(), false)
        }

        let pid = process.processIdentifier
        let timeoutItem = DispatchWorkItem {
            timedOut.mark()
            kill(pid, SIGTERM)
            DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + 0.5) {
                kill(pid, SIGKILL)
            }
        }
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout, execute: timeoutItem)

        _ = semaphore.wait(timeout: .now() + timeout + 1.0)
        timeoutItem.cancel()
        pipe.fileHandleForReading.readabilityHandler = nil
        let trailing = pipe.fileHandleForReading.readDataToEndOfFile()
        if !trailing.isEmpty {
            buffer.append(trailing)
        }
        if process.isRunning {
            timedOut.mark()
            kill(pid, SIGKILL)
        }
        process.waitUntilExit()
        return (process.terminationStatus, buffer.snapshot(), timedOut.value)
    }
}
