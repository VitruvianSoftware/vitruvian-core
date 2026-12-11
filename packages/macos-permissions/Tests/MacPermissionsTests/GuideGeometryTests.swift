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

import CoreGraphics
import Foundation
@testable import MacPermissions
import XCTest

/// Finding System Settings' window, where the panel docks, and how covered
/// System Settings is: pure geometry over fake window lists and screens.
final class GuideGeometryTests: XCTestCase {
    private let settings: pid_t = 100

    // MARK: Finding the window

    func testFilterKeepsSettingsWindowsOnTheLayerThatAreVisibleAndBigEnough() {
        let windows = [
            WindowInfo(number: 1, pid: 200, bounds: CGRect(x: 0, y: 0, width: 2000, height: 1000)),
            WindowInfo(number: 2, pid: settings, bounds: CGRect(x: 0, y: 0, width: 1500, height: 900), layer: 8),
            WindowInfo(number: 3, pid: settings, bounds: CGRect(x: 0, y: 0, width: 1400, height: 900), alpha: 0.05),
            WindowInfo(number: 4, pid: settings, bounds: CGRect(x: 0, y: 0, width: 299, height: 200)),
            WindowInfo(number: 5, pid: settings, bounds: CGRect(x: 0, y: 0, width: 300, height: 199)),
            WindowInfo(number: 6, pid: settings, bounds: CGRect(x: 0, y: 0, width: 300, height: 200)),
            WindowInfo(number: 7, pid: settings, bounds: CGRect(x: 0, y: 0, width: 310, height: 200), alpha: 0.06),
        ]
        let found = SettingsWindowLocator.find(in: windows, pids: [settings], layer: 0)
        XCTAssertEqual(found?.number, 7, "the largest that passes: not another app's, not layer 8, not alpha 0.05")

        let onlyMinimum = windows.filter { $0.number != 7 }
        XCTAssertEqual(
            SettingsWindowLocator.find(in: onlyMinimum, pids: [settings], layer: 0)?.number, 6,
            "300 × 200 is big enough; 299 wide or 199 tall isn't")
        XCTAssertEqual(SettingsWindowLocator.find(in: windows, pids: [settings], layer: 8)?.number, 2)
        XCTAssertNil(SettingsWindowLocator.find(in: windows, pids: [999], layer: 0))
    }

    func testFindPicksTheLargestAndTheFrontOneOfEqualSize() {
        let windows = [
            WindowInfo(number: 1, pid: settings, bounds: CGRect(x: 0, y: 0, width: 400, height: 300)),
            WindowInfo(number: 2, pid: settings, bounds: CGRect(x: 0, y: 0, width: 900, height: 600)),
            WindowInfo(number: 3, pid: settings, bounds: CGRect(x: 50, y: 50, width: 900, height: 600)),
        ]
        XCTAssertEqual(SettingsWindowLocator.find(in: windows, pids: [settings], layer: 0)?.number, 2)
    }

    func testFindWithAKnownNumberMatchesOnlyThatWindow() {
        let windows = [
            WindowInfo(number: 1, pid: settings, bounds: CGRect(x: 0, y: 0, width: 900, height: 600)),
            WindowInfo(number: 2, pid: settings, bounds: CGRect(x: 0, y: 0, width: 400, height: 300)),
        ]
        XCTAssertEqual(SettingsWindowLocator.find(in: windows, pids: [settings], layer: 0, knownNumber: 2)?.number, 2)
        XCTAssertNil(SettingsWindowLocator.find(in: windows, pids: [settings], layer: 0, knownNumber: 9))
    }

    func testCoordinateFlipUsesThePrimaryScreensHeight() {
        let quartz = CGRect(x: 100, y: 50, width: 400, height: 300)
        let cocoa = SettingsWindowLocator.cocoaFrame(quartz, primaryHeight: 1000)
        XCTAssertEqual(cocoa, CGRect(x: 100, y: 650, width: 400, height: 300))
        XCTAssertEqual(SettingsWindowLocator.cocoaFrame(cocoa, primaryHeight: 1000), quartz, "its own inverse")
        // A window on a screen above the primary one has a negative Quartz y.
        XCTAssertEqual(
            SettingsWindowLocator.cocoaFrame(CGRect(x: 0, y: -800, width: 400, height: 300), primaryHeight: 1000).minY,
            1500)
    }

    func testWindowInfoReadsAWindowListEntry() throws {
        let bounds = CGRect(x: 10, y: 20, width: 300, height: 400)
        let entry: [String: Any] = [
            kCGWindowNumber as String: NSNumber(value: 42),
            kCGWindowOwnerPID as String: NSNumber(value: 77),
            kCGWindowBounds as String: bounds.dictionaryRepresentation as NSDictionary,
            kCGWindowLayer as String: NSNumber(value: 8),
            kCGWindowIsOnscreen as String: NSNumber(value: true),
        ]
        let info = try XCTUnwrap(WindowInfo(entry: entry))
        XCTAssertEqual(info, WindowInfo(number: 42, pid: 77, bounds: bounds, layer: 8, alpha: 1, isOnScreen: true))
        XCTAssertEqual(info.alpha, 1, "a missing alpha reads as opaque")

        var noBounds = entry
        noBounds[kCGWindowBounds as String] = nil
        XCTAssertNil(WindowInfo(entry: noBounds))
    }

    /// The live list reads on any thread and needs no permission. On a
    /// machine with no windows server session it may be empty; it must not crash.
    func testLiveWindowListReadsWithoutCrashing() {
        let windows = LiveWindowListSource().snapshot()
        XCTAssertTrue(windows.allSatisfy { $0.pid > 0 && $0.number > 0 }, "every entry has an owner and a number")
    }

    // MARK: Docking

    private let visible = CGRect(x: 0, y: 0, width: 1920, height: 1055)
    private let panel = CGSize(width: 500, height: 400)

    func testDocksOnTheRightWithAGapAndTopsAligned() {
        let target = CGRect(x: 300, y: 200, width: 800, height: 600)
        let frame = DockGeometry.frame(panel: panel, target: target, visible: visible, preferRight: true)
        XCTAssertEqual(frame, CGRect(x: 1116, y: 400, width: 500, height: 400))
        XCTAssertEqual(frame.minX - target.maxX, 16)
        XCTAssertEqual(frame.maxY, target.maxY)
    }

    func testFallsBackToTheLeftWhenTheRightDoesNotFit() {
        let target = CGRect(x: 1000, y: 200, width: 800, height: 600)  // 120 pt to the right
        let frame = DockGeometry.frame(panel: panel, target: target, visible: visible, preferRight: true)
        XCTAssertEqual(frame.minX, 484)
        XCTAssertEqual(target.minX - frame.maxX, 16)
    }

    func testPreferringLeftDocksLeftWhenItFitsAndRightWhenOnlyThatFits() {
        let middle = CGRect(x: 700, y: 200, width: 500, height: 600)
        XCTAssertEqual(
            DockGeometry.frame(panel: panel, target: middle, visible: visible, preferRight: false).minX, 184)
        let leftEdge = CGRect(x: 100, y: 200, width: 800, height: 600)
        XCTAssertEqual(
            DockGeometry.frame(panel: panel, target: leftEdge, visible: visible, preferRight: false).minX, 916)
    }

    func testNeitherSideFitsTakesTheRoomierOneThenClamps() {
        // 300 pt free on the left, 220 on the right; the panel needs 516.
        let target = CGRect(x: 300, y: 200, width: 1400, height: 600)
        let frame = DockGeometry.frame(panel: panel, target: target, visible: visible, preferRight: true)
        XCTAssertEqual(frame.minX, 0, "the left side, clamped into the screen (the right would give 1420)")
        // The other way round: more room on the right.
        let other = CGRect(x: 220, y: 200, width: 1400, height: 600)
        XCTAssertEqual(
            DockGeometry.frame(panel: panel, target: other, visible: visible, preferRight: false).minX, 1420)
    }

    func testClampKeepsThePanelInsideTheVisibleFrame() {
        // System Settings' top is above the visible frame (under the menu bar).
        let tall = CGRect(x: 300, y: 500, width: 800, height: 600)
        let frame = DockGeometry.frame(panel: panel, target: tall, visible: visible, preferRight: true)
        XCTAssertEqual(frame.maxY, visible.maxY)
        // And below the bottom.
        let low = CGRect(x: 300, y: -300, width: 800, height: 500)
        XCTAssertEqual(DockGeometry.frame(panel: panel, target: low, visible: visible, preferRight: true).minY, 0)
        // A panel taller than the screen keeps its top in.
        let huge = DockGeometry.frame(
            panel: CGSize(width: 500, height: 1200), target: tall, visible: visible, preferRight: true)
        XCTAssertEqual(huge.maxY, visible.maxY)
    }

    func testScreenIsTheOneOverlappingTheTargetMost() {
        let primary = ScreenGeometry(
            frame: CGRect(x: 0, y: 0, width: 1920, height: 1080),
            visibleFrame: CGRect(x: 0, y: 0, width: 1920, height: 1055))
        let side = ScreenGeometry(
            frame: CGRect(x: 1920, y: 0, width: 1440, height: 900),
            visibleFrame: CGRect(x: 1920, y: 0, width: 1440, height: 875))
        let mostlyRight = CGRect(x: 1800, y: 100, width: 800, height: 600)
        XCTAssertEqual(DockGeometry.screen(for: mostlyRight, in: [primary, side]), side)
        let mostlyLeft = CGRect(x: 1500, y: 100, width: 800, height: 600)
        XCTAssertEqual(DockGeometry.screen(for: mostlyLeft, in: [primary, side]), primary)
        let offScreen = CGRect(x: -5000, y: 100, width: 800, height: 600)
        XCTAssertEqual(DockGeometry.screen(for: offScreen, in: [side, primary]), side, "none overlaps: the first")
        XCTAssertNil(DockGeometry.screen(for: offScreen, in: []))
    }

    // MARK: Coverage

    private let settingsFrame = CGRect(x: 0, y: 0, width: 1000, height: 800)

    func testContentAreaLeavesOutTheSidebarAndToolbarAndInsets() {
        XCTAssertEqual(Coverage.contentArea(of: settingsFrame), CGRect(x: 244, y: 64, width: 744, height: 724))
        XCTAssertTrue(Coverage.contentArea(of: CGRect(x: 0, y: 0, width: 250, height: 800)).isNull)
    }

    func testCoverageIsTheShareOfGridPointsUnderWindowsAbove() {
        XCTAssertEqual(Coverage.fraction(target: settingsFrame, above: []), 0)
        XCTAssertEqual(Coverage.fraction(target: settingsFrame, above: [settingsFrame]), 1)
        // Only the sidebar and toolbar covered: none of the pane.
        let chrome = [CGRect(x: 0, y: 0, width: 240, height: 800), CGRect(x: 0, y: 0, width: 1000, height: 60)]
        XCTAssertEqual(Coverage.fraction(target: settingsFrame, above: chrome), 0)
    }

    /// 86 of 144 points (0.597) leaves it shown; 87 (0.604) hides it.
    func testHiddenFromSixtyPercent() {
        XCTAssertFalse(Coverage.isHidden(0.59))
        XCTAssertTrue(Coverage.isHidden(0.60))

        let area = Coverage.contentArea(of: settingsFrame)
        let cell = CGSize(width: area.width / 12, height: area.height / 12)
        func covering(_ points: Int) -> [CGRect] {
            let columns = points / 12
            let rest = points % 12
            return [
                CGRect(x: area.minX, y: area.minY, width: CGFloat(columns) * cell.width, height: area.height),
                CGRect(
                    x: area.minX + CGFloat(columns) * cell.width, y: area.minY, width: cell.width,
                    height: CGFloat(rest) * cell.height),
            ]
        }
        let below = Coverage.fraction(target: settingsFrame, above: covering(86))
        XCTAssertEqual(below, 86.0 / 144, accuracy: 1e-9)
        XCTAssertEqual(below, 0.59, accuracy: 0.01)
        XCTAssertFalse(Coverage.isHidden(below))
        let at = Coverage.fraction(target: settingsFrame, above: covering(87))
        XCTAssertEqual(at, 87.0 / 144, accuracy: 1e-9)
        XCTAssertEqual(at, 0.60, accuracy: 0.01)
        XCTAssertTrue(Coverage.isHidden(at))
    }

    func testWindowsAboveSkipSettingsOwnOursAndFaintOnes() {
        let own: pid_t = 1
        let target = WindowInfo(number: 10, pid: settings, bounds: settingsFrame)
        let other = CGRect(x: 0, y: 0, width: 50, height: 50)
        let windows = [
            WindowInfo(number: 1, pid: own, bounds: CGRect(x: 0, y: 0, width: 500, height: 400), layer: 3),
            WindowInfo(number: 2, pid: 300, bounds: other),
            WindowInfo(number: 3, pid: settings, bounds: CGRect(x: 0, y: 0, width: 400, height: 300)),
            WindowInfo(number: 4, pid: 300, bounds: settingsFrame, alpha: 0.01),
            target,
            WindowInfo(number: 5, pid: 300, bounds: settingsFrame),
        ]
        XCTAssertEqual(Coverage.windowsAbove(target, in: windows, ignoring: [settings, own]), [other])
        let missing = WindowInfo(number: 99, pid: settings, bounds: settingsFrame)
        XCTAssertEqual(Coverage.windowsAbove(missing, in: windows, ignoring: []), [])
    }
}
