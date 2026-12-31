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

import AppKit
import Foundation
import RemoteMenuCore
import XCTest

private final class CallLog: @unchecked Sendable {
    private let lock = NSLock()
    private var recorded: [(URL, [String])] = []
    func add(_ exe: URL, _ args: [String]) {
        lock.lock(); defer { lock.unlock() }
        recorded.append((exe, args))
    }
    var calls: [(URL, [String])] {
        lock.lock(); defer { lock.unlock() }
        return recorded
    }
    var last: [String]? { calls.last?.1 }
}

final class FinderServiceTests: XCTestCase {
    private var scratch: URL!

    override func setUpWithError() throws {
        scratch = FileManager.default.temporaryDirectory
            .appendingPathComponent("finder-service-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: scratch)
    }

    // MARK: Paths

    func testNamesAndPaths() {
        XCTAssertEqual(FinderService.workflowName, "Send File via Vitruvian Remote.workflow")
        XCTAssertEqual(FinderService.optOutFileName, "finder-service-disabled")
        let home = URL(fileURLWithPath: "/Users/alice", isDirectory: true)
        let services = FinderService.defaultServicesDirectory(home: home)
        XCTAssertEqual(services.path, "/Users/alice/Library/Services")
        XCTAssertEqual(
            FinderService.workflowURL(servicesDir: services).path,
            "/Users/alice/Library/Services/Send File via Vitruvian Remote.workflow"
        )
    }

    func testIsInstalled() throws {
        XCTAssertFalse(FinderService.isInstalled(servicesDir: scratch))
        try FileManager.default.createDirectory(
            at: FinderService.workflowURL(servicesDir: scratch), withIntermediateDirectories: true
        )
        XCTAssertTrue(FinderService.isInstalled(servicesDir: scratch))
    }

    func testIsOptedOut() throws {
        XCTAssertFalse(FinderService.isOptedOut(configDir: scratch))
        try Data().write(to: scratch.appendingPathComponent(FinderService.optOutFileName))
        XCTAssertTrue(FinderService.isOptedOut(configDir: scratch))
    }

    // MARK: Auto-install decision

    private func decide(
        door: RemoteProfile.Door = .extension,
        standalone: Bool = false,
        optedOut: Bool = false,
        env: [String: String] = ["HOME": "/Users/alice"]
    ) -> Bool {
        FinderService.shouldAutoInstallWorkflow(
            door: door, standaloneAppInstalled: standalone, optedOut: optedOut, environment: env
        )
    }

    func testAutoInstallOnlyForLoneExtension() {
        XCTAssertTrue(decide())
        XCTAssertFalse(decide(door: .app))
        XCTAssertFalse(decide(standalone: true))
        XCTAssertFalse(decide(optedOut: true))
    }

    func testAutoInstallSkippedByEnvironment() {
        XCTAssertFalse(decide(env: ["HOME": "/Users/alice", "VITRUVIAN_REMOTE_SKIP_FINDER_SERVICE": "1"]))
        XCTAssertTrue(decide(env: ["HOME": "/Users/alice", "VITRUVIAN_REMOTE_SKIP_FINDER_SERVICE": "0"]))
    }

    func testAutoInstallSkippedForScratchHome() {
        for home in ["/tmp/x", "/private/tmp/x", "/var/folders/ab/cd/T/home", "/private/var/folders/ab/T/h",
                     "/private/var/tmp/h", "/tmp"] {
            XCTAssertFalse(decide(env: ["HOME": home]), home)
        }
        let tmp = NSTemporaryDirectory() + "home-\(UUID().uuidString)"
        XCTAssertFalse(decide(env: ["HOME": tmp]))
    }

    func testAutoInstallSkippedForScratchRemoteToolHome() {
        XCTAssertFalse(decide(env: ["HOME": "/Users/alice", "REMOTETOOL_HOME": "/var/folders/ab/T/h"]))
        XCTAssertTrue(decide(env: ["HOME": "/Users/alice", "REMOTETOOL_HOME": "/Users/bob"]))
    }

    func testScratchPrefixIsNotASubstringMatch() {
        XCTAssertTrue(decide(env: ["HOME": "/Users/alice/tmp"]))
        XCTAssertTrue(decide(env: ["HOME": "/tmpfoo/alice"]))
    }

    // MARK: Pasteboard

    private func makePasteboard() -> NSPasteboard {
        let pb = NSPasteboard(name: NSPasteboard.Name("test-\(UUID().uuidString)"))
        pb.clearContents()
        return pb
    }

    private func makeFile(_ name: String) throws -> URL {
        let url = scratch.appendingPathComponent(name)
        try Data("x".utf8).write(to: url)
        return url
    }

    func testExtractsFileURLs() throws {
        let a = try makeFile("a.txt"), b = try makeFile("b.txt")
        let pb = makePasteboard()
        defer { pb.releaseGlobally() }
        XCTAssertTrue(pb.writeObjects([a as NSURL, b as NSURL]))
        XCTAssertEqual(FinderService.extractFilePaths(from: pb), [a.path, b.path])
    }

    func testExtractsFilenamesType() throws {
        let a = try makeFile("a.txt"), b = try makeFile("b.txt")
        let pb = makePasteboard()
        defer { pb.releaseGlobally() }
        let type = NSPasteboard.PasteboardType("NSFilenamesPboardType")
        pb.declareTypes([type], owner: nil)
        XCTAssertTrue(pb.setPropertyList([a.path, b.path], forType: type))
        XCTAssertEqual(FinderService.extractFilePaths(from: pb), [a.path, b.path])
    }

    func testExtractsPlainTextPathsAndFileURLStrings() throws {
        let a = try makeFile("a.txt"), b = try makeFile("b.txt")
        let pb = makePasteboard()
        defer { pb.releaseGlobally() }
        pb.setString("\(a.path)\n\(b.absoluteString)", forType: .string)
        XCTAssertEqual(FinderService.extractFilePaths(from: pb), [a.path, b.path])
    }

    func testRejectsNonPathText() {
        let pb = makePasteboard()
        defer { pb.releaseGlobally() }
        pb.setString("hello world", forType: .string)
        XCTAssertEqual(FinderService.extractFilePaths(from: pb), [])
        pb.clearContents()
        pb.setString("/definitely/not/a/real/file-\(UUID().uuidString)", forType: .string)
        XCTAssertEqual(FinderService.extractFilePaths(from: pb), [])
    }

    func testDeduplicatesAcrossTypesPreservingOrder() throws {
        let a = try makeFile("a.txt"), b = try makeFile("b.txt")
        let pb = makePasteboard()
        defer { pb.releaseGlobally() }
        let type = NSPasteboard.PasteboardType("NSFilenamesPboardType")
        pb.declareTypes([type, .string], owner: nil)
        pb.setPropertyList([b.path, a.path, b.path], forType: type)
        pb.setString("\(a.path)\n\(b.path)", forType: .string)
        XCTAssertEqual(FinderService.extractFilePaths(from: pb), [b.path, a.path])
    }

    // MARK: AgentSupervisor arguments

    private func supervisor(
        door: RemoteProfile.Door,
        log: CallLog
    ) -> AgentSupervisor {
        let profile: RemoteProfile
        switch door {
        case .app:
            profile = .app(home: scratch, bundledAgentURL: nil, fileExists: { _ in false })
        case .extension:
            let data = scratch.appendingPathComponent("data", isDirectory: true)
            profile = .extension(dataFolder: data, toolFolder: scratch.appendingPathComponent("tool"), home: scratch)
        }
        return AgentSupervisor(
            profile: profile,
            home: scratch,
            allowChildSpawn: false,
            runCommand: { exe, args in
                log.add(exe, args)
                return CommandResult(exitStatus: 0, output: "")
            }
        )
    }

    func testInstallFinderServiceArguments() {
        let log = CallLog()
        let app = supervisor(door: .app, log: log)
        app.installFinderService()
        XCTAssertEqual(log.last, ["install-finder-service"])
        app.installFinderService(remove: true)
        XCTAssertEqual(log.last, ["install-finder-service", "--remove"])
        app.installFinderService(servicesDir: URL(fileURLWithPath: "/s"))
        XCTAssertEqual(log.last, ["install-finder-service", "--services-dir", "/s"])
        app.installFinderService(agentBin: URL(fileURLWithPath: "/bin/agent"))
        XCTAssertEqual(log.last, ["install-finder-service", "--agent-bin", "/bin/agent"])
        app.installFinderService(refresh: false)
        XCTAssertEqual(log.last, ["install-finder-service", "--no-refresh"])
        app.installFinderService(
            remove: true, servicesDir: URL(fileURLWithPath: "/s"),
            agentBin: URL(fileURLWithPath: "/bin/agent"), refresh: false
        )
        XCTAssertEqual(log.last, [
            "install-finder-service", "--remove", "--services-dir", "/s",
            "--agent-bin", "/bin/agent", "--no-refresh",
        ])
        XCTAssertEqual(log.calls.last?.0, app.profile.agentBinaryURL)
    }

    func testInstallFinderServiceExtensionPassesConfigDir() {
        let log = CallLog()
        let ext = supervisor(door: .extension, log: log)
        ext.installFinderService()
        XCTAssertEqual(log.last, [
            "install-finder-service", "--config-dir", ext.profile.configDirURL.standardizedFileURL.path,
        ])
    }

    func testSendFilesArguments() {
        let log = CallLog()
        let app = supervisor(door: .app, log: log)
        app.sendFiles(["/a"], notify: false)
        XCTAssertEqual(log.last, ["send-file", "/a"])
        app.sendFiles(["/a", "/b c"])
        XCTAssertEqual(log.last, ["send-file", "--notify", "/a", "/b c"])
        app.sendFiles(["/a"], notify: true, port: 7412)
        XCTAssertEqual(log.last, ["send-file", "--port", "7412", "--notify", "/a"])

        let ext = supervisor(door: .extension, log: log)
        ext.sendFiles(["/a"], notify: false)
        XCTAssertEqual(log.last, [
            "send-file", "--config-dir", ext.profile.configDirURL.standardizedFileURL.path, "/a",
        ])
    }

    func testSendFilesRejectsEmptyWithoutRunning() {
        let log = CallLog()
        let result = supervisor(door: .app, log: log).sendFiles([])
        XCTAssertEqual(result, CommandResult(exitStatus: 2, output: "No file paths provided"))
        XCTAssertTrue(log.calls.isEmpty)
    }

    // MARK: Coexistence helpers

    func testStandaloneAppBundleInstalledIgnoresAgentOnlyInstall() throws {
        let binDir = scratch.appendingPathComponent(".local/bin", isDirectory: true)
        let launchDir = scratch.appendingPathComponent("Library/LaunchAgents", isDirectory: true)
        try FileManager.default.createDirectory(at: binDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: launchDir, withIntermediateDirectories: true)
        let agentPath = binDir.appendingPathComponent("vitruvian-remote-agent")
        let plistPath = launchDir.appendingPathComponent("com.vitruvian.remote-agent.plist")
        try Data().write(to: agentPath)
        try Data().write(to: plistPath)

        // Restrict fileExists to our scratch home so the host's /Applications does not interfere.
        let scratchOnly: (String) -> Bool = { path in
            path.hasPrefix(self.scratch.path + "/") && FileManager.default.fileExists(atPath: path)
        }
        XCTAssertTrue(RemoteCoexistence.isStandaloneInstalled(home: scratch, fileExists: scratchOnly))
        XCTAssertFalse(FinderService.isStandaloneAppBundleInstalled(home: scratch, fileExists: scratchOnly))

        let userApp = scratch.appendingPathComponent("Applications/VitruvianRemote.app", isDirectory: true)
        try FileManager.default.createDirectory(at: userApp, withIntermediateDirectories: true)
        XCTAssertTrue(FinderService.isStandaloneAppBundleInstalled(home: scratch, fileExists: scratchOnly))
    }

    func testResolveActiveProfileFollowsChoiceFile() throws {
        let appProfile = RemoteProfile.app(home: scratch, bundledAgentURL: nil, fileExists: { _ in false })
        let extData = scratch.appendingPathComponent("ToolData", isDirectory: true)
        let extProgram = scratch.appendingPathComponent("Tools/dev.vitruvian.remote/bin/tool")
        try FileManager.default.createDirectory(at: extProgram.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("#!/bin/sh\n".utf8).write(to: extProgram)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: extProgram.path)

        let record = RemoteChoice.ExtensionRecord(
            program: extProgram.path,
            dataFolder: extData.path,
            version: "0.1.0"
        )

        // Default / unchosen -> appProfile.
        XCTAssertEqual(
            FinderService.resolveActiveProfile(appProfile: appProfile, home: scratch).door,
            .app
        )

        // Extension chosen and installed -> extension profile with extension config dir.
        let extChoice = RemoteChoice(chosen: .extension, extensionRecord: record)
        let resolvedExt = FinderService.resolveActiveProfile(
            appProfile: appProfile,
            choice: extChoice,
            home: scratch
        )
        XCTAssertEqual(resolvedExt.door, .extension)
        XCTAssertEqual(
            resolvedExt.configDirURL.standardizedFileURL.path,
            extData.appendingPathComponent("config").standardizedFileURL.path
        )

        // Extension chosen in remote_door.json on disk -> read automatically when choice is nil.
        try FileManager.default.createDirectory(
            at: appProfile.choiceFileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try RemoteChoiceFile.recordExtension(
            program: extProgram.path,
            dataFolder: extData.path,
            at: appProfile.choiceFileURL
        )
        try RemoteChoiceFile.choose(.extension, at: appProfile.choiceFileURL)
        XCTAssertEqual(
            FinderService.resolveActiveProfile(appProfile: appProfile, home: scratch).door,
            .extension
        )

        // App chosen -> appProfile.
        try RemoteChoiceFile.choose(.app, at: appProfile.choiceFileURL)
        XCTAssertEqual(
            FinderService.resolveActiveProfile(appProfile: appProfile, home: scratch).door,
            .app
        )

        // Extension chosen but extension binary missing -> falls back to appProfile.
        try FileManager.default.removeItem(at: extProgram)
        XCTAssertEqual(
            FinderService.resolveActiveProfile(appProfile: appProfile, choice: extChoice, home: scratch).door,
            .app
        )
    }

    func testAgentSupervisorSkipsSpawnWhenPortAlreadyOpen() throws {
        let dataDir = scratch.appendingPathComponent("sup-port-open/data", isDirectory: true)
        let toolDir = scratch.appendingPathComponent("sup-port-open/tool", isDirectory: true)
        let binDir = toolDir.appendingPathComponent("bin", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: binDir, withIntermediateDirectories: true)
        let agentBin = binDir.appendingPathComponent("vitruvian-remote-agent")
        let marker = scratch.appendingPathComponent("spawned.txt")
        let script = "#!/bin/sh\necho spawned >> '\(marker.path)'\nexit 1\n"
        try Data(script.utf8).write(to: agentBin)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: agentBin.path)

        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: scratch)
        let supervisor = AgentSupervisor(
            profile: profile,
            home: scratch,
            allowChildSpawn: true,
            portOpen: { _ in true }
        )
        defer { supervisor.stopSupervisedProcess() }

        XCTAssertTrue(supervisor.startSupervisedProcess(settings: RemoteSettings()))
        XCTAssertFalse(FileManager.default.fileExists(atPath: marker.path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: profile.logURL.path))
    }

    func testAgentSupervisorReapsDeadChildClosesLogAndAppliesBackoff() throws {
        let dataDir = scratch.appendingPathComponent("sup-backoff/data", isDirectory: true)
        let toolDir = scratch.appendingPathComponent("sup-backoff/tool", isDirectory: true)
        let binDir = toolDir.appendingPathComponent("bin", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: binDir, withIntermediateDirectories: true)
        let agentBin = binDir.appendingPathComponent("vitruvian-remote-agent")
        let countFile = scratch.appendingPathComponent("launches.txt")
        let script = "#!/bin/sh\necho run >> '\(countFile.path)'\nexit 48\n"
        try Data(script.utf8).write(to: agentBin)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: agentBin.path)

        final class ClockBox: @unchecked Sendable {
            var now = Date(timeIntervalSince1970: 1_000_000)
        }
        let clock = ClockBox()
        let profile = RemoteProfile.extension(dataFolder: dataDir, toolFolder: toolDir, home: scratch)
        let supervisor = AgentSupervisor(
            profile: profile,
            home: scratch,
            allowChildSpawn: true,
            portOpen: { _ in false },
            now: { clock.now }
        )
        defer { supervisor.stopSupervisedProcess() }

        // First spawn starts, then exits immediately.
        XCTAssertTrue(supervisor.startSupervisedProcess(settings: RemoteSettings()))
        for _ in 0..<50 where supervisor.isSupervisedProcessRunning {
            usleep(20_000)
        }
        XCTAssertFalse(supervisor.isSupervisedProcessRunning)

        // Next call reaps the exited process, sets a 5s cooldown, and avoids spawning during cooldown.
        XCTAssertFalse(supervisor.startSupervisedProcess(settings: RemoteSettings()))
        XCTAssertFalse(supervisor.startSupervisedProcess(settings: RemoteSettings()))
        let firstCount = (try? String(contentsOf: countFile, encoding: .utf8))?
            .split(whereSeparator: \.isNewline).count ?? 0
        XCTAssertEqual(firstCount, 1)

        // Advancing past the 5s cooldown spawns once more (without leaking FDs).
        clock.now = clock.now.addingTimeInterval(6)
        XCTAssertTrue(supervisor.startSupervisedProcess(settings: RemoteSettings()))
        for _ in 0..<50 where supervisor.isSupervisedProcessRunning {
            usleep(20_000)
        }
        // Advancing only 6s after the second quick exit is still inside the 10s backoff window.
        clock.now = clock.now.addingTimeInterval(6)
        XCTAssertFalse(supervisor.startSupervisedProcess(settings: RemoteSettings()))
        let secondCount = (try? String(contentsOf: countFile, encoding: .utf8))?
            .split(whereSeparator: \.isNewline).count ?? 0
        XCTAssertEqual(secondCount, 2)
    }
}
