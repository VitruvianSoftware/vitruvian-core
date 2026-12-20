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

import Darwin
import Foundation

/// One finished task's metric row from `~/Library/Logs/Vitruvian Pilot/metrics.jsonl`.
public struct PilotMetricRecord: Codable, Equatable, Sendable {
    public var ts: Double
    public var kind: String
    public var mode: String
    public var provider: String
    public var status: String
    public var turns: Int
    public var steps: Int
    public var inputTokens: Int
    public var outputTokens: Int
    public var costUsd: Double
    public var durationMs: Int
    public var routineName: String?

    public init(
        ts: Double,
        kind: String,
        mode: String,
        provider: String,
        status: String,
        turns: Int,
        steps: Int,
        inputTokens: Int,
        outputTokens: Int,
        costUsd: Double,
        durationMs: Int,
        routineName: String? = nil
    ) {
        self.ts = ts
        self.kind = kind
        self.mode = mode
        self.provider = provider
        self.status = status
        self.turns = turns
        self.steps = steps
        self.inputTokens = inputTokens
        self.outputTokens = outputTokens
        self.costUsd = costUsd
        self.durationMs = durationMs
        self.routineName = routineName
    }
}

/// Aggregated usage, reliability, and cost summary for Pilot's Island and Settings panels.
public struct PilotTelemetrySummary: Equatable, Sendable {
    public var totalTasks: Int = 0
    public var succeededTasks: Int = 0
    public var routineRuns: Int = 0
    public var routineSucceeded: Int = 0
    public var totalTokens: Int = 0
    public var totalCostUsd: Double = 0.0

    public init() {}

    public static func summarize(_ records: [PilotMetricRecord]) -> PilotTelemetrySummary {
        var s = PilotTelemetrySummary()
        for r in records {
            s.totalTasks += 1
            let ok = r.status == "done" || r.status == "asked"
            if ok { s.succeededTasks += 1 }
            if r.kind == "routine" || r.kind == "workflow" {
                s.routineRuns += 1
                if ok { s.routineSucceeded += 1 }
            }
            s.totalTokens += r.inputTokens + r.outputTokens
            s.totalCostUsd += r.costUsd
        }
        return s
    }

    public static func load(from url: URL, limit: Int = 200) -> PilotTelemetrySummary {
        guard let raw = try? String(contentsOf: url, encoding: .utf8) else {
            return PilotTelemetrySummary()
        }
        let decoder = JSONDecoder()
        let lines = raw.split(whereSeparator: \.isNewline).suffix(limit)
        let records = lines.compactMap { line -> PilotMetricRecord? in
            guard let data = String(line).data(using: .utf8) else { return nil }
            return try? decoder.decode(PilotMetricRecord.self, from: data)
        }
        return summarize(records)
    }

    public var headline: String {
        guard totalTasks > 0 else { return "No completed tasks recorded yet" }
        let pct = Int((Double(succeededTasks) / Double(totalTasks) * 100.0).rounded())
        let tokStr: String
        if totalTokens >= 1_000_000 {
            tokStr = String(format: "%.1fM tokens", Double(totalTokens) / 1_000_000.0)
        } else if totalTokens >= 1_000 {
            tokStr = String(format: "%.1fk tokens", Double(totalTokens) / 1_000.0)
        } else {
            tokStr = "\(totalTokens) tokens"
        }
        let costStr = totalCostUsd > 0 ? String(format: "$%.2f est.", totalCostUsd) : "$0.00 local"
        return "\(totalTasks) tasks (\(pct)% ok) · \(tokStr) · \(costStr)"
    }

    public var routineHeadline: String? {
        guard routineRuns > 0 else { return nil }
        let pct = Int((Double(routineSucceeded) / Double(routineRuns) * 100.0).rounded())
        return "\(routineRuns) routine/workflow run\(routineRuns == 1 ? "" : "s") (\(pct)% succeeded)"
    }
}

/// Persistent Telemetry & OTLP export settings stored atomically at `<ToolData>/telemetry/settings.json`.
public struct PilotTelemetrySettings: Codable, Equatable, Sendable {
    public static let metricsLogEnv = "FREEFALL_METRICS_LOG"
    public static let otlpEndpointEnv = "FREEFALL_OTLP_ENDPOINT"
    public static let defaultCollectorEndpoint = "https://otel.lab.ipv1337.dev"

    public static let strippedBrainEnvs: [String] = [metricsLogEnv, otlpEndpointEnv]

    /// Record local `metrics.jsonl` usage/cost/outcome history (ON by default).
    public var localMetricsEnabled: Bool = true
    /// Also push task/token/cost metrics to Vitruvian Telemetry's OTLP collector (OFF by default).
    public var otlpExportEnabled: Bool = false
    public var otlpEndpoint: String = PilotTelemetrySettings.defaultCollectorEndpoint

    public init(
        localMetricsEnabled: Bool = true,
        otlpExportEnabled: Bool = false,
        otlpEndpoint: String = PilotTelemetrySettings.defaultCollectorEndpoint
    ) {
        self.localMetricsEnabled = localMetricsEnabled
        self.otlpExportEnabled = otlpExportEnabled
        self.otlpEndpoint = otlpEndpoint
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.localMetricsEnabled = try c.decodeIfPresent(Bool.self, forKey: .localMetricsEnabled) ?? true
        self.otlpExportEnabled = try c.decodeIfPresent(Bool.self, forKey: .otlpExportEnabled) ?? false
        self.otlpEndpoint = try c.decodeIfPresent(String.self, forKey: .otlpEndpoint) ?? Self.defaultCollectorEndpoint
    }

    public static func isValidEndpoint(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              !trimmed.contains("@"),
              !trimmed.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }),
              let comp = URLComponents(string: trimmed),
              let scheme = comp.scheme?.lowercased(),
              let host = comp.host, !host.isEmpty else {
            return false
        }
        if scheme == "https" { return true }
        if scheme == "http" { return PilotPointerSettings.isLoopbackHost(host) }
        return false
    }

    public func brainEnv(metricsLogPath: String?) -> [String: String] {
        var env: [String: String] = [:]
        if localMetricsEnabled, let path = metricsLogPath, !path.isEmpty {
            env[Self.metricsLogEnv] = path
        }
        let endpoint = otlpEndpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        if otlpExportEnabled && Self.isValidEndpoint(endpoint) {
            env[Self.otlpEndpointEnv] = endpoint
        }
        return env
    }
}

public struct PilotTelemetrySettingsStore: Sendable {
    public let directory: URL
    public var fileURL: URL { directory.appendingPathComponent("settings.json") }

    public init(toolDataDirectory: URL) {
        self.directory = toolDataDirectory.appendingPathComponent("telemetry", isDirectory: true)
    }

    public func load() -> PilotTelemetrySettings {
        guard FileManager.default.fileExists(atPath: fileURL.path),
              let data = try? Data(contentsOf: fileURL),
              let decoded = try? JSONDecoder().decode(PilotTelemetrySettings.self, from: data) else {
            return PilotTelemetrySettings()
        }
        return decoded
    }

    @discardableResult
    public func save(_ settings: PilotTelemetrySettings) throws -> URL {
        let fm = FileManager.default
        if !fm.fileExists(atPath: directory.path) {
            try fm.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        _ = chmod(directory.path, 0o700)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(settings)
        let tmp = directory.appendingPathComponent("settings.json.tmp.\(UUID().uuidString)")
        let fd = open(tmp.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
        guard fd >= 0 else {
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno))
        }
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        do {
            try handle.write(contentsOf: data)
            try handle.close()
        } catch {
            try? fm.removeItem(at: tmp)
            throw error
        }
        if rename(tmp.path, fileURL.path) != 0 {
            let err = Int(errno)
            try? fm.removeItem(at: tmp)
            throw NSError(domain: NSPOSIXErrorDomain, code: err)
        }
        _ = chmod(fileURL.path, 0o600)
        return fileURL
    }
}

public struct PilotTelemetryPanelState: Equatable, Sendable {
    public var settings: PilotTelemetrySettings = PilotTelemetrySettings()
    public var summary: PilotTelemetrySummary = PilotTelemetrySummary()
    public var statusMessage: String?

    public init(
        settings: PilotTelemetrySettings = PilotTelemetrySettings(),
        summary: PilotTelemetrySummary = PilotTelemetrySummary(),
        statusMessage: String? = nil
    ) {
        self.settings = settings
        self.summary = summary
        self.statusMessage = statusMessage
    }
}
