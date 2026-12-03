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

/// The note `speaker-broadcast` (and `--say`) leave when an agent's
/// announcement was said: which session asked, and when. An end-of-turn hook
/// asks it whether the session announced since its turn started, so the
/// reply is not read a second time. This is what happened, not what a
/// command line looked like: it holds however the command was run (a
/// wrapper, a script, a subagent with the same session) and says nothing of
/// a call that said nothing (suppressed, failed).
///
/// The session comes from the variables each agent sets for the commands
/// it runs, checked against the installed versions:
/// - Claude Code (2.1.331): `CLAUDE_CODE_SESSION_ID`, the hook's `session_id`;
/// - Antigravity (agy 1.5.23): `ANTIGRAVITY_CONVERSATION_ID`, the
///   conversation folder its transcript sits in;
/// - OpenCode (2.3.2): `OPENCODE_SESSION_ID`, set by its bash tool to the
///   session the plugin names;
/// - Codex (0.173.0): `CODEX_THREAD_ID`, the thread id. Its Stop hook asks
///   the record by the rollout's own `session_meta.id` (the same id), the
///   hook's `session_id` standing in when a rollout names none, and since
///   the turn's `task_started`.
///
/// A line reads `<unix time> <agent> <session>`. The file sits beside the
/// settings of the Vitruvian Speaker in use (so in the extension's data
/// folder, or `VITRUVIAN_SPEAKER_DATA_FOLDER`), and is locked and trimmed
/// the same way as the hook log (`HookDecisionLog`).
public struct SessionBroadcastRecord: Sendable {
    public static let fileName = "speaker_session_broadcasts.log"
    public static let defaultMaxBytes = 64 << 10

    /// The variable each agent sets for its commands, and the agent's name
    /// in a line.
    public static let sessionVariables: [(variable: String, agent: String)] = [
        ("CLAUDE_CODE_SESSION_ID", "claude-code"),
        ("ANTIGRAVITY_CONVERSATION_ID", "antigravity"),
        ("OPENCODE_SESSION_ID", "opencode"),
        ("CODEX_THREAD_ID", "codex"),
    ]

    public let url: URL
    public let maxBytes: Int

    public init(url: URL, maxBytes: Int = SessionBroadcastRecord.defaultMaxBytes) {
        self.url = url
        self.maxBytes = maxBytes
    }

    /// The record of the Vitruvian Speaker whose settings are `settingsURL`.
    public static func url(beside settingsURL: URL) -> URL {
        settingsURL.deletingLastPathComponent().appendingPathComponent(fileName)
    }

    /// The sessions `environment` names, one per agent variable that is set
    /// to one word. None for a person's own command.
    public static func sessions(in environment: [String: String]) -> [(agent: String, id: String)] {
        sessionVariables.compactMap { variable, agent in
            guard let id = environment[variable], !id.isEmpty,
                  id.rangeOfCharacter(from: .whitespacesAndNewlines) == nil else { return nil }
            return (agent, id)
        }
    }

    /// Notes that an announcement was said for every session `environment`
    /// names. Never throws: a broadcast must not fail over its note.
    public func append(environment: [String: String], at date: Date = Date()) {
        let sessions = Self.sessions(in: environment)
        guard !sessions.isEmpty else { return }
        let lines = sessions.map { "\(date.timeIntervalSince1970) \($0.agent) \($0.id)\n" }.joined()
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        withLock(LOCK_EX) {
            let fd = open(url.path, O_RDWR | O_CREAT | O_APPEND, 0o600)
            guard fd >= 0 else { return }
            defer { close(fd) }
            let bytes = Array(lines.utf8)
            var info = stat()
            if fstat(fd, &info) == 0, Int(info.st_size) + bytes.count > maxBytes {
                trim(fd, size: Int(info.st_size))
            }
            _ = bytes.withUnsafeBytes { write(fd, $0.baseAddress, $0.count) }
        }
    }

    /// When `session` last announced at or after `since`; nil when it did
    /// not, or the record cannot be read.
    public func lastAnnouncement(session: String, since: Date) -> Date? {
        var latest: Date?
        withLock(LOCK_SH) {
            guard let text = try? String(contentsOf: url, encoding: .utf8) else { return }
            for line in text.split(separator: "\n") {
                let fields = line.split(separator: " ")
                guard fields.count == 3, fields[2] == session, let seconds = Double(fields[0]) else { continue }
                let time = Date(timeIntervalSince1970: seconds)
                if time >= since, latest.map({ time > $0 }) ?? true { latest = time }
            }
        }
        return latest
    }

    /// Runs `body` holding `<record>.lock`, as the hook log does: writers of
    /// several agents can finish at once.
    private func withLock(_ operation: Int32, _ body: () -> Void) {
        let lockFD = open(url.path + ".lock", O_RDWR | O_CREAT, 0o600)
        guard lockFD >= 0 else { return body() }
        defer { close(lockFD) }
        flock(lockFD, operation)
        defer { flock(lockFD, LOCK_UN) }
        body()
    }

    /// Keeps the newest half of the record, from a line start, in place.
    private func trim(_ fd: Int32, size: Int) {
        let keep = min(size, maxBytes / 2)
        var buffer = [UInt8](repeating: 0, count: keep)
        let read = buffer.withUnsafeMutableBytes { pread(fd, $0.baseAddress, keep, off_t(size - keep)) }
        guard read == keep else { return }
        var kept = buffer[...]
        if keep < size, let newline = kept.firstIndex(of: 0x0A) { kept = kept[(newline + 1)...] }
        ftruncate(fd, 0)
        _ = Array(kept).withUnsafeBytes { write(fd, $0.baseAddress, $0.count) }
    }
}
