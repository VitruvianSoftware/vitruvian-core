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
import AgentTelemetryCLI
import Foundation
import XCTest

final class AgentTelemetryTests: XCTestCase {
    func testSnapshotRoundTripAndEqualsIgnoringTimestamp() throws {
        let resetDate = Date(timeIntervalSince1970: 1_800_000_000)
        let first = AgentTelemetrySnapshot(
            updatedAt: Date(timeIntervalSince1970: 1_796_718_000),
            source: "atrium",
            providers: [
                ProviderTelemetry(
                    id: "claude",
                    displayName: "Claude",
                    account: "james@example.com",
                    plan: "Max",
                    windows: [
                        QuotaWindow(
                            id: "claude.sd",
                            label: "Weekly · all models",
                            shortLabel: "Claude 7 d",
                            kind: .weekly,
                            minutes: 10_080,
                            usedPercent: 50,
                            resetsAt: resetDate
                        ),
                    ]
                ),
            ],
            spending: TotalSpending(
                todayUsd: 154,
                thirtyDayUsd: 3991,
                todayTokens: 2_400_000,
                thirtyDayTokens: 14_000_000_000,
                cacheHitPercent: 88
            )
        )
        let second = AgentTelemetrySnapshot(
            updatedAt: Date(timeIntervalSince1970: 1_796_718_050),
            source: first.source,
            providers: first.providers,
            spending: first.spending
        )
        XCTAssertTrue(first.equalsIgnoringTimestamp(second))

        let encoded = try AgentTelemetryCoding.encoder().encode(first)
        let decoded = try AgentTelemetryCoding.decoder().decode(AgentTelemetrySnapshot.self, from: encoded)
        XCTAssertEqual(decoded, first)
        XCTAssertEqual(decoded.providers[0].windows[0].remainingPercent, 50)
    }

    func testStoreSaveLoadPermissionsAndMaxAge() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appending(path: "agent-telemetry-tests-\(UUID().uuidString)", directoryHint: .isDirectory)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let target = tmp.appending(path: "nested/agent-telemetry.json", directoryHint: .notDirectory)
        let now = Date(timeIntervalSince1970: 1_796_718_500)
        let snap = AgentTelemetrySnapshot(
            updatedAt: now.addingTimeInterval(-60),
            source: "atrium",
            providers: []
        )
        try AgentTelemetryStore.save(snap, to: target)

        let attrs = try FileManager.default.attributesOfItem(atPath: target.path)
        let perms = (attrs[.posixPermissions] as? NSNumber)?.intValue
        XCTAssertEqual(perms, 0o600)

        XCTAssertNotNil(AgentTelemetryStore.load(from: target, maxAge: 300, now: now))
        XCTAssertNil(AgentTelemetryStore.load(from: target, maxAge: 30, now: now))

        let envLoaded = AgentTelemetryStore.loadLatest(
            home: tmp,
            environment: [AgentTelemetryStore.envOverride: target.path],
            maxAge: 300,
            now: now
        )
        XCTAssertEqual(envLoaded, snap)
    }

    func testAntigravityParseQuotaResponse() {
        let payload = """
        noisy prefix line
        {
          "command": {
            "name": "usage",
            "data": {
              "groups": [
                {
                  "name": "Gemini Models",
                  "buckets": [
                    {
                      "id": "gemini-weekly",
                      "remaining_fraction": 0.74,
                      "reset_time": "2026-12-12T21:55:59Z"
                    },
                    {
                      "id": "gemini-5h",
                      "remaining_fraction": 0.82,
                      "reset_time": "2026-12-08T10:51:51Z"
                    }
                  ]
                },
                {
                  "name": "Claude and GPT models",
                  "buckets": [
                    {
                      "id": "3p-weekly",
                      "remaining_fraction": 0.95,
                      "reset_time": "2026-12-08T19:32:29Z"
                    },
                    {
                      "id": "3p-5h",
                      "remaining_fraction": 1.0,
                      "reset_time": "1970-01-01T00:00:00Z"
                    }
                  ]
                }
              ]
            }
          }
        }
        trailer
        """
        let windows = AntigravityQuotaReader.parseQuotaResponse(Data(payload.utf8))
        XCTAssertEqual(windows?.count, 4)
        XCTAssertEqual(windows?[0].id, "gemini-5h")
        XCTAssertEqual(windows?[0].shortLabel, "Gemini 5 h")
        XCTAssertEqual(windows?[0].usedPercent ?? -1, 18, accuracy: 0.01)
        XCTAssertEqual(windows?[1].id, "gemini-weekly")
        XCTAssertEqual(windows?[2].id, "3p-5h")
        XCTAssertNil(windows?[2].resetsAt)
        XCTAssertEqual(windows?[3].id, "3p-weekly")
    }

    func testClaudeParseUsageResponseAndEnvSanitization() throws {
        let observed = Date(timeIntervalSince1970: 1_796_718_000)
        let payload = """
        {
          "subscription_type": "max",
          "rate_limits_available": true,
          "rate_limits": {
            "seven_day": {
              "utilization": 50,
              "resets_at": "2026-12-10T06:00:00.428949+00:00"
            },
            "limits": [
              {
                "kind": "session",
                "group": "session",
                "percent": 15,
                "resets_at": "2026-12-08T19:00:00Z"
              },
              {
                "kind": "weekly_scoped",
                "group": "weekly",
                "percent": 0,
                "resets_at": "2026-12-10T06:00:00Z",
                "scope": { "model": { "display_name": "Fable" } }
              }
            ]
          }
        }
        """
        let summary = ClaudeQuotaReader.parseUsageResponse(Data(payload.utf8), observed: observed)
        XCTAssertEqual(summary?.plan, "Max")
        XCTAssertEqual(summary?.windows.map(\.id), ["claude.fh", "claude.sd", "claude-weekly-scoped-fable"])
        XCTAssertEqual(summary?.windows[0].usedPercent, 15)
        XCTAssertEqual(summary?.windows[1].usedPercent, 50)

        let unavailable = #"{"rate_limits_available":false,"rate_limits":{}}"#
        XCTAssertNil(ClaudeQuotaReader.parseUsageResponse(Data(unavailable.utf8), observed: observed))

        let tmp = FileManager.default.temporaryDirectory
            .appending(path: "claude-env-\(UUID().uuidString)", directoryHint: .isDirectory)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let claudeDir = tmp.appending(path: ".claude", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: claudeDir, withIntermediateDirectories: true)
        try Data(#"{"env":{"HTTPS_PROXY":"http://127.0.0.1:8888","DISABLE_TELEMETRY":true}}"#.utf8)
            .write(to: claudeDir.appending(path: "settings.json"))

        let env = ClaudeQuotaReader.cliEnvironment(
            base: [
                "PATH": "/usr/bin",
                "CLAUDECODE": "1",
                "CLAUDE_API_KEY": "secret",
                "ANTHROPIC_API_KEY": "secret",
                "CLAUDE_CONFIG_DIR": claudeDir.path,
            ],
            home: tmp
        )
        XCTAssertNil(env["CLAUDECODE"])
        XCTAssertNil(env["CLAUDE_API_KEY"])
        XCTAssertNil(env["ANTHROPIC_API_KEY"])
        XCTAssertEqual(env["CLAUDE_CONFIG_DIR"], claudeDir.path)
        XCTAssertEqual(env["DISABLE_AUTOUPDATER"], "1")
        XCTAssertEqual(env["HTTPS_PROXY"], "http://127.0.0.1:8888")
        XCTAssertEqual(env["DISABLE_TELEMETRY"], "true")
    }

    func testCLIRunUsesFreshCacheAndFallsBackWhenStale() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appending(path: "telemetry-cli-\(UUID().uuidString)", directoryHint: .isDirectory)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let file = tmp.appending(path: "agent-telemetry.json")
        let now = Date(timeIntervalSince1970: 1_796_718_500)
        let cached = AgentTelemetrySnapshot(
            updatedAt: now.addingTimeInterval(-30),
            source: "atrium",
            providers: [
                ProviderTelemetry(id: "opencode", displayName: "OpenCode", windows: []),
            ]
        )
        try AgentTelemetryStore.save(cached, to: file)

        let cacheHit = AgentTelemetryCLI.run(
            arguments: ["vitruvian-telemetry", "snapshot", "--max-age", "300", "--file", file.path],
            home: tmp,
            environment: [:],
            now: now,
            claudeProbe: {
                XCTFail("Should not invoke live probe when cache is fresh")
                return nil
            },
            antigravityProbe: {
                XCTFail("Should not invoke live probe when cache is fresh")
                return nil
            }
        )
        XCTAssertEqual(cacheHit.exitCode, 0)
        let decodedHit = try AgentTelemetryCoding.decoder().decode(
            AgentTelemetrySnapshot.self,
            from: Data(cacheHit.stdout.utf8)
        )
        XCTAssertEqual(decodedHit.source, "atrium")
        XCTAssertEqual(decodedHit.providers.map(\.id), ["opencode"])

        let liveFallback = AgentTelemetryCLI.run(
            arguments: ["vitruvian-telemetry", "snapshot", "--max-age", "5", "--file", file.path],
            home: tmp,
            environment: [:],
            now: now,
            claudeProbe: {
                ClaudeQuotaReader.Summary(
                    windows: [
                        QuotaWindow(
                            id: "claude.sd",
                            label: "Weekly · all models",
                            shortLabel: "Claude 7 d",
                            kind: .weekly,
                            usedPercent: 50,
                            resetsAt: now.addingTimeInterval(3600)
                        ),
                    ],
                    plan: "Max"
                )
            },
            antigravityProbe: {
                [
                    QuotaWindow(
                        id: "gemini-5h",
                        label: "Gemini 5-hour",
                        shortLabel: "Gemini 5 h",
                        kind: .session,
                        usedPercent: 18,
                        resetsAt: now.addingTimeInterval(1800)
                    ),
                ]
            }
        )
        XCTAssertEqual(liveFallback.exitCode, 0)
        let decodedLive = try AgentTelemetryCoding.decoder().decode(
            AgentTelemetrySnapshot.self,
            from: Data(liveFallback.stdout.utf8)
        )
        XCTAssertEqual(decodedLive.source, "cli")
        XCTAssertEqual(decodedLive.providers.map(\.id), ["claude", "antigravity"])
    }

    func testParseISO8601CachedAndConcurrent() {
        let fractional = AgentTelemetryCoding.parseISO8601("2026-12-10T06:00:00.428949+00:00")
        XCTAssertNotNil(fractional)
        let plain = AgentTelemetryCoding.parseISO8601(" 2026-12-08T10:51:51Z ")
        XCTAssertNotNil(plain)
        XCTAssertNil(AgentTelemetryCoding.parseISO8601("1970-01-01T00:00:00Z"))
        XCTAssertNil(AgentTelemetryCoding.parseISO8601(""))
        XCTAssertNil(AgentTelemetryCoding.parseISO8601("not-a-date"))

        final class FlagBox: @unchecked Sendable {
            private let lock = NSLock()
            var ok = true
            func fail() { lock.withLock { ok = false } }
        }
        let status = FlagBox()
        DispatchQueue.concurrentPerform(iterations: 64) { index in
            let sample = index.isMultiple(of: 2)
                ? "2026-12-10T06:00:00.428949+00:00"
                : "2026-12-08T10:51:51Z"
            let expected = index.isMultiple(of: 2) ? fractional : plain
            if AgentTelemetryCoding.parseISO8601(sample) != expected {
                status.fail()
            }
        }
        XCTAssertTrue(status.ok)
    }
}
