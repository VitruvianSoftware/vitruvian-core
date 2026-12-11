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
import Combine
@testable import MacPermissions
import XCTest

/// The permissions window is a floating panel, and a row opening System
/// Settings makes it join System Settings.
@MainActor
final class PanelDockingTests: XCTestCase {
    /// A sidecar that never reads the real window list or runs timers.
    private func quietSidecar() -> SidecarEnvironment {
        var environment = SidecarEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [] }
        environment.schedulesPolls = false
        return environment
    }

    private func center(
        _ requirements: [PermissionRequirement], asker: FakeAsker, helper: (any PermissionStatusSource)? = nil
    ) -> PermissionCenter {
        PermissionCenter(
            requirements: requirements, local: FakeSource(), helper: helper, asker: asker, pollInterval: 60)
    }

    /// Records every permission `settingsPaneOpened` sends.
    private final class Opened {
        var permissions: [MacPermission] = []
        var subscription: AnyCancellable?
    }

    private func record(_ center: PermissionCenter) -> Opened {
        let opened = Opened()
        opened.subscription = center.settingsPaneOpened.sink { opened.permissions.append($0) }
        return opened
    }

    // MARK: The panel

    func testThePanelFloatsWithoutTakingFocus() throws {
        let controller = PermissionsWindowController(
            appName: "Example", center: center([PermissionRequirement(.camera, reason: "r")], asker: FakeAsker()),
            sidecar: quietSidecar(), onClose: nil)
        let panel = try XCTUnwrap(controller.window as? NSPanel)
        XCTAssertTrue(panel is PermissionsPanel)
        for style: NSWindow.StyleMask in [.titled, .closable, .nonactivatingPanel, .fullSizeContentView] {
            XCTAssertTrue(panel.styleMask.contains(style), "\(style)")
        }
        XCTAssertFalse(panel.styleMask.contains(.resizable))
        XCTAssertEqual(panel.titleVisibility, .hidden)
        XCTAssertTrue(panel.titlebarAppearsTransparent)
        for button: NSWindow.ButtonType in [.closeButton, .miniaturizeButton, .zoomButton] {
            XCTAssertEqual(panel.standardWindowButton(button)?.isHidden ?? true, true, "\(button)")
        }
        XCTAssertTrue(panel.isFloatingPanel)
        XCTAssertEqual(panel.level, .floating)
        XCTAssertFalse(panel.hidesOnDeactivate)
        XCTAssertTrue(panel.becomesKeyOnlyIfNeeded)
        XCTAssertTrue(panel.isMovableByWindowBackground)
        XCTAssertTrue(panel.collectionBehavior.contains(.canJoinAllSpaces))
        XCTAssertTrue(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        XCTAssertFalse(panel.isOpaque)
        XCTAssertEqual(panel.backgroundColor, .clear)
        XCTAssertFalse(panel.isReleasedWhenClosed)
        // Sized to its content: the content view fills the whole panel.
        let content = try XCTUnwrap(panel.contentViewController?.view)
        XCTAssertEqual(panel.frame.width, 560, accuracy: 1)
        XCTAssertEqual(panel.frame.height, content.fittingSize.height, accuracy: 1)
        panel.close()
    }

    // MARK: Joining

    func testOpenSettingsMakesThePanelJoinSystemSettings() throws {
        let center = center([PermissionRequirement(.screenRecording, reason: "r")], asker: FakeAsker())
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: quietSidecar(), onClose: nil)
        XCTAssertFalse(controller.sidecar.isFollowing)
        center.openSettings(MacPermission.screenRecording.rawValue)
        XCTAssertTrue(controller.sidecar.isFollowing)
        XCTAssertEqual(controller.sidecar.target, .settings)

        controller.window?.close()
        XCTAssertFalse(controller.sidecar.isFollowing, "closing the panel tears it down")
        center.openSettings(MacPermission.screenRecording.rawValue)
        XCTAssertFalse(controller.sidecar.isFollowing, "a closed panel no longer joins")
    }

    func testOpenSettingsSaysWhichPaneOpened() {
        let asker = FakeAsker()
        let center = center([PermissionRequirement(.fullDiskAccess, reason: "r")], asker: asker)
        let opened = record(center)
        center.openSettings(MacPermission.fullDiskAccess.rawValue)
        center.openSettings("nothing")
        XCTAssertEqual(asker.opened, [.fullDiskAccess])
        XCTAssertEqual(opened.permissions, [.fullDiskAccess])
    }

    func testHelperRowThatCannotAskSaysThePaneOpened() async {
        let row = PermissionRequirement(.accessibility, reason: "r", origin: .helper(appURL: nil))
        let center = center([row], asker: FakeAsker())
        let opened = record(center)
        await center.request(row.id)
        XCTAssertEqual(opened.permissions, [.accessibility])
    }

    func testHelperAskSaysThePaneOpenedOnlyWhenItEndsInSettings() async {
        let row = PermissionRequirement(
            .desktopFolder, reason: "r", origin: .helper(appURL: nil), helperCanAsk: true)
        let helper = FakeSource([row.id: RequirementStatus(overall: .notDetermined)])

        let taken = FakeAsker()
        taken.answerHelper(true)
        let asked = center([row], asker: taken, helper: helper)
        await asked.refresh()
        let none = record(asked)
        await asked.request(row.id)
        XCTAssertEqual(taken.askedHelper, [row.id])
        XCTAssertEqual(none.permissions, [], "the helper showed its dialog: no pane")

        let refused = FakeAsker()
        refused.answerHelper(false)
        let fallback = center([row], asker: refused, helper: helper)
        await fallback.refresh()
        let opened = record(fallback)
        await fallback.request(row.id)
        XCTAssertEqual(refused.opened, [.desktopFolder])
        XCTAssertEqual(opened.permissions, [.desktopFolder])
    }

    func testLocalAskSaysThePaneOpenedOnlyForPermissionsAskedInSettings() async {
        let camera = PermissionRequirement(.camera, reason: "r")
        let screen = PermissionRequirement(.screenRecording, reason: "r")
        let asker = FakeAsker()
        let center = center([camera, screen], asker: asker)
        let opened = record(center)
        await center.request(camera.id)
        XCTAssertEqual(opened.permissions, [], "a macOS dialog, not a pane")
        await center.request(screen.id)
        XCTAssertEqual(asker.asked, [camera.id, screen.id])
        XCTAssertEqual(opened.permissions, [.screenRecording])
        XCTAssertEqual(PermissionCenter.askEndsInSettings, [.accessibility, .screenRecording, .fullDiskAccess])
    }

    /// Of every permission's ask, exactly the three that open a pane say so.
    func testOnlyAsksThatOpenAPaneSayAPaneOpened() async {
        let rows = MacPermission.allCases.map { PermissionRequirement($0, reason: "r") }
        let center = center(rows, asker: FakeAsker())
        let opened = record(center)
        for row in rows { await center.request(row.id) }
        XCTAssertEqual(Set(opened.permissions), [.accessibility, .screenRecording, .fullDiskAccess])
        XCTAssertEqual(opened.permissions.count, 3, "once each")
    }
}
