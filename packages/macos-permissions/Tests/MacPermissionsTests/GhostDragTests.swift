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

/// The ghost drag: where it lands, how it arcs, its loop, its overlay, and when it runs.
@MainActor
final class GhostDragTests: XCTestCase {
    private let relay = URL(fileURLWithPath: "/Applications/Vitruvian Desktop Relay.app")
    private let macOS26_4 = OperatingSystemVersion(majorVersion: 26, minorVersion: 4, patchVersion: 0)
    private let macOS27_2_1 = OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 1)
    private let macOS27_2_9 = OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 9)
    private let macOS27_3 = OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0)
    private let macOS27_3_1 = OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 1)
    private let macOS28 = OperatingSystemVersion(majorVersion: 28, minorVersion: 0, patchVersion: 0)
    private let primary = ScreenGeometry(
        frame: CGRect(x: 0, y: 0, width: 1920, height: 1080),
        visibleFrame: CGRect(x: 0, y: 0, width: 1920, height: 1055))

    /// System Settings' list area at Quartz (300, 100, 800 × 600), in Cocoa coordinates (see SpotlightTests).
    private let list = CGRect(x: 544, y: 392, width: 544, height: 524)
    /// The Open panel at Quartz (500, 200, 600 × 400), in Cocoa coordinates.
    private let openPanel = CGRect(x: 500, y: 480, width: 600, height: 400)

    // MARK: Constants

    func testGhostConstants() {
        XCTAssertEqual(GuideConstants.ghostIconSize, 96)
        XCTAssertEqual(GuideConstants.ghostIconOpacity, 0.55)
        XCTAssertEqual(GuideConstants.ghostEndBelowListTop, 130)
        XCTAssertEqual(GuideConstants.ghostArcLift, 0.25)
        XCTAssertEqual(GuideConstants.ghostTopMargin, 16)
        XCTAssertEqual(GuideConstants.ghostCycle, 3.65)
        // Opacity: 0→1 over 0.2 s, hold 1.95 s, 1→0 over 0.3 s, hold 1.2 s.
        XCTAssertEqual(GuideConstants.ghostFadeIn, 0.2)
        XCTAssertEqual(GuideConstants.ghostShownHold, 1.95)
        XCTAssertEqual(GuideConstants.ghostFadeOut, 0.3)
        XCTAssertEqual(GuideConstants.ghostHiddenHold, 1.2)
        // Progress: hold 0.15 s, 0→1 over 2.0 s, hold 0.3 s, back over 1.2 s.
        XCTAssertEqual(GuideConstants.ghostFlightDelay, 0.15)
        XCTAssertEqual(GuideConstants.ghostFlight, 2.0)
        XCTAssertEqual(GuideConstants.ghostLandedHold, 0.3)
        XCTAssertEqual(GuideConstants.ghostReturn, 1.2)
        XCTAssertEqual(GuideConstants.ghostFlightCurveStart, CGPoint(x: 0.45, y: 0))
        XCTAssertEqual(GuideConstants.ghostFlightCurveEnd, CGPoint(x: 0.15, y: 1))
        // Scale: spring to 1.08 over 0.15 s, back to 1.0 over 2.0 s, hold 1.5 s.
        XCTAssertEqual(GuideConstants.ghostPickUpScale, 1.08)
        XCTAssertEqual(GuideConstants.ghostPickUp, 0.15)
        XCTAssertEqual(GuideConstants.ghostSetDown, 2.0)
        XCTAssertEqual(GuideConstants.ghostRestHold, 1.5)
        XCTAssertEqual(GuideConstants.ghostPickUpSpringDuration, 0.5)
        XCTAssertEqual(GuideConstants.ghostPickUpSpringBounce, 0.15)
        // Just above modal panels, so it shows over the Open panel.
        XCTAssertEqual(GuideConstants.ghostLevel.rawValue, NSWindow.Level.modalPanel.rawValue + 1)
        XCTAssertGreaterThan(GuideConstants.ghostLevel.rawValue, GuideConstants.spotlightLevel.rawValue)
        // The overlay's squares hold the icon at its lifted size.
        XCTAssertGreaterThanOrEqual(
            GuideConstants.ghostSquareSide, GuideConstants.ghostIconSize * GuideConstants.ghostPickUpScale)
    }

    /// Every track adds up to one 3.65 s cycle, so they stay in step.
    func testEachTrackLastsOneCycle() {
        let opacity = [
            GuideConstants.ghostFadeIn, GuideConstants.ghostShownHold, GuideConstants.ghostFadeOut,
            GuideConstants.ghostHiddenHold,
        ]
        let progress = [
            GuideConstants.ghostFlightDelay, GuideConstants.ghostFlight, GuideConstants.ghostLandedHold,
            GuideConstants.ghostReturn,
        ]
        let scale = [GuideConstants.ghostPickUp, GuideConstants.ghostSetDown, GuideConstants.ghostRestHold]
        for (name, track) in [("opacity", opacity), ("progress", progress), ("scale", scale)] {
            XCTAssertEqual(track.reduce(0, +), 3.65, accuracy: 1e-9, name)
        }
        XCTAssertEqual(GhostTimeline.timeline.duration, 3.65, accuracy: 1e-9)
    }

    // MARK: The loop, read from the keyframes the overlay animates with

    private func value(at time: Double) -> GhostFrame {
        GhostTimeline.timeline.value(time: time)
    }

    func testOpacityFadesInHoldsFadesOutAndStaysHidden() {
        let expected: [(Double, Double)] = [
            (0, 0), (0.1, 0.5), (0.2, 1), (1.0, 1), (2.15, 1), (2.3, 0.5), (2.45, 0), (3.0, 0), (3.65, 0),
        ]
        for (time, opacity) in expected {
            XCTAssertEqual(value(at: time).opacity, opacity, accuracy: 1e-6, "at \(time) s")
        }
    }

    func testProgressWaitsFliesOnTheCurvePausesAndGoesBackWhileHidden() {
        let curve = GhostTimeline.flightCurve
        XCTAssertEqual(
            curve,
            UnitCurve.bezier(
                startControlPoint: UnitPoint(x: 0.45, y: 0), endControlPoint: UnitPoint(x: 0.15, y: 1)))
        let expected: [(Double, Double)] = [
            (0, 0), (0.1, 0), (0.15, 0),
            (0.65, curve.value(at: 0.25)), (1.15, curve.value(at: 0.5)), (1.65, curve.value(at: 0.75)),
            (2.15, 1), (2.3, 1), (2.45, 1), (3.05, 0.5), (3.65, 0),
        ]
        for (time, progress) in expected {
            XCTAssertEqual(value(at: time).progress, progress, accuracy: 1e-6, "at \(time) s")
        }
        // A slow start and a soft landing: behind a steady pace early, ahead of it late.
        XCTAssertLessThan(value(at: 0.65).progress, 0.25)
        XCTAssertGreaterThan(value(at: 1.65).progress, 0.75)
        // Hidden for the whole trip back.
        for time in stride(from: 2.45, through: 3.65, by: 0.05) {
            XCTAssertEqual(value(at: time).opacity, 0, accuracy: 1e-6, "at \(time) s")
        }
    }

    func testScaleIsPickedUpSetDownAndHeld() {
        XCTAssertEqual(value(at: 0).scale, 1, accuracy: 1e-6)
        let lifted = value(at: 0.15).scale
        XCTAssertGreaterThan(lifted, 1.03, "picked up")
        XCTAssertLessThan(lifted, 1.1)
        // Set down on an ease-in curve: slow to leave the lifted size.
        for fraction in [0.25, 0.5, 0.75] {
            let time = 0.15 + 2.0 * fraction
            let eased = lifted + (1 - lifted) * UnitCurve.easeIn.value(at: fraction)
            XCTAssertEqual(value(at: time).scale, eased, accuracy: 1e-4, "at \(time) s")
        }
        for time in [2.15, 2.5, 3.0, 3.65] {
            XCTAssertEqual(value(at: time).scale, 1, accuracy: 1e-6, "at \(time) s")
        }
    }

    // MARK: The end point

    func testBefore27_3ItLandsInTheListNoLowerThan130BelowItsTop() {
        for version in [macOS26_4, macOS27_2_1, macOS27_2_9] {
            // A tall list: 130 pt below the top is higher than its centre.
            XCTAssertEqual(
                GhostPath.endPoint(target: list, osVersion: version), CGPoint(x: 816, y: 916 - 130), "\(version)")
            // A short list: its centre is higher.
            let short = CGRect(x: 100, y: 100, width: 400, height: 200)
            XCTAssertEqual(
                GhostPath.endPoint(target: short, osVersion: version), CGPoint(x: 300, y: 200), "\(version)")
            // 260 pt tall: the two agree.
            let even = CGRect(x: 0, y: 40, width: 200, height: 260)
            XCTAssertEqual(GhostPath.endPoint(target: even, osVersion: version), CGPoint(x: 100, y: 170))
        }
    }

    func testFrom27_3ItLandsInTheOpenPanelsCentre() {
        for version in [macOS27_3, macOS27_3_1, macOS28] {
            XCTAssertEqual(
                GhostPath.endPoint(target: openPanel, osVersion: version), CGPoint(x: 800, y: 680), "\(version)")
            // Its centre even when tall: the 130 pt rule is the list's.
            XCTAssertEqual(GhostPath.endPoint(target: list, osVersion: version), CGPoint(x: 816, y: 654))
        }
    }

    // MARK: The curve

    func testTheControlPointIsHalfwayAndAQuarterOfTheDistanceAboveTheHigherEnd() {
        // 300 across, 400 up: 500 apart, so 125 above the higher end (900).
        let up = GhostPath.control(
            start: CGPoint(x: 100, y: 500), end: CGPoint(x: 400, y: 900), visibleTop: 2000, iconWidth: 96)
        XCTAssertEqual(up, CGPoint(x: 250, y: 1025))
        // The start is the higher end this time.
        let down = GhostPath.control(
            start: CGPoint(x: 1000, y: 800), end: CGPoint(x: 400, y: 600), visibleTop: 2000, iconWidth: 96)
        XCTAssertEqual(down.x, 700)
        XCTAssertEqual(down.y, 800 + hypot(600, 200) / 4, accuracy: 1e-9)
    }

    func testTheControlPointStaysUnderTheTopOfTheScreen() {
        // The top of the visible frame less half the icon less 16.
        let capped = GhostPath.control(
            start: CGPoint(x: 100, y: 500), end: CGPoint(x: 400, y: 900), visibleTop: 1055, iconWidth: 96)
        XCTAssertEqual(capped, CGPoint(x: 250, y: 1055 - 48 - 16))
        let smallIcon = GhostPath.control(
            start: CGPoint(x: 100, y: 500), end: CGPoint(x: 400, y: 900), visibleTop: 1055, iconWidth: 48)
        XCTAssertEqual(smallIcon.y, 1055 - 24 - 16)
        // Under the cap: untouched.
        let low = GhostPath.control(
            start: CGPoint(x: 100, y: 100), end: CGPoint(x: 400, y: 500), visibleTop: 1055, iconWidth: 96)
        XCTAssertEqual(low, CGPoint(x: 250, y: 625))
        // The default icon width is the ghost's.
        XCTAssertEqual(
            GhostPath.control(start: CGPoint(x: 100, y: 500), end: CGPoint(x: 400, y: 900), visibleTop: 1055),
            capped)
    }

    func testThePathIsAQuadraticCurve() {
        let start = CGPoint(x: 0, y: 0)
        let control = CGPoint(x: 200, y: 400)
        let end = CGPoint(x: 400, y: 0)
        XCTAssertEqual(GhostPath.point(at: 0, start: start, control: control, end: end), start)
        XCTAssertEqual(GhostPath.point(at: 1, start: start, control: control, end: end), end)
        XCTAssertEqual(GhostPath.point(at: 0.5, start: start, control: control, end: end), CGPoint(x: 200, y: 200))
        XCTAssertEqual(GhostPath.point(at: 0.25, start: start, control: control, end: end), CGPoint(x: 100, y: 150))
    }

    func testTheOverlayIsTheUnionOfSquaresOnWholePixels() {
        let start = CGPoint(x: 100.8, y: 200.2)
        let control = CGPoint(x: 300, y: 400)
        let end = CGPoint(x: 500.6, y: 100.1)
        // Squares 120 wide: (40.8 … 560.6) × (40.1 … 460), grown out to whole pixels.
        XCTAssertEqual(
            GhostPath.overlayFrame(start: start, control: control, end: end, backingScale: 2),
            CGRect(x: 40.5, y: 40, width: 520.5, height: 420))
        XCTAssertEqual(
            GhostPath.overlayFrame(start: start, control: control, end: end, backingScale: 1),
            CGRect(x: 40, y: 40, width: 521, height: 420))
    }

    /// The whole curve is inside the overlay, with room for the icon at every point.
    func testTheOverlayHoldsTheWholeFlight() {
        let flight = GhostFlight(
            start: CGPoint(x: 1200, y: 900), end: CGPoint(x: 816, y: 786), screen: primary, backingScale: 2)
        for step in 0...100 {
            let point = flight.point(at: CGFloat(step) / 100)
            let icon = GhostPath.square(around: point, side: GuideConstants.ghostIconSize)
            XCTAssertTrue(flight.frame.contains(icon), "at \(step) %")
        }
    }

    func testAFlightIsCappedByItsScreenAndDrawnFromTheOverlaysTopLeft() {
        let start = CGPoint(x: 1300, y: 950)
        let end = CGPoint(x: 816, y: 786)
        let flight = GhostFlight(start: start, end: end, screen: primary, backingScale: 2)
        XCTAssertEqual(flight.control, GhostPath.control(start: start, end: end, visibleTop: 1055))
        XCTAssertEqual(flight.control.y, 1055 - 48 - 16, "capped under the top of the screen")
        XCTAssertEqual(
            flight.frame,
            GhostPath.overlayFrame(start: start, control: flight.control, end: end, backingScale: 2))
        XCTAssertEqual(flight.point(at: 0), start)
        XCTAssertEqual(flight.point(at: 1), end)
        XCTAssertEqual(
            flight.localPoint(at: 0), CGPoint(x: start.x - flight.frame.minX, y: flight.frame.maxY - start.y))
        XCTAssertEqual(
            flight.localPoint(at: 1), CGPoint(x: end.x - flight.frame.minX, y: flight.frame.maxY - end.y))
        // No screen: no cap.
        let uncapped = GhostFlight(start: start, end: end, screen: nil, backingScale: 2)
        XCTAssertEqual(uncapped.control.y, 950 + hypot(484, 164) / 4, accuracy: 1e-9)
    }

    func testTheFlightsScreenIsTheOneItsEndsAreOn() {
        let secondary = ScreenGeometry(
            frame: CGRect(x: 1920, y: 0, width: 1440, height: 900),
            visibleFrame: CGRect(x: 1920, y: 0, width: 1440, height: 875))
        XCTAssertEqual(
            GhostPath.screen(start: CGPoint(x: 2400, y: 500), end: CGPoint(x: 2800, y: 400), in: [primary, secondary]),
            secondary)
        XCTAssertEqual(
            GhostPath.screen(start: CGPoint(x: 300, y: 500), end: CGPoint(x: 800, y: 400), in: [primary, secondary]),
            primary)
        XCTAssertNil(GhostPath.screen(start: .zero, end: .zero, in: []))
    }

    // MARK: The overlay

    /// The windows a test's overlay ordered in.
    private final class Ordered {
        var count = 0
    }

    private func ghostEnvironment(_ ordered: Ordered) -> GhostDragEnvironment {
        var environment = GhostDragEnvironment()
        let primary = primary
        environment.screens = { [primary] }
        environment.backingScale = { _ in 2 }
        environment.icon = { _ in NSImage(size: NSSize(width: 64, height: 64)) }
        environment.orderFront = { _ in ordered.count += 1 }
        return environment
    }

    func testTheOverlayIsAClickThroughPanelOverTheFlightPathAboveModalPanels() throws {
        let ordered = Ordered()
        // Never on screen in a test.
        let ghost = GhostDrag(environment: ghostEnvironment(ordered))
        ghost.start(from: CGPoint(x: 1300, y: 900), to: CGPoint(x: 816, y: 786))
        XCTAssertNil(ghost.window, "no app to show yet")
        XCTAssertEqual(ordered.count, 0)

        ghost.appURL = relay
        ghost.start(from: CGPoint(x: 1300, y: 900), to: CGPoint(x: 816, y: 786))
        let window = try XCTUnwrap(ghost.window)
        XCTAssertEqual(ordered.count, 1)
        let flight = try XCTUnwrap(ghost.flight)
        let expected = GhostFlight(
            start: CGPoint(x: 1300, y: 900), end: CGPoint(x: 816, y: 786), screen: primary, backingScale: 2)
        XCTAssertEqual(flight, expected)
        XCTAssertEqual(window.frame, flight.frame, "only the flight path, not the screen")
        XCTAssertLessThan(window.frame.width, primary.frame.width)
        XCTAssertTrue(window.ignoresMouseEvents, "click-through")
        XCTAssertEqual(window.level, GuideConstants.ghostLevel)
        XCTAssertGreaterThan(window.level.rawValue, NSWindow.Level.modalPanel.rawValue)
        XCTAssertTrue(window.styleMask.contains(.nonactivatingPanel))
        XCTAssertFalse(window.styleMask.contains(.titled))
        XCTAssertFalse(window.canBecomeKey)
        XCTAssertFalse(window.canBecomeMain)
        XCTAssertFalse(window.isOpaque)
        XCTAssertFalse(window.hasShadow)
        XCTAssertFalse(window.hidesOnDeactivate)
        for behaviour: NSWindow.CollectionBehavior in [
            .canJoinAllSpaces, .transient, .ignoresCycle, .fullScreenAuxiliary,
        ] {
            XCTAssertTrue(window.collectionBehavior.contains(behaviour), "\(behaviour)")
        }
        XCTAssertEqual(window.hosting.rootView.flight, flight)

        // The same flight again: nothing to do.
        ghost.start(from: CGPoint(x: 1300, y: 900), to: CGPoint(x: 816, y: 786))
        XCTAssertEqual(ordered.count, 1)
        // The target moved: the same overlay, moved, not ordered in again.
        ghost.start(from: CGPoint(x: 1300, y: 900), to: CGPoint(x: 700, y: 600))
        XCTAssertTrue(ghost.window === window)
        XCTAssertEqual(ordered.count, 1)
        XCTAssertEqual(window.frame, ghost.flight?.frame)
        XCTAssertEqual(ghost.flight?.end, CGPoint(x: 700, y: 600))
        XCTAssertEqual(window.hosting.rootView.flight.end, CGPoint(x: 700, y: 600))

        ghost.stop()
        XCTAssertNil(ghost.window)
        XCTAssertNil(ghost.flight)
        XCTAssertFalse(window.isVisible)
        // Started again: a fresh overlay.
        ghost.start(from: CGPoint(x: 1300, y: 900), to: CGPoint(x: 816, y: 786))
        XCTAssertEqual(ordered.count, 2)
        ghost.stop()
    }

    func testTheGhostViewFillsTheOverlay() {
        let flight = GhostFlight(
            start: CGPoint(x: 1300, y: 900), end: CGPoint(x: 816, y: 786), screen: primary, backingScale: 2)
        let view = NSHostingView(
            rootView: GhostView(
                flight: flight, icon: NSImage(size: NSSize(width: 64, height: 64)),
                cursor: NSCursor.closedHand.image, hotSpot: NSCursor.closedHand.hotSpot))
        XCTAssertEqual(view.fittingSize, flight.frame.size)
    }

    // MARK: When it runs

    private final class FakePanel: GhostHostPanel {
        var showsToThePerson = true
    }

    private final class FakeGhost: GhostPresenting {
        enum Call: Equatable {
            case start(CGPoint, CGPoint, URL?)
            case stop
        }

        var appURL: URL?
        var log: [Call] = []

        func start(from start: CGPoint, to end: CGPoint) { log.append(.start(start, end, appURL)) }
        func stop() { log.append(.stop) }
    }

    /// An icon 48 pt square at (10, 20) in a window whose content sits at
    /// (100, 200) on screen: on screen it is (110, 220, 48, 48), centred on
    /// (134, 244). The window is never shown.
    private func iconInAWindow() -> (NSWindow, NSView) {
        let window = NSWindow(
            contentRect: CGRect(x: 100, y: 200, width: 300, height: 300), styleMask: [.borderless],
            backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        let icon = NSView(frame: CGRect(x: 10, y: 20, width: 48, height: 48))
        window.contentView?.addSubview(icon)
        return (window, icon)
    }

    private let iconCentre = CGPoint(x: 134, y: 244)

    /// Work a guide scheduled for later, run when the test says.
    @MainActor
    private final class Later {
        var pending: [(delay: TimeInterval, work: @MainActor @Sendable () -> Void)] = []

        /// Runs everything scheduled so far.
        func runAll() {
            let due = pending
            pending = []
            for item in due { item.work() }
        }
    }

    private func later(_ guide: GhostDragGuide) -> Later {
        let later = Later()
        guide.schedule = { delay, work in later.pending.append((delay, work)) }
        return later
    }

    /// A guide over fakes, running its ghost from the icon to the list.
    private func runningGuide(
        _ panel: FakePanel, _ ghost: FakeGhost
    ) -> (GhostDragGuide, Later, NSWindow) {
        let guide = GhostDragGuide(panel: panel, ghost: ghost, osVersion: macOS27_2_1)
        let later = later(guide)
        let (window, icon) = iconInAWindow()
        guide.anchor.view = icon
        guide.show(section())
        guide.targetChanged(DropTarget(frame: list, cornerRadius: 12))
        XCTAssertTrue(guide.isRunning)
        return (guide, later, window)
    }

    private func section(_ row: String = "screen_recording") -> DragSectionState {
        DragSectionState(rowID: row, permission: .screenRecording, status: .notDetermined, appURL: relay)
    }

    func testItRunsOnlyWhenEveryConditionHolds() {
        for offersDrag in [false, true] {
            for dragStarted in [false, true] {
                for hasTarget in [false, true] {
                    for panelShows in [false, true] {
                        XCTAssertEqual(
                            GhostDragGuide.shouldRun(
                                offersDrag: offersDrag, dragStarted: dragStarted, hasTarget: hasTarget,
                                panelShows: panelShows),
                            offersDrag && !dragStarted && hasTarget && panelShows)
                    }
                }
            }
        }
    }

    func testItFliesFromThePanelsIconToTheDropSpotWhileEverythingHolds() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let guide = GhostDragGuide(panel: panel, ghost: ghost, osVersion: macOS27_2_1)
        var wants: [Bool] = []
        guide.onWantsTarget = { wants.append($0) }
        let (window, icon) = iconInAWindow()
        guide.anchor.view = icon
        XCTAssertEqual(guide.anchor.screenFrame, CGRect(x: 110, y: 220, width: 48, height: 48))

        guide.show(section())
        XCTAssertEqual(wants, [true], "it asks for the drop target")
        XCTAssertTrue(ghost.log.isEmpty, "no target yet")

        guide.targetChanged(DropTarget(frame: list, cornerRadius: 12))
        XCTAssertTrue(guide.isRunning)
        XCTAssertEqual(ghost.log, [.start(iconCentre, CGPoint(x: 816, y: 786), relay)])

        // The panel was covered: it stops, and stops asking for the target.
        panel.showsToThePerson = false
        guide.recheck()
        XCTAssertFalse(guide.isRunning)
        XCTAssertEqual(ghost.log.last, .stop)
        XCTAssertEqual(wants, [true, false])
        // Uncovered: back.
        panel.showsToThePerson = true
        guide.recheck()
        XCTAssertTrue(guide.isRunning)
        XCTAssertEqual(wants, [true, false, true])

        // System Settings closed: no target.
        guide.targetChanged(nil)
        XCTAssertFalse(guide.isRunning)
        XCTAssertEqual(ghost.log.last, .stop)
        XCTAssertEqual(wants.last, true, "still looking")
        guide.targetChanged(DropTarget(frame: list, cornerRadius: 12))
        XCTAssertTrue(guide.isRunning)

        // The row turned on: no section.
        guide.show(nil)
        XCTAssertFalse(guide.isRunning)
        XCTAssertEqual(wants.last, false)
        XCTAssertEqual(ghost.log.filter { $0 == .stop }.count, 3)
        window.close()
    }

    func testItStopsAtOnceOnARealDragAndStaysOffWhileItRuns() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (guide, later, window) = runningGuide(panel, ghost)

        guide.dragBegan()
        XCTAssertFalse(guide.isRunning, "stops at once")
        XCTAssertEqual(ghost.log.last, .stop)
        XCTAssertFalse(guide.wantsTarget)

        // Nothing brings it back while the person drags.
        guide.recheck()
        guide.targetChanged(DropTarget(frame: list.offsetBy(dx: 10, dy: 0), cornerRadius: 12))
        guide.show(section("full_disk_access"))
        guide.show(section())
        XCTAssertFalse(guide.isRunning)
        XCTAssertEqual(ghost.log.count, 2)
        XCTAssertTrue(later.pending.isEmpty, "nothing scheduled until the drag ends")
        window.close()
    }

    /// The person tried and missed: 2 s after the drag ends, the ghost comes back.
    func testACancelledDragBringsTheGhostBackTwoSecondsLater() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (guide, later, window) = runningGuide(panel, ghost)
        guide.dragBegan()
        guide.dragEnded()
        XCTAssertFalse(guide.isRunning, "not at once")
        XCTAssertFalse(guide.wantsTarget)
        XCTAssertEqual(later.pending.map(\.delay), [2])
        XCTAssertEqual(GuideConstants.ghostRearmDelay, 2)

        later.runAll()
        XCTAssertTrue(guide.isRunning, "back")
        XCTAssertTrue(guide.wantsTarget)
        XCTAssertEqual(ghost.log.last, .start(iconCentre, CGPoint(x: 816, y: 786), relay))
        window.close()
    }

    /// A re-arm from an earlier drag does nothing once a later drag began.
    func testALaterDragCancelsAnEarlierReArm() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (guide, later, window) = runningGuide(panel, ghost)
        guide.dragBegan()
        guide.dragEnded()
        guide.dragBegan()
        later.runAll()
        XCTAssertFalse(guide.isRunning, "still dragging")
        guide.dragEnded()
        XCTAssertFalse(guide.isRunning)
        later.runAll()
        XCTAssertTrue(guide.isRunning, "the later drag's own re-arm")
        window.close()
    }

    /// The drop took and the row turned on: no section, so no ghost comes back.
    func testAGrantedRowGetsNoGhostAfterTheDrag() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (guide, later, window) = runningGuide(panel, ghost)
        guide.dragBegan()
        guide.dragEnded()
        guide.show(nil)
        later.runAll()
        XCTAssertFalse(guide.isRunning)
        XCTAssertFalse(guide.wantsTarget)
        XCTAssertEqual(ghost.log.count, 2, "one start, one stop")
        window.close()
    }

    /// The section going away mid-drag takes the dragged icon with it, so
    /// AppKit may never say the drag ended. It ends the drag: coming back at
    /// once doesn't bring the ghost back, but 2 s later it is back.
    func testTheSectionGoingAndComingBackMidDragReArmsAfterTheDelay() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (guide, later, window) = runningGuide(panel, ghost)
        guide.dragBegan()
        guide.show(nil)
        XCTAssertFalse(guide.isDragging, "the drag is over")
        guide.show(section())
        guide.recheck()
        XCTAssertFalse(guide.isRunning, "not at once")
        XCTAssertFalse(guide.wantsTarget)
        XCTAssertEqual(later.pending.map(\.delay), [GuideConstants.ghostRearmDelay])
        later.runAll()
        XCTAssertTrue(guide.isRunning, "back after the delay")
        window.close()
    }

    /// A drag whose icon went away never hears it ended. The ghost must not
    /// stay off for good once the section comes back.
    func testADragWhoseSectionWentAwayDoesNotLeaveTheGhostOff() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (guide, later, window) = runningGuide(panel, ghost)
        guide.dragBegan()
        guide.show(nil)
        later.runAll()
        guide.show(section())
        XCTAssertTrue(guide.isRunning, "the ghost comes back with the section")
        // A late "ended" from AppKit changes nothing.
        guide.dragEnded()
        XCTAssertTrue(guide.isRunning)
        XCTAssertTrue(later.pending.isEmpty)
        window.close()
    }

    /// Within the 2 s, another row's pane is a fresh start: it teaches that row at once.
    func testAnotherRowIsTaughtAtOnceAfterADrag() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (guide, _, window) = runningGuide(panel, ghost)
        guide.dragBegan()
        guide.dragEnded()
        guide.show(section("full_disk_access"))
        XCTAssertTrue(guide.isRunning)
        // Back to the row just tried: it waits out the 2 s.
        guide.show(section())
        XCTAssertFalse(guide.isRunning)
        window.close()
    }

    func testThePathFollowsTheTargetAndThePanel() {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let guide = GhostDragGuide(panel: panel, ghost: ghost, osVersion: macOS27_2_1)
        let (window, icon) = iconInAWindow()
        guide.anchor.view = icon
        guide.show(section())
        guide.targetChanged(DropTarget(frame: list, cornerRadius: 12))
        XCTAssertEqual(ghost.log.count, 1)
        // Nothing moved: no new start.
        guide.recheck()
        XCTAssertEqual(ghost.log.count, 1)

        // System Settings moved.
        guide.targetChanged(DropTarget(frame: list.offsetBy(dx: -100, dy: 0), cornerRadius: 12))
        XCTAssertEqual(ghost.log.last, .start(iconCentre, CGPoint(x: 716, y: 786), relay))
        // The panel moved.
        window.setFrameOrigin(CGPoint(x: 150, y: 200))
        guide.recheck()
        XCTAssertEqual(ghost.log.last, .start(CGPoint(x: 184, y: 244), CGPoint(x: 716, y: 786), relay))
        XCTAssertEqual(ghost.log.count, 3)
        XCTAssertFalse(ghost.log.contains(.stop), "moved, not restarted")
        window.close()
    }

    func testFrom27_3ItFliesIntoTheOpenPanel() {
        let ghost = FakeGhost()
        // Held here: the guide holds its panel weakly.
        let panel = FakePanel()
        let guide = GhostDragGuide(panel: panel, ghost: ghost, osVersion: macOS27_3)
        let (window, icon) = iconInAWindow()
        guide.anchor.view = icon
        guide.show(section())
        guide.targetChanged(DropTarget(frame: openPanel, cornerRadius: 14))
        XCTAssertEqual(ghost.log, [.start(iconCentre, CGPoint(x: 800, y: 680), relay)])
        window.close()
    }

    /// The icon isn't in the panel yet: there is nowhere to start from until
    /// it is, and then it starts by itself.
    func testItWaitsForTheIconToBePlaced() async throws {
        let ghost = FakeGhost()
        // Held here: the guide holds its panel weakly.
        let panel = FakePanel()
        let guide = GhostDragGuide(panel: panel, ghost: ghost, osVersion: macOS27_2_1)
        guide.show(section())
        guide.targetChanged(DropTarget(frame: list, cornerRadius: 12))
        XCTAssertFalse(guide.isRunning, "no icon on screen")
        XCTAssertTrue(guide.wantsTarget)

        let (window, icon) = iconInAWindow()
        guide.anchor.view = icon
        guide.anchor.changed()
        guide.anchor.changed()
        try await waitUntil { !ghost.log.isEmpty }
        XCTAssertEqual(ghost.log, [.start(iconCentre, CGPoint(x: 816, y: 786), relay)], "once")
        window.close()
    }

    /// The real icon tells the anchor when it goes into a window.
    func testTheDragIconRegistersWithTheAnchor() async throws {
        let ghost = FakeGhost()
        // Held here: the guide holds its panel weakly.
        let panel = FakePanel()
        let guide = GhostDragGuide(panel: panel, ghost: ghost, osVersion: macOS27_2_1)
        guide.show(section())
        guide.targetChanged(DropTarget(frame: list, cornerRadius: 12))
        let hosting = NSHostingView(
            rootView: DraggableAppIcon(appURL: relay, destination: "the list", anchor: guide.anchor))
        hosting.frame = CGRect(x: 0, y: 0, width: 48, height: 48)
        let window = NSWindow(
            contentRect: CGRect(x: 100, y: 200, width: 48, height: 48), styleMask: [.borderless],
            backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        window.contentView = hosting
        hosting.layoutSubtreeIfNeeded()
        try await waitUntil { !ghost.log.isEmpty }
        XCTAssertTrue(guide.anchor.view is AppIconDragSource)
        XCTAssertEqual(ghost.log, [.start(CGPoint(x: 124, y: 224), CGPoint(x: 816, y: 786), relay)])
        window.close()
    }

    // MARK: In the panel

    private func dropEnvironment(_ version: OperatingSystemVersion) -> DropGuideEnvironment {
        var environment = DropGuideEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [100] }
        let primary = primary
        environment.screens = { [primary] }
        environment.openPanelLayer = 8
        environment.osVersion = version
        environment.schedulesPolls = false
        return environment
    }

    private func quietSidecar() -> SidecarEnvironment {
        var environment = SidecarEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [] }
        environment.schedulesPolls = false
        return environment
    }

    private let settingsWindow = WindowInfo(
        number: 7, pid: 100, bounds: CGRect(x: 300, y: 100, width: 800, height: 600))

    private func openedPanel(
        _ version: OperatingSystemVersion, panel: FakePanel, ghost: FakeGhost, spotlight: FakeSpotlight
    ) async -> (PermissionsWindowController, PermissionCenter, ChangingSource) {
        let row = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: relay))
        let helper = ChangingSource([row.id: RequirementStatus(overall: .notDetermined)])
        let center = PermissionCenter(
            requirements: [row], local: FakeSource(), helper: helper, asker: FakeAsker(), pollInterval: 60)
        await center.refresh()
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: quietSidecar(), dropGuide: dropEnvironment(version),
            spotlight: spotlight, ghost: ghost, ghostPanel: panel, onClose: nil)
        center.openSettings(row.id)
        return (controller, center, helper)
    }

    /// On macOS 27.2.1 (the list-drag path): the drag pane opens, the drop
    /// guide finds the list for the ghost, the ghost flies, and a real drag
    /// hands over to the spotlight.
    func testInThePanelTheGhostRunsUntilARealDragStarts() async throws {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let spotlight = FakeSpotlight()
        let (controller, _, _) = await openedPanel(macOS27_2_1, panel: panel, ghost: ghost, spotlight: spotlight)
        let guide = controller.guide
        XCTAssertEqual(guide.ghost.section?.rowID, "screen_recording")
        XCTAssertTrue(guide.dropGuide.isTracking, "the ghost needs the list found, before 27.3 too")
        XCTAssertFalse(guide.dropGuide.isWatching, "no steps before 27.3")
        XCTAssertEqual(guide.dropGuide.pollInterval, GuideConstants.openPanelWatchInterval)

        let (window, icon) = iconInAWindow()
        guide.ghost.anchor.view = icon
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertEqual(guide.ghost.target?.frame, list)
        XCTAssertEqual(ghost.log, [.start(iconCentre, CGPoint(x: 816, y: 786), relay)])
        XCTAssertTrue(spotlight.log.isEmpty, "no spotlight without a real drag")

        guide.dragBegan()
        XCTAssertEqual(ghost.log.last, .stop, "the ghost goes as the real drag starts")
        XCTAssertFalse(guide.dropGuide.isTracking)
        XCTAssertEqual(spotlight.log, [.show(list, cornerRadius: 12, screens: 1)], "the list is lit at once")
        let later = later(guide.ghost)
        guide.dragEnded(dropped: false)
        XCTAssertEqual(ghost.log.count, 2, "not back at once")
        XCTAssertNil(guide.dropGuide.pollInterval, "nothing to look for yet")

        // 2 s on, the row still isn't on: the ghost asks for the list again and flies.
        later.runAll()
        XCTAssertTrue(guide.dropGuide.isTracking)
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertTrue(guide.ghost.isRunning)
        XCTAssertEqual(ghost.log.last, .start(iconCentre, CGPoint(x: 816, y: 786), relay))

        controller.window?.close()
        window.close()
    }

    /// The drop took: once the row reads as on, nothing comes back.
    func testInThePanelADropThatGrantsTheRowBringsNoGhostBack() async throws {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (controller, center, helper) = await openedPanel(
            macOS27_2_1, panel: panel, ghost: ghost, spotlight: FakeSpotlight())
        let guide = controller.guide
        let later = later(guide.ghost)
        let (window, icon) = iconInAWindow()
        guide.ghost.anchor.view = icon
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertTrue(guide.ghost.isRunning)
        guide.dragBegan()
        guide.dragEnded(dropped: true)
        helper.set(center.requirements[0].id, RequirementStatus(overall: .granted))
        await center.refresh()
        later.runAll()
        XCTAssertFalse(guide.ghost.isRunning)
        XCTAssertFalse(guide.dropGuide.isTracking)
        XCTAssertEqual(ghost.log.count, 2, "one start, one stop")
        controller.window?.close()
        window.close()
    }

    /// The panel was covered just before a poll found the list; the poll's
    /// subscribers made the guide forget it while it was being stored.
    /// Uncovered, the ghost must still come back.
    func testATargetFoundAsThePanelIsCoveredStillShowsOnceUncovered() async throws {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (controller, _, _) = await openedPanel(macOS27_2_1, panel: panel, ghost: ghost, spotlight: FakeSpotlight())
        let guide = controller.guide
        let (window, icon) = iconInAWindow()
        guide.ghost.anchor.view = icon
        XCTAssertTrue(guide.dropGuide.isTracking)

        // Covered; the occlusion notification hasn't arrived when the poll lands.
        panel.showsToThePerson = false
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertFalse(guide.ghost.isRunning)
        XCTAssertFalse(guide.dropGuide.isTracking, "the ghost stopped asking")
        XCTAssertNil(guide.dropGuide.target, "forgotten, not overwritten by the poll")
        XCTAssertNil(guide.ghost.target, "the guide and the ghost agree")

        panel.showsToThePerson = true
        guide.ghost.recheck()
        XCTAssertTrue(guide.dropGuide.isTracking)
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertTrue(guide.ghost.isRunning, "back once uncovered")
        XCTAssertEqual(ghost.log.last, .start(iconCentre, CGPoint(x: 816, y: 786), relay))
        controller.window?.close()
        window.close()
    }

    /// SwiftUI can move the icon by moving a view above it: the icon's own view
    /// hears nothing, but the next poll sees where it is now.
    func testAnIconMovedByAViewAboveItIsFollowedOnTheNextPoll() async throws {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (controller, _, _) = await openedPanel(macOS27_2_1, panel: panel, ghost: ghost, spotlight: FakeSpotlight())
        let guide = controller.guide
        let window = NSWindow(
            contentRect: CGRect(x: 100, y: 200, width: 300, height: 300), styleMask: [.borderless],
            backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        let container = NSView(frame: CGRect(x: 0, y: 0, width: 200, height: 200))
        let icon = NSView(frame: CGRect(x: 10, y: 20, width: 48, height: 48))
        container.addSubview(icon)
        window.contentView?.addSubview(container)
        guide.ghost.anchor.view = icon
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertEqual(ghost.log.last, .start(iconCentre, CGPoint(x: 816, y: 786), relay))

        container.setFrameOrigin(CGPoint(x: 0, y: 30))
        XCTAssertEqual(ghost.log.count, 1, "nothing heard yet")
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertEqual(ghost.log.last, .start(CGPoint(x: 134, y: 274), CGPoint(x: 816, y: 786), relay))
        controller.window?.close()
        window.close()
    }

    /// A SwiftUI update of the icon makes the ghost look again where it is.
    func testASwiftUIUpdateOfTheIconRechecksTheStartPoint() async throws {
        let ghost = FakeGhost()
        // Held here: the guide holds its panel weakly.
        let panel = FakePanel()
        let guide = GhostDragGuide(panel: panel, ghost: ghost, osVersion: macOS27_2_1)
        guide.show(section())
        guide.targetChanged(DropTarget(frame: list, cornerRadius: 12))
        let hosting = NSHostingView(
            rootView: DraggableAppIcon(appURL: relay, destination: "the list", anchor: guide.anchor))
        hosting.frame = CGRect(x: 0, y: 0, width: 48, height: 48)
        let window = NSWindow(
            contentRect: CGRect(x: 100, y: 200, width: 48, height: 48), styleMask: [.borderless],
            backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        window.contentView = hosting
        hosting.layoutSubtreeIfNeeded()
        try await waitUntil { !ghost.log.isEmpty }
        XCTAssertEqual(ghost.log, [.start(CGPoint(x: 124, y: 224), CGPoint(x: 816, y: 786), relay)])

        // Moved with no word to the icon's view (no panel notifications here)…
        window.setFrameOrigin(CGPoint(x: 140, y: 200))
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(ghost.log.count, 1, "nothing heard yet")
        // …then SwiftUI updates the icon.
        hosting.rootView = DraggableAppIcon(appURL: relay, destination: "the list, again", anchor: guide.anchor)
        hosting.layoutSubtreeIfNeeded()
        try await waitUntil { ghost.log.count >= 2 }
        XCTAssertEqual(ghost.log.last, .start(CGPoint(x: 164, y: 224), CGPoint(x: 816, y: 786), relay))
        window.close()
    }

    // MARK: Looking for the target

    private final class LiftedPanel: DragLiftedPanel {
        var level: NSWindow.Level = .floating
    }

    /// System Settings' process ids, as a test changes them.
    @MainActor
    private final class PIDs {
        var current: Set<pid_t> = []
    }

    private func dropGuide(_ version: OperatingSystemVersion, pids: PIDs, panel: LiftedPanel) -> DropGuide {
        var environment = dropEnvironment(version)
        environment.settingsPIDs = { pids.current }
        return DropGuide(panel: panel, spotlight: FakeSpotlight(), environment: environment)
    }

    /// With System Settings not running, the lookups back off to once a
    /// second; once it runs again, they go back to ten a second.
    func testLookupsBackOffWhileSystemSettingsIsNotRunning() {
        let pids = PIDs()
        let panel = LiftedPanel()
        let guide = dropGuide(macOS27_2_1, pids: pids, panel: panel)
        guide.startTracking()
        XCTAssertEqual(guide.pollInterval, 1)
        XCTAssertEqual(GuideConstants.idleLookupInterval, 1)
        guide.apply(snapshot: [])
        XCTAssertEqual(guide.pollInterval, 1, "still not running")

        pids.current = [100]
        guide.apply(snapshot: [])
        XCTAssertEqual(guide.pollInterval, 0.1, "running, its window not up yet")
        guide.apply(snapshot: [settingsWindow])
        XCTAssertEqual(guide.target?.frame, list)
        XCTAssertEqual(guide.pollInterval, 0.1)

        // Quit: the next poll finds nothing, reads the ids again and backs off.
        pids.current = []
        guide.apply(snapshot: [])
        XCTAssertNil(guide.target)
        XCTAssertEqual(guide.pollInterval, 1)

        // A drag keeps its own fast rate.
        guide.dragBegan()
        XCTAssertEqual(guide.pollInterval, GuideConstants.dropTargetInterval)
        guide.dragEnded()
        guide.stopTracking()
        XCTAssertNil(guide.pollInterval)
    }

    /// The 27.3 steps' Open-panel watch backs off the same way.
    func testTheOpenPanelWatchBacksOffToo() {
        let pids = PIDs()
        let panel = LiftedPanel()
        let guide = dropGuide(macOS27_3, pids: pids, panel: panel)
        guide.startWatching()
        XCTAssertEqual(guide.pollInterval, 1)
        pids.current = [100]
        guide.apply(snapshot: [settingsWindow])
        XCTAssertEqual(guide.pollInterval, 0.1, "running, Open panel not up: keep looking quickly")
        guide.stopWatching()
    }

    func testInThePanelTheGhostStopsWhenTheRowTurnsOnOrThePanelCloses() async throws {
        let panel = FakePanel()
        let ghost = FakeGhost()
        let (controller, center, helper) = await openedPanel(
            macOS27_2_1, panel: panel, ghost: ghost, spotlight: FakeSpotlight())
        let guide = controller.guide
        let (window, icon) = iconInAWindow()
        guide.ghost.anchor.view = icon
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertTrue(guide.ghost.isRunning)

        helper.set(center.requirements[0].id, RequirementStatus(overall: .granted))
        await center.refresh()
        XCTAssertFalse(guide.ghost.isRunning, "the row is on")
        XCTAssertEqual(ghost.log.last, .stop)
        XCTAssertFalse(guide.dropGuide.isTracking)
        XCTAssertNil(guide.dropGuide.target)

        helper.set(center.requirements[0].id, RequirementStatus(overall: .notDetermined))
        await center.refresh()
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertTrue(guide.ghost.isRunning)
        controller.window?.close()
        XCTAssertFalse(guide.ghost.isRunning, "closing the panel stops it")
        XCTAssertFalse(guide.dropGuide.isTracking)
        // And it is done for good: nothing it hears afterwards brings it back.
        XCTAssertNil(guide.ghost.section)
        XCTAssertFalse(guide.ghost.wantsTarget)
        guide.ghost.targetChanged(DropTarget(frame: list, cornerRadius: 12))
        guide.ghost.recheck()
        XCTAssertFalse(guide.ghost.isRunning)
        window.close()
    }

    /// A panel that isn't showing has no ghost, and doesn't look for one.
    func testNoGhostWhileThePanelIsHidden() async throws {
        let panel = FakePanel()
        panel.showsToThePerson = false
        let ghost = FakeGhost()
        let (controller, _, _) = await openedPanel(macOS27_2_1, panel: panel, ghost: ghost, spotlight: FakeSpotlight())
        let guide = controller.guide
        XCTAssertNotNil(guide.ghost.section)
        XCTAssertFalse(guide.dropGuide.isTracking)
        XCTAssertNil(guide.dropGuide.pollInterval)
        XCTAssertTrue(ghost.log.isEmpty)
        controller.window?.close()
    }

    /// The real panel counts as showing only when it is on screen and not covered.
    func testTheRealPanelThatWasNeverShownDoesNotShow() throws {
        let center = PermissionCenter(
            requirements: [PermissionRequirement(.fullDiskAccess, reason: "r")], local: FakeSource(),
            asker: FakeAsker(), pollInterval: 60)
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: quietSidecar(), dropGuide: dropEnvironment(macOS27_2_1),
            spotlight: FakeSpotlight(), ghost: FakeGhost(), onClose: nil)
        let panel = try XCTUnwrap(controller.window as? PermissionsPanel)
        XCTAssertFalse(panel.showsToThePerson)
        controller.window?.close()
    }
}
