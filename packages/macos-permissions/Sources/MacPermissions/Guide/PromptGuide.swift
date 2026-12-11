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

/// What the permissions window shows around a dialog macOS puts up for a row.
/// `PermissionCenter.request` calls it on the main actor, before and after the ask.
@MainActor
protocol AskPresenting: AnyObject {
    /// macOS is about to ask for `requirement`.
    func willAsk(_ requirement: PermissionRequirement)
    /// The ask for `requirement` has ended: the person answered, or it gave up.
    func didAsk(_ requirement: PermissionRequirement)
}

/// What the prompt guide asks of the spotlight. `SpotlightPanel` in the app; a fake in tests.
@MainActor
protocol PromptSpotlightPresenting: AnyObject {
    /// Dims every screen in `screens` except `hole` (Cocoa coordinates), rings
    /// the hole, and draws `hint` (if any) under it. Fades in.
    func show(hole: CGRect, cornerRadius: CGFloat, hint: SpotlightHint?, on screens: [ScreenGeometry])
    /// Fades it out over `duration`, then takes it off every screen.
    func fadeOut(over duration: TimeInterval)
}

/// A line of text the spotlight draws on the dim.
struct SpotlightHint: Equatable, Sendable {
    var text: String
    /// Its top left corner, in Cocoa screen coordinates.
    var topLeft: CGPoint
}

/// Watches for mouse clicks anywhere, in this app or another. `LiveClickMonitor`
/// in the app; a fake in tests.
@MainActor
protocol ClickMonitoring: AnyObject {
    /// Calls `onClick` with each click's place, in Cocoa screen coordinates,
    /// until `stop`. A second `start` replaces the first.
    func start(_ onClick: @escaping @MainActor (CGPoint) -> Void)
    func stop()
}

/// Everything the prompt guide reads from or does to the system. Tests replace it.
struct PromptGuideEnvironment {
    /// The screens; the first is the primary one, where macOS shows banners.
    var screens: @MainActor () -> [ScreenGeometry] = {
        NSScreen.screens.map { ScreenGeometry(frame: $0.frame, visibleFrame: $0.visibleFrame) }
    }
    var osVersion: OperatingSystemVersion = ProcessInfo.processInfo.operatingSystemVersion
    /// Brings the app forward, so macOS credits the prompt to it and shows it now.
    var activateApp: @MainActor () -> Void = { NSApp.activate() }
    var clicks: @MainActor () -> any ClickMonitoring = { LiveClickMonitor() }

    static var live: PromptGuideEnvironment { PromptGuideEnvironment() }
}

/// For a local Notifications row: while macOS asks, dims every screen except
/// the corner where its banner appears, rings that corner, and says to choose
/// Options, then Allow. macOS draws the banner itself and doesn't say where,
/// so the place comes from its size by macOS version (`bannerRect`). The guide
/// goes when the ask ends, when the person clicks outside the ring, or when the
/// window closes.
@MainActor
final class PromptGuide: AskPresenting {
    // MARK: The numbers (Rex's; see the spec's "The notifications prompt guide")

    /// Every banner's corner radius, also used for the hole.
    static let cornerRadius: CGFloat = 18
    /// The hole is the banner grown by this much on every side.
    static let holeGrowth: CGFloat = 4
    /// What the hint says, and its font.
    static let hintText = "Click Options, then Allow"
    static let hintFontSize: CGFloat = 15
    /// The hint's left edge is this far right of the banner's.
    static let hintIndent: CGFloat = 4
    /// Its top is this far below the banner's bottom edge.
    static let hintDrop: CGFloat = 3 + 12
    /// The guide fades in and out over this long.
    static let fade: TimeInterval = 0.18

    /// Where macOS shows its notification banner: anchored to the top right of
    /// `visible` (the primary screen's visible frame, Cocoa coordinates) and
    /// inset by version. Below 26: 344 × 76, 16 pt from the right and 12.5 from
    /// the top. 26: 343 × 73, 16.5 and 16. 27 and later: 344 × 74, 17 and 12.
    /// `osMinor` doesn't change it on any version known so far.
    static func bannerRect(osMajor: Int, osMinor: Int, visible: CGRect) -> CGRect {
        let size: CGSize
        let right: CGFloat
        let top: CGFloat
        switch osMajor {
        case ..<26:
            (size, right, top) = (CGSize(width: 344, height: 76), 16, 12.5)
        case 26:
            (size, right, top) = (CGSize(width: 343, height: 73), 16.5, 16)
        default:
            (size, right, top) = (CGSize(width: 344, height: 74), 17, 12)
        }
        return CGRect(
            x: visible.maxX - right - size.width, y: visible.maxY - top - size.height,
            width: size.width, height: size.height)
    }

    /// The ringed hole over `banner`.
    static func holeRect(banner: CGRect) -> CGRect {
        banner.insetBy(dx: -holeGrowth, dy: -holeGrowth)
    }

    /// The hint under `banner`.
    static func hint(banner: CGRect) -> SpotlightHint {
        SpotlightHint(text: hintText, topLeft: CGPoint(x: banner.minX + hintIndent, y: banner.minY - hintDrop))
    }

    private let spotlight: any PromptSpotlightPresenting
    private let environment: PromptGuideEnvironment
    private var clicks: (any ClickMonitoring)?
    /// The ringed hole while the guide shows; nil otherwise.
    private(set) var hole: CGRect?
    var isShowing: Bool { hole != nil }

    init(spotlight: any PromptSpotlightPresenting, environment: PromptGuideEnvironment = .live) {
        self.spotlight = spotlight
        self.environment = environment
    }

    /// Only a local Notifications row's ask gets the guide: a helper's prompt
    /// is the helper's, shown wherever it is.
    static func guides(_ requirement: PermissionRequirement) -> Bool {
        guard requirement.permission == .notifications, case .local = requirement.origin else { return false }
        return true
    }

    func willAsk(_ requirement: PermissionRequirement) {
        guard Self.guides(requirement) else { return }
        environment.activateApp()
        show()
    }

    func didAsk(_ requirement: PermissionRequirement) {
        guard Self.guides(requirement) else { return }
        dismiss()
    }

    /// Dims around where the banner will be, and starts watching for a click outside it.
    func show() {
        let screens = environment.screens()
        guard let primary = screens.first else { return }
        let version = environment.osVersion
        let banner = Self.bannerRect(
            osMajor: version.majorVersion, osMinor: version.minorVersion, visible: primary.visibleFrame)
        let hole = Self.holeRect(banner: banner)
        self.hole = hole
        spotlight.show(hole: hole, cornerRadius: Self.cornerRadius, hint: Self.hint(banner: banner), on: screens)
        let clicks = clicks ?? environment.clicks()
        self.clicks = clicks
        clicks.start { [weak self] point in self?.clicked(at: point) }
    }

    /// A click inside the ring is on the banner, so the guide stays; outside it, the guide goes.
    func clicked(at point: CGPoint) {
        guard let hole, !hole.contains(point) else { return }
        dismiss()
    }

    /// Takes the guide away, if it shows.
    func dismiss() {
        guard isShowing else { return }
        hole = nil
        clicks?.stop()
        spotlight.fadeOut(over: Self.fade)
    }
}

/// Mouse-down monitors for this app's windows and every other app's. Global
/// monitors need no permission for mouse events.
@MainActor
final class LiveClickMonitor: ClickMonitoring {
    private var monitors: [Any] = []

    func start(_ onClick: @escaping @MainActor (CGPoint) -> Void) {
        stop()
        let mask: NSEvent.EventTypeMask = [.leftMouseDown, .rightMouseDown, .otherMouseDown]
        // Both handlers run on the main thread; the place is read there and then.
        let report: (NSEvent) -> Void = { _ in
            let point = NSEvent.mouseLocation
            Task { @MainActor in onClick(point) }
        }
        if let global = NSEvent.addGlobalMonitorForEvents(matching: mask, handler: report) { monitors.append(global) }
        if let local = NSEvent.addLocalMonitorForEvents(matching: mask, handler: { event in
            report(event)
            return event
        }) {
            monitors.append(local)
        }
    }

    func stop() {
        for monitor in monitors { NSEvent.removeMonitor(monitor) }
        monitors = []
    }
}
