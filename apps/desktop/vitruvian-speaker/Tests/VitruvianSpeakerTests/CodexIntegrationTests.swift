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

private func scratch() -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-speaker-codex-\(UUID().uuidString)")
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private let app = "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker"
private let movedApp = "/Users/example/Downloads/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker"

/// What this Mac's `~/.codex/hooks.json` held when Codex 0.173 support was
/// written: one SessionStart hook from another tool.
private let foreignHooks = """
{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "/bin/sh -c 'rex __internal session-start --agent codex 2>/dev/null || true'",
            "timeout": 5
          }
        ]
      }
    ]
  }
}

"""

private func hooksFile(_ home: URL) -> URL { home.appendingPathComponent(".codex/hooks.json") }

private func write(_ text: String, to url: URL) throws {
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try text.write(to: url, atomically: true, encoding: .utf8)
}

private func json(_ url: URL) throws -> [String: Any] {
    try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any] ?? [:]
}

private func stopHandlers(_ url: URL) throws -> [[String: Any]] {
    let hooks = try json(url)["hooks"] as? [String: Any]
    let groups = hooks?["Stop"] as? [[String: Any]] ?? []
    return groups.flatMap { $0["hooks"] as? [[String: Any]] ?? [] }
}

/// Installing, updating and removing the Codex hook: in `~/.codex/hooks.json`,
/// beside a hook another tool wrote, which must survive all of it.
@Suite struct CodexInstallTests {
    @Test func installAddsOneStopHookAndKeepsTheForeignOne() throws {
        let home = scratch()
        try write(foreignHooks, to: hooksFile(home))
        let a = AgentIntegration(home: home, executablePath: app)
        #expect(a.status(of: .codex).hook == .notInstalled)

        try a.installHook(for: .codex)

        let stop = try stopHandlers(hooksFile(home))
        #expect(stop.count == 1)
        #expect(stop.first?["type"] as? String == "command")
        #expect(stop.first?["command"] as? String == "\"\(app)\" --codex-hook")
        #expect(stop.first?["timeout"] as? Int == 10)
        // rex's SessionStart hook is exactly as it was.
        let hooks = try json(hooksFile(home))["hooks"] as? [String: Any]
        let session = (hooks?["SessionStart"] as? [[String: Any]])?.first?["hooks"] as? [[String: Any]]
        #expect(session?.count == 1)
        #expect(session?.first?["command"] as? String == "/bin/sh -c 'rex __internal session-start --agent codex 2>/dev/null || true'")
        #expect(session?.first?["timeout"] as? Int == 5)
        #expect(a.status(of: .codex).hook == .installed)
        #expect(a.status(of: .codex).hookProgram == app)
    }

    @Test func installKeepsTheFilesLayoutAndTheKeyOrder() throws {
        let home = scratch()
        try write(foreignHooks, to: hooksFile(home))
        try AgentIntegration(home: home, executablePath: app).installHook(for: .codex)
        let text = try String(contentsOf: hooksFile(home), encoding: .utf8)
        // Everything rex's hook said is still there, line for line, in order.
        #expect(text.hasPrefix(String(foreignHooks.dropLast(7))), "the foreign part is untouched:\n\(text)")
        #expect(text.contains("\"SessionStart\""))
        #expect(text.range(of: "\"SessionStart\"")!.lowerBound < text.range(of: "\"Stop\"")!.lowerBound)
        #expect(text.hasSuffix("\n"))
    }

    @Test func installKeepsAFourSpaceIndentAndATabIndent() throws {
        for unit in ["    ", "\t"] {
            let home = scratch()
            try write(foreignHooks.replacingOccurrences(of: "  ", with: unit), to: hooksFile(home))
            try AgentIntegration(home: home, executablePath: app).installHook(for: .codex)
            let text = try String(contentsOf: hooksFile(home), encoding: .utf8)
            #expect(text.contains("\n\(unit)\"hooks\": {"))
            #expect(!text.contains("\n  \""), "an indent of \(unit.debugDescription) stays")
        }
    }

    @Test func installingTwiceWritesNothingTheSecondTime() throws {
        let home = scratch()
        try write(foreignHooks, to: hooksFile(home))
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        let first = try Data(contentsOf: hooksFile(home))
        let stamp = try FileManager.default.attributesOfItem(atPath: hooksFile(home).path)[.modificationDate] as? Date
        Thread.sleep(forTimeInterval: 0.05)
        try a.installHook(for: .codex)
        #expect(try Data(contentsOf: hooksFile(home)) == first)
        #expect(try FileManager.default.attributesOfItem(atPath: hooksFile(home).path)[.modificationDate] as? Date == stamp)
        #expect(try stopHandlers(hooksFile(home)).count == 1)
    }

    @Test func installCreatesTheFileAndItsFolder() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        #expect(!FileManager.default.fileExists(atPath: hooksFile(home).path))
        try a.installHook(for: .codex)
        #expect(try stopHandlers(hooksFile(home)).count == 1)
        #expect(a.status(of: .codex).hook == .installed)
    }

    @Test func removeTakesOutOnlyOurEntry() throws {
        let home = scratch()
        try write(foreignHooks, to: hooksFile(home))
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        try a.removeHook(for: .codex)
        #expect(try String(contentsOf: hooksFile(home), encoding: .utf8) == foreignHooks)
        #expect(a.status(of: .codex).hook == .notInstalled)
        // Nothing to remove is not an error, and changes nothing.
        try a.removeHook(for: .codex)
        #expect(try String(contentsOf: hooksFile(home), encoding: .utf8) == foreignHooks)
    }

    @Test func aForeignStopHookSurvivesInstallAndRemove() throws {
        let home = scratch()
        try write("""
        {
          "hooks": {
            "Stop": [
              {
                "hooks": [
                  { "type": "command", "command": "notify-me --done", "timeout": 3 },
                  { "type": "command", "command": "\\"\(app)\\" --codex-hook", "timeout": 10 }
                ]
              },
              { "hooks": [ { "type": "command", "command": "other-tool stop" } ] }
            ]
          }
        }
        """, to: hooksFile(home))
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        #expect(try stopHandlers(hooksFile(home)).compactMap { $0["command"] as? String }
            == ["notify-me --done", "\"\(app)\" --codex-hook", "other-tool stop"], "ours stays where it was, once")
        try a.removeHook(for: .codex)
        #expect(try stopHandlers(hooksFile(home)).compactMap { $0["command"] as? String } == ["notify-me --done", "other-tool stop"])
    }

    @Test func aMovedAppIsRepairedInPlace() throws {
        let home = scratch()
        try write(foreignHooks, to: hooksFile(home))
        try AgentIntegration(home: home, executablePath: movedApp).installHook(for: .codex)

        let a = AgentIntegration(home: home, executablePath: app)
        let status = a.status(of: .codex)
        #expect(status.hook == .stale("\"\(movedApp)\" --codex-hook"))
        #expect(status.hookProgram == movedApp)

        a.repairHookIfMoved(extensionProgramExists: { _ in false }, choice: nil)
        #expect(a.status(of: .codex).hook == .installed)
        let stop = try stopHandlers(hooksFile(home))
        #expect(stop.count == 1, "the old path is replaced, not added to")
        #expect(stop.first?["command"] as? String == "\"\(app)\" --codex-hook")
        let hooks = try json(hooksFile(home))["hooks"] as? [String: Any]
        #expect(hooks?["SessionStart"] != nil)
    }

    @Test func aHandEditedEntryShowsAsNeedingAnUpdate() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        let edited = try String(contentsOf: hooksFile(home), encoding: .utf8).replacingOccurrences(of: "\"timeout\": 10", with: "\"timeout\": 600")
        try write(edited, to: hooksFile(home))
        #expect(a.status(of: .codex).hook == .stale("\"\(app)\" --codex-hook"))
        try a.installHook(for: .codex)
        #expect(a.status(of: .codex).hook == .installed)
        #expect(try stopHandlers(hooksFile(home)).first?["timeout"] as? Int == 10)
    }

    @Test func aSymlinkedHooksFileIsWrittenThroughAndStaysALink() throws {
        let home = scratch()
        let dotfiles = scratch().appendingPathComponent("dotfiles/.codex")
        let real = dotfiles.appendingPathComponent("hooks.json")
        try write(foreignHooks, to: real)
        try FileManager.default.createDirectory(at: hooksFile(home).deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: hooksFile(home), withDestinationURL: real)

        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        #expect((try? FileManager.default.destinationOfSymbolicLink(atPath: hooksFile(home).path)) == real.path, "the link is still a link")
        #expect(try stopHandlers(real).count == 1, "the file it points to has the hook")
        #expect(a.status(of: .codex).hook == .installed)

        try a.removeHook(for: .codex)
        #expect((try? FileManager.default.destinationOfSymbolicLink(atPath: hooksFile(home).path)) == real.path)
        #expect(try String(contentsOf: real, encoding: .utf8) == foreignHooks)
    }

    @Test func aRelativeSymlinkIsFollowedToo() throws {
        let home = scratch()
        let real = home.appendingPathComponent("dotfiles/hooks.json")
        try write(foreignHooks, to: real)
        try FileManager.default.createDirectory(at: hooksFile(home).deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(atPath: hooksFile(home).path, withDestinationPath: "../dotfiles/hooks.json")
        try AgentIntegration(home: home, executablePath: app).installHook(for: .codex)
        #expect(try stopHandlers(real).count == 1)
        #expect((try? FileManager.default.destinationOfSymbolicLink(atPath: hooksFile(home).path)) == "../dotfiles/hooks.json")
    }

    @Test func aFileKeepsItsPermissions() throws {
        let home = scratch()
        try write(foreignHooks, to: hooksFile(home))
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: hooksFile(home).path)
        try AgentIntegration(home: home, executablePath: app).installHook(for: .codex)
        let mode = try FileManager.default.attributesOfItem(atPath: hooksFile(home).path)[.posixPermissions] as? NSNumber
        #expect(mode?.intValue == 0o600)
    }

    @Test func aFileThatIsNotJSONIsLeftAloneAndReported() throws {
        let home = scratch()
        try write("{ not json", to: hooksFile(home))
        let a = AgentIntegration(home: home, executablePath: app)
        #expect(throws: AgentIntegrationError.corruptSettingsFile(hooksFile(home).path)) { try a.installHook(for: .codex) }
        #expect(throws: AgentIntegrationError.corruptSettingsFile(hooksFile(home).path)) { try a.removeHook(for: .codex) }
        #expect(try String(contentsOf: hooksFile(home), encoding: .utf8) == "{ not json")
        #expect(a.status(of: .codex).hook == .notInstalled)
    }

    @Test func aHookThatRunsAnotherProgramIsRefused() {
        let a = AgentIntegration(home: scratch(), executablePath: "/usr/bin/true")
        #expect(throws: AgentIntegrationError.notVitruvianSpeaker("/usr/bin/true")) { try a.installHook(for: .codex) }
    }

    @Test func codexIsNotInstalledUntilItsFolderExists() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        #expect(a.status(of: .codex).isInstalled == false)
        try FileManager.default.createDirectory(at: home.appendingPathComponent(".codex"), withIntermediateDirectories: true)
        #expect(a.status(of: .codex).isInstalled)
        #expect(a.status(of: .codex).section == .hook)
    }

    @Test func syncPluginsInstallsRepairsAndRemovesByTheCodexSwitch() throws {
        let home = scratch()
        try write(foreignHooks, to: hooksFile(home))
        let a = AgentIntegration(home: home, executablePath: app)
        var config = SpeakerConfig()
        a.syncPlugins(config: config, installMissing: true, extensionProgramExists: { _ in false }, choice: nil)
        #expect(a.status(of: .codex).hook == .installed)

        config.setAnnounces(.codex, false)
        a.syncPlugins(config: config, installMissing: true, extensionProgramExists: { _ in false }, choice: nil)
        #expect(a.status(of: .codex).hook == .notInstalled)
        #expect(try String(contentsOf: hooksFile(home), encoding: .utf8) == foreignHooks)
    }

    @Test func theLabelsNameCodex() {
        #expect(CodingAgent.codex.displayName == "Codex")
        #expect(CodingAgent.codex.hookArgument == "--codex-hook")
        #expect(CodingAgent.codex.hookLocationName == "~/.codex/hooks.json")
        #expect(CodingAgent.codex.hookFootnote.contains("/hooks"), "it says Codex asks for trust")
        #expect(HookDecisionLog.line(agent: .codex, decision: .silent("x")).contains(" codex silent x"))
        #expect(SourceLabel.spokenName(.codex) == "Codex")
        #expect(BroadcastSource(name: "codex") == .codex)
        #expect(BroadcastSource.from(.codex).agent == .codex)
        #expect(BroadcastSource.inferred(from: ["CODEX_THREAD_ID": "019e0000-0000-7000-8000-000000000001"]) == .codex)
        #expect(BroadcastSource.inferred(from: ["CODEX_THREAD_ID": ""]) == .user)
        #expect(DetachedAnnouncement.arguments(text: "hi", agent: .codex) == ["--announce", "hi", "--source", "codex"])
        #expect(VitruvianSpeakerCommandLine.parse(["--codex-hook"]) == .stopHook(.codex))
    }

    @Test func codexHomeFollowsCodexHomeOnlyForTheRealHome() {
        let scratchHome = scratch()
        #expect(CodexHooksFile.codexHome(home: scratchHome, environment: ["CODEX_HOME": "/tmp/elsewhere"]).path
            == scratchHome.appendingPathComponent(".codex").path, "a scratch home never reaches outside itself")
        let real = FileManager.default.homeDirectoryForCurrentUser
        #expect(CodexHooksFile.codexHome(home: real, environment: ["CODEX_HOME": "/tmp/elsewhere"]).path == "/tmp/elsewhere")
        #expect(CodexHooksFile.codexHome(home: real, environment: [:]).path == real.appendingPathComponent(".codex").path)
    }
}

/// The older `notify` setting in `config.toml`: when it also runs Speaker,
/// every reply is spoken twice.
@Suite struct CodexNotifyTests {
    private func config(_ home: URL) -> URL { home.appendingPathComponent(".codex/config.toml") }

    private let toml = """
    # my codex settings
    model = "gpt-5"
    notify = [
        "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker", # speaks it
        "--say",
    ]

    [projects."/Users/example/project"]
    trust_level = "trusted"
    notify = ["not-the-top-level-one"]

    """

    @Test func aNotifyThatRunsSpeakerMakesTheHookSpeakTwice() throws {
        let home = scratch()
        try write(toml, to: config(home))
        let a = AgentIntegration(home: home, executablePath: app)
        #expect(a.status(of: .codex).speaksTwice == false, "no hook yet: one voice")
        try a.installHook(for: .codex)
        let status = a.status(of: .codex)
        #expect(status.rivalHook?.lastPathComponent == "config.toml")
        #expect(status.speaksTwice)
        #expect(status.speaksTwiceWarning?.contains("config.toml") == true)
    }

    @Test func aNotifyForSomethingElseIsNotARival() throws {
        let home = scratch()
        try write("notify = [\"python3\", \"/Users/example/notify.py\"]\n", to: config(home))
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        #expect(a.status(of: .codex).rivalHook == nil)
        #expect(a.status(of: .codex).speaksTwice == false)
    }

    @Test func aNotifyUnderATableIsNotTheTopLevelOne() throws {
        let home = scratch()
        try write("[tui]\nnotify = [\"VitruvianSpeaker\"]\n", to: config(home))
        #expect(CodexHooksFile.notifyRunsSpeaker(configAt: config(home)) == false)
    }

    @Test func disablingTheRivalCommentsOutOnlyThatSettingAndKeepsTheRest() throws {
        let home = scratch()
        try write(toml, to: config(home))
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: config(home).path)
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        try a.disableRivalHook(for: .codex)

        let text = try String(contentsOf: config(home), encoding: .utf8)
        #expect(text.contains("model = \"gpt-5\""))
        #expect(text.contains("# my codex settings"))
        #expect(text.contains("trust_level = \"trusted\""))
        #expect(text.contains("notify = [\"not-the-top-level-one\"]\n"), "the project's own notify is untouched")
        #expect(text.contains("# notify = [\n#     \"/Applications/Vitruvian Speaker.app"))
        #expect(!text.contains("\nnotify = [\n"))
        #expect(a.status(of: .codex).rivalHook == nil)
        #expect(a.status(of: .codex).speaksTwice == false)
        #expect((try FileManager.default.attributesOfItem(atPath: config(home).path)[.posixPermissions] as? NSNumber)?.intValue == 0o600)
    }

    @Test func disablingTheRivalWritesThroughASymlinkedConfig() throws {
        let home = scratch()
        let real = scratch().appendingPathComponent("dotfiles/config.toml")
        try write(toml, to: real)
        try FileManager.default.createDirectory(at: config(home).deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: config(home), withDestinationURL: real)
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        try a.disableRivalHook(for: .codex)
        #expect((try? FileManager.default.destinationOfSymbolicLink(atPath: config(home).path)) == real.path)
        #expect(try String(contentsOf: real, encoding: .utf8).contains("# notify = ["))
    }

    @Test func aSingleLineNotifyIsFoundAndDisabled() {
        let text = "notify = [\"speaker-broadcast\", \"x\"]\nmodel = \"o3\"\n"
        let lines = text.components(separatedBy: "\n")
        #expect(CodexHooksFile.notifyLines(in: lines) == 0..<1)
        let disabled = CodexHooksFile.disablingNotify(in: text)
        #expect(disabled?.hasSuffix("# notify = [\"speaker-broadcast\", \"x\"]\nmodel = \"o3\"\n") == true)
        #expect(CodexHooksFile.disablingNotify(in: "model = \"o3\"\n") == nil)
    }
}

/// What the scout found wrong with the first version: a symlinked
/// instruction file replaced by a plain one, an unlocked read-modify-write,
/// and an "ours" test that any command with the flag in it passed.
@Suite struct CodexSafetyTests {
    private func agentsFile(_ home: URL) -> URL { home.appendingPathComponent(".codex/AGENTS.md") }

    @Test func aSymlinkedAgentsFileKeepsItsLinkWhenInstallStripsTheOldInstruction() throws {
        let home = scratch()
        let dotfiles = scratch().appendingPathComponent("dotfiles/.codex")
        let real = dotfiles.appendingPathComponent("AGENTS.md")
        let a = AgentIntegration(home: home, executablePath: app)
        try write("# My rules\n\(a.broadcastInstructionLine)\nBe brief.\n", to: real)
        try FileManager.default.createDirectory(at: agentsFile(home).deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: agentsFile(home), withDestinationURL: real)

        try a.installHook(for: .codex)

        #expect((try? FileManager.default.destinationOfSymbolicLink(atPath: agentsFile(home).path)) == real.path, "the link is still a link")
        let text = try String(contentsOf: real, encoding: .utf8)
        #expect(text == "# My rules\nBe brief.\n", "the file it points to lost the old line:\n\(text)")
    }

    @Test func aSymlinkedAgentsFileKeepsItsLinkWhenTheInstructionIsAdded() throws {
        let home = scratch()
        let real = scratch().appendingPathComponent("dotfiles/.codex/AGENTS.md")
        try write("# My rules\n", to: real)
        try FileManager.default.createDirectory(at: agentsFile(home).deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: agentsFile(home), withDestinationURL: real)
        let a = AgentIntegration(home: home, executablePath: app)

        try a.addBroadcastInstruction(for: .codex)

        #expect((try? FileManager.default.destinationOfSymbolicLink(atPath: agentsFile(home).path)) == real.path)
        #expect(try String(contentsOf: real, encoding: .utf8).contains(a.broadcastInstructionLine))
    }

    /// Runs `operation` on another thread while this one holds the file
    /// lock for `url`, and checks the file is still `expected` once the
    /// writer is waiting on that lock (`FileLock.waiters`): a writer that did
    /// not wait would never be counted there, and fails at that wait. Then
    /// lets go and checks the operation finishes and changed it.
    private func expectWaitsForTheFileLock(
        url: URL, expected: String, _ operation: @escaping @Sendable () throws -> Void
    ) throws {
        final class Box: @unchecked Sendable { var outcome: Result<Void, Error>? }
        let box = Box()
        let started = DispatchSemaphore(value: 0)
        let finished = DispatchSemaphore(value: 0)
        let lockURL = CodexHooksFile.lockURL(for: url)
        let deadline = Date().addingTimeInterval(waitLeftSeconds())
        try FileLock.withExclusiveLock(at: lockURL) {
            Thread.detachNewThread {
                started.signal()
                box.outcome = Result { try operation() }
                finished.signal()
            }
            started.wait()
            while FileLock.waiters(at: lockURL) == 0 {
                guard Date() < deadline else {
                    Issue.record("the writer never waited for the lock")
                    break
                }
                usleep(1000)
            }
            let held = try String(contentsOf: url, encoding: .utf8)
            #expect(held == expected, "the writer did not wait for the lock")
        }
        #expect(finished.wait(timeout: .now() + max(0, deadline.timeIntervalSinceNow)) == .success)
        try box.outcome?.get()
        #expect(try String(contentsOf: url, encoding: .utf8) != expected, "the writer did its work once the lock was free")
    }

    @Test func anInstallWaitsForAnotherWriterHoldingTheFileLock() throws {
        let url = hooksFile(scratch())
        try write(foreignHooks, to: url)
        try expectWaitsForTheFileLock(url: url, expected: foreignHooks) {
            try CodexHooksFile.install(command: "\"\(app)\" --codex-hook", at: url)
        }
        #expect(try stopHandlers(url).count == 1)
    }

    @Test func aRemovalWaitsForAnotherWriterHoldingTheFileLock() throws {
        let url = hooksFile(scratch())
        try write(foreignHooks, to: url)
        try CodexHooksFile.install(command: "\"\(app)\" --codex-hook", at: url)
        let installed = try String(contentsOf: url, encoding: .utf8)
        try expectWaitsForTheFileLock(url: url, expected: installed) {
            try CodexHooksFile.remove(at: url)
        }
        #expect(try stopHandlers(url).isEmpty)
    }

    @Test func turningOffTheRivalNotifyWaitsForAnotherWriterHoldingTheFileLock() throws {
        let url = hooksFile(scratch()).deletingLastPathComponent().appendingPathComponent("config.toml")
        let toml = "model = \"gpt-5\"\nnotify = [\"speaker-broadcast\", \"x\"]\n"
        try write(toml, to: url)
        try expectWaitsForTheFileLock(url: url, expected: toml) {
            try CodexHooksFile.disableNotify(at: url)
        }
        #expect(try String(contentsOf: url, encoding: .utf8).contains("# notify = ["))
    }

    @Test func otherHooksAndKeysSurviveWhateverTheFilesLayout() throws {
        // Compact, one line: the layout may be tidied, the content is not touched.
        let compact = #"{"description":"mine","hooks":{"SessionStart":[{"matcher":"startup","hooks":[{"type":"command","command":"rex start","timeout":5}]}],"Stop":[{"hooks":[{"type":"command","command":"notify-me --stop","timeout":3}]}]}}"#
        let url = hooksFile(scratch())
        try write(compact, to: url)
        func others() throws -> (String?, [[String: Any]], [String]) {
            let root = try json(url)
            let hooks = root["hooks"] as? [String: Any]
            let start = ((hooks?["SessionStart"] as? [[String: Any]])?.first?["hooks"] as? [[String: Any]]) ?? []
            let stop = try stopHandlers(url).compactMap { $0["command"] as? String }
            return (root["description"] as? String, start, stop)
        }
        try CodexHooksFile.install(command: "\"\(app)\" --codex-hook", at: url)
        var seen = try others()
        #expect(seen.0 == "mine")
        #expect(seen.1.first?["command"] as? String == "rex start")
        #expect(seen.1.first?["timeout"] as? Int == 5)
        #expect(Set(seen.2) == ["notify-me --stop", "\"\(app)\" --codex-hook"])
        try CodexHooksFile.remove(at: url)
        seen = try others()
        #expect(seen.0 == "mine")
        #expect(seen.1.first?["command"] as? String == "rex start")
        #expect(seen.2 == ["notify-me --stop"])
        let matcher = ((try json(url)["hooks"] as? [String: Any])?["SessionStart"] as? [[String: Any]])?.first?["matcher"] as? String
        #expect(matcher == "startup")
    }

    @Test func onlyOurOwnProgramWithTheFlagIsOurs() {
        #expect(CodexHooksFile.isOurCommand("\"\(app)\" --codex-hook"))
        #expect(CodexHooksFile.isOurCommand("\"\(movedApp)\" --codex-hook"))
        #expect(CodexHooksFile.isOurCommand("\"/Users/x/Library/Application Support/Atrium/Tools/dev.vitruvian.speaker/bin/tool\" --codex-hook"))
        #expect(!CodexHooksFile.isOurCommand("/usr/local/bin/other-tool --codex-hook"))
        #expect(!CodexHooksFile.isOurCommand("/bin/sh -c 'echo --codex-hook'"))
        #expect(!CodexHooksFile.isOurCommand("/usr/local/bin/other-tool \"\(app)\" --codex-hook"))
        #expect(!CodexHooksFile.isOurCommand("\"\(app)\" --codex-hook --extra"))
        #expect(!CodexHooksFile.isOurCommand("\"\(app)\" --claude-stop-hook"))
    }

    @Test func aForeignHookThatMentionsOurFlagIsNeverRewrittenOrRemoved() throws {
        let home = scratch()
        let url = hooksFile(home)
        let foreign = """
        {
          "hooks": {
            "Stop": [
              {
                "hooks": [
                  { "type": "command", "command": "/usr/local/bin/other-tool --codex-hook", "timeout": 3 },
                  { "type": "command", "command": "/bin/sh -c 'echo --codex-hook'" }
                ]
              }
            ]
          }
        }

        """
        try write(foreign, to: url)
        let a = AgentIntegration(home: home, executablePath: app)
        #expect(a.status(of: .codex).hook == .notInstalled, "a foreign command is not our hook")

        try a.installHook(for: .codex)
        var commands = try stopHandlers(url).compactMap { $0["command"] as? String }
        #expect(commands.count == 3)
        #expect(commands.contains("/usr/local/bin/other-tool --codex-hook"))
        #expect(commands.contains("/bin/sh -c 'echo --codex-hook'"))
        #expect(commands.contains("\"\(app)\" --codex-hook"))

        try a.removeHook(for: .codex)
        commands = try stopHandlers(url).compactMap { $0["command"] as? String }
        #expect(commands == ["/usr/local/bin/other-tool --codex-hook", "/bin/sh -c 'echo --codex-hook'"])
        #expect(try stopHandlers(url).first?["timeout"] as? Int == 3)
    }
}

/// Codex 0.173 has a `hooks` feature, on unless `config.toml` turns it off.
/// With it off our Stop hook never runs, so Settings must say so rather
/// than show Codex as set up.
@Suite struct CodexHooksSwitchedOffTests {
    private func config(_ home: URL) -> URL { home.appendingPathComponent(".codex/config.toml") }

    @Test func hooksTurnedOffInTheFeaturesTableShowAsSwitchedOff() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        // Trusted in Codex, so only the switch decides.
        let hash = try #require(CodexHooksFile.trustHash(ofStopHandler: CodexHooksFile.entry(command: "\"\(app)\" --codex-hook")))
        try write("[hooks.state.\"\(hooksFile(home).path):stop:0:0\"]\ntrusted_hash = \"\(hash)\"\n", to: config(home))
        #expect(!a.status(of: .codex).disabledInAgent)
        #expect(a.status(of: .codex).isConfigured)

        try write("model = \"o4\"\n\n[features]\nhooks = false # off for now\n", to: config(home))
        let status = a.status(of: .codex)
        #expect(status.disabledInAgent)
        #expect(!status.isConfigured)
        #expect(status.disabledWarning?.contains("hooks = false") == true, "\(status.disabledWarning ?? "-")")
    }

    @Test func everyWayTomlCanSayHooksAreOffIsRead() {
        for text in [
            "[features]\nhooks = false\n",
            "[features]\nother = true\n  hooks=false\n[projects.\"/x\"]\ntrust_level = \"trusted\"\n",
            "features.hooks = false\n",
            "features = { hooks = false, other = true }\n",
            // Checked against codex-cli 0.173.0: each of these turns hooks off.
            "model = \"o4\"\r\n[features]\r\nhooks = false\r\n",
            "[\"features\"]\nhooks = false\n",
            "[ 'features' ]\n\"hooks\" = false\n",
            "\"features\".'hooks' = false\n",
            "features = { other = \"a,b\", \"hooks\" = false }\n",
            "[features]\nhooks = false\r\n[projects.\"/x\"]\n",
        ] {
            #expect(CodexHooksFile.hooksSwitchedOff(inConfig: text), "should read as off:\n\(text)")
        }
    }

    @Test func hooksOnOrOffSomewhereElseDoNotCount() {
        for text in [
            "",
            "[features]\nhooks = true\n",
            "[features]\n# hooks = false\n",
            "[profiles.work.features]\nhooks = false\n",
            "[features]\nplugin_hooks = false\n",
            "[other]\nhooks = false\n",
            "notify = [\"hooks = false\"]\n",
            "[features]\r\nhooks = true\r\n",
            "[\"features.x\"]\nhooks = false\n",
            "features = { other = \"hooks = false\" }\n",
            "[features]\nhooks = \"false\"\n",
            "[[skills]]\nfeatures.hooks = false\n",
        ] {
            #expect(!CodexHooksFile.hooksSwitchedOff(inConfig: text), "should read as on:\n\(text)")
        }
    }
}

/// Codex 0.173 runs a hook only when the person trusted that exact hook (its
/// "Hooks need review" screen, or `/hooks`) and has not switched it off
/// there; otherwise it skips it without a word (`codex exec` too). Speaker
/// must not call such a hook working. Codex keeps the state in `config.toml`
/// as `[hooks.state."<hooks.json path>:stop:<group>:<handler>"]` with a
/// `trusted_hash` and, once switched off, `enabled = false`. Every shape here
/// was written by codex-cli 0.173.0 on 2026-12-04.
@Suite struct CodexHookTrustTests {
    private func config(_ home: URL) -> URL { home.appendingPathComponent(".codex/config.toml") }
    private let ourCommand = "\"\(app)\" --codex-hook"

    /// The hash Codex records when the person trusts the hook Speaker writes.
    private func ourHash(_ command: String? = nil) throws -> String {
        try #require(CodexHooksFile.trustHash(ofStopHandler: CodexHooksFile.entry(command: command ?? ourCommand)))
    }

    private func state(_ home: URL, group: Int = 0, handler: Int = 0, path: String? = nil,
                       hash: String?, enabled: Bool? = nil) -> String {
        let file = path ?? hooksFile(home).path
        var text = "[hooks.state]\n\n[hooks.state.\"\(file):stop:\(group):\(handler)\"]\n"
        if let hash { text += "trusted_hash = \"\(hash)\"\n" }
        if let enabled { text += "enabled = \(enabled)\n" }
        return text
    }

    /// The two hashes codex-cli 0.173.0 itself recorded on 2026-12-04, for
    /// the Speaker hook as installed on this Mac and for another one: the
    /// reference the rest of this suite stands on.
    @Test func theHashIsTheOneCodexRecords() throws {
        let speaker = CodexHooksFile.entry(command: "\"/Users/james/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.speaker/bin/tool\" --codex-hook")
        #expect(CodexHooksFile.trustHash(ofStopHandler: speaker)
                == "sha256:354bfe6992401a42d03c2934d2e0d62150802d8558ca793340e05eafdace5957")
        let other = OrderedJSON.Node.object([
            .init(key: "type", value: .string("command")),
            .init(key: "command", value: .string("/usr/bin/true")),
            .init(key: "timeout", value: .literal("5")),
        ])
        #expect(CodexHooksFile.trustHash(ofStopHandler: other)
                == "sha256:16f52c5d3a34fb782ded821e4ac5b18b8cdef051e176b849d06dbfcec407aa7e")
    }

    /// Codex fills in what a handler leaves out before hashing it, so these
    /// pairs hash alike, and changing any field Codex keeps changes the hash.
    @Test func theHashFollowsCodexsNormalisation() throws {
        func hash(_ members: [(String, OrderedJSON.Node)]) -> String? {
            CodexHooksFile.trustHash(ofStopHandler: .object(members.map { .init(key: $0.0, value: $0.1) }))
        }
        let base: [(String, OrderedJSON.Node)] = [("type", .string("command")), ("command", .string("/bin/x"))]
        let noTimeout = try #require(hash(base))
        #expect(hash(base + [("timeout", .literal("600"))]) == noTimeout, "no timeout means 600 for Stop")
        #expect(hash(base + [("timeout", .literal("null"))]) == noTimeout)
        #expect(hash(base + [("async", .literal("false"))]) == noTimeout, "async defaults to false")
        #expect(hash(base + [("statusMessage", .literal("null"))]) == noTimeout)
        #expect(hash(base + [("commandWindows", .string("x.exe"))]) == noTimeout, "Codex drops commandWindows")
        #expect(hash(base + [("additionalContextLimit", .literal("5"))]) == noTimeout, "Stop drops it")
        #expect(hash(base + [("matcher", .string("*"))]) == noTimeout, "a key Codex does not know is ignored")
        #expect(hash(base + [("timeout", .literal("0"))]) == hash(base + [("timeout", .literal("1"))]), "at least 1")
        for changed in [
            base + [("timeout", .literal("10"))],
            base + [("async", .literal("true"))],
            base + [("statusMessage", .string("Speaking"))],
            base + [("onFailure", .string("block"))],
            [("type", .string("command")), ("command", .string("/bin/y"))],
        ] {
            #expect(hash(changed) != noTimeout)
        }
        #expect(hash([("type", .string("mcp_tool")), ("command", .string("/bin/x"))]) == nil)
        #expect(hash(base + [("timeout", .literal("1.5"))]) == nil, "Codex would not load it")
        #expect(CodexHooksFile.jsonString("a\"b\\c\n\u{01}/é") == "\"a\\\"b\\\\c\\n\\u0001/é\"", "serde_json's escaping")
    }

    @Test func anUntrustedHookIsInstalledButWaitsForCodex() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        let status = a.status(of: .codex)
        #expect(status.hook == .installed)
        #expect(status.awaitingApprovalInAgent)
        #expect(!status.disabledInAgent)
        #expect(!status.isConfigured, "Codex skips a hook nobody trusted")
        let warning = try #require(status.disabledWarning)
        #expect(warning.contains("Trust all and continue") && warning.contains("/hooks"), "\(warning)")
    }

    @Test func aTrustedHookIsConfigured() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        try write("model = \"o4\"\n\n" + state(home, hash: try ourHash(), enabled: true), to: config(home))
        let status = a.status(of: .codex)
        #expect(!status.awaitingApprovalInAgent)
        #expect(status.isConfigured)
        #expect(status.disabledWarning == nil)
    }

    /// Codex compares the recorded hash with the hook as it is now: one
    /// trusted for another command is "Modified since last trusted".
    @Test func aTrustForOtherContentDoesNotCount() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        try write(state(home, hash: "sha256:16f52c5d3a34fb782ded821e4ac5b18b8cdef051e176b849d06dbfcec407aa7e"), to: config(home))
        #expect(a.status(of: .codex).awaitingApprovalInAgent)
    }

    /// The case that matters most: the app moved, Speaker rewrote its hook
    /// with the new path, and the old trust no longer covers it. Codex asks
    /// again and skips the hook until then, so Speaker must say so.
    @Test func aHookSpeakerRewroteNeedsTrustingAgain() throws {
        let home = scratch()
        try AgentIntegration(home: home, executablePath: movedApp).installHook(for: .codex)
        try write(state(home, hash: try ourHash("\"\(movedApp)\" --codex-hook")), to: config(home))
        let before = AgentIntegration(home: home, executablePath: movedApp).status(of: .codex)
        #expect(!before.awaitingApprovalInAgent, "trusted as written")

        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        let after = a.status(of: .codex)
        #expect(after.hook == .installed)
        #expect(after.awaitingApprovalInAgent, "the rewritten hook is not the one that was trusted")
        #expect(after.disabledWarning?.contains("changed since you trusted it") == true)
    }

    /// Switched off in Codex's /hooks: Codex keeps the trust and writes
    /// `enabled = false`, and the hook does not run.
    @Test func aHookSwitchedOffInCodexSaysSo() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        try write(state(home, hash: try ourHash(), enabled: false), to: config(home))
        let status = a.status(of: .codex)
        #expect(status.disabledInAgent && status.onlyOurHookSwitchedOff)
        #expect(!status.awaitingApprovalInAgent)
        #expect(!status.isConfigured)
        let warning = try #require(status.disabledWarning)
        #expect(warning.contains("switched off in Codex") && warning.contains("/hooks"), "\(warning)")
        // Switched off is theirs: a sync leaves the hook as it is.
        let before = try String(contentsOf: hooksFile(home), encoding: .utf8)
        a.syncPlugins(config: { var c = SpeakerConfig(); c.announceCodex = true; return c }(), installMissing: true,
                      extensionProgramExists: { _ in false }, choice: nil)
        #expect(try String(contentsOf: hooksFile(home), encoding: .utf8) == before)
    }

    /// Hooks off for all of Codex is the note to act on first.
    @Test func hooksOffForAllOfCodexWinsOverTheHooksOwnState() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        try write("[features]\nhooks = false\n\n" + state(home, hash: nil, enabled: false), to: config(home))
        let status = a.status(of: .codex)
        #expect(status.disabledInAgent && !status.onlyOurHookSwitchedOff)
        #expect(status.disabledWarning?.contains("hooks = false") == true)
    }

    /// Codex names a hook by its place under Stop: behind a foreign Stop
    /// hook ours is `stop:1:0` (seen live: moving it made Codex call it new),
    /// and a trust recorded for `stop:0:0` belongs to the other one.
    @Test func theTrustMustBeForOurHooksPlace() throws {
        let home = scratch()
        try write("""
            {"hooks":{"Stop":[{"hooks":[{"type":"command","command":"/usr/bin/true","timeout":5}]}]}}
            """, to: hooksFile(home))
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        #expect(CodexHooksFile.ourPlace(at: hooksFile(home))! == (1, 0))
        try write(state(home, group: 0, handler: 0, hash: try ourHash()), to: config(home))
        #expect(a.status(of: .codex).awaitingApprovalInAgent, "stop:0:0 is the other tool's hook")
        try write(state(home, group: 1, handler: 0, hash: try ourHash()), to: config(home))
        #expect(!a.status(of: .codex).awaitingApprovalInAgent)
    }

    @Test func aTrustForAnotherHooksFileDoesNotCount() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        try write(state(home, path: "/somewhere/else/.codex/hooks.json", hash: try ourHash()), to: config(home))
        #expect(a.status(of: .codex).awaitingApprovalInAgent)
    }

    @Test func aTrustNamingTheFileThroughASymlinkCounts() throws {
        let home = scratch()
        let a = AgentIntegration(home: home, executablePath: app)
        try a.installHook(for: .codex)
        let link = home.appendingPathComponent("codex-link")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: home.appendingPathComponent(".codex"))
        try write(state(home, path: link.appendingPathComponent("hooks.json").path, hash: try ourHash()), to: config(home))
        #expect(!a.status(of: .codex).awaitingApprovalInAgent)
    }

    @Test func everyWayTomlCanRecordTheStateIsRead() throws {
        let key = "/h/.codex/hooks.json:stop:0:0"
        let hash = "\"sha256:abc\""
        let full = CodexHooksFile.HookState(trustedHash: "sha256:abc", enabled: false)
        for text in [
            "[hooks.state.\"\(key)\"]\ntrusted_hash = \(hash)\nenabled = false\n",
            "[hooks.state.\"\(key)\"]\r\ntrusted_hash = \(hash)\r\nenabled = false\r\n",
            "[hooks.state]\n\"\(key)\".trusted_hash = \(hash)\n\"\(key)\".enabled = false\n",
            "[hooks.state]\n\"\(key)\" = { trusted_hash = \(hash), enabled = false }\n",
            "[hooks]\nstate.\"\(key)\".trusted_hash = 'sha256:abc'\nstate.\"\(key)\".enabled = false # off\n",
        ] {
            #expect(CodexHooksFile.hookStates(inConfig: text)[key] == full, "should read in full:\n\(text)")
        }
        for text in [
            "[hooks.state.\"\(key)\"]\n",
            "[hooks.state.\"\(key)\"]\ntrusted_hash = \"\"\nenabled = \"false\"\n",
            "[hooks.state.\"\(key)\"]\n# trusted_hash = \(hash)\n# enabled = false\n",
            "[other.\"\(key)\"]\ntrusted_hash = \(hash)\nenabled = false\n",
            "[[hooks.state]]\ntrusted_hash = \(hash)\n",
        ] {
            #expect((CodexHooksFile.hookStates(inConfig: text)[key] ?? .init()) == .init(), "should read as nothing:\n\(text)")
        }
    }
}
