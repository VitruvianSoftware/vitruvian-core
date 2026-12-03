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

/// The Codex `Stop` hook. Codex (0.173) runs every command hook in
/// `~/.codex/hooks.json` for the event it names; ours runs
/// `VitruvianSpeaker --codex-hook` when a turn ends, with one JSON object on
/// stdin: `session_id`, `transcript_path` (the session's `rollout-*.jsonl`),
/// `cwd`, `turn_id`, `stop_hook_active` and `last_assistant_message`. Codex
/// waits for the hook and wants JSON on stdout, so this always answers `{}`
/// and leaves anything slow to the detached `--announce`.
///
/// Sources: https://developers.openai.com/codex/hooks (the `Stop` event) and
/// `codex-rs/hooks/schema/generated/stop.command.input.schema.json` in
/// github.com/openai/codex at `rust-v0.173.0`.
///
/// The payload does not say whether a person ran the turn, so the session's
/// rollout is read: its first line (`session_meta`) says which program
/// started it (`source`, `originator`), and `task_started` says what
/// triggered each turn. `codex exec`, subagents and automations stay silent.
public enum CodexHook {
    public static let argument = "--codex-hook"

    /// Codex puts the thread id in the environment of every command it runs.
    public static let threadEnvironmentVariable = "CODEX_THREAD_ID"

    /// The most of the rollout's first line read to find `session_meta`.
    /// Codex writes its instructions into that line, which runs to tens of
    /// kilobytes.
    static let maxMetaBytes = 2 << 20

    // MARK: Who started the session

    /// The part of a rollout's `session_meta` that says who ran it.
    public struct SessionMeta: Equatable, Sendable {
        /// `source` as a word: `cli`, `vscode`, `exec`, `mcp`, `unknown`, or
        /// the object's key (`subagent`, `custom`, `internal`).
        public var source: String
        public var originator: String
        /// `thread_source`, when the rollout has one (`user`, `subagent`, ...).
        public var threadSource: String?
        /// The thread this rollout belongs to (`id`): what `CODEX_THREAD_ID`
        /// names in the commands the thread runs, so what
        /// `speaker-broadcast` records. Nil for a rollout without one.
        public var id: String?

        public init(source: String, originator: String = "", threadSource: String? = nil, id: String? = nil) {
            self.source = source
            self.originator = originator
            self.threadSource = threadSource
            self.id = id
        }

        /// Why Codex did not start this session for a person, or nil when
        /// it did. A terminal (`cli`) or an editor (`vscode`) is a person;
        /// `exec` is `codex exec`, `mcp` is Codex run as a server by another
        /// program, and every other source is a program's.
        public var silentReason: String? {
            if source == "exec" || originator == "codex_exec" { return "non-interactive Codex run (codex exec)" }
            if source == "subagent" || threadSource == "subagent" { return "Codex subagent session" }
            guard source == "cli" || source == "vscode" else { return "Codex session started by a program (source \(source))" }
            if let threadSource, threadSource != "user" { return "Codex session not started by a person (\(threadSource))" }
            return nil
        }
    }

    /// `session_meta` from a rollout's first line; nil when the file does
    /// not start with one.
    public static func sessionMeta(line: Data) -> SessionMeta? {
        guard let object = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
              object["type"] as? String == "session_meta",
              let payload = object["payload"] as? [String: Any] else { return nil }
        let source: String
        if let word = payload["source"] as? String {
            source = word
        } else if let dict = payload["source"] as? [String: Any], let key = dict.keys.sorted().first {
            source = key
        } else {
            // A rollout with no `source` is one Codex wrote before it had the field.
            source = "unknown"
        }
        return SessionMeta(
            source: source, originator: payload["originator"] as? String ?? "",
            threadSource: payload["thread_source"] as? String,
            id: (payload["id"] as? String).flatMap { $0.isEmpty ? nil : $0 })
    }

    /// The first line of the file at `url`, read no further than `maxBytes`.
    static func firstLine(of url: URL, maxBytes: Int = maxMetaBytes) -> Data? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        var line = Data()
        while line.count < maxBytes {
            guard let chunk = try? handle.read(upToCount: min(64 << 10, maxBytes - line.count)), !chunk.isEmpty else { break }
            if let newline = chunk.firstIndex(of: 0x0A) {
                line.append(chunk[chunk.startIndex..<newline])
                return line
            }
            line.append(chunk)
        }
        // No newline within the limit: only a file that is one short line is a rollout's first line.
        return line.count < maxBytes ? line : nil
    }

    // MARK: Reading the rollout

    /// `turn_trigger` values Codex gives a turn a person started: `user` (typed
    /// in a client) and `queue` (typed while another turn ran). Every other
    /// trigger (`exec`, `automation_heartbeat_scheduled`, `memory_consolidation`,
    /// a subagent's, ...) is a program's, and its turn stays silent.
    public static let personTurnTriggers: Set<String> = ["user", "queue"]

    /// How the text of an input Codex injects on its own begins.
    static let automatedTextPrefixes = ["<subagent_notification", "<turn_aborted", "<environment_context", "<heartbeat"]

    /// Parses a rollout's JSON lines into what the reader needs. Codex wrote
    /// two shapes over time, and both are read:
    ///
    /// - 0.173: a person's prompt is an `event_msg` `item_completed` whose
    ///   item is a `UserMessage` (`content: [{type: "text", text}]`); the
    ///   model's text is one whose item is an `AgentMessage` (`content:
    ///   [{type: "Text", text}]`, with a `phase`). Context Codex injects
    ///   (`<environment_context>`, instructions) is a `response_item`, not a
    ///   `UserMessage`, so it is never taken for a prompt.
    /// - earlier (0.118): `event_msg` `user_message` and `agent_message`.
    ///
    /// A turn that carries both is counted once. Mid-turn `commentary` is
    /// kept out of the reply. A shell, MCP or custom tool call (a
    /// `response_item`, or a completed `CommandExecution` item) that runs a
    /// broadcaster marks the turn as already announced, and `task_complete`
    /// / `turn_aborted` end a turn. Every other line is skipped, as is a line
    /// that is not JSON.
    public static func parseRollout(_ text: String) -> [ClaudeStopHook.Entry] {
        var entries: [ClaudeStopHook.Entry] = []
        // Whether the turn now being read was triggered by something other than a person.
        var automatedTurn = false
        // The last prompt and reply of the turn, so a turn written in both shapes counts once.
        var lastPrompt: String?
        var lastReply: String?
        // When the turn began (`task_started`), and when the line being read was written.
        var turnStarted: Date?
        var lineTime: Date?
        func addPrompt(_ message: String) {
            if message == lastPrompt { return }
            lastPrompt = message
            let human = !automatedTurn && ClaudeStopHook.isHumanUserText(message)
                && !automatedTextPrefixes.contains { message.hasPrefix($0) }
            // A turn begins at its `task_started`, not at the prompt written just after it: the
            // time the session's own record is asked about.
            entries.append(.init(
                role: "user", text: message, isPlainUserPrompt: human,
                mentionsBroadcast: ClaudeStopHook.isSilentUnlessExplicitPrompt(message), isPrompt: true,
                time: turnStarted ?? lineTime))
        }
        func addCall(_ call: [String: Any]) {
            let kinds = broadcastKinds(call)
            // A tool that only announces counts as it is; a shell command is read from its
            // text, which the session's own record overrides where it can speak.
            if kinds.byTool {
                entries.append(.init(role: "assistant", mentionsBroadcast: true, time: lineTime))
            } else if kinds.byCommand {
                entries.append(.init(role: "assistant", mentionsBroadcast: true, time: lineTime, broadcastByCommand: true))
            }
        }
        func addReply(_ message: String, phase: String?) {
            // Narration between tool calls is not the reply.
            let spoken = phase?.lowercased() == "commentary" ? "" : message
            if !spoken.isEmpty, spoken == lastReply { return }
            if !spoken.isEmpty { lastReply = spoken }
            entries.append(.init(role: "assistant", text: spoken))
        }
        for line in text.split(separator: "\n") {
            guard let data = line.data(using: .utf8),
                  let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let type = object["type"] as? String,
                  let payload = object["payload"] as? [String: Any],
                  let kind = payload["type"] as? String else { continue }
            lineTime = ClaudeStopHook.transcriptTime(object["timestamp"])
            switch (type, kind) {
            case ("event_msg", "task_started"):
                turnStarted = lineTime
                let trigger = (payload["turn_attribution"] as? [String: Any])?["turn_trigger"] as? String
                automatedTurn = trigger.map { !$0.isEmpty && !personTurnTriggers.contains($0.lowercased()) } ?? false
                lastPrompt = nil
                lastReply = nil
            case ("event_msg", "user_message"):
                addPrompt(payload["message"] as? String ?? "")
            case ("event_msg", "agent_message"):
                addReply(payload["message"] as? String ?? "", phase: payload["phase"] as? String)
            case ("event_msg", "item_completed"):
                guard let item = payload["item"] as? [String: Any], let itemType = item["type"] as? String else { continue }
                switch itemType {
                case "UserMessage": addPrompt(itemText(item))
                case "AgentMessage": addReply(itemText(item), phase: item["phase"] as? String)
                case "CommandExecution":
                    addCall(["command": item["command"] as Any])
                default: continue
                }
            case ("event_msg", "task_complete"), ("event_msg", "turn_aborted"):
                entries.append(.init(role: "system", isTurnEnd: true))
            case ("response_item", "function_call"), ("response_item", "custom_tool_call"), ("response_item", "local_shell_call"):
                addCall(payload)
            default:
                continue
            }
        }
        return entries
    }

    /// The text of a 0.173 `UserMessage` or `AgentMessage` item: its
    /// `content` parts' `text`, in order, joined by a blank line.
    static func itemText(_ item: [String: Any]) -> String {
        let parts = item["content"] as? [[String: Any]] ?? []
        return parts.compactMap { $0["text"] as? String }.joined(separator: "\n\n")
    }

    /// True when a tool call in the rollout announces something: a shell
    /// command (`exec_command`'s `cmd`, `shell`'s `command`, a local shell
    /// call's `action.command`, a custom tool's `input`) that runs a
    /// broadcaster, or an MCP tool that is one (the Home actions with the
    /// broadcast trait).
    static func callBroadcasts(_ call: [String: Any]) -> Bool {
        let kinds = broadcastKinds(call)
        return kinds.byCommand || kinds.byTool
    }

    /// How a call announces, if it does: by a shell command that runs a
    /// broadcaster (`byCommand`), or by being a tool that only announces
    /// (`byTool`).
    static func broadcastKinds(_ call: [String: Any]) -> (byCommand: Bool, byTool: Bool) {
        let name = ((call["namespace"] as? String) ?? "") + ((call["name"] as? String) ?? "")
        let byTool = { ClaudeStopHook.toolBroadcasts(name: name, input: $0) }
        var arguments: Any?
        // A function call's `arguments` and a custom tool call's `input` are
        // both a string: JSON for most tools, the bare command for a shell one.
        if let text = (call["arguments"] as? String) ?? (call["input"] as? String) {
            arguments = text.data(using: .utf8).flatMap { try? JSONSerialization.jsonObject(with: $0) }
            if arguments == nil, (call["arguments"] as? String) == nil, shellToolNames.contains(name.lowercased()),
               ClaudeStopHook.commandBroadcasts(text) {
                return (true, false)
            }
        } else if let action = call["action"] as? [String: Any] {
            arguments = action
        } else if call["command"] != nil {
            arguments = ["command": call["command"] as Any]
        }
        if let dict = arguments as? [String: Any] {
            for key in ["cmd", "command", "script"] {
                if let command = shellCommand(dict[key]), ClaudeStopHook.commandBroadcasts(command) { return (true, false) }
            }
        }
        return (false, byTool(arguments))
    }

    /// Tools whose freeform input is a shell command line.
    static let shellToolNames: Set<String> = ["shell", "exec", "exec_command", "shell_command", "local_shell", "bash"]

    /// A tool call's command as one shell line: a string as it is, an argv
    /// array as `bash -lc <script>` (its script) or its words joined.
    static func shellCommand(_ value: Any?) -> String? {
        if let text = value as? String { return text }
        guard let argv = value as? [String], !argv.isEmpty else { return nil }
        if argv.count >= 3, argv[1].hasPrefix("-"), argv[1].hasSuffix("c"),
           ["sh", "bash", "zsh", "dash", "fish"].contains(URL(fileURLWithPath: argv[0]).lastPathComponent) {
            return argv[2]
        }
        return argv.joined(separator: " ")
    }

    // MARK: Entry point

    /// Entry point for `VitruvianSpeaker --codex-hook`.
    @discardableResult
    public static func run(
        input: Data,
        config makeConfig: @MainActor @Sendable () -> ConfigManager,
        history: BroadcastHistory = .shared,
        lockDirectory: URL = ClaudeStopHook.lockDirectory,
        speechLockURL: URL? = nil,
        launchDetached: (@Sendable (String) -> Void)? = nil,
        broadcaster: ClaudeStopHook.Broadcaster = ClaudeStopHook.googleHomeBroadcaster,
        clock: @Sendable () -> Date = { Date() }
    ) async -> HookDecision {
        guard let payload = try? JSONSerialization.jsonObject(with: input) as? [String: Any] else {
            return .silent("hook input unreadable")
        }
        // Only the end of a main turn; a subagent's own stop is another event.
        if let event = payload["hook_event_name"] as? String, event != "Stop" {
            return .silent("not a Stop event (\(event))")
        }
        guard let path = payload["transcript_path"] as? String, !path.isEmpty else {
            return .silent("no transcript path in the hook input")
        }
        let url = URL(fileURLWithPath: path)
        guard let meta = firstLine(of: url).flatMap(sessionMeta(line:)) else {
            return .silent("transcript unreadable or not a Codex rollout")
        }
        if let reason = meta.silentReason { return .silent(reason) }
        guard let entries = AntigravityHook.readTurn(of: url, parse: parseRollout) else {
            return .silent("transcript unreadable")
        }
        // The thread the rollout belongs to is the one whose commands `speaker-broadcast`
        // recorded (`CODEX_THREAD_ID`); the payload's `session_id` stands in without one.
        let session = SessionOrigin.codex(sessionID: meta.id ?? payload["session_id"] as? String ?? "", cwd: payload["cwd"] as? String)
        return await ClaudeStopHook.speakTurn(
            entries, agent: .codex, finalReply: payload["last_assistant_message"] as? String,
            session: session, config: makeConfig, history: history,
            lockDirectory: lockDirectory, speechLockURL: speechLockURL,
            launchDetached: launchDetached ?? { DetachedAnnouncement.launch(text: $0, agent: .codex, session: session) },
            broadcaster: broadcaster, clock: clock)
    }
}

extension SessionOrigin {
    /// A Codex session: the hook's `session_id`, named by the folder it works in.
    public static func codex(sessionID: String, cwd: String?) -> SessionOrigin? {
        guard !sessionID.isEmpty else { return nil }
        return SessionOrigin(id: sessionID, name: SourceLabel.folderName(cwd))
    }
}

/// Reads standard input without ever waiting on it for long: at most
/// `maxBytes`, and for at most `timeout` seconds. An agent runs its hook with
/// the payload piped in and closed, so this ends at once; the limits are for
/// the day one does not close it.
public enum BoundedStandardInput {
    /// What `read(2)` is: the descriptor, a buffer, its size. A test passes its
    /// own to make a read fail the way a signal makes a real one fail.
    public typealias Reader = (Int32, UnsafeMutableRawPointer?, Int) -> Int

    public static func read(fd: Int32 = STDIN_FILENO, maxBytes: Int = 16 << 20, timeout: TimeInterval = 5) -> Data {
        read(fd: fd, maxBytes: maxBytes, timeout: timeout, reader: { Darwin.read($0, $1, $2) })
    }

    public static func read(fd: Int32, maxBytes: Int = 16 << 20, timeout: TimeInterval, reader: Reader) -> Data {
        var data = Data()
        let deadline = Date().addingTimeInterval(timeout)
        var buffer = [UInt8](repeating: 0, count: 64 << 10)
        while data.count < maxBytes {
            let remaining = deadline.timeIntervalSinceNow
            if remaining <= 0 { break }
            var pollFD = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
            let ready = poll(&pollFD, 1, Int32(min(remaining * 1000, 1000)))
            if ready < 0 {
                if errno == EINTR { continue }
                break
            }
            if ready == 0 { continue }
            // A closed or broken descriptor with nothing left to read.
            if pollFD.revents & Int16(POLLIN) == 0, pollFD.revents & Int16(POLLERR | POLLNVAL | POLLHUP) != 0 { break }
            let count = buffer.withUnsafeMutableBytes { reader(fd, $0.baseAddress, min($0.count, maxBytes - data.count)) }
            if count < 0 {
                // A signal (a child process ending, say) or a descriptor that
                // is not ready yet is not the end of the input: ask again.
                if errno == EINTR || errno == EAGAIN { continue }
                break
            }
            // 0 is the writer closing: the whole payload has been read.
            if count == 0 { break }
            data.append(buffer, count: count)
        }
        return data
    }
}
