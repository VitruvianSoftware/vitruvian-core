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

/// What one run of an end-of-turn hook decided, and why.
public struct HookDecision: Equatable, Sendable {
    public enum Outcome: String, Sendable {
        /// Sent to a speaker from inside the hook.
        case spoke
        /// Handed to a detached `--announce`, which says it.
        case handedOff = "handed-off"
        /// Kept for later: quiet hours with the queue on.
        case queued
        /// Nothing said.
        case silent
    }

    public var outcome: Outcome
    public var reason: String
    /// The reply the decision was about, when there was one.
    public var text: String

    public init(_ outcome: Outcome, _ reason: String, text: String = "") {
        self.outcome = outcome
        self.reason = reason
        self.text = text
    }

    public static func silent(_ reason: String, text: String = "") -> HookDecision {
        HookDecision(.silent, reason, text: text)
    }
}

/// An append-only record of hook runs, one line each, kept beside the
/// settings file of the Vitruvian Speaker that ran the hook. A hook that
/// stays silent says nothing on screen either, so this is where to look.
///
/// A line reads `<time> <agent> <outcome> <reason> | <start of the reply>`.
/// The file is capped: past `maxBytes` it keeps its newest half.
public struct HookDecisionLog: Sendable {
    public static let fileName = "speaker_hook_decisions.log"
    public static let defaultMaxBytes = 256 << 10
    static let snippetLength = 80

    public let url: URL
    public let maxBytes: Int

    public init(url: URL, maxBytes: Int = HookDecisionLog.defaultMaxBytes) {
        self.url = url
        self.maxBytes = maxBytes
    }

    /// The log for the Vitruvian Speaker whose settings are `settingsURL`.
    public static func url(beside settingsURL: URL) -> URL {
        settingsURL.deletingLastPathComponent().appendingPathComponent(fileName)
    }

    /// One line for `decision`, newlines and tabs flattened so a line is
    /// always one record.
    public static func line(agent: CodingAgent, decision: HookDecision, date: Date = Date()) -> String {
        let time = ISO8601DateFormatter().string(from: date)
        /// One clean line: every control character (newlines, tabs, the
        /// escape that starts a colour code, a bell) a space, colour codes
        /// gone, runs of spaces one.
        func flat(_ s: String) -> String {
            let plain = s.replacingOccurrences(of: "\u{1B}\\[[0-9;?]*[ -/]*[@-~]", with: "", options: .regularExpression)
            var out = ""
            var lastWasSpace = false
            for scalar in plain.unicodeScalars {
                let isControl = scalar.value < 0x20 || scalar.value == 0x7F || (0x80...0x9F).contains(scalar.value)
                    || scalar.value == 0x2028 || scalar.value == 0x2029
                let isSpace = isControl || scalar == " "
                if isSpace {
                    if !lastWasSpace { out.unicodeScalars.append(" ") }
                } else {
                    out.unicodeScalars.append(scalar)
                }
                lastWasSpace = isSpace
            }
            return out.trimmingCharacters(in: .whitespaces)
        }
        var out = "\(time) \(agent.logName) \(decision.outcome.rawValue) \(flat(decision.reason))"
        let snippet = flat(decision.text)
        if !snippet.isEmpty {
            out += " | " + (snippet.count > snippetLength ? String(snippet.prefix(snippetLength)) + "…" : snippet)
        }
        return out
    }

    /// Appends one line. Never throws: a hook must not fail over its log.
    ///
    /// Hooks of several agents can finish at once, so each append holds an
    /// exclusive `flock` on `<log>.lock` across the size check, any
    /// trimming and the write, and writes through `O_APPEND` in one call.
    /// The log itself is trimmed in place, never replaced, so no writer
    /// is left appending to a file that was swapped out.
    public func append(agent: CodingAgent, decision: HookDecision, date: Date = Date()) {
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let record = Array((Self.line(agent: agent, decision: decision, date: date) + "\n").utf8)
        let lockFD = open(url.path + ".lock", O_RDWR | O_CREAT, 0o600)
        guard lockFD >= 0 else { return }
        defer { close(lockFD) }
        flock(lockFD, LOCK_EX)
        defer { flock(lockFD, LOCK_UN) }
        let fd = open(url.path, O_RDWR | O_CREAT | O_APPEND, 0o600)
        guard fd >= 0 else { return }
        defer { close(fd) }
        var info = stat()
        if fstat(fd, &info) == 0, Int(info.st_size) + record.count > maxBytes {
            trim(fd, size: Int(info.st_size))
        }
        _ = record.withUnsafeBytes { write(fd, $0.baseAddress, $0.count) }
    }

    /// Keeps the newest half of the log, from a line start, in place.
    private func trim(_ fd: Int32, size: Int) {
        let keep = min(size, maxBytes / 2)
        var buffer = [UInt8](repeating: 0, count: keep)
        let read = buffer.withUnsafeMutableBytes { pread(fd, $0.baseAddress, keep, off_t(size - keep)) }
        guard read == keep else { return }
        var kept = buffer[...]
        if keep < size, let newline = kept.firstIndex(of: 0x0A) { kept = kept[(newline + 1)...] }
        ftruncate(fd, 0)
        // O_APPEND puts this at the (now empty) end.
        _ = Array(kept).withUnsafeBytes { write(fd, $0.baseAddress, $0.count) }
    }
}

extension CodingAgent {
    /// The agent's name in the hook log: one word.
    var logName: String {
        switch self {
        case .claudeCode: return "claude-code"
        case .antigravity: return "antigravity"
        case .opencode: return "opencode"
        case .codex: return "codex"
        }
    }
}
