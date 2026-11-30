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

/// Regressions found on 2026-11-30 with real Claude Code 2.1.331 and
/// OpenCode 2.3.2 runs. The Claude Code fixture is a real session's rows
/// (`testdata/hooks/claude_code_transcript.jsonl`), redacted: three turns,
/// two typed by a person and one started by a background task finishing.
@Suite struct AgentHookRegressionTests {
    static func testdata(_ name: String) throws -> String {
        let env = ProcessInfo.processInfo.environment
        var dir = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("testdata/hooks")
        if let runfiles = env["RUNFILES_DIR"] ?? env["TEST_SRCDIR"] {
            let bazel = URL(fileURLWithPath: runfiles).appendingPathComponent(env["TEST_WORKSPACE"] ?? "_main")
                .appendingPathComponent("apps/desktop/vitruvian-speaker/testdata/hooks")
            if FileManager.default.fileExists(atPath: bazel.path) { dir = bazel }
        }
        return try String(contentsOf: dir.appendingPathComponent(name), encoding: .utf8)
    }

    /// The fixture's lines, and for each of its three `Stop`s the text of the
    /// turn's last reply plus what was on disk when that `Stop` hook ran.
    ///
    /// Claude Code runs `Stop` before the turn's last message reaches the
    /// transcript: on 2026-11-30 the hook spoke the second-to-last reply of
    /// two turns and nothing for two one-reply turns, which is exactly what
    /// reading the file without that last row gives. So each snapshot ends
    /// just before the turn's last reply row.
    struct Stop {
        var onDisk: String
        var lastReply: String
    }

    static func stops() throws -> [Stop] {
        let lines = try testdata("claude_code_transcript.jsonl").split(separator: "\n").map(String.init)
        var out: [Stop] = []
        var lastReplyRow: (index: Int, text: String)?
        for (i, line) in lines.enumerated() {
            let obj = try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any] ?? [:]
            if obj["type"] as? String == "assistant",
               let blocks = (obj["message"] as? [String: Any])?["content"] as? [[String: Any]],
               let text = blocks.first(where: { $0["type"] as? String == "text" })?["text"] as? String {
                lastReplyRow = (i, text)
            }
            if obj["type"] as? String == "system", obj["subtype"] as? String == "stop_hook_summary", let reply = lastReplyRow {
                out.append(Stop(onDisk: lines[..<reply.index].joined(separator: "\n") + "\n", lastReply: reply.text))
                lastReplyRow = nil
            }
        }
        return out
    }

    private final class Calls: @unchecked Sendable {
        private let lock = NSLock()
        private var items: [String] = []
        func add(_ s: String) { lock.withLock { items.append(s) } }
        var all: [String] { lock.withLock { items } }
    }

    @MainActor static func manager(_ dir: URL) -> ConfigManager {
        let m = ConfigManager(configPath: dir.appendingPathComponent("c.json"),
                              historyPath: dir.appendingPathComponent("h.json"),
                              secrets: SecretStore(fileURL: dir.appendingPathComponent("s.json")))
        m.config.enabled = true
        m.config.effectiveSpeakHome = true
        m.config.effectiveSpeakLocal = false
        m.config.structureId = "s1"
        m.config.targets = ["kitchen": SpeakerDevice(id: "d1", type: "SPEAKER", name: "Kitchen speaker")]
        m.config.defaultTarget = "kitchen"
        m.config.effectiveAnnouncementStyle = .verbatim
        return m
    }

    /// Runs the Claude Code hook on `onDisk` as Claude Code 2.1.331 calls it,
    /// `last_assistant_message` included; returns what reached the speaker.
    static func runClaude(onDisk: String, lastReply: String?) async throws -> [String] {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("speaker-hook-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let transcript = dir.appendingPathComponent("session.jsonl")
        try onDisk.write(to: transcript, atomically: true, encoding: .utf8)
        var payload: [String: Any] = [
            "session_id": "00000000-0000-0000-0000-000000000000", "transcript_path": transcript.path,
            "cwd": "/Users/me/project", "hook_event_name": "Stop", "stop_hook_active": false,
        ]
        if let lastReply { payload["last_assistant_message"] = lastReply }
        let manager = await manager(dir)
        let sent = Calls()
        await ClaudeStopHook.run(
            input: try JSONSerialization.data(withJSONObject: payload), config: { manager },
            history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")), lockDirectory: dir,
            launchDetached: { _ in Issue.record("nothing goes detached here") }
        ) { text, _, _, _ in
            sent.add(text)
            return true
        }
        return sent.all
    }

    @Test func theFixtureHoldsThreeTurns() throws {
        #expect(try Self.stops().count == 3)
    }

    @Test func aTypedPromptsReplyIsSpokenThoughTheTranscriptLagsBehind() async throws {
        let stops = try Self.stops()
        for stop in stops.prefix(2) {
            let spoken = try await Self.runClaude(onDisk: stop.onDisk, lastReply: stop.lastReply)
            #expect(spoken.count == 1)
            #expect(spoken.first?.contains(stop.lastReply.prefix(20)) == true, "spoke \(spoken), not the turn's last reply")
        }
    }

    @Test func aTurnABackgroundTaskStartedStaysSilent() async throws {
        let stop = try Self.stops()[2]
        // Before the fix this turn spoke "Reply 4": the reader took the turn
        // to start at the person's earlier prompt and read past the
        // `<task-notification>` that really started it.
        #expect(try await Self.runClaude(onDisk: stop.onDisk, lastReply: stop.lastReply).isEmpty)
        #expect(try await Self.runClaude(onDisk: stop.onDisk, lastReply: nil).isEmpty)
    }

    // MARK: OpenCode

    @Test func theOpenCodePluginWaitsForOpenCode23sTurnEnd() {
        // OpenCode 2.3.2's event stream ends a turn with
        // `session.execution.succeeded`; it never sends `session.idle`.
        let plugin = AgentPlugins.openCodePlugin(program: "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker")
        #expect(plugin.contains("\"session.execution.succeeded\""))
        #expect(!plugin.contains("event.type !== \"session.idle\""))
    }

    @Test func openCode23sContextReadsAsATurn() throws {
        // `ctx.session.context` as OpenCode 2.3.2 returned it, redacted.
        let data = Data(try Self.testdata("opencode_context.json").utf8)
        let messages = try JSONSerialization.jsonObject(with: data) as? [[String: Any]] ?? []
        #expect(ClaudeStopHook.textToSpeak(entries: OpenCodeHook.parseMessages(messages)) == "OpenCode speaker test.")
    }
}
