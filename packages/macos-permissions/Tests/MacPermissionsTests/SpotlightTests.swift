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
import XCTest

/// The drop target, the drop guide that tracks it during a drag, and the spotlight's panels and shapes.
@MainActor
final class SpotlightTests: XCTestCase {
    private let settingsPID: pid_t = 100
    private let primary = ScreenGeometry(
        frame: CGRect(x: 0, y: 0, width: 1920, height: 1080),
        visibleFrame: CGRect(x: 0, y: 0, width: 1920, height: 1055))
    private let secondary = ScreenGeometry(
        frame: CGRect(x: 1920, y: 0, width: 1440, height: 900),
        visibleFrame: CGRect(x: 1920, y: 0, width: 1440, height: 875))
    private let macOS27_2_1 = OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 1)
    private let macOS27_3 = OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0)

    /// System Settings at Quartz (x, 100, 800 × 600).
    private func settings(x: CGFloat = 300, onScreen: Bool = true) -> WindowInfo {
        WindowInfo(
            number: 7, pid: settingsPID, bounds: CGRect(x: x, y: 100, width: 800, height: 600), isOnScreen: onScreen)
    }

    /// The list area of `settings(x:)` in Cocoa coordinates: the frame without
    /// the 232 pt sidebar and 52 pt toolbar, inset 12, flipped on a 1080 pt primary screen.
    private func list(x: CGFloat = 300) -> CGRect {
        CGRect(x: x + 232 + 12, y: 1080 - (100 + 52 + 12) - 524, width: 800 - 232 - 24, height: 600 - 52 - 24)
    }

    /// The Open panel at Quartz (500, 200, 600 × 400): Cocoa (500, 480).
    private let openPanel = WindowInfo(
        number: 9, pid: 100, bounds: CGRect(x: 500, y: 200, width: 600, height: 400), layer: 8)

    // MARK: The drop target

    func testBefore27_3TheTargetIsTheListArea() {
        let target = DropTarget.find(
            in: [settings()], pids: [settingsPID], primaryHeight: 1080, openPanelLayer: 8, usesOpenPanel: false)
        XCTAssertEqual(target, DropTarget(frame: CGRect(x: 544, y: 392, width: 544, height: 524), cornerRadius: 12))
        XCTAssertEqual(target?.frame, list())
        XCTAssertEqual(
            DropTarget.find(
                in: [openPanel, settings()], pids: [settingsPID], primaryHeight: 1080, openPanelLayer: 8,
                usesOpenPanel: false)?.frame, list(), "the Open panel doesn't count before 27.3")
    }

    func testFrom27_3TheTargetIsTheOpenPanel() {
        XCTAssertEqual(
            DropTarget.find(
                in: [openPanel, settings()], pids: [settingsPID], primaryHeight: 1080, openPanelLayer: 8,
                usesOpenPanel: true),
            DropTarget(frame: CGRect(x: 500, y: 480, width: 600, height: 400), cornerRadius: 14))
        XCTAssertNil(
            DropTarget.find(
                in: [settings()], pids: [settingsPID], primaryHeight: 1080, openPanelLayer: 8, usesOpenPanel: true),
            "no Open panel yet: nowhere to drop")
    }

    func testNoTargetOffScreenOrFromAnotherApp() {
        XCTAssertNil(
            DropTarget.find(
                in: [settings(onScreen: false)], pids: [settingsPID], primaryHeight: 1080, openPanelLayer: 8,
                usesOpenPanel: false))
        XCTAssertNil(
            DropTarget.find(
                in: [settings()], pids: [999], primaryHeight: 1080, openPanelLayer: 8, usesOpenPanel: false))
    }

    // MARK: The drop guide

    private final class FakeLiftedPanel: DragLiftedPanel {
        var level: NSWindow.Level = .floating
    }

    private func guide(
        _ panel: FakeLiftedPanel, _ spotlight: FakeSpotlight, version: OperatingSystemVersion? = nil,
        screens: @escaping @MainActor @Sendable () -> [ScreenGeometry]
    ) -> DropGuide {
        var environment = DropGuideEnvironment()
        environment.windows = FakeWindowList()
        let pid = settingsPID
        environment.settingsPIDs = { [pid] }
        environment.screens = screens
        environment.openPanelLayer = 8
        environment.osVersion = version ?? macOS27_2_1
        environment.schedulesPolls = false
        return DropGuide(panel: panel, spotlight: spotlight, environment: environment)
    }

    func testLiftedLevelIsTwoUp() {
        XCTAssertEqual(DropGuide.liftedLevel(.floating).rawValue, NSWindow.Level.floating.rawValue + 2)
        XCTAssertEqual(DropGuide.liftedLevel(.normal).rawValue, NSWindow.Level.normal.rawValue + 2)
    }

    func testTheHoleFollowsTheTargetDuringADrag() {
        let panel = FakeLiftedPanel()
        let spotlight = FakeSpotlight()
        let primary = primary
        let guide = guide(panel, spotlight) { [primary] }

        guide.apply(snapshot: [settings()])
        XCTAssertEqual(spotlight.log, [], "no drag, no spotlight")

        guide.dragBegan()
        XCTAssertTrue(guide.isDragging)
        XCTAssertEqual(panel.level.rawValue, NSWindow.Level.floating.rawValue + 2, "lifted above the spotlight")
        guide.apply(snapshot: [settings()])
        XCTAssertEqual(spotlight.log, [.show(list(), cornerRadius: 12, screens: 1)])
        guide.apply(snapshot: [settings()])
        XCTAssertEqual(spotlight.log.count, 1, "the same hole isn't drawn again")

        // System Settings moves: the hole goes with it.
        guide.apply(snapshot: [settings(x: 500)])
        XCTAssertEqual(spotlight.log.last, .show(list(x: 500), cornerRadius: 12, screens: 1))
        XCTAssertEqual(guide.hole?.frame, list(x: 500))

        // Gone: the spotlight goes. Back: it comes back.
        guide.apply(snapshot: [])
        XCTAssertEqual(spotlight.log.last, .hide)
        guide.apply(snapshot: [])
        XCTAssertEqual(spotlight.log.filter { $0 == .hide }.count, 1, "hidden once")
        guide.apply(snapshot: [settings()])
        XCTAssertEqual(spotlight.log.last, .show(list(), cornerRadius: 12, screens: 1))

        guide.dragEnded()
        XCTAssertFalse(guide.isDragging)
        XCTAssertEqual(spotlight.log.last, .hide, "torn down when the drag ends")
        XCTAssertEqual(panel.level, .floating, "back to its level")
        let count = spotlight.log.count
        guide.apply(snapshot: [settings(x: 700)])
        guide.dragEnded()
        XCTAssertEqual(spotlight.log.count, count, "nothing after the drag")
    }

    func testFrom27_3TheHoleIsOverTheOpenPanel() {
        let spotlight = FakeSpotlight()
        let primary = primary
        let guide = guide(FakeLiftedPanel(), spotlight, version: macOS27_3) { [primary] }
        guide.dragBegan()
        guide.apply(snapshot: [settings()])
        XCTAssertEqual(spotlight.log, [], "no Open panel yet")
        guide.apply(snapshot: [openPanel, settings()])
        XCTAssertEqual(
            spotlight.log, [.show(CGRect(x: 500, y: 480, width: 600, height: 400), cornerRadius: 14, screens: 1)])
        guide.dragEnded()
    }

    /// One lookup: watching for the Open panel at 10 Hz while the steps show,
    /// 30 Hz during a drag, and nothing otherwise. The spotlight only during a drag.
    func testWatchingForTheOpenPanelSharesTheLookup() {
        let spotlight = FakeSpotlight()
        let primary = primary
        let guide = guide(FakeLiftedPanel(), spotlight, version: macOS27_3) { [primary] }
        XCTAssertNil(guide.pollInterval)
        guide.apply(snapshot: [openPanel, settings()])
        XCTAssertFalse(guide.openPanelVisible, "not looking yet")

        guide.startWatching()
        XCTAssertEqual(guide.pollInterval, 0.1)
        guide.apply(snapshot: [openPanel, settings()])
        XCTAssertTrue(guide.openPanelVisible)
        XCTAssertEqual(spotlight.log, [], "no spotlight without a drag")

        guide.dragBegan()
        XCTAssertEqual(guide.pollInterval ?? 0, 1.0 / 30, accuracy: 1e-12)
        guide.dragEnded()
        XCTAssertEqual(guide.pollInterval, 0.1, "back to watching")
        XCTAssertTrue(guide.openPanelVisible, "still up")

        guide.stopWatching()
        XCTAssertNil(guide.pollInterval)
        XCTAssertFalse(guide.openPanelVisible, "forgotten")
    }

    func testNoWatchingBefore27_3() {
        let primary = primary
        let guide = guide(FakeLiftedPanel(), FakeSpotlight()) { [primary] }
        guide.startWatching()
        XCTAssertFalse(guide.isWatching)
        XCTAssertNil(guide.pollInterval)
    }

    func testTheLevelGoesBackToWhatItWasNotJustTwoDown() {
        let panel = FakeLiftedPanel()
        panel.level = .statusBar
        let primary = primary
        let guide = guide(panel, FakeSpotlight()) { [primary] }
        guide.dragBegan()
        XCTAssertEqual(panel.level.rawValue, NSWindow.Level.statusBar.rawValue + 2)
        guide.dragBegan()
        XCTAssertEqual(panel.level.rawValue, NSWindow.Level.statusBar.rawValue + 2, "a second start doesn't lift again")
        guide.dragEnded()
        XCTAssertEqual(panel.level, .statusBar)
    }

    func testAScreenChangeDuringADragRedrawsOnTheNewScreens() {
        let spotlight = FakeSpotlight()
        let screens = ScreenList([primary])
        let guide = guide(FakeLiftedPanel(), spotlight) { screens.screens }
        guide.dragBegan()
        guide.apply(snapshot: [settings()])
        screens.screens = [primary, secondary]
        guide.apply(snapshot: [settings()])
        XCTAssertEqual(
            spotlight.log,
            [.show(list(), cornerRadius: 12, screens: 1), .show(list(), cornerRadius: 12, screens: 2)])
        guide.dragEnded()
    }

    // MARK: The spotlight's shapes

    func testTheHoleIsInTheScreensOwnCoordinates() {
        let hole = CGRect(x: 2000, y: 100, width: 300, height: 200)
        XCTAssertEqual(SpotlightGeometry.localHole(hole, on: secondary), CGRect(x: 80, y: 100, width: 300, height: 200))
        XCTAssertEqual(SpotlightGeometry.localHole(hole, on: primary), hole)
    }

    func testTheDimCoversEverythingButTheHole() {
        let hole = CGRect(x: 544, y: 392, width: 544, height: 524)
        let dim = SpotlightGeometry.dimPath(screen: primary, hole: hole, cornerRadius: 12)
        XCTAssertFalse(dim.contains(CGPoint(x: hole.midX, y: hole.midY), using: .evenOdd), "the hole is clear")
        XCTAssertFalse(dim.contains(CGPoint(x: hole.minX + 20, y: hole.minY + 20), using: .evenOdd))
        XCTAssertTrue(dim.contains(CGPoint(x: 100, y: 100), using: .evenOdd), "the rest is dimmed")
        XCTAssertTrue(dim.contains(CGPoint(x: hole.minX + 1, y: hole.minY + 1), using: .evenOdd), "rounded corners")
        let ring = SpotlightGeometry.ringPath(screen: primary, hole: hole, cornerRadius: 12)
        XCTAssertEqual(ring.boundingBoxOfPath, hole)
    }

    func testAHoleOnAnotherScreenLeavesThisOneFullyDimmed() {
        let hole = CGRect(x: 2000, y: 100, width: 300, height: 200)
        let dim = SpotlightGeometry.dimPath(screen: primary, hole: hole, cornerRadius: 12)
        XCTAssertTrue(dim.contains(CGPoint(x: 1900, y: 200), using: .evenOdd))
    }

    // MARK: The spotlight's panels

    func testOneClickThroughPanelPerScreenThatFollowsTheHole() throws {
        var ordered: [NSWindow] = []
        // Never on screen in a test.
        let spotlight = SpotlightPanel { ordered.append($0) }
        let hole = CGRect(x: 544, y: 392, width: 544, height: 524)
        spotlight.show(hole: hole, cornerRadius: 12, on: [primary, secondary])
        XCTAssertEqual(spotlight.windows.count, 2)
        XCTAssertEqual(ordered.count, 2)
        XCTAssertEqual(spotlight.windows.map(\.frame), [primary.frame, secondary.frame])
        for window in spotlight.windows {
            XCTAssertTrue(window.ignoresMouseEvents, "click-through")
            XCTAssertEqual(window.level, GuideConstants.spotlightLevel)
            XCTAssertTrue(window.styleMask.contains(.nonactivatingPanel))
            XCTAssertFalse(window.canBecomeKey)
            XCTAssertFalse(window.isOpaque)
            XCTAssertFalse(window.hasShadow)
            XCTAssertFalse(window.hidesOnDeactivate)
            for behaviour: NSWindow.CollectionBehavior in [
                .canJoinAllSpaces, .transient, .ignoresCycle, .fullScreenAuxiliary,
            ] {
                XCTAssertTrue(window.collectionBehavior.contains(behaviour), "\(behaviour)")
            }
            XCTAssertEqual(window.dim.fillRule, .evenOdd)
            XCTAssertEqual(window.dim.fillColor?.alpha, 0.5)
            XCTAssertEqual(window.ring.lineWidth, 2)
            XCTAssertEqual(window.ring.opacity, 0.55)
            XCTAssertNil(window.ring.fillColor)
        }
        let first = try XCTUnwrap(spotlight.windows.first)
        XCTAssertEqual(first.ring.path?.boundingBoxOfPath, hole)

        // The hole moves; the panels stay.
        let moved = hole.offsetBy(dx: 100, dy: -50)
        spotlight.show(hole: moved, cornerRadius: 12, on: [primary, secondary])
        XCTAssertTrue(spotlight.windows.first === first, "the same panels")
        XCTAssertEqual(ordered.count, 2, "not ordered in again")
        XCTAssertEqual(first.ring.path?.boundingBoxOfPath, moved)
        XCTAssertEqual(
            spotlight.windows[1].ring.path?.boundingBoxOfPath, moved.offsetBy(dx: -1920, dy: 0),
            "in the second screen's coordinates")

        // A screen went away: new panels for the screens there are.
        spotlight.show(hole: moved, cornerRadius: 12, on: [primary])
        XCTAssertEqual(spotlight.windows.count, 1)
        XCTAssertFalse(spotlight.windows.first === first)

        spotlight.hide()
        XCTAssertTrue(spotlight.windows.isEmpty)
    }
}

/// Screens a test changes as it goes.
@MainActor
final class ScreenList {
    var screens: [ScreenGeometry]

    init(_ screens: [ScreenGeometry]) {
        self.screens = screens
    }
}
