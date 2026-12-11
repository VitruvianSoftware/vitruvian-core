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
import SwiftUI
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
        func action(_ status: PermissionStatus?, _ origin: StatusOrigin = .local) -> RowAction? {
            RowAction(status: status.map { RequirementStatus(overall: $0) }, origin: origin)
        }
        XCTAssertEqual(action(.notDetermined), .allow)
        XCTAssertEqual(action(.denied), .openSettings)
        XCTAssertEqual(action(.unknown), .openSettings)
        XCTAssertNil(action(.granted))
        XCTAssertNil(action(nil), "no button while the first check runs")
        // The button doesn't depend on the permission, so Accessibility and
        // Screen Recording still offer "Allow…" when their pill says "Not allowed".

        // This app can't ask on a helper's behalf; its rows only ever open Settings.
        let helper = StatusOrigin.helper(appURL: calculator)
        XCTAssertEqual(action(.notDetermined, helper), .openSettings)
        XCTAssertEqual(action(.denied, helper), .openSettings)
        XCTAssertEqual(action(.unknown, helper), .openSettings)
        XCTAssertNil(action(.granted, helper))
        XCTAssertNil(action(nil, helper))
        XCTAssertEqual(action(.notDetermined, .helper(appURL: nil)), .openSettings)
    }

    func testButtonTitles() {
        XCTAssertEqual(RowAction.allow.title, "Allow…")
        XCTAssertEqual(RowAction.openSettings.title, "Open Settings")
    }

    func testButtonAccessibilityLabelsNameThePermission() {
        XCTAssertEqual(RowAction.allow.accessibilityLabel(for: .camera), "Allow Camera")
        XCTAssertEqual(RowAction.openSettings.accessibilityLabel(for: .camera), "Open Settings for Camera")
        XCTAssertEqual(
            RowAction.openSettings.accessibilityLabel(for: .screenRecording), "Open Settings for Screen Recording")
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

    /// It's the helper macOS asks to reopen, not the app showing the row.
    func testScreenRecordingReopenHintNamesTheHelper() {
        let agent = URL(fileURLWithPath: "/Applications/Example Agent.app")
        let row = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: agent))
        XCTAssertEqual(
            row.hints(for: RequirementStatus(overall: .denied)), ["macOS may ask you to reopen Example Agent."])
        let unnamed = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: nil))
        XCTAssertEqual(
            unnamed.hints(for: RequirementStatus(overall: .denied)), ["macOS may ask you to reopen the app."])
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

    /// Makes presented windows invisible and click-through until the returned
    /// closure runs, so a test never takes focus from the person at the Mac.
    private func quietWindows() -> () -> Void {
        let saved = PermissionsWindowController.bringToFront
        PermissionsWindowController.bringToFront = { window in
            window.alphaValue = 0
            window.ignoresMouseEvents = true
            window.orderFront(nil)
        }
        return { PermissionsWindowController.bringToFront = saved }
    }

    /// Closes the presented window, if any, and waits for its controller to go.
    private func closePresented() async throws {
        PermissionsWindowController.current?.window?.close()
        try await waitUntil { PermissionsWindowController.current == nil }
        XCTAssertNil(PermissionsWindowController.current)
    }

    private func waitUntil(_ condition: () -> Bool, deadline: Duration = .seconds(2)) async throws {
        let end = ContinuousClock.now + deadline
        while !condition(), ContinuousClock.now < end {
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    /// The count once it has stopped changing for `quiet`; nil if it is still
    /// changing at the deadline.
    private func settledCount(
        _ count: () -> Int, quiet: Duration = .milliseconds(250), deadline: Duration = .seconds(3)
    ) async throws -> Int? {
        let end = ContinuousClock.now + deadline
        var last = count()
        var unchangedSince = ContinuousClock.now
        while ContinuousClock.now < end {
            try await Task.sleep(for: .milliseconds(25))
            let current = count()
            if current != last {
                last = current
                unchangedSince = ContinuousClock.now
            } else if ContinuousClock.now - unchangedSince >= quiet {
                return current
            }
        }
        return nil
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

        try await waitUntil { local.calls.count >= 2 }
        XCTAssertGreaterThanOrEqual(local.calls.count, 2, "the open window keeps statuses live")

        window.close()
        let settled = try await settledCount { local.calls.count }
        XCTAssertNotNil(settled, "closing the window stops the polling")

        // A real app gets "became key" when it shows the window again; this
        // test process can't become the active app, so send it by hand.
        let before = local.calls.count
        window.orderFront(nil)
        NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: window)
        try await waitUntil { local.calls.count >= before + 2 }
        XCTAssertGreaterThanOrEqual(local.calls.count, before + 2, "showing it again resumes the polling")
        window.close()
    }

    /// An AppKit host can take the rows out of their window without SwiftUI
    /// sending onDisappear; polling must stop then too.
    func testTakingTheListOutOfItsWindowStopsLiveUpdates() async throws {
        let local = FakeSource(["camera": RequirementStatus(overall: .granted)])
        let center = PermissionCenter(
            requirements: [PermissionRequirement(.camera, reason: "r")], local: local,
            asker: FakeAsker(), pollInterval: 0.05)
        let container = NSView(frame: NSRect(x: 0, y: 0, width: 560, height: 200))
        let hosting = NSHostingView(rootView: PermissionsList(center: center))
        hosting.frame = container.bounds
        container.addSubview(hosting)
        let window = NSWindow(
            contentRect: container.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = container
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.orderFront(nil)

        try await waitUntil { local.calls.count >= 2 }
        XCTAssertGreaterThanOrEqual(local.calls.count, 2, "the list in a window keeps statuses live")

        hosting.removeFromSuperview()
        let settled = try await settledCount { local.calls.count }
        XCTAssertNotNil(settled, "a list taken out of its window stops polling")
        window.close()
    }

    /// The reader behind that: out of a window means stop, whether or not
    /// SwiftUI says the list disappeared.
    func testWindowReaderSaysStopWhenTakenOutOfItsWindow() throws {
        final class Reports { var values: [Bool] = [] }
        let reports = Reports()
        let reader = WindowCloseReader.ReaderView()
        reader.onChange = { reports.values.append($0) }
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 100, height: 100), styleMask: [.borderless],
            backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        let content = try XCTUnwrap(window.contentView)

        content.addSubview(reader)
        XCTAssertEqual(reports.values.last, false, "in a window: keep polling")
        reader.removeFromSuperview()
        XCTAssertEqual(reports.values.last, true, "out of a window: stop")
    }

    func testPresentIfNeededShowsTheStepAndFinishMarksItShown() async throws {
        let restore = quietWindows()
        defer { restore() }
        let suite = "ViewLogicTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let center = center()

        PermissionsWindowController.presentIfNeeded(appName: "Example", center: center, defaults: defaults)
        let controller = try XCTUnwrap(PermissionsWindowController.current)
        XCTAssertEqual(controller.window?.isVisible, true)
        XCTAssertTrue(
            PermissionsOnboarding.shouldShow(center.requirements, defaults: defaults),
            "marked shown only once the window closes")

        controller.finish()
        XCTAssertFalse(PermissionsOnboarding.shouldShow(center.requirements, defaults: defaults))
        try await closePresented()
    }

    /// Hide Others (or the app hiding itself) takes the window off screen
    /// without closing it. Presenting again must bring back the same window,
    /// with its pending "mark shown" intact.
    func testPresentingAgainWhileHiddenReusesTheWindowAndKeepsTheCallback() async throws {
        let restore = quietWindows()
        defer { restore() }
        let closes = Counter()
        let center = center()
        PermissionsWindowController.show(appName: "Example", center: center) { closes.count += 1 }
        let first = try XCTUnwrap(PermissionsWindowController.current)
        let window = try XCTUnwrap(first.window)

        window.orderOut(nil)
        PermissionsWindowController.present(appName: "Example", center: center)
        XCTAssertTrue(PermissionsWindowController.current === first, "the same controller")
        XCTAssertTrue(first.window === window, "the same window")
        XCTAssertTrue(window.isVisible)

        first.finish()
        XCTAssertEqual(closes.count, 1)
        window.close()
        XCTAssertEqual(closes.count, 1, "a second close must not run it again")
        try await closePresented()
    }

    func testPresentIfNeededDoesNothingOnceShown() throws {
        let suite = "ViewLogicTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let center = center()
        PermissionsOnboarding.markShown(center.requirements, defaults: defaults)
        PermissionsWindowController.presentIfNeeded(appName: "Example", center: center, defaults: defaults)
        XCTAssertNil(PermissionsWindowController.current)
    }
}
