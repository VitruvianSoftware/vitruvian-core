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
import JavaScriptCore
import Testing
@testable import VitruvianSpeakerCore

private func scratchDir() -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-qa-\(UUID().uuidString)")
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func jsonRow(_ obj: [String: Any]) -> String {
    String(data: try! JSONSerialization.data(withJSONObject: obj), encoding: .utf8)!
}

private func userRow(_ text: String, origin: String?, extra: [String: Any] = [:]) -> String {
    var obj: [String: Any] = ["type": "user", "message": ["role": "user", "content": text]]
    if let origin { obj["origin"] = ["kind": origin] }
    return jsonRow(obj.merging(extra) { $1 })
}

private func replyRow(_ text: String) -> String {
    jsonRow(["type": "assistant", "message": ["role": "assistant", "content": [["type": "text", "text": text]]]])
}

private func queuedRow(_ text: String, mode: String = "prompt", attachment extra: [String: Any] = [:]) -> String {
    let attachment: [String: Any] = ["type": "queued_command", "prompt": text, "commandMode": mode].merging(extra) { $1 }
    return jsonRow(["type": "attachment", "attachment": attachment])
}

private let stopRow = jsonRow(["type": "system", "subtype": "stop_hook_summary", "hookCount": 1])

private func verdictOf(_ lines: [String], finalReply: String? = nil) -> ClaudeStopHook.Verdict {
    ClaudeStopHook.verdict(entries: ClaudeStopHook.parseTranscript(lines.joined(separator: "\n")), finalReply: finalReply)
}

/// Runs `body(i)` for `count` threads at once (all start together) and waits.
private func runConcurrently(_ count: Int, _ body: @escaping @Sendable (Int) -> Void) {
    let gate = NSCondition()
    nonisolated(unsafe) var open = false
    let group = DispatchGroup()
    for i in 0..<count {
        group.enter()
        let thread = Thread {
            gate.lock()
            while !open { gate.wait() }
            gate.unlock()
            body(i)
            group.leave()
        }
        thread.start()
    }
    gate.lock()
    open = true
    gate.broadcast()
    gate.unlock()
    group.wait()
}

private final class Bag<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [T] = []
    func add(_ item: T) { lock.withLock { items.append(item) } }
    var all: [T] { lock.withLock { items } }
}

/// The QA follow-ups on the agent-hook fix (PR #5640): one test, or more,
/// per finding, each failing on the code before its fix.
@Suite struct AgentHookQAFollowUpTests {
    /// A fixture's rows up to (not including) its last row, which is the
    /// turn's final reply: Claude Code runs `Stop` before writing it.
    static func beforeLastRow(_ name: String) throws -> (onDisk: String, lastRow: String) {
        let lines = try AgentHookRegressionTests.testdata(name).split(separator: "\n").map(String.init)
        return (lines.dropLast().joined(separator: "\n") + "\n", lines.last ?? "")
    }

    // MARK: 1. A message typed while a turn runs

    @Test func aMessageTypedWhileABackgroundTurnRunsIsAPersonsPrompt() async throws {
        // Claude Code records it as a `queued_command` attachment
        // (`commandMode: "prompt"`, `origin.kind: "human"`), not a user row.
        let (onDisk, _) = try Self.beforeLastRow("claude_code_queued_prompt.jsonl")
        let spoken = try await AgentHookRegressionTests.runClaude(onDisk: onDisk, lastReply: "Reply 2.")
        #expect(spoken == ["Reply 2."])
    }

    @Test func aQueuedTaskNotificationIsNotAPersonsPrompt() async throws {
        let (onDisk, _) = try Self.beforeLastRow("claude_code_queued_prompt.jsonl")
        // The same turn, with the queued message a task notification instead
        // (the shape Claude Code 2.1.33x writes for one).
        let notification = onDisk.replacingOccurrences(
            of: #""commandMode": "prompt", "origin": {"kind": "human"}"#,
            with: #""commandMode": "task-notification", "origin": {"kind": "task-notification", "producer": "session-task"}"#)
            .replacingOccurrences(of: #", "humanTurn": true"#, with: "")
        #expect(notification != onDisk)
        #expect(try await AgentHookRegressionTests.runClaude(onDisk: notification, lastReply: "Reply 2.").isEmpty)
    }

    @Test func queuedPromptsOfEveryShapeAreRead() {
        // A queued prompt can be text blocks rather than a string; one with
        // no origin is read by its text.
        let blocks = queuedRow("", attachment: ["prompt": [["type": "text", "text": "and this"]]])
        #expect(verdictOf([stopRow, userRow("<task-notification>x</task-notification>", origin: "task-notification"), blocks],
                          finalReply: "Done.") == .speak("Done."))
        #expect(verdictOf([stopRow, userRow("<task-notification>x</task-notification>", origin: nil),
                           queuedRow("<ci-monitor-event>x</ci-monitor-event>")], finalReply: "Done.")
            == .silent("turn started by an automated prompt"))
    }

    // MARK: 2. An Esc-interrupted turn

    @Test func anEscInterruptedTurnDoesNotSilenceTheNextQuestion() async throws {
        // "Say hi." → the agent runs speaker-broadcast → Esc → "What is
        // 2+2?". The interrupted turn ran no Stop hook, so no
        // `stop_hook_summary`; before the fix the new turn was read from
        // "Say hi.", took in the broadcast, and stayed silent.
        let (onDisk, _) = try Self.beforeLastRow("claude_code_interrupted_turn.jsonl")
        #expect(try await AgentHookRegressionTests.runClaude(onDisk: onDisk, lastReply: "4.") == ["4."])
    }

    @Test func theLatestPersonsPromptScopesTheTurnWithoutAMarker() {
        // No interrupt row (an older Claude Code, or a trimmed tail): the
        // later prompt still bounds the turn.
        let broadcast = jsonRow(["type": "assistant", "message": ["role": "assistant", "content": [
            ["type": "tool_use", "name": "Bash", "input": ["command": "speaker-broadcast \"hi\""]]]]])
        let lines = [stopRow, userRow("Say hi.", origin: "human"), broadcast,
                     userRow("What is 2+2?", origin: "human"), replyRow("4.")]
        #expect(verdictOf(lines) == .speak("4."))
        // The interrupted prompt itself is no longer read as a person's prompt.
        let marker = ClaudeStopHook.parseTranscript(jsonRow(["type": "user", "message": [
            "role": "user", "content": [["type": "text", "text": "[Request interrupted by user for tool use]"]]]]))
        #expect(marker.map(\.isTurnEnd) == [true])
    }

    // MARK: 3. The decision log under concurrent writers

    @Test func concurrentWritersLoseNoLines() throws {
        let url = scratchDir().appendingPathComponent("d.log")
        runConcurrently(8) { writer in
            let log = HookDecisionLog(url: url, maxBytes: 64 << 20)
            for i in 0..<300 { log.append(agent: .opencode, decision: .silent("w\(writer) n\(i)")) }
        }
        let lines = try String(contentsOf: url, encoding: .utf8).split(separator: "\n", omittingEmptySubsequences: false)
        #expect(lines.last == "", "ends with a newline")
        let records = lines.dropLast()
        #expect(records.count == 8 * 300)
        #expect(records.allSatisfy { $0.range(of: #" opencode silent w\d n\d+$"#, options: .regularExpression) != nil })
        #expect(Set(records.map { $0.split(separator: " ").suffix(2).joined(separator: " ") }).count == 8 * 300)
    }

    @Test func concurrentWritersTrimmingTheLogKeepWholeLines() throws {
        let url = scratchDir().appendingPathComponent("d.log")
        runConcurrently(8) { writer in
            let log = HookDecisionLog(url: url, maxBytes: 16_000)
            for i in 0..<400 { log.append(agent: .opencode, decision: .silent("w\(writer) n\(i)")) }
        }
        let text = try String(contentsOf: url, encoding: .utf8)
        #expect(text.utf8.count <= 16_000)
        #expect(text.hasSuffix("\n"))
        let records = text.split(separator: "\n")
        #expect(records.count > 50)
        #expect(records.allSatisfy { $0.range(of: #"^\S+ opencode silent w\d n\d+$"#, options: .regularExpression) != nil })
    }

    // MARK: 4. Which origins are a person's

    @Test func everyAutomatedOriginIsSilentWhateverItsText() {
        for kind in ClaudeStopHook.automatedOriginKinds {
            #expect(verdictOf([stopRow, userRow("Please check the build.", origin: kind)], finalReply: "Done.")
                == .silent("turn started by an automated prompt"), "\(kind)")
        }
        // Claude Code 2.1.331's own "non-user" kinds, all of them.
        #expect(ClaudeStopHook.automatedOriginKinds == [
            "task-notification", "coordinator", "channel", "peer", "slack-ping", "observer", "observer-activity",
            "plugin", "voice-call", "unclassified",
        ])
        #expect(verdictOf([stopRow, userRow("Please check the build.", origin: "human", extra: ["textNotTyped": true])],
                          finalReply: "Done.") == .silent("turn started by an automated prompt"))
    }

    @Test func aPersonsOriginAndAnUnknownOneSpeak() {
        // `auto-continuation` (an accepted plan carried on) is the person's,
        // as Claude Code frames it; a kind added later is left to the text.
        for kind in ["human", "auto-continuation", "a-kind-added-later"] {
            #expect(verdictOf([stopRow, userRow("Please check the build.", origin: kind)], finalReply: "Done.") == .speak("Done."), "\(kind)")
        }
        #expect(verdictOf([stopRow, userRow("<task-notification>x</task-notification>", origin: "a-kind-added-later")],
                          finalReply: "Done.") == .silent("turn started by an automated prompt"))
        // Claude Code's word that a person sent it wins over the kind.
        #expect(verdictOf([stopRow, userRow("Check it.", origin: "slack-ping", extra: ["verifiedSlackHumanTurn": true])],
                          finalReply: "Done.") == .speak("Done."))
    }

    // MARK: 5. OpenCode

    /// Runs the generated plugin in JavaScriptCore against a fake OpenCode:
    /// each step sets a session's context, then sends one event. Returns the
    /// session of every hook run it started.
    static func runOpenCodePlugin(steps: [(context: (session: String, messages: [[String: Any]])?, event: String, session: String)],
                                  parents: [String: String]) throws -> [String] {
        var source = AgentPlugins.openCodePlugin(program: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker")
        #expect(source.contains("import { spawn } from \"node:child_process\"\n"))
        source = source.replacingOccurrences(of: "(?m)^import .*\\n", with: "", options: .regularExpression)
            .replacingOccurrences(of: "export default {", with: "globalThis.__plugin = {")
        let js = try #require(JSContext())
        var failure: String?
        js.exceptionHandler = { _, value in failure = value?.toString() }
        let stepsJSON = String(data: try JSONSerialization.data(withJSONObject: steps.map { step -> [String: Any] in
            var out: [String: Any] = ["event": ["type": step.event, "data": ["sessionID": step.session]]]
            if let c = step.context { out["context"] = ["session": c.session, "messages": c.messages] }
            return out
        }), encoding: .utf8)!
        let parentsJSON = String(data: try JSONSerialization.data(withJSONObject: parents), encoding: .utf8)!
        js.evaluateScript("""
        globalThis.RUNS = []
        const CONTEXTS = {}
        const STEPS = \(stepsJSON)
        const PARENTS = \(parentsJSON)
        globalThis.AbortController = class { constructor() { this.signal = {} } abort() {} }
        globalThis.console = { error() {}, log() {}, warn() {} }
        globalThis.appendFileSync = () => {}
        globalThis.mkdirSync = () => {}
        globalThis.statSync = () => ({ size: 0 })
        globalThis.homedir = () => "/Users/me"
        globalThis.spawn = (program, args) => ({
          on() {}, unref() {},
          stdin: { on() {}, end(data) { RUNS.push(JSON.parse(data).sessionID) } },
        })
        """)
        js.evaluateScript(source)
        js.evaluateScript("""
        globalThis.__plugin.setup({
          event: { subscribe: async function* () {
            for (const step of STEPS) {
              if (step.context) CONTEXTS[step.context.session] = step.context.messages
              yield step.event
            }
          } },
          session: {
            get: async ({ sessionID }) => ({ id: sessionID, parentID: PARENTS[sessionID] }),
            context: async ({ sessionID }) => CONTEXTS[sessionID] || [],
          },
        })
        """)
        #expect(failure == nil, "\(failure ?? "")")
        return js.evaluateScript("RUNS").toArray().compactMap { $0 as? String }
    }

    @Test func theOpenCodePluginReadsEachTopLevelTurnOnce() throws {
        let turn1: [[String: Any]] = [["id": "msg_1", "type": "user", "text": "q"], ["id": "msg_2", "type": "assistant"],
                                      ["id": "msg_3", "type": "idle", "outcome": "succeeded"]]
        let turn2 = turn1 + [["id": "msg_4", "type": "user", "text": "q2"], ["id": "msg_5", "type": "assistant"],
                             ["id": "msg_6", "type": "idle", "outcome": "succeeded"]]
        let runs = try Self.runOpenCodePlugin(steps: [
            // OpenCode 2.3's turn end, then 1.x's for the same turn: one run.
            ((session: "ses_top", messages: turn1), "session.execution.succeeded", "ses_top"),
            (nil, "session.idle", "ses_top"),
            // A subagent's session: never read.
            ((session: "ses_child", messages: turn1), "session.execution.succeeded", "ses_child"),
            (nil, "session.idle", "ses_child"),
            // Something else entirely.
            (nil, "session.updated", "ses_top"),
            // The next turn, ended by `session.idle` alone (older OpenCode).
            ((session: "ses_top", messages: turn2), "session.idle", "ses_top"),
        ], parents: ["ses_child": "ses_top"])
        #expect(runs == ["ses_top", "ses_top"])
    }

    @Test func aParentTurnABackgroundSubagentResumedStaysSilent() {
        // OpenCode 2.3.2 hands a finished background subagent's report to the
        // parent session as a `synthetic` message and runs a turn for it.
        let messages: [[String: Any]] = [
            ["type": "user", "text": "Start the review in the background."],
            ["type": "assistant", "content": [["type": "text", "text": "Started it."]]],
            ["type": "idle", "outcome": "succeeded"],
            ["type": "synthetic", "text": "<subagent sessionID=\"ses_x\" state=\"completed\" description=\"review\">done</subagent>"],
            ["type": "assistant", "content": [["type": "text", "text": "The review is done."]]],
            ["type": "idle", "outcome": "succeeded"],
        ]
        #expect(ClaudeStopHook.verdict(entries: OpenCodeHook.parseMessages(messages)) == .silent("turn started by an automated prompt"))
        // The person's own turn still speaks.
        #expect(ClaudeStopHook.verdict(entries: OpenCodeHook.parseMessages(Array(messages.prefix(3)))) == .speak("Started it."))
    }

    @Test func ofHooksRacingOnTheSameWordsExactlyOneSpeaks() {
        let dir = scratchDir()
        for round in 0..<5 {
            let results = Bag<Bool>()
            let key = SaidLedger.key(agent: .claudeCode, session: "s", turn: "t", text: "words \(round)")
            runConcurrently(16) { _ in results.add(SaidLedger.claim(key: key, directory: dir) == nil) }
            #expect(results.all.filter { !$0 }.count == 1, "round \(round): \(results.all)")
        }
    }

    // MARK: 6. HomeSpeaker leftovers

    @Test func aHomeSpeakerFolderSomeoneElseWroteIsLeftAlone() throws {
        let home = scratchDir()
        let folder = home.appendingPathComponent(".gemini/config/plugins/home-speaker")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try #"{"name":"home-speaker","description":"My own speaker plugin.","version":"0.1.0"}"#
            .write(to: folder.appendingPathComponent("plugin.json"), atomically: true, encoding: .utf8)
        try #"{"home-speaker":{"Stop":[{"command":"/usr/local/bin/my-speaker --antigravity-hook","type":"command"}]}}"#
            .write(to: folder.appendingPathComponent("hooks.json"), atomically: true, encoding: .utf8)
        let a = AgentIntegration(
            home: home, executablePath: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
            trash: { _ in Issue.record("not ours to trash") })
        try a.installHook(for: .antigravity)
        #expect(FileManager.default.fileExists(atPath: folder.appendingPathComponent("hooks.json").path))
        #expect(a.status(of: .antigravity).hook == .installed)
    }

    @Test func aHomeSpeakerTsWithAHookButNotHomeSpeakersIsLeftAlone() throws {
        let home = scratchDir()
        let other = home.appendingPathComponent(".config/opencode/plugins/home-speaker.ts")
        try FileManager.default.createDirectory(at: other.deletingLastPathComponent(), withIntermediateDirectories: true)
        try "// My speaker plugin.\n// Command: /usr/local/bin/my-speaker --opencode-hook\nexport default {}\n"
            .write(to: other, atomically: true, encoding: .utf8)
        let a = AgentIntegration(
            home: home, executablePath: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
            trash: { _ in Issue.record("not ours to trash") })
        try a.installHook(for: .opencode)
        #expect(FileManager.default.fileExists(atPath: other.path))
    }

    @Test func aLeftoverThatCannotBeTrashedIsRecordedAndStopsShowingUpdate() throws {
        struct Refused: Error {}
        let home = scratchDir()
        let legacy = home.appendingPathComponent(".config/opencode/plugins/home-speaker.ts")
        try FileManager.default.createDirectory(at: legacy.deletingLastPathComponent(), withIntermediateDirectories: true)
        try HookDecisionTests.legacyPlugin.write(to: legacy, atomically: true, encoding: .utf8)
        let a = AgentIntegration(
            home: home, executablePath: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
            dataFolder: home.appendingPathComponent("data"), trash: { _ in throw Refused() })
        try a.installHook(for: .opencode)
        try a.installHook(for: .opencode)
        #expect(FileManager.default.fileExists(atPath: legacy.path))
        #expect(a.status(of: .opencode).hook == .installed, "a leftover installing cannot remove must not show Update forever")
        let record = try String(contentsOf: a.legacyTrashFailuresURL, encoding: .utf8)
        #expect(record.split(separator: "\n").count == 1)
        #expect(record.hasPrefix(legacy.path + "\t"))
    }

    // MARK: 7. Very long turns

    /// A transcript whose last turn a background task started and whose
    /// tool output runs past the 4 MB tail the hook first reads.
    static func longAutomatedTurn(person: Bool) -> String {
        let output = String(repeating: "x", count: 100_000)
        var lines = [userRow("Question 1.", origin: "human"), replyRow("Reply 1."), stopRow,
                     userRow("<task-notification>x</task-notification>", origin: "task-notification")]
        for i in 0..<50 {
            lines.append(jsonRow(["type": "user", "message": ["role": "user", "content": [
                ["type": "tool_result", "tool_use_id": "t\(i)", "content": output]]]]))
            if person, i == 45 { lines.append(queuedRow("Typed meanwhile.", attachment: ["origin": ["kind": "human"]])) }
        }
        return lines.joined(separator: "\n") + "\n"
    }

    @Test func aVeryLongAutomatedTurnStaysSilent() async throws {
        let onDisk = Self.longAutomatedTurn(person: false)
        #expect(onDisk.utf8.count > AntigravityHook.tailBytes)
        // Before the fix this spoke: the tail had no person's prompt, the
        // file's head did, and the hook made one up.
        #expect(try await AgentHookRegressionTests.runClaude(onDisk: onDisk, lastReply: "Background work finished.").isEmpty)
        // A person who typed into it mid-turn is still answered.
        let typed = Self.longAutomatedTurn(person: true)
        #expect(try await AgentHookRegressionTests.runClaude(onDisk: typed, lastReply: "Both done.") == ["Both done."])
    }

    @Test func pastTheReadLimitWhoStartedTheTurnDecides() throws {
        let url = scratchDir().appendingPathComponent("t.jsonl")
        try Self.longAutomatedTurn(person: false).write(to: url, atomically: true, encoding: .utf8)
        // Read back no further than 1 MB: no turn end shows, and nobody can
        // say a person started it, so it is silent.
        let entries = try #require(AntigravityHook.readTurn(of: url, bytes: 100_000, maxBytes: 1_000_000, parse: ClaudeStopHook.parseTranscript))
        #expect(!entries.contains { $0.isTurnEnd })
        #expect(ClaudeStopHook.verdict(entries: entries, finalReply: "Done.") == .silent("no prompt from a person"))
        // With the whole turn in reach, the task notification is found.
        let all = try #require(AntigravityHook.readTurn(of: url, bytes: 100_000, maxBytes: 32 << 20, parse: ClaudeStopHook.parseTranscript))
        #expect(ClaudeStopHook.verdict(entries: all, finalReply: "Done.") == .silent("turn started by an automated prompt"))
    }

    // MARK: 8. Second-round QA

    /// A message from another Claude session, as Claude Code 2.1.326 wrote
    /// one into a transcript: the row's shape and every key kept, every id,
    /// path and word of content replaced.
    static let peerRow = jsonRow([
        "parentUuid": "00000000-0000-4000-8000-000000000001", "isSidechain": false,
        "promptId": "00000000-0000-4000-8000-000000000002", "type": "user",
        "message": ["role": "user", "content":
            "Another Claude session sent a message:\n<cross-session-message from=\"local_redacted\" from-name=\"redacted\">\nRedacted.\n</cross-session-message>"],
        "isMeta": true, "uuid": "00000000-0000-4000-8000-000000000003", "timestamp": "2026-11-20T16:46:11.067Z",
        "permissionMode": "bypassPermissions",
        "origin": ["kind": "peer", "from": "local_redacted", "name": "redacted", "body": "Redacted.",
                   "hostInjected": true, "fromMode": "bypass"],
        "promptSource": "system", "queueSkipSlashCommands": true, "turnOrigin": "peer",
        "turnPosition": ["promptIndex": 16, "turnIndex": 44], "queueSkipAttachments": true, "userType": "external",
        "entrypoint": "claude-desktop", "cwd": "/redacted", "sessionId": "00000000-0000-4000-8000-000000000004",
        "version": "2.1.326", "gitBranch": "main",
    ])

    /// A `<relay from=…>` row as Claude Code 2.1.326 wrote one, redacted the
    /// same way. It has no `origin`; `textNotTyped` is its only flag.
    static func relayRow(textNotTyped: Bool = true) -> String {
        var obj: [String: Any] = [
            "parentUuid": "00000000-0000-4000-8000-000000000005", "isSidechain": false,
            "promptId": "00000000-0000-4000-8000-000000000006", "type": "user",
            "message": ["role": "user", "content":
                "<relay from=\"coordinator\" session=\"session_redacted\" current-time=\"2026-11-25T00:18:51Z\" reason=\"spawn\">\nRedacted.\n</relay>"],
            "isMeta": true, "uuid": "00000000-0000-4000-8000-000000000007", "timestamp": "2026-11-25T00:18:55.922Z",
            "permissionMode": "auto", "promptSource": "system", "queueSkipSlashCommands": true, "turnOrigin": "system",
            "turnPromptId": "00000000-0000-4000-8000-000000000006", "turnPosition": ["promptIndex": 0, "turnIndex": 1],
            "queueSkipAttachments": true, "turnAttributionKey": "00000000-0000-4000-8000-000000000007",
            "userType": "external", "entrypoint": "claude-desktop", "cwd": "/redacted",
            "sessionId": "00000000-0000-4000-8000-000000000008", "version": "2.1.326", "gitBranch": "HEAD",
        ]
        if textNotTyped { obj["textNotTyped"] = true }
        return jsonRow(obj)
    }

    @Test func aTurnAnotherClaudeSessionStartedStaysSilent() async throws {
        // The person's turn ends, then a peer's message starts a new one.
        // Before the fix the `isMeta` row was dropped, the turn had no
        // prompt, and the person's earlier prompt was read as its start.
        let lines = [userRow("Question 1.", origin: "human"), replyRow("Reply 1."), stopRow, Self.peerRow]
        #expect(verdictOf(lines, finalReply: "Answered the peer.") == .silent("turn started by an automated prompt"))
        let onDisk = (lines + [replyRow("Answered the peer.")]).joined(separator: "\n") + "\n"
        #expect(try await AgentHookRegressionTests.runClaude(onDisk: onDisk, lastReply: "Answered the peer.").isEmpty)
    }

    @Test func aTurnARelayStartedStaysSilent() {
        for row in [Self.relayRow(), Self.relayRow(textNotTyped: false)] {
            let lines = [userRow("Question 1.", origin: "human"), replyRow("Reply 1."), stopRow, row]
            #expect(verdictOf(lines, finalReply: "Relayed.") == .silent("turn started by an automated prompt"))
        }
        let entries = ClaudeStopHook.parseTranscript(Self.relayRow(textNotTyped: false))
        #expect(entries.map(\.isPrompt) == [true])
        #expect(entries.map(\.isPlainUserPrompt) == [false])
    }

    @Test func otherMetaRowsAreStillNotPrompts() {
        // Stop-hook feedback, a pasted image and a reminder carry no origin,
        // or a person's: they start nothing, and the person's turn speaks.
        let feedback = userRow("Stop hook feedback:\nRedacted.", origin: nil, extra: ["isMeta": true])
        let image = userRow("[Image: source: /redacted.png]", origin: "human", extra: ["isMeta": true])
        let reminder = jsonRow(["type": "user", "isMeta": true, "message": ["role": "user", "content": [
            ["type": "text", "text": "<system-reminder>Redacted.</system-reminder>"]]]])
        for row in [feedback, image, reminder] {
            #expect(ClaudeStopHook.parseTranscript(row).isEmpty)
            let lines = [userRow("Question 1.", origin: "human"), stopRow, row, replyRow("Continued.")]
            #expect(verdictOf(lines) == .speak("Continued."))
        }
    }

    @Test func aVerifiedSlackTurnSpeaksEvenWhenItsTextWasNotTyped() {
        let row = userRow("Check it.", origin: "slack-ping", extra: ["verifiedSlackHumanTurn": true, "textNotTyped": true])
        #expect(verdictOf([stopRow, row], finalReply: "Done.") == .speak("Done."))
        // Without the verification, `textNotTyped` still silences it.
        #expect(verdictOf([stopRow, userRow("Check it.", origin: "human", extra: ["textNotTyped": true, "humanTurn": true])],
                          finalReply: "Done.") == .silent("turn started by an automated prompt"))
    }

    /// An Antigravity transcript of `oldBytes` of earlier steps, then the
    /// person's prompt, then the reply; with `promptAtHead`, the prompt
    /// comes first and the earlier steps follow it in the same turn.
    static func antigravityTranscript(oldBytes: Int, promptAtHead: Bool) -> String {
        let step = jsonRow(["type": "PLANNER_RESPONSE", "content": String(repeating: "x", count: 10_000), "tool_calls": []])
        let filler = Array(repeating: step, count: oldBytes / step.utf8.count + 1)
        let prompt = jsonRow(["type": "USER_INPUT", "content": "<USER_REQUEST>Question.</USER_REQUEST>"])
        let reply = jsonRow(["type": "PLANNER_RESPONSE", "content": "Answer.", "tool_calls": []])
        let lines = promptAtHead ? [prompt] + filler + [reply] : filler + [prompt, reply]
        return lines.joined(separator: "\n") + "\n"
    }

    @Test func antigravityStopsReadingOnceThePersonsPromptIsInReach() throws {
        let url = scratchDir().appendingPathComponent("transcript.jsonl")
        try Self.antigravityTranscript(oldBytes: 6 << 20, promptAtHead: false).write(to: url, atomically: true, encoding: .utf8)
        let asked = Bag<Int>()
        let read: AntigravityHook.TailReader = { asked.add($1); return AntigravityHook.readTailWithTruncation(of: $0, bytes: $1) }
        let entries = try #require(AntigravityHook.readAntigravityTurn(of: url, read: read))
        // Before the fix: 4 MB, then 16 MB (the whole file), for any file
        // over 4 MB, as no Antigravity step is a turn end.
        #expect(asked.all == [AntigravityHook.tailBytes])
        #expect(ClaudeStopHook.verdict(entries: entries) == .speak("Answer."))
    }

    @Test func antigravityReadsFurtherWhileThePersonsPromptIsOutOfReach() throws {
        let url = scratchDir().appendingPathComponent("transcript.jsonl")
        try Self.antigravityTranscript(oldBytes: 6 << 20, promptAtHead: true).write(to: url, atomically: true, encoding: .utf8)
        let asked = Bag<Int>()
        let read: AntigravityHook.TailReader = { asked.add($1); return AntigravityHook.readTailWithTruncation(of: $0, bytes: $1) }
        let entries = try #require(AntigravityHook.readAntigravityTurn(of: url, read: read))
        #expect(asked.all == [AntigravityHook.tailBytes, AntigravityHook.tailBytes * 4])
        #expect(ClaudeStopHook.verdict(entries: entries) == .speak("Answer."))
    }

    @Test func appendersWaitForTheLogLockBeforeTrimmingOrWriting() async throws {
        // A log close to its cap, so the next appends each trim it.
        let url = scratchDir().appendingPathComponent("d.log")
        let maxBytes = 2_000
        let log = HookDecisionLog(url: url, maxBytes: maxBytes)
        var i = 0
        while ((try? Data(contentsOf: url))?.count ?? 0) + 40 <= maxBytes {
            log.append(agent: .opencode, decision: .silent("old n\(i)"))
            i += 1
        }
        let before = try Data(contentsOf: url)
        let newLine = HookDecisionLog.line(agent: .opencode, decision: .silent("new w0")).utf8.count + 1
        #expect(before.count + newLine > maxBytes, "the first new line must trim")
        // Another hook holds the lock, through a file handle of its own (an
        // `flock` belongs to the open file, so this is what another process
        // holding it looks like).
        let lockFD = open(url.path + ".lock", O_RDWR | O_CREAT, 0o600)
        try #require(lockFD >= 0)
        flock(lockFD, LOCK_EX)
        let done = DispatchGroup()
        for writer in 0..<4 {
            done.enter()
            Thread {
                HookDecisionLog(url: url, maxBytes: maxBytes).append(agent: .opencode, decision: .silent("new w\(writer)"))
                done.leave()
            }.start()
        }
        // Without the lock they trim and write at once, under the holder.
        // All four reach the held lock and wait there before anything is
        // checked, so the check is not a guess at how long that takes.
        await until { FileLock.waiters(at: HookDecisionLog(url: url).lockURL) == 4 }
        #expect(done.wait(timeout: .now()) == .timedOut, "an append did not wait for the lock")
        #expect(try Data(contentsOf: url) == before, "the log changed while another hook held the lock")
        flock(lockFD, LOCK_UN)
        close(lockFD)
        #expect(done.wait(timeout: .now() + waitLeftSeconds()) == .success, "a hang guard: the appends finish once the lock is free")
        // Then each trims in turn: whole lines, under the cap, none lost.
        let text = try String(contentsOf: url, encoding: .utf8)
        #expect(text.utf8.count <= maxBytes)
        #expect(text.hasSuffix("\n"))
        let records = text.split(separator: "\n")
        #expect(records.allSatisfy { $0.wholeMatch(of: /\S+ opencode silent (old n\d+|new w\d)/) != nil })
        #expect(Set(records.compactMap { $0.firstMatch(of: /new w\d/).map { String($0.output) } }) == ["new w0", "new w1", "new w2", "new w3"])
    }
}
