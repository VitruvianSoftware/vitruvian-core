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

import CryptoKit
import Foundation

/// The Claude Code `Stop` hook, built into the app binary so nothing outside
/// the bundle is needed. Claude Code runs `VitruvianSpeaker --claude-stop-hook`
/// with the hook payload on stdin; this reads the transcript, picks the last
/// assistant reply of the current turn, and speaks a one-to-two-sentence
/// summary on the default speaker.
///
/// It never blocks Claude Code: every failure path is silent and exits 0.
public enum ClaudeStopHook {
    public static let argument = "--claude-stop-hook"
    /// `VitruvianSpeaker --announce <text>`: the whole announcement, quiet hours
    /// honoured, in a process of its own. See `run` for why.
    public static let announceArgument = "--announce"
    /// Entrypoint value recorded for non-interactive `claude -p` / SDK runs.
    public static let sdkCliEntrypoint = "sdk-cli"

    /// True for a session a program drives rather than a person: `claude -p`
    /// (`sdk-cli`) and every other Agent SDK entrypoint, which all start with
    /// `sdk-`. Interactive ones (`cli`, `claude-desktop`, `claude-vscode`) read aloud.
    public static func isProgrammaticEntrypoint(_ entrypoint: String) -> Bool {
        entrypoint.hasPrefix("sdk-")
    }

    /// One transcript line, reduced to what the hook cares about.
    public struct Entry: Equatable {
        public var role: String
        public var text: String
        public var isPlainUserPrompt: Bool
        public var mentionsBroadcast: Bool
        /// A prompt that starts a turn, whoever sent it: a person, or an
        /// automation (`<task-notification>`, a plugin's message, a
        /// scheduled task). Every `isPlainUserPrompt` is one.
        public var isPrompt: Bool
        /// Where an earlier turn ended: Claude Code's `stop_hook_summary`
        /// row, written once that turn's `Stop` hooks finished.
        public var isTurnEnd: Bool

        public init(
            role: String, text: String = "", isPlainUserPrompt: Bool = false, mentionsBroadcast: Bool = false,
            isPrompt: Bool? = nil, isTurnEnd: Bool = false
        ) {
            self.role = role
            self.text = text
            self.isPlainUserPrompt = isPlainUserPrompt
            self.mentionsBroadcast = mentionsBroadcast
            self.isPrompt = isPrompt ?? isPlainUserPrompt
            self.isTurnEnd = isTurnEnd
        }
    }

    /// Parses Claude Code's JSONL transcript. Unknown lines, subagent sidechains,
    /// non-interactive SDK/print (`claude -p`) runs, and diagnostic request blobs
    /// are skipped.
    ///
    /// Rows Claude Code injects rather than sends as a prompt (`isMeta`, the
    /// compaction summary, transcript-only rows) are skipped too, except an
    /// `isMeta` row another session or a relay sent (`automatedMetaPrompt`),
    /// which starts a turn no person asked for. A prompt's
    /// `origin.kind`, when the row has one, says who sent it
    /// (`sentByPerson`). A message typed while a turn runs is not a user
    /// row: Claude Code records it as a `queued_command` attachment, which
    /// is read as a prompt too. Each `stop_hook_summary` row, and each
    /// `[Request interrupted by user…]` row an Esc leaves (an interrupted
    /// turn runs no `Stop` hook), becomes a turn end, so the reader can tell
    /// where this turn began.
    public static func parseTranscript(_ text: String) -> [Entry] {
        var entries: [Entry] = []
        for line in text.split(separator: "\n") {
            guard let data = line.data(using: .utf8),
                  let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  obj["isSidechain"] as? Bool != true else { continue }
            if let entrypoint = obj["entrypoint"] as? String,
               isProgrammaticEntrypoint(entrypoint) {
                continue
            }
            if obj["type"] as? String == "system", obj["subtype"] as? String == "stop_hook_summary" {
                entries.append(Entry(role: "system", isTurnEnd: true))
                continue
            }
            if obj["type"] as? String == "attachment" {
                if let entry = queuedPrompt(obj["attachment"] as? [String: Any] ?? [:]) { entries.append(entry) }
                continue
            }
            if let topType = obj["type"] as? String,
               topType != "user" && topType != "assistant" {
                continue
            }
            if obj["isCompactSummary"] as? Bool == true || obj["isVisibleInTranscriptOnly"] as? Bool == true {
                continue
            }
            if obj["isMeta"] as? Bool == true {
                if let entry = automatedMetaPrompt(obj) { entries.append(entry) }
                continue
            }
            guard let msg = obj["message"] as? [String: Any],
                  let role = msg["role"] as? String else { continue }
            let person = sentByPerson(obj)
            var entry = Entry(role: role)
            if let content = msg["content"] as? String {
                entry.text = content
                entry.isPrompt = role == "user"
                entry.isPlainUserPrompt = role == "user" && person != false && isHumanUserText(content)
                entry.mentionsBroadcast = role == "user" && isSilentUnlessExplicitPrompt(content)
            } else if let blocks = msg["content"] as? [[String: Any]] {
                var hasText = false
                var hasToolResult = false
                for block in blocks {
                    switch block["type"] as? String {
                    case "text":
                        hasText = true
                        if let t = block["text"] as? String { entry.text = t }
                    case "tool_result":
                        hasToolResult = true
                    case "tool_use":
                        if toolBroadcasts(name: block["name"] as? String ?? "", input: block["input"]) {
                            entry.mentionsBroadcast = true
                        }
                    default: break
                    }
                }
                entry.isPrompt = role == "user" && hasText && !hasToolResult
                entry.isPlainUserPrompt = entry.isPrompt && person != false && isHumanUserText(entry.text)
                if role == "user" && hasText && !hasToolResult && isSilentUnlessExplicitPrompt(entry.text) {
                    entry.mentionsBroadcast = true
                }
            }
            if role == "user", isInterruptMarker(entry.text) {
                entries.append(Entry(role: "system", isTurnEnd: true))
                continue
            }
            entries.append(entry)
        }
        return entries
    }

    /// `origin.kind` values Claude Code gives a message no person typed in
    /// this session: exactly the kinds Claude Code 2.1.331 itself frames as
    /// "non-user" (background tasks and scheduled triggers, coordinators,
    /// peers and observers, plugins, channel and Slack messages, voice calls,
    /// and its own `unclassified`). It frames `human`, `auto-continuation`
    /// (it carries on a turn the person started, such as an accepted plan)
    /// and a row with no origin as the person's. A kind not listed here (one
    /// added later) is left to the text, which reads a plain message as a
    /// person's.
    public static let automatedOriginKinds: Set<String> = [
        "task-notification", "coordinator", "channel", "peer", "slack-ping", "observer", "observer-activity",
        "plugin", "voice-call", "unclassified",
    ]

    /// `origin.kind` values Claude Code frames as the person's.
    public static let personOriginKinds: Set<String> = ["human", "auto-continuation"]

    /// Whether a row or attachment was sent by a person: true for a verified
    /// Slack turn, a person's `origin.kind`, or a queued message marked
    /// `humanTurn`; false for an automated kind or text Claude Code says
    /// nobody typed (`textNotTyped`); nil when it does not say.
    static func sentByPerson(_ obj: [String: Any]) -> Bool? {
        // Claude Code's own word that the person sent it from Slack. It
        // outranks `textNotTyped`, as in Claude Code itself: a verified Slack
        // turn is the person's even when its text was not typed here.
        if obj["verifiedSlackHumanTurn"] as? Bool == true { return true }
        if obj["textNotTyped"] as? Bool == true { return false }
        if obj["humanTurn"] as? Bool == true { return true }
        guard let kind = (obj["origin"] as? [String: Any])?["kind"] as? String else { return nil }
        if automatedOriginKinds.contains(kind) { return false }
        return personOriginKinds.contains(kind) ? true : nil
    }

    /// An `isMeta` row that starts a turn of its own: a message from another
    /// Claude session (`origin.kind: "peer"`) or a `<relay from=…>`, both of
    /// which Claude Code 2.1.33x writes as `isMeta`. It is a prompt, but no
    /// person's, so the turn it starts stays silent. Nil for every other
    /// `isMeta` row (Stop-hook feedback, a pasted image, a system reminder,
    /// a skill's text): those carry no origin or a person's, and are not
    /// prompts at all.
    static func automatedMetaPrompt(_ obj: [String: Any]) -> Entry? {
        guard let msg = obj["message"] as? [String: Any], msg["role"] as? String == "user" else { return nil }
        let text: String
        if let string = msg["content"] as? String {
            text = string
        } else if let blocks = msg["content"] as? [[String: Any]] {
            text = blocks.compactMap { $0["type"] as? String == "text" ? $0["text"] as? String : nil }.joined(separator: "\n")
        } else {
            return nil
        }
        let body = unwrappedUserText(text)
        guard sentByPerson(obj) == false || automatedTextPrefixes.contains(where: body.hasPrefix) else { return nil }
        return Entry(role: "user", text: text, isPrompt: true)
    }

    /// A `queued_command` attachment as a prompt: a person's message typed
    /// mid-turn (`commandMode: "prompt"`) or a task notification delivered
    /// into the running turn. Nil for every other attachment.
    static func queuedPrompt(_ attachment: [String: Any]) -> Entry? {
        guard attachment["type"] as? String == "queued_command" else { return nil }
        let text: String
        if let string = attachment["prompt"] as? String {
            text = string
        } else if let blocks = attachment["prompt"] as? [[String: Any]] {
            text = blocks.compactMap { $0["type"] as? String == "text" ? $0["text"] as? String : nil }.joined(separator: "\n")
        } else {
            return nil
        }
        let person = attachment["commandMode"] as? String == "prompt" && sentByPerson(attachment) != false
            && isHumanUserText(text)
        return Entry(role: "user", text: text, isPlainUserPrompt: person,
                     mentionsBroadcast: isSilentUnlessExplicitPrompt(text), isPrompt: true)
    }

    /// The row Claude Code writes when the person presses Esc mid-turn.
    static func isInterruptMarker(_ text: String) -> Bool {
        text.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("[Request interrupted by user")
    }

    /// Strips Antigravity's `<USER_REQUEST>…</USER_REQUEST>` envelope (and any
    /// trailing metadata blocks) so prompt checks see the actual user text.
    public static func unwrappedUserText(_ text: String) -> String {
        var body = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if body.hasPrefix("<USER_REQUEST>") {
            body = String(body.dropFirst("<USER_REQUEST>".count))
            if let end = body.range(of: "</USER_REQUEST>") {
                body = String(body[..<end.lowerBound])
            }
            body = body.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return body
    }

    /// True when `text` is an automated/scheduled prompt or explicitly tells
    /// the agent when (or not) to broadcast on the home speaker. When the
    /// agent finishes such a turn without calling `speaker-broadcast` itself,
    /// the Stop hook must stay silent rather than reading the reply aloud.
    public static func isSilentUnlessExplicitPrompt(_ text: String) -> Bool {
        let body = unwrappedUserText(text)
        guard !body.isEmpty else { return false }
        if body.hasPrefix("<scheduled-task") {
            return true
        }
        let lower = body.lowercased()
        if lower.hasPrefix("this is an automated ") {
            return true
        }
        if lower.contains("speaker-broadcast") {
            return true
        }
        if lower.contains("not to announce")
            || lower.contains("don't have to announce")
            || lower.contains("do not announce")
            || lower.contains("don't announce") {
            return true
        }
        return false
    }

    /// How the messages Claude Code injects on its own begin, when a row
    /// carries no `origin` to say so.
    static let automatedTextPrefixes = ["<task-notification>", "<ci-monitor-event>", "<relay from=", "<wake reason="]

    /// True when `text` is a person's prompt rather than an automated system
    /// injection (`<task-notification>`, `<scheduled-task>`) or a scheduled
    /// automation that handles its own broadcasting.
    public static func isHumanUserText(_ text: String) -> Bool {
        let body = unwrappedUserText(text)
        guard !body.isEmpty else { return false }
        if automatedTextPrefixes.contains(where: body.hasPrefix) || isSilentUnlessExplicitPrompt(body) {
            return false
        }
        return true
    }

    /// True when this `tool_use` block is the agent actually announcing
    /// something on the speakers — the Home MCP broadcast action, the
    /// `speaker-broadcast` CLI, or `VitruvianSpeaker --say`.
    ///
    /// It deliberately does NOT fire on the mere presence of those words
    /// anywhere in the tool input. A turn that edits or greps this very file
    /// passes `"speaker-broadcast"` through a shell command as *data*, and a
    /// substring match there made the hook think the reply had already been
    /// spoken, so it said nothing at all.
    static func toolBroadcasts(name: String, input: Any?) -> Bool {
        let lowerName = name.lowercased()
        let text = String(describing: input ?? "")
        // A Home MCP action call counts only when it carries the broadcast trait.
        if lowerName.contains("home_actions") || lowerName.contains("home-actions") {
            return text.contains("AssistantBroadcast")
        }
        if lowerName.contains("speaker_broadcast") || lowerName.contains("speaker-broadcast") {
            return true
        }
        guard let dict = input as? [String: Any],
              let command = dict["command"] as? String else { return false }
        return commandBroadcasts(command)
    }

    /// True when `command` *invokes* a broadcaster, rather than merely
    /// containing its name. The tool name has to sit where a command goes:
    /// start of line, or after `;`, `&`, `|`, a backtick or `$(` — never
    /// inside a quoted string. It may be run by a path, plain or quoted as
    /// one word (`'/Users/a b/…/bin/speaker-broadcast'`), as the Antigravity
    /// and OpenCode skills do.
    static func commandBroadcasts(_ command: String) -> Bool {
        func invokes(_ tool: String) -> Bool {
            let start = "(?:^|[\\n;&|`]|\\$\\()[ \\t]*"
            let plain = start + "(?:[\\w./~-]*/)?(?:[\\w .-]*\\.app/Contents/MacOS/)?\(tool)\\b"
            let quoted = start + "(['\"])(?:[^'\"\\n]*/)?\(tool)\\1"
            return command.range(of: plain, options: [.regularExpression]) != nil
                || command.range(of: quoted, options: [.regularExpression]) != nil
        }
        if invokes("speaker-broadcast") { return true }
        // The app binary does many things; only --say speaks.
        if invokes("VitruvianSpeaker") && command.range(of: "(?:^|\\s)--say(?:\\s|$)", options: .regularExpression) != nil {
            return true
        }
        return false
    }

    /// The last assistant text of the current turn (everything after the last
    /// real user prompt), or nil when there is no user prompt (e.g. a subagent
    /// or non-interactive transcript) or when the turn already spoke through a
    /// tool call — otherwise the answer would be read out twice.
    public static func textToSpeak(entries: [Entry]) -> String? {
        if case .speak(let text) = verdict(entries: entries) { return text }
        return nil
    }

    /// What the reader decided about a turn: the reply to say, or why not.
    public enum Verdict: Equatable, Sendable {
        case speak(String)
        case silent(String)
    }

    /// Decides whether the current turn is read aloud, and what.
    ///
    /// The turn is what follows the last turn end (`isTurnEnd`). It is read
    /// only when a person started it: when its first prompt is an
    /// automation's (a background task finishing, a plugin's message), it
    /// stays silent. When the entries carry no turn end, or no prompt follows
    /// the last one, the turn runs from the last person's prompt, as before.
    ///
    /// `finalReply` is the agent's own copy of the turn's last reply
    /// (Claude Code's `last_assistant_message`). It wins over the
    /// transcript, which can lag: Claude Code runs `Stop` before the turn's
    /// last message reaches the file.
    public static func verdict(entries: [Entry], finalReply: String? = nil) -> Verdict {
        // A turn end after the turn's last message is this turn's own
        // (OpenCode's context ends with an `idle` message), not the start.
        var entries = entries[...]
        while entries.last?.isTurnEnd == true { entries = entries.dropLast() }
        var turnStart: Int?
        if let lastEnd = entries.lastIndex(where: \.isTurnEnd),
           let firstPrompt = entries[(lastEnd + 1)...].firstIndex(where: \.isPrompt) {
            // The latest person's prompt: one typed mid-turn counts.
            guard let person = entries[firstPrompt...].lastIndex(where: \.isPlainUserPrompt) else {
                return .silent("turn started by an automated prompt")
            }
            turnStart = person
        } else {
            turnStart = entries.lastIndex(where: \.isPlainUserPrompt)
        }
        guard let turnStart else { return .silent("no prompt from a person") }
        let turn = entries[turnStart...]
        if turn.contains(where: \.mentionsBroadcast) { return .silent("the turn already announced or asked for quiet") }
        if let finalReply, !finalReply.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return .speak(finalReply)
        }
        let last = turn.last(where: { $0.role == "assistant" && !$0.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty })
        return last.map { .speak($0.text) } ?? .silent("no reply text in the turn")
    }

    /// Lock-file name for de-duplicating the same spoken text.
    ///
    /// Deliberately identical to the name the 1.x python hook
    /// (`stop_broadcast.py`, shipped inside the google-home skill) uses:
    /// `sha256(spoken)[:16]`, prefixed `claude_broadcast_`. A machine that
    /// still has that skill installed runs BOTH hooks on every Stop, and
    /// sharing the lock is what stops the reply being spoken twice.
    public static func dedupeKey(for spoken: String) -> String {
        let digest = SHA256.hash(data: Data(spoken.utf8)).map { String(format: "%02x", $0) }.joined()
        return "claude_broadcast_\(digest.prefix(16)).lock"
    }

    /// Directory the lock lives in. `/tmp` rather than the process's own
    /// TMPDIR, because the python hook writes there and a per-process
    /// temporary directory would never collide with it.
    public static let lockDirectory = URL(fileURLWithPath: "/tmp")

    /// True when the same text was spoken within `window` seconds;
    /// otherwise records this attempt as the time it was spoken.
    ///
    /// Check and record happen under an exclusive `flock` on the lock file,
    /// so of hooks racing on the same words (two agents, or OpenCode's two
    /// turn-end events) exactly one speaks. The file is written in place,
    /// never replaced, so every racer locks the same file.
    ///
    /// The file's modification time is when the words were last said, so a
    /// lock the legacy Python hook just wrote counts too. It is set to `now`
    /// explicitly, so a test's clock and the file agree: a test that says
    /// "a moment later" is not undone by a busy machine taking seconds.
    ///
    /// `now` is read by the caller before the lock is taken, so a hook that
    /// waited on the lock compares the moment it read before waiting. Any
    /// moment earlier than the winner's, or less than `window` after it,
    /// counts as a duplicate: racing on the same words, it stays silent.
    public static func isDuplicate(
        spoken: String, window: TimeInterval = 10, directory: URL = ClaudeStopHook.lockDirectory,
        now: Date = Date()
    ) -> Bool {
        let path = directory.appendingPathComponent(dedupeKey(for: spoken)).path
        let fd = open(path, O_RDWR | O_CREAT, 0o644)
        guard fd >= 0 else { return false }
        defer { close(fd) }
        flock(fd, LOCK_EX)
        defer { flock(fd, LOCK_UN) }
        var info = stat()
        if fstat(fd, &info) == 0, info.st_size > 0 {
            let mtime = Date(timeIntervalSince1970: TimeInterval(info.st_mtimespec.tv_sec)
                + TimeInterval(info.st_mtimespec.tv_nsec) / 1_000_000_000)
            if now.timeIntervalSince(mtime) < window { return true }
        }
        let stamp = Array(String(now.timeIntervalSince1970).utf8)
        ftruncate(fd, 0)
        _ = stamp.withUnsafeBytes { pwrite(fd, $0.baseAddress, $0.count, 0) }
        let seconds = now.timeIntervalSince1970
        let whole = floor(seconds)
        let at = timespec(tv_sec: Int(whole), tv_nsec: Int((seconds - whole) * 1_000_000_000))
        var times = [at, at] // last access, last modification
        // If this fails, the write above has already set the time to the
        // real moment of writing: what the check did before it took a clock.
        _ = futimens(fd, &times)
        return false
    }

    /// The most of a reply handed to `--announce` for rewording, so the
    /// command line stays small. The rewording reads less than this
    /// (`AnnouncementStylist.inputLimit`).
    static let detachedTextLimit = 6000

    /// Sends one announcement to a speaker; true when it was sent. The real
    /// one is an engine's `GoogleHomeClient.broadcast`; tests pass their own.
    public typealias Broadcaster = @Sendable (
        _ text: String, _ target: SpeakerDevice, _ structureId: String, _ config: SpeakerConfig
    ) async throws -> Bool

    /// `home`'s broadcast: an engine passes its own speakers.
    public static func broadcaster(for home: GoogleHomeClient) -> Broadcaster {
        { text, target, structureId, config in
            try await home.broadcast(text: text, target: target, structureId: structureId, config: config, force: false)
        }
    }

    /// The app's speakers (`VitruvianSpeakerEngine.app`'s).
    public static let googleHomeBroadcaster: Broadcaster = broadcaster(for: .shared)

    /// Entry point for `VitruvianSpeaker --claude-stop-hook`. Reads the hook JSON
    /// from `input`, speaks if appropriate, and always returns normally.
    ///
    /// A broadcast it sends itself goes into `history`. One it hands to the
    /// detached `--announce` (`launchDetached`) is recorded by that process,
    /// not here, so it is never listed twice. The de-duplication lock is in
    /// `lockDirectory`.
    @discardableResult
    public static func run(
        input: Data,
        configManager: ConfigManager? = nil,
        history: BroadcastHistory = .shared,
        lockDirectory: URL = ClaudeStopHook.lockDirectory,
        speechLockURL: URL? = nil,
        launchDetached: (@Sendable (String) -> Void)? = nil,
        broadcaster: Broadcaster = ClaudeStopHook.googleHomeBroadcaster
    ) async -> HookDecision {
        await run(
            input: input, config: { configManager ?? .shared }, history: history, lockDirectory: lockDirectory,
            speechLockURL: speechLockURL, launchDetached: launchDetached, broadcaster: broadcaster)
    }

    /// The same, with the settings asked for only once the transcript
    /// reads: reading them can write the default settings file or print a
    /// problem, which a hook run on bad input must not do.
    ///
    /// The reply comes from the payload's `last_assistant_message` when
    /// Claude Code sends it (2.1.x does): Claude Code runs `Stop` before the
    /// turn's last message is written to the transcript, so the transcript
    /// alone gave the reply before it, or nothing for a one-reply turn.
    @discardableResult
    public static func run(
        input: Data,
        config makeConfig: @MainActor @Sendable () -> ConfigManager,
        history: BroadcastHistory = .shared,
        lockDirectory: URL = ClaudeStopHook.lockDirectory,
        speechLockURL: URL? = nil,
        launchDetached: (@Sendable (String) -> Void)? = nil,
        broadcaster: Broadcaster = ClaudeStopHook.googleHomeBroadcaster,
        clock: @Sendable () -> Date = { Date() }
    ) async -> HookDecision {
        guard let payload = try? JSONSerialization.jsonObject(with: input) as? [String: Any],
              let transcriptPath = payload["transcript_path"] as? String else { return .silent("hook input unreadable") }
        guard !transcriptPath.contains("/subagents/") else { return .silent("subagent transcript") }
        let session = SessionOrigin.claudeCode(
            sessionID: payload["session_id"] as? String ?? "", transcriptPath: transcriptPath, cwd: payload["cwd"] as? String)
        let transcriptURL = URL(fileURLWithPath: transcriptPath)
        // A turn longer than the tail read is read further back until its
        // start shows; past the limit, nobody can say who started it, and
        // the reader stays silent rather than guess.
        guard let entries = AntigravityHook.readTurn(of: transcriptURL, parse: parseTranscript) else {
            return .silent("transcript unreadable")
        }
        return await speakTurn(
            entries, agent: .claudeCode, finalReply: payload["last_assistant_message"] as? String,
            session: session, config: makeConfig, history: history,
            lockDirectory: lockDirectory, speechLockURL: speechLockURL,
            launchDetached: launchDetached ?? { DetachedAnnouncement.launch(text: $0, session: session) },
            broadcaster: broadcaster, clock: clock)
    }

    /// What every agent's end-of-turn hook does once it has read the turn:
    /// speaks the last reply in `entries` for `agent`, unless the agent's
    /// switch is off, the turn already spoke through a tool, or the same
    /// words were said a moment ago (by any agent's hook). Returns what it
    /// decided, for the hook log.
    @discardableResult
    public static func speakTurn(
        _ entries: [Entry],
        agent: CodingAgent,
        finalReply: String? = nil,
        session: SessionOrigin? = nil,
        config makeConfig: @MainActor @Sendable () -> ConfigManager,
        history: BroadcastHistory = .shared,
        lockDirectory: URL = ClaudeStopHook.lockDirectory,
        speechLockURL: URL? = nil,
        launchDetached: @Sendable (String) -> Void,
        broadcaster: Broadcaster = ClaudeStopHook.googleHomeBroadcaster,
        clock: @Sendable () -> Date = { Date() }
    ) async -> HookDecision {
        let config = await MainActor.run { makeConfig().config }
        guard config.enabled else { return .silent("Vitruvian Speaker is switched off") }
        guard config.announces(agent) else { return .silent("announcing \(agent.displayName) is switched off") }
        let local = config.effectiveSpeakLocal || config.effectiveSpeakPhone
        let homeReady = config.effectiveSpeakHome && config.defaultDevice != nil && !config.structureId.isEmpty
        guard local || homeReady else { return .silent("no speaker set up") }

        let text: String
        switch verdict(entries: entries, finalReply: finalReply) {
        case .silent(let reason): return .silent(reason)
        case .speak(let reply): text = reply
        }
        let spoken = GoogleHomeClient.cleanForSpeech(text, length: config.effectiveSpeechLength)
        guard !spoken.isEmpty else { return .silent("nothing left to say once cleaned", text: text) }
        let now = clock()
        guard !isDuplicate(spoken: spoken, directory: lockDirectory, now: now) else {
            return .silent("the same words were said a moment ago", text: spoken)
        }
        if config.isSnoozed(at: now) {
            if config.effectiveSnoozeQueue {
                let forwarded = AnnouncementStylist.rewrites(config)
                    ? String(text.prefix(detachedTextLimit))
                    : spoken
                launchDetached(forwarded)
                return HookDecision(.queued, "snoozed; queued for later", text: spoken)
            }
            return .silent("snoozed", text: spoken)
        }

        // The agent stops the hook after 10 s, and this Mac speaking a
        // summary takes longer, as can rewording it in a style (up to
        // `AnnouncementStylist.worstCaseSeconds`). So then a detached copy
        // of this binary makes the whole announcement (both outputs, one
        // media pause, the rewording) and outlives the hook. A reworded
        // reply goes over whole, as written: cut to the speech length first,
        // the model would never see the rest of it.
        if AnnouncementStylist.rewrites(config) {
            launchDetached(String(text.prefix(detachedTextLimit)))
            return HookDecision(.handedOff, "rewording in a detached announcement", text: spoken)
        }
        if local {
            launchDetached(spoken)
            return HookDecision(.handedOff, "speaking on this Mac or phone in a detached announcement", text: spoken)
        }
        // When another announcement is already playing (or a home speaker is
        // still finishing its previous broadcast), never wait inside the hook
        // where the agent's 10 s timeout could kill us; hand off to detached
        // `--announce`, which queues on `SpeechLock` in its own process.
        let lease: SpeechLock.Lease?
        if let speechLockURL {
            guard let acquired = SpeechLock.tryAcquire(at: speechLockURL) else {
                launchDetached(spoken)
                return HookDecision(.handedOff, "another announcement is playing; queued in a detached announcement", text: spoken)
            }
            lease = acquired
        } else {
            lease = nil
        }
        guard let target = config.defaultDevice else {
            lease?.release()
            return .silent("no default speaker", text: spoken)
        }
        let lead = SourceLabel.lead(
            config.effectiveAnnounceSource, agent: agent, session: session, history: history.load())
        let sent = (try? await broadcaster((lead ?? "") + spoken, target, config.structureId, config)) ?? false
        let cooldown = sent ? AnnouncementTiming.seconds(for: spoken, extra: 2.0) : 0
        lease?.release(cooldownUntil: cooldown > 0 ? Date().addingTimeInterval(cooldown) : nil)
        if sent {
            _ = try? history.append(BroadcastLogItem(
                text: spoken, targetName: target.name, source: agent.displayName, session: session))
            return HookDecision(.spoke, "sent to \(target.name)", text: spoken)
        }
        return .silent("the broadcast to \(target.name) failed", text: spoken)
    }
}

/// Starts `<this program> --announce <text>` in its own session with no
/// terminal, so ending (or killing) the hook's process does not end it.
public enum DetachedAnnouncement {
    /// This process's own program: the app's `VitruvianSpeaker`, or for the
    /// extension, its `bin/tool`. Either runs `--announce` on its own
    /// engine, so the announcement is made by the side the hook ran for.
    public static var defaultExecutable: String? { Bundle.main.executablePath }

    /// Starts one program, detached: `arguments[0]` is the program itself.
    public typealias Spawner = (_ executable: String, _ arguments: [String]) -> Bool

    /// Starts `executable --announce text`. True when it started. Tests pass
    /// their own `spawn`, so nothing is started.
    @discardableResult
    public static func launch(
        text: String, agent: CodingAgent = .claudeCode, session: SessionOrigin? = nil,
        executable: String? = DetachedAnnouncement.defaultExecutable,
        spawn: Spawner = DetachedAnnouncement.spawnDetached
    ) -> Bool {
        guard let executable else { return false }
        return spawn(executable, [executable] + arguments(text: text, agent: agent, session: session))
    }

    /// `--announce <text>` for Claude Code (the form every release has
    /// used), `--announce <text> --source <agent>` for the others; then
    /// `--session <id> [--session-name <name>]` when the hook knew it.
    public static func arguments(text: String, agent: CodingAgent, session: SessionOrigin? = nil) -> [String] {
        var out = [ClaudeStopHook.announceArgument, text]
        if agent != .claudeCode { out += [BroadcastSource.flag, BroadcastSource.from(agent).rawValue] }
        return out + (session?.arguments ?? [])
    }

    /// `posix_spawn` in a session of its own, with no terminal.
    public static func spawnDetached(_ executable: String, _ strings: [String]) -> Bool {
        var attributes: posix_spawnattr_t?
        posix_spawnattr_init(&attributes)
        defer { posix_spawnattr_destroy(&attributes) }
        posix_spawnattr_setflags(&attributes, Int16(POSIX_SPAWN_SETSID))

        var actions: posix_spawn_file_actions_t?
        posix_spawn_file_actions_init(&actions)
        defer { posix_spawn_file_actions_destroy(&actions) }
        posix_spawn_file_actions_addopen(&actions, 0, "/dev/null", O_RDONLY, 0)
        posix_spawn_file_actions_addopen(&actions, 1, "/dev/null", O_WRONLY, 0)
        posix_spawn_file_actions_addopen(&actions, 2, "/dev/null", O_WRONLY, 0)

        // Typed explicitly: CI's toolchain (Xcode's Swift) could not infer the
        // element type of `map { strdup($0) } + [nil]` and failed the build;
        // the local Command Line Tools compiler accepted it.
        var argv: [UnsafeMutablePointer<CChar>?] = strings.map { strdup($0) }
        argv.append(nil)
        defer { argv.forEach { free($0) } }
        var pid = pid_t()
        return posix_spawn(&pid, executable, &actions, &attributes, argv, environ) == 0
    }
}
