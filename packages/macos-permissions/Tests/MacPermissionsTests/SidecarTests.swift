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

/// The sidecar's join, follow, hide and leave rules, driven with fake window
/// lists, screens and a fake clock (the `now` each poll carries).
final class SidecarTests: XCTestCase {
    private let settingsPID: pid_t = 100
    private let ownPID: pid_t = 1
    private let openPanelLayer = 8
    private let screens = [
        ScreenGeometry(
            frame: CGRect(x: 0, y: 0, width: 1920, height: 1080),
            visibleFrame: CGRect(x: 0, y: 0, width: 1920, height: 1055))
    ]
    /// Where the panel starts, before any dock.
    private let start = CGRect(x: 100, y: 100, width: 500, height: 400)
    /// System Settings at Quartz (300, 100, 800 × 600): Cocoa (300, 380).
    private func settings(x: CGFloat = 300, number: Int = 7) -> WindowInfo {
        WindowInfo(number: number, pid: settingsPID, bounds: CGRect(x: x, y: 100, width: 800, height: 600))
    }
    /// Beside that window, on the right, tops aligned.
    private let docked = CGRect(x: 1116, y: 580, width: 500, height: 400)
    /// The Open panel at Quartz (500, 200, 600 × 400): Cocoa (500, 480).
    private let openPanel = WindowInfo(
        number: 9, pid: 100, bounds: CGRect(x: 500, y: 200, width: 600, height: 400), layer: 8)

    private func engine(openPanel supported: Bool = false) -> SidecarEngine {
        SidecarEngine(openPanelLayer: openPanelLayer, openPanelSupported: supported)
    }

    private func inputs(
        _ windows: [WindowInfo], panel: CGRect? = nil, visible: Bool = true, mouseDown: Bool = false,
        at now: TimeInterval
    ) -> SidecarEngine.Inputs {
        SidecarEngine.Inputs(
            windows: windows, settingsPIDs: [settingsPID], ownPID: ownPID, screens: screens,
            panelFrame: panel ?? start, panelVisible: visible, mouseDown: mouseDown, now: now)
    }

    /// An engine following System Settings, docked at `docked` at time 0.1.
    private func following(openPanel supported: Bool = false) -> SidecarEngine {
        var engine = engine(openPanel: supported)
        engine.join(.settings, now: 0)
        XCTAssertEqual(engine.update(inputs([settings()], at: 0)), [])
        XCTAssertEqual(engine.update(inputs([settings()], at: 0.1)), [.move(docked, .dockIn), .show])
        return engine
    }

    // MARK: Settling

    func testSettlesOnTheSameWindowWithTheSameFrameTwiceInARow() {
        var detector = SettleDetector(startedAt: 0)
        XCTAssertEqual(detector.observe(nil, at: 0), .waiting)
        XCTAssertEqual(detector.observe(settings(x: 200), at: 0.1), .waiting)
        XCTAssertEqual(detector.observe(settings(x: 300), at: 0.2), .waiting, "still opening: it moved")
        XCTAssertEqual(detector.observe(settings(x: 300, number: 8), at: 0.3), .waiting, "another window")
        XCTAssertEqual(detector.observe(settings(x: 300, number: 8), at: 0.4), .settled(settings(x: 300, number: 8)))
    }

    func testGivesUpAfterSixSeconds() {
        var detector = SettleDetector(startedAt: 10)
        var x: CGFloat = 0
        var time: TimeInterval = 10
        // A window that never stops moving.
        while time < 15.95 {
            XCTAssertEqual(detector.observe(settings(x: x), at: time), .waiting, "at \(time)")
            x += 10
            time += 0.1
        }
        XCTAssertEqual(detector.observe(nil, at: 16), .gaveUp)
        XCTAssertEqual(SettleDetector.pollInterval, 0.1)
        XCTAssertEqual(SettleDetector.timeout, 6)
    }

    func testJoinGivesUpQuietlyAndLeavesThePanel() {
        var engine = engine()
        engine.join(.settings, now: 0)
        XCTAssertEqual(engine.update(inputs([], at: 3)), [])
        XCTAssertTrue(engine.isEngaged)
        XCTAssertEqual(engine.update(inputs([], at: 6)), [], "no move and no hide")
        XCTAssertFalse(engine.isEngaged)
        XCTAssertNil(engine.pollInterval)
    }

    // MARK: Joining and following

    func testJoinDocksBesideSettingsOnceItSettles() {
        var engine = following()
        XCTAssertEqual(engine.phase, .following(.settings, windowNumber: 7))
        XCTAssertEqual(engine.targetFrame, CGRect(x: 300, y: 380, width: 800, height: 600))
        XCTAssertEqual(engine.pollInterval ?? 0, 1.0 / 30, accuracy: 1e-9)
        XCTAssertEqual(engine.update(inputs([settings()], panel: docked, at: 0.2)), [], "already there")
    }

    func testFollowsSettingsAnimatedAndJumpsWhileTheButtonIsDown() {
        var engine = following()
        let moved = docked.offsetBy(dx: 100, dy: 0)
        XCTAssertEqual(engine.update(inputs([settings(x: 400)], panel: docked, at: 0.5)), [.move(moved, .follow)])
        XCTAssertEqual(
            engine.update(inputs([settings(x: 500)], panel: moved, mouseDown: true, at: 0.6)),
            [.move(docked.offsetBy(dx: 200, dy: 0), .jump)])
        XCTAssertEqual(DockMove.dockIn.duration, 0.35)
        XCTAssertEqual(DockMove.follow.duration, 0.25)
    }

    // MARK: Leaving

    func testLeavesWhenThePersonMovesThePanelAfterTheGraceButNotWithinIt() {
        var engine = following()
        let theirs = docked.offsetBy(dx: -300, dy: -200)
        XCTAssertEqual(engine.update(inputs([settings()], panel: theirs, at: 1.0)), [], "within 2 s: our animation")
        XCTAssertTrue(engine.isEngaged)
        XCTAssertEqual(engine.update(inputs([settings()], panel: theirs, at: 2.0)), [])
        XCTAssertTrue(engine.isEngaged, "1.9 s after our move is still within the grace")
        XCTAssertEqual(engine.update(inputs([settings()], panel: theirs, at: 2.2)), [], "left where they put it")
        XCTAssertFalse(engine.isEngaged)
    }

    func testStaysWhenThePanelIsWhereWePutItAfterTheGrace() {
        var engine = following()
        XCTAssertEqual(engine.update(inputs([settings()], panel: docked, at: 5)), [])
        XCTAssertTrue(engine.isEngaged)
    }

    func testGraceRestartsWithEachOfOurMoves() {
        var engine = following()
        let moved = docked.offsetBy(dx: 100, dy: 0)
        XCTAssertEqual(engine.update(inputs([settings(x: 400)], panel: docked, at: 3)), [.move(moved, .follow)])
        // Mid-animation, 0.1 s later: the panel isn't at the new frame yet.
        XCTAssertEqual(engine.update(inputs([settings(x: 400)], panel: docked, at: 3.1)), [])
        XCTAssertTrue(engine.isEngaged)
    }

    func testContentGrowingIsNotThePersonMovingIt() {
        var engine = following()
        let grown = CGRect(x: docked.minX, y: docked.minY, width: 500, height: 450)
        XCTAssertEqual(
            engine.update(inputs([settings()], panel: grown, at: 5)),
            [.move(CGRect(x: 1116, y: 530, width: 500, height: 450), .follow)], "re-docked, tops aligned")
        XCTAssertTrue(engine.isEngaged)
    }

    func testSettingsGoneHidesAndStops() {
        var engine = following()
        XCTAssertEqual(engine.update(inputs([], panel: docked, at: 1)), [.hide])
        XCTAssertFalse(engine.isEngaged)
        XCTAssertNil(engine.targetFrame)
    }

    func testANewSettingsWindowCountsAsTheOldOneGone() {
        var engine = following()
        XCTAssertEqual(engine.update(inputs([settings(number: 8)], panel: docked, at: 1)), [.hide])
        XCTAssertFalse(engine.isEngaged)
    }

    // MARK: Hiding

    func testHidesWhileSettingsIsCoveredAndComesBackWhenUncovered() {
        var engine = following()
        let cover = WindowInfo(number: 50, pid: 300, bounds: settings().bounds)
        XCTAssertEqual(engine.update(inputs([cover, settings()], panel: docked, at: 1)), [.hide])
        XCTAssertTrue(engine.isHiddenByCover)
        XCTAssertEqual(engine.update(inputs([cover, settings()], panel: docked, visible: false, at: 1.1)), [])
        // Uncovered after Settings moved: placed again at once, then shown.
        let moved = docked.offsetBy(dx: 100, dy: 0)
        XCTAssertEqual(
            engine.update(inputs([settings(x: 400)], panel: docked, visible: false, at: 5)),
            [.move(moved, .jump), .show])
        XCTAssertFalse(engine.isHiddenByCover)
        XCTAssertTrue(engine.isEngaged, "hidden by cover is not leaving")
    }

    func testOurOwnWindowsAndSettingsOwnNeverCountAsCovering() {
        var engine = following()
        let ours = WindowInfo(number: 50, pid: ownPID, bounds: settings().bounds, layer: 3)
        let sheet = WindowInfo(number: 51, pid: settingsPID, bounds: settings().bounds, layer: 0)
        XCTAssertEqual(engine.update(inputs([ours, sheet, settings()], panel: docked, at: 1)), [])
        XCTAssertFalse(engine.isHiddenByCover)
    }

    func testAWindowBehindSettingsDoesNotCover() {
        var engine = following()
        let behind = WindowInfo(number: 50, pid: 300, bounds: settings().bounds)
        XCTAssertEqual(engine.update(inputs([settings(), behind], panel: docked, at: 1)), [])
    }

    // MARK: The Open panel (macOS 27.3 and later)

    func testOpenPanelAppearingRejoinsBesideItOnTheSameSide() {
        var engine = following(openPanel: true)
        XCTAssertEqual(engine.update(inputs([openPanel, settings()], panel: docked, at: 1)), [])
        XCTAssertEqual(engine.target, .openPanel)
        XCTAssertEqual(engine.update(inputs([openPanel, settings()], panel: docked, at: 1.1)), [])
        // The panel was right of the Open panel's centre: it stays on the right.
        XCTAssertEqual(
            engine.update(inputs([openPanel, settings()], panel: docked, at: 1.2)),
            [.move(CGRect(x: 1116, y: 480, width: 500, height: 400), .dockIn), .show])
        XCTAssertEqual(engine.phase, .following(.openPanel, windowNumber: 9))
    }

    func testOpenPanelKeepsTheLeftSideWhenThePanelIsOnTheLeft() {
        var engine = following(openPanel: true)
        let left = CGRect(x: 0, y: 580, width: 500, height: 400)
        _ = engine.update(inputs([openPanel, settings()], panel: left, at: 1))
        _ = engine.update(inputs([openPanel, settings()], panel: left, at: 1.1))
        let actions = engine.update(inputs([openPanel, settings()], panel: left, at: 1.2))
        // Only 500 pt free left of the Open panel, short of the 516 needed: the
        // left is preferred but doesn't fit, so it docks on the right.
        XCTAssertEqual(actions.first, .move(CGRect(x: 1116, y: 480, width: 500, height: 400), .dockIn))
        // With room on the left, it docks there.
        var roomy = following(openPanel: true)
        let wide = WindowInfo(number: 9, pid: 100, bounds: CGRect(x: 700, y: 200, width: 600, height: 400), layer: 8)
        _ = roomy.update(inputs([wide, settings()], panel: left, at: 1))
        _ = roomy.update(inputs([wide, settings()], panel: left, at: 1.1))
        XCTAssertEqual(
            roomy.update(inputs([wide, settings()], panel: left, at: 1.2)).first,
            .move(CGRect(x: 184, y: 480, width: 500, height: 400), .dockIn))
    }

    func testOpenPanelGoneWithSettingsStillThereRejoinsSettings() {
        var engine = following(openPanel: true)
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1))
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1.1))
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1.2))
        XCTAssertEqual(engine.target, .openPanel)
        XCTAssertEqual(engine.update(inputs([settings()], panel: docked, at: 2)), [], "no hide")
        XCTAssertEqual(engine.target, .settings)
        XCTAssertTrue(engine.isEngaged)
        _ = engine.update(inputs([settings()], panel: docked, at: 2.1))
        XCTAssertEqual(
            engine.update(inputs([settings()], panel: docked, at: 2.2)), [.move(docked, .dockIn), .show],
            "back on the right of System Settings")
        XCTAssertEqual(engine.phase, .following(.settings, windowNumber: 7))
    }

    func testOpenPanelGoneWithSettingsGoneHidesAndStops() {
        var engine = following(openPanel: true)
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1))
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1.1))
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1.2))
        XCTAssertEqual(engine.update(inputs([], panel: docked, at: 2)), [.hide])
        XCTAssertFalse(engine.isEngaged)
    }

    func testOpenPanelIsIgnoredBeforeMacOS27_3() {
        var engine = following(openPanel: false)
        XCTAssertEqual(engine.update(inputs([openPanel, settings()], panel: docked, at: 1)), [])
        XCTAssertEqual(engine.phase, .following(.settings, windowNumber: 7))
    }

    // MARK: The AppKit side

    @MainActor
    func testSidecarMovesThePanelAndPublishesWhetherItFollows() throws {
        let panel = FakePanel(frame: start)
        let clock = FakeClock()
        let pid = settingsPID
        let screens = screens
        var environment = SidecarEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [pid] }
        environment.ownPID = ownPID
        environment.screens = { screens }
        environment.isMouseDown = { false }
        environment.now = { clock.now }
        environment.openPanelLayer = openPanelLayer
        environment.openPanelSupported = false
        environment.schedulesPolls = false
        let sidecar = Sidecar(panel: panel, environment: environment)
        XCTAssertFalse(sidecar.isFollowing)

        sidecar.join(target: .settings)
        XCTAssertTrue(sidecar.isFollowing)
        XCTAssertEqual(sidecar.target, .settings)
        sidecar.apply(snapshot: [settings()])
        clock.now = 0.1
        sidecar.apply(snapshot: [settings()])
        XCTAssertEqual(panel.log, [.move(docked, .dockIn), .show])
        XCTAssertEqual(sidecar.targetFrame, CGRect(x: 300, y: 380, width: 800, height: 600))

        clock.now = 1
        sidecar.apply(snapshot: [])
        XCTAssertEqual(panel.log.last, .hide)
        XCTAssertFalse(sidecar.isFollowing)
        XCTAssertNil(sidecar.target)

        sidecar.join(target: .settings)
        sidecar.stop()
        XCTAssertFalse(sidecar.isFollowing)
    }
}

/// A panel that records what the sidecar did to it.
@MainActor
final class FakePanel: DockablePanel {
    var frame: NSRect
    var isVisible = true
    var log: [SidecarAction] = []

    init(frame: NSRect) {
        self.frame = frame
    }

    func sidecarMove(to frame: CGRect, by move: DockMove) {
        self.frame = frame
        log.append(.move(frame, move))
    }

    func sidecarHide() {
        isVisible = false
        log.append(.hide)
    }

    func sidecarShow() {
        isVisible = true
        log.append(.show)
    }

    func sidecarDisplayLink(target: Any, selector: Selector) -> CADisplayLink? { nil }
}

@MainActor
final class FakeClock {
    var now: TimeInterval = 0
}

/// Never read in these tests: they hand the sidecar its snapshots.
struct FakeWindowList: WindowListSource {
    func snapshot() -> [WindowInfo] { [] }
}
