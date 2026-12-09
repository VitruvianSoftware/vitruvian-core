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

// Bugs found in a review of the agent-harness integration (2026-12-03). Each
// test here was written first and run against the code as it was, to see it
// fail. The shapes of the transcripts are the ones real Antigravity and
// Claude Code sessions write (checked against the owner's own logs, read
// only); the words in them are made up.

private func scratch() -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-harness-\(UUID().uuidString)")
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func json(_ object: [String: Any]) -> String {
    String(data: try! JSONSerialization.data(withJSONObject: object), encoding: .utf8)!
}

/// What reached the speaker and what was handed to `--announce`.
private final class Sink: @unchecked Sendable {
    private let lock = NSLock()
    private var spokenItems: [String] = []
    private var detachedItems: [String] = []
    private var attemptItems = 0
    func spoke(_ text: String) { lock.withLock { spokenItems.append(text) } }
    func handedOff(_ text: String) { lock.withLock { detachedItems.append(text) } }
    func attempt() -> Int { lock.withLock { attemptItems += 1; return attemptItems } }
    var spoken: [String] { lock.withLock { spokenItems } }
    var detached: [String] { lock.withLock { detachedItems } }
    var attempts: Int { lock.withLock { attemptItems } }
}

// MARK: - Antigravity

/// Antigravity's own transcript rows, in the shape it writes.
private enum Agy {
    static func step(
        _ type: String, _ content: String = "", source: String? = nil, calls: [[String: Any]] = [], index: Int = 0
    ) -> String {
        var obj: [String: Any] = [
            "step_index": index, "type": type, "content": content, "status": "DONE",
            "source": source ?? (type == "USER_INPUT" ? "USER_EXPLICIT" : "MODEL"),
        ]
        if !calls.isEmpty { obj["tool_calls"] = calls }
        return json(obj)
    }

    static func user(_ text: String) -> String {
        step("USER_INPUT", "<USER_REQUEST>\n\(text)\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe current local time is: 2026-12-03T07:00:00-08:00.\n</ADDITIONAL_METADATA>")
    }

    static func reply(_ text: String) -> String { step("PLANNER_RESPONSE", text) }

    static func toolStep() -> String {
        step("PLANNER_RESPONSE", "", calls: [["name": "schedule", "args": ["CronExpression": "\"*/2 * * * *\""]]])
    }

    /// The system message Antigravity writes when a background task or a
    /// subagent wakes the model (`source: SYSTEM`, `[Message] ... sender=...`).
    static func wake(_ body: String = "Re-check the thread for a reply.") -> String {
        step("SYSTEM_MESSAGE", "The following is a <SYSTEM_MESSAGE> not actually sent by the user. It is provided by the system as important information to pay attention to.\n\n<SYSTEM_MESSAGE>\n[Message] timestamp=2026-12-03T15:42:14Z sender=cf2f7f21-e152-44ae-86ff-936d160d1d65/task-6 priority=MESSAGE_PRIORITY_HIGH content=\(body)\n</SYSTEM_MESSAGE>", source: "SYSTEM")
    }

    /// The system message Antigravity writes when a recurring cron task triggers
    /// (`sender=<id>/task-<n>`, ending with `(iteration <k>)`).
    static func cronWake(_ prompt: String, iteration: Int = 1) -> String {
        step("SYSTEM_MESSAGE", "The following is a <SYSTEM_MESSAGE> not actually sent by the user. It is provided by the system as important information to pay attention to.\n\n<SYSTEM_MESSAGE>\n[Message] timestamp=2026-12-09T07:07:05Z sender=135590b2-3441-4fe6-b848-617adf3ad9ae/task-3972 priority=MESSAGE_PRIORITY_HIGH content=\(prompt) (iteration \(iteration))\n</SYSTEM_MESSAGE>", source: "SYSTEM")
    }

    /// The note Antigravity attaches to the first input after a restart.
    static func restartNotice() -> String {
        step("SYSTEM_MESSAGE", "The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE>\n[Message] timestamp=2026-12-03T15:13:36Z sender=system priority=MESSAGE_PRIORITY_LOW content=[Notice] All your subagents and background tasks have been stopped due to server restart.\n</SYSTEM_MESSAGE>", source: "SYSTEM")
    }

    /// What a pre-invocation hook injects before every model call.
    static func hookNote() -> String {
        step("SYSTEM_MESSAGE", "The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE>\nThe following system message was injected by a PreInvocation hook:\nLIVE GIT WORKSPACE: branch main\n</SYSTEM_MESSAGE>", source: "SYSTEM_SDK")
    }
}

@MainActor private func configured(_ dir: URL, _ change: (@MainActor (inout SpeakerConfig) -> Void)? = nil) -> ConfigManager {
    let manager = AgentHookRegressionTests.manager(dir)
    change?(&manager.config)
    return manager
}

/// Runs the Antigravity hook as Antigravity does: the payload on stdin, the
/// transcript on disk. Returns what was spoken and the decision log's text.
private func runAntigravity(
    _ lines: [String], reason: String = "NO_TOOL_CALL", idle: Bool = true,
    dir: URL = scratch(), conversation: String = "conv-1",
    broadcast: @escaping @Sendable (String) throws -> Bool = { _ in true }
) async throws -> (spoken: [String], attempts: Int, log: String) {
    let logs = dir.appendingPathComponent("brain/\(conversation)/.system_generated/logs")
    try FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
    let transcript = logs.appendingPathComponent("transcript.jsonl")
    try (lines.joined(separator: "\n") + "\n").write(to: transcript, atomically: true, encoding: .utf8)
    let payload: [String: Any] = ["transcriptPath": transcript.path, "terminationReason": reason, "fullyIdle": idle]
    let manager = await configured(dir)
    let sink = Sink()
    let log = HookDecisionLog(url: dir.appendingPathComponent("decisions.log"))
    _ = await VitruvianSpeakerCommandLine.stopHook(
        .antigravity, input: try JSONSerialization.data(withJSONObject: payload), config: { manager },
        history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")), standsAside: false,
        lockDirectory: dir, environment: [:], log: log, launchDetached: { sink.handedOff($0) }
    ) { text, _, _, _ in
        _ = sink.attempt()
        let sent = try broadcast(text)
        if sent { sink.spoke(text) }
        return sent
    }
    let text = (try? String(contentsOf: log.url, encoding: .utf8)) ?? ""
    return (sink.spoken, sink.attempts, text)
}

// MARK: Item 1 and 2: which Antigravity stops are spoken

@Suite struct AntigravityStopTests {
    @Test func aReplyToAPersonIsSpokenWhileABackgroundTaskStillRuns() async throws {
        // 2026-12-03 15:29: the person asked for a watch on a Slack reply; the
        // agent started a background monitor and said so. `fullyIdle` was
        // false (the monitor runs), and the old reader dropped the reply.
        let lines = [
            Agy.user("Watch Fidel's DM and tell me when he replies."), Agy.hookNote(), Agy.toolStep(),
            Agy.step("GENERIC", "Tool is running as a background task"),
            Agy.reply("I started a background monitor for his reply and will notify you as soon as he responds."),
        ]
        let run = try await runAntigravity(lines, idle: false)
        #expect(run.spoken == ["I started a background monitor for his reply and will notify you as soon as he responds."], "\(run.log)")
    }

    @Test func aTurnTheBackgroundTaskWokenStaysSilentWhileTheTaskKeepsRunning() async throws {
        // The same session two minutes later: the monitor wakes the model, it
        // says "no reply yet", and the monitor is still running. Every two
        // minutes for an hour: this must stay quiet.
        let lines = [
            Agy.user("Watch Fidel's DM and tell me when he replies."), Agy.reply("I started a background monitor."),
            Agy.wake(), Agy.hookNote(), Agy.toolStep(), Agy.reply("No reply yet (check 1/60). Continuing to monitor."),
        ]
        let run = try await runAntigravity(lines, idle: false)
        #expect(run.spoken.isEmpty)
        #expect(run.attempts == 0)
    }

    @Test func theWakeTurnThatEndsTheWorkIsSpoken() async throws {
        let lines = [
            Agy.user("Watch Fidel's DM and tell me when he replies."), Agy.reply("I started a background monitor."),
            Agy.wake(), Agy.hookNote(), Agy.reply("Fidel replied: he is all set."),
        ]
        let run = try await runAntigravity(lines, idle: true)
        #expect(run.spoken == ["Fidel replied: he is all set."])
    }

    @Test func aRecurringCronWakeStaysSilentEvenWhenFullyIdle() async throws {
        let lines = [
            Agy.user("Check the incident."), Agy.reply("Resolved."),
            Agy.cronWake("Check pipelines."), Agy.reply("All pipelines are healthy."),
        ]
        let run = try await runAntigravity(lines, idle: true)
        #expect(run.spoken.isEmpty)
        #expect(run.log.contains("turn started by an automated prompt"), "\(run.log)")
    }

    @Test func aRecurringCronWakeWithNestedTaskOrSubagentWakeStaysSilent() async throws {
        let lines = [
            Agy.user("Check the incident."), Agy.reply("Resolved."),
            Agy.cronWake("Check pipelines."), Agy.wake(), Agy.reply("All pipelines are healthy."),
        ]
        let run = try await runAntigravity(lines, idle: true)
        #expect(run.spoken.isEmpty)
    }

    @Test func aPersonsPromptAfterARecurringCronWakeStillSpeaks() async throws {
        let lines = [
            Agy.user("Check the incident."), Agy.reply("Resolved."),
            Agy.cronWake("Check pipelines."), Agy.reply("All pipelines are healthy."),
            Agy.user("What is the status?"), Agy.reply("Everything is green."),
        ]
        let run = try await runAntigravity(lines, idle: true)
        #expect(run.spoken == ["Everything is green."])
    }

    @Test func aRestartNoticeOnTheFirstInputDoesNotMakeThePersonsTurnAWakeTurn() async throws {
        // Antigravity attaches `[Notice] ... server restart` to the first
        // input after a restart. It is not a background task waking the model.
        let lines = [Agy.user("Is our TTS using Python?"), Agy.restartNotice(), Agy.hookNote(), Agy.reply("Yes, through mlx-audio.")]
        let run = try await runAntigravity(lines, idle: false)
        #expect(run.spoken == ["Yes, through mlx-audio."])
    }

    @Test func aCommandTurnThatEndsByAHookIsLeftSilent() async throws {
        // The one `TERMINAL_CUSTOM_HOOK` in the owner's log was a `/compact`
        // turn: nothing was said, and the model's earlier reply is not news.
        let lines = [Agy.user("Which model are you?"), Agy.reply("Gemini 4"), Agy.user("/compact")]
        let run = try await runAntigravity(lines, reason: "TERMINAL_CUSTOM_HOOK", idle: true)
        #expect(run.spoken.isEmpty)
    }

    @Test func aWakeTurnThatSaysNothingDoesNotSpeakTheEarlierReplyAgain() async throws {
        // A background task finishes, the model has nothing to add (an empty
        // reply). The turn's only text is the answer already given, minutes ago.
        let lines = [
            Agy.user("Run the audit."), Agy.reply("The audit is running."),
            Agy.wake("Task finished with exit code 0."), Agy.hookNote(), Agy.reply(""),
        ]
        let run = try await runAntigravity(lines, idle: true)
        #expect(run.spoken.isEmpty, "spoke \(run.spoken)")
    }

    @Test func aReplyIsNotSpokenTwiceWhenTheWakeTurnAddsNothing() async throws {
        // The person's turn is spoken at once (the task still runs), then the
        // task ends and the model says nothing: one announcement in total.
        let dir = scratch()
        let ask = [Agy.user("Run the audit."), Agy.hookNote(), Agy.reply("The audit is running in the background.")]
        let first = try await runAntigravity(ask, idle: false, dir: dir)
        let second = try await runAntigravity(
            ask + [Agy.wake("Task finished with exit code 0."), Agy.hookNote(), Agy.reply("")], idle: true, dir: dir)
        #expect(first.spoken + second.spoken == ["The audit is running in the background."])
    }
}

// MARK: - Item 3: who a prompt is

private func claudeRow(_ type: String, _ message: [String: Any], uuid: String? = nil, extra: [String: Any] = [:]) -> String {
    var obj: [String: Any] = ["type": type, "message": message]
    if let uuid { obj["uuid"] = uuid }
    return json(obj.merging(extra) { $1 })
}

private func claudePrompt(_ text: String, uuid: String? = nil) -> String {
    claudeRow("user", ["role": "user", "content": text], uuid: uuid)
}

private func claudeBlocks(_ texts: [String], uuid: String? = nil) -> String {
    claudeRow("user", ["role": "user", "content": texts.map { ["type": "text", "text": $0] }], uuid: uuid)
}

private func claudeReply(_ text: String) -> String {
    claudeRow("assistant", ["role": "assistant", "content": [["type": "text", "text": text]]])
}

private func claudeRan(_ command: String) -> String {
    claudeRow("assistant", ["role": "assistant", "content": [["type": "tool_use", "name": "Bash", "input": ["command": command]]]])
}

private let claudeTurnEnd = json(["type": "system", "subtype": "stop_hook_summary", "hookCount": 1])

private func claudeVerdict(_ rows: [String], finalReply: String? = "Done.") -> ClaudeStopHook.Verdict {
    ClaudeStopHook.verdict(entries: ClaudeStopHook.parseTranscript(rows.joined(separator: "\n")), finalReply: finalReply)
}

@Suite struct PromptMentionTests {
    /// What the owner's own prompts looked like (2026-09-26, the Speaker's
    /// own repo): a person talking about the command, not telling the agent
    /// when to announce.
    static let personsPromptsThatMentionTheCommand = [
        "add the speaker-broadcast allow rule and retest",
        "update speaker-broadcast --status to show the Mac too",
        "why did speaker-broadcast print the wrong room?",
        "Here is the failing output:\n```\n$ speaker-broadcast --status\nerror: no speaker\n```\nFix it.",
        "Please review this change.\n> do not announce this one\n> (pasted from the old prompt)\nWhat do you think?",
    ]

    @Test(arguments: personsPromptsThatMentionTheCommand)
    func aPersonsPromptThatMentionsTheCommandIsStillRead(prompt: String) {
        #expect(ClaudeStopHook.isHumanUserText(prompt), "\(prompt)")
        #expect(claudeVerdict([claudePrompt(prompt), claudeReply("Done.")]) == .speak("Done."), "\(prompt)")
        let agy = AntigravityHook.parseTranscript([Agy.user(prompt), Agy.reply("Done.")].joined(separator: "\n"))
        #expect(ClaudeStopHook.verdict(entries: agy) == .speak("Done."), "\(prompt)")
    }

    static let quietOrSelfBroadcastingPrompts = [
        "<scheduled-task name=\"watch\">\nAutomated run",
        "This is an automated hourly run. do NOT run speaker-broadcast on a clean run.",
        "Check the homelab cluster health. Keep the conversational response concise; do not run `speaker-broadcast` on an all-green check.",
        "Remember if nothing is wrong, you don't have to announce it to me on the home speaker",
        "Do not announce this one, I am in a meeting.",
        "Please don't announce anything until I say so.",
        "Do not commit or push. Do not run speaker-broadcast or any other notification command.",
    ]

    /// Orders to announce. Whether the agent did is in the transcript, so the
    /// order alone does not silence the turn: with no call, the reply is read.
    static let ordersToAnnounce = [
        "When you finish, run speaker-broadcast with a one-line summary.",
        "Use `speaker-broadcast` once at the end to say what you found.",
    ]

    @Test(arguments: ordersToAnnounce)
    func anOrderToAnnounceThatTheAgentDidNotCarryOutIsRead(prompt: String) {
        #expect(ClaudeStopHook.isHumanUserText(prompt), "\(prompt)")
        #expect(claudeVerdict([claudePrompt(prompt), claudeReply("Done.")]) == .speak("Done."), "\(prompt)")
        #expect(claudeVerdict([claudePrompt(prompt), claudeRan("speaker-broadcast \"Done.\""), claudeReply("Done.")])
            == .silent("the agent already announced this turn"), "\(prompt)")
    }

    @Test(arguments: quietOrSelfBroadcastingPrompts)
    func aGenuineQuietOrSelfBroadcastingPromptStaysSilent(prompt: String) {
        #expect(!ClaudeStopHook.isHumanUserText(prompt), "\(prompt)")
        #expect(claudeVerdict([claudePrompt(prompt), claudeReply("Done.")]) != .speak("Done."), "\(prompt)")
        let agy = AntigravityHook.parseTranscript([Agy.user(prompt), Agy.reply("Done.")].joined(separator: "\n"))
        #expect(ClaudeStopHook.verdict(entries: agy) != .speak("Done."), "\(prompt)")
    }

    @Test func aTurnWhereTheAgentActuallyRanTheCommandStaysSilentWhateverThePromptSaid() {
        let rows = [claudePrompt("update speaker-broadcast --status to show the Mac too"),
                    claudeRan("speaker-broadcast \"Updated the status line.\""), claudeReply("Updated the status line.")]
        #expect(claudeVerdict(rows) == .silent("the agent already announced this turn"))
    }

    @Test func aPromptIsJudgedByAllItsTextBlocksNotTheLastOne() {
        // Claude Code adds `<system-reminder>` blocks to a prompt row. They are
        // not the person's words: not when they come last, and not when the
        // reminder happens to name the command (a skill list does).
        let reminder = "<system-reminder>\nSkills available: vitruvian-speaker (run speaker-broadcast to announce)\n</system-reminder>"
        #expect(claudeVerdict([claudeBlocks(["Please check the build.", reminder]), claudeReply("Done.")]) == .speak("Done."),
                "a reminder that names the command must not silence the turn")
        // The person's own quiet request, with a reminder after it.
        let plainReminder = "<system-reminder>\nToday is Thursday.\n</system-reminder>"
        #expect(claudeVerdict([claudeBlocks(["Don't announce this one, just do it.", plainReminder]), claudeReply("Done.")]) != .speak("Done."),
                "the quiet request is in the first block")
        // An automation's prompt followed by a reminder.
        let task = "<task-notification>\n<task-id>b1</task-id>\n</task-notification>"
        #expect(claudeVerdict([claudeBlocks([task, "<system-reminder>x</system-reminder>"]), claudeReply("Done.")])
            == .silent("no prompt from a person"))
        // A person's text in two blocks is one prompt.
        #expect(claudeVerdict([claudeBlocks(["First part of my message.", "Second part, do not announce it."]), claudeReply("Done.")]) != .speak("Done."))
    }

    @Test func areminderInsideTheTextOfAPromptIsNotThePersonsWords() {
        let text = "Please check the build.\n<system-reminder>Run speaker-broadcast at the end.</system-reminder>"
        #expect(claudeVerdict([claudePrompt(text), claudeReply("Done.")]) == .speak("Done."))
    }
}

// MARK: - Item 4: the log explains every silence

private func runClaudeThroughLog(
    _ rows: [String], finalReply: String?, dir: URL = scratch()
) async throws -> (lines: [String], spoken: [String]) {
    let transcript = dir.appendingPathComponent("session.jsonl")
    try (rows.joined(separator: "\n") + "\n").write(to: transcript, atomically: true, encoding: .utf8)
    var payload: [String: Any] = ["session_id": "ses-1", "transcript_path": transcript.path, "cwd": "/Users/me/project"]
    if let finalReply { payload["last_assistant_message"] = finalReply }
    let manager = await configured(dir)
    let sink = Sink()
    let log = HookDecisionLog(url: dir.appendingPathComponent("decisions.log"))
    _ = await VitruvianSpeakerCommandLine.stopHook(
        .claudeCode, input: try JSONSerialization.data(withJSONObject: payload), config: { manager },
        history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")), standsAside: false,
        lockDirectory: dir, environment: [:], log: log, launchDetached: { sink.handedOff($0) }
    ) { text, _, _, _ in
        sink.spoke(text)
        return true
    }
    let text = (try? String(contentsOf: log.url, encoding: .utf8)) ?? ""
    return (text.split(separator: "\n").map(String.init), sink.spoken)
}

@Suite struct HookLogExplainsSilenceTests {
    @Test func aTurnAnAutomationStartedLogsThePromptThatStartedIt() async throws {
        let rows = [claudePrompt("hi"), claudeReply("old"), claudeTurnEnd,
                    claudeRow("user", ["role": "user", "content": "<task-notification>\nbuild 42 finished\n</task-notification>"],
                              extra: ["origin": ["kind": "task-notification"]]),
                    claudeReply("The build passed.")]
        let run = try await runClaudeThroughLog(rows, finalReply: "The build passed.")
        #expect(run.spoken.isEmpty)
        let line = try #require(run.lines.last)
        #expect(line.contains("claude-code silent turn started by an automated prompt"), "\(line)")
        #expect(line.contains("build 42 finished"), "the line must show which prompt it was: \(line)")
    }

    @Test func aQuietRequestLogsTheWordsThatAskedForIt() async throws {
        let run = try await runClaudeThroughLog(
            [claudePrompt("Fix the typo, and don't announce it, I'm in a meeting."), claudeReply("Fixed.")], finalReply: "Fixed.")
        let line = try #require(run.lines.last)
        #expect(line.contains("claude-code silent no prompt from a person"), "\(line)")
        #expect(line.contains("don't announce it"), "the words that asked for quiet: \(line)")
    }

    @Test func aTurnWithNoReplyLogsThePrompt() async throws {
        let run = try await runClaudeThroughLog([claudePrompt("Summarise the open pull requests please")], finalReply: nil)
        let line = try #require(run.lines.last)
        #expect(line.contains("silent no reply text in the turn"), "\(line)")
        #expect(line.contains("Summarise the open pull requests"), "\(line)")
    }

    @Test func aBusyAntigravityStopLogsTheReplyItSkipped() async throws {
        let lines = [Agy.user("Watch the thread."), Agy.reply("I started it."), Agy.wake(),
                     Agy.reply("No reply yet (check 3/60). Continuing to monitor.")]
        let run = try await runAntigravity(lines, idle: false)
        let line = try #require(run.log.split(separator: "\n").last.map(String.init))
        #expect(line.contains("antigravity silent"), "\(line)")
        #expect(line.contains("No reply yet (check 3/60)"), "\(line)")
    }

    @Test func theSnippetIsShortAndOneCleanLine() async throws {
        let messy = "Please\tdo\nthis:\u{0007}\u{001B}[31m red \u{0000} " + String(repeating: "word ", count: 60) + "and don't announce it"
        let run = try await runClaudeThroughLog([claudePrompt(messy), claudeReply("Done.")], finalReply: "Done.")
        let line = try #require(run.lines.last)
        #expect(run.lines.count == 1)
        #expect(!line.unicodeScalars.contains { $0.value < 0x20 && $0 != "\t" } && !line.contains("\t"), "\(line.debugDescription)")
        let snippet = try #require(line.components(separatedBy: " | ").last)
        #expect(snippet.count <= HookDecisionLog.snippetLength + 40, "short: \(snippet.count) in \(line)")
    }

    @Test func aSpokenLineStillShowsTheReply() async throws {
        let run = try await runClaudeThroughLog([claudePrompt("q"), claudeReply("It works.")], finalReply: "It works.")
        let line = try #require(run.lines.last)
        #expect(line.contains("claude-code spoke sent to Kitchen speaker | It works."), "\(line)")
    }
}

// MARK: - Item 5: saying a reply once, and only once it was said

/// Runs the Claude Code hook against `rows`, as Claude Code calls it,
/// sharing `dir` (and so the de-duplication) with every other run in it.
private func runClaude(
    dir: URL, rows: [String], finalReply: String, session: String = "ses-1",
    configure: (@MainActor (inout SpeakerConfig) -> Void)? = nil,
    broadcast: @escaping @Sendable (Int, String) throws -> Bool = { _, _ in true },
    sink: Sink
) async throws {
    let transcript = dir.appendingPathComponent("\(session).jsonl")
    try (rows.joined(separator: "\n") + "\n").write(to: transcript, atomically: true, encoding: .utf8)
    let payload: [String: Any] = [
        "session_id": session, "transcript_path": transcript.path, "cwd": "/Users/me/project",
        "last_assistant_message": finalReply,
    ]
    let manager = await configured(dir, configure)
    await ClaudeStopHook.run(
        input: try JSONSerialization.data(withJSONObject: payload), config: { manager },
        history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")), lockDirectory: dir,
        launchDetached: { sink.handedOff($0) }
    ) { text, _, _, _ in
        let attempt = sink.attempt()
        let sent = try broadcast(attempt, text)
        if sent { sink.spoke(text) }
        return sent
    }
}

/// Makes every file in `dir` look `seconds` old, as if that long had passed.
private func ageEverything(in dir: URL, by seconds: TimeInterval) throws {
    let fm = FileManager.default
    for url in try fm.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil) {
        try fm.setAttributes([.modificationDate: Date().addingTimeInterval(-seconds)], ofItemAtPath: url.path)
    }
}

@Suite struct DedupeTests {
    @Test func aRepeatStopForTheSameTurnMoreThanTenSecondsLaterIsNotSpokenAgain() async throws {
        let dir = scratch()
        let sink = Sink()
        let rows = [claudePrompt("Fix the build", uuid: "u1"), claudeReply("Fixed the build.")]
        try await runClaude(dir: dir, rows: rows, finalReply: "Fixed the build.", sink: sink)
        try ageEverything(in: dir, by: 120)
        try await runClaude(dir: dir, rows: rows, finalReply: "Fixed the build.", sink: sink)
        #expect(sink.spoken == ["Fixed the build."], "spoken twice: \(sink.spoken)")
    }

    @Test func twoDifferentRepliesThatShareTheirOpeningAreBothSpoken() async throws {
        let dir = scratch()
        let sink = Sink()
        // Both are cut to the same words by the speech length, and differ after.
        let opening = Array(repeating: "the migration touched every table in the reporting schema", count: 14).joined(separator: " ")
        let rows = [claudePrompt("Run the migration", uuid: "u1")]
        try await runClaude(dir: dir, rows: rows, finalReply: opening + " and it passed.", sink: sink)
        try await runClaude(dir: dir, rows: rows, finalReply: opening + " but it failed.", sink: sink)
        #expect(sink.spoken.count == 2, "merged into one: \(sink.spoken.count)")
    }

    @Test func twoIdenticalShortRepliesInSeparateTurnsAreBothSpoken() async throws {
        let dir = scratch()
        let sink = Sink()
        let first = [claudePrompt("Rename the file", uuid: "u1"), claudeReply("Done.")]
        try await runClaude(dir: dir, rows: first, finalReply: "Done.", sink: sink)
        let second = first + [claudeTurnEnd, claudePrompt("Now delete the old one", uuid: "u2"), claudeReply("Done.")]
        try await runClaude(dir: dir, rows: second, finalReply: "Done.", sink: sink)
        #expect(sink.spoken == ["Done.", "Done."], "the second Done. was lost: \(sink.spoken)")
    }

    @Test func twoTurnsWithTheSamePromptAndReplyAreBothSpoken() async throws {
        let dir = scratch()
        let sink = Sink()
        let first = [claudePrompt("continue", uuid: "u1"), claudeReply("Done.")]
        try await runClaude(dir: dir, rows: first, finalReply: "Done.", sink: sink)
        let second = first + [claudeTurnEnd, claudePrompt("continue", uuid: "u2"), claudeReply("Done.")]
        try await runClaude(dir: dir, rows: second, finalReply: "Done.", sink: sink)
        #expect(sink.spoken == ["Done.", "Done."])
    }

    @Test func aBroadcastThatFailedCanBeTriedAgain() async throws {
        let dir = scratch()
        let sink = Sink()
        let rows = [claudePrompt("Fix the build", uuid: "u1"), claudeReply("Fixed the build.")]
        // The speaker is unreachable the first time (false), then throws, then works.
        let results: @Sendable (Int, String) throws -> Bool = { attempt, _ in
            struct Unreachable: Error {}
            if attempt == 2 { throw Unreachable() }
            return attempt >= 3
        }
        for _ in 0..<3 {
            try await runClaude(dir: dir, rows: rows, finalReply: "Fixed the build.", broadcast: results, sink: sink)
        }
        #expect(sink.attempts == 3, "a failed broadcast must not use the reply up: \(sink.attempts) attempts")
        #expect(sink.spoken == ["Fixed the build."])
        // Once it was said, it is said.
        try await runClaude(dir: dir, rows: rows, finalReply: "Fixed the build.", broadcast: results, sink: sink)
        #expect(sink.attempts == 3)
    }

    @Test func aReplyHeldBackBySnoozeIsNotUsedUp() async throws {
        let dir = scratch()
        let sink = Sink()
        let rows = [claudePrompt("Fix the build", uuid: "u1"), claudeReply("Fixed the build.")]
        try await runClaude(
            dir: dir, rows: rows, finalReply: "Fixed the build.",
            configure: { $0.snoozeUntil = Date().addingTimeInterval(3600); $0.snoozeQueue = false }, sink: sink)
        #expect(sink.attempts == 0)
        try await runClaude(
            dir: dir, rows: rows, finalReply: "Fixed the build.", configure: { $0.snoozeUntil = nil }, sink: sink)
        #expect(sink.spoken == ["Fixed the build."], "the snoozed reply was recorded as said")
    }

    @Test func aReplyHandedToADetachedAnnouncementIsSaidOnce() async throws {
        let dir = scratch()
        let sink = Sink()
        let rows = [claudePrompt("Fix the build", uuid: "u1"), claudeReply("Fixed the build.")]
        let local: @MainActor (inout SpeakerConfig) -> Void = { $0.effectiveSpeakLocal = true; $0.effectiveSpeakHome = false }
        try await runClaude(dir: dir, rows: rows, finalReply: "Fixed the build.", configure: local, sink: sink)
        try ageEverything(in: dir, by: 120)
        try await runClaude(dir: dir, rows: rows, finalReply: "Fixed the build.", configure: local, sink: sink)
        #expect(sink.detached == ["Fixed the build."])
    }
}

// MARK: - Item 6: Claude Code's cached copy of the plugin

private let appProgram = "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker"
private let movedProgram = "/Users/someone/Downloads/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker"

/// A stand-in for `claude plugin ...` that behaves like the real one where
/// it matters here: installing or updating copies the marketplace's plugin
/// into `~/.claude/plugins/cache/<marketplace>/<plugin>/<version>/` and
/// records that path.
private final class CachingClaude: @unchecked Sendable {
    let home: URL
    private let lock = NSLock()
    private(set) var calls: [[String]] = []
    /// Commands that fail (exit 1), named by their first words
    /// (`plugin install`, `plugin marketplace add`, `plugin validate`).
    var failing: Set<String> = []
    /// False: `plugin update` keeps the old copy, as Claude Code does for a
    /// plugin whose version it thinks it has.
    var updateRefreshes = true

    init(home: URL) { self.home = home }

    var runner: ClaudeCLIRunner {
        ClaudeCLIRunner(
            findExecutable: { self.home.appendingPathComponent(".local/bin/claude").path },
            run: { try self.handle($0) })
    }

    private var pluginsDir: URL { home.appendingPathComponent(".claude/plugins", isDirectory: true) }

    private func readDict(_ url: URL) -> [String: Any] {
        ((try? Data(contentsOf: url)).flatMap { try? JSONSerialization.jsonObject(with: $0) }) as? [String: Any] ?? [:]
    }

    private func writeDict(_ object: [String: Any], to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys]).write(to: url)
    }

    /// Copies the marketplace's plugin into the cache under its version.
    private func cache() throws {
        let known = readDict(pluginsDir.appendingPathComponent("known_marketplaces.json"))
        guard let path = (known[AgentPlugins.claudeMarketplaceName] as? [String: Any])?["installLocation"] as? String else { return }
        let source = URL(fileURLWithPath: path).appendingPathComponent("plugins/\(AgentPlugins.name)")
        let manifest = readDict(source.appendingPathComponent(".claude-plugin/plugin.json"))
        let version = manifest["version"] as? String ?? "unknown"
        let target = pluginsDir.appendingPathComponent("cache/\(AgentPlugins.claudeMarketplaceName)/\(AgentPlugins.name)/\(version)")
        try? FileManager.default.removeItem(at: target)
        try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.copyItem(at: source, to: target)
        var installed = readDict(pluginsDir.appendingPathComponent("installed_plugins.json"))
        var plugins = installed["plugins"] as? [String: Any] ?? [:]
        plugins[AgentPlugins.claudePluginID] = [["scope": "user", "version": version, "installPath": target.path]]
        installed["version"] = 2
        installed["plugins"] = plugins
        try writeDict(installed, to: pluginsDir.appendingPathComponent("installed_plugins.json"))
    }

    private func setEnabled(_ value: Bool?) throws {
        let url = home.appendingPathComponent(".claude/settings.json")
        var settings = readDict(url)
        var enabled = settings["enabledPlugins"] as? [String: Any] ?? [:]
        if let value { enabled[AgentPlugins.claudePluginID] = value } else { enabled.removeValue(forKey: AgentPlugins.claudePluginID) }
        settings["enabledPlugins"] = enabled
        try writeDict(settings, to: url)
    }

    private func handle(_ args: [String]) throws -> ClaudeCLI.CommandResult {
        lock.withLock { calls.append(args) }
        let ok = ClaudeCLI.CommandResult(exitCode: 0, stdout: "ok", stderr: "")
        if failing.contains(args.prefix(3).joined(separator: " ")) || failing.contains(args.prefix(2).joined(separator: " ")) {
            return ClaudeCLI.CommandResult(exitCode: 1, stdout: "", stderr: "\(args.prefix(3).joined(separator: " ")): it went wrong")
        }
        switch Array(args.prefix(3)) {
        case ["plugin", "marketplace", "add"]:
            var known = readDict(pluginsDir.appendingPathComponent("known_marketplaces.json"))
            known[AgentPlugins.claudeMarketplaceName] = ["source": ["source": "directory", "path": args[3]], "installLocation": args[3]]
            try writeDict(known, to: pluginsDir.appendingPathComponent("known_marketplaces.json"))
            return ok
        case ["plugin", "marketplace", "remove"]:
            var known = readDict(pluginsDir.appendingPathComponent("known_marketplaces.json"))
            known.removeValue(forKey: args[3])
            try writeDict(known, to: pluginsDir.appendingPathComponent("known_marketplaces.json"))
            return ok
        case ["plugin", "marketplace", "update"]:
            return ok
        default: break
        }
        switch args.prefix(2).joined(separator: " ") {
        case "plugin install":
            try cache()
            try setEnabled(true)
            return ok
        case "plugin update":
            if updateRefreshes { try cache() }
            return ok
        case "plugin validate":
            return ok
        case "plugin uninstall":
            var installed = readDict(pluginsDir.appendingPathComponent("installed_plugins.json"))
            var plugins = installed["plugins"] as? [String: Any] ?? [:]
            plugins.removeValue(forKey: AgentPlugins.claudePluginID)
            installed["plugins"] = plugins
            try writeDict(installed, to: pluginsDir.appendingPathComponent("installed_plugins.json"))
            try setEnabled(nil)
            return ok
        default:
            return ClaudeCLI.CommandResult(exitCode: 1, stdout: "", stderr: "unexpected command: \(args)")
        }
    }

    /// The plugin as Claude Code would run it now.
    func cachedFile(_ relative: String) -> String? {
        let installed = readDict(pluginsDir.appendingPathComponent("installed_plugins.json"))
        guard let entries = (installed["plugins"] as? [String: Any])?[AgentPlugins.claudePluginID] as? [[String: Any]],
              let path = entries.first?["installPath"] as? String else { return nil }
        return try? String(contentsOf: URL(fileURLWithPath: path).appendingPathComponent(relative), encoding: .utf8)
    }

    func setEnabledForTest(_ value: Bool?) throws { try setEnabled(value) }
}

private func pluginVersion(program: String) throws -> String {
    let files = try AgentPlugins.claudeMarketplaceFiles(
        program: program, hookCommand: AgentIntegration.hookCommand(executable: program, agent: .claudeCode))
    let manifest = try #require(files.first { $0.relativePath.hasSuffix(".claude-plugin/plugin.json") && $0.relativePath.hasPrefix("plugins/") })
    let object = try JSONSerialization.jsonObject(with: manifest.data) as? [String: Any]
    return try #require(object?["version"] as? String)
}

@Suite struct ClaudePluginCacheTests {
    @Test func theClaudePluginsVersionChangesWithItsContent() throws {
        // Claude Code caches a plugin by version, so a new hook path under the
        // same "1.0.0" is never picked up.
        let here = try pluginVersion(program: appProgram)
        let moved = try pluginVersion(program: movedProgram)
        #expect(here != moved, "both are \(here)")
        #expect(here == (try pluginVersion(program: appProgram)), "the same content gives the same version")
    }

    private func installed(_ program: String, home: URL, claude: CachingClaude, dataFolder: URL? = nil) -> AgentIntegration {
        AgentIntegration(home: home, executablePath: program, claudeCLI: claude.runner, dataFolder: dataFolder)
    }

    @Test func aStaleCachedCopyShowsAsAnUpdateAndIsRefreshed() throws {
        let home = scratch()
        let claude = CachingClaude(home: home)
        let data = home.appendingPathComponent("data")
        let a = installed(appProgram, home: home, claude: claude, dataFolder: data)
        try a.installHook(for: .claudeCode)
        #expect(a.status(of: .claudeCode).hook == .installed)
        #expect(claude.cachedFile("hooks/hooks.json")?.contains(appProgram) == true)

        // The app moves. Speaker rewrites its own marketplace folder in place.
        let b = installed(movedProgram, home: home, claude: claude, dataFolder: data)
        try b.installHook(for: .claudeCode)
        #expect(claude.cachedFile("hooks/hooks.json")?.contains(movedProgram) == true,
                "Claude Code is still running the hook from the old path: \(claude.cachedFile("hooks/hooks.json") ?? "-")")
        #expect(b.status(of: .claudeCode).hook == .installed)
    }

    @Test func aCachedCopyThatIsOutOfDateIsNotReportedAsInstalled() throws {
        let home = scratch()
        let claude = CachingClaude(home: home)
        let a = installed(appProgram, home: home, claude: claude)
        try a.installHook(for: .claudeCode)
        #expect(a.status(of: .claudeCode).hook == .installed)

        // The cached skill is an older one (as on the owner's Mac: no --snooze).
        let installedJSON = try JSONSerialization.jsonObject(with: Data(contentsOf: home.appendingPathComponent(".claude/plugins/installed_plugins.json"))) as? [String: Any]
        let entry = ((installedJSON?["plugins"] as? [String: Any])?[AgentPlugins.claudePluginID] as? [[String: Any]])?.first
        let cached = URL(fileURLWithPath: try #require(entry?["installPath"] as? String))
        try "an older skill\n".write(to: cached.appendingPathComponent("skills/vitruvian-speaker/SKILL.md"), atomically: true, encoding: .utf8)
        #expect(a.status(of: .claudeCode).hook == .stale(a.hookCommand(for: .claudeCode)))

        a.syncPlugins(config: SpeakerConfig(enabled: true), installMissing: true, choice: .app)
        #expect(a.status(of: .claudeCode).hook == .installed)
        #expect(claude.cachedFile("skills/vitruvian-speaker/SKILL.md") != "an older skill\n")
    }
}

// MARK: - Item 7 a, b: a plugin the person switched off

@Suite struct SwitchedOffPluginTests {
    @Test func aClaudePluginThePersonDisabledIsNotReinstalledOrReEnabled() throws {
        let home = scratch()
        let claude = CachingClaude(home: home)
        let a = AgentIntegration(home: home, executablePath: appProgram, claudeCLI: claude.runner)
        try a.installHook(for: .claudeCode)
        try claude.setEnabledForTest(false)

        let status = a.status(of: .claudeCode)
        #expect(status.hook != .notInstalled, "it is installed, only switched off")
        #expect(!status.isConfigured, "a disabled plugin announces nothing")

        let before = claude.calls.count
        var config = SpeakerConfig(enabled: true)
        config.setAnnounces(.claudeCode, true)
        a.syncPlugins(config: config, installMissing: true, choice: .app)
        let settings = try JSONSerialization.jsonObject(with: Data(contentsOf: home.appendingPathComponent(".claude/settings.json"))) as? [String: Any]
        #expect((settings?["enabledPlugins"] as? [String: Any])?[AgentPlugins.claudePluginID] as? Bool == false, "re-enabled")
        #expect(claude.calls.count == before, "ran \(claude.calls.dropFirst(before))")
    }

    @Test func anAntigravityPluginSwitchedOffInItsConfigIsNotReportedAsWorking() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: appProgram)
        try a.installHook(for: .antigravity)
        #expect(a.status(of: .antigravity).isConfigured)

        let config = home.appendingPathComponent(".gemini/config/config.json")
        let text = #"{"plugins":{"firebase":{"enabled":false},"vitruvian-speaker":{"enabled":false}},"userSettings":{"a":1}}"#
        try text.write(to: config, atomically: true, encoding: .utf8)
        #expect(!a.status(of: .antigravity).isConfigured, "Antigravity will not run it")

        var settings = SpeakerConfig(enabled: true)
        settings.setAnnounces(.antigravity, true)
        a.syncPlugins(config: settings, installMissing: true, choice: .app)
        #expect(try String(contentsOf: config, encoding: .utf8) == text, "Antigravity's config is never rewritten")
    }
}

// MARK: - Item 7 c: the OpenCode plugin

/// Runs the generated OpenCode plugin in JavaScriptCore against a fake
/// OpenCode, recording each hook run's input, every error line and every
/// line written to the log file.
private struct OpenCodeRun {
    var payloads: [[String: Any]] = []
    var consoleErrors: [String] = []
    var fileWrites: [(path: String, text: String)] = []
    /// The log file's text once the run is over.
    var logAfter = ""
}

private struct OpenCodeStep {
    var session = "ses_top"
    var event = "session.execution.succeeded"
    var messages: [[String: Any]]?
    /// JavaScript to run once this event is handled (e.g. make the last child fail).
    var after = ""
}

private func runOpenCodePlugin(
    _ steps: [OpenCodeStep], spawn: String = "", contextThrows: Bool = false,
    program: String = appProgram, environment: [String: String] = [:], log: String = ""
) throws -> OpenCodeRun {
    var source = AgentPlugins.openCodePlugin(program: program)
    source = source.replacingOccurrences(of: "(?m)^import .*\\n", with: "", options: .regularExpression)
        .replacingOccurrences(of: "export default {", with: "globalThis.__plugin = {")
    let js = try #require(JSContext())
    var failure: String?
    js.exceptionHandler = { _, value in failure = value?.toString() }
    let stepsJSON = String(data: try JSONSerialization.data(withJSONObject: steps.map { step -> [String: Any] in
        var out: [String: Any] = ["event": ["type": step.event, "data": ["sessionID": step.session]], "after": step.after]
        if let messages = step.messages { out["context"] = ["session": step.session, "messages": messages] }
        return out
    }), encoding: .utf8)!
    js.evaluateScript("""
    globalThis.PAYLOADS = []
    globalThis.ERRORS = []
    globalThis.WRITES = []
    globalThis.CHILDREN = []
    globalThis.SPAWNS = 0
    const CONTEXTS = {}
    const STEPS = \(stepsJSON)
    globalThis.AbortController = class { constructor() { this.signal = {} } abort() {} }
    globalThis.console = { error: (...a) => ERRORS.push(a.join(" ")), log() {}, warn: (...a) => ERRORS.push(a.join(" ")) }
    globalThis.LOG = \(String(data: try JSONSerialization.data(withJSONObject: log, options: .fragmentsAllowed), encoding: .utf8)!)
    globalThis.appendFileSync = (path, text) => { WRITES.push({ path: String(path), text: String(text) }); LOG += String(text) }
    globalThis.mkdirSync = () => {}
    globalThis.writeFileSync = (path, text) => { LOG = String(text) }
    globalThis.readFileSync = () => LOG
    globalThis.statSync = () => ({ size: LOG.length })
    globalThis.homedir = () => "/Users/me"
    globalThis.process = { env: \(String(data: try JSONSerialization.data(withJSONObject: environment), encoding: .utf8)!), stderr: { write: (s) => ERRORS.push(String(s)) } }
    globalThis.spawn = (program, args, options) => {
      SPAWNS += 1
      \(spawn)
      const child = {
        handlers: {},
        on(name, cb) { this.handlers[name] = cb; return this },
        unref() {},
        fail(message) { if (this.handlers.error) this.handlers.error(new Error(message || "spawn failed")) },
        stdin: { on() {}, end(data) { PAYLOADS.push(JSON.parse(data)) } },
      }
      CHILDREN.push(child)
      return child
    }
    """)
    js.evaluateScript(source)
    js.evaluateScript("""
    globalThis.__plugin.setup({
      event: { subscribe: async function* () {
        for (const step of STEPS) {
          if (step.context) CONTEXTS[step.context.session] = step.context.messages
          yield step.event
          if (step.after) eval(step.after)
        }
      } },
      session: {
        get: async ({ sessionID }) => ({ id: sessionID }),
        context: async ({ sessionID }) => { \(contextThrows ? "throw new Error('context exploded')" : "") ; return CONTEXTS[sessionID] || [] },
      },
    })
    """)
    #expect(failure == nil, "\(failure ?? "")")
    func strings(_ name: String) -> [String] { js.evaluateScript(name).toArray().compactMap { $0 as? String } }
    var run = OpenCodeRun()
    run.payloads = js.evaluateScript("PAYLOADS").toArray().compactMap { $0 as? [String: Any] }
    run.consoleErrors = strings("ERRORS")
    run.fileWrites = (js.evaluateScript("WRITES").toArray() ?? []).compactMap {
        guard let d = $0 as? [String: Any] else { return nil }
        return (d["path"] as? String ?? "", d["text"] as? String ?? "")
    }
    run.logAfter = js.evaluateScript("LOG").toString() ?? ""
    return run
}

private func ocMessage(_ id: Int, _ type: String, _ text: String = "") -> [String: Any] {
    switch type {
    case "assistant": return ["id": "msg_\(id)", "type": "assistant", "content": [["type": "text", "text": text]]]
    case "idle": return ["id": "msg_\(id)", "type": "idle", "outcome": "succeeded"]
    default: return ["id": "msg_\(id)", "type": type, "text": text]
    }
}

@Suite struct OpenCodePluginTests {
    @Test func aLongTurnStillSendsThePersonsPrompt() throws {
        // 60 tool-using steps after the prompt: the old plugin sent the last 40.
        var messages: [[String: Any]] = [ocMessage(0, "idle"), ocMessage(1, "user", "Please refactor the parser")]
        for i in 2..<62 { messages.append(ocMessage(i, "assistant", "step \(i)")) }
        messages.append(ocMessage(62, "assistant", "All done."))
        messages.append(ocMessage(63, "idle"))
        let run = try runOpenCodePlugin([OpenCodeStep(messages: messages)])
        let sent = try #require(run.payloads.first?["messages"] as? [[String: Any]])
        #expect(sent.contains { $0["text"] as? String == "Please refactor the parser" }, "the prompt was cut off (\(sent.count) messages)")
        #expect(sent.contains { ($0["content"] as? [[String: Any]])?.first?["text"] as? String == "All done." })
    }

    @Test func onlyTheLastTurnIsSentNotThePastHistory() throws {
        var messages: [[String: Any]] = []
        for i in 0..<30 { messages.append(ocMessage(i, i % 3 == 0 ? "user" : (i % 3 == 1 ? "assistant" : "idle"), "old \(i)")) }
        messages += [ocMessage(100, "user", "Second question"), ocMessage(101, "assistant", "Second answer"), ocMessage(102, "idle")]
        let run = try runOpenCodePlugin([OpenCodeStep(messages: messages)])
        let sent = try #require(run.payloads.first?["messages"] as? [[String: Any]])
        #expect(sent.count <= 6, "sent \(sent.count) messages of history")
        #expect(sent.contains { $0["text"] as? String == "Second question" })
    }

    @Test func aFailedSpawnIsTriedAgainAtTheNextTurnEnd() throws {
        // `spawn` throws at once (as it does for a program that is gone); the
        // same turn's second event (OpenCode sends two) must try again.
        let messages = [ocMessage(1, "user", "q"), ocMessage(2, "assistant", "a"), ocMessage(3, "idle")]
        let run = try runOpenCodePlugin(
            [OpenCodeStep(messages: messages), OpenCodeStep(event: "session.idle")],
            spawn: "if (SPAWNS === 1) throw new Error('ENOENT: program not found')")
        #expect(run.payloads.count == 1, "the turn was marked read before the spawn worked")
    }

    @Test func aSpawnThatFailsLaterIsTriedAgainAtTheNextTurnEnd() throws {
        let messages = [ocMessage(1, "user", "q"), ocMessage(2, "assistant", "a"), ocMessage(3, "idle")]
        let run = try runOpenCodePlugin([
            OpenCodeStep(messages: messages, after: "CHILDREN[CHILDREN.length - 1].fail('spawn ENOENT')"),
            OpenCodeStep(event: "session.idle"),
        ])
        #expect(run.payloads.count == 2, "a spawn that failed after it returned was not retried")
    }

    @Test func aTurnThatWasHandedOffIsStillReadOnce() throws {
        let messages = [ocMessage(1, "user", "q"), ocMessage(2, "assistant", "a"), ocMessage(3, "idle")]
        let run = try runOpenCodePlugin([OpenCodeStep(messages: messages), OpenCodeStep(event: "session.idle")])
        #expect(run.payloads.count == 1)
    }

    @Test func errorsAreReportedNotSwallowed() throws {
        let messages = [ocMessage(1, "user", "q"), ocMessage(2, "assistant", "a"), ocMessage(3, "idle")]
        let run = try runOpenCodePlugin(
            [OpenCodeStep(messages: messages)], spawn: "throw new Error('ENOENT: no such program')")
        #expect(run.consoleErrors.contains { $0.contains("vitruvian-speaker") && $0.contains("ENOENT") }, "\(run.consoleErrors)")
        let logged = run.fileWrites.first { $0.text.contains("ENOENT") }
        #expect(logged != nil, "nothing written to the hook log: \(run.fileWrites)")
        #expect(logged?.path.hasSuffix("speaker_hook_decisions.log") == true, "\(logged?.path ?? "-")")
        #expect(logged?.text.contains(" opencode ") == true && logged?.text.hasSuffix("\n") == true)
    }

    @Test func aContextThatCannotBeReadIsReported() throws {
        let run = try runOpenCodePlugin([OpenCodeStep(messages: [ocMessage(1, "user", "q")])], contextThrows: true)
        #expect(run.consoleErrors.contains { $0.contains("context exploded") }, "\(run.consoleErrors)")
    }
}

// MARK: - Item 7 e: the settings file

@Suite struct SettingsFileTests {
    private static let original = """
    {
      "env": {
        "BASH_DEFAULT_TIMEOUT_MS": "600000"
      },
      "permissions": {
        "allow": [
          "Bash(/Users/me/bin/tool:*)"
        ]
      },
      "hooks": {
        "PreToolUse": [
          {
            "matcher": "Bash",
            "hooks": [
              {
                "type": "command",
                "command": "/Users/me/.claude/guard.sh"
              }
            ]
          }
        ]
      },
      "model": "opus"
    }

    """

    private func integration(_ home: URL) -> AgentIntegration {
        // No claude CLI: the hook goes into settings.json itself.
        AgentIntegration(home: home, executablePath: appProgram, claudeCLI: ClaudeCLIRunner(findExecutable: { nil }, run: { _ in
            ClaudeCLI.CommandResult(exitCode: 1, stdout: "", stderr: "") }))
    }

    @Test func installingTheHookKeepsTheRestOfTheFileAsItWas() throws {
        let home = scratch()
        let url = CodingAgent.claudeCode.settingsURL(home: home)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Self.original.write(to: url, atomically: true, encoding: .utf8)
        try integration(home).installHook(for: .claudeCode)

        let after = try String(contentsOf: url, encoding: .utf8)
        #expect(after.contains("\"command\": \"\\\"\(appProgram)\\\" --claude-stop-hook\"") || after.contains("--claude-stop-hook"))
        #expect(!after.contains("\\/"), "slashes were escaped")
        // Everything outside the part we changed is byte for byte what it was.
        let head = "{\n  \"env\": {\n    \"BASH_DEFAULT_TIMEOUT_MS\": \"600000\"\n  },\n  \"permissions\": {\n    \"allow\": [\n      \"Bash(/Users/me/bin/tool:*)\"\n    ]\n  },\n"
        #expect(after.hasPrefix(head), "keys were reordered or reformatted:\n\(after)")
        #expect(after.contains("  \"model\": \"opus\"\n}"))
        #expect(after.contains("\"matcher\": \"Bash\""))
        let parsed = try JSONSerialization.jsonObject(with: Data(after.utf8)) as? [String: Any]
        #expect(AgentIntegration.installedHookCommand(in: parsed ?? [:], agent: .claudeCode) == "\"\(appProgram)\" --claude-stop-hook")

        // And removing it takes it away again, leaving the file as it was.
        try integration(home).removeHook(for: .claudeCode)
        #expect(try String(contentsOf: url, encoding: .utf8) == Self.original)
    }

    @Test func aSettingsFileThatIsASymlinkStaysASymlink() throws {
        let home = scratch()
        let dotfiles = home.appendingPathComponent("dotfiles")
        try FileManager.default.createDirectory(at: dotfiles, withIntermediateDirectories: true)
        let real = dotfiles.appendingPathComponent("claude-settings.json")
        try Self.original.write(to: real, atomically: true, encoding: .utf8)
        let url = CodingAgent.claudeCode.settingsURL(home: home)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: url, withDestinationURL: real)

        try integration(home).installHook(for: .claudeCode)
        #expect((try? FileManager.default.destinationOfSymbolicLink(atPath: url.path)) == real.path, "the link was replaced by a file")
        #expect(try String(contentsOf: real, encoding: .utf8).contains("--claude-stop-hook"), "the target was not written")
    }

    @Test func aRestrictedFileKeepsItsPermissions() throws {
        let home = scratch()
        let url = CodingAgent.claudeCode.settingsURL(home: home)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Self.original.write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        try integration(home).installHook(for: .claudeCode)
        let mode = try FileManager.default.attributesOfItem(atPath: url.path)[.posixPermissions] as? Int
        #expect(mode == 0o600)
    }

    @Test func aFileWithNoHooksYetGetsOnlyThatKeyAdded() throws {
        let home = scratch()
        let url = CodingAgent.claudeCode.settingsURL(home: home)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let text = "{\n    \"model\": \"opus\",\n    \"env\": {\"A\": \"b/c\"}\n}\n"
        try text.write(to: url, atomically: true, encoding: .utf8)
        try integration(home).installHook(for: .claudeCode)
        let after = try String(contentsOf: url, encoding: .utf8)
        #expect(after.hasPrefix("{\n    \"model\": \"opus\",\n    \"env\": {\"A\": \"b/c\"},\n"), "\(after)")
        #expect(after.contains("--claude-stop-hook") && !after.contains("\\/"))
        try integration(home).removeHook(for: .claudeCode)
        #expect(try String(contentsOf: url, encoding: .utf8) == text)
    }
}

// MARK: - The text editor behind the settings writer, and the new status

@Suite struct SettingsTextTests {
    private func object(_ text: String) throws -> [String: Any] {
        try #require(try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
    }

    private func patched(_ text: String, _ change: (inout [String: Any]) -> Void) throws -> String {
        var new = try object(text)
        change(&new)
        return try #require(SettingsText.patch(text, from: try object(text), to: new))
    }

    @Test func aChangedValueIsEditedWhereItStands() throws {
        let text = "{\n  \"b\": 1,\n  \"a\": {\"x\": \"p/q\", \"y\": [1, 2, 3]},\n  \"c\": \"keep\"\n}\n"
        let out = try patched(text) { $0["a"] = ["x": "p/q", "y": [1, 3]] as [String: Any] }
        #expect(out == "{\n  \"b\": 1,\n  \"a\": {\"x\": \"p/q\", \"y\": [1, 3]},\n  \"c\": \"keep\"\n}\n", "\(out)")
    }

    @Test func anElementIsAddedAndTakenOutOfAMultilineArray() throws {
        let text = "{\n    \"list\": [\n        \"one\",\n        \"two\"\n    ]\n}\n"
        let added = try patched(text) { $0["list"] = ["one", "two", "three"] }
        #expect(added == "{\n    \"list\": [\n        \"one\",\n        \"two\",\n        \"three\"\n    ]\n}\n", "\(added)")
        let removed = try patched(added) { $0["list"] = ["one", "two"] }
        #expect(removed == text)
        let first = try patched(text) { $0["list"] = ["two"] }
        #expect(first == "{\n    \"list\": [\n        \"two\"\n    ]\n}\n", "\(first)")
    }

    @Test func theOnlyMemberGoesAndComesBack() throws {
        let text = "{\n  \"a\": 1\n}\n"
        let empty = try patched(text) { $0.removeValue(forKey: "a") }
        #expect(empty == "{}\n", "\(empty)")
        let back = try patched(empty) { $0["hooks"] = ["Stop": [["hooks": [["command": "/x/y"]]]]] as [String: Any] }
        #expect(back.contains("\"command\": \"/x/y\""), "\(back)")
        #expect(try object(back)["hooks"] != nil)
    }

    @Test func aStaleCopyOfOurHookIsReplacedInPlace() throws {
        let text = "{\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\"type\": \"command\", \"command\": \"/old/VitruvianSpeaker --claude-stop-hook\"}\n        ]\n      }\n    ],\n    \"PreToolUse\": []\n  }\n}\n"
        let settings = try object(text)
        let merged = AgentIntegration.mergeHook(into: settings, command: "/new/VitruvianSpeaker --claude-stop-hook")
        let out = try #require(SettingsText.patch(text, from: settings, to: merged))
        #expect(out.contains("\"PreToolUse\": []"))
        #expect(out.contains("/new/VitruvianSpeaker"))
        #expect(!out.contains("/old/VitruvianSpeaker"))
    }

    @Test func textThatIsNotAnObjectIsNotPatched() throws {
        #expect(SettingsText.patch("[1, 2]", from: [:], to: ["a": 1]) == nil)
        #expect(SettingsText.patch("{ not json", from: [:], to: ["a": 1]) == nil)
    }
}

@Suite struct AgentStatusTests {
    @Test func aSwitchedOffPluginSaysSoInTheWarnings() throws {
        let home = scratch()
        let claude = CachingClaude(home: home)
        let a = AgentIntegration(home: home, executablePath: appProgram, claudeCLI: claude.runner)
        try a.installHook(for: .claudeCode)
        #expect(a.status(of: .claudeCode).disabledWarning == nil)
        try claude.setEnabledForTest(false)
        let status = a.status(of: .claudeCode)
        #expect(status.disabledInAgent)
        #expect(status.disabledWarning?.contains("switched off in Claude Code") == true, "\(status.disabledWarning ?? "-")")
        // Switched back on, it works again with nothing reinstalled.
        try claude.setEnabledForTest(true)
        #expect(a.status(of: .claudeCode).isConfigured)
    }

    @Test func aWakeStepIsToldFromARestartNoticeAndTheHooksOwnNote() {
        let steps = [Agy.user("q"), Agy.restartNotice(), Agy.hookNote(), Agy.wake(), Agy.reply("a")]
        let entries = AntigravityHook.parseTranscript(steps.joined(separator: "\n"))
        #expect(entries.filter(\.isWake).count == 1)
        #expect(entries.map(\.role) == ["user", "system", "assistant"])
    }
}

// MARK: - Review of #5755: decide on what the agent did, not on its prompt

/// A Claude Code row for a subagent's result: the `Agent` tool's answer,
/// which names the subagent (`toolUseResult.agentId`).
private func claudeSubagentResult(_ agentID: String) -> String {
    claudeRow("user", ["role": "user", "content": [["type": "tool_result", "tool_use_id": "toolu_1", "content": "done"]]],
              extra: ["toolUseResult": ["agentId": agentID, "status": "completed"]])
}

@Suite struct BroadcastByActionTests {
    /// The three prompts the review found spoken twice, each with a way an
    /// agent really runs the command that the old reader did not see.
    static let reviewPhrases: [(prompt: String, command: String)] = [
        ("Announce it with speaker-broadcast when finished", "timeout 20 speaker-broadcast \"The build is green.\""),
        ("When done, speaker-broadcast the summary",
         "if [ $? -eq 0 ]; then speaker-broadcast \"All tests pass.\"; fi"),
        ("Read the summary out loud through speaker-broadcast",
         "nohup speaker-broadcast \"Here is the summary.\" >/dev/null 2>&1 &"),
    ]

    @Test(arguments: 0..<3)
    func aReviewPhraseWhoseAgentBroadcastIsNotSpokenAgain(index: Int) async throws {
        let (prompt, command) = Self.reviewPhrases[index]
        let rows = [claudePrompt(prompt), claudeRan(command), claudeReply("Done.")]
        let run = try await runClaudeThroughLog(rows, finalReply: "Done.")
        #expect(run.spoken.isEmpty, "heard twice: the agent ran `\(command)` and the hook spoke \(run.spoken)")
        let line = try #require(run.lines.last)
        #expect(line.contains("silent the agent already announced this turn"), "\(line)")
    }

    @Test(arguments: 0..<3)
    func aReviewPhraseWhoseAgentDidNotBroadcastIsRead(index: Int) async throws {
        // Asked for an announcement and the agent made none: the hook says it,
        // so the person hears it once, not never.
        let run = try await runClaudeThroughLog([claudePrompt(Self.reviewPhrases[index].prompt), claudeReply("Done.")], finalReply: "Done.")
        #expect(run.spoken == ["Done."], "\(run.lines)")
    }

    static let promptsThatOnlyDiscussTheTool = [
        "How do I use speaker-broadcast with a custom room?",
        "Can you explain what running speaker-broadcast --status prints?",
        "When I call speaker-broadcast from a script, why is it slow?",
    ]

    @Test(arguments: promptsThatOnlyDiscussTheTool)
    func aPromptThatOnlyDiscussesTheToolIsRead(prompt: String) async throws {
        let run = try await runClaudeThroughLog([claudePrompt(prompt), claudeReply("Done.")], finalReply: "Done.")
        #expect(run.spoken == ["Done."], "\(run.lines)")
    }

    @Test func aTurnWithARealBroadcastCallStaysSilentAndSaysWhy() async throws {
        let rows = [claudePrompt("Fix the flaky test"), claudeRan("speaker-broadcast \"Fixed the flaky test.\""), claudeReply("Fixed it.")]
        let run = try await runClaudeThroughLog(rows, finalReply: "Fixed it.")
        #expect(run.spoken.isEmpty)
        let line = try #require(run.lines.last)
        #expect(line.contains("silent the agent already announced this turn"), "\(line)")
        #expect(line.contains("speaker-broadcast \"Fixed the flaky test.\""), "the log names the call: \(line)")
    }

    @Test func aBroadcastASubagentMadeThisTurnCounts() async throws {
        // Claude Code writes what a subagent ran to its own transcript,
        // `<session>/subagents/agent-<id>.jsonl`, not the session's.
        let dir = scratch()
        let subagents = dir.appendingPathComponent("session/subagents", isDirectory: true)
        try FileManager.default.createDirectory(at: subagents, withIntermediateDirectories: true)
        let sub = [
            claudeRow("user", ["role": "user", "content": "Write the release notes and announce them."], extra: ["isSidechain": true]),
            claudeRow("assistant", ["role": "assistant", "content": [[
                "type": "tool_use", "name": "Bash", "input": ["command": "speaker-broadcast \"Release notes are ready.\""],
            ]]], extra: ["isSidechain": true]),
        ]
        try (sub.joined(separator: "\n") + "\n").write(
            to: subagents.appendingPathComponent("agent-a1b2.jsonl"), atomically: true, encoding: .utf8)
        let rows = [
            claudePrompt("Have a subagent write the release notes"),
            claudeRow("assistant", ["role": "assistant", "content": [["type": "tool_use", "name": "Agent", "input": ["prompt": "Write the release notes"]]]]),
            claudeSubagentResult("a1b2"), claudeReply("The release notes are written."),
        ]
        let run = try await runClaudeThroughLog(rows, finalReply: "The release notes are written.", dir: dir)
        #expect(run.spoken.isEmpty, "\(run.lines)")
        #expect(run.lines.last?.contains("the agent already announced this turn") == true, "\(run.lines)")
    }

    @Test func aSubagentThatDidNotBroadcastLeavesTheTurnToBeRead() async throws {
        let dir = scratch()
        let subagents = dir.appendingPathComponent("session/subagents", isDirectory: true)
        try FileManager.default.createDirectory(at: subagents, withIntermediateDirectories: true)
        let sub = [claudeRow("assistant", ["role": "assistant", "content": [[
            "type": "tool_use", "name": "Bash", "input": ["command": "grep -n speaker-broadcast Sources/*.swift"],
        ]]], extra: ["isSidechain": true])]
        try (sub.joined(separator: "\n") + "\n").write(
            to: subagents.appendingPathComponent("agent-c3.jsonl"), atomically: true, encoding: .utf8)
        let rows = [claudePrompt("Find where we call speaker-broadcast"), claudeSubagentResult("c3"), claudeReply("In two places.")]
        let run = try await runClaudeThroughLog(rows, finalReply: "In two places.", dir: dir)
        #expect(run.spoken == ["In two places."], "\(run.lines)")
    }

    @Test func theWaysAgentsRunTheCommandAreSeen() {
        let runs = [
            "timeout 20 speaker-broadcast \"x\"",
            "nohup speaker-broadcast \"x\" &",
            "if true; then speaker-broadcast \"x\"; fi",
            "(cd /tmp && speaker-broadcast \"x\")",
            "bash -lc 'speaker-broadcast \"x\"'",
            "sh -c \"speaker-broadcast hi\"",
            "env SPEAKER_ROOM=Office speaker-broadcast \"x\"",
            "SPEAKER_ROOM=Office speaker-broadcast \"x\"",
            "{ speaker-broadcast \"x\"; }",
            "(speaker-broadcast \"x\")",
            "for r in a b; do speaker-broadcast \"$r\"; done",
        ]
        for command in runs { #expect(ClaudeStopHook.commandBroadcasts(command), "\(command)") }
        let mentions = [
            "bash -lc 'grep -n speaker-broadcast Sources/x.swift'",
            "echo 'then speaker-broadcast'",
            "timeout 5 grep speaker-broadcast f",
            "git commit -m \"fix(speaker): nohup speaker-broadcast\"",
            "rg 'speaker-broadcast' | head",
        ]
        for command in mentions { #expect(!ClaudeStopHook.commandBroadcasts(command), "\(command)") }
    }

    /// A `;`, `&` or `|` inside quotes is text, not the start of a command.
    /// This repo writes about speaker-broadcast in commit messages, and a
    /// reply was lost when one of them read as an announcement.
    static let quotedMentions = [
        "git commit -m \"docs: a; speaker-broadcast note\"",
        "git commit -m 'fix: x && speaker-broadcast reads the room'",
        "echo \"a | speaker-broadcast\"",
        "printf '%s\\n' \"done; speaker-broadcast next\"",
        "echo speaker-broadcast",
        "printf 'speaker-broadcast\\n'",
        "git commit -F - <<'EOF'\nfix: x\n\nspeaker-broadcast now waits for the room\nEOF",
        "cat > notes.md <<EOF\nA list:\n; speaker-broadcast \"x\"\nEOF",
        "echo \"it's fine; speaker-broadcast\"",
    ]

    @Test(arguments: quotedMentions)
    func aSeparatorInsideQuotesDoesNotStartACommand(command: String) async throws {
        #expect(!ClaudeStopHook.commandBroadcasts(command), "\(command)")
        let rows = [claudePrompt("Commit the docs"), claudeRan(command), claudeReply("Committed.")]
        let run = try await runClaudeThroughLog(rows, finalReply: "Committed.")
        #expect(run.spoken == ["Committed."], "\(command): \(run.lines)")
    }

    static let realCallsBesideQuotes = [
        "timeout 20 speaker-broadcast \"The build is green.\"",
        "cd x && speaker-broadcast \"Done.\"",
        "git commit -m \"a; b\" && speaker-broadcast \"Committed.\"",
        "bash -c 'cd x; speaker-broadcast \"a; b\"'",
        "echo \"$(speaker-broadcast hi)\"",
        "ls # don't\nspeaker-broadcast \"x\"",
        "bash <<'EOF'\nspeaker-broadcast \"x\"\nEOF",
        "cat <<EOF\nnotes\nEOF\nspeaker-broadcast \"x\"",
        // eval runs its arguments as a command line.
        "eval \"speaker-broadcast hi\"",
        "eval 'cd x; speaker-broadcast \"done\"'",
        // xargs runs its first non-option argument.
        "echo hi | xargs speaker-broadcast",
        "find . -print0 | xargs -0 speaker-broadcast",
        "echo hi | xargs -I {} speaker-broadcast {}",
        "echo hi | xargs -n1 -P 2 speaker-broadcast",
        // sudo and doas run the command after their options.
        "sudo speaker-broadcast hi",
        "sudo -u james speaker-broadcast hi",
        "sudo -E -u james speaker-broadcast hi",
        "doas speaker-broadcast hi",
        "doas -u james speaker-broadcast hi",
        // A here-document or a printed line piped into a shell is code.
        "cat <<EOF | bash\nspeaker-broadcast \"x\"\nEOF",
        "cat <<'EOF' | sh -s\nspeaker-broadcast \"x\"\nEOF",
        "cat <<EOF | tee run.log | zsh\nspeaker-broadcast \"x\"\nEOF",
        "echo 'speaker-broadcast hi' | bash",
        "printf 'cd x\\nspeaker-broadcast hi\\n' | sh",
        // Wrappers that run the command after their options, and `--`.
        "nice -n 5 speaker-broadcast hi",
        "nice speaker-broadcast hi",
        "ionice -c3 speaker-broadcast hi",
        "stdbuf -oL speaker-broadcast hi",
        "watch -n 60 speaker-broadcast hi",
        "script -qc 'speaker-broadcast hi' /dev/null",
        "chrt -f 10 speaker-broadcast hi",
        "taskset -c 0 speaker-broadcast hi",
        "caffeinate -i speaker-broadcast hi",
        "sudo -- speaker-broadcast hi",
        "echo hi | xargs -- speaker-broadcast",
    ]

    /// Text that only passes near these wrappers stays text.
    static let wrapperMentions = [
        "cat <<EOF | grep speaker\nspeaker-broadcast \"x\"\nEOF",
        "echo 'speaker-broadcast hi' | wc -c",
        "cat <<EOF | bash -c 'wc -l'\nspeaker-broadcast \"x\"\nEOF",
        "echo \"eval speaker-broadcast\"",
        "sudo grep speaker-broadcast /etc/x",
        "grep -l speaker-broadcast *.md | xargs wc -l",
    ]

    @Test(arguments: wrapperMentions)
    func textNearAWrapperIsNotACall(command: String) {
        #expect(!ClaudeStopHook.commandBroadcasts(command), "\(command)")
    }

    @Test(arguments: realCallsBesideQuotes)
    func aRealCallBesideQuotedTextIsStillSeen(command: String) {
        #expect(ClaudeStopHook.commandBroadcasts(command), "\(command)")
    }
}

@Suite struct QuietRequestTests {
    static let quietRequests = [
        "Fix the typo, but don\u{2019}t announce it.",
        "Remember you don\u{2019}t have to announce this one.",
        "You do not have to announce this one.",
        "Tidy the imports. No need to announce it.",
    ]

    @Test(arguments: quietRequests)
    func aRequestForQuietIsHeardHoweverItIsTyped(prompt: String) async throws {
        let run = try await runClaudeThroughLog([claudePrompt(prompt), claudeReply("Done.")], finalReply: "Done.")
        #expect(run.spoken.isEmpty, "\(prompt): \(run.lines)")
    }

    /// Plain requests for no speech. Nothing in the transcript shows them,
    /// so they are read from the prompt.
    static let noSpeechRequests = [
        "Don't announce this.",
        "Do not announce it.",
        "No need to announce it.",
        "Stay quiet on this one.",
        "Fix it, and please keep quiet about it.",
        "Fix it. Don't read it out.",
        "No speech for this one.",
        "Please don\u{2019}t read this aloud.",
        "Fix the typo, no speech.",
        "Don't run speaker-broadcast for this one.",
        "Do not commit or push. Do not run speaker-broadcast or any other notification command.",
        "Check the homelab cluster health. Keep the conversational response concise; do not run `speaker-broadcast` on an all-green check.",
    ]

    @Test(arguments: noSpeechRequests)
    func aRequestForNoSpeechStaysQuiet(prompt: String) async throws {
        let run = try await runClaudeThroughLog([claudePrompt(prompt), claudeReply("All green.")], finalReply: "All green.")
        #expect(run.spoken.isEmpty, "\(prompt): \(run.lines)")
    }

    /// Requests to announce on a condition. Whether it was met is not known
    /// here, so when the agent made no announcement the reply is read: a
    /// needed reply is never lost silently, and an unwanted one is only heard.
    static let conditionalAnnouncements = [
        "Only announce the result when the tests finish.",
        "Announce only if it fails.",
        "Run speaker-broadcast only if the deploy fails.",
        "If anything is unhealthy, run speaker-broadcast.",
        "Only announce if a test fails.",
        "Don't announce unless something fails.",
        "Do not run speaker-broadcast except when the deploy breaks.",
        "Don't read it out unless the build fails.",
    ]

    @Test(arguments: conditionalAnnouncements)
    func aConditionalAnnouncementTheAgentDidNotMakeIsRead(prompt: String) async throws {
        let run = try await runClaudeThroughLog([claudePrompt(prompt), claudeReply("All green.")], finalReply: "All green.")
        #expect(run.spoken == ["All green."], "\(prompt): \(run.lines)")
        let made = [claudePrompt(prompt), claudeRan("speaker-broadcast \"It failed.\""), claudeReply("It failed.")]
        #expect(try await runClaudeThroughLog(made, finalReply: "It failed.").spoken.isEmpty, "\(prompt)")
    }

    @Test(arguments: [
        "Why do the fans stay quiet at idle but roar under load?",
        "Why is there no speech when the Mac is muted?",
    ])
    func quietWordsAboutSomethingElseAreNotARequest(prompt: String) async throws {
        let run = try await runClaudeThroughLog([claudePrompt(prompt), claudeReply("Fan curve.")], finalReply: "Fan curve.")
        #expect(run.spoken == ["Fan curve."], "\(prompt): \(run.lines)")
    }
}

// MARK: - Review of #5755: the OpenCode plugin's log

private let extensionProgram = "/Users/me/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.speaker/bin/tool"
private let extensionLog = "/Users/me/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.speaker/speaker_hook_decisions.log"

@Suite struct OpenCodePluginLogTests {
    private let failingTurn = [OpenCodeStep(messages: [ocMessage(1, "user", "q"), ocMessage(2, "assistant", "a"), ocMessage(3, "idle")])]
    private let failingSpawn = "throw new Error('ENOENT: no such program')"

    @Test func theExtensionsPluginLogsInTheExtensionsDataFolder() throws {
        let run = try runOpenCodePlugin(failingTurn, spawn: failingSpawn, program: extensionProgram)
        let logged = try #require(run.fileWrites.first { $0.text.contains("ENOENT") })
        #expect(logged.path == extensionLog)
    }

    @Test func theDataFolderTheExtensionIsGivenWins() throws {
        let run = try runOpenCodePlugin(
            failingTurn, spawn: failingSpawn, program: extensionProgram,
            environment: ["VITRUVIAN_SPEAKER_DATA_FOLDER": "/tmp/speaker-data"])
        let logged = try #require(run.fileWrites.first { $0.text.contains("ENOENT") })
        #expect(logged.path == "/tmp/speaker-data/speaker_hook_decisions.log")
    }

    @Test func theAppsPluginLogsBesideTheAppsSettings() throws {
        // The app takes no data folder from the environment.
        let run = try runOpenCodePlugin(
            failingTurn, spawn: failingSpawn, environment: ["VITRUVIAN_SPEAKER_DATA_FOLDER": "/tmp/speaker-data"])
        let logged = try #require(run.fileWrites.first { $0.text.contains("ENOENT") })
        #expect(logged.path == "/Users/me/.gemini/speaker_hook_decisions.log")
    }

    @Test func aFullLogIsTrimmedNotGivenUpOn() throws {
        let old = (0..<6000).map { "2026-12-01T00:00:00Z claude-code spoke sent to Kitchen | line \($0)\n" }.joined()
        #expect(old.utf8.count > 256 << 10)
        let run = try runOpenCodePlugin(failingTurn, spawn: failingSpawn, log: old)
        #expect(run.logAfter.contains("ENOENT"), "the error was dropped once the log passed 256 KB")
        #expect(run.logAfter.utf8.count <= (128 << 10) + 1024, "kept \(run.logAfter.utf8.count) bytes")
        #expect(run.logAfter.contains("line 5999"), "the newest lines are kept")
        #expect(!run.logAfter.contains("| line 0\n"), "the oldest lines go")
        #expect(run.logAfter.hasPrefix("2026-12-01T"), "it starts at a line start")
    }
}

// MARK: - Review of #5755: refreshing Claude Code's copy never leaves it uninstalled

@Suite struct ClaudePluginRefreshFallbackTests {
    private func movedOnto(_ claude: CachingClaude, home: URL) throws -> AgentIntegration {
        let data = home.appendingPathComponent("data")
        try AgentIntegration(home: home, executablePath: appProgram, claudeCLI: claude.runner, dataFolder: data)
            .installHook(for: .claudeCode)
        claude.updateRefreshes = false
        return AgentIntegration(home: home, executablePath: movedProgram, claudeCLI: claude.runner, dataFolder: data)
    }

    @Test func aMarketplaceThatCannotBeAddedAgainDoesNotLoseThePlugin() throws {
        let home = scratch()
        let claude = CachingClaude(home: home)
        let b = try movedOnto(claude, home: home)
        claude.failing = ["plugin marketplace add"]
        #expect(throws: Never.self) { try b.installHook(for: .claudeCode) }
        #expect(claude.cachedFile("hooks/hooks.json")?.contains(movedProgram) == true,
                "Claude Code runs: \(claude.cachedFile("hooks/hooks.json") ?? "no plugin at all")")
    }

    @Test func aCopyThatFailsToCheckOutKeepsTheOldOneRunning() throws {
        let home = scratch()
        let claude = CachingClaude(home: home)
        let b = try movedOnto(claude, home: home)
        claude.failing = ["plugin validate", "plugin install"]
        #expect(throws: AgentIntegration.IntegrationError.self) { try b.installHook(for: .claudeCode) }
        #expect(claude.cachedFile("hooks/hooks.json")?.contains(appProgram) == true,
                "the plugin Claude Code was running was taken away: \(claude.cachedFile("hooks/hooks.json") ?? "none")")
    }

    @Test func aReinstallThatFailsSaysThePluginIsGone() throws {
        let home = scratch()
        let claude = CachingClaude(home: home)
        let b = try movedOnto(claude, home: home)
        claude.failing = ["plugin install"]
        do {
            try b.installHook(for: .claudeCode)
            Issue.record("a failed reinstall was not reported")
        } catch {
            let message = error.localizedDescription
            #expect(message.contains("not installed"), "\(message)")
            #expect(message.contains("it went wrong"), "Claude Code's own words are kept: \(message)")
        }
        #expect(b.status(of: .claudeCode).hook == .notInstalled)
    }
}

// MARK: - Review of #5755: the hook's time limit

@Suite struct HookTimeLimitTests {
    @Test func workStillRunningAtTheSoftLimitIsWaitedFor() async {
        // A broadcast still being sent at 7 s used to be left behind, and the
        // process exited under it. The limit passes while the work runs: the
        // test fires the limit's timer from inside the work.
        let timer = HeldTimer()
        let output = await VitruvianSpeakerCommandLine.boundedRun(within: 0.2, schedule: timer.schedule) {
            timer.fire()
            return CLIOutput(stdout: ["sent"])
        }
        #expect(output == CLIOutput(stdout: ["sent"]))
    }

    @Test func aDetachedAnnouncementRunsInASessionOfItsOwn() async throws {
        // What makes Mac, phone and reworded announcements outlive the hook:
        // the child leads its own session and process group, with no
        // terminal, so the hook's exit (or the agent killing it) does not
        // reach it.
        let dir = scratch()
        let out = dir.appendingPathComponent("ids")
        let script = "echo \"$$ $(ps -o pgid= -p $$)\" > '\(out.path)'"
        #expect(DetachedAnnouncement.spawnDetached("/bin/sh", ["/bin/sh", "-c", script]))
        var text = ""
        await until {
            text = (try? String(contentsOf: out, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return !text.isEmpty
        }
        let ids = text.split(separator: " ").compactMap { Int32($0) }
        #expect(ids.count == 2, "\(text)")
        #expect(ids.first == ids.last, "the child is not its own group's leader: \(text)")
        #expect(ids.last != getpgrp(), "the child shares the hook's process group")
    }
}

// MARK: - Review of #5755: speaker-broadcast records the session it spoke for

/// A Claude Code prompt row with the time Claude Code stamps on it.
private func claudePrompt(_ text: String, at time: Date) -> String {
    let stamp = ISO8601DateFormatter()
    stamp.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return claudeRow("user", ["role": "user", "content": text], extra: ["timestamp": stamp.string(from: time)])
}

/// What `speaker-broadcast` leaves in the data folder after speaking, one
/// line per session the agent's environment named: `<time> <agent> <id>`.
private func recordBroadcast(in dir: URL, agent: String, session: String, at time: Date) throws {
    let url = dir.appendingPathComponent("speaker_session_broadcasts.log")
    let line = "\(time.timeIntervalSince1970) \(agent) \(session)\n"
    if let handle = try? FileHandle(forWritingTo: url) {
        handle.seekToEndOfFile()
        handle.write(Data(line.utf8))
        try handle.close()
    } else {
        try line.write(to: url, atomically: true, encoding: .utf8)
    }
}

@Suite struct SessionBroadcastRecordTests {
    private let promptTime = Date(timeIntervalSince1970: 1_796_000_000)

    @Test func aBroadcastThisSessionMadeDuringTheTurnSilencesIt() async throws {
        let dir = scratch()
        try recordBroadcast(in: dir, agent: "claude-code", session: "ses-1", at: promptTime.addingTimeInterval(5))
        let run = try await runClaudeThroughLog(
            [claudePrompt("Fix the flaky test", at: promptTime), claudeReply("Fixed it.")], finalReply: "Fixed it.", dir: dir)
        #expect(run.spoken.isEmpty, "\(run.lines)")
        #expect(run.lines.last?.contains("silent the agent already announced this turn") == true, "\(run.lines)")
    }

    @Test func aBroadcastAnotherSessionMadeDoesNot() async throws {
        let dir = scratch()
        try recordBroadcast(in: dir, agent: "claude-code", session: "ses-2", at: promptTime.addingTimeInterval(5))
        try recordBroadcast(in: dir, agent: "opencode", session: "ses_9", at: promptTime.addingTimeInterval(6))
        let run = try await runClaudeThroughLog(
            [claudePrompt("Fix the flaky test", at: promptTime), claudeReply("Fixed it.")], finalReply: "Fixed it.", dir: dir)
        #expect(run.spoken == ["Fixed it."], "\(run.lines)")
    }

    @Test func aBroadcastFromBeforeTheTurnStartedDoesNot() async throws {
        let dir = scratch()
        try recordBroadcast(in: dir, agent: "claude-code", session: "ses-1", at: promptTime.addingTimeInterval(-5))
        let run = try await runClaudeThroughLog(
            [claudePrompt("Fix the flaky test", at: promptTime), claudeReply("Fixed it.")], finalReply: "Fixed it.", dir: dir)
        #expect(run.spoken == ["Fixed it."], "\(run.lines)")
    }

    @Test func aWrapperNoParserKnowsIsCaughtByTheRecord() async throws {
        let dir = scratch()
        try recordBroadcast(in: dir, agent: "claude-code", session: "ses-1", at: promptTime.addingTimeInterval(5))
        let rows = [claudePrompt("Build it", at: promptTime), claudeRan("chronic -e speaker-broadcast \"Built.\""), claudeReply("Built.")]
        let run = try await runClaudeThroughLog(rows, finalReply: "Built.", dir: dir)
        #expect(run.spoken.isEmpty, "\(run.lines)")
    }

    @Test func aCallThatSpokeNothingLeavesTheReplyToBeRead() async throws {
        // A Claude Code subagent's speaker-broadcast is suppressed
        // (`SubagentDetection`), and a failed one says nothing: neither
        // records, so the transcript's call does not silence the reply.
        let dir = scratch()
        let rows = [claudePrompt("Announce it when done", at: promptTime), claudeRan("speaker-broadcast \"Done.\""), claudeReply("Done.")]
        let run = try await runClaudeThroughLog(rows, finalReply: "Done.", dir: dir)
        #expect(run.spoken == ["Done."], "\(run.lines)")
    }

    @Test func anOpenCodeTurnIsJudgedByItsRecordToo() async throws {
        let dir = scratch()
        let manager = await configured(dir)
        let created = promptTime.timeIntervalSince1970 * 1000
        let messages: [[String: Any]] = [
            ["id": "msg_1", "type": "user", "text": "Build it", "time": ["created": created]],
            ["id": "msg_2", "type": "assistant", "content": [["type": "text", "text": "Built."]], "time": ["created": created + 9000]],
        ]
        func run() async throws -> [String] {
            let sink = Sink()
            _ = await OpenCodeHook.run(
                input: try JSONSerialization.data(withJSONObject: ["sessionID": "ses_oc1", "messages": messages]),
                config: { manager }, history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")),
                lockDirectory: dir, launchDetached: { sink.handedOff($0) },
                broadcaster: { text, _, _, _ in
                    sink.spoke(text)
                    return true
                })
            return sink.spoken
        }
        try recordBroadcast(in: dir, agent: "opencode", session: "ses_oc1", at: promptTime.addingTimeInterval(4))
        #expect(try await run().isEmpty, "recorded for this session during the turn")
    }
}

