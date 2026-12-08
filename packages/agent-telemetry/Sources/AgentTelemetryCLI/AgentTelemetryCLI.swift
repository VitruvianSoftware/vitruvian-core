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

import AgentTelemetry
import Foundation

public enum AgentTelemetryCLI {
    public typealias ClaudeProbe = @Sendable () -> ClaudeQuotaReader.Summary?
    public typealias AntigravityProbe = @Sendable () -> [QuotaWindow]?

    public static func run(
        arguments: [String],
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        now: Date = Date(),
        claudeProbe: ClaudeProbe = { ClaudeQuotaReader.probeViaCLI() },
        antigravityProbe: AntigravityProbe = { AntigravityQuotaReader.probeQuota(force: true) }
    ) -> (exitCode: Int32, stdout: String, stderr: String) {
        let args = Array(arguments.dropFirst())
        guard let subcommand = args.first else {
            return (2, "", usageText())
        }
        if subcommand == "--help" || subcommand == "-h" || subcommand == "help" {
            return (0, usageText(), "")
        }
        guard subcommand == "snapshot" else {
            return (2, "", "Unknown command: \(subcommand)\n\(usageText())")
        }

        var maxAge: TimeInterval = 300
        var forceLive = false
        var explicitFile: URL?

        var index = 1
        while index < args.count {
            let arg = args[index]
            switch arg {
            case "--live":
                forceLive = true
            case "--max-age":
                index += 1
                guard index < args.count, let parsed = TimeInterval(args[index]), parsed >= 0 else {
                    return (2, "", "Invalid --max-age value\n")
                }
                maxAge = parsed
            case "--file":
                index += 1
                guard index < args.count, !args[index].isEmpty else {
                    return (2, "", "Missing --file path\n")
                }
                explicitFile = URL(fileURLWithPath: args[index])
            case "--help", "-h":
                return (0, usageText(), "")
            default:
                return (2, "", "Unknown option: \(arg)\n")
            }
            index += 1
        }

        if !forceLive {
            let cached: AgentTelemetrySnapshot?
            if let explicitFile {
                cached = AgentTelemetryStore.load(from: explicitFile, maxAge: maxAge, now: now)
            } else {
                cached = AgentTelemetryStore.loadLatest(
                    home: home,
                    environment: environment,
                    maxAge: maxAge,
                    now: now
                )
            }
            if let cached, let output = encode(cached) {
                return (0, output, "")
            }
        }

        var providers: [ProviderTelemetry] = []
        if let claude = claudeProbe(), !claude.windows.isEmpty {
            providers.append(
                ProviderTelemetry(
                    id: "claude",
                    displayName: "Claude",
                    plan: claude.plan,
                    windows: claude.windows
                )
            )
        }
        if let agWindows = antigravityProbe(), !agWindows.isEmpty {
            providers.append(
                ProviderTelemetry(
                    id: "antigravity",
                    displayName: "Antigravity",
                    plan: "Google AI Ultra",
                    windows: agWindows
                )
            )
        }

        let liveSnapshot = AgentTelemetrySnapshot(
            version: AgentTelemetrySnapshot.currentVersion,
            updatedAt: now,
            source: "cli",
            providers: providers,
            spending: nil
        )
        guard let output = encode(liveSnapshot) else {
            return (1, "", "Failed to encode AgentTelemetrySnapshot\n")
        }
        return (0, output, "")
    }

    private static func encode(_ snapshot: AgentTelemetrySnapshot) -> String? {
        guard let data = try? AgentTelemetryCoding.encoder().encode(snapshot),
              let text = String(data: data, encoding: .utf8) else {
            return nil
        }
        return text + "\n"
    }

    private static func usageText() -> String {
        "Usage: vitruvian-telemetry snapshot [--max-age <seconds>] [--live] [--file <path>]\n"
    }
}
