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

/// Where Codex keeps its hooks, and how Vitruvian Speaker's `Stop` hook is
/// added to and taken out of that file without disturbing anything else.
///
/// Codex (0.173) reads user hooks from `$CODEX_HOME/hooks.json`
/// (`~/.codex/hooks.json` when `CODEX_HOME` is unset), in the same shape as
/// Claude Code's: `{"hooks": {"<Event>": [{"hooks": [{"type": "command", ...}]}]}}`
/// (https://developers.openai.com/codex/hooks). The file is shared with other
/// tools, so it is edited as an ordered document: every other hook, every key
/// and their order stay as they were, and only whitespace is laid out again,
/// in the file's own indent. The file may be a symlink into a dotfiles
/// repository: the write goes to the file it points to, and the link stays.
public enum CodexHooksFile {
    /// Seconds Codex gives the hook before it stops it. Ours answers at once.
    static let hookTimeoutSeconds = 10

    // MARK: Paths

    /// `$CODEX_HOME`, else `<home>/.codex`. `CODEX_HOME` is read only for the
    /// real home folder: a scratch home (a test's) never reaches outside itself.
    static func codexHome(
        home: URL, environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> URL {
        let isLiveHome = home.standardizedFileURL == FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL
        if isLiveHome, let custom = environment["CODEX_HOME"], custom.hasPrefix("/") {
            return URL(fileURLWithPath: custom, isDirectory: true)
        }
        return home.appendingPathComponent(".codex", isDirectory: true)
    }

    static func hooksURL(home: URL) -> URL { codexHome(home: home).appendingPathComponent("hooks.json") }
    static func configURL(home: URL) -> URL { codexHome(home: home).appendingPathComponent("config.toml") }

    public enum EditError: Error, Equatable { case notAHooksFile }

    // MARK: Reading

    /// The command of our hook under `Stop`, if the file at `url` has one.
    static func installedCommand(at url: URL) -> String? {
        stopGroups(at: url)?.lazy.flatMap { ourHandlers(in: $0) }.compactMap { commandText(of: $0) }.first
    }

    /// True when the file holds our hook exactly as this version writes it,
    /// once, under `Stop`.
    static func isCurrent(command: String, at url: URL) -> Bool {
        guard let groups = stopGroups(at: url) else { return false }
        let ours = groups.flatMap { ourHandlers(in: $0) }
        return ours.count == 1 && ours[0] == entry(command: command)
    }

    private static func stopGroups(at url: URL) -> [OrderedJSON.Node]? {
        guard let text = try? String(contentsOf: url, encoding: .utf8),
              let root = try? OrderedJSON.parse(text),
              case .object(let members) = root,
              case .object(let events)? = members.value(for: "hooks"),
              case .array(let groups)? = events.value(for: "Stop") else { return nil }
        return groups
    }

    // MARK: Editing

    /// The text of `existing` with our hook under `Stop`, exactly once, in
    /// place of an older copy when there is one (an app that moved), else
    /// in a group of its own at the end. Nil or blank `existing` is a new file.
    static func installing(command: String, into existing: String?) throws -> String {
        var root = try parseRoot(existing)
        var events = try object(root.value(for: "hooks"))
        let groups = try array(events.value(for: "Stop"))
        var placed = false
        var kept: [OrderedJSON.Node] = []
        for group in groups {
            guard case .object(var members) = group, case .array(let list)? = members.value(for: "hooks") else {
                kept.append(group)
                continue
            }
            var rewritten: [OrderedJSON.Node] = []
            for handler in list {
                if isOurs(handler) {
                    if !placed {
                        rewritten.append(entry(command: command))
                        placed = true
                    }
                } else {
                    rewritten.append(handler)
                }
            }
            // A group that held only a duplicate of ours has nothing left.
            if rewritten.isEmpty && !list.isEmpty { continue }
            members.set("hooks", .array(rewritten))
            kept.append(.object(members))
        }
        if !placed {
            kept.append(.object([.init(key: "hooks", value: .array([entry(command: command)]))]))
        }
        events.set("Stop", .array(kept))
        root.set("hooks", .object(events))
        return OrderedJSON.render(.object(root), indentLike: existing)
    }

    /// The text of `existing` without our hook; every other hook stays.
    /// `Stop` and `hooks` go too when ours was all they held. The same text
    /// back when it had no hook of ours.
    static func removing(from existing: String) throws -> String {
        var root = try parseRoot(existing)
        guard var events = try optionalObject(root.value(for: "hooks")),
              let groups = try optionalArray(events.value(for: "Stop")),
              groups.contains(where: { !ourHandlers(in: $0).isEmpty }) else {
            return existing
        }
        var kept: [OrderedJSON.Node] = []
        for group in groups {
            guard case .object(var members) = group, case .array(let list)? = members.value(for: "hooks") else {
                kept.append(group)
                continue
            }
            let rest = list.filter { !isOurs($0) }
            if rest.isEmpty && !list.isEmpty { continue }
            members.set("hooks", .array(rest))
            kept.append(.object(members))
        }
        if kept.isEmpty { events.remove("Stop") } else { events.set("Stop", .array(kept)) }
        if events.isEmpty { root.remove("hooks") } else { root.set("hooks", .object(events)) }
        return OrderedJSON.render(.object(root), indentLike: existing)
    }

    /// The lock a read-modify-write of the file at `url` holds, so two
    /// writers (the app, the extension, a second install) never both read
    /// the old text and each drop the other's edit. Beside the file the
    /// link leads to, so a symlinked name and its target share one lock.
    static func lockURL(for url: URL) -> URL {
        let target = LinkedFile.target(url)
        return target.deletingLastPathComponent().appendingPathComponent(target.lastPathComponent + ".speaker.lock")
    }

    /// Writes our hook into the file at `url` (creating it); false when it
    /// was already there exactly as written now.
    @discardableResult
    static func install(command: String, at url: URL) throws -> Bool {
        try FileLock.withExclusiveLock(at: lockURL(for: url)) {
            let existing = try readIfPresent(url)
            let updated = try installing(command: command, into: existing)
            if updated == existing { return false }
            try LinkedFile.write(updated, to: url)
            return true
        }
    }

    /// Takes our hook out of the file at `url`; false when it had none.
    @discardableResult
    static func remove(at url: URL) throws -> Bool {
        try FileLock.withExclusiveLock(at: lockURL(for: url)) {
            guard let existing = try readIfPresent(url) else { return false }
            let updated = try removing(from: existing)
            if updated == existing { return false }
            try LinkedFile.write(updated, to: url)
            return true
        }
    }

    // MARK: The older `notify` setting

    /// True when `config.toml`'s top-level `notify` command runs Vitruvian
    /// Speaker (the app, or its `speaker-broadcast` shim). Codex runs it at
    /// the end of every turn, as it runs the `Stop` hook, so with both each
    /// reply is announced twice.
    static func notifyRunsSpeaker(configAt url: URL) -> Bool {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return false }
        let lines = text.components(separatedBy: "\n")
        guard let range = notifyLines(in: lines) else { return false }
        let setting = lines[range].joined(separator: "\n")
        return setting.contains(AgentIntegration.programName) || setting.contains(BroadcastCommand.commandName)
            || setting.contains("Vitruvian Speaker")
    }

    /// `config.toml` with the top-level `notify` setting commented out, the
    /// rest of the file untouched. Nil when there is none.
    static func disablingNotify(in text: String) -> String? {
        var lines = text.components(separatedBy: "\n")
        guard let range = notifyLines(in: lines) else { return nil }
        let note = "# Turned off by Vitruvian Speaker: its Codex Stop hook already announces each reply. Remove the leading '# ' to restore it."
        for index in range { lines[index] = "# " + lines[index] }
        lines.insert(note, at: range.lowerBound)
        return lines.joined(separator: "\n")
    }

    /// Comments out the `notify` setting in the config file at `url`.
    static func disableNotify(at url: URL) throws {
        try FileLock.withExclusiveLock(at: lockURL(for: url)) {
            guard let text = try readIfPresent(url), let updated = disablingNotify(in: text) else { return }
            try LinkedFile.write(updated, to: url)
        }
    }

    /// The lines of the top-level `notify = [...]` setting (before any
    /// `[table]`), through the line that closes its array.
    static func notifyLines(in lines: [String]) -> Range<Int>? {
        for (index, line) in lines.enumerated() {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("[") { return nil }
            guard trimmed.range(of: "^notify\\s*=", options: .regularExpression) != nil else { continue }
            var depth = 0
            var end = index
            while end < lines.count {
                var quote: Character?
                for character in lines[end] {
                    if let open = quote {
                        if character == open { quote = nil }
                    } else if character == "\"" || character == "'" {
                        quote = character
                    } else if character == "#" {
                        break
                    } else if character == "[" {
                        depth += 1
                    } else if character == "]" {
                        depth -= 1
                    }
                }
                if depth <= 0 { break }
                end += 1
            }
            return index..<min(end + 1, lines.count)
        }
        return nil
    }

    // MARK: The `hooks` feature

    /// True when `config.toml` turns Codex's `hooks` feature off, which stops
    /// every hook, ours included. Codex 0.173 has it on unless the file says
    /// `hooks = false` under `[features]`, or `features.hooks = false` /
    /// `features = { hooks = false }` before any table. Keys may be quoted
    /// and lines may end in CRLF; Codex reads all of those as off.
    ///
    /// Codex 0.173 no longer accepts a top-level `profile = "x"`: a profile
    /// is picked per launch (`--profile x`, from `x.config.toml`), which this
    /// app cannot see, so only the base file is read.
    static func hooksSwitchedOff(configAt url: URL) -> Bool {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return false }
        return hooksSwitchedOff(inConfig: text)
    }

    static func hooksSwitchedOff(inConfig text: String) -> Bool {
        var table: [String]?
        for raw in text.components(separatedBy: "\n") {
            let line = withoutComment(raw).trimmingCharacters(in: .whitespacesAndNewlines)
            if line.hasPrefix("[[") {
                // An array of tables: nothing under it is `features`.
                table = ["[["]
                continue
            }
            if line.hasPrefix("["), line.hasSuffix("]") {
                table = keyPath(String(line.dropFirst().dropLast()))
                continue
            }
            guard let (key, value) = keyAndValue(line) else { continue }
            let path = (table ?? []) + key
            if path == ["features", "hooks"], value == "false" { return true }
            if path == ["features"], value.hasPrefix("{"), value.hasSuffix("}") {
                for pair in splitOutsideQuotes(String(value.dropFirst().dropLast()), on: ",") {
                    if let (inner, innerValue) = keyAndValue(pair), inner == ["hooks"], innerValue == "false" { return true }
                }
            }
        }
        return false
    }

    /// The key path and the raw value of `key = value`, split at the first
    /// `=` outside quotes. Nil when the line is not a key/value pair.
    private static func keyAndValue(_ line: String) -> ([String], String)? {
        let parts = splitOutsideQuotes(line, on: "=", limit: 1)
        guard parts.count == 2 else { return nil }
        let key = keyPath(parts[0])
        guard !key.isEmpty, !key.contains("") else { return nil }
        return (key, parts[1].trimmingCharacters(in: .whitespacesAndNewlines))
    }

    /// `a."b".'c'` as `["a", "b", "c"]`: dotted, each part unquoted.
    private static func keyPath(_ text: String) -> [String] {
        splitOutsideQuotes(text, on: ".").map { part in
            let trimmed = part.trimmingCharacters(in: .whitespaces)
            if trimmed.count >= 2, let first = trimmed.first, first == "\"" || first == "'", trimmed.last == first {
                return String(trimmed.dropFirst().dropLast())
            }
            return trimmed
        }
    }

    /// `text` split on `separator` wherever it is outside a quoted string,
    /// at most `limit` times.
    private static func splitOutsideQuotes(_ text: String, on separator: Character, limit: Int = .max) -> [String] {
        var parts: [String] = []
        var current = ""
        var quote: Character?
        for character in text {
            if let open = quote {
                if character == open { quote = nil }
            } else if character == "\"" || character == "'" {
                quote = character
            } else if character == separator, parts.count < limit {
                parts.append(current)
                current = ""
                continue
            }
            current.append(character)
        }
        parts.append(current)
        return parts
    }

    /// `line` up to a `#` that is not inside a quoted string.
    private static func withoutComment(_ line: String) -> String {
        var quote: Character?
        var kept = ""
        for character in line {
            if let open = quote {
                if character == open { quote = nil }
            } else if character == "\"" || character == "'" {
                quote = character
            } else if character == "#" {
                break
            }
            kept.append(character)
        }
        return kept
    }

    // MARK: Codex's trust in the hook
    //
    // Codex 0.173 runs a hook from hooks.json only when the person trusted
    // that exact hook (its "Hooks need review" screen, or `/hooks`) and did
    // not switch it off there. Until then it skips the hook without a word,
    // `codex exec` included. It keeps both in the user's `config.toml`:
    //
    //     [hooks.state."<hooks.json path>:stop:<group>:<handler>"]
    //     trusted_hash = "sha256:<hex>"
    //     enabled = false        # only once switched off in /hooks
    //
    // The rules below follow codex-rs at rust-v0.173.0
    // (hooks/src/engine/discovery.rs `hook_hash`, `hook_trust_status` and
    // `hook_enabled`; config/src/fingerprint.rs `version_for_toml`;
    // hooks/src/config_rules.rs, which reads hook state from the user's
    // config only). The hash was checked against two hashes codex-cli 0.173.0
    // wrote on 2026-12-04, for Speaker's hook and for another one.

    /// What Codex will do with our hook.
    enum HookTrust: Equatable {
        /// Trusted as it stands: Codex runs it.
        case trusted
        /// New, or changed since it was trusted (Speaker rewrote it after the
        /// app moved, say): Codex skips it until the person trusts it.
        case needsReview
        /// Switched off in Codex's `/hooks`: Codex skips it, trusted or not.
        case switchedOff
    }

    /// Codex's view of our hook in the file at `hooks`, by the state in
    /// `config`. Nil when the file has no hook of ours.
    static func hookTrust(hooksAt hooks: URL, configAt config: URL) -> HookTrust? {
        guard let (place, handler) = ourPlaceAndHandler(at: hooks) else { return nil }
        let states = (try? String(contentsOf: config, encoding: .utf8)).map(hookStates(inConfig:)) ?? [:]
        let suffix = ":stop:\(place.group):\(place.handler)"
        let want = hooks.resolvingSymlinksInPath().standardizedFileURL.path
        var state = HookState()
        for (key, value) in states where key.hasSuffix(suffix) {
            var path = String(key.dropLast(suffix.count))
            if path.hasPrefix("file:") { path.removeFirst("file:".count) }
            guard URL(fileURLWithPath: path).resolvingSymlinksInPath().standardizedFileURL.path == want else { continue }
            state.enabled = value.enabled ?? state.enabled
            state.trustedHash = value.trustedHash ?? state.trustedHash
        }
        if state.enabled == false { return .switchedOff }
        guard let current = trustHash(ofStopHandler: handler), state.trustedHash == current else { return .needsReview }
        return .trusted
    }

    /// Where our hook sits under `Stop` in the file at `url`, numbered the
    /// way Codex names hooks: the group, then the handler in it, from 0.
    static func ourPlace(at url: URL) -> (group: Int, handler: Int)? {
        ourPlaceAndHandler(at: url)?.place
    }

    private static func ourPlaceAndHandler(at url: URL) -> (place: (group: Int, handler: Int), handler: OrderedJSON.Node)? {
        guard let groups = stopGroups(at: url) else { return nil }
        for (index, group) in groups.enumerated() {
            guard case .object(let members) = group, case .array(let list)? = members.value(for: "hooks") else { continue }
            if let handler = list.firstIndex(where: isOurs) { return ((index, handler), list[handler]) }
        }
        return nil
    }

    /// The `trusted_hash` Codex records when the person trusts this `Stop`
    /// handler: SHA-256 of the handler as Codex normalises it, in a
    /// `{event_name, hooks: [handler]}` identity, as compact JSON with sorted
    /// keys. A Stop hook has no matcher; its timeout defaults to 600 and is at
    /// least 1; `async` defaults to false; an unset `statusMessage` or
    /// `onFailure` is left out, and `commandWindows` and
    /// `additionalContextLimit` are always left out for Stop. Nil for a
    /// handler Codex would not load.
    static func trustHash(ofStopHandler handler: OrderedJSON.Node) -> String? {
        guard case .object(let members) = handler,
              case .string("command")? = members.value(for: "type"),
              case .string(let command)? = members.value(for: "command") else { return nil }
        var fields: [(key: String, json: String)] = [("command", jsonString(command)), ("type", jsonString("command"))]
        switch members.value(for: "async") {
        case nil: fields.append(("async", "false"))
        case .literal(let text)? where text == "true" || text == "false": fields.append(("async", text))
        default: return nil
        }
        switch members.value(for: "timeout") {
        case nil, .literal("null")?: fields.append(("timeout", "600"))
        case .literal(let text)?:
            guard let seconds = UInt64(text) else { return nil }
            fields.append(("timeout", String(max(1, seconds))))
        default: return nil
        }
        for key in ["statusMessage", "onFailure"] {
            switch members.value(for: key) {
            case nil, .literal("null")?: break
            case .string(let text)?: fields.append((key, jsonString(text)))
            default: return nil
            }
        }
        fields.sort { $0.key.utf8.lexicographicallyPrecedes($1.key.utf8) }
        let object = "{" + fields.map { "\(jsonString($0.key)):\($0.json)" }.joined(separator: ",") + "}"
        let identity = "{\"event_name\":\"stop\",\"hooks\":[\(object)]}"
        let digest = SHA256.hash(data: Data(identity.utf8))
        return "sha256:" + digest.map { String(format: "%02x", $0) }.joined()
    }

    /// `text` as serde_json writes a string: only `"`, `\` and control
    /// characters escaped, the short forms where JSON has one, else `\u00xx`.
    static func jsonString(_ text: String) -> String {
        var out = "\""
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case "\n": out += "\\n"
            case "\r": out += "\\r"
            case "\t": out += "\\t"
            case "\u{08}": out += "\\b"
            case "\u{0C}": out += "\\f"
            default:
                if scalar.value < 0x20 {
                    out += String(format: "\\u%04x", scalar.value)
                } else {
                    out.unicodeScalars.append(scalar)
                }
            }
        }
        return out + "\""
    }

    /// One hook's recorded state.
    struct HookState: Equatable {
        var trustedHash: String?
        var enabled: Bool?
    }

    /// The hook states `config.toml` records, by hook name, however the TOML
    /// spells them: a `[hooks.state."<name>"]` table, dotted keys, or an
    /// inline table. Lines may end in CRLF. A value TOML would not read as a
    /// string (the hash) or a boolean (`enabled`) is left out.
    static func hookStates(inConfig text: String) -> [String: HookState] {
        var table: [String]?
        var states: [String: HookState] = [:]
        func record(_ name: String, _ field: String, _ value: String) {
            switch field {
            case "trusted_hash":
                if let hash = unquoted(value), !hash.isEmpty { states[name, default: HookState()].trustedHash = hash }
            case "enabled":
                if value == "true" || value == "false" { states[name, default: HookState()].enabled = value == "true" }
            default: break
            }
        }
        for raw in text.components(separatedBy: "\n") {
            let line = withoutComment(raw).trimmingCharacters(in: .whitespacesAndNewlines)
            if line.hasPrefix("[[") {
                table = ["[["]
                continue
            }
            if line.hasPrefix("["), line.hasSuffix("]") {
                table = keyPath(String(line.dropFirst().dropLast()))
                continue
            }
            guard let (key, value) = keyAndValue(line) else { continue }
            let path = (table ?? []) + key
            guard path.count >= 3, path[0] == "hooks", path[1] == "state" else { continue }
            let name = path[2].trimmingCharacters(in: .whitespaces)
            guard !name.isEmpty else { continue }
            if path.count == 4 {
                record(name, path[3], value)
            } else if path.count == 3, value.hasPrefix("{"), value.hasSuffix("}") {
                for pair in splitOutsideQuotes(String(value.dropFirst().dropLast()), on: ",") {
                    if let (inner, innerValue) = keyAndValue(pair), inner.count == 1 { record(name, inner[0], innerValue) }
                }
            }
        }
        return states
    }

    /// The text of a quoted TOML string; nil when `value` is not one.
    private static func unquoted(_ value: String) -> String? {
        guard value.count >= 2, let first = value.first, first == "\"" || first == "'", value.last == first else { return nil }
        return String(value.dropFirst().dropLast())
    }

    // MARK: Files

    private static func readIfPresent(_ url: URL) throws -> String? {
        guard FileManager.default.fileExists(atPath: url.path) else { return nil }
        return try String(contentsOf: url, encoding: .utf8)
    }

    // MARK: Document helpers

    /// The entry Vitruvian Speaker writes under `Stop`.
    static func entry(command: String) -> OrderedJSON.Node {
        .object([
            .init(key: "type", value: .string("command")),
            .init(key: "command", value: .string(command)),
            .init(key: "timeout", value: .literal(String(hookTimeoutSeconds))),
        ])
    }

    private static func ourHandlers(in group: OrderedJSON.Node) -> [OrderedJSON.Node] {
        guard case .object(let members) = group, case .array(let list)? = members.value(for: "hooks") else { return [] }
        return list.filter(isOurs)
    }

    private static func commandText(of node: OrderedJSON.Node) -> String? {
        guard case .object(let members) = node, case .string(let text)? = members.value(for: "command") else { return nil }
        return text
    }

    /// True when the handler's command runs one of our programs with
    /// `--codex-hook` and nothing else, from whichever path the app had when
    /// it was written. A foreign command that merely mentions the flag, or
    /// passes it to another program, is never ours.
    private static func isOurs(_ node: OrderedJSON.Node) -> Bool {
        guard let command = commandText(of: node) else { return false }
        return isOurCommand(command)
    }

    static func isOurCommand(_ command: String) -> Bool {
        let program = AgentIntegration.program(ofHookCommand: command)
        guard AgentIntegration.isVitruvianSpeakerProgram(program) else { return false }
        let trimmed = command.drop { $0 == " " }
        let rest: Substring
        if trimmed.first == "\"" {
            let afterOpen = trimmed.dropFirst()
            guard let close = afterOpen.firstIndex(of: "\"") else { return false }
            rest = afterOpen[afterOpen.index(after: close)...]
        } else {
            rest = trimmed.drop { $0 != " " }
        }
        return rest.trimmingCharacters(in: .whitespaces) == CodexHook.argument
    }

    private static func parseRoot(_ text: String?) throws -> [OrderedJSON.Member] {
        guard let text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return [] }
        guard let node = try? OrderedJSON.parse(text), case .object(let members) = node else { throw EditError.notAHooksFile }
        return members
    }

    private static func object(_ node: OrderedJSON.Node?) throws -> [OrderedJSON.Member] {
        try optionalObject(node) ?? []
    }

    private static func optionalObject(_ node: OrderedJSON.Node?) throws -> [OrderedJSON.Member]? {
        guard let node else { return nil }
        guard case .object(let members) = node else { throw EditError.notAHooksFile }
        return members
    }

    private static func array(_ node: OrderedJSON.Node?) throws -> [OrderedJSON.Node] {
        try optionalArray(node) ?? []
    }

    private static func optionalArray(_ node: OrderedJSON.Node?) throws -> [OrderedJSON.Node]? {
        guard let node else { return nil }
        guard case .array(let list) = node else { throw EditError.notAHooksFile }
        return list
    }
}

/// A JSON document that keeps its key order, so a file another tool wrote can
/// be changed in one place and written back without reordering the rest.
enum OrderedJSON {
    struct Member: Equatable {
        var key: String
        var value: Node
    }

    indirect enum Node: Equatable {
        case object([Member])
        case array([Node])
        /// A string, decoded.
        case string(String)
        /// A number, `true`, `false` or `null`, as written.
        case literal(String)
    }

    struct ParseError: Error {}

    static func parse(_ text: String) throws -> Node {
        var parser = Parser(bytes: Array(text.utf8))
        parser.skipWhitespace()
        let node = try parser.value(depth: 0)
        parser.skipWhitespace()
        guard parser.index == parser.bytes.count else { throw ParseError() }
        return node
    }

    /// The document laid out in the indent of `original` (two spaces when it
    /// has none to show), ending in a newline.
    static func render(_ node: Node, indentLike original: String?) -> String {
        render(node, unit: indent(of: original ?? ""), level: 0) + "\n"
    }

    static func indent(of text: String) -> String {
        for line in text.components(separatedBy: "\n").dropFirst() {
            let lead = line.prefix { $0 == " " || $0 == "\t" }
            if !lead.isEmpty, lead.count < line.count {
                return lead.first == "\t" ? "\t" : String(lead)
            }
        }
        return "  "
    }

    private static func render(_ node: Node, unit: String, level: Int) -> String {
        let pad = String(repeating: unit, count: level + 1)
        let close = String(repeating: unit, count: level)
        switch node {
        case .string(let value): return quoted(value)
        case .literal(let text): return text
        case .array(let list):
            if list.isEmpty { return "[]" }
            return "[\n" + list.map { pad + render($0, unit: unit, level: level + 1) }.joined(separator: ",\n") + "\n" + close + "]"
        case .object(let members):
            if members.isEmpty { return "{}" }
            let body = members.map { pad + quoted($0.key) + ": " + render($0.value, unit: unit, level: level + 1) }
            return "{\n" + body.joined(separator: ",\n") + "\n" + close + "}"
        }
    }

    /// `value` as a JSON string, slashes unescaped.
    static func quoted(_ value: String) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: [value], options: [.withoutEscapingSlashes]),
              let text = String(data: data, encoding: .utf8) else { return "\"\"" }
        return String(text.dropFirst().dropLast())
    }

    private struct Parser {
        let bytes: [UInt8]
        var index = 0

        mutating func skipWhitespace() {
            while index < bytes.count, [0x20, 0x09, 0x0A, 0x0D].contains(bytes[index]) { index += 1 }
        }

        mutating func value(depth: Int) throws -> Node {
            guard depth < 64, index < bytes.count else { throw ParseError() }
            switch bytes[index] {
            case UInt8(ascii: "{"): return try object(depth: depth)
            case UInt8(ascii: "["): return try array(depth: depth)
            case UInt8(ascii: "\""): return .string(try string())
            default: return try literal()
            }
        }

        mutating func object(depth: Int) throws -> Node {
            index += 1
            var members: [Member] = []
            skipWhitespace()
            if index < bytes.count, bytes[index] == UInt8(ascii: "}") { index += 1; return .object([]) }
            while true {
                skipWhitespace()
                guard index < bytes.count, bytes[index] == UInt8(ascii: "\"") else { throw ParseError() }
                let key = try string()
                skipWhitespace()
                guard index < bytes.count, bytes[index] == UInt8(ascii: ":") else { throw ParseError() }
                index += 1
                skipWhitespace()
                members.append(Member(key: key, value: try value(depth: depth + 1)))
                skipWhitespace()
                guard index < bytes.count else { throw ParseError() }
                if bytes[index] == UInt8(ascii: ",") { index += 1; continue }
                if bytes[index] == UInt8(ascii: "}") { index += 1; return .object(members) }
                throw ParseError()
            }
        }

        mutating func array(depth: Int) throws -> Node {
            index += 1
            var list: [Node] = []
            skipWhitespace()
            if index < bytes.count, bytes[index] == UInt8(ascii: "]") { index += 1; return .array([]) }
            while true {
                skipWhitespace()
                list.append(try value(depth: depth + 1))
                skipWhitespace()
                guard index < bytes.count else { throw ParseError() }
                if bytes[index] == UInt8(ascii: ",") { index += 1; continue }
                if bytes[index] == UInt8(ascii: "]") { index += 1; return .array(list) }
                throw ParseError()
            }
        }

        /// A string's decoded value, the cursor on its opening quote.
        mutating func string() throws -> String {
            let start = index
            index += 1
            while index < bytes.count {
                if bytes[index] == UInt8(ascii: "\\") { index += 2; continue }
                if bytes[index] == UInt8(ascii: "\"") {
                    index += 1
                    let raw = Data(bytes[start..<index])
                    guard let decoded = try? JSONSerialization.jsonObject(with: raw, options: [.fragmentsAllowed]) as? String else {
                        throw ParseError()
                    }
                    return decoded
                }
                index += 1
            }
            throw ParseError()
        }

        mutating func literal() throws -> Node {
            let start = index
            while index < bytes.count, ![0x2C, 0x5D, 0x7D, 0x20, 0x09, 0x0A, 0x0D].contains(bytes[index]) { index += 1 }
            let text = String(decoding: bytes[start..<index], as: UTF8.self)
            guard text == "true" || text == "false" || text == "null" || Double(text) != nil else { throw ParseError() }
            return .literal(text)
        }
    }
}

extension Array where Element == OrderedJSON.Member {
    func value(for key: String) -> OrderedJSON.Node? { first { $0.key == key }?.value }

    /// Replaces the value of `key` where it is, or adds it at the end.
    mutating func set(_ key: String, _ value: OrderedJSON.Node) {
        if let index = firstIndex(where: { $0.key == key }) {
            self[index].value = value
        } else {
            append(.init(key: key, value: value))
        }
    }

    mutating func remove(_ key: String) { removeAll { $0.key == key } }
}
