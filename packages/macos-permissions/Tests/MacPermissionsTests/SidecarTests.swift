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
        pids: Set<pid_t>? = nil, screens: [ScreenGeometry]? = nil, at now: TimeInterval
    ) -> SidecarEngine.Inputs {
        SidecarEngine.Inputs(
            windows: windows, settingsPIDs: pids ?? [settingsPID], ownPID: ownPID, screens: screens ?? self.screens,
            panelFrame: panel ?? start, panelVisible: visible, mouseDown: mouseDown, now: now)
    }

    /// System Settings' main window, minimised or on another Space.
    private func offScreen(_ window: WindowInfo) -> WindowInfo {
        var window = window
        window.isOnScreen = false
        return window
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
    }

    func testMoveDurationsAndCurves() {
        XCTAssertEqual(DockMove.dockIn.duration, 0.35)
        XCTAssertEqual(DockMove.dockIn.timing, .easeInEaseOut)
        XCTAssertEqual(DockMove.follow.duration, 0.25)
        XCTAssertEqual(DockMove.follow.timing, .easeOut)
        XCTAssertEqual(DockMove.home.duration, 0.35)
        XCTAssertEqual(DockMove.home.timing, .easeInEaseOut)
        XCTAssertEqual(DockMove.jump.duration, 0)
    }

    /// A secondary screen above the primary, and one beside it reaching
    /// higher: Quartz y is negative there, and the flip must use the primary
    /// screen's height, not the window's own screen.
    func testDocksOnSecondaryScreensAboveAndBesideThePrimary() {
        let primary = screens[0]
        let above = ScreenGeometry(
            frame: CGRect(x: 0, y: 1080, width: 1440, height: 900),
            visibleFrame: CGRect(x: 0, y: 1080, width: 1440, height: 875))
        let beside = ScreenGeometry(
            frame: CGRect(x: 1920, y: 300, width: 1440, height: 900),
            visibleFrame: CGRect(x: 1920, y: 300, width: 1440, height: 875))
        let layout = [primary, above, beside]

        // Cocoa (100, 1200, 700 × 600) on the screen above: Quartz y = 1080 − 1800 = −720.
        let up = WindowInfo(number: 7, pid: settingsPID, bounds: CGRect(x: 100, y: -720, width: 700, height: 600))
        var engine = engine()
        engine.join(.settings, now: 0)
        _ = engine.update(inputs([up], screens: layout, at: 0))
        XCTAssertEqual(
            engine.update(inputs([up], screens: layout, at: 0.1)),
            [.move(CGRect(x: 816, y: 1400, width: 500, height: 400), .dockIn), .show])
        XCTAssertEqual(engine.targetFrame, CGRect(x: 100, y: 1200, width: 700, height: 600))

        // Cocoa (2000, 500, 700 × 600) on the screen beside: Quartz y = 1080 − 1100 = −20.
        let side = WindowInfo(number: 8, pid: settingsPID, bounds: CGRect(x: 2000, y: -20, width: 700, height: 600))
        var other = self.engine()
        other.join(.settings, now: 0)
        _ = other.update(inputs([side], screens: layout, at: 0))
        XCTAssertEqual(
            other.update(inputs([side], screens: layout, at: 0.1)),
            [.move(CGRect(x: 2716, y: 700, width: 500, height: 400), .dockIn), .show])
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

    /// Docked at exactly 1.0 s, so the grace ends at exactly 3.0 s.
    func testGraceIsExactlyTwoSecondsAndMovesWithinAPointDoNotCount() {
        XCTAssertEqual(SidecarEngine.grace, 2)
        XCTAssertEqual(SidecarEngine.tolerance, 1)
        func dockedAtOne() -> SidecarEngine {
            var engine = self.engine()
            engine.join(.settings, now: 0.5)
            _ = engine.update(inputs([settings()], at: 0.5))
            XCTAssertEqual(engine.update(inputs([settings()], at: 1)), [.move(docked, .dockIn), .show])
            return engine
        }
        var engine = dockedAtOne()
        let theirs = docked.offsetBy(dx: 64, dy: 0)
        _ = engine.update(inputs([settings()], panel: theirs, at: 2.75))
        XCTAssertTrue(engine.isEngaged, "1.75 s after our move")
        _ = engine.update(inputs([settings()], panel: theirs, at: 3))
        XCTAssertFalse(engine.isEngaged, "2.0 s after our move: theirs")

        var nudged = dockedAtOne()
        _ = nudged.update(inputs([settings()], panel: docked.offsetBy(dx: 1, dy: -1), at: 5))
        XCTAssertTrue(nudged.isEngaged, "1 pt is a rounding, not a move")
        _ = nudged.update(inputs([settings()], panel: docked.offsetBy(dx: 1.5, dy: 0), at: 5))
        XCTAssertFalse(nudged.isEngaged, "1.5 pt is a move")
    }

    /// macOS moves windows itself when screens change. That must not read as
    /// the person moving the panel: it is placed again and keeps following.
    func testScreenChangeIsNotThePersonMovingThePanel() {
        var engine = following()
        let shifted = docked.offsetBy(dx: -200, dy: -100)
        engine.screensChanged()
        XCTAssertEqual(engine.update(inputs([settings()], panel: shifted, at: 5)), [.move(docked, .follow)])
        XCTAssertTrue(engine.isEngaged)
        // Without the screen change, the same frame past the grace is the person's.
        var other = following()
        _ = other.update(inputs([settings()], panel: shifted, at: 5))
        XCTAssertFalse(other.isEngaged)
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

    // MARK: Going home

    func testSettingsClosedSendsThePanelHomeAndStops() {
        var engine = following()
        XCTAssertEqual(engine.home, start, "where it was before the first dock")
        XCTAssertEqual(engine.update(inputs([], panel: docked, at: 1)), [.move(start, .home)], "visible, not hidden")
        XCTAssertFalse(engine.isEngaged)
        XCTAssertNil(engine.targetFrame)
        XCTAssertNil(engine.home)
    }

    func testANewSettingsWindowCountsAsTheOldOneClosed() {
        var engine = following()
        XCTAssertEqual(engine.update(inputs([settings(number: 8)], panel: docked, at: 1)), [.move(start, .home)])
        XCTAssertFalse(engine.isEngaged)
    }

    func testSettingsProcessEndedSendsThePanelHome() {
        var engine = following()
        XCTAssertEqual(engine.update(inputs([settings()], panel: docked, pids: [], at: 1)), [.move(start, .home)])
        XCTAssertFalse(engine.isEngaged)
    }

    func testClosedWhileCoveredComesBackHomeAndShows() {
        var engine = following()
        let cover = WindowInfo(number: 50, pid: 300, bounds: settings().bounds)
        XCTAssertEqual(engine.update(inputs([cover, settings()], panel: docked, at: 1)), [.hide])
        XCTAssertEqual(
            engine.update(inputs([cover], panel: docked, visible: false, at: 2)), [.move(start, .jump), .show])
        XCTAssertFalse(engine.isEngaged)
    }

    func testHomeOffScreenIsClampedOntoAScreen() {
        let away = CGRect(x: -900, y: 2000, width: 500, height: 400)
        var engine = engine()
        engine.join(.settings, now: 0)
        _ = engine.update(inputs([settings()], panel: away, at: 0))
        _ = engine.update(inputs([settings()], panel: away, at: 0.1))
        XCTAssertEqual(engine.home, away)
        XCTAssertEqual(
            engine.update(inputs([], panel: docked, at: 1)),
            [.move(CGRect(x: 0, y: 655, width: 500, height: 400), .home)], "top left of the primary's visible frame")
    }

    func testRejoinThatGivesUpSendsThePanelHome() {
        var engine = following(openPanel: true)
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1))
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1.1))
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1.2))
        XCTAssertEqual(engine.update(inputs([settings()], panel: docked, at: 2)), [], "re-joining System Settings")
        // System Settings never stops moving.
        var x: CGFloat = 300
        var time: TimeInterval = 2.1
        while time < 7.95 {
            XCTAssertEqual(engine.update(inputs([settings(x: x)], panel: docked, at: time)), [])
            x += 5
            time += 0.1
        }
        XCTAssertEqual(engine.update(inputs([settings(x: x)], panel: docked, at: 8)), [.move(start, .home)])
        XCTAssertFalse(engine.isEngaged)
    }

    // MARK: Minimised, or on another Space

    func testSettingsOffScreenParksThePanelHomeAndDocksAgainWhenItIsBack() {
        var engine = following()
        XCTAssertEqual(
            engine.update(inputs([offScreen(settings())], panel: docked, at: 1)), [.move(start, .home)])
        XCTAssertEqual(engine.phase, .parked)
        XCTAssertTrue(engine.isEngaged, "still watching")
        XCTAssertNil(engine.target)
        XCTAssertEqual(engine.update(inputs([offScreen(settings())], panel: start, at: 1.5)), [])
        XCTAssertEqual(engine.phase, .parked)

        // Back on screen: settle, then dock.
        XCTAssertEqual(engine.update(inputs([settings()], panel: start, at: 2)), [])
        XCTAssertEqual(engine.target, .settings)
        XCTAssertEqual(engine.update(inputs([settings()], panel: start, at: 2.1)), [])
        XCTAssertEqual(engine.update(inputs([settings()], panel: start, at: 2.2)), [.move(docked, .dockIn), .show])
        XCTAssertEqual(engine.phase, .following(.settings, windowNumber: 7))
        XCTAssertEqual(engine.home, start, "home is kept")
    }

    func testParkedStopsWhenSettingsProcessEnds() {
        var engine = following()
        _ = engine.update(inputs([offScreen(settings())], panel: docked, at: 1))
        XCTAssertEqual(engine.phase, .parked)
        XCTAssertEqual(engine.update(inputs([], panel: start, pids: [], at: 2)), [], "already home")
        XCTAssertFalse(engine.isEngaged)
    }

    /// A closed window macOS keeps off screen looks like a minimised one. The
    /// panel waits at home for at most 10 minutes, then the sidecar stops polling.
    func testParkedGivesUpAfterTenMinutes() {
        XCTAssertEqual(GuideConstants.parkedTimeout, 600)
        var engine = following()
        _ = engine.update(inputs([offScreen(settings())], panel: docked, at: 1))
        XCTAssertEqual(engine.phase, .parked)
        XCTAssertEqual(engine.update(inputs([offScreen(settings())], panel: start, at: 600.9)), [])
        XCTAssertEqual(engine.phase, .parked, "just under 10 minutes: still waiting")
        XCTAssertEqual(engine.update(inputs([offScreen(settings())], panel: start, at: 601)), [], "no move: it's home")
        XCTAssertFalse(engine.isEngaged)
        XCTAssertNil(engine.pollInterval, "no more polling")
    }

    /// Each time the panel parks, the 10 minutes start again.
    func testTheParkedClockStartsAgainEachTimeItParks() {
        var engine = following()
        _ = engine.update(inputs([offScreen(settings())], panel: docked, at: 1))
        // Back on screen at 5 minutes: settle and dock.
        _ = engine.update(inputs([settings()], panel: start, at: 300))
        _ = engine.update(inputs([settings()], panel: start, at: 300.1))
        XCTAssertEqual(engine.update(inputs([settings()], panel: start, at: 300.2)), [.move(docked, .dockIn), .show])
        // Off screen again at 6 minutes: the wait is counted from here.
        XCTAssertEqual(
            engine.update(inputs([offScreen(settings())], panel: docked, at: 360)), [.move(start, .home)])
        _ = engine.update(inputs([offScreen(settings())], panel: start, at: 900))
        XCTAssertEqual(engine.phase, .parked, "9 minutes into the second wait")
        _ = engine.update(inputs([offScreen(settings())], panel: start, at: 960))
        XCTAssertFalse(engine.isEngaged)
    }

    /// The screen the panel waits on goes away: the panel moves back inside a
    /// visible frame, once, and that isn't taken as the person moving it.
    func testScreenChangeWhileParkedReclampsHomeOntoAScreen() {
        let both = [
            screens[0],
            ScreenGeometry(
                frame: CGRect(x: 1920, y: 0, width: 1920, height: 1080),
                visibleFrame: CGRect(x: 1920, y: 0, width: 1920, height: 1055)),
        ]
        let home = CGRect(x: 2100, y: 100, width: 500, height: 400)
        var engine = engine()
        engine.join(.settings, now: 0)
        _ = engine.update(inputs([settings()], panel: home, screens: both, at: 0))
        XCTAssertEqual(
            engine.update(inputs([settings()], panel: home, screens: both, at: 0.1)), [.move(docked, .dockIn), .show])
        XCTAssertEqual(
            engine.update(inputs([offScreen(settings())], panel: docked, screens: both, at: 1)),
            [.move(home, .home)], "home on the second screen")
        XCTAssertEqual(engine.phase, .parked)

        // Without a screen change, nothing moves, even with the screens different.
        XCTAssertEqual(engine.update(inputs([offScreen(settings())], panel: home, at: 1.5)), [])

        // The second screen is unplugged; macOS drops the panel somewhere on the first.
        let dropped = CGRect(x: 700, y: 300, width: 500, height: 400)
        engine.screensChanged()
        let reclamped = CGRect(x: 1420, y: 100, width: 500, height: 400)
        XCTAssertEqual(
            engine.update(inputs([offScreen(settings())], panel: dropped, at: 2)), [.move(reclamped, .home)],
            "home pulled inside the first screen's visible frame")
        XCTAssertEqual(engine.update(inputs([offScreen(settings())], panel: reclamped, at: 2.1)), [], "once")
        XCTAssertEqual(engine.update(inputs([offScreen(settings())], panel: reclamped, at: 5)), [])
        XCTAssertEqual(engine.phase, .parked, "still waiting: our move isn't the person's")

        // A screen change that leaves home visible moves nothing.
        engine.screensChanged()
        XCTAssertEqual(engine.update(inputs([offScreen(settings())], panel: reclamped, at: 6)), [])
        XCTAssertEqual(engine.phase, .parked)
    }

    func testOffScreenWindowsNeverCountAsCoveringOrAsTheTarget() {
        var engine = following()
        let hidden = WindowInfo(number: 50, pid: 300, bounds: settings().bounds, isOnScreen: false)
        XCTAssertEqual(engine.update(inputs([hidden, settings()], panel: docked, at: 1)), [])
        XCTAssertFalse(engine.isHiddenByCover)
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

    func testOpenPanelGoneWithSettingsGoneSendsThePanelHomeAndStops() {
        var engine = following(openPanel: true)
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1))
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1.1))
        _ = engine.update(inputs([openPanel, settings()], panel: docked, at: 1.2))
        XCTAssertEqual(engine.update(inputs([], panel: docked, at: 2)), [.move(start, .home)])
        XCTAssertFalse(engine.isEngaged)
    }

    func testOpenPanelIsIgnoredBeforeMacOS27_3() {
        var engine = following(openPanel: false)
        XCTAssertEqual(engine.update(inputs([openPanel, settings()], panel: docked, at: 1)), [])
        XCTAssertEqual(engine.phase, .following(.settings, windowNumber: 7))
    }

    // MARK: Gone for good, or only away

    /// Every way the sidecar learns System Settings is gone says so, once;
    /// the ways it only waits, or lets go of the panel, don't.
    func testSettingsEndedOnlyWhenItsWindowOrProcessIsGone() {
        // The window closed.
        var closed = following()
        XCTAssertFalse(closed.takeSettingsEnded())
        _ = closed.update(inputs([], panel: docked, at: 1))
        XCTAssertTrue(closed.takeSettingsEnded())
        XCTAssertFalse(closed.takeSettingsEnded(), "once")

        // The process ended.
        var ended = following()
        _ = ended.update(inputs([settings()], panel: docked, pids: [], at: 1))
        XCTAssertTrue(ended.takeSettingsEnded())

        // A closed window while parked.
        var parkedThenClosed = following()
        _ = parkedThenClosed.update(inputs([offScreen(settings())], panel: docked, at: 1))
        XCTAssertFalse(parkedThenClosed.takeSettingsEnded(), "minimised: it will come back")
        _ = parkedThenClosed.update(inputs([], panel: start, pids: [], at: 2))
        XCTAssertTrue(parkedThenClosed.takeSettingsEnded())

        // A window macOS keeps off screen that never comes back.
        var timedOut = following()
        _ = timedOut.update(inputs([offScreen(settings())], panel: docked, at: 1))
        _ = timedOut.update(inputs([offScreen(settings())], panel: start, at: 601))
        XCTAssertTrue(timedOut.takeSettingsEnded())

        // Open panel gone with System Settings.
        var openPanelGone = following(openPanel: true)
        _ = openPanelGone.update(inputs([openPanel, settings()], panel: docked, at: 1))
        _ = openPanelGone.update(inputs([openPanel, settings()], panel: docked, at: 1.1))
        _ = openPanelGone.update(inputs([openPanel, settings()], panel: docked, at: 1.2))
        XCTAssertFalse(openPanelGone.takeSettingsEnded(), "System Settings is still there")
        _ = openPanelGone.update(inputs([], panel: docked, at: 2))
        XCTAssertTrue(openPanelGone.takeSettingsEnded())
    }

    func testCoverMinimiseSpaceMoveAndGiveUpAreNotSettingsEnding() {
        var covered = following()
        let cover = WindowInfo(number: 50, pid: 300, bounds: settings().bounds)
        _ = covered.update(inputs([cover, settings()], panel: docked, at: 1))
        XCTAssertFalse(covered.takeSettingsEnded())

        var minimised = following()
        _ = minimised.update(inputs([offScreen(settings())], panel: docked, at: 1))
        _ = minimised.update(inputs([offScreen(settings())], panel: start, at: 2))
        XCTAssertFalse(minimised.takeSettingsEnded())
        XCTAssertEqual(minimised.phase, .parked)

        var moved = following()
        _ = moved.update(inputs([settings()], panel: docked.offsetBy(dx: 0, dy: -200), at: 3))
        XCTAssertFalse(moved.isEngaged)
        XCTAssertFalse(moved.takeSettingsEnded(), "the person moved the panel")

        var stopped = following()
        stopped.stop()
        XCTAssertFalse(stopped.takeSettingsEnded(), "the panel closing")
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
        XCTAssertEqual(panel.log.last, .move(start, .home), "back where it was, still visible")
        XCTAssertTrue(panel.isVisible)
        XCTAssertFalse(sidecar.isFollowing)
        XCTAssertNil(sidecar.target)

        sidecar.join(target: .settings)
        sidecar.stop()
        XCTAssertFalse(sidecar.isFollowing)
    }

    /// A sidecar over fakes, with no timers unless `polls`.
    @MainActor
    private func sidecar(
        _ panel: FakePanel, clock: FakeClock, pidReads: Tally? = nil, mouseDown: Bool = false, polls: Bool = false
    ) -> Sidecar {
        let pid = settingsPID
        let screens = screens
        var environment = SidecarEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = {
            pidReads?.count += 1
            return [pid]
        }
        environment.ownPID = ownPID
        environment.screens = { screens }
        environment.isMouseDown = { mouseDown }
        environment.now = { clock.now }
        environment.openPanelLayer = openPanelLayer
        environment.openPanelSupported = false
        environment.schedulesPolls = polls
        return Sidecar(panel: panel, environment: environment)
    }

    @MainActor
    func testSystemSettingsPIDsAreReadOncePerJoinAndAgainWhenAnAppQuits() {
        let reads = Tally()
        let clock = FakeClock()
        // The sidecar holds its panel weakly; the test keeps it.
        let panel = FakePanel(frame: start)
        let sidecar = sidecar(panel, clock: clock, pidReads: reads)
        sidecar.join(target: .settings)
        for step in 0..<40 {
            clock.now = Double(step) / 10
            sidecar.apply(snapshot: [settings()])
        }
        XCTAssertEqual(reads.count, 1, "not every poll")
        sidecar.processesChanged()
        sidecar.apply(snapshot: [settings()])
        XCTAssertEqual(reads.count, 2, "read again after an app launched or quit")
        sidecar.join(target: .settings)
        sidecar.apply(snapshot: [settings()])
        XCTAssertEqual(reads.count, 3, "and on each join")
        XCTAssertFalse(panel.log.isEmpty)
    }

    @MainActor
    func testSidecarScreenChangeKeepsFollowing() {
        let panel = FakePanel(frame: start)
        let clock = FakeClock()
        let sidecar = sidecar(panel, clock: clock)
        sidecar.join(target: .settings)
        sidecar.apply(snapshot: [settings()])
        clock.now = 0.1
        sidecar.apply(snapshot: [settings()])
        // macOS moved the panel while rearranging the screens.
        panel.frame = docked.offsetBy(dx: -300, dy: 0)
        clock.now = 5
        sidecar.screensChanged()
        sidecar.apply(snapshot: [settings()])
        XCTAssertTrue(sidecar.isFollowing)
        XCTAssertEqual(panel.log.last, .move(docked, .follow))
    }

    /// A display link keeps its target alive. The sidecar must still go away
    /// when its controller is dropped without closing the panel.
    @MainActor
    func testSidecarGoesAwayWhileItsDisplayLinkRuns() {
        let panel = FakePanel(frame: start)
        let clock = FakeClock()
        weak var weakSidecar: Sidecar?
        do {
            let sidecar = sidecar(panel, clock: clock, mouseDown: true, polls: true)
            weakSidecar = sidecar
            sidecar.join(target: .settings)
            sidecar.apply(snapshot: [settings()])
            clock.now = 0.1
            sidecar.apply(snapshot: [settings()])
            XCTAssertTrue(sidecar.isFollowing)
            clock.now = 0.2
            sidecar.apply(snapshot: [settings()])
            XCTAssertGreaterThanOrEqual(
                panel.displayLinkRequests, 1, "following with the button down asks for a display link")
            XCTAssertFalse(panel.displayLinkTargets.contains { $0 === sidecar }, "not the sidecar itself")
            // Dropped while following, without `stop`: the link, timer and observers are still live.
        }
        XCTAssertNil(weakSidecar)
    }
}

final class Tally: @unchecked Sendable {
    var count = 0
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

    var displayLinkRequests = 0
    var displayLinkTargets: [AnyObject] = []

    /// A real display link where there is a screen, so tearing it down is exercised too.
    func sidecarDisplayLink(target: Any, selector: Selector) -> CADisplayLink? {
        displayLinkRequests += 1
        displayLinkTargets.append(target as AnyObject)
        return NSScreen.screens.first?.displayLink(target: target, selector: selector)
    }
}

@MainActor
final class FakeClock {
    var now: TimeInterval = 0
}

/// Never read in these tests: they hand the sidecar its snapshots.
struct FakeWindowList: WindowListSource {
    func snapshot() -> [WindowInfo] { [] }
}
