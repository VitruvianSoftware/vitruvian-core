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

public enum AgentTelemetryStore {
    public static let envOverride = "VITRUVIAN_AGENT_TELEMETRY_FILE"
    public static let defaultFileName = "agent-telemetry.json"
    public static let appBundleIDs = [
        "com.vitruviansoftware.vitruvian",
        "com.vitruviansoftware.vitruvian.dev",
    ]

    public static func defaultURL(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        bundleID: String = appBundleIDs[0]
    ) -> URL {
        home
            .appending(path: "Library/Application Support", directoryHint: .isDirectory)
            .appending(path: bundleID, directoryHint: .isDirectory)
            .appending(path: defaultFileName, directoryHint: .notDirectory)
    }

    public static func candidateURLs(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> [URL] {
        if let raw = environment[envOverride]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !raw.isEmpty {
            return [URL(fileURLWithPath: raw)]
        }
        return appBundleIDs.map { defaultURL(home: home, bundleID: $0) }
    }

    public static func save(_ snapshot: AgentTelemetrySnapshot, to url: URL) throws {
        let fm = FileManager.default
        let folder = url.deletingLastPathComponent()
        try fm.createDirectory(
            at: folder,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )

        let data = try AgentTelemetryCoding.encoder().encode(snapshot)
        let tempName = ".agent-telemetry.\(ProcessInfo.processInfo.processIdentifier).\(UUID().uuidString).tmp"
        let tempURL = folder.appending(path: tempName, directoryHint: .notDirectory)

        do {
            let created = fm.createFile(
                atPath: tempURL.path,
                contents: data,
                attributes: [.posixPermissions: 0o600]
            )
            if !created {
                try data.write(to: tempURL, options: .atomic)
            }
            try fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: tempURL.path)
            _ = try fm.replaceItemAt(url, withItemAt: tempURL)
        } catch {
            try? fm.removeItem(at: tempURL)
            throw error
        }
    }

    public static func load(
        from url: URL,
        maxAge: TimeInterval? = nil,
        now: Date = Date()
    ) -> AgentTelemetrySnapshot? {
        guard let data = try? Data(contentsOf: url), !data.isEmpty else { return nil }
        guard let snapshot = try? AgentTelemetryCoding.decoder().decode(AgentTelemetrySnapshot.self, from: data) else {
            return nil
        }
        guard snapshot.version == AgentTelemetrySnapshot.currentVersion else {
            return nil
        }
        if let maxAge, now.timeIntervalSince(snapshot.updatedAt) > maxAge {
            return nil
        }
        return snapshot
    }

    public static func loadLatest(
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        maxAge: TimeInterval? = nil,
        now: Date = Date()
    ) -> AgentTelemetrySnapshot? {
        let candidates = candidateURLs(home: home, environment: environment)
        let loaded = candidates.compactMap { load(from: $0, maxAge: maxAge, now: now) }
        return loaded.max { $0.updatedAt < $1.updatedAt }
    }
}
