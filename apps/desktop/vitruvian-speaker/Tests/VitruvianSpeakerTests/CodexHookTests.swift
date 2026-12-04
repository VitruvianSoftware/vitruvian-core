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

/// The Codex `Stop` hook on rollouts in both shapes Codex has written: the
/// older `user_message` / `agent_message` events (`testdata/hooks/codex_*.jsonl`,
/// synthetic text) and 0.173's `item_completed` events
/// (`testdata/hooks/codex_0173_*.jsonl`, from real runs).
@Suite struct CodexHookTests {
    private final class Calls: @unchecked Sendable {
        private let lock = NSLock()
        private var items: [String] = []
        func add(_ s: String) { lock.withLock { items.append(s) } }
        var all: [String] { lock.withLock { items } }
    }

    private struct Outcome {
        var decision: HookDecision
        var spoken: [String]
        var detached: [String]
    }

    /// Runs the hook as Codex calls it: the rollout copied to a scratch
    /// folder, the payload on stdin. `fixture` may be cut to `lines` lines,
    /// as the file stands when `Stop` runs.
    private static func run(
        _ fixture: String, lines: Int? = nil, lastReply: String? = "Synthetic second answer.",
        event: String = "Stop", transcript: Bool = true, style: AnnouncementStyle = .verbatim, snoozed: Bool = false,
        edit: ((String) -> String)? = nil, broadcasts: [(thread: String, at: Date)] = []
    ) async throws -> Outcome {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-codex-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        var text = try AgentHookRegressionTests.testdata(fixture)
        if let edit { text = edit(text) }
        if let lines { text = text.split(separator: "\n", omittingEmptySubsequences: true).prefix(lines).joined(separator: "\n") + "\n" }
        let rollout = dir.appendingPathComponent("rollout-2026-12-02T18-00-00-019e0000-0000-7000-8000-000000000001.jsonl")
        try text.write(to: rollout, atomically: true, encoding: .utf8)
        var payload: [String: Any] = [
            "session_id": "019e0000-0000-7000-8000-000000000001", "turn_id": "019e0000-1111-7000-8000-00000000000b",
            "cwd": "/Users/example/project", "hook_event_name": event, "model": "synthetic-model",
            "permission_mode": "default", "stop_hook_active": false,
        ]
        payload["transcript_path"] = transcript ? rollout.path : NSNull()
        if let lastReply { payload["last_assistant_message"] = lastReply }
        let manager = await AgentHookRegressionTests.manager(dir)
        await MainActor.run { manager.config.effectiveAnnouncementStyle = style }
        if snoozed { await MainActor.run { manager.config.snoozeUntil = Date().addingTimeInterval(3600) } }
        // What `speaker-broadcast` leaves when it says something: a line for the
        // thread Codex names in `CODEX_THREAD_ID` (`SessionBroadcastRecord`).
        let record = await SessionBroadcastRecord(url: SessionBroadcastRecord.url(beside: manager.settingsURL))
        for broadcast in broadcasts { record.append(environment: ["CODEX_THREAD_ID": broadcast.thread], at: broadcast.at) }
        let spoken = Calls()
        let detached = Calls()
        let decision = await CodexHook.run(
            input: try JSONSerialization.data(withJSONObject: payload), config: { manager },
            history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")), lockDirectory: dir,
            launchDetached: { detached.add($0) }
        ) { text, _, _, _ in
            spoken.add(text)
            return true
        }
        return Outcome(decision: decision, spoken: spoken.all, detached: detached.all)
    }

    /// The real 0.173.0 interactive rollout: its thread (`session_meta.id`,
    /// the id `CODEX_THREAD_ID` names) and when its turn started (`task_started`).
    private static let liveThread = "01a23cfe-3906-7930-8adf-8a88b9528385"
    private static let liveTurnStart = ClaudeStopHook.transcriptTime("2026-12-03T17:40:23.556Z")!
    /// The older synthetic rollouts' thread and turn start (their second turn).
    private static let oldTurnStart = ClaudeStopHook.transcriptTime("2026-12-02T18:00:01.000Z")!

    // MARK: A broadcast the thread itself made
    //
    // `speaker-broadcast` leaves a note for the thread named in
    // `CODEX_THREAD_ID` when it says something. The hook asks that note
    // whether the thread announced since its turn started, as the Claude Code
    // hook does, so the reply is not read a second time. The real 0.173.0
    // interactive rollout holds no tool call at all: only the note can say.

    @Test func aBroadcastFromThisThreadSinceTheTurnStartedKeepsTheTurnSilent() async throws {
        let outcome = try await Self.run(
            "codex_0173_interactive.jsonl", lastReply: "The Codex speaker test worked successfully.",
            broadcasts: [(Self.liveThread, Self.liveTurnStart.addingTimeInterval(10))])
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.detached.isEmpty)
        #expect(outcome.decision.reason == "the agent already announced this turn")
    }

    @Test func aBroadcastFromAnotherThreadDoesNotSilenceThisOne() async throws {
        let outcome = try await Self.run(
            "codex_0173_interactive.jsonl", lastReply: "The Codex speaker test worked successfully.",
            broadcasts: [("01a23cfe-aaaa-7930-8adf-000000000000", Self.liveTurnStart.addingTimeInterval(10))])
        #expect(outcome.spoken == ["The Codex speaker test worked successfully."], Comment(rawValue: outcome.decision.reason))
    }

    @Test func aBroadcastFromBeforeTheTurnDoesNotSilenceIt() async throws {
        let outcome = try await Self.run(
            "codex_0173_interactive.jsonl", lastReply: "The Codex speaker test worked successfully.",
            broadcasts: [(Self.liveThread, Self.liveTurnStart.addingTimeInterval(-60))])
        #expect(outcome.spoken == ["The Codex speaker test worked successfully."], Comment(rawValue: outcome.decision.reason))
    }

    @Test func aBroadcastRightAtTheTurnStartCounts() async throws {
        let outcome = try await Self.run(
            "codex_0173_interactive.jsonl", lastReply: "The Codex speaker test worked successfully.",
            broadcasts: [(Self.liveThread, Self.liveTurnStart)])
        #expect(outcome.spoken.isEmpty)
    }

    @Test func aCommandInTheRolloutThatSaidNothingLeavesTheTurnSpoken() async throws {
        // The rollout shows a `speaker-broadcast` call, but no note exists for the
        // thread: the call was suppressed or failed, so the reply is still read.
        let outcome = try await Self.run("codex_0173_broadcast_turn.jsonl", lastReply: "The Codex speaker test worked successfully.")
        #expect(outcome.spoken == ["The Codex speaker test worked successfully."], Comment(rawValue: outcome.decision.reason))
    }

    @Test func theRolloutsOwnThreadIdIsTheKeyNotThePayloads() async throws {
        // The hook's payload names another id than the rollout's `session_meta`
        // (the test's payload always does): the rollout's is the thread that ran.
        let outcome = try await Self.run(
            "codex_0173_interactive.jsonl", lastReply: "The Codex speaker test worked successfully.",
            broadcasts: [("019e0000-0000-7000-8000-000000000001", Self.liveTurnStart.addingTimeInterval(10))])
        #expect(outcome.spoken == ["The Codex speaker test worked successfully."], "the payload's id is only the fallback")
    }

    @Test func theHooksSessionIdIsTheKeyWhenTheRolloutNamesNoThread() async throws {
        // The first line without its ids: the payload's `session_id` stands in.
        let outcome = try await Self.run(
            "codex_0173_interactive.jsonl", lastReply: "The Codex speaker test worked successfully.",
            edit: { text in
                var lines = text.components(separatedBy: "\n")
                lines[0] = lines[0].replacingOccurrences(of: "\"id\":\"\(Self.liveThread)\"", with: "\"x\":\"\"")
                    .replacingOccurrences(of: "\"session_id\":\"\(Self.liveThread)\"", with: "\"y\":\"\"")
                return lines.joined(separator: "\n")
            },
            broadcasts: [("019e0000-0000-7000-8000-000000000001", Self.liveTurnStart.addingTimeInterval(10))])
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.decision.reason == "the agent already announced this turn")
    }

    @Test func theRolloutsTurnStartAndPromptsCarryTheirTimes() throws {
        let entries = CodexHook.parseRollout(try AgentHookRegressionTests.testdata("codex_0173_interactive.jsonl"))
        let prompt = try #require(entries.filter(\.isPrompt).first)
        #expect(prompt.time == Self.liveTurnStart, "a turn begins at its task_started, not at the prompt written after it")
    }

    // MARK: A real Codex 0.173.0 rollout
    //
    // `codex_0173_interactive.jsonl` and `codex_0173_exec.jsonl` are rollouts
    // a real 0.173.0 wrote (an interactive terminal turn, and `codex exec`),
    // trimmed and with paths made generic. Codex 0.173 writes a person's prompt and
    // the model's reply as `item_completed` events (`UserMessage`,
    // `AgentMessage`), not the `user_message` / `agent_message` events older
    // Codex wrote.

    @Test func aRealCodex0173InteractiveTurnIsSpoken() async throws {
        let outcome = try await Self.run("codex_0173_interactive.jsonl", lastReply: "The Codex speaker test worked successfully.")
        #expect(outcome.spoken == ["The Codex speaker test worked successfully."])
        #expect(outcome.decision.outcome == .spoke, Comment(rawValue: outcome.decision.reason))
    }

    @Test func aRealCodex0173ReplyComesFromTheRolloutWhenTheHookCarriesNone() async throws {
        let outcome = try await Self.run("codex_0173_interactive.jsonl", lastReply: nil)
        #expect(outcome.spoken == ["The Codex speaker test worked successfully."], Comment(rawValue: outcome.decision.reason))
    }

    @Test func aRealCodex0173ExecRunStaysSilent() async throws {
        let outcome = try await Self.run("codex_0173_exec.jsonl", lastReply: "hello from codex")
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.detached.isEmpty)
        #expect(outcome.decision.reason == "non-interactive Codex run (codex exec)")
    }

    @Test func aCodex0173TurnThatAlreadyBroadcastStaysSilent() async throws {
        let outcome = try await Self.run(
            "codex_0173_broadcast_turn.jsonl", lastReply: "The Codex speaker test worked successfully.",
            broadcasts: [(Self.liveThread, Self.liveTurnStart.addingTimeInterval(5))])
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.decision.reason == "the agent already announced this turn")
    }

    @Test func aCodex0173TurnAnAutomationStartedStaysSilent() async throws {
        // The same real rollout, its turn triggered by a scheduled automation.
        let text = try AgentHookRegressionTests.testdata("codex_0173_interactive.jsonl")
            .replacingOccurrences(of: "\"turn_trigger\":\"user\"", with: "\"turn_trigger\":\"automation_heartbeat_scheduled\"")
        #expect(text.contains("automation_heartbeat_scheduled"))
        let entries = CodexHook.parseRollout(text)
        #expect(entries.filter(\.isPrompt).count == 1)
        #expect(entries.filter(\.isPrompt).allSatisfy { !$0.isPlainUserPrompt })
    }

    @Test func theRealCodex0173RolloutReadsAsOnePromptOneReplyOneEnd() throws {
        let entries = CodexHook.parseRollout(try AgentHookRegressionTests.testdata("codex_0173_interactive.jsonl"))
        let prompts = entries.filter(\.isPrompt)
        #expect(prompts.map(\.text) == ["Reply with exactly one short sentence saying the Codex speaker test worked. Do not run any commands."])
        #expect(prompts.first?.isPlainUserPrompt == true, "a person typed it; the environment context Codex adds is not a prompt")
        #expect(entries.filter { $0.role == "assistant" && !$0.text.isEmpty }.map(\.text) == ["The Codex speaker test worked successfully."])
        #expect(entries.filter(\.isTurnEnd).count == 1)
        #expect(entries.contains(where: \.mentionsBroadcast) == false)
    }

    @Test func aTurnThatCarriesBothRolloutFormatsIsCountedOnce() throws {
        let userItem = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"UserMessage\",\"content\":[{\"type\":\"text\",\"text\":\"Do the thing.\"}]}}}\n"
        let userOld = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"Do the thing.\"}}\n"
        let agentItem = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"AgentMessage\",\"content\":[{\"type\":\"Text\",\"text\":\"Done.\"}]}}}\n"
        let agentOld = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"agent_message\",\"message\":\"Done.\"}}\n"
        let entries = CodexHook.parseRollout(userItem + userOld + agentItem + agentOld)
        #expect(entries.filter(\.isPrompt).count == 1)
        #expect(entries.filter { $0.role == "assistant" && !$0.text.isEmpty }.count == 1)
        // Either alone reads the same.
        #expect(CodexHook.parseRollout(userItem + agentItem).map(\.text) == CodexHook.parseRollout(userOld + agentOld).map(\.text))
    }

    @Test func codex0173InjectedContextAndMidTurnNarrationAreNotAPersonsWords() {
        func item(_ kind: String, _ text: String, phase: String? = nil) -> String {
            let phaseField = phase.map { ",\"phase\":\"\($0)\"" } ?? ""
            let part = kind == "UserMessage" ? "{\"type\":\"text\",\"text\":\"\(text)\"}" : "{\"type\":\"Text\",\"text\":\"\(text)\"}"
            return "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"\(kind)\",\"content\":[\(part)]\(phaseField)}}}\n"
        }
        let entries = CodexHook.parseRollout(
            item("UserMessage", "<environment_context>x</environment_context>")
                + item("AgentMessage", "Looking at the files.", phase: "commentary")
                + item("AgentMessage", "All done.", phase: "final_answer"))
        #expect(entries.first?.isPlainUserPrompt == false)
        #expect(entries.filter { $0.role == "assistant" && !$0.text.isEmpty }.map(\.text) == ["All done."])
    }

    @Test func codex0173ToolCallsAreSeenInTheirRolloutShapes() throws {
        func line(_ type: String, _ payload: [String: Any]) throws -> String {
            var body = payload
            if type == "response_item" || type == "event_msg" { body = payload }
            let data = try JSONSerialization.data(withJSONObject: ["type": type, "payload": body])
            return String(decoding: data, as: UTF8.self) + "\n"
        }
        func broadcasts(_ type: String, _ payload: [String: Any]) throws -> Bool {
            CodexHook.parseRollout(try line(type, payload)).contains(where: \.mentionsBroadcast)
        }
        func json(_ object: [String: Any]) throws -> String {
            String(decoding: try JSONSerialization.data(withJSONObject: object), as: UTF8.self)
        }
        let cmd = "speaker-broadcast hi"
        let argv = ["bash", "-lc", cmd]
        // function_call: `arguments` is a JSON string.
        #expect(try broadcasts("response_item", ["type": "function_call", "name": "exec_command", "arguments": json(["cmd": cmd]), "call_id": "c"]))
        // custom_tool_call carries `input`, not `arguments`: JSON text or a raw command.
        #expect(try broadcasts("response_item", ["type": "custom_tool_call", "name": "exec_command", "input": json(["cmd": cmd]), "call_id": "c"]))
        #expect(try broadcasts("response_item", ["type": "custom_tool_call", "name": "shell", "input": cmd, "call_id": "c"]))
        #expect(try !broadcasts("response_item", ["type": "custom_tool_call", "name": "apply_patch", "input": "*** Update File: docs\n" + cmd, "call_id": "c"]))
        // local_shell_call: action.command is an argv.
        #expect(try broadcasts("response_item", ["type": "local_shell_call", "action": ["type": "exec", "command": argv]]))
        // A completed command item, which 0.173 also writes.
        #expect(try broadcasts("event_msg", ["type": "item_completed", "item": ["type": "CommandExecution", "command": argv]]))
        #expect(try !broadcasts("event_msg", ["type": "item_completed", "item": ["type": "CommandExecution", "command": ["ls"]]]))
    }

    // MARK: The verdict

    @Test func aPersonsTurnIsSpoken() async throws {
        let outcome = try await Self.run("codex_person_turn.jsonl")
        #expect(outcome.spoken == ["Synthetic second answer."])
        #expect(outcome.decision.outcome == .spoke)
    }

    @Test func theReplyComesFromTheRolloutWhenTheHookCarriesNone() async throws {
        let outcome = try await Self.run("codex_person_turn.jsonl", lastReply: nil)
        #expect(outcome.spoken == ["Synthetic second answer."], "the final answer, not the narration before it")
    }

    @Test func narrationBetweenToolCallsIsNotTheReply() async throws {
        // The file as it stands when the turn's final reply has not been written yet.
        let outcome = try await Self.run("codex_person_turn.jsonl", lines: 24, lastReply: nil)
        #expect(outcome.spoken.isEmpty, "only commentary is on disk: nothing to say")
        #expect(outcome.decision.reason == "no reply text in the turn")
    }

    @Test func theFirstTurnOfASessionSpeaksItsOwnReply() async throws {
        // Cut after the first turn's final reply, before its `task_complete`.
        let outcome = try await Self.run("codex_person_turn.jsonl", lines: 14, lastReply: "Synthetic first answer.")
        #expect(outcome.spoken == ["Synthetic first answer."])
    }

    @Test func aTurnThatAlreadyBroadcastStaysSilent() async throws {
        let outcome = try await Self.run(
            "codex_broadcast_turn.jsonl", lastReply: "Synthetic written answer.",
            broadcasts: [("019e0000-0000-7000-8000-000000000001", Self.oldTurnStart.addingTimeInterval(3))])
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.decision.reason == "the agent already announced this turn")
    }

    @Test func aCodexExecRunStaysSilent() async throws {
        let outcome = try await Self.run("codex_exec_run.jsonl", lastReply: "Synthetic exec answer.")
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.detached.isEmpty)
        #expect(outcome.decision.reason == "non-interactive Codex run (codex exec)")
    }

    @Test func aSubagentSessionStaysSilent() async throws {
        let outcome = try await Self.run("codex_subagent.jsonl", lastReply: "Synthetic subagent answer.")
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.decision.reason == "Codex subagent session")
    }

    @Test func aTurnAScheduledAutomationStartedStaysSilent() async throws {
        let outcome = try await Self.run("codex_automated_turn.jsonl", lastReply: "Synthetic scheduled answer.")
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.decision.reason == "turn started by an automated prompt")
    }

    @Test func aSubagentsStopEventIsNotATurnEnd() async throws {
        let outcome = try await Self.run("codex_person_turn.jsonl", event: "SubagentStop")
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.decision.reason == "not a Stop event (SubagentStop)")
    }

    @Test func noTranscriptMeansNoSpeech() async throws {
        let outcome = try await Self.run("codex_person_turn.jsonl", transcript: false)
        #expect(outcome.spoken.isEmpty)
        #expect(outcome.decision.reason == "no transcript path in the hook input")
    }

    @Test func anUnreadableOrForeignFileMeansNoSpeech() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-codex-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let manager = await AgentHookRegressionTests.manager(dir)
        for content in [nil, "", "not json at all\n", "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\"}}\n"] {
            let file = dir.appendingPathComponent("r-\(UUID().uuidString).jsonl")
            if let content { try content.write(to: file, atomically: true, encoding: .utf8) }
            let payload = try JSONSerialization.data(withJSONObject: [
                "session_id": "s", "transcript_path": file.path, "hook_event_name": "Stop", "last_assistant_message": "Hello there.",
            ])
            let decision = await CodexHook.run(
                input: payload, config: { manager }, history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")),
                lockDirectory: dir, launchDetached: { _ in Issue.record("nothing goes detached") }
            ) { _, _, _, _ in
                Issue.record("nothing is broadcast")
                return true
            }
            #expect(decision.outcome == .silent)
        }
        let garbage = await CodexHook.run(
            input: Data("not json".utf8), config: { manager }, history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")),
            lockDirectory: dir, launchDetached: { _ in }
        ) { _, _, _, _ in true }
        #expect(garbage == .silent("hook input unreadable"))
    }

    @Test func theSameWordsTwiceAreSpokenOnce() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-codex-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let rollout = dir.appendingPathComponent("r.jsonl")
        try AgentHookRegressionTests.testdata("codex_person_turn.jsonl").write(to: rollout, atomically: true, encoding: .utf8)
        let payload = try JSONSerialization.data(withJSONObject: [
            "session_id": "s", "transcript_path": rollout.path, "hook_event_name": "Stop", "last_assistant_message": "Synthetic second answer.",
        ])
        let manager = await AgentHookRegressionTests.manager(dir)
        let spoken = Calls()
        var decisions: [HookDecision] = []
        for _ in 0..<2 {
            decisions.append(await CodexHook.run(
                input: payload, config: { manager }, history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")),
                lockDirectory: dir, launchDetached: { _ in }
            ) { text, _, _, _ in
                spoken.add(text)
                return true
            })
        }
        #expect(spoken.all == ["Synthetic second answer."])
        #expect(decisions.map(\.outcome) == [.spoke, .silent])
        #expect(decisions[1].reason == "this reply was already said for this turn")
    }

    @Test func aStyledReplyGoesWholeToTheDetachedAnnouncement() async throws {
        let outcome = try await Self.run("codex_person_turn.jsonl", style: .plain)
        #expect(outcome.spoken.isEmpty, "the hook never speaks a reworded reply itself")
        #expect(outcome.detached == ["Synthetic second answer."])
        #expect(outcome.decision.outcome == .handedOff)
    }

    @Test func theDetachedAnnouncementIsForCodexAndItsSession() {
        let session = SessionOrigin.codex(sessionID: "019e0000-0000-7000-8000-000000000001", cwd: "/Users/example/vitruvian-core")
        #expect(DetachedAnnouncement.arguments(text: "hi", agent: .codex, session: session)
            == ["--announce", "hi", "--source", "codex", "--session", "019e0000-0000-7000-8000-000000000001", "--session-name", "vitruvian core"])
        #expect(SessionOrigin.codex(sessionID: "", cwd: "/x") == nil)
    }

    // MARK: Through the command line

    @Test func theCommandLineAnswersEmptyJSONAndLogsCodex() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-codex-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let rollout = dir.appendingPathComponent("r.jsonl")
        try AgentHookRegressionTests.testdata("codex_person_turn.jsonl").write(to: rollout, atomically: true, encoding: .utf8)
        let payload = try JSONSerialization.data(withJSONObject: [
            "session_id": "s", "transcript_path": rollout.path, "hook_event_name": "Stop", "cwd": "/Users/example/project",
            "last_assistant_message": "Codex is done.",
        ])
        let manager = await AgentHookRegressionTests.manager(dir)
        let log = HookDecisionLog(url: dir.appendingPathComponent("decisions.log"))
        let spoken = Calls()
        let output = await VitruvianSpeakerCommandLine.stopHook(
            .codex, input: payload, config: { manager }, history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")),
            standsAside: false, lockDirectory: dir, log: log, launchDetached: { _ in }
        ) { text, _, _, _ in
            spoken.add(text)
            return true
        }
        #expect(output == CLIOutput(stdout: ["{}"]))
        #expect(spoken.all == ["Codex is done."])
        let logged = try String(contentsOf: log.url, encoding: .utf8)
        #expect(logged.contains(" codex spoke sent to Kitchen speaker | Codex is done."), Comment(rawValue: logged))

        // A garbled payload still answers `{}`, and says so in the log.
        let bad = await VitruvianSpeakerCommandLine.stopHook(
            .codex, input: Data("{".utf8), config: { manager }, history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")),
            standsAside: false, lockDirectory: dir, log: log, launchDetached: { _ in }
        ) { _, _, _, _ in true }
        #expect(bad == CLIOutput(stdout: ["{}"]))
        #expect(try String(contentsOf: log.url, encoding: .utf8).contains(" codex silent hook input unreadable"))
    }

    @Test func theCodexSwitchSilencesTheHook() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-codex-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let rollout = dir.appendingPathComponent("r.jsonl")
        try AgentHookRegressionTests.testdata("codex_person_turn.jsonl").write(to: rollout, atomically: true, encoding: .utf8)
        let payload = try JSONSerialization.data(withJSONObject: [
            "session_id": "s", "transcript_path": rollout.path, "hook_event_name": "Stop", "last_assistant_message": "Codex is done.",
        ])
        let manager = await AgentHookRegressionTests.manager(dir)
        await MainActor.run { manager.config.setAnnounces(.codex, false) }
        let decision = await CodexHook.run(
            input: payload, config: { manager }, history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")),
            lockDirectory: dir, launchDetached: { _ in }
        ) { _, _, _, _ in
            Issue.record("switched off")
            return true
        }
        #expect(decision == .silent("announcing Codex is switched off"))
    }

    // MARK: Reading the rollout

    @Test func sessionMetaTellsWhoStartedTheSession() throws {
        func meta(_ source: String, originator: String = "codex-tui", extra: String = "") -> CodexHook.SessionMeta? {
            CodexHook.sessionMeta(line: Data("{\"type\":\"session_meta\",\"payload\":{\"originator\":\"\(originator)\",\"source\":\(source)\(extra)}}".utf8))
        }
        #expect(meta("\"cli\"")?.silentReason == nil)
        #expect(meta("\"vscode\"")?.silentReason == nil)
        #expect(meta("\"exec\"", originator: "codex_exec")?.silentReason != nil)
        #expect(meta("\"cli\"", originator: "codex_exec")?.silentReason != nil)
        #expect(meta("{\"subagent\":{\"review\":null}}")?.source == "subagent")
        #expect(meta("{\"subagent\":\"review\"}")?.silentReason == "Codex subagent session")
        #expect(meta("\"mcp\"")?.silentReason != nil)
        #expect(meta("{\"custom\":\"x\"}")?.silentReason != nil)
        #expect(meta("\"cli\"", extra: ",\"thread_source\":\"guardian_review\"")?.silentReason != nil)
        #expect(meta("\"cli\"", extra: ",\"thread_source\":\"user\"")?.silentReason == nil)
        #expect(CodexHook.sessionMeta(line: Data("{\"type\":\"event_msg\",\"payload\":{}}".utf8)) == nil)
        #expect(CodexHook.sessionMeta(line: Data("garbage".utf8)) == nil)
    }

    @Test func theFirstLineIsReadWhateverItsLength() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-codex-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let file = dir.appendingPathComponent("r.jsonl")
        let long = String(repeating: "x", count: 300_000)
        try "{\"type\":\"session_meta\",\"payload\":{\"source\":\"cli\",\"base_instructions\":{\"text\":\"\(long)\"}}}\n{\"second\":1}\n"
            .write(to: file, atomically: true, encoding: .utf8)
        let line = try #require(CodexHook.firstLine(of: file))
        #expect(CodexHook.sessionMeta(line: line)?.source == "cli")
        // A "first line" past the limit is not read at all.
        #expect(CodexHook.firstLine(of: file, maxBytes: 1000) == nil)
    }

    @Test func shellCallsThatRunABroadcasterAreSeenInEveryShape() {
        func broadcasts(_ call: [String: Any]) -> Bool { CodexHook.callBroadcasts(call) }
        func args(_ dict: [String: Any]) -> String { String(data: try! JSONSerialization.data(withJSONObject: dict), encoding: .utf8)! }
        #expect(broadcasts(["name": "exec_command", "arguments": args(["cmd": "speaker-broadcast \"hi\""])]))
        #expect(broadcasts(["name": "shell", "arguments": args(["command": ["bash", "-lc", "speaker-broadcast \"hi\""]])]))
        #expect(broadcasts(["name": "shell_command", "arguments": args(["command": "cd x && speaker-broadcast \"hi\""])]))
        #expect(broadcasts(["name": "local_shell_call", "action": ["type": "exec", "command": ["zsh", "-c", "/a/b/speaker-broadcast hi"]]]))
        #expect(broadcasts(["name": "exec_command", "arguments": args(["cmd": "\"/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker\" --say hi"])]))
        #expect(broadcasts(["name": "exec_command", "arguments": args(["cmd": "grep -rn speaker-broadcast Sources"])]) == false, "the name as data is not an announcement")
        #expect(broadcasts(["name": "exec_command", "arguments": args(["cmd": "ls"])]) == false)
        #expect(broadcasts(["name": "update_plan", "arguments": "{}"]) == false)
        #expect(broadcasts(["name": "exec_command", "arguments": "not json"]) == false)
    }

    @Test func aNonPersonTriggerMakesItsPromptNonPlain() {
        func prompt(_ trigger: String?) -> ClaudeStopHook.Entry? {
            var attribution = ""
            if let trigger { attribution = ",\"turn_attribution\":{\"turn_id\":\"t\",\"turn_trigger\":\"\(trigger)\"}" }
            let text = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\",\"turn_id\":\"t\"\(attribution)}}\n"
                + "{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"Do the thing.\"}}\n"
            return CodexHook.parseRollout(text).first
        }
        #expect(prompt(nil)?.isPlainUserPrompt == true, "an older rollout names no trigger")
        #expect(prompt("user")?.isPlainUserPrompt == true)
        #expect(prompt("queue")?.isPlainUserPrompt == true)
        #expect(prompt("exec")?.isPlainUserPrompt == false)
        #expect(prompt("automation_heartbeat_scheduled")?.isPlainUserPrompt == false)
        #expect(prompt("memory_consolidation")?.isPrompt == true)
        #expect(prompt("exec")?.isPrompt == true)
    }

    @Test func aSubagentNotificationIsNotAPersonsPrompt() {
        let text = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"<subagent_notification>{}</subagent_notification>\"}}\n"
        #expect(CodexHook.parseRollout(text).first?.isPlainUserPrompt == false)
    }

    @Test func aRealRolloutsOtherRecordsAreSkipped() {
        let entries = CodexHook.parseRollout(
            (try? AgentHookRegressionTests.testdata("codex_person_turn.jsonl")) ?? "")
        #expect(entries.filter(\.isPrompt).count == 2)
        #expect(entries.filter(\.isTurnEnd).count == 1)
        #expect(entries.filter { $0.role == "assistant" && !$0.text.isEmpty }.map(\.text)
            == ["Synthetic first answer.", "Synthetic second answer."])
        #expect(entries.contains(where: \.mentionsBroadcast) == false)
    }

    @Test func theSampleHookPayloadHasEveryFieldTheReaderUses() throws {
        let payload = try JSONSerialization.jsonObject(with: Data(try AgentHookRegressionTests.testdata("codex_stop_payload.json").utf8)) as? [String: Any]
        for key in ["session_id", "turn_id", "transcript_path", "cwd", "hook_event_name", "last_assistant_message", "stop_hook_active"] {
            #expect(payload?[key] != nil, Comment(rawValue: key))
        }
        #expect(payload?["hook_event_name"] as? String == "Stop")
    }
}

@Suite struct BoundedStandardInputTests {
    @Test func readsWhatIsThereAndStopsAtTheEnd() throws {
        let pipe = Pipe()
        pipe.fileHandleForWriting.write(Data("{\"a\":1}".utf8))
        try pipe.fileHandleForWriting.close()
        #expect(BoundedStandardInput.read(fd: pipe.fileHandleForReading.fileDescriptor) == Data("{\"a\":1}".utf8))
    }

    /// It gives up after its own limit instead of waiting for an end that
    /// never comes. Read on a thread of its own and waited for, so a reader
    /// that never gives up fails at the wait instead of a busy machine's
    /// slowness failing a fixed 3 s check.
    @Test func givesUpOnAPipeNobodyCloses() async {
        let pipe = Pipe()
        final class Box: @unchecked Sendable {
            let lock = NSLock()
            var data: Data?
        }
        let box = Box()
        let fd = pipe.fileHandleForReading.fileDescriptor
        Thread.detachNewThread {
            let data = BoundedStandardInput.read(fd: fd, timeout: 0.3)
            box.lock.withLock { box.data = data }
        }
        await until { box.lock.withLock { box.data != nil } }
        #expect(box.lock.withLock { box.data } == Data())
        try? pipe.fileHandleForWriting.close()
    }

    @Test func stopsAtTheSizeLimit() throws {
        let pipe = Pipe()
        let writer = pipe.fileHandleForWriting
        // A thread of its own: the shared dispatch pool can be full of other
        // tests' blocked waits, and a writer that never gets to run leaves the
        // reader polling an empty pipe until its timeout (what CI saw: 0 bytes).
        Thread.detachNewThread {
            writer.write(Data(repeating: 0x61, count: 200_000))
            try? writer.close()
        }
        let data = BoundedStandardInput.read(fd: pipe.fileHandleForReading.fileDescriptor, maxBytes: 100_000, timeout: 60)
        #expect(data.count == 100_000)
        // Let the writer finish: closing the read end under it would kill the test process.
        _ = pipe.fileHandleForReading.readDataToEndOfFile()
    }

    /// A signal (a child process ending, in a busy process) makes `read`
    /// fail with EINTR, and a not-yet-ready descriptor with EAGAIN. Neither
    /// is the end of the input: the hook must ask again, or it hands Codex's
    /// payload to the reader cut short, or empty.
    @Test func aReadThatIsInterruptedIsTriedAgainNotTakenForTheEnd() throws {
        final class Failures: @unchecked Sendable { var left = [EINTR, EAGAIN, EINTR] }
        let failures = Failures()
        let pipe = Pipe()
        pipe.fileHandleForWriting.write(Data("{\"hook_event_name\":\"Stop\"}".utf8))
        try pipe.fileHandleForWriting.close()
        let data = BoundedStandardInput.read(fd: pipe.fileHandleForReading.fileDescriptor, timeout: 30) { fd, buffer, count in
            if !failures.left.isEmpty {
                errno = failures.left.removeFirst()
                return -1
            }
            return Darwin.read(fd, buffer, count)
        }
        #expect(String(decoding: data, as: UTF8.self) == "{\"hook_event_name\":\"Stop\"}")
        #expect(failures.left.isEmpty, "every injected failure was met")
    }

    @Test func aRealReadErrorEndsTheInput() throws {
        let pipe = Pipe()
        pipe.fileHandleForWriting.write(Data("abc".utf8))
        try pipe.fileHandleForWriting.close()
        let data = BoundedStandardInput.read(fd: pipe.fileHandleForReading.fileDescriptor, timeout: 30) { _, _, _ in
            errno = EIO
            return -1
        }
        #expect(data.isEmpty)
    }

    /// POLLNVAL is the end, not something to wait out: with an hour to wait,
    /// the read still comes back. Read on a thread of its own and waited
    /// for, so a reader that waits out its limit fails at the wait instead
    /// of a busy machine failing a fixed 5 s check.
    @Test func aClosedDescriptorEndsTheInputAtOnce() async {
        final class Box: @unchecked Sendable {
            let lock = NSLock()
            var data: Data?
        }
        let box = Box()
        Thread.detachNewThread {
            let data = BoundedStandardInput.read(fd: 999, timeout: 3600)
            box.lock.withLock { box.data = data }
        }
        await until { box.lock.withLock { box.data != nil } }
        #expect(box.lock.withLock { box.data } == Data())
    }
}
