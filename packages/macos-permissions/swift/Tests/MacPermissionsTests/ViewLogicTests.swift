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
import XCTest

@testable import MacPermissions

/// The rules behind what each row shows, tested without drawing anything.
@MainActor
final class ViewLogicTests: XCTestCase {
    private let calculator = URL(fileURLWithPath: "/System/Applications/Calculator.app")

    // MARK: Status pill

    func testPillTextAndTintPerStatus() {
        XCTAssertEqual(StatusPill(permission: .camera, status: .granted), StatusPill(text: "Allowed", tint: .green))
        XCTAssertEqual(StatusPill(permission: .camera, status: .denied), StatusPill(text: "Off", tint: .orange))
        XCTAssertEqual(
            StatusPill(permission: .camera, status: .notDetermined), StatusPill(text: "Not asked yet", tint: .grey))
        XCTAssertEqual(StatusPill(permission: .camera, status: .unknown), StatusPill(text: "Can't check", tint: .grey))
    }

    /// Accessibility and Screen Recording only answer yes or no, so "not yet" can
    /// also mean the person switched it off.
    func testYesNoPermissionsSayNotAllowedInsteadOfNotAskedYet() {
        for permission in [MacPermission.accessibility, .screenRecording] {
            XCTAssertEqual(
                StatusPill(permission: permission, status: .notDetermined),
                StatusPill(text: "Not allowed", tint: .grey), "\(permission)")
            XCTAssertEqual(StatusPill(permission: permission, status: .granted).text, "Allowed")
            XCTAssertEqual(StatusPill(permission: permission, status: .denied).text, "Off")
            XCTAssertEqual(StatusPill(permission: permission, status: .unknown).text, "Can't check")
        }
        for permission in MacPermission.allCases where permission != .accessibility && permission != .screenRecording {
            XCTAssertEqual(StatusPill(permission: permission, status: .notDetermined).text, "Not asked yet")
        }
    }

    // MARK: Button

    func testButtonPerStatus() {
        XCTAssertEqual(RowAction(status: RequirementStatus(overall: .notDetermined)), .allow)
        XCTAssertEqual(RowAction(status: RequirementStatus(overall: .denied)), .openSettings)
        XCTAssertEqual(RowAction(status: RequirementStatus(overall: .unknown)), .openSettings)
        XCTAssertNil(RowAction(status: RequirementStatus(overall: .granted)))
        XCTAssertNil(RowAction(status: nil), "no button while the first check runs")
        // The button depends on the status alone, so Accessibility and Screen
        // Recording still offer "Allow…" when their pill says "Not allowed".
    }

    func testButtonTitles() {
        XCTAssertEqual(RowAction.allow.title, "Allow…")
        XCTAssertEqual(RowAction.openSettings.title, "Open Settings")
    }

    // MARK: Hints

    func testOnlyLocalNetworkHasASettingsHint() {
        XCTAssertEqual(MacPermission.localNetwork.settingsHint, "In Privacy & Security, open Local Network.")
        for permission in MacPermission.allCases where permission != .localNetwork {
            XCTAssertNil(permission.settingsHint, "\(permission)")
        }
    }

    func testLocalNetworkHintShowsUntilGranted() {
        let row = PermissionRequirement(.localNetwork, reason: "r")
        let hint = "In Privacy & Security, open Local Network."
        XCTAssertEqual(row.hints(for: RequirementStatus(overall: .denied)), [hint])
        XCTAssertEqual(row.hints(for: RequirementStatus(overall: .unknown)), [hint])
        XCTAssertEqual(row.hints(for: RequirementStatus(overall: .notDetermined)), [hint])
        XCTAssertEqual(row.hints(for: RequirementStatus(overall: .granted)), [])
        XCTAssertEqual(row.hints(for: nil), [], "nothing extra while the first check runs")
    }

    func testScreenRecordingWarnsAboutReopeningUntilGranted() {
        let row = PermissionRequirement(.screenRecording, reason: "r")
        XCTAssertEqual(row.hints(for: RequirementStatus(overall: .notDetermined)), ["macOS may ask you to reopen the app."])
        XCTAssertEqual(row.hints(for: RequirementStatus(overall: .granted)), [])
        XCTAssertEqual(PermissionRequirement(.camera, reason: "r").hints(for: RequirementStatus(overall: .denied)), [])
    }

    // MARK: Automation targets

    func testTargetLinesUseNamesInTheAppsOrderAndSkipUnreportedTargets() {
        let row = PermissionRequirement(
            .automation, reason: "r",
            automationTargets: [
                AutomationTarget(bundleID: "com.apple.Music", name: "Music"),
                AutomationTarget(bundleID: "com.apple.Safari", name: "Safari"),
                AutomationTarget(bundleID: "com.spotify.client", name: "Spotify"),
            ])
        // Safari isn't installed, so the status leaves it out.
        let status = RequirementStatus(
            overall: .unknown, targets: ["com.spotify.client": .unknown, "com.apple.Music": .granted])
        XCTAssertEqual(
            row.targetLines(for: status),
            [TargetLine(name: "Music", status: .granted), TargetLine(name: "Spotify", status: .unknown)])
        XCTAssertEqual(row.targetLines(for: nil), [])
    }

    // MARK: Drag-in icon

    func testHelperRowOffersItsIconUntilGranted() {
        let row = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: calculator))
        XCTAssertEqual(row.draggableAppURL(for: RequirementStatus(overall: .notDetermined)), calculator)
        XCTAssertEqual(row.draggableAppURL(for: RequirementStatus(overall: .unknown)), calculator)
        XCTAssertNil(row.draggableAppURL(for: RequirementStatus(overall: .granted)))
        XCTAssertNil(row.draggableAppURL(for: nil))
    }

    func testNoIconWithoutAHelperAppURL() {
        let local = PermissionRequirement(.fullDiskAccess, reason: "r")
        let noURL = PermissionRequirement(.fullDiskAccess, reason: "r", origin: .helper(appURL: nil))
        XCTAssertNil(local.draggableAppURL(for: RequirementStatus(overall: .denied)))
        XCTAssertNil(noURL.draggableAppURL(for: RequirementStatus(overall: .denied)))
    }

    /// The drag hint says "Click + below the list", so only lists that have a + get it.
    func testIconOnlyForSettingsListsThatTakeDraggedApps() {
        let takesApps: Set<MacPermission> = [.accessibility, .screenRecording, .fullDiskAccess, .inputMonitoring]
        for permission in MacPermission.allCases {
            XCTAssertEqual(permission.acceptsDraggedApps, takesApps.contains(permission), "\(permission)")
            let row = PermissionRequirement(permission, reason: "r", origin: .helper(appURL: calculator))
            let url = row.draggableAppURL(for: RequirementStatus(overall: .denied))
            XCTAssertEqual(url, takesApps.contains(permission) ? calculator : nil, "\(permission)")
        }
    }

    func testDragHintCopy() {
        XCTAssertEqual(
            PermissionRow.dragHint,
            "Click + below the list in System Settings, then drag the icon above into the window that opens.")
    }

    // MARK: Settings footer

    func testAppNameFromResponsiblePath() {
        XCTAssertEqual(
            PermissionsSettingsView.appName(forResponsiblePath: "/Applications/Example.app/Contents/MacOS/Example"),
            "Example")
        XCTAssertEqual(
            PermissionsSettingsView.appName(
                forResponsiblePath: "/Applications/Outer.app/Contents/Helpers/Inner Agent.app/Contents/MacOS/agent"),
            "Inner Agent")
        XCTAssertEqual(
            PermissionsSettingsView.appName(forResponsiblePath: "/Users/me/.local/bin/remote-agent"), "remote-agent")
    }

    func testDiagnosticsLines() {
        XCTAssertEqual(PermissionsSettingsView.diagnostics(responsiblePath: nil, lastRefreshed: nil, now: Date()), [])
        let now = Date()
        let lines = PermissionsSettingsView.diagnostics(
            responsiblePath: "/Applications/Example.app/Contents/MacOS/Example",
            lastRefreshed: now.addingTimeInterval(-120), now: now)
        XCTAssertEqual(lines.count, 2)
        XCTAssertEqual(lines.first, "macOS asks on behalf of: Example")
        XCTAssertTrue(lines.last?.hasPrefix("Checked ") == true, lines.last ?? "")
        XCTAssertNotEqual(lines.last, "Checked ")
    }

    // MARK: Window

    private final class Counter {
        var count = 0
    }

    private func center() -> PermissionCenter {
        PermissionCenter(
            requirements: [PermissionRequirement(.camera, reason: "r")], local: FakeSource(),
            asker: FakeAsker(), pollInterval: 60)
    }

    func testContinueOrSkipClosesTheWindowAndRunsOnCloseOnce() {
        let closes = Counter()
        let controller = PermissionsWindowController(appName: "Example", center: center()) { closes.count += 1 }
        controller.finish()
        XCTAssertEqual(closes.count, 1)
        controller.window?.close()
        XCTAssertEqual(closes.count, 1, "a second close must not run it again")
    }

    func testCloseButtonRunsOnCloseOnce() {
        let closes = Counter()
        let controller = PermissionsWindowController(appName: "Example", center: center()) { closes.count += 1 }
        controller.window?.performClose(nil)
        XCTAssertEqual(closes.count, 1)
    }

    func testWindowShape() throws {
        let controller = PermissionsWindowController(appName: "Example", center: center(), onClose: nil)
        let window = try XCTUnwrap(controller.window)
        XCTAssertTrue(window.styleMask.contains(.titled))
        XCTAssertTrue(window.styleMask.contains(.closable))
        XCTAssertFalse(window.styleMask.contains(.resizable))
        XCTAssertFalse(window.isReleasedWhenClosed)
        XCTAssertEqual(window.frame.width, 560, accuracy: 1)
        // The area below the title bar holds all of the content: nothing clipped.
        let content = try XCTUnwrap(window.contentViewController?.view)
        XCTAssertEqual(window.contentLayoutRect.height, content.fittingSize.height, accuracy: 1)
        window.close()
    }

    func testClosingTheWindowStopsLiveUpdates() async throws {
        let local = FakeSource(["camera": RequirementStatus(overall: .granted)])
        let center = PermissionCenter(
            requirements: [PermissionRequirement(.camera, reason: "r")], local: local,
            asker: FakeAsker(), pollInterval: 0.05)
        let controller = PermissionsWindowController(appName: "Example", center: center, onClose: nil)
        let window = try XCTUnwrap(controller.window)
        // On screen for SwiftUI, but invisible and click-through for a person.
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.orderFront(nil)

        let deadline = Date().addingTimeInterval(2)
        while local.calls.count < 2, Date() < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertGreaterThanOrEqual(local.calls.count, 2, "the open window keeps statuses live")

        window.close()
        try await Task.sleep(for: .milliseconds(150))
        let settled = local.calls.count
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(local.calls.count, settled, "closing the window stops the polling")

        // A real app gets "became key" when it shows the window again; this
        // test process can't become the active app, so send it by hand.
        window.orderFront(nil)
        NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: window)
        let reopened = Date().addingTimeInterval(2)
        while local.calls.count < settled + 2, Date() < reopened {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertGreaterThanOrEqual(local.calls.count, settled + 2, "showing it again resumes the polling")
        window.close()
    }

    func testPresentIfNeededDoesNothingOnceShown() throws {
        let suite = "ViewLogicTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let center = center()
        PermissionsOnboarding.markShown(center.requirements, defaults: defaults)
        PermissionsWindowController.presentIfNeeded(appName: "Example", center: center, defaults: defaults)
        XCTAssertFalse(PermissionsWindowController.isPresented)
    }
}
