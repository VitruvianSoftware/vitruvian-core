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

/// A headless agy run (`agy --print`, as the antigravity plugin's
/// `agy-delegate` starts it for another agent) is machine-to-machine work:
/// the agent that started it reports the result, so Speaker reads nothing.
/// James's own interactive sessions still read aloud.
@Suite struct AntigravityHeadlessRunTests {
    /// The command line `agy-delegate` (antigravity plugin 0.32.x) ran at
    /// 2026-12-07 07:26 PST for the scout probe Speaker then read aloud.
    static let delegatedPrompt: [String] = [
        "agy", "--model", "Gemini 4 Carbon (High)", "--print-timeout", "5m", "--dangerously-skip-permissions",
        "--disable-slash-commands", "--output-format", "json", "-p", "# Scout probe task (scratch only, no commit, no push)",
    ]
    /// The same wrapper with a prompt over 64 KB: no `-p`, the prompt on stdin.
    static let delegatedPromptOnStdin: [String] = [
        "agy", "--model", "Gemini 4 Hydrogen (High)", "--print-timeout", "25m", "--mode", "accept-edits", "--output-format", "json",
    ]

    @Test(arguments: [
        delegatedPrompt,
        delegatedPromptOnStdin,
        ["agy", "-p", "what changed?"],
        ["/Users/someone/.local/bin/agy", "--print", "what changed?"],
        ["agy", "--prompt", "what changed?"],
        ["agy", "--print=true", "what changed?"],
        ["agy", "--print-timeout=0s", "--continue"],
        ["agy", "--input-format", "stream-json", "--output-format", "stream-json"],
    ])
    func printModeCommandLinesAreHeadless(_ arguments: [String]) {
        #expect(AntigravityHook.isHeadlessCommandLine(arguments))
    }

    @Test(arguments: [
        ["agy"],
        ["agy", "--continue"],
        ["agy", "-r", "fef5f224-21d9-48b7-a9fb-73641d5465ba"],
        ["agy", "-i", "fix the bug"],
        ["agy", "--prompt-interactive", "fix the bug"],
        // Words that look like flags inside a prompt are one argument, not a flag.
        ["agy", "-i", "why does -p --print not work?"],
        // The Antigravity desktop app's own server runs its conversations' hooks.
        ["/Applications/Antigravity.app/Contents/Resources/bin/language_server", "--standalone",
         "--override_ide_name", "antigravity", "--subclient_type", "hub"],
        [],
    ])
    func interactiveCommandLinesAreNot(_ arguments: [String]) {
        #expect(!AntigravityHook.isHeadlessCommandLine(arguments))
    }

    /// A fake process table: id to (parent, command line).
    static func table(_ rows: [Int32: (Int32, [String])]) -> (parent: (Int32) -> Int32?, arguments: (Int32) -> [String]?) {
        ({ rows[$0]?.0 }, { rows[$0]?.1 })
    }

    @Test func launcherIsTheFirstAncestorThatIsNotAShell() {
        // agy runs a hook with `sh -c`; a shell may sit in between, or not.
        let viaShell = Self.table([
            90: (80, ["sh", "-c", "\"/x/tool\" --antigravity-hook"]),
            80: (70, Self.delegatedPrompt),
            70: (1, ["/bin/bash", "/x/agy-delegate.sh"]),
        ])
        #expect(AntigravityHook.launcherArguments(from: 90, parent: viaShell.parent, arguments: viaShell.arguments) == Self.delegatedPrompt)

        let loginShells = Self.table([
            90: (85, ["-zsh"]),
            85: (80, ["/bin/bash", "-c", "x"]),
            80: (1, ["agy", "--continue"]),
        ])
        #expect(AntigravityHook.launcherArguments(from: 90, parent: loginShells.parent, arguments: loginShells.arguments) == ["agy", "--continue"])

        let direct = Self.table([90: (1, ["agy"])])
        #expect(AntigravityHook.launcherArguments(from: 90, parent: direct.parent, arguments: direct.arguments) == ["agy"])
    }

    @Test func launcherIsNilWhenItCannotBeRead() {
        let unreadable = Self.table([:])
        #expect(AntigravityHook.launcherArguments(from: 90, parent: unreadable.parent, arguments: unreadable.arguments) == nil)
        let onlyShells = Self.table([
            90: (80, ["sh"]), 80: (70, ["zsh"]), 70: (60, ["bash"]), 60: (50, ["dash"]), 50: (1, ["sh"]),
        ])
        #expect(AntigravityHook.launcherArguments(from: 90, parent: onlyShells.parent, arguments: onlyShells.arguments) == nil)
        #expect(AntigravityHook.launcherArguments(from: 0, parent: unreadable.parent, arguments: unreadable.arguments) == nil)
    }

    @Test func readsTheRealProcessTable() throws {
        #expect(AntigravityHook.parentProcess(of: getpid()) == getppid())
        #expect(AntigravityHook.parentProcess(of: -1) == nil)

        // A stand-in for `agy -p …` (argv[0] `agy`) that runs a shell, as agy
        // runs a hook with `sh -c`; the shell writes down its own id.
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("hs-agy-ptable-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let pidFile = dir.appendingPathComponent("pid")
        let fakeAgy = Process()
        fakeAgy.executableURL = URL(fileURLWithPath: "/bin/bash")
        fakeAgy.arguments = [
            "-c",
            "exec -a agy /bin/bash -c '/bin/sh -c \"echo \\$\\$ > \\\"$3\\\"; sleep 10\"; true' -p --print-timeout 5m \(pidFile.path)",
        ]
        try fakeAgy.run()
        defer { fakeAgy.terminate() }
        var shell: Int32?
        for _ in 0..<200 where shell == nil {
            shell = (try? String(contentsOf: pidFile, encoding: .utf8)).flatMap { Int32($0.trimmingCharacters(in: .whitespacesAndNewlines)) }
            if shell == nil { usleep(20_000) }
        }
        let hookParent = try #require(shell)
        defer { kill(hookParent, SIGTERM) }
        #expect(hookParent != fakeAgy.processIdentifier, "the walk starts at the shell, below the stand-in")

        let launcher = AntigravityHook.launcherArguments(
            from: hookParent, parent: AntigravityHook.parentProcess(of:), arguments: AIVoiceSupervisor.processArguments)
        #expect(launcher?.first == "agy", "\(String(describing: launcher))")
        #expect(launcher.map(AntigravityHook.isHeadlessCommandLine) == true, "\(String(describing: launcher))")
    }

    // MARK: The hook

    private final class Heard: @unchecked Sendable {
        private let lock = NSLock()
        private var items: [String] = []
        func add(_ s: String) { lock.withLock { items.append(s) } }
        var all: [String] { lock.withLock { items } }
    }

    @MainActor private static func manager(_ dir: URL) -> ConfigManager {
        let m = ConfigManager(configPath: dir.appendingPathComponent("c.json"),
                              historyPath: dir.appendingPathComponent("h.json"),
                              secrets: SecretStore(fileURL: dir.appendingPathComponent("s.json")))
        m.config.enabled = true
        m.config.effectiveSpeakHome = true
        m.config.effectiveSpeakLocal = false
        m.config.structureId = "s1"
        m.config.targets = ["office": SpeakerDevice(id: "d1", type: "SPEAKER", name: "Office")]
        m.config.defaultTarget = "office"
        m.config.effectiveAnnouncementStyle = .verbatim
        return m
    }

    /// One finished turn in a scratch transcript, as the hook's stdin.
    private static func turn(in dir: URL, prompt: String, reply: String) throws -> Data {
        let logs = dir.appendingPathComponent("brain/conv-1/.system_generated/logs")
        try FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
        let transcript = logs.appendingPathComponent("transcript.jsonl")
        let lines = [
            ["step_index": 0, "type": "USER_INPUT", "source": "USER_EXPLICIT", "content": "<USER_REQUEST>\n\(prompt)\n</USER_REQUEST>"],
            ["step_index": 1, "type": "PLANNER_RESPONSE", "source": "MODEL", "content": reply],
        ].map { String(decoding: try! JSONSerialization.data(withJSONObject: $0), as: UTF8.self) }
        try lines.joined(separator: "\n").write(to: transcript, atomically: true, encoding: .utf8)
        return try JSONSerialization.data(withJSONObject: [
            "transcriptPath": transcript.path, "terminationReason": "NO_TOOL_CALL", "fullyIdle": true,
        ])
    }

    private static func run(launcher: [String]?) async throws -> (HookDecision, heard: [String], launched: [String]) {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("hs-agy-headless-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let input = try turn(
            in: dir, prompt: "Run the SpeakableNames tests in the worktree and report the exit code.",
            reply: "Bazel test exit code: 0. All 17 tests passed.")
        let manager = await manager(dir)
        let heard = Heard(), launched = Heard()
        let decision = await AntigravityHook.run(
            input: input, config: { manager }, history: BroadcastHistory(fileURL: dir.appendingPathComponent("hist.json")),
            lockDirectory: dir, launchDetached: { launched.add($0) },
            broadcaster: { text, _, _, _ in heard.add(text); return true },
            launcher: launcher)
        return (decision, heard.all, launched.all)
    }

    @Test func aDelegatedHeadlessRunReadsNothing() async throws {
        let (decision, heard, launched) = try await Self.run(launcher: Self.delegatedPrompt)
        #expect(decision.outcome == .silent)
        #expect(decision.reason.contains("headless"))
        #expect(heard.isEmpty)
        #expect(launched.isEmpty)

        let onStdin = try await Self.run(launcher: Self.delegatedPromptOnStdin)
        #expect(onStdin.0.outcome == .silent)
        #expect(onStdin.heard.isEmpty && onStdin.launched.isEmpty)
    }

    @Test func anInteractiveSessionStillReadsAloud() async throws {
        let (decision, heard, launched) = try await Self.run(launcher: ["agy", "--continue"])
        #expect(decision.outcome != .silent, "\(decision.reason)")
        #expect((heard + launched).contains { $0.contains("exit code") }, "\(heard + launched)")
    }

    @Test func anUnknownLauncherStillReadsAloud() async throws {
        // When the parent cannot be read, the hook does what it did before.
        let (decision, heard, launched) = try await Self.run(launcher: nil)
        #expect(decision.outcome != .silent, "\(decision.reason)")
        #expect((heard + launched).contains { $0.contains("exit code") }, "\(heard + launched)")
    }
}
