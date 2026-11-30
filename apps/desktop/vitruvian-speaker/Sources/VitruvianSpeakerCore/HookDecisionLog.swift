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
        func flat(_ s: String) -> String {
            s.components(separatedBy: .newlines).joined(separator: " ")
                .replacingOccurrences(of: "\t", with: " ")
                .trimmingCharacters(in: .whitespaces)
        }
        var out = "\(time) \(agent.logName) \(decision.outcome.rawValue) \(flat(decision.reason))"
        let snippet = flat(decision.text)
        if !snippet.isEmpty {
            out += " | " + (snippet.count > snippetLength ? String(snippet.prefix(snippetLength)) + "…" : snippet)
        }
        return out
    }

    /// Appends one line. Never throws: a hook must not fail over its log.
    public func append(agent: CodingAgent, decision: HookDecision, date: Date = Date()) {
        let fm = FileManager.default
        try? fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let record = Data((Self.line(agent: agent, decision: decision, date: date) + "\n").utf8)
        if let size = (try? fm.attributesOfItem(atPath: url.path))?[.size] as? Int, size + record.count > maxBytes,
           let old = try? Data(contentsOf: url) {
            // Keep the newest half, from a line start.
            var kept = old.suffix(maxBytes / 2)
            if let newline = kept.firstIndex(of: 0x0A) { kept = kept[kept.index(after: newline)...] }
            try? (Data(kept) + record).write(to: url, options: .atomic)
            return
        }
        if !fm.fileExists(atPath: url.path) {
            fm.createFile(atPath: url.path, contents: record, attributes: [.posixPermissions: 0o600])
            return
        }
        guard let handle = try? FileHandle(forWritingTo: url) else { return }
        defer { try? handle.close() }
        _ = try? handle.seekToEnd()
        try? handle.write(contentsOf: record)
    }
}

extension CodingAgent {
    /// The agent's name in the hook log: one word.
    var logName: String {
        switch self {
        case .claudeCode: return "claude-code"
        case .antigravity: return "antigravity"
        case .opencode: return "opencode"
        }
    }
}
