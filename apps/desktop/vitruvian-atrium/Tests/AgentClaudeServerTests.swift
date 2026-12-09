// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Foundation
import VitruvianAtriumCore
import VitruvianAtriumServices
import VitruvianAtriumUI

enum AgentClaudeServerTests {
    static func run(_ suite: TestSuite) {
        alerts(suite)
        checks(suite)
        codexbar(suite)
        discovery(suite)
        let now = AgentTimestamp.parse("2026-10-15T07:00:00Z")!
        func result(_ used: Any = 62, resets: Any = "2026-10-15T10:39:59.973389+00:00") -> [String: Any] {
            ["rate_limits_available": true, "rate_limits": [
                "five_hour": ["utilization": used, "resets_at": resets],
                "seven_day": ["utilization": 9, "resets_at": "2026-10-17T22:59:59.973411+00:00"],
                "seven_day_opus": ["utilization": 70, "resets_at": "2026-10-17T22:59:59Z"],
                "seven_day_sonnet": NSNull()]]
        }
        let limits = AgentClaudeServer.limits(result(), observed: now)
        suite.expect(limits?.source == .account && limits?.observedAt == now
                        && limits?.windows.map(\.usedPercent) == [62, 9, 70]
                        && limits?.windows.map(\.id) == ["claude.fh", "claude.sd", "claude.so"]
                        && limits?.windows.last?.scope == "Opus"
                        && limits?.windows.first?.resetsAt == AgentTimestamp.parse("2026-10-15T10:39:59.973389Z")
                        && limits?.windows.first?.estimatedResetsAt == nil,
                     "structured CLI usage preserves account-wide percentages, model windows and exact resets")
        let liveReply: [String: Any] = [
            "rate_limits_available": true,
            "rate_limits": [
                "five_hour": NSNull(),
                "seven_day": ["utilization": 28, "resets_at": "2026-11-12T05:59:59.963127+00:00"],
                "seven_day_opus": NSNull(),
                "seven_day_sonnet": NSNull(),
                "limits": [
                    ["kind": "weekly_all", "group": "weekly", "percent": 28,
                     "resets_at": "2026-11-12T05:59:59.963127+00:00", "severity": "normal",
                     "is_active": true, "scope": NSNull()],
                    ["kind": "weekly_scoped", "group": "weekly", "percent": 1,
                     "resets_at": "2026-11-12T05:59:59.963277+00:00", "severity": "normal",
                     "is_active": false, "scope": ["model": ["display_name": "Fable", "id": NSNull()], "surface": NSNull()]]
                ],
                "model_scoped": [["display_name": "Fable", "utilization": 1, "resets_at": "2026-11-12T05:59:59.963277+00:00"]]
            ]
        ]
        let live = AgentClaudeServer.limits(liveReply, observed: now)
        suite.expect(live?.windows.map(\.id) == ["claude.sd", "claude-weekly-scoped-fable"]
                        && live?.windows.map(\.usedPercent) == [28, 1]
                        && live?.windows.map(\.scope) == [nil, "Fable"]
                        && live?.windows.map(\.name) == ["Weekly · all models", "Weekly · Fable"],
                     "the 2.1.318 limits list builds the official all-models and model-scoped weekly rows without a session")
        let mixedReply: [String: Any] = [
            "rate_limits_available": true,
            "rate_limits": [
                "five_hour": ["utilization": 45, "resets_at": "2026-10-15T10:39:59.973389+00:00"],
                "seven_day": ["utilization": 99, "resets_at": "2026-11-12T05:59:59.963127+00:00"],
                "limits": [
                    ["kind": "weekly_all", "group": "weekly", "percent": 28,
                     "resets_at": "2026-11-12T05:59:59.963127+00:00", "scope": NSNull()],
                    ["kind": "weekly_scoped", "group": "weekly", "percent": 1,
                     "resets_at": "2026-11-12T05:59:59.963277+00:00",
                     "scope": ["model": ["display_name": "Fable", "id": NSNull()]]]
                ]
            ]
        ]
        let mixed = AgentClaudeServer.limits(mixedReply, observed: now)
        suite.expect(mixed?.windows.map(\.id) == ["claude.fh", "claude.sd", "claude-weekly-scoped-fable"]
                        && mixed?.windows.map(\.usedPercent) == [45, 28, 1],
                     "a legacy five_hour window joins the limits list once at the front while seven_day does not duplicate claude.sd")
        let filteredReply: [String: Any] = [
            "rate_limits_available": true,
            "rate_limits": [
                "limits": [
                    ["kind": "weekly_all", "group": "weekly", "percent": true, "resets_at": "2026-11-12T05:59:59Z", "scope": NSNull()],
                    ["kind": "weekly_all", "group": "weekly", "percent": Double.nan, "resets_at": "2026-11-12T05:59:59Z", "scope": NSNull()],
                    ["kind": "weekly_all", "group": "weekly", "percent": Double.infinity, "resets_at": "2026-11-12T05:59:59Z", "scope": NSNull()],
                    ["kind": "weekly_all", "group": "weekly", "percent": 15, "resets_at": "2026-10-15T07:00:00Z", "scope": NSNull()],
                    ["kind": "weekly_scoped", "group": "weekly", "percent": 10, "resets_at": "2026-11-12T05:59:59Z",
                     "scope": ["model": ["id": "claude-fable"]]],
                    ["kind": "weekly_scoped", "group": "weekly", "percent": 10, "resets_at": "2026-11-12T05:59:59Z",
                     "scope": ["model": ["display_name": "   "]]],
                    ["kind": "monthly_all", "group": "monthly", "percent": 10, "resets_at": "2026-11-12T05:59:59Z", "scope": NSNull()],
                    ["kind": "five_hour", "group": "session", "percent": 12, "resets_at": "2026-10-15T10:39:59Z", "scope": NSNull()]
                ]
            ]
        ]
        let filtered = AgentClaudeServer.limits(filteredReply, observed: now)
        suite.expect(filtered?.windows.map(\.id) == ["claude.fh"]
                        && filtered?.windows.map(\.usedPercent) == [12],
                     "bool or non-finite percents, past resets, nameless scoped windows and unknown groups are dropped")
        suite.expect(limits?.windows.map(\.name) == ["Session", "Weekly · all models", "Weekly · Opus"]
                        && AgentLimitWindow(id: "claude.sn", kind: .weekly, minutes: 10_080, scope: "Sonnet",
                                            usedPercent: 10, resetsAt: nil).name == "Weekly · Sonnet"
                        && AgentLimitWindow(id: "other-fable", kind: .weekly, minutes: 10_080, scope: nil,
                                            usedPercent: 10, resetsAt: nil).name == "Fable weekly"
                        && AgentLimitWindow(id: "gemini-weekly", kind: .weekly, minutes: 10_080, scope: nil,
                                            usedPercent: 10, resetsAt: nil).name == "Gemini weekly"
                        && AgentLimitWindow(id: "3p-weekly", kind: .weekly, minutes: 10_080, scope: nil,
                                            usedPercent: 10, resetsAt: nil).name == "Claude/GPT weekly",
                     "Claude windows use the official middle-dot names while non-Claude and Antigravity names stay unchanged")
        let ordered = AgentClaudeServer.limits([
            "rate_limits_available": true,
            "rate_limits": [
                "limits": [
                    ["kind": "weekly_scoped", "group": "weekly", "percent": 4, "resets_at": "2026-11-12T05:59:59Z",
                     "scope": ["model": ["display_name": "Fable"]]],
                    ["kind": "weekly_all", "group": "weekly", "percent": 28, "resets_at": "2026-11-12T05:59:59Z", "scope": NSNull()],
                    ["kind": "five_hour", "group": "session", "percent": 12, "resets_at": "2026-10-15T10:39:59Z", "scope": NSNull()]
                ]
            ]
        ], observed: now)
        suite.expect(ordered?.windows.map(\.id) == ["claude.fh", "claude.sd", "claude-weekly-scoped-fable"],
                     "session comes first and model weeklies last, whatever order the limits list gives")
        let renewed = AgentClaudeServer.limits([
            "rate_limits_available": true,
            "rate_limits": [
                "seven_day": ["utilization": 50, "resets_at": "2026-11-12T05:59:59Z"],
                "limits": [
                    ["kind": "weekly_all", "group": "weekly", "percent": 90, "resets_at": "2026-10-15T06:00:00Z", "scope": NSNull()]
                ]
            ]
        ], observed: now)
        suite.expect(renewed?.windows.map(\.id) == ["claude.sd"] && renewed?.windows.map(\.usedPercent) == [50],
                     "a listed weekly that renewed before the reading falls back to the legacy seven_day window")
        let oddPercents = AgentClaudeServer.limits([
            "rate_limits_available": true,
            "rate_limits": [
                "limits": [
                    ["kind": "weekly_all", "group": "weekly", "percent": NSNull(), "resets_at": NSNull(), "scope": NSNull()],
                    ["kind": "weekly_scoped", "group": "weekly", "percent": "12", "resets_at": NSNull(),
                     "scope": ["model": ["display_name": "Fable"]]]
                ]
            ]
        ], observed: now)
        suite.expect(oddPercents == nil,
                     "a null or text percent is never read as usage")
        let clashing = AgentClaudeServer.limits([
            "rate_limits_available": true,
            "rate_limits": [
                "limits": [
                    ["kind": "weekly_scoped", "group": "weekly", "percent": 3, "resets_at": "2026-11-12T05:59:59Z",
                     "scope": ["model": ["display_name": "Gemini 5h"]]]
                ]
            ]
        ], observed: now)
        suite.expect(clashing?.windows.map(\.name) == ["Weekly · Gemini 5h"],
                     "a Claude model whose name contains an Antigravity label keeps its Claude name")
        let deduplicatedScoped = AgentClaudeServer.limits([
            "rate_limits_available": true,
            "rate_limits": [
                "seven_day_opus": ["utilization": 70, "resets_at": "2026-11-12T05:59:59Z"],
                "seven_day_sonnet": ["utilization": 55, "resets_at": "2026-11-12T05:59:59Z"],
                "limits": [
                    ["kind": "weekly_all", "group": "weekly", "percent": 28, "resets_at": "2026-11-12T05:59:59Z", "scope": NSNull()],
                    ["kind": "weekly_scoped", "group": "weekly", "percent": 14, "resets_at": "2026-11-12T05:59:59Z",
                     "scope": ["model": ["display_name": "opus"]]],
                    ["kind": "weekly_scoped", "group": "weekly", "percent": 8, "resets_at": "2026-11-12T05:59:59Z",
                     "scope": ["model": ["display_name": "SONNET"]]]
                ]
            ]
        ], observed: now)
        suite.expect(deduplicatedScoped?.windows.map(\.id) == ["claude.sd", "claude-weekly-scoped-opus", "claude-weekly-scoped-sonnet"]
                        && deduplicatedScoped?.windows.map(\.usedPercent) == [28, 14, 8],
                     "legacy seven_day_opus and seven_day_sonnet do not duplicate scoped weeklies for the same model regardless of case")
        let cardOrdered = NotchAgentsView.claudeWindows([
            AgentLimitWindow(id: "claude-weekly-scoped-opus", kind: .weekly, minutes: 10_080, scope: "Opus", usedPercent: 14, resetsAt: nil),
            AgentLimitWindow(id: "claude-weekly-scoped-fable", kind: .weekly, minutes: 10_080, scope: "Fable", usedPercent: 1, resetsAt: nil),
            AgentLimitWindow(id: "claude.sd", kind: .weekly, minutes: 10_080, scope: nil, usedPercent: 28, resetsAt: nil),
            AgentLimitWindow(id: "claude.fh", kind: .session, minutes: 300, scope: nil, usedPercent: 12, resetsAt: nil)
        ])
        suite.expect(cardOrdered.map(\.id) == ["claude.fh", "claude.sd", "claude-weekly-scoped-opus", "claude-weekly-scoped-fable"],
                     "the Claude card orders session first, then all-models weekly, then scoped weeklies in their listed order")
        suite.expect(AgentClaudeServer.limits(["rate_limits_available": false], observed: now) == nil
                        && AgentClaudeServer.limits(["rate_limits_available": true, "rate_limits": NSNull()], observed: now) == nil,
                     "unsupported or unavailable accounts never produce invented limits")
        for used: Any in [true, "62", NSNull()] {
            suite.expect(AgentClaudeServer.limits(result(used), observed: now)?.windows.map(\.kind) == [.weekly, .weekly],
                         "invalid percentages cannot replace a known session limit")
        }
        suite.expect(AgentClaudeServer.limits(result(-1), observed: now)?.windows.first?.usedPercent == 0
                        && AgentClaudeServer.limits(result(101), observed: now)?.windows.first?.usedPercent == 100,
                     "account percentages outside 0 to 100 are clamped as the Claude app history is")
        let idle = AgentClaudeServer.limits(result(0, resets: NSNull()), observed: now)
        suite.expect(idle?.windows.first.map { $0.kind == .session && $0.usedPercent == 0 && $0.resetsAt == nil } == true
                        && AgentClaudeServer.limits(result(0, resets: "2026-10-15T06:00:00Z"), observed: now)?
                            .windows.map(\.kind) == [.weekly, .weekly]
                        && AgentClaudeServer.current(idle, now: now.addingTimeInterval(4 * 3_600))?.windows.first?.kind == .session
                        && AgentClaudeServer.current(idle, now: now.addingTimeInterval(5 * 3_600))?.windows.first?.kind == .weekly,
                     "an idle session without a renewal keeps its row for as long as the Claude app history would")
        suite.expect(AgentClaudeServer.interval(after: nil, pageVisible: true) == 60
                        && AgentClaudeServer.interval(after: nil, pageVisible: false) == 300
                        && AgentClaudeServer.interval(after: .unreachable, pageVisible: true) == 300
                        && [AgentClaudeServer.Failure.missing, .needsSignIn, .outdated].allSatisfy {
                            AgentClaudeServer.interval(after: $0, pageVisible: true) == 1_800 },
                     "Claude Code is asked every minute only while the AI page shows, and rarely after a failure only the person can fix")
        suite.expect([0, 1, 2, 3, 4, 9].map { AgentClaudeServer.interval(after: .unreachable, repeated: $0, pageVisible: true) }
                        == [300, 300, 600, 1_200, 1_800, 1_800],
                     "Claude Code that keeps failing to answer is asked half as often each time, down to every half hour")
        suite.expect(AgentClaudeServer.current(limits, now: AgentTimestamp.parse("2026-10-15T11:00:00Z")!)?
            .windows.map(\.kind) == [.weekly, .weekly]
            && AgentClaudeServer.current(limits, now: AgentTimestamp.parse("2026-10-18T00:00:00Z")!) == nil,
                     "passed renewals expire independently without claiming zero remote usage")
        let folder = FileManager.default.temporaryDirectory.appending(path: "vitruvian-claude-server-\(UUID())")
        defer { try? FileManager.default.removeItem(at: folder) }
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            // `--setting-sources ""` leaves out the person's user settings,
            // so their opt-outs come along by name, and only those.
            let settings = folder.appending(path: ".claude/settings.json")
            try FileManager.default.createDirectory(at: settings.deletingLastPathComponent(), withIntermediateDirectories: true)
            try JSONSerialization.data(withJSONObject: ["env": ["DISABLE_TELEMETRY": "1", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": 1,
                                                                "ANTHROPIC_BASE_URL": "https://example.invalid",
                                                                "HTTPS_PROXY": "http://proxy.invalid:8080", "NO_PROXY": "localhost",
                                                                "NODE_EXTRA_CA_CERTS": "/etc/proxy.pem"]]).write(to: settings)
            let child = AgentClaudeServer.environment(["PATH": "/usr/bin", "CLAUDECODE": "1", "DISABLE_ERROR_REPORTING": "1",
                                                       "HTTP_PROXY": "http://other.invalid"], home: folder)
            try FileManager.default.removeItem(at: settings)
            suite.expect(child == ["PATH": "/usr/bin", "DISABLE_AUTOUPDATER": "1", "DISABLE_TELEMETRY": "1",
                                   "DISABLE_ERROR_REPORTING": "1", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
                                   "HTTP_PROXY": "http://other.invalid", "HTTPS_PROXY": "http://proxy.invalid:8080",
                                   "NO_PROXY": "localhost", "NODE_EXTRA_CA_CERTS": "/etc/proxy.pem"]
                            && AgentClaudeServer.environment(["PATH": "/usr/bin"], home: folder)
                                == ["PATH": "/usr/bin", "DISABLE_AUTOUPDATER": "1"],
                         "a check keeps the person's Claude Code opt-outs and proxy, never updates it and turns nothing else off")
            let tool = folder.appending(path: "claude")
            try Data(standIn.utf8).write(to: tool)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: tool.path)
            func run(_ mode: String, timeout: TimeInterval = 2) -> Result<AgentClaudeServer.Summary, AgentClaudeServer.Failure> {
                AgentClaudeServer.Request().run(tool, home: folder,
                    environment: ["PATH": "/usr/bin:/bin", "HOME": folder.path, "STAND_IN": mode, "CLAUDECODE": "nested"],
                    timeout: timeout)
            }
            let summary = try? run("ok").get()
            suite.expect(summary?.limits.windows.map(\.usedPercent) == [100, 9],
                         "a CLI conversation initializes and asks get_usage without a user prompt, hooks, tools or MCP")
            suite.expect(run("old") == .failure(.outdated) && run("unsupported") == .failure(.outdated)
                            && run("signedOut") == .failure(.needsSignIn) && run("unavailable") == .failure(.unreachable),
                         "old CLIs, signed-out accounts and temporary failures retain distinct outcomes")
            // After a failed fetch Claude Code answers from the copy it saved,
            // which is no new reading; one saved as it exits is.
            let saved = folder.appending(path: ".claude.json")
            func save(fetched: Date) throws {
                try JSONSerialization.data(withJSONObject: ["cachedUsageUtilization":
                    ["fetchedAtMs": fetched.timeIntervalSince1970 * 1_000, "utilization": [:] as [String: Any]]]).write(to: saved)
            }
            try save(fetched: Date().addingTimeInterval(-30 * 60))
            let seeded = run("ok")
            let checked = Date()
            let exited = try? run("saves").get()
            let recent = Date().addingTimeInterval(-5)
            try save(fetched: recent)
            let reused = try? run("ok").get()
            try? FileManager.default.removeItem(at: saved)
            suite.expect(seeded == .failure(.unreachable)
                            && (exited?.limits.observedAt).map { $0 > checked.addingTimeInterval(-1) && $0 <= Date() } == true
                            && abs((reused?.limits.observedAt ?? .distantPast).timeIntervalSince(recent)) < 0.01,
                         "an answer from Claude Code's saved copy keeps its own time and an old copy is a failure")
            let began = Date()
            suite.expect(run("silent", timeout: 0.15) == .failure(.unreachable)
                            && run("exit") == .failure(.unreachable) && Date().timeIntervalSince(began) < 2,
                         "a silent or exited CLI cannot block the caller past its bounded deadline")
            let request = AgentClaudeServer.Request()
            DispatchQueue.global().asyncAfter(deadline: .now() + 0.1) { request.cancel() }
            let cancelling = Date()
            let cancelled = request.run(tool, home: folder, environment: ["PATH": "/usr/bin:/bin", "STAND_IN": "silent"], timeout: 10)
            suite.expect(cancelled == .failure(.unreachable) && Date().timeIntervalSince(cancelling) < 4,
                         "pause or disable closes an active CLI request rather than waiting for its full timeout")
            let missing = AgentClaudeServer.executable(home: folder, searchPath: nil)
            suite.expect(missing != tool, "CLI discovery never guesses an executable from a project folder")
            // The service's source choice against the Claude app's history,
            // read through its own parser, including after expiry and a
            // failed refresh.
            func desktop(at time: Date, session: Int) throws -> AgentLimits? {
                let data = try JSONSerialization.data(withJSONObject: ["version": 2, "samples": [[
                    "t": time.timeIntervalSince1970 * 1000, "org": "account", "u": ["fh": session, "sd": 8]]]])
                return AgentClaudeAppUsage.limits(from: AgentClaudeAppUsage.samples(from: data) ?? [], now: time,
                                                  organization: "account")
            }
            let older = try desktop(at: now.addingTimeInterval(-60), session: 34)
            suite.expect(older != nil && AgentUsageService.claudeLimits(desktop: older, account: limits, now: now) == limits,
                         "periodic desktop reads cannot overwrite a newer account reading")
            suite.expect(AgentUsageService.claudeLimits(desktop: older, account: limits,
                                                        now: now.addingTimeInterval(60))?.observedAt == now,
                         "a failed refresh leaves the last account observation time unchanged")
            // The app saves after the last check: its latest possible renewal
            // must not trade places with the exact one, or the warning repeats.
            let newer = try desktop(at: now.addingTimeInterval(120), session: 90)
            let kept = AgentUsageService.claudeLimits(desktop: newer, account: limits,
                                                      now: now.addingTimeInterval(150))?.source == .account
            let later = now.addingTimeInterval(AgentClaudeAppUsage.freshness + 60)
            suite.expect(kept && AgentUsageService.claudeLimits(desktop: newer, account: limits, now: later)?.source == .claudeApp,
                         "a recent account reading keeps its place when the Claude app saves a newer one")
            suite.expect(AgentUsageService.claudeLimits(desktop: older, account: nil, now: now)?.source == .claudeApp,
                         "desktop history remains a fallback when the CLI is unavailable")
        } catch { suite.expect(false, "Claude CLI fixture: \(error)") }
    }

    /// What the service does with each reading: the Claude reading it
    /// shows, then the warnings and renewals it brings, all through the
    /// service's own rules.
    private final class Replay {
        let store = AgentUsageStore()
        var previous: [AgentProvider: AgentLimits] = [:]
        var warned: [String: (provider: AgentProvider, window: AgentLimitWindow)] = [:]
        var samples: [AgentClaudeAppUsage.Sample] = []
        var account: AgentLimits?
        var events: [String] = []

        init() { store.reportsTransitions = true }

        func tick(at now: Date) {
            let start = AgentClaudeAppUsage.sessionStart(store.records, samples: samples, organization: "account")
            let desktop = AgentClaudeAppUsage.limits(from: samples, now: now, sessionStart: start,
                                                     organization: "account")
            AgentUsageService.showClaudeLimits(desktop: desktop, account: account, now: now, in: store)
            let found = AgentUsageService.limitEvents(store.limits, previous: previous, warned: &warned,
                                                      threshold: NotchAgentSupport.defaultLimitThreshold)
                + AgentUsageService.renewalEvents(warned: &warned, now: now)
            previous = store.limits
            let time = ISO8601DateFormatter().string(from: now)
            for event in found {
                switch event {
                case .limitWarning(_, let window): events.append("warning \(window.id) \(time)")
                case .limitReset(_, let window): events.append("reset \(window.id) \(time)")
                default: events.append("other \(time)")
                }
            }
        }
    }

    /// The reading and alert rules, replayed tick by tick over what the
    /// account and the Claude app report.
    private static func alerts(_ suite: TestSuite) {
        let at = { (time: String) in AgentTimestamp.parse(time)! }
        func host() -> Replay { Replay() }
        func account(_ used: Double, resets: String, at observed: String) -> AgentLimits {
            AgentLimits(provider: .claude, windows: [AgentLimitWindow(id: "claude.fh", kind: .session, minutes: 300, scope: nil,
                                                                       usedPercent: used, resetsAt: at(resets))],
                        observedAt: at(observed), source: .account)
        }
        // One tick: what the Claude app saved and Claude Code answered so far.
        func tick(_ host: Replay, _ time: String, app samples: [(String, [String: Any])]? = nil,
                  account reading: AgentLimits? = nil) throws {
            if let samples {
                let data = try JSONSerialization.data(withJSONObject: ["version": 2, "samples": samples.map { sample, used in
                    ["t": at(sample).timeIntervalSince1970 * 1_000, "org": "account", "u": used] }])
                host.samples = AgentClaudeAppUsage.samples(from: data) ?? []
            }
            if let reading { host.account = reading }
            host.tick(at: at(time))
        }
        do {
            // The session began at 02:40 and renews at 07:40. The Claude app's
            // readings place its start no later than 02:47, so the latest it
            // can renew is 07:47.
            let opened: [(String, [String: Any])] = [("2026-10-15T02:35:00Z", ["fh": 0]), ("2026-10-15T02:47:00Z", ["fh": 4])]
            let handover = host()
            try tick(handover, "2026-10-15T06:50:30Z", app: opened,
                     account: account(70, resets: "2026-10-15T07:40:00Z", at: "2026-10-15T06:50:00Z"))
            try tick(handover, "2026-10-15T07:00:30Z", account: account(92, resets: "2026-10-15T07:40:00Z", at: "2026-10-15T07:00:00Z"))
            // Claude Code stops answering, and half an hour on the app's reading takes over.
            try tick(handover, "2026-10-15T07:31:30Z", app: opened + [("2026-10-15T07:31:00Z", ["fh": 95])])
            try tick(handover, "2026-10-15T07:40:30Z")
            // Another Mac spent most of the next session before this one looked again.
            try tick(handover, "2026-10-15T07:50:30Z", account: account(85, resets: "2026-10-15T12:50:00Z", at: "2026-10-15T07:50:00Z"))
            suite.expect(handover.events == ["warning claude.fh 2026-10-15T07:00:30Z", "reset claude.fh 2026-10-15T07:40:30Z",
                                             "warning claude.fh 2026-10-15T07:50:30Z"],
                         "the Claude app taking over a warned session warns no more, renews at the account's time and warns after a real renewal")
            // At launch the app's reading is the baseline; the account answers
            // with the exact renewal, then the app takes over again.
            let launched = host()
            try tick(launched, "2026-10-15T07:01:30Z", app: opened + [("2026-10-15T07:01:00Z", ["fh": 92])])
            try tick(launched, "2026-10-15T07:02:30Z", account: account(92, resets: "2026-10-15T07:40:00Z", at: "2026-10-15T07:02:00Z"))
            try tick(launched, "2026-10-15T07:33:00Z", app: opened + [("2026-10-15T07:01:00Z", ["fh": 92]),
                                                                       ("2026-10-15T07:32:00Z", ["fh": 96])])
            suite.expect(launched.events.isEmpty,
                         "a session past the threshold at launch stays quiet whichever source reads it")
            // #3114's banked history: two weeks renew on Saturday, then a reset
            // used on Wednesday empties the warned week, which keeps its
            // Saturday renewal. The drop is the news, once.
            let weeks: [(String, [String: Any])] = [
                ("2026-09-19T11:56:00Z", ["sd": 100]), ("2026-09-19T12:01:00Z", ["sd": 0]),
                ("2026-09-26T11:56:00Z", ["sd": 100]), ("2026-09-26T12:01:00Z", ["sd": 0]),
                ("2026-10-01T08:48:00Z", ["sd": 100]), ("2026-10-01T08:53:00Z", ["sd": 0]),
                ("2026-10-01T10:00:00Z", ["fh": 5, "sd": 4])]
            let banked = host()
            for count in 4...weeks.count {
                try tick(banked, ISO8601DateFormatter().string(from: at(weeks[count - 1].0).addingTimeInterval(30)),
                         app: Array(weeks.prefix(count)))
            }
            for time in ["2026-10-02T12:00:00Z", "2026-10-03T11:59:00Z", "2026-10-03T12:00:30Z", "2026-10-03T13:00:00Z"] {
                try tick(banked, time)
            }
            suite.expect(banked.events == ["warning claude.sd 2026-10-01T08:48:30Z", "reset claude.sd 2026-10-01T08:53:30Z"],
                         "a reset used mid-week renews a warned week at the drop, not again at the renewal it kept")
            // A session began on another device at 01:30 while the Mac slept.
            // The Claude app's readings place its end no later than 10:00, and
            // Claude Code answers only after the next session began at 06:30.
            let slept = host()
            let night: [(String, [String: Any])] = [("2026-10-15T01:00:00Z", ["fh": 0])]
            try tick(slept, "2026-10-15T01:00:30Z", app: night)
            try tick(slept, "2026-10-15T05:00:30Z", app: night + [("2026-10-15T05:00:00Z", ["fh": 85])])
            try tick(slept, "2026-10-15T07:00:30Z", account: account(90, resets: "2026-10-15T11:30:00Z", at: "2026-10-15T07:00:00Z"))
            for time in ["2026-10-15T10:00:30Z", "2026-10-15T11:30:30Z"] { try tick(slept, time) }
            suite.expect(slept.events == ["warning claude.fh 2026-10-15T05:00:30Z", "warning claude.fh 2026-10-15T07:00:30Z",
                                          "reset claude.fh 2026-10-15T11:30:30Z"],
                         "a session that began after the last reading warns, and the one before it does not renew over it")
        } catch { suite.expect(false, "Claude alert fixture: \(error)") }
    }

    /// CodexBar Claude usage fallback parsing and freshness guarding.
    private static func codexbar(_ suite: TestSuite) {
        let now = AgentTimestamp.parse("2026-12-09T08:44:06Z")!
        let syntheticPayload: [String: Any] = [
            "primary": ["usedPercent": 55, "windowMinutes": 300],
            "secondary": ["usedPercent": 55, "windowMinutes": 10080, "resetsAt": "2026-12-10T06:00:00Z"],
            "extraRateWindows": [
                ["id": "claude-weekly-scoped-fable", "title": "Fable only",
                 "window": ["usedPercent": 0, "windowMinutes": 10080, "resetsAt": "2026-12-10T06:00:00Z"]]
            ]
        ]
        let filtered = AgentUsageService.parseCodexBarClaudeLimits(usageObj: syntheticPayload, now: now)
        suite.expect(filtered?.windows.map(\.id) == ["claude.sd", "claude-weekly-scoped-fable"]
                        && filtered?.windows.map(\.usedPercent) == [55, 0]
                        && filtered?.windows.map(\.scope) == [nil, "Fable"],
                     "synthetic CodexBar primary 5h placeholder without resetsAt is omitted while weekly and extra windows remain")

        let validPrimary: [String: Any] = [
            "primary": ["usedPercent": 42, "windowMinutes": 300, "resetsAt": "2026-12-09T12:00:00Z"],
            "secondary": ["usedPercent": 55, "windowMinutes": 10080, "resetsAt": "2026-12-10T06:00:00Z"]
        ]
        let kept = AgentUsageService.parseCodexBarClaudeLimits(usageObj: validPrimary, now: now)
        suite.expect(kept?.windows.map(\.id) == ["claude.fh", "claude.sd"]
                        && kept?.windows.first?.usedPercent == 42,
                     "CodexBar primary 5h window is kept when resetsAt is in the future")

        let expiredPrimary: [String: Any] = [
            "primary": ["usedPercent": 90, "windowMinutes": 300, "resetsAt": "2026-12-09T07:00:00Z"],
            "secondary": ["usedPercent": 55, "windowMinutes": 10080, "resetsAt": "2026-12-10T06:00:00Z"]
        ]
        let droppedExpired = AgentUsageService.parseCodexBarClaudeLimits(usageObj: expiredPrimary, now: now)
        suite.expect(droppedExpired?.windows.map(\.id) == ["claude.sd"],
                     "CodexBar primary 5h window with past resetsAt is omitted")

        let freshDirect = AgentLimits(
            provider: .claude,
            windows: [AgentLimitWindow(id: "claude.sd", kind: .weekly, minutes: 10_080, scope: nil,
                                       usedPercent: 55, resetsAt: AgentTimestamp.parse("2026-12-10T06:00:00Z"))],
            observedAt: now.addingTimeInterval(-60),
            source: .account
        )
        let staleDirect = AgentLimits(
            provider: .claude,
            windows: [AgentLimitWindow(id: "claude.sd", kind: .weekly, minutes: 10_080, scope: nil,
                                       usedPercent: 55, resetsAt: AgentTimestamp.parse("2026-12-10T06:00:00Z"))],
            observedAt: now.addingTimeInterval(-(AgentClaudeAppUsage.freshness + 60)),
            source: .account
        )
        suite.expect(!AgentUsageService.shouldApplyCodexBarClaudeLimits(existing: freshDirect, now: now)
                        && AgentUsageService.shouldApplyCodexBarClaudeLimits(existing: staleDirect, now: now)
                        && AgentUsageService.shouldApplyCodexBarClaudeLimits(existing: nil, now: now),
                     "CodexBar limits only apply as a fallback when no fresh direct Claude reading exists")
    }

    /// The service's schedule for Claude Code's checks, over the state it
    /// keeps, run without a check.
    private static func checks(_ suite: TestSuite) {
        var attempted = Date.distantPast
        var failure: AgentClaudeServer.Failure?
        var unreachable = 0
        var online = true
        var pageVisible = false
        var now = Date(timeIntervalSince1970: 2_000_000)
        func due(at time: Date, inUse: Bool = true) -> Bool {
            AgentUsageService.claudeLimitsDue(at: time, attempted: attempted, failure: failure, unreachable: unreachable,
                                              online: online, pageVisible: pageVisible, limitsInUse: inUse)
        }
        func note(_ answer: AgentClaudeServer.Failure?) {
            failure = answer
            unreachable = AgentUsageService.unreachableChecks(after: answer, previous: unreachable)
        }
        func wait() -> TimeInterval {
            (1...180).map { TimeInterval($0) * 60 }.first { due(at: now + $0) } ?? -1
        }
        // A setup that never answers, such as one whose proxy Claude Code cannot see.
        var waits: [TimeInterval] = []
        for _ in 0..<5 {
            attempted = now
            note(.unreachable)
            waits.append(wait())
            now += waits.last ?? 0
        }
        suite.expect(waits == [300, 600, 1_200, 1_800, 1_800],
                     "Claude Code that never answers is asked less and less often, down to every half hour")
        // Another check fails as the network goes; back online the count starts over.
        attempted = now
        note(.unreachable)
        online = false
        let offline = !due(at: now + 86_400)
        online = true
        unreachable = AgentUsageService.unreachableChecks(online: true, previous: unreachable)
        suite.expect(offline && wait() == 300, "nothing asks Claude Code while the Mac is offline, and back online the wait starts over")
        for _ in 0..<3 { note(.unreachable) }
        note(nil)
        note(.unreachable)
        suite.expect(wait() == 300, "an answer starts the wait over")
        note(nil)
        let unused = !due(at: now + 86_400, inUse: false)
        pageVisible = true
        suite.expect(unused && due(at: now + 86_400),
                     "Claude Code is not asked while nothing shows or alerts on the limits")
        let shown = NotchAgentSupport.limitsInUse(pageShown: true, in: limitsDefaults())
        let hidden = NotchAgentSupport.limitsInUse(pageShown: false, in: limitsDefaults())
        suite.expect(shown && !hidden, "the page's Limits card counts as a use of the limits")
    }

    /// Preferences in which nothing but the page could use the limits.
    private static func limitsDefaults() -> UserDefaults {
        let domain = "com.vitruviansoftware.vitruvian.tests.claude-limits-use"
        let defaults = ScratchDefaults.suite(named: domain)!
        defaults.removePersistentDomain(forName: domain)
        defaults.set(false, forKey: DefaultsKey.notchAgentsLimitAlert)
        defaults.set(false, forKey: DefaultsKey.notchAgentsLiveActivity)
        defaults.set("music", forKey: DefaultsKey.notchIdleContent)
        defaults.set("", forKey: DefaultsKey.notchAgentsHiddenCards)
        return defaults
    }

    /// Where people install Claude Code, each in a home of its own, with
    /// stand-ins that only exit.
    private static func discovery(_ suite: TestSuite) {
        func home() throws -> URL {
            let home = FileManager.default.temporaryDirectory.appending(path: "vitruvian-claude-install-\(UUID())")
            try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
            return home
        }
        func make(_ relative: String, in home: URL, _ script: String = "#!/bin/sh\nexit 0\n") throws {
            let file = home.appending(path: relative)
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data(script.utf8).write(to: file)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: file.path)
        }
        // Only what is in the home: the Mac running the tests may have its own Claude Code.
        func found(_ home: URL) -> [String] {
            AgentClaudeServer.candidates(home: home).map(\.path)
                .filter { $0.hasPrefix(home.path + "/") && FileManager.default.isExecutableFile(atPath: $0) }
                .map { String($0.dropFirst(home.path.count + 1)) }
        }
        let layouts = [".volta/bin/claude", "Library/Application Support/fnm/aliases/default/bin/claude",
                       ".local/share/fnm/node-versions/v22.3.0/installation/bin/claude",
                       ".nvm/versions/node/v22.3.0/bin/claude", ".asdf/installs/nodejs/22.3.0/bin/claude",
                       ".local/share/mise/installs/node/22.3.0/bin/claude", ".bun/bin/claude", "Library/pnpm/claude",
                       ".npm-global/bin/claude"]
        var homes: [URL] = []
        defer { homes.forEach { try? FileManager.default.removeItem(at: $0) } }
        do {
            var missed: [String] = []
            for layout in layouts {
                let home = try home()
                homes.append(home)
                try make(layout, in: home)
                if found(home) != [layout] { missed.append(layout) }
            }
            suite.expect(missed.isEmpty, "Claude Code is found where version managers, Bun and pnpm keep it: missed \(missed)")
            let several = try home()
            homes.append(several)
            for version in ["v9.11.2", "v22.3.0", "v20.11.0"] { try make(".nvm/versions/node/\(version)/bin/claude", in: several) }
            // The Claude app's own copy has no sign-in of its own to check with.
            let bundled = "Library/Application Support/Claude/claude-code/2.1.299/4fa9694b7975"
            try make(bundled + "/claude.app/Contents/MacOS/claude", in: several)
            try make(bundled + "/.verified", in: several, "")
            let ordered = found(several)
            try make(".local/bin/claude", in: several)
            suite.expect(ordered == [".nvm/versions/node/v22.3.0/bin/claude", ".nvm/versions/node/v20.11.0/bin/claude",
                                     ".nvm/versions/node/v9.11.2/bin/claude"]
                            && found(several).first == ".local/bin/claude",
                         "the newest Node's Claude Code comes first, the person's own install before it, and never the Claude app's copy")
            // ~/.claude/local runs on Node, which may live only in a version manager.
            let local = try home()
            homes.append(local)
            try make(".claude/local/claude", in: local, "#!/usr/bin/env node\n")
            try make(".nvm/versions/node/v22.3.0/bin/node", in: local, "#!/bin/sh\nshift\nexec /bin/sh \"$HOME/stand-in\" \"$@\"\n")
            try Data(standIn.utf8).write(to: local.appending(path: "stand-in"))
            // Only the stand-in in this home ever runs, never a Claude Code of the Mac's.
            let tool = AgentClaudeServer.executable(home: local).flatMap { $0.path.hasPrefix(local.path + "/") ? $0 : nil }
            // Without Homebrew's folders, which may hold a Node of the Mac's.
            let path = AgentClaudeServer.searchPath(after: "/usr/bin:/bin", home: local)
            let answer = tool.map { tool in
                AgentClaudeServer.Request().run(tool, home: local,
                    environment: ["PATH": path, "HOME": local.path, "STAND_IN": "ok"], timeout: 5)
            }
            suite.expect(tool?.path.hasSuffix("/.claude/local/claude") == true
                            && (try? answer?.get())?.limits.windows.isEmpty == false && path.hasPrefix("/usr/bin:/bin:"),
                         "a Claude Code in ~/.claude/local runs on the Node a version manager keeps, after the system's tools")
        } catch { suite.expect(false, "Claude Code install fixture: \(error)") }
        let failures: [AgentClaudeServer.Failure] = [.missing, .needsSignIn, .outdated, .unreachable]
        suite.expect(AppLanguage.allCases.allSatisfy { language in
            Set(failures.map { FeatureStrings.notchAgents(language).claudeCode($0) }).count == failures.count
        }, "Settings says in every language why Claude Code could not check")
    }

    private static let standIn = #"""
    #!/bin/sh
    [ -z "$CLAUDECODE" ] && [ "$DISABLE_AUTOUPDATER" = 1 ] || exit 2
    [ "$1" = "--print" ] && [ "$2" = "--input-format" ] && [ "$3" = "stream-json" ] || exit 2
    flags="$*"
    case "$flags" in *'--no-session-persistence --tools  --strict-mcp-config --mcp-config {"mcpServers":{}} --setting-sources  --settings {"disableAllHooks":true}'*) ;; *) exit 2 ;; esac
    [ "$STAND_IN" = exit ] && exit 0
    while IFS= read -r line; do
      [ "$STAND_IN" = silent ] && continue
      case "$line" in
        *'"subtype":"initialize"'*)
          printf '%s\n' '{"type":"system","subtype":"status"}' '{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{}}}' ;;
        *'"subtype":"get_usage"'*)
          case "$line" in *'"skip_behaviors":true'*) ;; *) exit 3 ;; esac
          case "$STAND_IN" in
            old) printf '%s\n' '{"type":"control_response","response":{"subtype":"error","request_id":"usage","error":"get_usage is not supported in this context"}}' ;;
            unsupported) printf '%s\n' '{"type":"control_response","response":{"subtype":"error","request_id":"usage","error":"Unsupported control request subtype: get_usage"}}' ;;
            signedOut) printf '%s\n' '{"type":"control_response","response":{"subtype":"success","request_id":"usage","response":{"rate_limits_available":false,"rate_limits":null}}}' ;;
            unavailable) printf '%s\n' '{"type":"control_response","response":{"subtype":"error","request_id":"usage","error":"temporary failure"}}' ;;
            *) printf '%s\n' 'not json' '{"type":"control_response","response":{"subtype":"success","request_id":"other","response":{}}}' \
              '{"type":"control_response","response":{"subtype":"success","request_id":"usage","response":{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":100,"resets_at":"2099-10-15T10:40:00Z"},"seven_day":{"utilization":9,"resets_at":"2099-10-17T23:00:00Z"}}}}}' ;;
          esac ;;
        *) exit 4 ;;
      esac
    done
    # Saves what it fetched on its way out.
    [ "$STAND_IN" = saves ] && printf '{"cachedUsageUtilization":{"fetchedAtMs":%s000}}\n' "$(date +%s)" > "$HOME/.claude.json"
    """#
}
