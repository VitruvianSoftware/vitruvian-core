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

// #5788: a process id can be handed to another program once its process
// has ended, so nothing here signals or trusts an id without knowing it is
// still the same process.

private func scratch() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("pid-\(UUID().uuidString.prefix(8))", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// A process that runs until the test ends it: an hour, far past any wait
/// here however busy the machine, so it never ends by itself mid-test (a
/// 30 s sleep did, under 60 copies at once, and read as "signalled").
private func sleeper(_ executable: String = "/bin/sleep", _ arguments: [String] = ["3600"]) throws -> Process {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: executable)
    process.arguments = arguments
    process.standardOutput = FileHandle.nullDevice
    process.standardError = FileHandle.nullDevice
    try process.run()
    return process
}

/// What this test process does with SIGTERM right now, for a failure
/// message: a stand-in started while it was ignored would ignore it too.
private func sigtermDisposition() -> String {
    var current = sigaction()
    sigaction(SIGTERM, nil, &current)
    let handler = unsafeBitCast(current.__sigaction_u.__sa_handler, to: Int.self)
    return handler == unsafeBitCast(SIG_IGN, to: Int.self) ? "ignored"
        : handler == unsafeBitCast(SIG_DFL, to: Int.self) ? "default" : "caught"
}

/// Whether `process` has ended, asked of the kernel (an ended process is
/// a zombie, never a running one) rather than of Foundation, which learns
/// of the exit on a queue of its own. Hardening, not a proven cause: one
/// copy in 60 at once once failed this wait, in a run starved past the
/// process deadline; alone, 60 of 60 passed.
private func hasEnded(_ process: Process, as identity: ProcessIdentity?) -> Bool {
    identity.map { !$0.isRunning } ?? !process.isRunning
}

/// A process with `arguments` on its command line that runs for an hour
/// and ends at SIGTERM: perl, which puts SIGTERM back to its default first
/// (an ignored signal is inherited, and `/bin/sh` may be any of several
/// shells), with no child of its own to leave behind and nothing on its
/// standard input (another suite swaps this process's own standard input
/// while it runs).
private func standIn(_ arguments: [String]) throws -> Process {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/perl")
    process.arguments = ["-e", #"$SIG{TERM} = "DEFAULT"; sleep 3600;"#] + arguments
    process.standardInput = FileHandle.nullDevice
    process.standardOutput = FileHandle.nullDevice
    process.standardError = FileHandle.nullDevice
    try process.run()
    return process
}

/// Waits until `process`'s command line is one `matches` accepts; says
/// why when it never is.
private func waitForCommandLine(
    of process: Process, _ matches: ([String]?) -> Bool,
    sourceLocation: SourceLocation = #_sourceLocation
) async {
    await until({ matches(AIVoiceSupervisor.processArguments(process.processIdentifier)) }, sourceLocation: sourceLocation)
    if !matches(AIVoiceSupervisor.processArguments(process.processIdentifier)) {
        Issue.record("""
            the stand-in's command line never matched: running \(process.isRunning), \
            exit \(process.isRunning ? "-" : "\(process.terminationStatus)"), \
            command line \(AIVoiceSupervisor.processArguments(process.processIdentifier) ?? ["unreadable"])
            """, sourceLocation: sourceLocation)
    }
}

@Suite struct ProcessIdentityTests {
    @Test func thisProcessIsRunning() throws {
        let me = try #require(ProcessIdentity.of(getpid()))
        #expect(me.pid == getpid())
        #expect(me.started > 0 && me.started <= Date().timeIntervalSince1970)
        #expect(me.isRunning)
        #expect(ProcessIdentity.of(0) == nil)
        #expect(ProcessIdentity.of(-1) == nil)
    }

    /// The same id with another start is another process: what a reused id
    /// looks like.
    @Test func theSameIdStartedAtAnotherTimeIsNotIt() throws {
        let me = try #require(ProcessIdentity.of(getpid()))
        #expect(!ProcessIdentity(pid: me.pid, started: me.started - 1).isRunning)
    }

    @Test func aProcessThatEndedIsNotRunning() async throws {
        let child = try sleeper()
        let identity = try #require(ProcessIdentity.of(child.processIdentifier))
        #expect(identity.isRunning)
        child.terminate()
        child.waitUntilExit()
        // Reaped by Foundation once it ended; until then it is a zombie.
        await until { !identity.isRunning }
    }

    /// A child that ended but was not reaped yet (a zombie) runs nothing: it
    /// is not running and not alive, though its id still answers kill(2).
    @Test func aZombieIsNotRunning() async throws {
        var pid: pid_t = 0
        var args: [UnsafeMutablePointer<CChar>?] = [strdup("/usr/bin/true"), nil]
        defer { args.forEach { free($0) } }
        #expect(posix_spawn(&pid, "/usr/bin/true", nil, nil, &args, environ) == 0)
        defer {
            var status: Int32 = 0
            waitpid(pid, &status, 0)
        }
        await until { ProcessIdentity.of(pid) == nil }
        #expect(kill(pid, 0) == 0, "the premise: not reaped yet, so the id still answers")
        #expect(!AIVoiceSupervisor.isAlive(pid))
    }

    /// Another user's process (launchd, process 1, is root's) is not one of
    /// ours: EPERM used to count as alive. (As root every process is one
    /// this user may signal, so there is nothing to show.)
    @Test(.enabled(if: getuid() != 0)) func anotherUsersProcessIsNotOneOfOurs() {
        #expect(kill(1, 0) == -1 && errno == EPERM, "the premise: this test does not run as root")
        #expect(!AIVoiceSupervisor.isAlive(1))
        #expect(AIVoiceSupervisor.isAlive(getpid()))
    }
}

@Suite struct AIVoiceClaimIdentityTests {
    private func claim(in layout: AIVoiceLayout, started: Double?) throws {
        try FileManager.default.createDirectory(at: layout.requestsFolder, withIntermediateDirectories: true)
        var waiter = AIVoiceWaiter(model: .stock, pid: getpid(), since: Date())
        waiter.started = started
        try AIVoiceRuntime.encoder.encode(waiter).write(to: layout.requestsFolder.appendingPathComponent("\(UUID().uuidString).json"))
    }

    @Test func aClaimRecordsWhenItsProcessStarted() throws {
        let waiter = AIVoiceWaiter(model: .stock, pid: getpid(), since: Date())
        #expect(waiter.started == ProcessIdentity.of(getpid())?.started)
        let read = try AIVoiceRuntime.decoder.decode(AIVoiceWaiter.self, from: AIVoiceRuntime.encoder.encode(waiter))
        #expect(read.started == waiter.started, "kept exactly through the file")
    }

    /// A claim from a process that has since ended, whose id a new process
    /// now has, is not live: the start does not match.
    @Test func aClaimWhoseIdWasReusedIsDropped() throws {
        let layout = AIVoiceLayout(root: try scratch())
        let me = try #require(ProcessIdentity.of(getpid()))
        try claim(in: layout, started: me.started - 60)
        #expect(AIVoiceTicket.live(in: layout).isEmpty)
        #expect((try? FileManager.default.contentsOfDirectory(atPath: layout.requestsFolder.path))?.isEmpty == true,
                "and its file is removed, as a dead claim's is")
    }

    @Test func aClaimFromTheSameProcessIsLive() throws {
        let layout = AIVoiceLayout(root: try scratch())
        try claim(in: layout, started: ProcessIdentity.of(getpid())?.started)
        #expect(AIVoiceTicket.live(in: layout).count == 1)
    }

    /// An older release wrote no start: the id alone decides, as before.
    @Test func anOlderClaimWithoutAStartGoesByTheId() throws {
        let layout = AIVoiceLayout(root: try scratch())
        try claim(in: layout, started: nil)
        #expect(AIVoiceTicket.live(in: layout).count == 1)
        let json = try String(contentsOf: try #require(
            FileManager.default.contentsOfDirectory(at: layout.requestsFolder, includingPropertiesForKeys: nil).first),
            encoding: .utf8)
        #expect(!json.contains("\"started\""), "an older release's claim, as it wrote it")
    }
}

/// The exit handler's remembered server is one global, so these run one
/// at a time.
@Suite(.serialized) struct AIVoiceExitCleanupTests {
    @Test func anExitOnTheTimeLimitPathStopsTheServer() async throws {
        let child = try sleeper()
        defer { child.terminate() }
        let identity = ProcessIdentity.of(child.processIdentifier)
        AIVoiceSupervisor.rememberChild(child.processIdentifier)
        AIVoiceSupervisor.exitCleanup()
        await until { hasEnded(child, as: identity) }
    }

    /// The server ended and its id went to another program: the exit
    /// handler leaves that program alone.
    @Test func aServerWhoseIdWasReusedIsNotSignalled() async throws {
        let other = try sleeper()
        defer { other.terminate() }
        let now = try #require(ProcessIdentity.of(other.processIdentifier))
        AIVoiceSupervisor.rememberChild(ProcessIdentity(pid: now.pid, started: now.started - 60))
        AIVoiceSupervisor.exitCleanup()
        // The control: the same call with the right identity stops it.
        let probe = try sleeper()
        defer { probe.terminate() }
        let probeIdentity = ProcessIdentity.of(probe.processIdentifier)
        AIVoiceSupervisor.rememberChild(probe.processIdentifier)
        AIVoiceSupervisor.exitCleanup()
        await until { hasEnded(probe, as: probeIdentity) }
        #expect(other.isRunning, "the program now at the old id was signalled")
    }
}

@Suite struct AIVoiceOwnerIdentityTests {
    /// The app passes its own start, and the supervisor reads it back: an
    /// owner that quit before the supervisor looked is still told apart.
    @Test func theOwnersStartTravelsWithItsId() throws {
        let me = try #require(ProcessIdentity.of(getpid()))
        let args = AIVoiceRuntime.serveArguments(folder: URL(fileURLWithPath: "/tmp/x"), model: .stock, idle: 600, owner: getpid())
        let at = try #require(args.firstIndex(of: "--owner-started"))
        #expect(Double(args[at + 1]) == me.started, "exactly, through text")
        let options = try #require(AIVoiceSupervisor.Options.parse(Array(args.dropFirst())))
        #expect(options.owner == getpid())
        #expect(options.ownerStarted == me.started)
    }

    /// The supervisor goes by the start it was given: an owner id that
    /// another program has by now is not the app that started it.
    @Test func anOwnerIsTheProcessThatStartedWhenTheAppSaid() throws {
        let me = try #require(ProcessIdentity.of(getpid()))
        func alive(started: Double?) throws -> Bool? {
            let root = try scratch()
            var options = AIVoiceSupervisor.Options(folder: root, model: .stock, owner: getpid())
            options.ownerStarted = started
            return AIVoiceSupervisor(options: options, doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")),
                                     watchesSignals: false, log: { _ in }).ownerAlive
        }
        #expect(try alive(started: me.started) == true)
        #expect(try alive(started: me.started - 60) == false, "the id, taken by another program")
        #expect(try alive(started: nil) == true, "an older launcher's: read at the start")
        let root = try scratch()
        #expect(AIVoiceSupervisor(options: .init(folder: root, model: .stock),
                                  doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")),
                                  watchesSignals: false, log: { _ in }).ownerAlive == nil, "no owner")
    }

    @Test func aStartWithoutAnOwnerIsRefused() {
        #expect(AIVoiceSupervisor.Options.parse(["--folder", "/tmp/x", "--model", AIVoiceModel.stock.id, "--owner-started", "12"]) == nil)
        #expect(AIVoiceSupervisor.Options.parse(["--folder", "/tmp/x", "--model", AIVoiceModel.stock.id, "--owner", "5", "--owner-started", "x"]) == nil)
    }

    /// An older release's server record has no start: it still reads.
    @Test func anOlderServerRecordStillReads() throws {
        let json = #"{"supervisorPID":5,"pythonPID":6,"started":"2026-12-01T00:00:00Z"}"#
        let record = try AIVoiceRuntime.decoder.decode(AIVoiceServerRecord.self, from: Data(json.utf8))
        #expect(record.pythonPID == 6)
        #expect(record.pythonStarted == nil)
    }
}

@Suite struct AIVoiceStaleServerIdentityTests {
    /// A server record names a process with the server's command line but
    /// a different start: another program now has the id (and the command
    /// line, here a stand-in's). It is left alone; the one that started
    /// when the record says is stopped.
    @Test func aStaleServerIsStoppedOnlyIfItStartedWhenTheRecordSays() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let supervisor = AIVoiceSupervisor(
            options: .init(folder: root, model: .stock), doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")),
            watchesSignals: false, log: { _ in })
        let server = try standIn([layout.launcherFile.path, layout.socketFolder.path])
        defer { server.terminate() }
        await waitForCommandLine(of: server) { AIVoiceSupervisor.isOurServer(arguments: $0, layout: layout) }
        let started = try #require(ProcessIdentity.of(server.processIdentifier)?.started)
        func record(started: Double) throws {
            let record = AIVoiceServerRecord(supervisorPID: 1, pythonPID: server.processIdentifier, started: Date(), pythonStarted: started)
            try AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile)
        }

        try record(started: started - 60)
        supervisor.stopStaleServer()
        let identity = ProcessIdentity.of(server.processIdentifier)
        try record(started: started)
        supervisor.stopStaleServer()
        await until { hasEnded(server, as: identity) }
        // How it ended, which only Foundation reports, once it has noticed.
        server.waitUntilExit()
        #expect(server.terminationReason == .uncaughtSignal && server.terminationStatus == SIGTERM)
    }

    @Test func aRecordWithTheWrongStartSignalsNothing() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let supervisor = AIVoiceSupervisor(
            options: .init(folder: root, model: .stock), doorFile: DoorFile(url: root.appendingPathComponent("no-door.json")),
            watchesSignals: false, log: { _ in })
        let server = try standIn([layout.launcherFile.path, layout.socketFolder.path])
        defer { server.terminate() }
        await waitForCommandLine(of: server) { AIVoiceSupervisor.isOurServer(arguments: $0, layout: layout) }
        let started = try #require(ProcessIdentity.of(server.processIdentifier)?.started)
        let record = AIVoiceServerRecord(supervisorPID: 1, pythonPID: server.processIdentifier, started: Date(), pythonStarted: started - 60)
        try AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile)
        supervisor.stopStaleServer()
        // A signal sent would already be pending: a probe signal of our own
        // to a second stand-in, sent after, has arrived by the time we look.
        let probe = try sleeper()
        let probeIdentity = ProcessIdentity.of(probe.processIdentifier)
        kill(probe.processIdentifier, SIGTERM)
        await until { hasEnded(probe, as: probeIdentity) }
        #expect(server.isRunning, "a process whose start does not match the record was signalled")
    }
}

@Suite struct AIVoiceStopIdentityTests {
    @Test func theSupervisorsCommandLineIsRecognised() throws {
        let layout = AIVoiceLayout(root: try scratch())
        let args = AIVoiceRuntime.serveArguments(folder: layout.root, model: .stock, idle: 600, owner: nil)
        #expect(AIVoiceRuntime.isOurSupervisor(arguments: ["/Applications/x"] + args, layout: layout))
        #expect(!AIVoiceRuntime.isOurSupervisor(
            arguments: ["/Applications/x"] + args, layout: AIVoiceLayout(root: layout.root.appendingPathComponent("other"))))
        #expect(!AIVoiceRuntime.isOurSupervisor(arguments: ["/bin/sleep", "30"], layout: layout))
        #expect(!AIVoiceRuntime.isOurSupervisor(arguments: [AIVoiceRuntime.serveFlag, "--folder"], layout: layout))
        #expect(!AIVoiceRuntime.isOurSupervisor(arguments: nil, layout: layout))
    }

    /// `supervisor.pid` names a process that is not this folder's
    /// supervisor (the supervisor ended; its id went to another program):
    /// stop signals nothing. A process with the supervisor's command line
    /// is stopped.
    @Test func stopSignalsOnlyThisFoldersSupervisor() async throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let held = try LiveLock.hold(at: layout.supervisorLock)
        defer { held.release() }
        let runtime = AIVoiceRuntime(layout: layout, supported: true, home: root, environment: [:])

        let stranger = try sleeper()
        defer { stranger.terminate() }
        try Data(String(stranger.processIdentifier).utf8).write(to: layout.supervisorPIDFile)
        runtime.stop()

        // A stand-in with the supervisor's command line.
        let args = AIVoiceRuntime.serveArguments(folder: root, model: .stock, idle: 600, owner: nil)
        let supervisor = try standIn(args)
        defer { supervisor.terminate() }
        await waitForCommandLine(of: supervisor) { AIVoiceRuntime.isOurSupervisor(arguments: $0, layout: layout) }
        let identity = ProcessIdentity.of(supervisor.processIdentifier)
        try Data(String(supervisor.processIdentifier).utf8).write(to: layout.supervisorPIDFile)
        runtime.stop()
        await until { hasEnded(supervisor, as: identity) }
        if !hasEnded(supervisor, as: identity) {
            let args = AIVoiceSupervisor.processArguments(supervisor.processIdentifier) ?? []
            Issue.record("""
                the stand-in outlived stop(): this process's SIGTERM is \(sigtermDisposition()); \
                its command line is ours: \(AIVoiceRuntime.isOurSupervisor(arguments: args, layout: layout)); \
                the lock is held: \(runtime.supervisorAlive)
                """)
        }
        #expect(stranger.isRunning, "a process that only has the old id was signalled")
    }
}
