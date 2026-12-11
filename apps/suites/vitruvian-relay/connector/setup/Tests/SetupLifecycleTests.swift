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
import VrelaySetupCore
import XCTest

/// The setup app ends when the person closes the panel, and never because
/// the panel is out of sight. On macOS 27.2.1 it quit with no click while
/// the docking code had the panel ordered out.
@MainActor
final class SetupLifecycleTests: XCTestCase {
    /// Everything the lifecycle did to the process, in order.
    private final class Log {
        var calls: [String] = []
    }

    private func lifecycle(_ log: Log, notifications: NotificationCenter) -> SetupLifecycle {
        let environment = SetupLifecycle.Environment(
            terminate: { log.calls.append("terminate") },
            disableAutomaticTermination: { log.calls.append("disableAutomatic(\($0))") },
            enableAutomaticTermination: { log.calls.append("enableAutomatic(\($0))") },
            disableSuddenTermination: { log.calls.append("disableSudden") },
            enableSuddenTermination: { log.calls.append("enableSudden") },
            notifications: notifications)
        return SetupLifecycle(environment: environment) { log.calls.append("stopAsking") }
    }

    private func panel() -> NSPanel {
        let panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 200, height: 100), styleMask: [.titled, .closable],
            backing: .buffered, defer: true)
        panel.isReleasedWhenClosed = false
        return panel
    }

    /// Lets a quit that waits a turn of the run loop happen.
    private func turn() async {
        for _ in 0..<3 { await Task.yield() }
        try? await Task.sleep(for: .milliseconds(20))
    }

    func testTheAppDoesNotQuitWhenItsLastWindowCloses() {
        XCTAssertFalse(SetupLifecycle.terminatesAfterLastWindowClosed)
    }

    func testWhileThePanelIsUpMacOSMayNotEndTheApp() {
        let log = Log()
        let lifecycle = lifecycle(log, notifications: NotificationCenter())
        lifecycle.watch(panel())
        XCTAssertTrue(lifecycle.isWatching)
        XCTAssertEqual(
            log.calls, ["disableAutomatic(The permissions window is open.)", "disableSudden"],
            "automatic and sudden termination are off while the panel is up")
    }

    /// The docking code orders the panel out while System Settings covers it.
    /// That is not the person closing it: the app keeps running.
    func testAHiddenPanelDoesNotQuitTheApp() async {
        let log = Log()
        let lifecycle = lifecycle(log, notifications: .default)
        let window = panel()
        lifecycle.watch(window)
        window.orderFrontRegardless()
        window.orderOut(nil)
        XCTAssertFalse(window.isVisible)
        await turn()
        XCTAssertFalse(log.calls.contains("terminate"), "hidden is not closed")
        XCTAssertFalse(log.calls.contains("stopAsking"))
        XCTAssertFalse(log.calls.contains("enableSudden"), "still kept alive while hidden")
        XCTAssertTrue(lifecycle.isWatching)
        window.close()
        await turn()
    }

    /// Continue, Skip for now, the close button and Cmd-W all close the
    /// panel: its close notification ends the app, after taking back any ask.
    func testClosingThePanelStopsTheAskAndQuits() async {
        let log = Log()
        let lifecycle = lifecycle(log, notifications: .default)
        let window = panel()
        lifecycle.watch(window)
        log.calls = []
        window.close()
        XCTAssertEqual(
            log.calls, ["enableAutomatic(The permissions window is open.)", "enableSudden", "stopAsking"],
            "the quit waits for the panel to finish closing")
        await turn()
        XCTAssertEqual(log.calls.last, "terminate")
        XCTAssertEqual(log.calls.filter { $0 == "terminate" }.count, 1)
        XCTAssertFalse(lifecycle.isWatching)
    }

    /// Only the watched panel's closing counts, not another window's.
    func testAnotherWindowClosingDoesNotQuit() async {
        let log = Log()
        let lifecycle = lifecycle(log, notifications: .default)
        let watched = panel()
        lifecycle.watch(watched)
        let other = panel()
        other.close()
        await turn()
        XCTAssertFalse(log.calls.contains("terminate"))
        watched.close()
        await turn()
        XCTAssertEqual(log.calls.last, "terminate")
    }

    /// Reopening the app presents the same panel again: watching it twice
    /// keeps one hold on the app, so closing it lets go of it once.
    func testWatchingTheSamePanelAgainChangesNothing() async {
        let log = Log()
        let lifecycle = lifecycle(log, notifications: .default)
        let window = panel()
        lifecycle.watch(window)
        lifecycle.watch(window)
        XCTAssertEqual(log.calls.filter { $0.hasPrefix("disableAutomatic") }.count, 1)
        XCTAssertEqual(log.calls.filter { $0 == "disableSudden" }.count, 1)
        window.close()
        await turn()
        XCTAssertEqual(log.calls.filter { $0.hasPrefix("enableAutomatic") }.count, 1)
        XCTAssertEqual(log.calls.filter { $0 == "enableSudden" }.count, 1)
        XCTAssertEqual(log.calls.filter { $0 == "terminate" }.count, 1)
    }
}
