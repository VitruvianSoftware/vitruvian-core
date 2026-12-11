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

/// Records each launch's arguments and answers every one with `output`.
private final class LaunchRecorder: @unchecked Sendable {
    private let lock = NSLock()
    private var log: [[String]] = []
    private let output: Data?

    init(_ output: String?) {
        self.output = output.map { Data($0.utf8) }
    }

    /// The arguments of every launch, in order.
    var launches: [[String]] { lock.withLock { log } }

    func launch(_ arguments: [String]) async -> Data? {
        lock.withLock { log.append(arguments) }
        return output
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

        let statuses = await ChildProcessReader(executableURL: url).read([.camera, .microphone])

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
        let statuses = await ChildProcessReader(executableURL: url).read([.camera])
        XCTAssertNil(statuses)
    }

    func testAChildThatCannotStartIsNil() async {
        let missing = FileManager.default.temporaryDirectory
            .appendingPathComponent("no-such-probe-\(UUID().uuidString)")
        let statuses = await ChildProcessReader(executableURL: missing).read([.camera])
        XCTAssertNil(statuses)
    }

    func testARealChildThatHangsIsKilledAtTheTimeLimit() async throws {
        let url = try script(#"""
            echo $$ > "$(dirname "$0")/pid"
            exec sleep 30
            """#)
        let reader = ChildProcessReader(executableURL: url, timeLimit: .milliseconds(500))

        let start = ContinuousClock.now
        let statuses = await reader.read([.camera])
        let elapsed = ContinuousClock.now - start

        XCTAssertNil(statuses)
        XCTAssertLessThan(elapsed, .milliseconds(1_500), "the time limit ends the wait")
        let pidText = try String(
            contentsOf: url.deletingLastPathComponent().appendingPathComponent("pid"), encoding: .utf8)
        let pid = try XCTUnwrap(pid_t(pidText.trimmingCharacters(in: .whitespacesAndNewlines)))
        func isGone() -> Bool { kill(pid, 0) == -1 && errno == ESRCH }
        let end = ContinuousClock.now + .seconds(3)
        while !isGone(), ContinuousClock.now < end { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertTrue(isGone(), "the child was killed and reaped")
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

    func testThisAppIsThisExecutable() throws {
        let executable = try XCTUnwrap(Bundle.main.executableURL, "the test runner has an executable")
        guard case .childProcess(let url) = FreshReads.thisApp else { return XCTFail("expected a child process") }
        XCTAssertEqual(url, executable)
    }
}
