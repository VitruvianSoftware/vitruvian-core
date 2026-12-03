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
        /// The turn stays quiet because of this message: on an assistant's,
        /// the agent announced through a tool itself (`toolBroadcasts`); on
        /// a prompt, the person asked for quiet (`quietWords`).
        public var mentionsBroadcast: Bool
        /// A prompt that starts a turn, whoever sent it: a person, or an
        /// automation (`<task-notification>`, a plugin's message, a
        /// scheduled task). Every `isPlainUserPrompt` is one.
        public var isPrompt: Bool
        /// Where an earlier turn ended: Claude Code's `stop_hook_summary`
        /// row, written once that turn's `Stop` hooks finished.
        public var isTurnEnd: Bool
        /// A message the system sends to wake the model again inside the
        /// same turn (Antigravity: a background task or subagent reporting
        /// back). It starts a new run of the model, but no new turn: what the
        /// model said before it is already said.
        public var isWake: Bool
        /// What names this message, when the transcript has such a thing
        /// (Claude Code's `uuid`, Antigravity's step number). Two turns with
        /// the same words have different ones.
        public var id: String?
        /// The call that announced, for the hook log: the command, or the
        /// tool's name.
        public var broadcastCall: String?
        /// The subagents this message reports on (Claude Code's
        /// `toolUseResult.agentId`). What they ran is in transcripts of their
        /// own, which `withSubagentBroadcasts` reads.
        public var subagents: [String]
        /// When the message was written, when the transcript says (Claude
        /// Code's `timestamp`, OpenCode's `time.created`).
        public var time: Date?
        /// The announcement was read from a shell command's text
        /// (`commandBroadcasts`), not from a tool that only announces. Where a
        /// session's own record can say (`SessionBroadcastRecord`), that
        /// record is believed instead.
        public var broadcastByCommand: Bool

        public init(
            role: String, text: String = "", isPlainUserPrompt: Bool = false, mentionsBroadcast: Bool = false,
            isPrompt: Bool? = nil, isTurnEnd: Bool = false, isWake: Bool = false, id: String? = nil,
            broadcastCall: String? = nil, subagents: [String] = [], time: Date? = nil, broadcastByCommand: Bool = false
        ) {
            self.role = role
            self.text = text
            self.isPlainUserPrompt = isPlainUserPrompt
            self.mentionsBroadcast = mentionsBroadcast
            self.isPrompt = isPrompt ?? isPlainUserPrompt
            self.isTurnEnd = isTurnEnd
            self.isWake = isWake
            self.id = id
            self.broadcastCall = broadcastCall
            self.subagents = subagents
            self.time = time
            self.broadcastByCommand = broadcastByCommand
        }
    }

    /// A transcript's time: ISO 8601 text, or a number of seconds (or of
    /// milliseconds, when it is that large).
    static func transcriptTime(_ value: Any?) -> Date? {
        if let number = value as? Double { return Date(timeIntervalSince1970: number > 1e11 ? number / 1000 : number) }
        guard let text = value as? String else { return nil }
        let format = ISO8601DateFormatter()
        format.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = format.date(from: text) { return date }
        format.formatOptions = [.withInternetDateTime]
        return format.date(from: text)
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
            var entry = Entry(role: role, id: obj["uuid"] as? String, time: transcriptTime(obj["timestamp"]))
            if let content = msg["content"] as? String {
                entry.text = content
                entry.isPrompt = role == "user"
                entry.isPlainUserPrompt = role == "user" && person != false && isHumanUserText(content)
                entry.mentionsBroadcast = role == "user" && isSilentUnlessExplicitPrompt(content)
            } else if let blocks = msg["content"] as? [[String: Any]] {
                // A person's prompt is all of its text blocks, read together:
                // Claude Code adds `<system-reminder>` blocks around it, which
                // are not the person's words and say nothing of who sent it.
                // An assistant's reply is its last text block.
                var texts: [String] = []
                var hasToolResult = false
                for block in blocks {
                    switch block["type"] as? String {
                    case "text":
                        if let t = block["text"] as? String, role != "user" || !isReminderBlock(t) { texts.append(t) }
                    case "tool_result":
                        hasToolResult = true
                    case "tool_use":
                        let name = block["name"] as? String ?? ""
                        if toolBroadcasts(name: name, input: block["input"]) {
                            entry.mentionsBroadcast = true
                            entry.broadcastCall = callDescription(name: name, input: block["input"])
                            entry.broadcastByCommand = isCommandCall(name: name, input: block["input"])
                        }
                    default: break
                    }
                }
                if role == "user", let agent = (obj["toolUseResult"] as? [String: Any])?["agentId"] as? String, !agent.isEmpty {
                    entry.subagents = [agent]
                }
                let hasText = !texts.isEmpty
                entry.text = role == "user" ? texts.joined(separator: "\n") : texts.last ?? ""
                entry.isPrompt = role == "user" && hasText && !hasToolResult
                entry.isPlainUserPrompt = entry.isPrompt && person != false && isHumanUserText(entry.text)
                if entry.isPrompt && isSilentUnlessExplicitPrompt(entry.text) {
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

    /// True when a text block is one of the `<system-reminder>` blocks Claude
    /// Code adds to a prompt: not the person's words.
    static func isReminderBlock(_ text: String) -> Bool {
        text.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("<system-reminder>")
    }

    /// A prompt's own words: the Antigravity envelope off, and every
    /// `<system-reminder>…</system-reminder>` taken out of the text.
    static func promptBody(_ text: String) -> String {
        var body = unwrappedUserText(text)
        while let open = body.range(of: "<system-reminder>") {
            if let close = body.range(of: "</system-reminder>", range: open.upperBound..<body.endIndex) {
                body.removeSubrange(open.lowerBound..<close.upperBound)
            } else {
                body.removeSubrange(open.lowerBound..<body.endIndex)
            }
        }
        return body.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// What a person quoted or pasted rather than wrote: fenced code, and
    /// lines that begin with `>`. Words in them are not instructions.
    static func withoutQuotedText(_ body: String) -> String {
        var out = ""
        var fenced = false
        for line in body.split(separator: "\n", omittingEmptySubsequences: false) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") { fenced.toggle(); continue }
            if fenced || trimmed.hasPrefix(">") { continue }
            out += line + "\n"
        }
        return out
    }

    /// The words in a prompt that ask for no speech. Only that is read from
    /// a prompt: an order to announce is not, since whether the agent did is
    /// in the transcript (`toolBroadcasts`). The person asking for quiet
    /// leaves nothing there to see, so for that the prompt is all there is.
    ///
    /// - "don't announce" and its kin (`do not`, `dont`, `don't have to`,
    ///   `no need to`, `not to`);
    /// - an order *not* to run `speaker-broadcast`;
    /// - "stay quiet", "keep quiet", "be silent", "no speech", said as an
    ///   order;
    /// - "don't read it out", "do not read this aloud".
    ///
    /// A request to announce on a condition is *not* quiet: "only announce
    /// when the tests finish", "announce only if it fails", "if anything is
    /// down, run speaker-broadcast", "don't announce unless it fails". The
    /// hook cannot tell whether the condition was met. When it was, the agent
    /// announces and the hook stays silent for that (`analyze`); when the
    /// agent made no announcement, either the condition was not met or the
    /// agent forgot, and reading the reply is the safer default: a needed
    /// reply is never lost silently, and the cost of the other case is one
    /// reply heard that was not needed. Automated runs, where an all-green
    /// reply read aloud would recur, start with `<scheduled-task` or "This is
    /// an automated" and stay quiet on that alone (`quietWords`).
    ///
    /// A person talking *about* the command ("why did speaker-broadcast print
    /// the wrong room?", "how do I use speaker-broadcast?"), or about quiet
    /// things ("why do the fans stay quiet?"), matches none.
    private static let quietPatterns: [NSRegularExpression] = ([
        "\\b(?:(?:do\\s+not|don'?t)\\s+(?:(?:have|need)\\s+to\\s+)?|not\\s+to\\s+|no\\s+need\\s+to\\s+)announce",
        "\\b(?:do\\s+not|don'?t|not\\s+to)\\s+(?:ever\\s+)?(?:(?:run|use|call|invoke|execute|trigger|send)\\s+)?(?:the\\s+)?"
            + "[`'\"]?(?:[\\w./~-]*/)?speaker-broadcast",
        "(?:^|[.!?;,:\\n]|\\b(?:please|and|just|then))\\s*(?:please\\s+)?(?:(?:stay|keep|be)\\s+(?:quiet|silent)|no\\s+speech)\\b",
        "\\b(?:do\\s+not|don'?t)\\s+read\\s+(?:(?:it|this|that|them|the\\s+\\w+)\\s+)?(?:out\\b|aloud\\b)",
    ] as [String]).map { try! NSRegularExpression(pattern: $0, options: [.caseInsensitive, .anchorsMatchLines]) }

    /// After a "don't announce", the words that make it conditional ("…
    /// unless it fails", "… except when the deploy breaks"): not quiet.
    private static let exception = try! NSRegularExpression(
        pattern: "^[^.!?;\\n]*\\b(?:unless|except|but\\s+(?:if|when)|only\\s+(?:if|when))\\b", options: [.caseInsensitive])

    /// Curly apostrophes as straight ones: macOS types `’` for `'`.
    static func straightApostrophes(_ text: String) -> String {
        text.replacingOccurrences(of: "[\u{2018}\u{2019}\u{02BC}\u{2032}]", with: "'", options: .regularExpression)
    }

    /// The words in `text` that make a turn quiet: an automation's prompt,
    /// or a request for quiet (`quietPatterns`). Nil when there are none.
    /// The string is a short stretch of the prompt around them, for the log.
    public static func quietWords(in text: String) -> String? {
        let body = promptBody(text)
        guard !body.isEmpty else { return nil }
        if body.hasPrefix("<scheduled-task") { return body }
        if body.lowercased().hasPrefix("this is an automated ") { return body }
        let own = straightApostrophes(withoutQuotedText(body))
        var found: Range<String.Index>?
        for pattern in quietPatterns {
            for match in pattern.matches(in: own, range: NSRange(own.startIndex..., in: own)) {
                guard let range = Range(match.range, in: own) else { continue }
                let rest = String(own[range.upperBound...])
                if exception.firstMatch(in: rest, range: NSRange(rest.startIndex..., in: rest)) != nil { continue }
                if found.map({ range.lowerBound < $0.lowerBound }) ?? true { found = range }
                break
            }
        }
        guard let found else { return nil }
        let from = own.index(found.lowerBound, offsetBy: -30, limitedBy: own.startIndex) ?? own.startIndex
        let to = own.index(found.upperBound, offsetBy: 40, limitedBy: own.endIndex) ?? own.endIndex
        return String(own[from..<to]).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// True when `text` is an automated/scheduled prompt or asks for quiet
    /// (`quietWords`): the Stop hook stays silent for that turn. A prompt
    /// that asks the agent to announce is not one: the agent's own call, when
    /// it makes one, silences the turn (`analyze`), and when it makes none
    /// the reply is read, so it is heard once, not twice and not never.
    public static func isSilentUnlessExplicitPrompt(_ text: String) -> Bool {
        quietWords(in: text) != nil
    }

    /// How the messages Claude Code injects on its own begin, when a row
    /// carries no `origin` to say so.
    static let automatedTextPrefixes = ["<task-notification>", "<ci-monitor-event>", "<relay from=", "<wake reason="]

    /// True when `text` is a person's prompt rather than an automated system
    /// injection (`<task-notification>`, `<scheduled-task>`) or a scheduled
    /// automation that handles its own broadcasting.
    public static func isHumanUserText(_ text: String) -> Bool {
        let body = promptBody(text)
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

    /// True when `toolBroadcasts` judged this call by its shell command's
    /// text, not by a tool that only announces (the Home MCP's broadcast, a
    /// `speaker_broadcast` tool).
    static func isCommandCall(name: String, input: Any?) -> Bool {
        let lowerName = name.lowercased()
        if lowerName.contains("home_actions") || lowerName.contains("home-actions")
            || lowerName.contains("speaker_broadcast") || lowerName.contains("speaker-broadcast") { return false }
        return (input as? [String: Any])?["command"] is String
    }

    /// The call in a log line: the command an agent ran, or the tool's name.
    static func callDescription(name: String, input: Any?) -> String {
        if let command = (input as? [String: Any])?["command"] as? String, !command.isEmpty { return command }
        return name
    }

    /// Where a simple command starts, at the head of one of
    /// `commandSegments`: past any `(` or `{` that opens a group there.
    private static let segmentStart = "^[ \\t]*(?:[({][ \\t]*)*"

    /// Words that run the word after them as a command, so the command
    /// still starts after them: shell keywords (`then`, `do`, `if`), wrappers
    /// (`nohup`, `timeout 20`, `env`, `sudo -u x`, `doas`, `xargs -0`) with
    /// their options, and `NAME=value` settings.
    private static let commandPrefixes = "(?:(?:then|do|else|elif|if|while|until|!|time|nohup|exec|command|builtin"
        + "|caffeinate(?:[ \\t]+-\\w+)*|env(?:[ \\t]+-\\w+)*|g?timeout(?:[ \\t]+-\\S+)*[ \\t]+[\\d.]+[smhd]?"
        + "|sudo(?:[ \\t]+(?:-[uUgCDhprtT][ \\t]*[^ \\t-][^ \\t]*|-[AbEHiKklnPSsVv]+|--[\\w-]+(?:=[^ \\t]+)?|--))*"
        + "|doas(?:[ \\t]+(?:-[uC][ \\t]*[^ \\t-][^ \\t]*|-[ns]+|--))*"
        + "|xargs(?:[ \\t]+(?:-[0rtpxo]+|-[IJLnPsEdR][ \\t]*[^ \\t]+|--[\\w-]+(?:=[^ \\t]+)?|--))*"
        + "|nice(?:[ \\t]+(?:-n[ \\t]*-?\\d+|-\\d+|--adjustment=-?\\d+|--))*"
        + "|ionice(?:[ \\t]+(?:-[cnp][ \\t]*\\d+|-t|--))*"
        + "|stdbuf(?:[ \\t]+(?:-[ioe][ \\t]*[^ \\t]+|--(?:input|output|error)=[^ \\t]+|--))*"
        + "|watch(?:[ \\t]+(?:-n[ \\t]*[\\d.]+|-[bcdegprtx]+|--[\\w-]+(?:=[^ \\t]+)?|--))*"
        + "|chrt(?:[ \\t]+-[a-zA-Z]+)*(?:[ \\t]+\\d+)?"
        + "|taskset(?:[ \\t]+-[a-zA-Z]+)*[ \\t]+[\\da-fA-Fx,-]+"
        + "|\\w+=(?:'[^'\\n]*'|\"[^\"\\n]*\"|[^\\s;&|'\"]*))[ \\t]+)*"

    /// A shell, at the head of a command (`bash`, `/bin/sh`, `zsh`).
    private static let shellName = "(?:[\\w./~-]*/)?(?:ba|z|da|k)?sh"

    /// A shell that runs what it reads on standard input: no script file and
    /// no `-c` string, or `-s` (`bash`, `sh -s`, `bash -s arg`, `zsh -e`).
    private static let stdinShell = segmentStart + commandPrefixes + shellName
        + "(?:[ \\t]+-[a-bd-zA-Z]+)*(?:[ \\t]+-[a-bd-zA-Z]*s[a-bd-zA-Z]*(?:[ \\t].*)?)?[ \\t]*$"

    static func readsScriptFromStdin(_ segment: String) -> Bool {
        segment.range(of: stdinShell, options: .regularExpression) != nil
    }

    /// A shell given a command string (`bash -lc '…'`, `sh -c "…"`,
    /// `script -qc '…' /dev/null`): the string is commands too.
    private static let shellString = try! NSRegularExpression(
        pattern: segmentStart + commandPrefixes + "(?:" + shellName + "|(?:[\\w./~-]*/)?script)" + "(?:[ \\t]+-[a-zA-Z]+)*?[ \\t]+-[a-zA-Z]*c[a-zA-Z]*"
            + "[ \\t]+(?:'([^']*)'|\"((?:[^\"\\\\]|\\\\.)*)\")")

    /// True when `command` *invokes* a broadcaster, rather than merely
    /// containing its name. The tool name has to head one of the command's
    /// simple commands (`commandSegments`), past any group's `(` or `{` and
    /// any `then`, `do`, `nohup`, `timeout 20`, `env` or `NAME=value`. Text
    /// in quotes is never split into commands, so a commit message that says
    /// "a; speaker-broadcast …" is not a call, unless the string is one a
    /// shell is told to run (`bash -lc '…'`). It may be run by a path, plain
    /// or quoted as one word (`'/Users/a b/…/bin/speaker-broadcast'`), as the
    /// Antigravity and OpenCode skills do.
    static func commandBroadcasts(_ command: String) -> Bool {
        commandSegments(command).contains(where: segmentBroadcasts)
    }

    private static func segmentBroadcasts(_ segment: String) -> Bool {
        func invokes(_ tool: String) -> Bool {
            let start = segmentStart + commandPrefixes
            let plain = start + "(?:[\\w./~-]*/)?(?:[\\w .-]*\\.app/Contents/MacOS/)?\(tool)\\b"
            let quoted = start + "(['\"])(?:[^'\"\\n]*/)?\(tool)\\1"
            return segment.range(of: plain, options: [.regularExpression]) != nil
                || segment.range(of: quoted, options: [.regularExpression]) != nil
        }
        if invokes("speaker-broadcast") { return true }
        // The app binary does many things; only --say speaks.
        if invokes("VitruvianSpeaker") && segment.range(of: "(?:^|\\s)--say(?:\\s|$)", options: .regularExpression) != nil {
            return true
        }
        // `eval` runs its arguments, joined, as a command line.
        if let range = segment.range(of: segmentStart + commandPrefixes + "eval(?:[ \\t]+|$)", options: .regularExpression),
           commandBroadcasts(unquoted(String(segment[range.upperBound...]))) {
            return true
        }
        guard let match = shellString.firstMatch(in: segment, range: NSRange(segment.startIndex..., in: segment)) else {
            return false
        }
        if let single = Range(match.range(at: 1), in: segment) { return commandBroadcasts(String(segment[single])) }
        if let double = Range(match.range(at: 2), in: segment) {
            return commandBroadcasts(segment[double].replacingOccurrences(of: "\\\\(.)", with: "$1", options: .regularExpression))
        }
        return false
    }

    /// `words` as the shell hands them on: quotes taken off (what is inside
    /// single quotes kept as is), backslash escapes resolved.
    static func unquoted(_ words: String) -> String {
        var out = ""
        var quote: Character?
        var chars = words.makeIterator()
        while let c = chars.next() {
            switch (quote, c) {
            case (nil, "'"), (nil, "\""): quote = c
            case ("'", "'"), ("\"", "\""): quote = nil
            case (nil, "\\"), ("\"", "\\"): if let next = chars.next() { out.append(next) }
            default: out.append(c)
            }
        }
        return out
    }

    /// The text an `echo` or `printf` stage prints, as a script it pipes to a
    /// shell: quotes off, `\n` as a line break. Nil for any other command.
    private static func printedScript(_ segment: String) -> String? {
        guard let range = segment.range(of: segmentStart + "(?:echo|printf)(?:[ \\t]+-[neE]+)*(?:[ \\t]+|$)",
                                        options: .regularExpression) else { return nil }
        return String(segment[range.upperBound...])
            .replacingOccurrences(of: "\\n", with: "\n")
            .split(separator: "\n", omittingEmptySubsequences: false).map { unquoted(String($0)) }.joined(separator: "\n")
    }

    /// The simple commands in a shell command line, split where the shell
    /// splits them: at `;`, `&`, `|` and line breaks, and where a `$(…)` or
    /// backtick substitution starts. Only outside quotes: a quoted string is
    /// one word of text, whatever it says. A substitution inside double
    /// quotes (`"$(speaker-broadcast hi)"`) still runs, so it is split out.
    /// A `#` comment is skipped, and so is a here-document's body, unless the
    /// here-document feeds a shell, directly (`bash <<'EOF'`) or through a
    /// pipeline (`cat <<EOF | bash`), where it is code. So is what an `echo`
    /// or `printf` pipes into a shell (`echo '…' | sh`).
    /// Unbalanced quotes leave the rest as text: at worst a reply is read
    /// twice, never lost.
    static func commandSegments(_ command: String) -> [String] {
        enum Quote { case none, single, double }
        let chars = Array(command)
        var segments: [String] = []
        var current = ""
        var quote = Quote.none
        // Inside a substitution: the quoting to go back to, and what closes it.
        var open: [(back: Quote, closer: Character)] = []
        var heredocs: [(delimiter: String, stripTabs: Bool, code: Bool, segment: Int)] = []
        // Segments that read the one before them through a `|`.
        var piped = Set<Int>()
        func cut() {
            segments.append(current)
            current = ""
        }
        // True when a stage after segment `from`, in its pipeline, is a shell
        // reading its script from standard input.
        func feedsAShell(_ from: Int) -> Bool {
            var k = from + 1
            while piped.contains(k), k < segments.count {
                if readsScriptFromStdin(segments[k]) { return true }
                k += 1
            }
            return false
        }
        func atWordStart() -> Bool {
            guard let last = current.last else { return true }
            return last == " " || last == "\t" || ";&|()".contains(last)
        }
        var i = 0
        while i < chars.count {
            let c = chars[i]
            let next: Character? = i + 1 < chars.count ? chars[i + 1] : nil
            if quote == .single {
                current.append(c)
                if c == "'" { quote = .none }
                i += 1
                continue
            }
            if quote == .double {
                if c == "\\", let next {
                    current.append(c); current.append(next); i += 2
                } else if c == "\"" {
                    current.append(c); quote = .none; i += 1
                } else if c == "$", next == "(" {
                    open.append((.double, ")")); quote = .none; cut(); i += 2
                } else if c == "`" {
                    open.append((.double, "`")); quote = .none; cut(); i += 1
                } else {
                    current.append(c); i += 1
                }
                continue
            }
            if let top = open.last, c == top.closer {
                open.removeLast()
                quote = top.back
                current.append(c)
                i += 1
                continue
            }
            switch c {
            case "\\":
                current.append(c)
                if let next { current.append(next) }
                i += 2
            case "'":
                quote = .single; current.append(c); i += 1
            case "\"":
                quote = .double; current.append(c); i += 1
            case "#" where atWordStart():
                while i < chars.count, chars[i] != "\n" { i += 1 }
            case "$" where next == "(":
                open.append((.none, ")")); cut(); i += 2
            case "`":
                open.append((.none, "`")); cut(); i += 1
            case "<" where next == "<" && (i == 0 || chars[i - 1] != "<") && (i + 2 >= chars.count || chars[i + 2] != "<"):
                // A here-document: `<<WORD`, `<<-WORD`, `<<'WORD'`, `<<"WORD"`.
                var j = i + 2
                let stripTabs = j < chars.count && chars[j] == "-"
                if stripTabs { j += 1 }
                while j < chars.count, chars[j] == " " || chars[j] == "\t" { j += 1 }
                var word = ""
                while j < chars.count, !" \t\n;&|<>()".contains(chars[j]) {
                    if !"'\"\\".contains(chars[j]) { word.append(chars[j]) }
                    j += 1
                }
                let fedToShell = readsScriptFromStdin(current)
                // A delimiter is a name (`EOF`, `'END'`), not a number: `$((1 << 2))` is a shift.
                if let first = word.first, first.isLetter || first == "_" {
                    heredocs.append((word, stripTabs, fedToShell, segments.count))
                }
                current += String(chars[i..<j])
                i = j
            case "|" where next == "|":
                cut(); i += 2
            case "|":
                cut(); piped.insert(segments.count); i += 1
            case ";", "&":
                cut(); i += 1
            case "\n":
                cut(); i += 1
                for doc in heredocs {
                    var body: [String] = []
                    while i < chars.count {
                        var end = i
                        while end < chars.count, chars[end] != "\n" { end += 1 }
                        let line = String(chars[i..<end])
                        i = min(end + 1, chars.count)
                        let bare = doc.stripTabs ? String(line.drop(while: { $0 == "\t" })) : line
                        if bare == doc.delimiter { break }
                        body.append(line)
                    }
                    if doc.code || feedsAShell(doc.segment) { segments += commandSegments(body.joined(separator: "\n")) }
                }
                heredocs.removeAll()
            default:
                current.append(c); i += 1
            }
        }
        cut()
        for (index, segment) in segments.enumerated() where feedsAShell(index) {
            if let script = printedScript(segment) { segments += commandSegments(script) }
        }
        return segments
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
        analyze(entries: entries, finalReply: finalReply).verdict
    }

    /// What `verdict` decided, with what it decided on.
    public struct Analysis: Equatable, Sendable {
        public var verdict: Verdict
        /// The words the decision rests on, for the hook log: the prompt that
        /// started an automated turn, the words that asked for quiet, or the
        /// prompt a turn with no reply was for. Empty when a reply is spoken.
        public var subject: String
        /// Names this turn (and, in a turn the system woke again, this run
        /// of the model), so the same words said in another turn are not
        /// taken for a repeat. Empty when there is no turn.
        public var turn: String
    }

    /// `verdict`, plus what it rests on (see `Analysis`).
    public static func analyze(entries: [Entry], finalReply: String? = nil) -> Analysis {
        // A turn end after the turn's last message is this turn's own
        // (OpenCode's context ends with an `idle` message), not the start.
        var entries = entries[...]
        while entries.last?.isTurnEnd == true { entries = entries.dropLast() }
        func silent(_ reason: String, _ subject: String = "") -> Analysis {
            Analysis(verdict: .silent(reason), subject: subject, turn: "")
        }
        var turnStart: Int?
        if let lastEnd = entries.lastIndex(where: \.isTurnEnd),
           let firstPrompt = entries[(lastEnd + 1)...].firstIndex(where: \.isPrompt) {
            // The latest person's prompt: one typed mid-turn counts.
            guard let person = entries[firstPrompt...].lastIndex(where: \.isPlainUserPrompt) else {
                return silent("turn started by an automated prompt", entries[firstPrompt].text)
            }
            turnStart = person
        } else {
            turnStart = entries.lastIndex(where: \.isPlainUserPrompt)
        }
        guard let turnStart else {
            // A prompt that asks for quiet is no person's prompt to read from
            // (`isHumanUserText`), so the log shows the words that asked.
            let last = entries.last(where: \.isPrompt)?.text ?? ""
            return silent("no prompt from a person", quietWords(in: last) ?? last)
        }
        let prompt = entries[turnStart]
        let turn = entries[turnStart...]
        // Decided on what happened, not on how the prompt was worded: the
        // agent's own announcement (a tool call in this turn) means the
        // person already heard it. A prompt in the turn that asked for
        // quiet is the other reason; nothing in a transcript shows that.
        if let asked = turn.first(where: \.mentionsBroadcast) {
            if asked.role == "user" {
                return silent("a prompt in the turn asked for quiet", quietWords(in: asked.text) ?? asked.text)
            }
            let call = asked.broadcastCall ?? asked.text
            return silent("the agent already announced this turn", call.isEmpty ? prompt.text : call)
        }
        // The model can be woken again inside a turn (a background task
        // reporting back). Only what it said since the last wake is news.
        let wake = turn.lastIndex(where: \.isWake)
        let run = wake.map { turn[$0...] } ?? turn
        var identity = turnIdentity(entries: entries, start: turnStart)
        if let wake { identity += "|" + (entries[wake].id ?? shortHash(entries[wake].text)) }
        if let finalReply, !finalReply.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return Analysis(verdict: .speak(finalReply), subject: "", turn: identity)
        }
        if let last = run.last(where: { $0.role == "assistant" && !$0.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }) {
            return Analysis(verdict: .speak(last.text), subject: "", turn: identity)
        }
        let reason = wake == nil ? "no reply text in the turn" : "nothing new said since a background task woke the model"
        return Analysis(verdict: .silent(reason), subject: prompt.text, turn: identity)
    }

    /// Where the turn `analyze` reads starts: the index of its person's
    /// prompt, or nil when no person started it.
    static func turnStartIndex(_ all: [Entry]) -> Int? {
        var entries = all[...]
        while entries.last?.isTurnEnd == true { entries = entries.dropLast() }
        if let lastEnd = entries.lastIndex(where: \.isTurnEnd),
           let firstPrompt = entries[(lastEnd + 1)...].firstIndex(where: \.isPrompt) {
            return entries[firstPrompt...].lastIndex(where: \.isPlainUserPrompt)
        }
        return entries.lastIndex(where: \.isPlainUserPrompt)
    }

    /// `entries`, judged by the session's own record where it can say: when
    /// the hook knows the session and when its turn started, whether the
    /// agent announced is what `speaker-broadcast` recorded for that session
    /// since then (`SessionBroadcastRecord`), not what its commands looked
    /// like. A recorded announcement is marked at the turn's start; calls
    /// read from command text are not counted, since a call that said
    /// nothing (suppressed in a subagent, or failed) leaves no record, and a
    /// wrapper no reader knows still does. Tools that only announce (the
    /// Home MCP's broadcast) still count. Where the record cannot say (no
    /// session, or no time on the prompt: Antigravity's transcript has
    /// none), the command reader is all there is.
    static func withRecordedBroadcasts(_ entries: [Entry], session: String?, record: SessionBroadcastRecord?) -> [Entry] {
        guard let session, !session.isEmpty, let record, let start = turnStartIndex(entries) else { return entries }
        // From the turn's first prompt, when a turn end shows where it began:
        // a prompt typed mid-turn does not move the start.
        var since = entries[start].time
        if let lastEnd = entries[..<start].lastIndex(where: \.isTurnEnd),
           let first = entries[(lastEnd + 1)...start].first(where: { $0.isPrompt && $0.time != nil }) {
            since = first.time
        }
        guard let since else { return entries }
        var out = entries.map { entry -> Entry in
            guard entry.role == "assistant", entry.mentionsBroadcast, entry.broadcastByCommand else { return entry }
            var unmarked = entry
            unmarked.mentionsBroadcast = false
            return unmarked
        }
        if let said = record.lastAnnouncement(session: session, since: since) {
            let time = ISO8601DateFormatter().string(from: said)
            out.insert(Entry(role: "assistant", mentionsBroadcast: true,
                             broadcastCall: "speaker-broadcast recorded for this session at \(time)"), at: start + 1)
        }
        return out
    }

    /// The first eight bytes of the SHA-256 of `text`, in hex.
    static func shortHash(_ text: String) -> String {
        SHA256.hash(data: Data(text.utf8)).prefix(8).map { String(format: "%02x", $0) }.joined()
    }

    /// What names the turn that starts at `start`: the prompt's own id when
    /// the transcript has one, else its words and how many turns ended
    /// before it.
    static func turnIdentity(entries: ArraySlice<Entry>, start: Int) -> String {
        if let id = entries[start].id, !id.isEmpty { return id }
        let earlier = entries[..<start].filter(\.isTurnEnd).count
        return "\(earlier):" + shortHash(entries[start].text)
    }

    /// Lock-file name the 1.x python hook (`stop_broadcast.py`, shipped inside
    /// the google-home skill) uses: `sha256(spoken)[:16]`, prefixed
    /// `claude_broadcast_`. A machine that still has that skill installed
    /// runs BOTH hooks on every Stop. We leave this lock behind after we
    /// speak (`SaidLedger.Claim.commit`) and honour one it left
    /// (`legacyLockHeld`), so the reply is not spoken twice.
    public static func dedupeKey(for spoken: String) -> String {
        let digest = SHA256.hash(data: Data(spoken.utf8)).map { String(format: "%02x", $0) }.joined()
        return "claude_broadcast_\(digest.prefix(16)).lock"
    }

    /// Directory the lock lives in. `/tmp` rather than the process's own
    /// TMPDIR, because the python hook writes there and a per-process
    /// temporary directory would never collide with it.
    public static let lockDirectory = URL(fileURLWithPath: "/tmp")

    /// What this app writes into the legacy lock, so it can tell its own
    /// lock from the python hook's.
    static let legacyLockMarker = "vitruvian-speaker"

    /// True when the python hook locked on these words within `window`
    /// seconds, so it is speaking them. Only reads: the lock is the python
    /// hook's, and one this app left (marked) is not a reason to stay quiet,
    /// since the ledger already says whether a turn's reply was said.
    /// `now` is the hook's clock, so a test's moment and the window agree.
    public static func legacyLockHeld(
        spoken: String, window: TimeInterval = 10, directory: URL = ClaudeStopHook.lockDirectory, now: Date = Date()
    ) -> Bool {
        let url = directory.appendingPathComponent(dedupeKey(for: spoken))
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: url.path),
              let modified = attributes[.modificationDate] as? Date,
              now.timeIntervalSince(modified) < window,
              let content = try? String(contentsOf: url, encoding: .utf8), !content.isEmpty else { return false }
        return !content.hasPrefix(legacyLockMarker)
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
        guard let read = AntigravityHook.readTurn(of: transcriptURL, parse: parseTranscript) else {
            return .silent("transcript unreadable")
        }
        let entries = withSubagentBroadcasts(read, transcript: transcriptURL)
        return await speakTurn(
            entries, agent: .claudeCode, finalReply: payload["last_assistant_message"] as? String,
            session: session, config: makeConfig, history: history,
            lockDirectory: lockDirectory, speechLockURL: speechLockURL,
            launchDetached: launchDetached ?? { DetachedAnnouncement.launch(text: $0, session: session) },
            broadcaster: broadcaster, clock: clock)
    }

    /// The most of one subagent's transcript read for its tool calls.
    static let subagentTailBytes = 8 << 20

    /// `entries`, with a broadcast marked after each report from a subagent
    /// of this turn that announced. Claude Code (2.1.x) writes what a
    /// subagent ran to `<session>/subagents/agent-<id>.jsonl`, never to the
    /// session's own transcript, so its `speaker-broadcast` would otherwise go
    /// unseen and the reply be heard a second time. Only reports after the
    /// last turn end are looked at: the earlier turns are already decided.
    static func withSubagentBroadcasts(_ entries: [Entry], transcript: URL) -> [Entry] {
        let folder = transcript.deletingPathExtension().appendingPathComponent("subagents", isDirectory: true)
        let from = (entries.lastIndex(where: \.isTurnEnd) ?? -1) + 1
        guard entries[from...].contains(where: { !$0.subagents.isEmpty }) else { return entries }
        var out = Array(entries[..<from])
        for entry in entries[from...] {
            out.append(entry)
            for id in entry.subagents where !id.contains("/") {
                if let call = subagentBroadcastCall(folder.appendingPathComponent("agent-\(id).jsonl")) {
                    out.append(Entry(
                        role: "assistant", mentionsBroadcast: true, broadcastCall: "subagent \(id): \(call)", broadcastByCommand: true))
                }
            }
        }
        return out
    }

    /// The first call in a subagent's transcript that announced (as
    /// `toolBroadcasts` judges), described for the log; nil when none did or
    /// the file cannot be read.
    static func subagentBroadcastCall(_ url: URL) -> String? {
        guard let text = AntigravityHook.readTail(of: url, bytes: subagentTailBytes) else { return nil }
        for line in text.split(separator: "\n") {
            guard let data = line.data(using: .utf8),
                  let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let msg = obj["message"] as? [String: Any], msg["role"] as? String == "assistant",
                  let blocks = msg["content"] as? [[String: Any]] else { continue }
            for block in blocks where block["type"] as? String == "tool_use" {
                let name = block["name"] as? String ?? ""
                if toolBroadcasts(name: name, input: block["input"]) { return callDescription(name: name, input: block["input"]) }
            }
        }
        return nil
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
        let (config, settingsURL) = await MainActor.run { () -> (SpeakerConfig, URL) in
            let manager = makeConfig()
            return (manager.config, manager.settingsURL)
        }
        let entries = withRecordedBroadcasts(
            entries, session: session?.id, record: SessionBroadcastRecord(url: SessionBroadcastRecord.url(beside: settingsURL)))
        guard config.enabled else { return .silent("Vitruvian Speaker is switched off") }
        guard config.announces(agent) else { return .silent("announcing \(agent.displayName) is switched off") }
        let local = config.effectiveSpeakLocal || config.effectiveSpeakPhone
        let homeReady = config.effectiveSpeakHome && config.defaultDevice != nil && !config.structureId.isEmpty
        guard local || homeReady else { return .silent("no speaker set up") }

        let analysis = analyze(entries: entries, finalReply: finalReply)
        let text: String
        switch analysis.verdict {
        case .silent(let reason): return .silent(reason, text: analysis.subject)
        case .speak(let reply): text = reply
        }
        let spoken = GoogleHomeClient.cleanForSpeech(text, length: config.effectiveSpeechLength)
        guard !spoken.isEmpty else { return .silent("nothing left to say once cleaned", text: text) }
        let now = clock()
        guard !legacyLockHeld(spoken: spoken, directory: lockDirectory, now: now) else {
            return .silent("the older google-home hook is saying it", text: spoken)
        }
        // One reply is said once per turn: the key is the turn and the whole
        // reply, not its first words. The claim holds the reply while it is
        // being handed over, and is made permanent only once it was: a
        // snoozed reply or a failed broadcast leaves it free to be tried
        // again at the turn's next stop.
        let key = SaidLedger.key(agent: agent, session: session?.id, turn: analysis.turn, text: text)
        guard let claim = SaidLedger.claim(key: key, directory: lockDirectory, now: now) else {
            return .silent("this reply was already said for this turn", text: spoken)
        }
        func handedOver(_ decision: HookDecision) -> HookDecision {
            claim.commit(spoken: spoken, legacyDirectory: lockDirectory)
            return decision
        }
        func notSaid(_ decision: HookDecision) -> HookDecision {
            claim.release()
            return decision
        }
        if config.isSnoozed(at: now) {
            if config.effectiveSnoozeQueue {
                let forwarded = AnnouncementStylist.rewrites(config)
                    ? String(text.prefix(detachedTextLimit))
                    : spoken
                launchDetached(forwarded)
                return handedOver(HookDecision(.queued, "snoozed; queued for later", text: spoken))
            }
            return notSaid(.silent("snoozed", text: spoken))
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
            return handedOver(HookDecision(.handedOff, "rewording in a detached announcement", text: spoken))
        }
        if local {
            launchDetached(spoken)
            return handedOver(HookDecision(.handedOff, "speaking on this Mac or phone in a detached announcement", text: spoken))
        }
        // When another announcement is already playing (or a home speaker is
        // still finishing its previous broadcast), never wait inside the hook
        // where the agent's 10 s timeout could kill us; hand off to detached
        // `--announce`, which queues on `SpeechLock` in its own process.
        let lease: SpeechLock.Lease?
        if let speechLockURL {
            guard let acquired = SpeechLock.tryAcquire(at: speechLockURL) else {
                launchDetached(spoken)
                return handedOver(HookDecision(
                    .handedOff, "another announcement is playing; queued in a detached announcement", text: spoken))
            }
            lease = acquired
        } else {
            lease = nil
        }
        guard let target = config.defaultDevice else {
            lease?.release()
            return notSaid(.silent("no default speaker", text: spoken))
        }
        let lead = SourceLabel.lead(
            config.effectiveAnnounceSource, agent: agent, session: session, history: history.load())
        let sent = (try? await broadcaster((lead ?? "") + spoken, target, config.structureId, config)) ?? false
        let cooldown = sent ? AnnouncementTiming.seconds(for: spoken, extra: 2.0) : 0
        lease?.release(cooldownUntil: cooldown > 0 ? Date().addingTimeInterval(cooldown) : nil)
        if sent {
            _ = try? history.append(BroadcastLogItem(
                text: spoken, targetName: target.name, source: agent.displayName, session: session))
            return handedOver(HookDecision(.spoke, "sent to \(target.name)", text: spoken))
        }
        return notSaid(.silent("the broadcast to \(target.name) failed", text: spoken))
    }
}

/// A record of the replies already said, kept in the lock directory, so a
/// turn's reply is spoken once however many times its hook runs, and a
/// reply that was *not* said (snoozed, the speaker unreachable) can still be
/// said at the turn's next stop.
///
/// Every change holds an exclusive `flock` on the file, which is written in
/// place and never replaced, so hooks racing on one reply are told apart:
/// exactly one gets the claim.
public enum SaidLedger {
    public static let fileName = "vitruvian_speaker_said.ledger"
    /// How long a said reply is remembered.
    static let keepSaid: TimeInterval = 24 * 3600
    /// How long a claim holds a reply that was neither said nor given back
    /// (a hook that died between the two).
    static let keepClaim: TimeInterval = 120
    static let maxLines = 400

    /// The key of a reply: the agent and session it came from, the turn, and
    /// the whole text, hashed.
    public static func key(agent: CodingAgent, session: String?, turn: String, text: String) -> String {
        let joined = [agent.logName, session ?? "", turn, text].joined(separator: "\n")
        return SHA256.hash(data: Data(joined.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    /// One reply's hold: said (`S`) or being said (`C`).
    private struct Line {
        var state: Character
        var time: Double
        var key: String
    }

    /// Holds the reply for the caller, or nil when it was said or another hook
    /// is saying it.
    public static func claim(key: String, directory: URL, now: Date = Date()) -> Claim? {
        let granted: Bool? = edit(directory) { lines in
            let stamp = now.timeIntervalSince1970
            lines.removeAll { $0.state == "S" ? stamp - $0.time > keepSaid : stamp - $0.time > keepClaim }
            if lines.contains(where: { $0.key == key }) { return false }
            lines.append(Line(state: "C", time: stamp, key: key))
            if lines.count > maxLines { lines.removeFirst(lines.count - maxLines) }
            return true
        }
        // A ledger that cannot be opened must not silence the hook.
        return granted == false ? nil : Claim(key: key, directory: directory, now: now)
    }

    public final class Claim: @unchecked Sendable {
        let key: String
        let directory: URL
        /// The moment of the claim, on the hook's clock. Said lines are
        /// stamped with it too, so the ledger is kept on one clock: one
        /// stamped on the wall's would be pruned by a claim on another.
        let now: Date
        init(key: String, directory: URL, now: Date) {
            self.key = key
            self.directory = directory
            self.now = now
        }

        /// The reply was said, or handed to what will say it. `legacyDirectory`
        /// is where the older python hook's lock goes, so one still installed
        /// keeps clear of it.
        public func commit(spoken: String? = nil, legacyDirectory: URL? = nil) {
            let key = key
            let stamp = now.timeIntervalSince1970
            _ = SaidLedger.edit(directory) { lines in
                if let index = lines.firstIndex(where: { $0.key == key }) {
                    lines[index].state = "S"
                    lines[index].time = stamp
                }
            }
            if let spoken, let legacyDirectory {
                let url = legacyDirectory.appendingPathComponent(ClaudeStopHook.dedupeKey(for: spoken))
                try? "\(ClaudeStopHook.legacyLockMarker) \(stamp)".write(to: url, atomically: false, encoding: .utf8)
                // Its time is the claim's, on the hook's clock, like the ledger's.
                try? FileManager.default.setAttributes([.modificationDate: now], ofItemAtPath: url.path)
            }
        }

        /// The reply was not said: let it be tried again.
        public func release() {
            let key = key
            _ = SaidLedger.edit(directory) { lines in lines.removeAll { $0.key == key && $0.state == "C" } }
        }
    }

    /// Reads the file under its lock, lets `body` change the lines, and
    /// writes them back in place when they changed. Nil when the file cannot be
    /// opened.
    private static func edit<T>(_ directory: URL, _ body: (inout [Line]) -> T) -> T? {
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let fd = open(directory.appendingPathComponent(fileName).path, O_RDWR | O_CREAT, 0o600)
        guard fd >= 0 else { return nil }
        defer { close(fd) }
        flock(fd, LOCK_EX)
        defer { flock(fd, LOCK_UN) }
        var info = stat()
        var bytes = [UInt8]()
        if fstat(fd, &info) == 0, info.st_size > 0 {
            bytes = [UInt8](repeating: 0, count: Int(info.st_size))
            let read = bytes.withUnsafeMutableBytes { pread(fd, $0.baseAddress, $0.count, 0) }
            bytes = read > 0 ? Array(bytes.prefix(read)) : []
        }
        var lines: [Line] = String(decoding: bytes, as: UTF8.self).split(separator: "\n").compactMap { row in
            let parts = row.split(separator: " ")
            guard parts.count == 3, let state = parts[0].first, let time = Double(parts[1]) else { return nil }
            return Line(state: state, time: time, key: String(parts[2]))
        }
        let before = lines.map { "\($0.state) \($0.time) \($0.key)" }
        let result = body(&lines)
        let after = lines.map { "\($0.state) \($0.time) \($0.key)" }
        if after != before {
            let out = Array((after.joined(separator: "\n") + "\n").utf8)
            ftruncate(fd, 0)
            _ = out.withUnsafeBytes { pwrite(fd, $0.baseAddress, $0.count, 0) }
        }
        return result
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
