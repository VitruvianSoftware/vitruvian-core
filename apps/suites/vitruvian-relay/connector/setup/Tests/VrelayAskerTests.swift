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
import MacPermissions
import VrelaySetupCore
import XCTest

final class VrelayAskerTests: XCTestCase {
    let app = URL(fileURLWithPath: "/Applications/Vitruvian Desktop Relay.app", isDirectory: true)

    private func row(_ id: String) throws -> PermissionRequirement {
        try XCTUnwrap(VrelayRequirements.all(appURL: app).first { $0.id == id })
    }

    private func asker(_ runner: any CommandRunning, opened: OpenedURLs = OpenedURLs()) -> VrelayAsker {
        VrelayAsker(
            bridge: VrelayBridge(setupAppURL: fakeSetupApp, runner: runner), openURL: { opened.append($0) })
    }

    func testEveryExitButSixtyFourMeansReadTheRowAgain() async throws {
        // 0 asked and answered; 1 agent not running; 2 not taken or answered in time;
        // 3 the agent lost the request; 74 couldn't write;
        // 75 another request waiting; 129, 130, 143 cancelled by a signal.
        for status: Int32 in [0, 1, 2, 3, 74, 75, 129, 130, 143] {
            let opened = OpenedURLs()
            let handled = await asker(FakeRunner(status: status), opened: opened).askHelper(try row("vrelay.desktop"))
            XCTAssertTrue(handled, "exit \(status)")
            XCTAssertEqual(opened.urls, [], "exit \(status) must not open System Settings")
        }
    }

    func testAKeyItCannotAskIsNotHandled() async throws {
        let handled = await asker(FakeRunner(status: 64)).askHelper(try row("vrelay.desktop"))
        XCTAssertFalse(handled)
    }

    func testVrelayThatCannotBeStartedStillReadsTheRowAgain() async throws {
        // Not false: that would open a folder's Settings pane, which has no "+" and says nothing.
        // The row's status read fails the same way and shows why (see VrelayBridgeTests).
        let opened = OpenedURLs()
        let handled = await asker(FakeRunner { throw CannotStart() }, opened: opened).askHelper(try row("vrelay.desktop"))
        XCTAssertTrue(handled)
        XCTAssertEqual(opened.urls, [])
    }

    func testEachAskableRowAsksItsOwnKey() async throws {
        let runner = FakeRunner(status: 0)
        let asker = asker(runner)
        for id in ["vrelay.desktop", "vrelay.documents", "vrelay.downloads", "vrelay.applescript"] {
            _ = await asker.askHelper(try row(id))
        }
        XCTAssertEqual(
            runner.calls.map(\.arguments),
            [
                ["permissions", "--ask", "desktop_folder"], ["permissions", "--ask", "documents_folder"],
                ["permissions", "--ask", "downloads_folder"], ["permissions", "--ask", "automation"],
            ])
    }

    func testEveryRowTheAgentCanAskHasAnAskKey() {
        // So the "no key" answer below is never reached from a row the package asks through.
        for row in VrelayRequirements.all(appURL: app) where row.helperCanAsk {
            XCTAssertNotNil(VrelayRequirements.askKey(for: row.permission), row.id)
        }
    }

    func testARowWithNoAskKeyReadsAsHandledAndNeverRunsTheAgent() async throws {
        let runner = FakeRunner(status: 0)
        let opened = OpenedURLs()
        let asker = asker(runner, opened: opened)
        for id in ["vrelay.accessibility", "vrelay.screen_recording", "vrelay.full_disk_access"] {
            let handled = await asker.askHelper(try row(id))
            XCTAssertTrue(handled, id)
        }
        XCTAssertEqual(runner.calls, [], "the agent is never run for these")
        XCTAssertEqual(opened.urls, [])
    }

    // MARK: Quitting

    func testStoppingCancelsAnAskInFlightAndWaitsForIt() async throws {
        let runner = WaitingRunner()
        let asker = asker(runner)
        let desktop = try row("vrelay.desktop")
        let asking = Task { await asker.askHelper(desktop) }
        try await waitUntil { runner.startedCount == 1 }
        XCTAssertEqual(runner.cancelledCount, 0, "it waits for the dialog until told to stop")

        let allEnded = asker.stopAsking(waitingUpTo: 5)

        XCTAssertTrue(allEnded)
        XCTAssertEqual(runner.cancelledCount, 1)
        // The cancelled ask ends as "handled", so the row is read again rather than sent to Settings.
        let handled = await asking.value
        XCTAssertTrue(handled)
    }

    /// `vrelay` notices SIGTERM up to a second after it is sent, then takes
    /// its request back. Stopping on quit waits long enough for that.
    func testStoppingWaitsLongEnoughForVrelayToNoticeSIGTERM() async throws {
        XCTAssertEqual(VrelayAsker.stopWait, 2)
        let runner = WaitingRunner(endDelay: 1.2)
        let asker = asker(runner)
        let desktop = try row("vrelay.desktop")
        let asking = Task { await asker.askHelper(desktop) }
        try await waitUntil { runner.startedCount == 1 }

        XCTAssertTrue(asker.stopAsking(), "ended within the default wait")
        _ = await asking.value
    }

    func testStoppingWithNothingInFlightIsImmediate() {
        let started = Date()
        XCTAssertTrue(asker(FakeRunner(status: 0)).stopAsking(waitingUpTo: 5))
        XCTAssertLessThan(Date().timeIntervalSince(started), 1)
    }

    func testCancellingTheCallerStopsTheAskToo() async throws {
        let runner = WaitingRunner()
        let asker = asker(runner)
        let desktop = try row("vrelay.desktop")
        let asking = Task { await asker.askHelper(desktop) }
        try await waitUntil { runner.startedCount == 1 }
        asking.cancel()
        _ = await asking.value
        XCTAssertEqual(runner.cancelledCount, 1)
    }

    func testAnAskAfterAStopCompletesAndTheStopIsNotStuck() async throws {
        let runner = FakeRunner(status: 0)
        let asker = asker(runner)
        let first = await asker.askHelper(try row("vrelay.desktop"))
        XCTAssertTrue(first)
        XCTAssertTrue(asker.stopAsking(waitingUpTo: 1))
        let second = await asker.askHelper(try row("vrelay.documents"))
        XCTAssertTrue(second)
        XCTAssertEqual(runner.calls.count, 2)
    }

    private func waitUntil(_ condition: @Sendable () -> Bool) async throws {
        for _ in 0..<500 where !condition() { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertTrue(condition(), "timed out waiting")
    }

    func testAskDoesNothing() async throws {
        let runner = FakeRunner(status: 0)
        let opened = OpenedURLs()
        await asker(runner, opened: opened).ask(try row("vrelay.desktop"))
        XCTAssertEqual(runner.calls, [])
        XCTAssertEqual(opened.urls, [])
    }

    func testOpenSettingsOpensThePermissionsPane() {
        let opened = OpenedURLs()
        let asker = asker(FakeRunner(status: 0), opened: opened)
        let permissions: [MacPermission] = [.accessibility, .screenRecording, .fullDiskAccess, .automation, .desktopFolder]
        for permission in permissions {
            asker.openSettings(permission)
        }
        XCTAssertEqual(opened.urls, permissions.map(\.settingsURL))
    }
}

final class OpenedURLs: @unchecked Sendable {
    private let lock = NSLock()
    private var all: [URL] = []

    func append(_ url: URL) { lock.withLock { all.append(url) } }
    var urls: [URL] { lock.withLock { all } }
}
