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
import Testing
@testable import VitruvianSpeakerCore

private func scratch() -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-decisions-\(UUID().uuidString)")
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func row(_ obj: [String: Any]) -> String {
    String(data: try! JSONSerialization.data(withJSONObject: obj), encoding: .utf8)!
}

private func prompt(_ text: String, origin: String? = nil, extra: [String: Any] = [:]) -> String {
    var obj: [String: Any] = ["type": "user", "message": ["role": "user", "content": text]]
    if let origin { obj["origin"] = ["kind": origin] }
    return row(obj.merging(extra) { $1 })
}

private func reply(_ text: String) -> String {
    row(["type": "assistant", "message": ["role": "assistant", "content": [["type": "text", "text": text]]]])
}

private let turnEnd = row(["type": "system", "subtype": "stop_hook_summary", "hookCount": 1])

/// Who started a Claude Code turn decides whether it is read, and every
/// hook run leaves one line saying what it did.
@Suite struct HookDecisionTests {
    @Test func aTurnStartedByAPluginOrATaskIsSilentWhateverItsText() {
        for origin in ["task-notification", "plugin"] {
            let lines = [prompt("hi", origin: "human"), reply("old"), turnEnd, prompt("Board post 2.", origin: origin), reply("new")]
            #expect(ClaudeStopHook.verdict(entries: ClaudeStopHook.parseTranscript(lines.joined(separator: "\n")))
                == .silent("turn started by an automated prompt"))
        }
    }

    @Test func aPersonsPromptInTheTurnStillCounts() {
        // A notification first, then the person typed while it ran.
        let lines = [turnEnd, prompt("<task-notification>x</task-notification>", origin: "task-notification"),
                     prompt("and also this", origin: "human"), reply("Both done.")]
        #expect(ClaudeStopHook.verdict(entries: ClaudeStopHook.parseTranscript(lines.joined(separator: "\n"))) == .speak("Both done."))
    }

    @Test func injectedRowsAreNotPrompts() {
        let lines = [prompt("question", origin: "human"), turnEnd,
                     prompt("<system-reminder>x</system-reminder>", extra: ["isMeta": true]),
                     prompt("This session is being continued…", extra: ["isCompactSummary": true]),
                     reply("Continued work.")]
        // No prompt after the last turn end: the person's earlier prompt
        // still starts the turn (a Stop hook that blocked, then continued).
        #expect(ClaudeStopHook.verdict(entries: ClaudeStopHook.parseTranscript(lines.joined(separator: "\n"))) == .speak("Continued work."))
    }

    @Test func theAgentsOwnLastReplyWinsOverALaggingTranscript() {
        let entries = ClaudeStopHook.parseTranscript([prompt("q", origin: "human"), reply("earlier")].joined(separator: "\n"))
        #expect(ClaudeStopHook.verdict(entries: entries, finalReply: "final") == .speak("final"))
        #expect(ClaudeStopHook.verdict(entries: entries, finalReply: "  ") == .speak("earlier"))
        let noReplyYet = ClaudeStopHook.parseTranscript(prompt("q", origin: "human"))
        #expect(ClaudeStopHook.verdict(entries: noReplyYet) == .silent("no reply text in the turn"))
        #expect(ClaudeStopHook.verdict(entries: noReplyYet, finalReply: "final") == .speak("final"))
    }

    // MARK: The log

    @Test func aLineSaysAgentOutcomeReasonAndTheStartOfTheReply() {
        let date = Date(timeIntervalSince1970: 1_796_066_000)
        let long = String(repeating: "word ", count: 40)
        let line = HookDecisionLog.line(
            agent: .claudeCode, decision: HookDecision(.spoke, "sent to Kitchen", text: "Line one\nline two " + long), date: date)
        #expect(line.hasPrefix("2026-11-30T"))
        #expect(line.contains(" claude-code spoke sent to Kitchen | Line one line two word"))
        #expect(!line.contains("\n"))
        #expect(line.hasSuffix("…"))
        #expect(HookDecisionLog.line(agent: .opencode, decision: .silent("quiet session"), date: date).hasSuffix("opencode silent quiet session"))
    }

    @Test func theLogIsCappedAndKeepsItsNewestLines() throws {
        let log = HookDecisionLog(url: scratch().appendingPathComponent("d.log"), maxBytes: 2000)
        for i in 0..<200 { log.append(agent: .antigravity, decision: .silent("run \(i)")) }
        let text = try String(contentsOf: log.url, encoding: .utf8)
        #expect(text.utf8.count <= 2000)
        #expect(text.hasSuffix("run 199\n"))
        #expect(!text.contains("run 0\n"))
        #expect(text.split(separator: "\n").allSatisfy { $0.contains(" antigravity silent run ") }, "every kept line is whole")
    }

    @Test func everyHookRunIsLoggedBesideTheSettings() async throws {
        let dir = scratch()
        let settings = dir.appendingPathComponent("settings.json")
        #expect(HookDecisionLog.url(beside: settings) == dir.appendingPathComponent("speaker_hook_decisions.log"))
        let log = HookDecisionLog(url: HookDecisionLog.url(beside: settings))
        let manager = await AgentHookRegressionTests.manager(dir)
        let history = BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json"))
        let payload = try JSONSerialization.data(withJSONObject: ["sessionID": "ses_1", "messages": [
            ["type": "user", "text": "q"], ["type": "assistant", "content": [["type": "text", "text": "Done here."]]],
        ]])
        for standsAside in [true, false] {
            _ = await VitruvianSpeakerCommandLine.stopHook(
                .opencode, input: payload, config: { manager }, history: history, standsAside: standsAside,
                lockDirectory: dir, environment: [:], log: log, launchDetached: { _ in }
            ) { _, _, _, _ in true }
        }
        _ = await VitruvianSpeakerCommandLine.stopHook(
            .claudeCode, input: Data("not json".utf8), config: { manager }, history: history, standsAside: false,
            lockDirectory: dir, environment: [:], log: log, launchDetached: { _ in }
        ) { _, _, _, _ in true }
        let lines = try String(contentsOf: log.url, encoding: .utf8).split(separator: "\n")
        #expect(lines.count == 3)
        #expect(lines[0].hasSuffix("opencode silent the other Vitruvian Speaker answers hooks"))
        #expect(lines[1].contains("opencode spoke sent to Kitchen speaker | Done here."))
        #expect(lines[2].hasSuffix("claude-code silent hook input unreadable"))
    }

    // MARK: HomeSpeaker's leftover OpenCode plugin

    static let legacyPlugin = """
    // HomeSpeaker: speaks each finished OpenCode reply on your Google Home
    // speakers or this Mac. Written by HomeSpeaker; install, update or
    // remove it from HomeSpeaker's Settings, AI Agents.
    // Command: "/Users/me/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.homespeaker/bin/tool" --opencode-hook
    import { spawn } from "node:child_process"

    export default {
      id: "home-speaker",
    }

    """

    private final class Trashed: @unchecked Sendable {
        private let lock = NSLock()
        private var items: [URL] = []
        func add(_ url: URL) { lock.withLock { items.append(url) } }
        var all: [URL] { lock.withLock { items } }
    }

    @Test func installingOrRemovingTheOpenCodePluginTrashesHomeSpeakersPlugin() throws {
        for removing in [false, true] {
            let home = scratch()
            let legacy = home.appendingPathComponent(".config/opencode/plugins/home-speaker.ts")
            try FileManager.default.createDirectory(at: legacy.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Self.legacyPlugin.write(to: legacy, atomically: true, encoding: .utf8)
            let trashed = Trashed()
            let a = AgentIntegration(
                home: home, executablePath: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
                trash: { url in
                    trashed.add(url)
                    try FileManager.default.removeItem(at: url)
                })
            if removing {
                try a.removeHook(for: .opencode)
            } else {
                try a.installHook(for: .opencode)
                #expect(a.status(of: .opencode).hook == .installed)
            }
            #expect(trashed.all.map(\.lastPathComponent) == ["home-speaker.ts"], "moved to the Trash, never deleted outright")
        }
    }

    @Test func homeSpeakersLeftoverShowsAsAnUpdate() throws {
        let home = scratch()
        let a = AgentIntegration(
            home: home, executablePath: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
            trash: { try FileManager.default.removeItem(at: $0) })
        try a.installHook(for: .opencode)
        let legacy = home.appendingPathComponent(".config/opencode/plugins/home-speaker.ts")
        try Self.legacyPlugin.write(to: legacy, atomically: true, encoding: .utf8)
        #expect(a.status(of: .opencode).hook != .installed)
        try a.installHook(for: .opencode)
        #expect(a.status(of: .opencode).hook == .installed)
        #expect(!FileManager.default.fileExists(atPath: legacy.path))
    }

    @Test func installingTheAntigravityPluginTrashesHomeSpeakersPlugin() throws {
        let home = scratch()
        let legacy = home.appendingPathComponent(".gemini/config/plugins/home-speaker")
        try FileManager.default.createDirectory(at: legacy, withIntermediateDirectories: true)
        // As HomeSpeaker 1.x wrote them (captured 2026-11-30), paths shortened.
        try #"{"author":{"name":"VitruvianSoftware"},"description":"Speaks each finished Antigravity reply on your Google Home speakers or this Mac, through HomeSpeaker.","license":"MIT","name":"home-speaker","version":"1.0.0"}"#
            .write(to: legacy.appendingPathComponent("plugin.json"), atomically: true, encoding: .utf8)
        try #"{"home-speaker":{"Stop":[{"command":"\"/Users/me/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.homespeaker/bin/tool\" --antigravity-hook","timeout":10,"type":"command"}]}}"#
            .write(to: legacy.appendingPathComponent("hooks.json"), atomically: true, encoding: .utf8)
        let trashed = Trashed()
        let a = AgentIntegration(
            home: home, executablePath: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
            trash: { url in
                trashed.add(url)
                try FileManager.default.removeItem(at: url)
            })
        try a.installHook(for: .antigravity)
        #expect(a.status(of: .antigravity).hook == .installed)
        #expect(trashed.all.map(\.lastPathComponent) == ["home-speaker"])
    }

    @Test func aHomeSpeakerTsSomeoneElseWroteIsLeftAlone() throws {
        let home = scratch()
        let other = home.appendingPathComponent(".config/opencode/plugins/home-speaker.ts")
        try FileManager.default.createDirectory(at: other.deletingLastPathComponent(), withIntermediateDirectories: true)
        try "export const Mine = async () => ({})\n".write(to: other, atomically: true, encoding: .utf8)
        let a = AgentIntegration(
            home: home, executablePath: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
            trash: { _ in Issue.record("not ours to trash") })
        try a.installHook(for: .opencode)
        #expect(FileManager.default.fileExists(atPath: other.path))
    }
}
