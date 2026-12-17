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

import Darwin
import Foundation
import MacTestSupport
import XCTest

@testable import MacPermissions

/// Records each launch's arguments and answers them with `answers` in turn,
/// the last one again once they run out.
private final class LaunchRecorder: @unchecked Sendable {
    private let lock = NSLock()
    private var log: [[String]] = []
    private let answers: [Data?]

    convenience init(_ output: String?) {
        self.init(answers: [output])
    }

    init(answers: [String?]) {
        self.answers = answers.map { $0.map { Data($0.utf8) } }
    }

    /// The arguments of every launch, in order.
    var launches: [[String]] { lock.withLock { log } }

    func launch(_ arguments: [String]) async -> Data? {
        let index = lock.withLock { () -> Int in
            log.append(arguments)
            return log.count - 1
        }
        return answers[min(index, answers.count - 1)]
    }

    /// `launch`, as the reader takes it.
    var launcher: ChildProcessReader.Launch { { await self.launch($0) } }
}

/// A launch that never answers on its own and ignores cancellation, like a
/// child stuck mid-read. It notes being cancelled. `releaseAll` (or the
/// safety valve, so a broken build fails a test instead of hanging it) lets
/// every waiting launch return a late answer.
private final class StuckLaunch: @unchecked Sendable {
    private let lock = NSLock()
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private var released = false
    private var cancelCount = 0

    init(giveUpAfter: Duration = .seconds(3)) {
        Task { [weak self] in
            try? await Task.sleep(for: giveUpAfter)
            self?.releaseAll()
        }
    }

    /// How many launches were told to stop.
    var cancelled: Int { lock.withLock { cancelCount } }

    func launch(_ arguments: [String]) async -> Data? {
        await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                let isReleased = lock.withLock { () -> Bool in
                    if !released { waiting.append(continuation) }
                    return released
                }
                if isReleased { continuation.resume() }
            }
        } onCancel: {
            lock.withLock { cancelCount += 1 }
        }
        return Data(#"{"camera":"granted"}"#.utf8)
    }

    func releaseAll() {
        let all = lock.withLock { () -> [CheckedContinuation<Void, Never>] in
            released = true
            defer { waiting = [] }
            return waiting
        }
        for continuation in all { continuation.resume() }
    }
}

/// A clock a test moves by hand, so time-based rules are tested without waiting.
private final class ManualClock: @unchecked Sendable {
    private let lock = NSLock()
    private let origin = ContinuousClock.now
    private var offset: Duration = .zero

    var now: ContinuousClock.Instant { lock.withLock { origin + offset } }

    func advance(_ duration: Duration) { lock.withLock { offset += duration } }

    func set(_ time: Duration) { lock.withLock { offset = time } }
}

/// Fresh reads: the probe a child runs, the reader that starts it, and the
/// local source reading its plain rows through that reader.
final class FreshReadsTests: XCTestCase {
    private var suiteName = ""
    private var defaults: UserDefaults!

    override func setUp() {
        super.setUp()
        suiteName = "MacPermissionsTests.\(UUID().uuidString)"
        defaults = ScratchDefaults.suite(named: suiteName)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suiteName)
        defaults = nil
        super.tearDown()
    }

    private let probe = PermissionProbe.argument

    // MARK: Plain checks

    func testPlainChecksAreTheSynchronousReads() {
        let plain = MacPermission.allCases.filter(\.hasPlainCheck)
        XCTAssertEqual(
            Set(plain),
            [
                .fullDiskAccess, .desktopFolder, .documentsFolder, .downloadsFolder, .accessibility, .screenRecording,
                .contacts, .calendars, .reminders, .photos, .microphone, .camera, .speechRecognition, .bluetooth,
                .inputMonitoring,
            ])
        XCTAssertEqual(
            Set(MacPermission.allCases.filter { !$0.hasPlainCheck }), [.automation, .localNetwork, .notifications])
    }

    /// One mapping serves the source and the probe, and it answers exactly
    /// the plain permissions.
    func testPlainStatusAnswersExactlyThePlainPermissions() {
        let checks = FakeChecks()
        for permission in MacPermission.allCases {
            let status = LocalStatusSource.plainStatus(permission, checks: checks)
            XCTAssertEqual(status != nil, permission.hasPlainCheck, "\(permission)")
        }
        XCTAssertFalse(checks.calls.contains("notifications"), "\(checks.calls)")
        XCTAssertFalse(checks.calls.contains { $0.hasPrefix("automation") || $0.hasPrefix("localNetwork") })
    }

    // MARK: Probe

    func testANormalLaunchIsNotAProbe() {
        XCTAssertNil(PermissionProbe.requestedPermissions(arguments: []))
        XCTAssertNil(PermissionProbe.requestedPermissions(arguments: ["/Applications/Example.app/Contents/MacOS/X"]))
        XCTAssertNil(
            PermissionProbe.requestedPermissions(arguments: ["/path/Example", "-NSDocumentRevisionsDebugMode", "YES"]))
    }

    func testAProbeLaunchAsksForThePlainPermissionsInOrder() {
        let arguments = [
            "/path/Example", probe, "camera", "automation", "full_disk_access", "nonsense", "notifications",
            "local_network", "documents_folder", probe,
        ]
        XCTAssertEqual(
            PermissionProbe.requestedPermissions(arguments: arguments), [.camera, .fullDiskAccess, .documentsFolder])
        XCTAssertEqual(PermissionProbe.requestedPermissions(arguments: ["/path/Example", probe]), [])
    }

    func testTheFlagCountsOnlyRightAfterThePath() {
        XCTAssertNil(PermissionProbe.requestedPermissions(arguments: ["/path/Example", "camera", probe, "camera"]))
        XCTAssertNil(PermissionProbe.requestedPermissions(arguments: [probe, "camera"]))
    }

    func testTheReportMapsWireNamesToWireNames() {
        let checks = FakeChecks()
        checks.cameraResult = .granted
        checks.microphoneResult = .denied
        checks.tccResults = ["kTCCServiceSystemPolicyDocumentsFolder": .notDetermined]

        let report = PermissionProbe.report(
            for: [.camera, .microphone, .documentsFolder, .accessibility, .notifications], checks: checks)

        XCTAssertEqual(
            report,
            [
                "camera": "granted", "microphone": "denied", "documents_folder": "not_determined",
                "accessibility": "unknown",
            ])
        XCTAssertFalse(checks.calls.contains("notifications"), "a probe reads only plain checks")
    }

    /// What a probe prints is what the reader parses.
    func testTheProbesLineIsWhatTheReaderReads() throws {
        let checks = FakeChecks()
        checks.cameraResult = .granted
        checks.bluetoothResult = .denied

        let line = PermissionProbe.outputLine(for: [.camera, .bluetooth, .photos], checks: checks)

        XCTAssertEqual(line, #"{"bluetooth":"denied","camera":"granted","photos":"unknown"}"#)
        XCTAssertFalse(line.contains("\n"), "one line")
        XCTAssertEqual(
            ChildProcessReader.parse(Data((line + "\n").utf8)),
            [.bluetooth: .denied, .camera: .granted, .photos: .unknown])
    }

    func testANormalLaunchRunsOn() {
        // Returns, rather than exiting the test runner.
        PermissionProbe.runIfRequested(arguments: ["/path/Example", "camera"])
        PermissionProbe.runIfRequested()
    }

    // MARK: Reader, with a fake launch

    func testTheReaderPassesTheProbeFlagAndWireNames() async {
        let launch = LaunchRecorder(#"{"camera":"granted","microphone":"denied"}"#)
        let reader = ChildProcessReader(launch: { await launch.launch($0) })

        let statuses = await reader.read([.camera, .microphone])

        XCTAssertEqual(statuses, [.camera: .granted, .microphone: .denied])
        XCTAssertEqual(launch.launches, [[probe, "camera", "microphone"]])
    }

    func testUnreadableOutputIsNil() async {
        for output in ["garbage", "", #"["camera"]"#, #"{"camera":1}"#] {
            let reader = ChildProcessReader(launch: LaunchRecorder(output).launcher)
            let statuses = await reader.read([.camera])
            XCTAssertNil(statuses, output)
        }
    }

    func testNamesThePackageDoesNotKnowAreSkipped() {
        let output = #"{"camera":"granted","teleport":"granted","microphone":"maybe"}"#
        XCTAssertEqual(ChildProcessReader.parse(Data(output.utf8)), [.camera: .granted])
        XCTAssertEqual(ChildProcessReader.parse(Data("{}".utf8)), [:])
    }

    func testALaunchThatFailsIsNil() async {
        let statuses = await ChildProcessReader(launch: LaunchRecorder(nil).launcher).read([.camera])
        XCTAssertNil(statuses)
    }

    func testALaunchThatNeverAnswersIsNilAtTheTimeLimit() async throws {
        let stuck = StuckLaunch()
        defer { stuck.releaseAll() }
        let reader = ChildProcessReader(timeLimit: .milliseconds(200), launch: { await stuck.launch($0) })

        let start = ContinuousClock.now
        let statuses = await reader.read([.camera])
        let elapsed = ContinuousClock.now - start

        XCTAssertNil(statuses, "a late answer is dropped")
        XCTAssertGreaterThanOrEqual(elapsed, .milliseconds(200))
        XCTAssertLessThan(elapsed, .seconds(1), "the time limit ends the wait")
        XCTAssertEqual(stuck.cancelled, 1, "the launch is told to stop")
    }

    // MARK: Reader, with real child processes

    /// An executable shell script in a fresh folder, removed after the test.
    private func script(_ body: String) throws -> URL {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("FreshReadsTests-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("probe")
        try ("#!/bin/sh\n" + body + "\n").write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
        return url
    }

    func testARealChildGetsTheArgumentsAndEnvironmentAndIsRead() async throws {
        let url = try script(#"""
            printf '%s|%s|%s' "$MACPERMISSIONS_PROBE" "${HOME:-none}" "$*" > "$(dirname "$0")/seen"
            echo "a warning nobody reads" >&2
            printf '{"camera":"granted","microphone":"denied"}\n'
            """#)

        let reader = ChildProcessReader(executableURL: url, breaker: ChildReadBreaker())
        let statuses = await reader.read([.camera, .microphone])

        XCTAssertEqual(statuses, [.camera: .granted, .microphone: .denied])
        let seen = try String(
            contentsOf: url.deletingLastPathComponent().appendingPathComponent("seen"), encoding: .utf8)
        let home = ProcessInfo.processInfo.environment["HOME"].flatMap { $0.isEmpty ? nil : $0 } ?? "none"
        XCTAssertEqual(seen, "1|\(home)|\(probe) camera microphone", "the probe flag, this environment plus the marker")
    }

    func testARealChildThatExitsWithAnErrorIsNil() async throws {
        let url = try script(#"""
            printf '{"camera":"granted"}\n'
            exit 3
            """#)
        let statuses = await ChildProcessReader(executableURL: url, breaker: ChildReadBreaker()).read([.camera])
        XCTAssertNil(statuses)
    }

    func testAChildThatCannotStartIsNil() async {
        let missing = FileManager.default.temporaryDirectory
            .appendingPathComponent("no-such-probe-\(UUID().uuidString)")
        let statuses = await ChildProcessReader(executableURL: missing, breaker: ChildReadBreaker()).read([.camera])
        XCTAssertNil(statuses)
    }

    func testARealChildThatHangsIsKilledAtTheTimeLimit() async throws {
        let url = try script(#"""
            echo $$ > "$(dirname "$0")/pid.new" && mv "$(dirname "$0")/pid.new" "$(dirname "$0")/pid"
            exec sleep 30
            """#)
        let reader = ChildProcessReader(executableURL: url, timeLimit: .milliseconds(500), breaker: ChildReadBreaker())

        let start = ContinuousClock.now
        let statuses = await reader.read([.camera])
        let elapsed = ContinuousClock.now - start

        XCTAssertNil(statuses)
        XCTAssertLessThan(elapsed, .milliseconds(1_500), "the time limit ends the wait")
        let gone = try await isGone(try pid(in: url, named: "pid"))
        XCTAssertTrue(gone, "the child was killed and reaped")
    }

    /// The PID a script wrote to `name` beside itself.
    private func pid(in script: URL, named name: String) throws -> pid_t {
        let file = script.deletingLastPathComponent().appendingPathComponent(name)
        let text = try String(contentsOf: file, encoding: .utf8)
        return try XCTUnwrap(pid_t(text.trimmingCharacters(in: .whitespacesAndNewlines)), "\(name): \(text)")
    }

    /// Whether `pid` is gone (killed and reaped) within 3 seconds.
    private func isGone(_ pid: pid_t) async throws -> Bool {
        func gone() -> Bool { kill(pid, 0) == -1 && errno == ESRCH }
        let end = ContinuousClock.now + .seconds(3)
        while !gone(), ContinuousClock.now < end { try await Task.sleep(for: .milliseconds(20)) }
        return gone()
    }

    /// Kills every process whose PID a script added to `name`, one per line,
    /// after the test.
    private func killAfterwards(_ script: URL, named name: String) {
        let file = script.deletingLastPathComponent().appendingPathComponent(name)
        addTeardownBlock {
            let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
            for line in text.split(separator: "\n") {
                if let pid = pid_t(line.trimmingCharacters(in: .whitespaces)), pid > 0 { kill(pid, SIGKILL) }
            }
        }
    }

    /// Waits up to 3 seconds for a file a script writes beside itself. The
    /// scripts write a PID file whole, by renaming it into place, so a file
    /// that exists is never half written.
    private func waitForFile(_ name: String, beside script: URL) async throws {
        let path = script.deletingLastPathComponent().appendingPathComponent(name).path
        let end = ContinuousClock.now + .seconds(3)
        while !FileManager.default.fileExists(atPath: path), ContinuousClock.now < end {
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    // MARK: A process the child started

    /// A process the child started in the background keeps the output pipe
    /// open after the child exits. The answer still comes as soon as the child
    /// exits, not when that process ends.
    func testABackgroundProcessHoldingTheOutputDoesNotHoldTheAnswer() async throws {
        let url = try script(#"""
            sleep 30 &
            echo $! >> "$(dirname "$0")/grandchild"
            printf '{"camera":"granted"}\n'
            """#)
        killAfterwards(url, named: "grandchild")
        let reader = ChildProcessReader(executableURL: url, timeLimit: .seconds(5), breaker: ChildReadBreaker())

        let start = ContinuousClock.now
        let statuses = await reader.read([.camera])

        XCTAssertEqual(statuses, [.camera: .granted])
        XCTAssertLessThan(ContinuousClock.now - start, .seconds(1), "answered when the child exited")
    }

    /// A hanging child whose background process holds the pipe: at the time
    /// limit the child is killed and the launch itself returns, so no thread
    /// or pipe stays blocked on the background process.
    func testAHangingChildWithABackgroundProcessLeavesNothingBlocked() async throws {
        let url = try script(#"""
            sleep 30 &
            echo $! >> "$(dirname "$0")/grandchild"
            echo $$ > "$(dirname "$0")/pid.new" && mv "$(dirname "$0")/pid.new" "$(dirname "$0")/pid"
            exec sleep 30
            """#)
        killAfterwards(url, named: "grandchild")
        let child = ProbeChild(executableURL: url, arguments: [])
        let launch = Task { await child.output() }
        try await waitForFile("pid", beside: url)

        let stopped = ContinuousClock.now
        launch.cancel()
        let output = await launch.value

        XCTAssertNil(output)
        XCTAssertLessThan(ContinuousClock.now - stopped, .seconds(1), "the launch returned, not blocked on the pipe")
        let gone = try await isGone(try pid(in: url, named: "pid"))
        XCTAssertTrue(gone, "the child was killed")

        // Through the reader too: nil at the time limit.
        let reader = ChildProcessReader(executableURL: url, timeLimit: .milliseconds(300), breaker: ChildReadBreaker())
        let start = ContinuousClock.now
        let statuses = await reader.read([.camera])
        XCTAssertNil(statuses)
        XCTAssertLessThan(ContinuousClock.now - start, .seconds(1))
    }

    // MARK: Output cap

    /// A child that floods its output is killed at the cap, well before the
    /// time limit, and the read fails.
    func testAChildThatFloodsItsOutputIsKilledAtTheCap() async throws {
        let url = try script(#"""
            echo $$ > "$(dirname "$0")/pid.new" && mv "$(dirname "$0")/pid.new" "$(dirname "$0")/pid"
            exec yes '{"camera":"granted"}'
            """#)
        let reader = ChildProcessReader(executableURL: url, timeLimit: .seconds(5), breaker: ChildReadBreaker())

        let start = ContinuousClock.now
        let statuses = await reader.read([.camera])

        XCTAssertNil(statuses)
        XCTAssertLessThan(ContinuousClock.now - start, .seconds(2), "stopped at the cap, not the time limit")
        let gone = try await isGone(try pid(in: url, named: "pid"))
        XCTAssertTrue(gone, "the child was killed")
    }

    /// Up to the cap is kept whole; one byte more fails, even from a child
    /// that exits cleanly.
    func testOutputUpToTheCapIsKeptAndOneByteMoreFails() async throws {
        let answer = #"{"camera":"granted"}"#
        let limit = ProbeChild.outputLimit
        XCTAssertEqual(limit, 65_536)
        for (padding, expected) in [(limit - answer.utf8.count, true), (limit - answer.utf8.count + 1, false)] {
            let url = try script(#"""
                printf '%s' '\#(answer)'
                head -c \#(padding) /dev/zero | tr '\0' ' '
                """#)
            let reader = ChildProcessReader(executableURL: url, breaker: ChildReadBreaker())
            let statuses = await reader.read([.camera])
            let wanted: [MacPermission: PermissionStatus]? = expected ? [.camera: .granted] : nil
            XCTAssertEqual(statuses, wanted, "\(answer.utf8.count + padding) bytes")
        }
    }

    // MARK: Cancelling the caller

    /// The caller giving up kills the child at once, and isn't held against it.
    func testCancellingTheCallerKillsTheChildPromptly() async throws {
        let url = try script(#"""
            echo $$ > "$(dirname "$0")/pid.new" && mv "$(dirname "$0")/pid.new" "$(dirname "$0")/pid"
            exec sleep 30
            """#)
        let breaker = ChildReadBreaker()
        let reader = ChildProcessReader(executableURL: url, timeLimit: .seconds(10), breaker: breaker)
        let read = Task { await reader.read([.camera]) }
        try await waitForFile("pid", beside: url)

        let cancelled = ContinuousClock.now
        read.cancel()
        let statuses = await read.value

        XCTAssertNil(statuses)
        XCTAssertLessThan(ContinuousClock.now - cancelled, .seconds(1), "returned at once, not at the time limit")
        let gone = try await isGone(try pid(in: url, named: "pid"))
        XCTAssertTrue(gone, "the child was killed")
        XCTAssertFalse(breaker.isTripped, "a cancelled caller says nothing about the child")
    }

    func testCancellingTheCallerStopsAFakeLaunchToo() async throws {
        let stuck = StuckLaunch()
        defer { stuck.releaseAll() }
        let breaker = ChildReadBreaker()
        let reader = ChildProcessReader(timeLimit: .seconds(10), breaker: breaker, launch: { await stuck.launch($0) })
        let read = Task { await reader.read([.camera]) }
        try await Task.sleep(for: .milliseconds(100))

        let cancelled = ContinuousClock.now
        read.cancel()
        let statuses = await read.value

        XCTAssertNil(statuses)
        XCTAssertLessThan(ContinuousClock.now - cancelled, .milliseconds(500))
        XCTAssertEqual(stuck.cancelled, 1)
        XCTAssertFalse(breaker.isTripped)
    }

    func testACallerAlreadyCancelledStartsNothing() async {
        let launch = LaunchRecorder(#"{"camera":"granted"}"#)
        let reader = ChildProcessReader(launch: { await launch.launch($0) })
        let read = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return await reader.read([.camera])
        }
        let statuses = await read.value
        XCTAssertNil(statuses)
        XCTAssertEqual(launch.launches, [])
    }

    // MARK: No copies starting copies

    func testInsideAProbeChildNoChildIsStarted() async {
        let launch = LaunchRecorder(#"{"camera":"granted"}"#)
        let breaker = ChildReadBreaker()
        let reader = ChildProcessReader(breaker: breaker, insideProbe: true, launch: { await launch.launch($0) })

        let statuses = await reader.read([.camera])

        XCTAssertNil(statuses)
        XCTAssertEqual(launch.launches, [])
        XCTAssertFalse(breaker.isTripped)
        XCTAssertTrue(PermissionProbe.isProbeChild(environment: [PermissionProbe.environmentVariable: "1"]))
        XCTAssertFalse(PermissionProbe.isProbeChild(environment: [:]))
        XCTAssertFalse(PermissionProbe.isProbeChild(environment: [PermissionProbe.environmentVariable: "0"]))
    }

    func testThisAppIsInProcessInsideAProbeChild() {
        let executable = URL(fileURLWithPath: "/Applications/Example.app/Contents/MacOS/Example")
        XCTAssertEqual(PermissionProbe.environmentVariable, "MACPERMISSIONS_PROBE")

        let inChild = FreshReads.thisApp(environment: ["MACPERMISSIONS_PROBE": "1"], executableURL: executable)
        let inApp = FreshReads.thisApp(environment: ["HOME": "/Users/example"], executableURL: executable)
        let noExecutable = FreshReads.thisApp(environment: [:], executableURL: nil)

        guard case .inProcess = inChild else { return XCTFail("a probe child must not start probes") }
        guard case .childProcess(let url) = inApp else { return XCTFail("expected a child process") }
        XCTAssertEqual(url, executable)
        guard case .inProcess = noExecutable else { return XCTFail("nothing to start") }
    }

    // MARK: Breaker

    private let likelyCause = "PermissionProbe.runIfRequested() isn't called first in main"

    /// A breaker with a 5 s window on a clock the test moves.
    private func makeBreaker(_ clock: ManualClock, messages: StringLog = StringLog()) -> ChildReadBreaker {
        ChildReadBreaker(window: .seconds(5), now: { clock.now }, log: { messages.append($0) })
    }

    /// One child read on its own, start to end, at the clock's time. False if
    /// the breaker refused to start it.
    @discardableResult
    private func separateRead(_ breaker: ChildReadBreaker, _ end: ChildReadBreaker.ReadEnd) -> Bool {
        guard let read = breaker.readStarted() else { return false }
        breaker.readEnded(read, end)
        return true
    }

    func testTheTimeLimitLeavesRoomForAFirstLaunchAfterAnUpdate() {
        XCTAssertEqual(ChildProcessReader.defaultTimeLimit, .seconds(5))
        XCTAssertEqual(ChildReadBreaker.failuresToTrip, 2)
    }

    func testOneFailureDoesNotTurnChildReadsOff() {
        let messages = StringLog()
        let breaker = makeBreaker(ManualClock(), messages: messages)
        separateRead(breaker, .failed("slow"))
        XCTAssertFalse(breaker.isTripped)
        XCTAssertEqual(messages.all, [])
    }

    /// An Allow click re-reads its row while a refresh's read runs: two
    /// children slowed by the same first launch.
    func testTwoOverlappingFailuresLeaveChildReadsOn() throws {
        let clock = ManualClock()
        let breaker = makeBreaker(clock)
        let refresh = try XCTUnwrap(breaker.readStarted())
        clock.advance(.seconds(1))
        let afterAllow = try XCTUnwrap(breaker.readStarted())
        clock.advance(.seconds(4))
        breaker.readEnded(refresh, .failed("slow"))
        clock.advance(.seconds(1))
        breaker.readEnded(afterAllow, .failed("slow"))
        XCTAssertFalse(breaker.isTripped, "a read that overlapped the counted one doesn't count")
    }

    func testFailuresWhoseStartsAreAWindowApartTurnChildReadsOff() {
        let clock = ManualClock()
        let messages = StringLog()
        let breaker = makeBreaker(clock, messages: messages)
        separateRead(breaker, .failed("slow"))
        clock.advance(.milliseconds(4_900))
        separateRead(breaker, .failed("slow"))
        XCTAssertFalse(breaker.isTripped, "started 4.9 s after the counted one")

        clock.advance(.milliseconds(100))
        separateRead(breaker, .failed("garbage"))
        XCTAssertTrue(breaker.isTripped, "started 5 s after the counted one")
        XCTAssertFalse(separateRead(breaker, .answered), "off for good: no read starts")
        XCTAssertEqual(messages.all.count, 1)
        XCTAssertTrue(messages.all.first?.contains("(the last: garbage)") == true, "\(messages.all)")
        XCTAssertTrue(messages.all.first?.contains(likelyCause) == true, "\(messages.all)")
    }

    func testFailureSuccessFailureLeavesChildReadsOn() {
        let clock = ManualClock()
        let breaker = makeBreaker(clock)
        separateRead(breaker, .failed("slow"))
        clock.advance(.seconds(5))
        separateRead(breaker, .answered)
        clock.advance(.seconds(5))
        separateRead(breaker, .failed("slow"))
        XCTAssertFalse(breaker.isTripped, "failure, success, failure")

        clock.advance(.seconds(5))
        separateRead(breaker, .failed("slow"))
        XCTAssertTrue(breaker.isTripped, "two in a row since the good read")
    }

    /// A good read resets everything, including when the last counted
    /// failure started: the next failure counts at once.
    func testAGoodReadAlsoForgetsWhenTheLastCountedFailureStarted() {
        let clock = ManualClock()
        let breaker = makeBreaker(clock)
        separateRead(breaker, .failed("slow"))
        clock.advance(.seconds(1))
        separateRead(breaker, .answered)
        clock.advance(.seconds(1))
        separateRead(breaker, .failed("slow"))
        clock.advance(.seconds(5))
        separateRead(breaker, .failed("slow"))
        XCTAssertTrue(breaker.isTripped, "the failure at 2 s counted, so the one at 7 s is the second")
    }

    func testACancelledReadCountsNeitherWay() {
        let clock = ManualClock()
        let breaker = makeBreaker(clock)
        separateRead(breaker, .failed("slow"))
        clock.advance(.seconds(5))
        separateRead(breaker, .cancelled)
        XCTAssertFalse(breaker.isTripped, "a cancel isn't a failure")
        separateRead(breaker, .failed("slow"))
        XCTAssertTrue(breaker.isTripped, "nor a good read: the count went on")
    }

    /// Two windows polling every 2 s, 1 s apart, every read failing. There
    /// is always a read running, so no quiet gap ever separates the failures;
    /// child reads still turn off within about two time limits, whether the
    /// reads fail fast or time out.
    func testTwoReadersPollingAtOffsetTimesTripWithinAboutTwoTimeLimits() throws {
        for duration in [100, 5_000] {
            let clock = ManualClock()
            let breaker = makeBreaker(clock)
            var running: [(read: ChildReadBreaker.Read, endsAt: Int)?] = [nil, nil]
            var trippedAt: Int?
            for ms in stride(from: 0, through: 30_000, by: 100) {
                clock.set(.milliseconds(ms))
                for poller in 0..<2 {
                    if let read = running[poller], read.endsAt <= ms {
                        breaker.readEnded(read.read, .failed("slow"))
                        running[poller] = nil
                    }
                    // A tick every 2 s, the second poller 1 s later; a tick
                    // while its read runs is skipped, as the center does.
                    let offset = poller * 1_000
                    guard ms >= offset, (ms - offset) % 2_000 == 0, running[poller] == nil,
                        let read = breaker.readStarted()
                    else { continue }
                    running[poller] = (read, ms + duration)
                }
                if breaker.isTripped {
                    trippedAt = ms
                    break
                }
            }
            let at = try XCTUnwrap(trippedAt, "\(duration) ms reads never turned child reads off")
            XCTAssertLessThanOrEqual(at, 12_000, "\(duration) ms reads: within about two time limits and a tick")
        }
    }

    /// Through the reader: each kind of failed read counts, and the second,
    /// a time limit later, turns child reads off.
    func testTwoFailedChildReadsInARowTurnChildReadsOff() async {
        for output in [nil, "Example 1.0 starting up"] {
            let name = output ?? "no output"
            let clock = ManualClock()
            let launch = LaunchRecorder(output)
            let messages = StringLog()
            let breaker = makeBreaker(clock, messages: messages)
            let reader = ChildProcessReader(breaker: breaker, launch: { await launch.launch($0) })

            let first = await reader.read([.camera])
            XCTAssertNil(first, name)
            XCTAssertFalse(breaker.isTripped, "\(name): one failure isn't enough")
            XCTAssertEqual(messages.all, [], name)

            clock.advance(.seconds(5))
            let second = await reader.read([.camera])
            let third = await reader.read([.camera])

            XCTAssertNil(second, name)
            XCTAssertNil(third, name)
            XCTAssertTrue(breaker.isTripped, name)
            XCTAssertEqual(launch.launches.count, 2, "\(name): no launch once off")
            XCTAssertEqual(messages.all.count, 1, "\(name): logged once")
            XCTAssertTrue(messages.all.first?.contains(likelyCause) == true, "\(name): \(messages.all)")
        }
    }

    func testTwoTimedOutChildReadsInARowTurnChildReadsOff() async {
        let stuck = StuckLaunch()
        defer { stuck.releaseAll() }
        let clock = ManualClock()
        let messages = StringLog()
        let breaker = makeBreaker(clock, messages: messages)
        let reader = ChildProcessReader(
            timeLimit: .milliseconds(100), breaker: breaker, launch: { await stuck.launch($0) })

        _ = await reader.read([.camera])
        XCTAssertFalse(breaker.isTripped, "one slow start isn't enough")
        clock.advance(.seconds(5))
        _ = await reader.read([.camera])
        _ = await reader.read([.camera])

        XCTAssertTrue(breaker.isTripped)
        XCTAssertEqual(stuck.cancelled, 2, "two launches, then none")
        XCTAssertEqual(messages.all.count, 1)
        XCTAssertTrue(messages.all.first?.contains("took longer than") == true, "\(messages.all)")
    }

    /// The same through the reader: two children that time out together
    /// don't turn child reads off; a timeout a time limit later does.
    func testTwoOverlappingTimedOutReadsCountOnce() async {
        let stuck = StuckLaunch()
        defer { stuck.releaseAll() }
        let clock = ManualClock()
        let breaker = makeBreaker(clock)
        let reader = ChildProcessReader(
            timeLimit: .milliseconds(200), breaker: breaker, launch: { await stuck.launch($0) })

        async let refresh = reader.read([.camera, .microphone])
        async let afterAllow = reader.read([.camera])
        let (first, second) = await (refresh, afterAllow)

        XCTAssertNil(first)
        XCTAssertNil(second)
        XCTAssertEqual(stuck.cancelled, 2, "both children were stopped")
        XCTAssertFalse(breaker.isTripped, "one slow start, not two")

        clock.advance(.seconds(5))
        _ = await reader.read([.camera])
        XCTAssertTrue(breaker.isTripped)
    }

    /// A slow first launch after an update, then good reads: child reads stay on.
    func testFailureThenSuccessThenFailureLeavesChildReadsOn() async {
        let good = #"{"camera":"granted"}"#
        let launch = LaunchRecorder(answers: [nil, good, "garbage", good])
        let clock = ManualClock()
        let messages = StringLog()
        let breaker = makeBreaker(clock, messages: messages)
        let reader = ChildProcessReader(breaker: breaker, launch: { await launch.launch($0) })

        var results: [[MacPermission: PermissionStatus]?] = []
        for _ in 0..<4 {
            results.append(await reader.read([.camera]))
            clock.advance(.seconds(5))
        }

        XCTAssertEqual(results, [nil, [.camera: .granted], nil, [.camera: .granted]])
        XCTAssertFalse(breaker.isTripped)
        XCTAssertEqual(launch.launches.count, 4)
        XCTAssertEqual(messages.all, [])
    }

    func testAGoodChildReadLeavesChildReadsOn() async {
        let launch = LaunchRecorder(#"{"camera":"granted"}"#)
        let messages = StringLog()
        let breaker = makeBreaker(ManualClock(), messages: messages)
        let reader = ChildProcessReader(breaker: breaker, launch: { await launch.launch($0) })

        _ = await reader.read([.camera])
        _ = await reader.read([.camera])

        XCTAssertFalse(breaker.isTripped)
        XCTAssertEqual(launch.launches.count, 2)
        XCTAssertEqual(messages.all, [])
    }

    /// An app that passes `.thisApp` but forgot `runIfRequested()`: its child
    /// boots as the whole app and never answers. Two launches, each killed at
    /// the limit, then every read is in-process.
    func testAMissingProbeHookCostsTwoLaunches() async throws {
        let url = try script(#"""
            echo started >> "$(dirname "$0")/launches"
            exec sleep 30
            """#)
        let checks = FakeChecks()
        checks.cameraResult = .denied
        let clock = ManualClock()
        let reader = ChildProcessReader(executableURL: url, timeLimit: .milliseconds(300), breaker: makeBreaker(clock))
        let source = source(checks, reader: reader)
        let camera = PermissionRequirement(.camera, reason: "r")

        for _ in 0..<4 {
            let status = await source.status(for: camera)
            XCTAssertEqual(status, RequirementStatus(overall: .denied), "read here instead")
            clock.advance(.seconds(5))
        }

        let launches = try String(
            contentsOf: url.deletingLastPathComponent().appendingPathComponent("launches"), encoding: .utf8)
        XCTAssertEqual(launches, "started\nstarted\n", "two stray launches, not one per read")
        XCTAssertEqual(checks.calls, ["camera", "camera", "camera", "camera"])
    }

    // MARK: Local source

    private let alpha = AutomationTarget(bundleID: "com.example.alpha", name: "Alpha")

    private func source(
        _ checks: FakeChecks, reader: ChildProcessReader, info: [String: Any] = infoWithEveryUsageKey()
    ) -> LocalStatusSource {
        LocalStatusSource(
            checks: checks, defaults: defaults, infoDictionary: info, childReader: reader, now: { Date() })
    }

    func testAPlainRowComesFromTheChild() async {
        let checks = FakeChecks()
        checks.cameraResult = .denied
        let launch = LaunchRecorder(#"{"camera":"granted"}"#)

        let status = await source(checks, reader: ChildProcessReader(launch: { await launch.launch($0) }))
            .status(for: PermissionRequirement(.camera, reason: "r"))

        XCTAssertEqual(status, RequirementStatus(overall: .granted))
        XCTAssertEqual(launch.launches, [[probe, "camera"]])
        XCTAssertEqual(checks.calls, [], "not read here as well")
    }

    func testAFailedChildReadFallsBackToTheChecksHere() async {
        for output in [nil, "garbage"] {
            let checks = FakeChecks()
            checks.cameraResult = .denied
            let launch = LaunchRecorder(output)

            let status = await source(checks, reader: ChildProcessReader(launch: { await launch.launch($0) }))
                .status(for: PermissionRequirement(.camera, reason: "r"))

            XCTAssertEqual(status, RequirementStatus(overall: .denied), "\(output ?? "nil")")
            XCTAssertEqual(launch.launches.count, 1)
            XCTAssertEqual(checks.calls, ["camera"])
        }
    }

    func testAPlainRowTheChildLeftOutIsReadHere() async {
        let checks = FakeChecks()
        checks.cameraResult = .denied
        checks.microphoneResult = .granted
        let launch = LaunchRecorder(#"{"camera":"granted"}"#)
        let camera = PermissionRequirement(.camera, reason: "r")
        let microphone = PermissionRequirement(.microphone, reason: "r")

        let report = await source(checks, reader: ChildProcessReader(launch: { await launch.launch($0) }))
            .statuses(for: [camera, microphone])

        XCTAssertEqual(
            report.statuses,
            ["camera": RequirementStatus(overall: .granted), "microphone": RequirementStatus(overall: .granted)])
        XCTAssertEqual(launch.launches, [[probe, "camera", "microphone"]])
        XCTAssertEqual(checks.calls, ["microphone"])
    }

    /// Every plain row in one read goes to one child, each permission once.
    func testThePlainRowsShareOneChild() async {
        let checks = FakeChecks()
        let launch = LaunchRecorder(
            #"{"camera":"granted","contacts":"denied","full_disk_access":"not_determined"}"#)
        let rows = [
            PermissionRequirement(.camera, reason: "r"),
            PermissionRequirement(.contacts, reason: "r"),
            PermissionRequirement(.fullDiskAccess, reason: "r"),
            PermissionRequirement(.camera, reason: "again", id: "camera-2"),
        ]

        let reader = ChildProcessReader(launch: { await launch.launch($0) })
        let report = await source(checks, reader: reader).statuses(for: rows)

        XCTAssertEqual(launch.launches, [[probe, "camera", "contacts", "full_disk_access"]])
        XCTAssertEqual(
            report.statuses,
            [
                "camera": RequirementStatus(overall: .granted), "camera-2": RequirementStatus(overall: .granted),
                "contacts": RequirementStatus(overall: .denied),
                "full_disk_access": RequirementStatus(overall: .notDetermined),
            ])
        XCTAssertEqual(checks.calls, [])
        XCTAssertEqual(report.responsiblePath, TCCPreflight.responsibleProcessPath(), "the path is read here")
    }

    func testRowsWithoutAPlainCheckNeverGoToTheChild() async {
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]
        checks.notificationsResult = .granted
        let launch = LaunchRecorder(#"{"camera":"granted","notifications":"denied"}"#)
        let source = self.source(checks, reader: ChildProcessReader(launch: { await launch.launch($0) }))
        let automation = PermissionRequirement(.automation, reason: "r", automationTargets: [alpha])
        let notifications = PermissionRequirement(.notifications, reason: "r")
        let localNetwork = PermissionRequirement(.localNetwork, reason: "r", bonjourServiceType: "_example._tcp")

        for row in [automation, notifications, localNetwork] { _ = await source.status(for: row) }
        XCTAssertEqual(launch.launches, [], "no child for a row without a plain check")

        let report = await source.statuses(
            for: [automation, PermissionRequirement(.camera, reason: "r"), notifications, localNetwork])
        XCTAssertEqual(launch.launches, [[probe, "camera"]])
        XCTAssertEqual(report.statuses["camera"], RequirementStatus(overall: .granted))
        XCTAssertEqual(report.statuses["notifications"], RequirementStatus(overall: .granted), "read here")
        XCTAssertEqual(report.statuses["local_network"], RequirementStatus(overall: .notDetermined))
        XCTAssertEqual(report.statuses["automation"]?.note, "Open Alpha to check")
    }

    func testTheMissingKeyNoteStillAppliesToAChildRead() async {
        let launch = LaunchRecorder(#"{"camera":"granted"}"#)
        let reader = ChildProcessReader(launch: { await launch.launch($0) })
        let source = self.source(FakeChecks(), reader: reader, info: [:])
        let camera = PermissionRequirement(.camera, reason: "r")

        let single = await source.status(for: camera)
        let batch = await source.statuses(for: [camera]).statuses["camera"]

        let expected = RequirementStatus(
            overall: .granted, note: "This app's Info.plist is missing NSCameraUsageDescription")
        XCTAssertEqual(single, expected)
        XCTAssertEqual(batch, expected)
    }

    /// Without fresh reads every row is read here, as before.
    func testInProcessReadsStartNoChild() async {
        let checks = FakeChecks()
        checks.cameraResult = .granted
        let source = LocalStatusSource(checks: checks, defaults: defaults, infoDictionary: infoWithEveryUsageKey())
        XCTAssertNil(source.childReader)

        let report = await source.statuses(
            for: [PermissionRequirement(.camera, reason: "r"), PermissionRequirement(.microphone, reason: "r")])

        XCTAssertEqual(
            report.statuses,
            ["camera": RequirementStatus(overall: .granted), "microphone": RequirementStatus(overall: .unknown)])
        XCTAssertEqual(Set(checks.calls), ["camera", "microphone"])
    }

    /// The public option, end to end: a real child answers the plain row.
    func testChildProcessReadsThroughTheGivenExecutable() async throws {
        let url = try script(#"printf '{"camera":"granted"}\n'"#)
        let checks = FakeChecks()
        checks.cameraResult = .denied
        let source = LocalStatusSource(
            checks: checks, defaults: defaults, infoDictionary: infoWithEveryUsageKey(),
            freshReads: .childProcess(executableURL: url))

        let status = await source.status(for: PermissionRequirement(.camera, reason: "r"))

        XCTAssertEqual(status, RequirementStatus(overall: .granted))
        XCTAssertEqual(checks.calls, [])
    }

    func testTheLocalSourceReadsPlainRowsTogetherOnlyInAChild() {
        let inProcess = LocalStatusSource(checks: FakeChecks(), defaults: defaults, infoDictionary: [:])
        let child = LocalStatusSource(
            checks: FakeChecks(), defaults: defaults, infoDictionary: [:],
            freshReads: .childProcess(executableURL: URL(fileURLWithPath: "/usr/bin/true")))
        XCTAssertFalse(inProcess.readsPlainRowsTogether)
        XCTAssertTrue(child.readsPlainRowsTogether)
        XCTAssertFalse(FakeSource().readsPlainRowsTogether, "off unless a source says so")
    }

    /// The center and a child-reading source together: one child per refresh
    /// for every plain row, the other rows read here.
    @MainActor
    func testACenterOverAChildReadingSourceStartsOneChildPerRefresh() async {
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]
        let launch = LaunchRecorder(#"{"camera":"granted","microphone":"denied"}"#)
        let source = source(checks, reader: ChildProcessReader(launch: { await launch.launch($0) }))
        let center = PermissionCenter(
            requirements: [
                PermissionRequirement(.camera, reason: "r"),
                PermissionRequirement(.automation, reason: "r", automationTargets: [alpha]),
                PermissionRequirement(.microphone, reason: "r"),
            ],
            local: source, asker: FakeAsker(), pollInterval: 60)

        await center.refresh()

        XCTAssertEqual(launch.launches, [[probe, "camera", "microphone"]])
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        XCTAssertEqual(center.statuses["microphone"]?.overall, .denied)
        XCTAssertEqual(center.statuses["automation"]?.note, "Open Alpha to check")
    }

    func testThisAppIsThisExecutable() throws {
        let executable = try XCTUnwrap(Bundle.main.executableURL, "the test runner has an executable")
        guard case .childProcess(let url) = FreshReads.thisApp else { return XCTFail("expected a child process") }
        XCTAssertEqual(url, executable)
    }

    func testProbeReportTreatsFolderAsGrantedUnderFullDiskAccess() {
        let checks = FakeChecks()
        checks.tccResults = [
            "kTCCServiceSystemPolicyDownloadsFolder": .notDetermined,
            "kTCCServiceSystemPolicyAllFiles": .granted,
        ]

        let report = PermissionProbe.report(for: [.downloadsFolder], checks: checks)

        XCTAssertEqual(report, ["downloads_folder": "granted"])
    }
}
