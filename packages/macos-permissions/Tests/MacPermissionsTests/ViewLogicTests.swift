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
import MacTestSupport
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

        // This app can't ask on a helper's behalf; its rows only ever open Settings.
        let helper = StatusOrigin.helper(appURL: calculator)
        XCTAssertEqual(action(.notDetermined, helper), .openSettings)
        XCTAssertEqual(action(.denied, helper), .openSettings)
        XCTAssertEqual(action(.unknown, helper), .openSettings)
        XCTAssertNil(action(.granted, helper))
        XCTAssertNil(action(nil, helper))
        XCTAssertEqual(action(.notDetermined, .helper(appURL: nil)), .openSettings)
    }

    /// A helper's row that can ask offers "Allow…" only while the permission has
    /// not been asked: macOS never asks again after a No.
    func testHelperRowThatCanAskOffersAllowOnlyWhenNotDetermined() {
        func action(_ status: PermissionStatus?, canAsk: Bool, _ origin: StatusOrigin) -> RowAction? {
            RowAction(status: status.map { RequirementStatus(overall: $0) }, origin: origin, helperCanAsk: canAsk)
        }
        let helper = StatusOrigin.helper(appURL: calculator)
        XCTAssertEqual(action(.notDetermined, canAsk: true, helper), .allow)
        XCTAssertEqual(action(.denied, canAsk: true, helper), .openSettings)
        XCTAssertEqual(action(.unknown, canAsk: true, helper), .openSettings)
        XCTAssertNil(action(.granted, canAsk: true, helper))
        XCTAssertNil(action(nil, canAsk: true, helper))
        XCTAssertEqual(action(.notDetermined, canAsk: false, helper), .openSettings, "without the flag: unchanged")
        XCTAssertEqual(action(.notDetermined, canAsk: true, .local), .allow, "the flag means nothing for a local row")

        // Through the requirement, for a permission with a special rule locally.
        for permission in [MacPermission.desktopFolder, .automation, .accessibility] {
            let row = PermissionRequirement(permission, reason: "r", origin: helper, helperCanAsk: true)
            XCTAssertEqual(
                RowAction(requirement: row, status: RequirementStatus(overall: .notDetermined)), .allow,
                "\(permission)")
            XCTAssertEqual(
                RowAction(requirement: row, status: RequirementStatus(overall: .denied)), .openSettings,
                "\(permission)")
        }
    }

    /// Ask buttons wait while any row asks, whoever's row it is: asks go one at a
    /// time. Open Settings never waits.
    func testEveryAllowButtonIsOffWhileAnyRowAsks() {
        func off(_ action: RowAction, asking: Bool = false, anyAsking: Bool) -> Bool {
            PermissionRow.isDisabled(action: action, isAsking: asking, isAnyAsking: anyAsking)
        }
        XCTAssertTrue(off(.allow, anyAsking: true))
        XCTAssertFalse(off(.allow, anyAsking: false))
        XCTAssertTrue(off(.allow, asking: true, anyAsking: true), "its own ask")
        XCTAssertFalse(off(.openSettings, anyAsking: true), "Settings is never an ask")
        XCTAssertTrue(off(.openSettings, asking: true, anyAsking: true), "its own row's spinner still disables it")
    }

    /// The row's button follows the status rule above for every permission
    /// except Automation and a local Full Disk Access row (tested below). So
    /// Accessibility and Screen Recording still offer "Allow…" when their pill
    /// says "Not allowed".
    func testRowButtonFollowsTheStatusRule() {
        let special: Set<MacPermission> = [.automation, .fullDiskAccess]
        let statuses: [PermissionStatus?] = [.granted, .denied, .notDetermined, .unknown, nil]
        for permission in MacPermission.allCases where !special.contains(permission) {
            for origin in [StatusOrigin.local, .helper(appURL: calculator)] {
                let row = PermissionRequirement(permission, reason: "r", origin: origin)
                for overall in statuses {
                    let status = overall.map { RequirementStatus(overall: $0) }
                    XCTAssertEqual(
                        RowAction(requirement: row, status: status), RowAction(status: status, origin: origin),
                        "\(permission), \(origin), \(String(describing: overall))")
                }
            }
        }
    }

    /// A target that isn't running can't be read, so a fresh install reads
    /// "Can't check". The Automation pane lists no app that never asked, so
    /// Settings would be a dead end: "Allow…" launches each target hidden and asks.
    func testAutomationRowButton() {
        let music = AutomationTarget(bundleID: "com.apple.Music", name: "Music")
        let spotify = AutomationTarget(bundleID: "com.spotify.client", name: "Spotify")
        let row = PermissionRequirement(.automation, reason: "r", automationTargets: [music, spotify])
        func action(
            _ targets: [String: PermissionStatus], _ overall: PermissionStatus, note: String? = nil
        ) -> RowAction? {
            RowAction(requirement: row, status: RequirementStatus(overall: overall, targets: targets, note: note))
        }
        XCTAssertEqual(
            action([music.bundleID: .unknown, spotify.bundleID: .unknown], .unknown), .allow,
            "neither app is running: Allow… asks")
        XCTAssertEqual(action([music.bundleID: .granted, spotify.bundleID: .unknown], .unknown), .allow)
        XCTAssertEqual(action([music.bundleID: .notDetermined, spotify.bundleID: .granted], .notDetermined), .allow)
        XCTAssertEqual(action([spotify.bundleID: .unknown], .unknown), .allow, "Music isn't installed")
        XCTAssertEqual(
            action([music.bundleID: .denied, spotify.bundleID: .unknown], .denied), .openSettings,
            "one switched off: macOS won't ask again, so only Settings can change it")
        XCTAssertEqual(action([music.bundleID: .denied, spotify.bundleID: .granted], .denied), .openSettings)
        XCTAssertNil(
            action([:], .unknown, note: "None of these apps are installed"), "nothing installed: nothing to do")
        XCTAssertNil(action([music.bundleID: .granted, spotify.bundleID: .granted], .granted))
        XCTAssertNil(RowAction(requirement: row, status: nil), "no button while the first check runs")

        // A helper's Automation row still only opens Settings.
        let helperRow = PermissionRequirement(
            .automation, reason: "r", automationTargets: [music], origin: .helper(appURL: nil))
        let helperStatus = RequirementStatus(overall: .unknown, targets: [music.bundleID: .unknown])
        XCTAssertEqual(RowAction(requirement: helperRow, status: helperStatus), .openSettings)
    }

    /// macOS never asks for Full Disk Access: the person adds the app with the
    /// + button. So a local row offers this app's icon to drag in, and its
    /// button says what it does: "Open Settings".
    func testLocalFullDiskAccessOffersThisAppsIconAndOpensSettings() {
        let app = URL(fileURLWithPath: "/Applications/Example.app")
        let row = PermissionRequirement(.fullDiskAccess, reason: "r")
        for overall in [PermissionStatus.notDetermined, .denied, .unknown] {
            let status = RequirementStatus(overall: overall)
            XCTAssertEqual(row.draggableAppURL(for: status, localAppURL: app), app, "\(overall)")
            XCTAssertEqual(RowAction(requirement: row, status: status), .openSettings, "\(overall)")
        }
        XCTAssertNil(row.draggableAppURL(for: RequirementStatus(overall: .granted), localAppURL: app))
        XCTAssertNil(row.draggableAppURL(for: nil, localAppURL: app))
        XCTAssertNil(RowAction(requirement: row, status: RequirementStatus(overall: .granted)))
        XCTAssertNil(RowAction(requirement: row, status: nil))
        // By default the icon is this app's own.
        XCTAssertEqual(row.draggableAppURL(for: RequirementStatus(overall: .denied)), Bundle.main.bundleURL)
        // Other local rows don't get one: their ask adds the app to the list itself.
        for permission in MacPermission.allCases where permission != .fullDiskAccess {
            let other = PermissionRequirement(permission, reason: "r")
            XCTAssertNil(
                other.draggableAppURL(for: RequirementStatus(overall: .denied), localAppURL: app), "\(permission)")
        }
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
        let noURL = PermissionRequirement(.fullDiskAccess, reason: "r", origin: .helper(appURL: nil))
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

    /// For a helper's rows macOS asks on behalf of the helper, so the footer
    /// names it too.
    func testDiagnosticsNameTheHelperForHelperRows() {
        let now = Date()
        let app = "/Applications/Example.app/Contents/MacOS/Example"
        let agent = "/Applications/Example.app/Contents/Helpers/Example Agent.app/Contents/MacOS/agent"
        func lines(helperPath: String?, titles: [String], hasLocalRows: Bool) -> [String] {
            PermissionsSettingsView.diagnostics(
                responsiblePath: app, helperResponsiblePath: helperPath, helperRowTitles: titles,
                hasLocalRows: hasLocalRows, lastRefreshed: nil, now: now)
        }
        XCTAssertEqual(
            lines(helperPath: agent, titles: ["Screen Recording"], hasLocalRows: false),
            ["macOS asks on behalf of: Example Agent"], "only helper rows: the app itself isn't asked about")
        XCTAssertEqual(
            lines(helperPath: agent, titles: ["Screen Recording", "Accessibility"], hasLocalRows: true),
            [
                "macOS asks on behalf of: Example",
                "For Screen Recording and Accessibility, macOS asks on behalf of: Example Agent",
            ])
        XCTAssertEqual(
            lines(helperPath: nil, titles: ["Screen Recording"], hasLocalRows: true),
            ["macOS asks on behalf of: Example"], "a helper that hasn't said gets no line")
        XCTAssertEqual(lines(helperPath: agent, titles: [], hasLocalRows: true), ["macOS asks on behalf of: Example"])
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

    func testContinueOrSkipClosesTheWindowAndRunsOnCloseOnce() {
        let closes = Counter()
        let controller = PermissionsWindowController(appName: "Example", center: center()) { closes.count += 1 }
        controller.finish()
        XCTAssertEqual(closes.count, 1)
        controller.window?.close()
        XCTAssertEqual(closes.count, 1, "a second close must not run it again")
    }

    /// Counts the termination holds a panel takes and lets go. Locked: the
    /// hold's calls aren't tied to the main actor (the deinit may end it).
    private final class HoldCounter: @unchecked Sendable {
        private let lock = NSLock()
        private var _begins = 0
        private var _ends = 0
        var begins: Int { lock.withLock { _begins } }
        var ends: Int { lock.withLock { _ends } }
        func begin() { lock.withLock { _begins += 1 } }
        func end() { lock.withLock { _ends += 1 } }
    }

    /// Swaps in a counting termination hold until the returned closure runs.
    private func countHolds() -> (HoldCounter, () -> Void) {
        let counter = HoldCounter()
        let saved = PermissionsWindowController.terminationHold
        PermissionsWindowController.terminationHold = TerminationHold(
            begin: { counter.begin() }, end: { counter.end() })
        return (counter, { PermissionsWindowController.terminationHold = saved })
    }

    /// The panel can hide itself, so while it exists it keeps the app from
    /// being terminated automatically, and lets go exactly once when it closes.
    func testAPanelHoldsOffTerminationUntilItClosesAndLetsGoOnce() {
        let (holds, restore) = countHolds()
        defer { restore() }
        let controller = PermissionsWindowController(appName: "Example", center: center(), onClose: nil)
        XCTAssertEqual(holds.begins, 1, "held while the panel exists")
        XCTAssertEqual(holds.ends, 0)
        controller.finish()
        XCTAssertEqual(holds.ends, 1, "let go when it closes")
        controller.window?.close()
        controller.windowWillClose(Notification(name: NSWindow.willCloseNotification))
        XCTAssertEqual(holds.begins, 1)
        XCTAssertEqual(holds.ends, 1, "never let go twice")
    }

    /// A controller freed with its window never closed still lets go of its
    /// hold, once, so the host isn't kept from terminating for good.
    func testAControllerFreedWithoutClosingLetsGoOfItsHold() async throws {
        let (holds, restore) = countHolds()
        defer { restore() }
        weak var freed: PermissionsWindowController?
        autoreleasepool {
            let controller = PermissionsWindowController(appName: "Example", center: center(), onClose: nil)
            freed = controller
            XCTAssertEqual(holds.begins, 1)
        }
        try await waitUntil { freed == nil && holds.ends == 1 }
        XCTAssertNil(freed, "the controller went")
        XCTAssertEqual(holds.begins, 1)
        XCTAssertEqual(holds.ends, 1, "its hold went with it")
    }

    /// Closed first, then freed: the hold ends once, not twice.
    func testAClosedControllerFreedLaterDoesNotLetGoTwice() async throws {
        let (holds, restore) = countHolds()
        defer { restore() }
        weak var freed: PermissionsWindowController?
        autoreleasepool {
            let controller = PermissionsWindowController(appName: "Example", center: center(), onClose: nil)
            freed = controller
            controller.finish()
            XCTAssertEqual(holds.ends, 1)
        }
        try await waitUntil { freed == nil }
        XCTAssertNil(freed)
        XCTAssertEqual(holds.ends, 1)
    }

    /// Presenting an open panel again reuses it, so it takes no second hold;
    /// the next panel takes its own.
    func testPresentingAgainTakesNoSecondHold() async throws {
        let (holds, restore) = countHolds()
        defer { restore() }
        let restoreWindows = quietWindows()
        defer { restoreWindows() }
        let center = center()
        PermissionsWindowController.present(appName: "Example", center: center)
        PermissionsWindowController.present(appName: "Example", center: center)
        XCTAssertEqual(holds.begins, 1)
        try await closePresented()
        XCTAssertEqual(holds.ends, 1)
        PermissionsWindowController.present(appName: "Example", center: center)
        XCTAssertEqual(holds.begins, 2)
        try await closePresented()
        XCTAssertEqual(holds.ends, 2, "balanced")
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
        // The panel holds all of the content: nothing clipped. Its content runs
        // up under the hidden title bar (a full-size content view), so the
        // whole frame is the content's.
        let content = try XCTUnwrap(window.contentViewController?.view)
        XCTAssertEqual(window.frame.height, content.fittingSize.height, accuracy: 1)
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
        let defaults = try XCTUnwrap(ScratchDefaults.suite(named: suite))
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
        let presented = PermissionsWindowController.present(appName: "Example", center: center)
        XCTAssertTrue(presented === window, "present hands back the window, so an app can watch it close")
        XCTAssertTrue(PermissionsWindowController.current === first, "the same controller")
        XCTAssertTrue(first.window === window, "the same window")
        XCTAssertTrue(window.isVisible)

        first.finish()
        XCTAssertEqual(closes.count, 1)
        window.close()
        XCTAssertEqual(closes.count, 1, "a second close must not run it again")
        try await closePresented()
    }

    /// Presenting the same center again changes nothing but bringing it
    /// forward: the same controller and window, the first `onClose` kept (a
    /// later one is dropped), and one that arrives when none is set taken.
    func testPresentingTheSameCenterAgainKeepsTheControllerAndItsCallback() async throws {
        let restore = quietWindows()
        defer { restore() }
        let (holds, restoreHolds) = countHolds()
        defer { restoreHolds() }
        let first = Counter()
        let later = Counter()
        let center = center()
        let window = PermissionsWindowController.show(appName: "Example", center: center) { first.count += 1 }
        let controller = try XCTUnwrap(PermissionsWindowController.current)

        let again = PermissionsWindowController.show(appName: "Example", center: center) { later.count += 1 }
        XCTAssertTrue(again === window, "the same window")
        XCTAssertTrue(PermissionsWindowController.current === controller, "the same controller")
        XCTAssertTrue(center.askPresenter === controller.promptGuide)
        XCTAssertEqual(holds.begins, 1)
        controller.finish()
        XCTAssertEqual(first.count, 1, "the first callback runs")
        XCTAssertEqual(later.count, 0, "the later one was dropped")
        try await closePresented()
        XCTAssertEqual(holds.ends, 1)

        // Open with no callback: the next present's callback is taken.
        PermissionsWindowController.present(appName: "Example", center: center)
        let reopened = try XCTUnwrap(PermissionsWindowController.current)
        PermissionsWindowController.show(appName: "Example", center: center) { later.count += 1 }
        XCTAssertTrue(PermissionsWindowController.current === reopened)
        reopened.finish()
        XCTAssertEqual(later.count, 1)
        try await closePresented()
        XCTAssertEqual(holds.begins, 2)
        XCTAssertEqual(holds.ends, 2, "balanced")
    }

    /// An app can replace its center while the window is open (Vitruvian
    /// Remote's menu app does when its helper's path changes). Presenting the
    /// new one shows its rows in the same window, kept live, and lets go of
    /// the old one as a closed window would: its asks aren't guided here any
    /// more, the pane its row opened is forgotten, and its rows stop polling.
    func testPresentingAnotherCenterShowsItsRowsInTheSameWindow() async throws {
        let restore = quietWindows()
        defer { restore() }
        let localA = FakeSource(["camera": RequirementStatus(overall: .granted)])
        let a = PermissionCenter(
            requirements: [PermissionRequirement(.camera, reason: "r")], local: localA, asker: FakeAsker(),
            pollInterval: 0.05)
        let localB = FakeSource(["microphone": RequirementStatus(overall: .granted)])
        let b = PermissionCenter(
            requirements: [PermissionRequirement(.microphone, reason: "r")], local: localB, asker: FakeAsker(),
            pollInterval: 0.05)
        // A row of A's opened its pane. Before the window exists, so the live
        // sidecar never looks for System Settings.
        a.openSettings("camera")
        XCTAssertEqual(a.lastOpenedPane, "camera")

        let window = try XCTUnwrap(PermissionsWindowController.show(appName: "Example", center: a, onClose: nil))
        let controller = try XCTUnwrap(PermissionsWindowController.current)
        XCTAssertTrue(a.askPresenter === controller.promptGuide)
        try await waitUntil { localA.calls.count >= 2 }
        XCTAssertGreaterThanOrEqual(localA.calls.count, 2, "A's rows are live")
        XCTAssertTrue(localB.calls.isEmpty)

        let presented = PermissionsWindowController.present(appName: "Example", center: b)
        XCTAssertTrue(presented === window, "the same window")
        XCTAssertTrue(PermissionsWindowController.current === controller, "the same controller")
        XCTAssertTrue(b.askPresenter === controller.promptGuide, "B's asks are guided by this panel")
        XCTAssertNil(a.askPresenter, "A's are not")
        XCTAssertNil(a.lastOpenedPane, "A's pane belonged to this panel")

        try await waitUntil { localB.calls.count >= 2 }
        XCTAssertGreaterThanOrEqual(localB.calls.count, 2, "the window shows B's rows, kept live")
        let settledA = try await settledCount { localA.calls.count }
        XCTAssertNotNil(settledA, "A's rows are no longer polled")

        // Closing now tears down B's side.
        try await closePresented()
        XCTAssertNil(b.askPresenter)
        let settledB = try await settledCount { localB.calls.count }
        XCTAssertNotNil(settledB, "closing stops B's polling")
    }

    /// A swap keeps everything the host relies on: one termination hold
    /// throughout (no gap, no second one), the window and where it is, and
    /// the `onClose` it had, which runs only when the window really closes.
    func testSwappingTheCenterKeepsTheHoldTheWindowAndTheCallback() async throws {
        let restore = quietWindows()
        defer { restore() }
        let (holds, restoreHolds) = countHolds()
        defer { restoreHolds() }
        let closes = Counter()
        let a = center()
        let b = center()
        let window = try XCTUnwrap(
            PermissionsWindowController.show(appName: "Example", center: a) { closes.count += 1 })
        let controller = try XCTUnwrap(PermissionsWindowController.current)
        let frame = window.frame

        PermissionsWindowController.present(appName: "Example", center: b)
        XCTAssertTrue(b.askPresenter === controller.promptGuide, "swapped to B")
        XCTAssertEqual(holds.begins, 1, "no second hold")
        XCTAssertEqual(holds.ends, 0, "the hold is kept through the swap")
        XCTAssertEqual(closes.count, 0, "a swap never runs onClose")
        XCTAssertTrue(window.isVisible)
        XCTAssertEqual(window.frame, frame, "the window stays where it is")

        // And back again.
        PermissionsWindowController.present(appName: "Example", center: a)
        XCTAssertTrue(a.askPresenter === controller.promptGuide, "swapped back to A")
        XCTAssertNil(b.askPresenter)
        XCTAssertEqual(holds.begins, 1)
        XCTAssertEqual(holds.ends, 0)
        XCTAssertEqual(closes.count, 0)

        controller.finish()
        XCTAssertEqual(closes.count, 1, "the callback runs once, when the window closes")
        try await closePresented()
        XCTAssertEqual(holds.begins, 1)
        XCTAssertEqual(holds.ends, 1, "balanced")
    }

    func testPresentIfNeededDoesNothingOnceShown() throws {
        let suite = "ViewLogicTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(ScratchDefaults.suite(named: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let center = center()
        PermissionsOnboarding.markShown(center.requirements, defaults: defaults)
        PermissionsWindowController.presentIfNeeded(appName: "Example", center: center, defaults: defaults)
        XCTAssertNil(PermissionsWindowController.current)
    }
}
