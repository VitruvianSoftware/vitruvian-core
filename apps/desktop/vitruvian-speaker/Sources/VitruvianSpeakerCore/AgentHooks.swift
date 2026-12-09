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

/// The Antigravity `Stop` hook. Antigravity (agy 1.4) runs every enabled
/// plugin's `hooks.json`; ours, at `~/.gemini/config/plugins/vitruvian-speaker/`,
/// runs `VitruvianSpeaker --antigravity-hook` with the hook payload on stdin
/// (camelCase protojson: `transcriptPath`, `terminationReason`, `fullyIdle`).
/// Antigravity waits for the hook and expects a JSON answer, so this always
/// answers `{}` and leaves anything slow to the detached `--announce`.
public enum AntigravityHook {
    public static let argument = "--antigravity-hook"

    /// The most of the transcript read from its end. A turn's steps sit at
    /// the end, and a long conversation's file runs to tens of megabytes.
    static let tailBytes = 4 << 20

    /// Parses Antigravity's `transcript.jsonl`: `USER_INPUT` steps are the
    /// person, `PLANNER_RESPONSE` steps the model (its `content` is the
    /// reply, its `tool_calls` what it ran). A `SYSTEM_MESSAGE` that says a
    /// background task or subagent reported back is a wake (`isWake`): the
    /// model runs again, inside the same turn. Every other step is skipped.
    public static func parseTranscript(_ text: String) -> [ClaudeStopHook.Entry] {
        var entries: [ClaudeStopHook.Entry] = []
        for line in text.split(separator: "\n") {
            guard let data = line.data(using: .utf8),
                  let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let type = obj["type"] as? String else { continue }
            switch type {
            case "USER_INPUT":
                let content = obj["content"] as? String ?? ""
                entries.append(.init(
                    role: "user", text: content,
                    isPlainUserPrompt: ClaudeStopHook.isHumanUserText(content),
                    mentionsBroadcast: ClaudeStopHook.isSilentUnlessExplicitPrompt(content), isPrompt: true,
                    id: stepID(obj, content)))
            case "SYSTEM_MESSAGE":
                let content = obj["content"] as? String ?? ""
                if isWakeMessage(content, source: obj["source"] as? String) {
                    if isScheduledCronWake(content) {
                        entries.append(.init(role: "system", isTurnEnd: true))
                        entries.append(.init(
                            role: "user", text: content,
                            isPlainUserPrompt: false, isPrompt: true,
                            id: stepID(obj, content)))
                    } else {
                        entries.append(.init(role: "system", text: content, isWake: true, id: stepID(obj, content)))
                    }
                }
            case "PLANNER_RESPONSE":
                let calls = (obj["tool_calls"] as? [[String: Any]]) ?? []
                entries.append(.init(
                    role: "assistant", text: obj["content"] as? String ?? "",
                    mentionsBroadcast: calls.contains(where: callBroadcasts)))
            default:
                continue
            }
        }
        return entries
    }

    /// A step's name: its number in the conversation and a hash of its
    /// words, so two steps are told apart even where the numbers repeat.
    static func stepID(_ step: [String: Any], _ content: String) -> String {
        "\(step["step_index"] as? Int ?? -1):" + ClaudeStopHook.shortHash(content)
    }

    /// True for the system's own note that something reported back: a
    /// background task or a subagent (`[Message] … sender=<id> … content=…`).
    /// The `[Notice]` Antigravity attaches to the first input after a
    /// restart is a `[Message]` too, but wakes nothing. The hook's own notes
    /// (`source: SYSTEM_SDK`) are not wakes either.
    static func isWakeMessage(_ content: String, source: String?) -> Bool {
        guard source == "SYSTEM", content.contains("[Message] ") else { return false }
        return !content.contains("content=[Notice]")
    }

    /// True for a recurring cron trigger from Antigravity's `schedule` tool:
    /// `[Message] ... sender=<id>/task-<n> ... content=<prompt> (iteration <k>)`.
    /// Unlike a one-shot timer or background command finishing a person's turn,
    /// a recurring cron starts its own automated turn (like Claude Code's
    /// `<scheduled-task>`), so the Stop hook stays silent unless the agent
    /// explicitly calls `speaker-broadcast`.
    static func isScheduledCronWake(_ content: String) -> Bool {
        guard content.range(of: #"\bsender=[^\s]+/task-\d+\b"#, options: .regularExpression) != nil else {
            return false
        }
        let trimmed = content
            .replacingOccurrences(of: #"\s*</SYSTEM_MESSAGE>\s*$"#, with: "", options: .regularExpression)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.range(of: #"\(iteration \d+\)$"#, options: .regularExpression) != nil
    }

    /// True when one of Antigravity's tool calls announces something:
    /// `run_command` running a broadcaster, or a Home MCP action carrying
    /// the broadcast trait. Antigravity writes each argument as a JSON
    /// value inside a string (`"CommandLine": "\"speaker-broadcast …\""`).
    static func callBroadcasts(_ call: [String: Any]) -> Bool {
        let name = call["name"] as? String ?? ""
        let args = ((call["args"] as? [String: Any]) ?? [:]).mapValues(decoded)
        if name == "run_command" {
            return (args["CommandLine"] as? String).map(ClaudeStopHook.commandBroadcasts) ?? false
        }
        if name == "call_mcp_tool" {
            return ClaudeStopHook.toolBroadcasts(name: args["ToolName"] as? String ?? "", input: args["Arguments"])
        }
        return ClaudeStopHook.toolBroadcasts(name: name, input: args)
    }

    /// A string argument with its JSON encoding taken off, when it has one.
    static func decoded(_ value: Any) -> Any {
        guard let string = value as? String, let data = string.data(using: .utf8),
              let inner = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) else { return value }
        return inner
    }

    /// The transcript to read for `path`: `transcript.jsonl` cuts long
    /// steps short, so the `transcript_full.jsonl` beside it wins when there.
    static func transcriptURL(_ path: String) -> URL {
        let url = URL(fileURLWithPath: path)
        let full = url.deletingLastPathComponent().appendingPathComponent("transcript_full.jsonl")
        return FileManager.default.fileExists(atPath: full.path) ? full : url
    }

    /// True when the payload is a finished turn: the model stopped of its
    /// own accord and nothing is still running in the background. When
    /// something is, the stop is read all the same (see `run`): it ends a
    /// turn a person started, and not one a background task woke.
    public static func isTurnEnd(_ payload: [String: Any]) -> Bool {
        let reason = payload["terminationReason"] as? String ?? "NO_TOOL_CALL"
        let idle = payload["fullyIdle"] as? Bool ?? true
        return reason == "NO_TOOL_CALL" && idle
    }

    /// True when any conversation folder under `brainDirectory` records
    /// `conversationID` in `.system_generated/subagents/<conversationID>.json`.
    public static func hasSubagentMarker(
        conversationID: String,
        brainDirectory: URL,
        fileManager: FileManager = .default
    ) -> Bool {
        guard !conversationID.isEmpty,
              let siblings = try? fileManager.contentsOfDirectory(
                  at: brainDirectory, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles]) else {
            return false
        }
        let markerRelPath = ".system_generated/subagents/\(conversationID).json"
        return siblings.contains { folder in
            fileManager.fileExists(atPath: folder.appendingPathComponent(markerRelPath).path)
        }
    }

    /// True when `path` belongs to an Antigravity subagent conversation:
    /// Antigravity records every subagent in its parent conversation's
    /// `<brain>/<parent>/.system_generated/subagents/<id>.json`.
    public static func isSubagentTranscript(_ path: String) -> Bool {
        let logsDir = URL(fileURLWithPath: path).standardizedFileURL.deletingLastPathComponent()
        let sysGenDir = logsDir.deletingLastPathComponent()
        guard logsDir.lastPathComponent == "logs",
              sysGenDir.lastPathComponent == ".system_generated" else { return false }
        let convDir = sysGenDir.deletingLastPathComponent()
        let convID = convDir.lastPathComponent
        let brainDir = convDir.deletingLastPathComponent()
        return hasSubagentMarker(conversationID: convID, brainDirectory: brainDir)
    }

    // MARK: Headless runs

    /// Flags only agy's print mode takes (`agy --help`, agy 1.5.25). The
    /// antigravity plugin's `agy-delegate` always passes `--print-timeout`,
    /// and `-p` too unless the prompt is over 64 KB and goes on stdin.
    static let printModeFlags: Set<String> = [
        "-p", "--print", "--prompt", "--print-timeout", "--output-format", "--input-format",
    ]

    /// True when `arguments` (a command line, the program first) start agy
    /// in print mode: one prompt, answered without a person, the way
    /// `agy-delegate` runs it for another agent. Such a run is
    /// machine-to-machine work, and the agent that started it reports the
    /// result. `--prompt-interactive` (`-i`) is a person's session and is
    /// not one. A prompt is one argument, so flag-like words inside it do
    /// not count. A prompt piped to a bare `agy` also runs in print mode;
    /// that leaves no mark on the command line and still reads aloud.
    static func isHeadlessCommandLine(_ arguments: [String]) -> Bool {
        arguments.dropFirst().contains { argument in
            let flag = argument.split(separator: "=", maxSplits: 1).first.map(String.init) ?? argument
            // Go's flag parsing takes `-print` as well as `--print`.
            let long = flag.hasPrefix("--") || flag.count <= 2 ? flag : "-" + flag
            return printModeFlags.contains(long)
        }
    }

    /// Shells a hook command may run through: agy runs it with `sh -c`.
    static let shellNames: Set<String> = ["sh", "bash", "zsh", "dash", "ksh", "fish"]

    /// How many ancestors are looked at before giving up.
    static let maxLauncherDepth = 4

    /// The command line of the program that ran this hook: the agy that
    /// owns the conversation (`agy` hosts its own language server, and
    /// that runs the hooks) or the Antigravity app's server. Nil when it
    /// cannot be read.
    public static func launcherArguments() -> [String]? {
        launcherArguments(from: getppid(), parent: parentProcess(of:), arguments: AIVoiceSupervisor.processArguments)
    }

    /// The first process from `pid` up that is not a shell, by its command
    /// line. `parent` and `arguments` read the process table; tests pass
    /// their own.
    static func launcherArguments(
        from pid: Int32, parent: (Int32) -> Int32?, arguments: (Int32) -> [String]?
    ) -> [String]? {
        var current = pid
        for _ in 0..<maxLauncherDepth {
            guard current > 1, let args = arguments(current), let program = args.first else { return nil }
            var name = (program as NSString).lastPathComponent
            if name.hasPrefix("-") { name.removeFirst() }  // a login shell: `-zsh`
            guard shellNames.contains(name) else { return args }
            guard let next = parent(current) else { return nil }
            current = next
        }
        return nil
    }

    /// The parent of `pid`; nil when there is no such process.
    static func parentProcess(of pid: Int32) -> Int32? {
        guard pid > 0 else { return nil }
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid]
        guard sysctl(&mib, u_int(mib.count), &info, &size, nil, 0) == 0, size > 0,
              info.kp_proc.p_pid == pid else { return nil }
        return info.kp_eproc.e_ppid
    }

    /// The conversation's workspace folder from the hook payload, when sent;
    /// never the hook process's own working directory (which Antigravity sets
    /// to the plugin's folder).
    static func workspacePath(from payload: [String: Any]) -> String? {
        if let paths = (payload["workspacePaths"] ?? payload["workspace_paths"]) as? [String],
           let first = paths.first(where: { !$0.isEmpty }) {
            return first
        }
        if let cwd = payload["cwd"] as? String, !cwd.isEmpty {
            return cwd
        }
        return nil
    }

    /// Entry point for `VitruvianSpeaker --antigravity-hook`. `launcher` is
    /// the command line of the program that ran the hook
    /// (`launcherArguments()`); tests pass their own.
    @discardableResult
    public static func run(
        input: Data,
        config makeConfig: @MainActor @Sendable () -> ConfigManager,
        history: BroadcastHistory = .shared,
        lockDirectory: URL = ClaudeStopHook.lockDirectory,
        speechLockURL: URL? = nil,
        launchDetached: (@Sendable (String) -> Void)? = nil,
        broadcaster: ClaudeStopHook.Broadcaster = ClaudeStopHook.googleHomeBroadcaster,
        clock: @Sendable () -> Date = { Date() },
        launcher: [String]? = AntigravityHook.launcherArguments()
    ) async -> HookDecision {
        guard let payload = try? JSONSerialization.jsonObject(with: input) as? [String: Any] else {
            return .silent("hook input unreadable")
        }
        // Only a model that stopped of its own accord ends a turn. One that
        // stopped for any other reason (cancelled, an error, a hook's own
        // end) said nothing that is news.
        let reason = payload["terminationReason"] as? String ?? "NO_TOOL_CALL"
        let idle = payload["fullyIdle"] as? Bool ?? true
        guard reason == "NO_TOOL_CALL" else {
            return .silent("not a finished turn (terminationReason \(reason), fullyIdle \(idle))")
        }
        guard let path = (payload["transcriptPath"] ?? payload["transcript_path"]) as? String else {
            return .silent("no transcript path in the hook input")
        }
        guard !isSubagentTranscript(path) else { return .silent("subagent transcript") }
        // An agent that hands work to agy headless (`agy-delegate`) reports
        // the result itself; reading agy's raw reply too is noise.
        if let launcher, isHeadlessCommandLine(launcher) {
            return .silent("headless agy run (print mode): the agent that started it reports the result")
        }
        guard let entries = readAntigravityTurn(of: transcriptURL(path)) else {
            return .silent("transcript unreadable")
        }
        // `fullyIdle: false` means a background task is still running. The
        // model's reply to a person is still the answer to what they asked
        // ("I started a monitor"), so it is said. But a stop after the task
        // woke the model ("no reply yet, still watching") comes every few
        // minutes for as long as the task runs, and each is left to the stop
        // where nothing is running.
        if !idle, let wake = entries.lastIndex(where: \.isWake),
           wake > (entries.lastIndex(where: \.isPlainUserPrompt) ?? -1) {
            let skipped = entries[wake...].last(where: { $0.role == "assistant" })?.text ?? ""
            return .silent("woken by a background task that is still running (fullyIdle false)", text: skipped)
        }
        let session = SessionOrigin.antigravity(transcriptPath: path, cwd: workspacePath(from: payload))
        return await ClaudeStopHook.speakTurn(
            entries, agent: .antigravity, session: session, config: makeConfig, history: history,
            lockDirectory: lockDirectory, speechLockURL: speechLockURL,
            launchDetached: launchDetached ?? { DetachedAnnouncement.launch(text: $0, agent: .antigravity, session: session) },
            broadcaster: broadcaster, clock: clock)
    }

    /// The most of a transcript read back looking for the turn's start.
    static let maxTailBytes = 32 << 20

    /// Reads the last `bytes` of a file as whole lines, and whether earlier
    /// bytes were skipped. Tests pass their own to count what is read.
    typealias TailReader = (_ url: URL, _ bytes: Int) -> (text: String, wasTruncated: Bool)?

    /// True when `entries` hold a turn end, which shows where this turn began.
    static func holdsTurnEnd(_ entries: [ClaudeStopHook.Entry]) -> Bool {
        entries.contains(where: \.isTurnEnd)
    }

    /// An Antigravity turn's start. Its transcript has no turn-end step, and
    /// `verdict` reads such a turn from the last person's prompt, so once a
    /// person's prompt is in reach, reading further back changes nothing.
    static func holdsAntigravityTurnStart(_ entries: [ClaudeStopHook.Entry]) -> Bool {
        entries.contains { $0.isTurnEnd || $0.isPlainUserPrompt }
    }

    /// The current turn of an Antigravity transcript (see `readTurn`).
    static func readAntigravityTurn(
        of url: URL, read: TailReader = readTailWithTruncation
    ) -> [ClaudeStopHook.Entry]? {
        readTurn(of: url, parse: parseTranscript, boundary: holdsAntigravityTurnStart, read: read)
    }

    /// The end of a transcript, parsed: the last `bytes`, read further back
    /// (four times as much each time, up to `maxBytes`) while what was read
    /// starts mid-file and holds no `boundary`. By default that is a turn
    /// end: in Claude Code only a turn end shows where this turn began, as
    /// a prompt alone can be one sent mid-turn. Past `maxBytes` the entries
    /// are returned as read, and `verdict` stays silent unless a person's
    /// prompt is among them. Nil when the file cannot be read.
    static func readTurn(
        of url: URL, bytes: Int = tailBytes, maxBytes: Int = maxTailBytes,
        parse: (String) -> [ClaudeStopHook.Entry],
        boundary: ([ClaudeStopHook.Entry]) -> Bool = holdsTurnEnd,
        read: TailReader = readTailWithTruncation
    ) -> [ClaudeStopHook.Entry]? {
        var size = bytes
        while true {
            guard let tail = read(url, size) else { return nil }
            let entries = parse(tail.text)
            if !tail.wasTruncated || size >= maxBytes || boundary(entries) {
                return entries
            }
            size = min(size * 4, maxBytes)
        }
    }

    /// The last `bytes` of a file as whole lines; nil when it cannot be read.
    static func readTail(of url: URL, bytes: Int) -> String? {
        readTailWithTruncation(of: url, bytes: bytes)?.text
    }

    /// The last `bytes` of a file as whole lines, plus whether earlier bytes
    /// were skipped (`wasTruncated == true`).
    static func readTailWithTruncation(of url: URL, bytes: Int) -> (text: String, wasTruncated: Bool)? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        guard let size = try? handle.seekToEnd() else { return nil }
        let start = size > UInt64(bytes) ? size - UInt64(bytes) : 0
        guard (try? handle.seek(toOffset: start)) != nil, let data = try? handle.readToEnd() else { return nil }
        var text = String(decoding: data, as: UTF8.self)
        // Started mid-line: drop the part line.
        if start > 0, let newline = text.firstIndex(of: "\n") { text = String(text[text.index(after: newline)...]) }
        return (text, start > 0)
    }
}

/// The OpenCode end-of-turn hook. OpenCode (2.x) loads every file in
/// `~/.config/opencode/plugins/`; ours, `vitruvian-speaker.ts`, waits for a
/// turn end (`AgentPlugins.openCodeTurnEndEvents`), reads the session's latest messages through
/// `ctx.session.context({ sessionID })` and pipes them to
/// `VitruvianSpeaker --opencode-hook` as `{"sessionID": …, "messages": [...]}`.
/// Supports both OpenCode 2.x (`Session.Message.Info` from `session.context`,
/// with top-level `type` and `content`) and 1.x (`info.role` and `parts`).
public enum OpenCodeHook {
    public static let argument = "--opencode-hook"

    /// One entry per message: the person's messages are the turn starts,
    /// an assistant's last `text` part is its reply and its `tool` parts
    /// are what it ran (`shell`/`bash` with `input.command`, or an MCP tool).
    public static func parseMessages(_ messages: [[String: Any]]) -> [ClaudeStopHook.Entry] {
        messages.compactMap { message in
            if let type = message["type"] as? String {
                switch type {
                case "user":
                    let text = (message["text"] as? String) ?? ""
                    return ClaudeStopHook.Entry(
                        role: "user", text: text,
                        isPlainUserPrompt: ClaudeStopHook.isHumanUserText(text),
                        mentionsBroadcast: ClaudeStopHook.isSilentUnlessExplicitPrompt(text), isPrompt: true,
                        id: message["id"] as? String,
                        time: ClaudeStopHook.transcriptTime((message["time"] as? [String: Any])?["created"]))
                case "synthetic":
                    // Input OpenCode admits on its own and then runs a turn
                    // for (`session.synthetic`): in 2.3.2, a background
                    // subagent's report (`<subagent sessionID=… state=…>`),
                    // which resumes the parent session. A prompt, but no
                    // person's, so a turn it starts stays silent.
                    return ClaudeStopHook.Entry(role: "user", text: (message["text"] as? String) ?? "", isPrompt: true)
                case "idle":
                    // OpenCode's marker between turns.
                    return ClaudeStopHook.Entry(role: "system", isTurnEnd: true)
                case "assistant":
                    let content = (message["content"] as? [[String: Any]]) ?? []
                    var entry = ClaudeStopHook.Entry(role: "assistant")
                    for part in content {
                        switch part["type"] as? String {
                        case "text":
                            guard part["synthetic"] as? Bool != true, let text = part["text"] as? String else { continue }
                            entry.text = text
                        case "tool":
                            let state = part["state"] as? [String: Any] ?? [:]
                            let name = (part["name"] ?? part["tool"]) as? String ?? ""
                            if ClaudeStopHook.toolBroadcasts(name: name, input: state["input"] ?? part["input"]) {
                                entry.mentionsBroadcast = true
                                entry.broadcastByCommand = ClaudeStopHook.isCommandCall(name: name, input: state["input"] ?? part["input"])
                            }
                        default:
                            break
                        }
                    }
                    return entry
                case "shell":
                    guard let command = message["command"] as? String,
                          ClaudeStopHook.commandBroadcasts(command) else { return nil }
                    return ClaudeStopHook.Entry(role: "assistant", mentionsBroadcast: true, broadcastByCommand: true)
                default:
                    return nil
                }
            }

            let info = message["info"] as? [String: Any] ?? [:]
            guard let role = info["role"] as? String else { return nil }
            let parts = (message["parts"] as? [[String: Any]]) ?? []
            var entry = ClaudeStopHook.Entry(
                role: role, id: info["id"] as? String,
                time: ClaudeStopHook.transcriptTime((info["time"] as? [String: Any])?["created"]))
            var hasText = false
            for part in parts {
                switch part["type"] as? String {
                case "text":
                    guard part["synthetic"] as? Bool != true, let text = part["text"] as? String else { continue }
                    hasText = true
                    entry.text = text
                case "tool":
                    let state = part["state"] as? [String: Any] ?? [:]
                    let name = (part["name"] ?? part["tool"]) as? String ?? ""
                    if ClaudeStopHook.toolBroadcasts(name: name, input: state["input"] ?? part["input"]) {
                        entry.mentionsBroadcast = true
                        entry.broadcastByCommand = ClaudeStopHook.isCommandCall(name: name, input: state["input"] ?? part["input"])
                    }
                default:
                    break
                }
            }
            entry.isPrompt = role == "user" && hasText
            entry.isPlainUserPrompt = role == "user" && hasText && ClaudeStopHook.isHumanUserText(entry.text)
            if role == "user" && hasText && ClaudeStopHook.isSilentUnlessExplicitPrompt(entry.text) {
                entry.mentionsBroadcast = true
            }
            return entry
        }
    }

    /// Entry point for `VitruvianSpeaker --opencode-hook`.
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
        guard let payload = try? JSONSerialization.jsonObject(with: input) as? [String: Any],
              let messages = payload["messages"] as? [[String: Any]] else { return .silent("hook input unreadable") }
        let session = (payload["sessionID"] as? String).flatMap {
            $0.isEmpty ? nil : SessionOrigin(id: $0, name: SourceLabel.folderName(FileManager.default.currentDirectoryPath))
        }
        return await ClaudeStopHook.speakTurn(
            parseMessages(messages), agent: .opencode, session: session, config: makeConfig, history: history,
            lockDirectory: lockDirectory, speechLockURL: speechLockURL,
            launchDetached: launchDetached ?? { DetachedAnnouncement.launch(text: $0, agent: .opencode, session: session) },
            broadcaster: broadcaster, clock: clock)
    }
}
