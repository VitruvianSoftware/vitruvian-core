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
@testable import MacPermissions
import SwiftUI
import XCTest

/// The panel is as tall as its content, up to what its screen has room for;
/// only past that does the list scroll. The live check on macOS 27.2.1 saw a
/// 560 × 724 panel cut off the last row, because the list stopped at 520 points.
@MainActor
final class PanelSizingTests: XCTestCase {
    private let laptop = ScreenGeometry(
        frame: CGRect(x: 0, y: 0, width: 1512, height: 982), visibleFrame: CGRect(x: 0, y: 0, width: 1512, height: 949))
    private let small = ScreenGeometry(
        frame: CGRect(x: 0, y: 0, width: 1024, height: 640), visibleFrame: CGRect(x: 0, y: 0, width: 1024, height: 600))

    func testTheHeightFitsTheContentUpToTheScreenLessTheMargin() {
        XCTAssertEqual(PanelSizing.screenMargin, 40)
        let panel = CGRect(x: 100, y: 100, width: 560, height: 400)
        XCTAssertEqual(PanelSizing.maximumHeight(for: panel, in: [laptop]), 909)
        XCTAssertEqual(PanelSizing.height(fitting: 724, maximum: 909), 724, "fits: as tall as the content")
        XCTAssertEqual(PanelSizing.height(fitting: 980, maximum: 909), 909, "too tall: stops at the screen")
        XCTAssertEqual(PanelSizing.height(fitting: 980, maximum: nil), 980, "no screen: no limit")
        XCTAssertNil(PanelSizing.maximumHeight(for: panel, in: []))
        // A screen shorter than the margin leaves no room, not a negative height.
        let tiny = ScreenGeometry(
            frame: CGRect(x: 0, y: 0, width: 100, height: 30), visibleFrame: CGRect(x: 0, y: 0, width: 100, height: 30))
        XCTAssertEqual(PanelSizing.maximumHeight(for: panel, in: [tiny]), 0)
    }

    /// With two screens, the limit is the one that holds most of the panel's.
    func testTheLimitIsThePanelsOwnScreens() {
        let right = ScreenGeometry(
            frame: CGRect(x: 1512, y: 0, width: 1024, height: 640),
            visibleFrame: CGRect(x: 1512, y: 0, width: 1024, height: 600))
        XCTAssertEqual(
            PanelSizing.maximumHeight(for: CGRect(x: 1700, y: 50, width: 560, height: 400), in: [laptop, right]), 560)
        XCTAssertEqual(
            PanelSizing.maximumHeight(for: CGRect(x: 200, y: 50, width: 560, height: 400), in: [laptop, right]), 909)
        // Off every screen (not placed yet): the first screen.
        XCTAssertEqual(
            PanelSizing.maximumHeight(for: CGRect(x: -5000, y: 0, width: 560, height: 400), in: [right, laptop]), 560)
    }

    /// A frame taller than the limit loses height at the bottom: its top stays.
    func testAFrameTooTallKeepsItsTop() {
        let frame = CGRect(x: 100, y: -200, width: 560, height: 1000)
        XCTAssertEqual(PanelSizing.fitted(frame, maximum: 600), CGRect(x: 100, y: 200, width: 560, height: 600))
        XCTAssertEqual(PanelSizing.fitted(frame, maximum: 1200), frame)
        XCTAssertEqual(PanelSizing.fitted(frame, maximum: nil), frame)
    }

    /// However the panel is resized (the content asking, `setContentSize`, the
    /// sidecar's moves), it stays within the limit.
    func testThePanelKeepsEveryFrameWithinTheLimit() {
        let panel = PermissionsPanel(width: 560)
        var asked: [CGRect] = []
        panel.maximumHeight = { frame in
            asked.append(frame)
            return 600
        }
        panel.setFrame(CGRect(x: 0, y: 0, width: 560, height: 900), display: false)
        XCTAssertEqual(panel.frame, CGRect(x: 0, y: 300, width: 560, height: 600))
        XCTAssertEqual(asked.last, CGRect(x: 0, y: 0, width: 560, height: 900), "the limit is for where it is going")
        panel.setContentSize(NSSize(width: 560, height: 1200))
        XCTAssertEqual(panel.frame.height, 600)
        panel.setFrame(CGRect(x: 10, y: 10, width: 560, height: 420), display: false, animate: false)
        XCTAssertEqual(panel.frame, CGRect(x: 10, y: 10, width: 560, height: 420), "fits: left alone")
    }

    // MARK: The real panel

    private func environment(_ screen: ScreenGeometry) -> SidecarEnvironment {
        var environment = SidecarEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [] }
        environment.screens = { [screen] }
        environment.schedulesPolls = false
        return environment
    }

    private func quietDropGuide() -> DropGuideEnvironment {
        var environment = DropGuideEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [] }
        environment.osVersion = OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 1)
        environment.schedulesPolls = false
        return environment
    }

    /// The vrelay window's seven rows, three not on, and the drag section for
    /// Full Disk Access open: what the live check saw.
    private func liveCheckCenter() async -> PermissionCenter {
        let relay = URL(fileURLWithPath: "/Applications/Vitruvian Desktop Relay.app")
        let origin = StatusOrigin.helper(appURL: relay)
        let reason = "So AI apps can read and save files in Documents."
        let rows = [
            PermissionRequirement(.desktopFolder, reason: reason, origin: origin),
            PermissionRequirement(.documentsFolder, reason: reason, origin: origin),
            PermissionRequirement(.downloadsFolder, reason: reason, origin: origin),
            PermissionRequirement(.automation, reason: reason, isOptional: true, origin: origin),
            PermissionRequirement(.accessibility, reason: reason, isOptional: true, origin: origin),
            PermissionRequirement(.screenRecording, reason: reason, isOptional: true, origin: origin),
            PermissionRequirement(.fullDiskAccess, reason: reason, isOptional: true, origin: origin),
        ]
        var statuses: [String: RequirementStatus] = [:]
        for row in rows { statuses[row.id] = RequirementStatus(overall: .granted) }
        for id in ["accessibility", "screen_recording", "full_disk_access"] {
            statuses[id] = RequirementStatus(overall: .denied)
        }
        let center = PermissionCenter(
            requirements: rows, local: FakeSource(), helper: FakeSource(statuses), asker: FakeAsker(),
            pollInterval: 60)
        await center.refresh()
        return center
    }

    /// The content's own height, with nothing capping the list.
    private func idealHeight(of controller: PermissionsWindowController, center: PermissionCenter) -> CGFloat {
        let view = NSHostingView(
            rootView: PermissionsOnboardingView(
                appName: "Example", center: center, guide: controller.guide, listMaxHeight: nil, onFinish: {}
            ).frame(width: PermissionsWindowController.width))
        return view.fittingSize.height
    }

    private func panel(on screen: ScreenGeometry) async -> (PermissionsWindowController, PermissionCenter) {
        let center = await liveCheckCenter()
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: environment(screen), dropGuide: quietDropGuide(),
            spotlight: FakeSpotlight(), onClose: nil)
        return (controller, center)
    }

    /// Lets SwiftUI pass the view's new height on to the window.
    private func settle(_ window: NSWindow) async throws {
        for _ in 0..<5 {
            window.contentView?.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    func testWithRoomOnTheScreenEveryRowShowsAndNothingScrolls() async throws {
        let (controller, center) = await panel(on: laptop)
        let window = try XCTUnwrap(controller.window)
        let opened = idealHeight(of: controller, center: center)
        XCTAssertEqual(window.frame.height, opened, accuracy: 1, "opens as tall as its content")

        // The Full Disk Access pane opens: the drag section adds its height.
        center.openSettings("full_disk_access")
        XCTAssertNotNil(controller.guide.section)
        let ideal = idealHeight(of: controller, center: center)
        XCTAssertGreaterThan(ideal, 724, "taller than the panel the live check saw")
        XCTAssertLessThanOrEqual(ideal, 909, "and still fits the laptop's screen")
        try await settle(window)
        XCTAssertEqual(window.frame.height, ideal, accuracy: 1, "every row shows: nothing to scroll")
        controller.window?.close()
    }

    func testOnASmallScreenThePanelStopsAtTheScreenAndTheListScrolls() async throws {
        let (controller, center) = await panel(on: small)
        let window = try XCTUnwrap(controller.window)
        XCTAssertGreaterThan(idealHeight(of: controller, center: center), 560, "the content doesn't fit")
        XCTAssertEqual(window.frame.height, 560, accuracy: 1, "opens at the screen's height less the margin")

        center.openSettings("full_disk_access")
        try await settle(window)
        XCTAssertEqual(window.frame.height, 560, accuracy: 1, "the drag section doesn't push it past the screen")
        controller.window?.close()
    }
}
