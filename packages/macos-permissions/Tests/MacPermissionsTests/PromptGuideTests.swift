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
import Foundation
import XCTest

@testable import MacPermissions

/// A prompt spotlight that records what it was asked to do.
@MainActor
final class FakePromptSpotlight: PromptSpotlightPresenting {
    enum Call: Equatable {
        case show(CGRect, cornerRadius: CGFloat, hint: SpotlightHint?, screens: Int)
        case fadeOut(TimeInterval)
    }

    var log: [Call] = []

    func show(hole: CGRect, cornerRadius: CGFloat, hint: SpotlightHint?, on screens: [ScreenGeometry]) {
        log.append(.show(hole, cornerRadius: cornerRadius, hint: hint, screens: screens.count))
    }

    func fadeOut(over duration: TimeInterval) {
        log.append(.fadeOut(duration))
    }
}

/// A click monitor the test clicks through by hand.
@MainActor
final class FakeClicks: ClickMonitoring {
    private var onClick: (@MainActor (CGPoint) -> Void)?
    private(set) var starts = 0
    private(set) var stops = 0
    var isWatching: Bool { onClick != nil }

    func start(_ onClick: @escaping @MainActor (CGPoint) -> Void) {
        starts += 1
        self.onClick = onClick
    }

    func stop() {
        stops += 1
        onClick = nil
    }

    func click(at point: CGPoint) { onClick?(point) }
}

/// An asker whose notifications ask waits until the test answers for the
/// person. Every other ask returns at once.
private final class PromptAsker: PermissionAsker, @unchecked Sendable {
    private let lock = NSLock()
    private var gate: CheckedContinuation<Void, Never>?
    private var askedIDs: [String] = []

    var isWaiting: Bool { lock.withLock { gate != nil } }
    var asked: [String] { lock.withLock { askedIDs } }

    func answer() {
        let continuation = lock.withLock { () -> CheckedContinuation<Void, Never>? in
            defer { gate = nil }
            return gate
        }
        continuation?.resume()
    }

    func ask(_ requirement: PermissionRequirement) async {
        lock.withLock { askedIDs.append(requirement.id) }
        guard requirement.permission == .notifications else { return }
        await withCheckedContinuation { continuation in lock.withLock { gate = continuation } }
    }

    func openSettings(_ permission: MacPermission) {}
}

/// Records the center's calls around an ask.
@MainActor
private final class RecordingPresenter: AskPresenting {
    var log: [String] = []
    func willAsk(_ requirement: PermissionRequirement) { log.append("will \(requirement.id)") }
    func didAsk(_ requirement: PermissionRequirement) { log.append("did \(requirement.id)") }
}

@MainActor
final class PromptGuideTests: XCTestCase {
    /// A primary screen with the menu bar taking 25 pt off the top, and a second screen to its left.
    private let primary = ScreenGeometry(
        frame: CGRect(x: 0, y: 0, width: 1512, height: 982), visibleFrame: CGRect(x: 0, y: 0, width: 1512, height: 957))
    private let second = ScreenGeometry(
        frame: CGRect(x: -1920, y: 0, width: 1920, height: 1080),
        visibleFrame: CGRect(x: -1920, y: 0, width: 1920, height: 1055))
    private let notifications = PermissionRequirement(.notifications, reason: "r")

    // MARK: The banner rectangle

    func testTheBannerBelowMacOS26() {
        let visible = CGRect(x: 0, y: 0, width: 1512, height: 957)
        for (major, minor) in [(14, 0), (15, 7), (25, 9)] {
            XCTAssertEqual(
                PromptGuide.bannerRect(osMajor: major, osMinor: minor, visible: visible),
                CGRect(x: 1512 - 16 - 344, y: 957 - 12.5 - 76, width: 344, height: 76), "\(major).\(minor)")
        }
    }

    func testTheBannerOnMacOS26() {
        let visible = CGRect(x: 0, y: 0, width: 1512, height: 957)
        for minor in [0, 4] {
            XCTAssertEqual(
                PromptGuide.bannerRect(osMajor: 26, osMinor: minor, visible: visible),
                CGRect(x: 1512 - 16.5 - 343, y: 957 - 16 - 73, width: 343, height: 73), "26.\(minor)")
        }
    }

    func testTheBannerOnMacOS27AndLater() {
        let visible = CGRect(x: 0, y: 0, width: 1512, height: 957)
        for (major, minor) in [(27, 0), (27, 2), (27, 3), (28, 0)] {
            XCTAssertEqual(
                PromptGuide.bannerRect(osMajor: major, osMinor: minor, visible: visible),
                CGRect(x: 1512 - 17 - 344, y: 957 - 12 - 74, width: 344, height: 74), "\(major).\(minor)")
        }
    }

    /// It hangs from the visible frame's top right corner, wherever that is.
    func testTheBannerIsAnchoredToTheVisibleTopRight() {
        let visible = CGRect(x: 100, y: 40, width: 1000, height: 700)
        let banner = PromptGuide.bannerRect(osMajor: 27, osMinor: 2, visible: visible)
        XCTAssertEqual(banner.maxX, visible.maxX - 17)
        XCTAssertEqual(banner.maxY, visible.maxY - 12)
    }

    func testTheHoleIsTheBannerGrownByFourWithRadius18() {
        XCTAssertEqual(PromptGuide.cornerRadius, 18)
        XCTAssertEqual(PromptGuide.holeGrowth, 4)
        let banner = CGRect(x: 1151, y: 871, width: 344, height: 74)
        XCTAssertEqual(PromptGuide.holeRect(banner: banner), CGRect(x: 1147, y: 867, width: 352, height: 82))
    }

    /// The numbers live in `GuideConstants`; the prompt guide's and the
    /// panel's short names are the same values.
    func testThePromptAndPanelNumbersLiveInGuideConstants() {
        XCTAssertEqual(PromptGuide.cornerRadius, GuideConstants.promptCornerRadius)
        XCTAssertEqual(PromptGuide.holeGrowth, GuideConstants.promptHoleGrowth)
        XCTAssertEqual(PromptGuide.hintFontSize, GuideConstants.promptHintFontSize)
        XCTAssertEqual(PromptGuide.hintIndent, GuideConstants.promptHintIndent)
        XCTAssertEqual(PromptGuide.hintDrop, GuideConstants.promptHintDrop)
        XCTAssertEqual(PromptGuide.fade, GuideConstants.promptFade)
        XCTAssertEqual(PanelSizing.screenMargin, GuideConstants.panelScreenMargin)
        XCTAssertEqual(GuideConstants.bannerPlacement(osMajor: 15), GuideConstants.bannerBefore26)
        XCTAssertEqual(GuideConstants.bannerPlacement(osMajor: 26), GuideConstants.banner26)
        XCTAssertEqual(GuideConstants.bannerPlacement(osMajor: 27), GuideConstants.banner27)
        XCTAssertEqual(GuideConstants.bannerPlacement(osMajor: 28), GuideConstants.banner27)
        XCTAssertEqual(GuideConstants.banner27.size, CGSize(width: 344, height: 74))
    }

    func testTheHintSitsUnderTheBanner() {
        let banner = CGRect(x: 1151, y: 871, width: 344, height: 74)
        let hint = PromptGuide.hint(banner: banner)
        XCTAssertEqual(hint.text, "Click Options, then Allow")
        XCTAssertEqual(hint.topLeft, CGPoint(x: 1155, y: 871 - 15))
        XCTAssertEqual(PromptGuide.hintFontSize, 15)
        XCTAssertEqual(PromptGuide.fade, 0.18)
    }

    func testTheHintFrameIsInTheScreensPanelCoordinates() {
        let hint = SpotlightHint(text: "x", topLeft: CGPoint(x: 1155, y: 856))
        XCTAssertEqual(
            SpotlightGeometry.hintFrame(hint, size: CGSize(width: 200, height: 18), on: primary),
            CGRect(x: 1155, y: 838, width: 200, height: 18))
        let offset = ScreenGeometry(frame: CGRect(x: 1512, y: 100, width: 800, height: 600), visibleFrame: .zero)
        XCTAssertEqual(
            SpotlightGeometry.hintFrame(hint, size: CGSize(width: 200, height: 18), on: offset),
            CGRect(x: -357, y: 738, width: 200, height: 18))
    }

    // MARK: The guide

    private func makeGuide(
        version: OperatingSystemVersion = OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 1)
    ) -> (PromptGuide, FakePromptSpotlight, FakeClicks, () -> [String]) {
        let spotlight = FakePromptSpotlight()
        let clicks = FakeClicks()
        var events: [String] = []
        var environment = PromptGuideEnvironment()
        let screens = [primary, second]
        environment.screens = { screens }
        environment.osVersion = version
        environment.activateApp = { events.append("activate") }
        environment.clicks = { clicks }
        let guide = PromptGuide(spotlight: spotlight, environment: environment)
        return (guide, spotlight, clicks, { events })
    }

    func testAskingForNotificationsBringsTheAppForwardAndDimsAroundTheBanner() {
        let (guide, spotlight, clicks, events) = makeGuide()

        guide.willAsk(notifications)

        XCTAssertEqual(events(), ["activate"])
        let banner = CGRect(x: 1512 - 17 - 344, y: 957 - 12 - 74, width: 344, height: 74)
        XCTAssertEqual(
            spotlight.log,
            [
                .show(
                    banner.insetBy(dx: -4, dy: -4), cornerRadius: 18, hint: PromptGuide.hint(banner: banner),
                    screens: 2)
            ])
        XCTAssertTrue(guide.isShowing)
        XCTAssertTrue(clicks.isWatching)
    }

    func testTheBannerFollowsTheInjectedVersion() {
        let (guide, spotlight, _, _) = makeGuide(
            version: OperatingSystemVersion(majorVersion: 26, minorVersion: 1, patchVersion: 0))
        guide.willAsk(notifications)
        let banner = CGRect(x: 1512 - 16.5 - 343, y: 957 - 16 - 73, width: 343, height: 73)
        XCTAssertEqual(guide.hole, banner.insetBy(dx: -4, dy: -4))
        XCTAssertEqual(spotlight.log.count, 1)
    }

    func testTheGuideGoesWhenTheAskEnds() {
        let (guide, spotlight, clicks, _) = makeGuide()
        guide.willAsk(notifications)

        guide.didAsk(notifications)

        XCTAssertFalse(guide.isShowing)
        XCTAssertEqual(spotlight.log.last, .fadeOut(0.18))
        XCTAssertFalse(clicks.isWatching)
    }

    func testAClickInsideTheRingKeepsTheGuideAndOneOutsideRemovesIt() throws {
        let (guide, spotlight, clicks, _) = makeGuide()
        guide.willAsk(notifications)
        let hole = try XCTUnwrap(guide.hole)

        clicks.click(at: CGPoint(x: hole.midX, y: hole.midY))
        XCTAssertTrue(guide.isShowing, "a click on the banner is the person answering")
        XCTAssertEqual(spotlight.log.count, 1)

        clicks.click(at: CGPoint(x: hole.minX - 1, y: hole.midY))
        XCTAssertFalse(guide.isShowing)
        XCTAssertEqual(spotlight.log.last, .fadeOut(0.18))
        XCTAssertFalse(clicks.isWatching)

        // The ask's end after that takes nothing away twice.
        guide.didAsk(notifications)
        XCTAssertEqual(spotlight.log.filter { $0 == .fadeOut(0.18) }.count, 1)
    }

    func testOnlyALocalNotificationsAskIsGuided() {
        let (guide, spotlight, _, events) = makeGuide()
        guide.willAsk(PermissionRequirement(.camera, reason: "r"))
        guide.willAsk(PermissionRequirement(.notifications, reason: "r", origin: .helper(appURL: nil)))
        XCTAssertEqual(spotlight.log, [])
        XCTAssertEqual(events(), [])
        XCTAssertFalse(guide.isShowing)
    }

    func testNoScreensShowsNothing() {
        let spotlight = FakePromptSpotlight()
        var environment = PromptGuideEnvironment()
        environment.screens = { [] }
        environment.activateApp = {}
        environment.clicks = { FakeClicks() }
        let guide = PromptGuide(spotlight: spotlight, environment: environment)
        guide.willAsk(notifications)
        XCTAssertFalse(guide.isShowing)
        XCTAssertEqual(spotlight.log, [])
    }

    // MARK: The center

    func testTheCenterWrapsANotificationsAskInThePresenter() async throws {
        let asker = PromptAsker()
        let center = PermissionCenter(
            requirements: [notifications], local: FakeSource(), asker: asker, pollInterval: 60)
        let presenter = RecordingPresenter()
        center.askPresenter = presenter

        let request = Task { await center.request("notifications") }
        try await waitUntil { asker.isWaiting }
        XCTAssertEqual(presenter.log, ["will notifications"], "shown before macOS asks, kept while it does")

        asker.answer()
        await request.value
        XCTAssertEqual(presenter.log, ["will notifications", "did notifications"])
    }

    func testAnAnsweredNotificationsRowOrAnotherRowIsNotGuided() async {
        let camera = PermissionRequirement(.camera, reason: "r")
        let asker = PromptAsker()
        let center = PermissionCenter(
            requirements: [notifications, camera],
            local: FakeSource([
                "notifications": RequirementStatus(overall: .denied), "camera": RequirementStatus(overall: .denied),
            ]),
            asker: asker, pollInterval: 60)
        await center.refresh()
        let presenter = RecordingPresenter()
        center.askPresenter = presenter

        await center.request("camera")
        let request = Task { await center.request("notifications") }
        try? await waitUntil { asker.isWaiting }
        asker.answer()
        await request.value

        XCTAssertEqual(asker.asked, ["camera", "notifications"])
        XCTAssertEqual(presenter.log, [], "macOS doesn't ask again once answered, so nothing to point at")
    }

    // MARK: The window

    func testTheWindowGuidesTheNotificationsAskAndTearsDownOnClose() async throws {
        let saved = PermissionsWindowController.bringToFront
        var broughtForward = 0
        PermissionsWindowController.bringToFront = { _ in broughtForward += 1 }
        defer { PermissionsWindowController.bringToFront = saved }

        let asker = PromptAsker()
        // Still not asked after the first ask, as if the person clicked outside the banner and it went.
        let center = PermissionCenter(
            requirements: [notifications], local: FakeSource(["notifications": RequirementStatus(overall: .notDetermined)]),
            asker: asker, pollInterval: 60)
        let spotlight = FakePromptSpotlight()
        let clicks = FakeClicks()
        var environment = PromptGuideEnvironment()
        let screens = [primary]
        environment.screens = { screens }
        var activations = 0
        environment.activateApp = { activations += 1 }
        environment.clicks = { clicks }
        var sidecar = SidecarEnvironment()
        sidecar.windows = FakeWindowList()
        sidecar.settingsPIDs = { [] }
        sidecar.schedulesPolls = false
        var dropGuide = DropGuideEnvironment()
        dropGuide.windows = FakeWindowList()
        dropGuide.settingsPIDs = { [] }
        dropGuide.schedulesPolls = false
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: sidecar, dropGuide: dropGuide, spotlight: FakeSpotlight(),
            promptGuide: environment, promptSpotlight: spotlight, onClose: nil)
        XCTAssertTrue(center.askPresenter === controller.promptGuide)

        let request = Task { await center.request("notifications") }
        try await waitUntil { asker.isWaiting }
        XCTAssertEqual(activations, 1)
        XCTAssertEqual(broughtForward, 1, "the panel comes forward with the app")
        XCTAssertTrue(controller.promptGuide.isShowing)
        XCTAssertEqual(spotlight.log.count, 1)

        asker.answer()
        await request.value
        XCTAssertFalse(controller.promptGuide.isShowing, "gone once the person answered")

        // Asked again and the window closes mid-ask: the guide goes with it.
        let again = Task { await center.request("notifications") }
        try await waitUntil { asker.isWaiting }
        XCTAssertTrue(controller.promptGuide.isShowing)
        controller.window?.close()
        XCTAssertFalse(controller.promptGuide.isShowing)
        XCTAssertNil(center.askPresenter)
        asker.answer()
        await again.value
    }
}
