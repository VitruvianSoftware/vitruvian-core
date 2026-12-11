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

/// The guidance's numbers, in one place so a test can pin each one. They are
/// Rex's (see the spec's "Rex-style guidance"); keep them unless a test on a
/// real Mac shows a reason not to. The types that use them keep their own
/// short names (`Coverage.inset`, `SidecarEngine.grace`, …) as aliases.
enum GuideConstants {
    // MARK: Finding System Settings

    /// System Settings' main window sits on the normal layer.
    static let settingsMainLayer = 0
    /// Windows this faint or fainter don't count: they are fading in or out.
    static let minimumWindowAlpha = 0.05
    /// Smaller windows are sheets, popovers and the like, not the main window.
    static let minimumWindowSize = CGSize(width: 300, height: 200)
    /// System Settings' sidebar, left of the pane.
    static let settingsSidebarWidth: CGFloat = 232
    /// Its toolbar, above the pane.
    static let settingsToolbarHeight: CGFloat = 52
    /// Kept clear of the pane's edges: the pane less this is the list area.
    static let settingsPaneInset: CGFloat = 12

    // MARK: Docking

    /// While joining: how often to look, and how long before giving up.
    static let settlePollInterval: TimeInterval = 0.1
    static let settleTimeout: TimeInterval = 6
    /// The space between the panel and the window it docks beside.
    static let dockGap: CGFloat = 16
    /// Moving in beside a window (and going home), and keeping up with one.
    static let dockInDuration: TimeInterval = 0.35
    static let followDuration: TimeInterval = 0.25
    /// How often to poll while following.
    static let followInterval: TimeInterval = 1.0 / 30
    /// How often to look for System Settings coming back while it is off screen.
    static let parkedInterval: TimeInterval = 0.1
    /// The longest the panel waits at home for an off-screen System Settings
    /// window to come back on screen. Past it the sidecar stops, so a closed
    /// window macOS keeps off screen while System Settings runs isn't polled for ever.
    static let parkedTimeout: TimeInterval = 10 * 60
    /// After each of our own moves, how long the panel's frame isn't taken as
    /// the person's doing (our animations are still running).
    static let moveGrace: TimeInterval = 2
    /// Frames this close count as the same: window frames land on whole pixels.
    static let frameTolerance: CGFloat = 1
    /// Points per side of the grid that measures how covered System Settings is.
    static let coverageGridSize = 12
    /// At this covered fraction or more, the panel hides.
    static let coverageHiddenThreshold = 0.6

    /// Kept free of the permissions panel on its screen, above and below together.
    static let panelScreenMargin: CGFloat = 40

    // MARK: The drag section

    /// The permissions granted by adding the app to a list in System Settings,
    /// in the order the guidance treats them.
    static let dragPermissions: [MacPermission] = [.fullDiskAccess, .screenRecording, .accessibility]
    /// How far the pointer moves, in points, before pressing the icon becomes a drag.
    static let dragThreshold: CGFloat = 4
    /// The icon's size in the drag section.
    static let dragIconSize: CGFloat = 48
    /// From this version, System Settings' "+" opens an Open panel to drag the
    /// app into; before it, the app is dragged straight into the list.
    static let openPanelVersion = OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0)

    /// Whether `version` adds apps through the Open panel.
    static func usesOpenPanel(_ version: OperatingSystemVersion) -> Bool {
        (version.majorVersion, version.minorVersion, version.patchVersion)
            >= (openPanelVersion.majorVersion, openPanelVersion.minorVersion, openPanelVersion.patchVersion)
    }

    // MARK: The spotlight

    /// While a drag runs, the permissions panel goes this many levels up, above the spotlight.
    static let dragLevelRaise = 2
    /// The spotlight's level: above the permissions panel at rest (floating),
    /// below it while it is raised, and below modal panels (the Open panel).
    static let spotlightLevel = NSWindow.Level(rawValue: NSWindow.Level.floating.rawValue + 1)
    /// How dark the spotlight makes everything but the drop target (black, this opaque).
    static let spotlightDim: CGFloat = 0.5
    /// The bright ring around the hole: its width and opacity.
    static let ringWidth: CGFloat = 2
    static let ringOpacity: Float = 0.55
    /// The hole's corner radius over System Settings' list, and over the Open panel.
    static let listHoleCornerRadius: CGFloat = 12
    static let openPanelHoleCornerRadius: CGFloat = 14
    /// The spotlight fades in over this long.
    static let spotlightFadeIn: TimeInterval = 0.18
    /// How often the hole is moved to where the drop target is now.
    static let dropTargetInterval: TimeInterval = 1.0 / 30
    /// How often to look for the Open panel while the 27.3 steps show and no
    /// drag runs, and for the drop target while the ghost drag wants one.
    static let openPanelWatchInterval: TimeInterval = 0.1
    /// How often to look instead while System Settings isn't running and there is no target:
    /// nothing will turn up soon, so the lookups back off.
    static let idleLookupInterval: TimeInterval = 1

    // MARK: The ghost drag

    /// The see-through copy of the app's icon that shows where to drop it: its size and opacity.
    static let ghostIconSize: CGFloat = 96
    static let ghostIconOpacity: Double = 0.55
    /// Before macOS 27.3 the ghost lands in the list no lower than its centre,
    /// and no lower than this far below its top, whichever is higher.
    static let ghostEndBelowListTop: CGFloat = 130
    /// The curve's control point rises above the higher end by this share of the straight-line distance…
    static let ghostArcLift: CGFloat = 0.25
    /// …but stays this far, plus half the icon, below the top of the screen's visible frame.
    static let ghostTopMargin: CGFloat = 16
    /// The overlay covers squares this wide around the start, control and end
    /// points: the icon at its lifted size, with room for the spring's overshoot.
    /// Ours, not Rex's: the findings don't give the squares' size.
    static let ghostSquareSide: CGFloat = 120
    /// The overlay sits just above modal panels, so it shows over the Open panel "+" opens.
    static let ghostLevel = NSWindow.Level(rawValue: NSWindow.Level.modalPanel.rawValue + 1)

    /// One loop of the animation. Every track lasts this long, so they stay in step.
    static let ghostCycle: TimeInterval = 3.65
    /// Opacity: in, held, out, held hidden.
    static let ghostFadeIn: TimeInterval = 0.2
    static let ghostShownHold: TimeInterval = 1.95
    static let ghostFadeOut: TimeInterval = 0.3
    static let ghostHiddenHold: TimeInterval = 1.2
    /// Progress along the path: a wait, the flight, a pause at the drop spot,
    /// and the trip back to the start while hidden.
    static let ghostFlightDelay: TimeInterval = 0.15
    static let ghostFlight: TimeInterval = 2.0
    static let ghostLandedHold: TimeInterval = 0.3
    static let ghostReturn: TimeInterval = 1.2
    /// The flight's slow-start, soft-landing curve: a cubic bezier's two control points.
    static let ghostFlightCurveStart = CGPoint(x: 0.45, y: 0)
    static let ghostFlightCurveEnd = CGPoint(x: 0.15, y: 1)
    /// Scale: picked up (a spring to this size), set down again, held.
    static let ghostPickUpScale: Double = 1.08
    static let ghostPickUp: TimeInterval = 0.15
    static let ghostSetDown: TimeInterval = 2.0
    static let ghostRestHold: TimeInterval = 1.5
    /// The pick-up spring: its duration and bounce.
    static let ghostPickUpSpringDuration: TimeInterval = 0.5
    static let ghostPickUpSpringBounce: Double = 0.15
    /// A drag that ends with the row still not on (cancelled, or dropped where
    /// it didn't take) brings the ghost back this long after it ends.
    static let ghostRearmDelay: TimeInterval = 2

    // MARK: The notifications prompt guide (see the spec's "The notifications prompt guide")

    /// Every notification banner's corner radius, also used for the hole.
    static let promptCornerRadius: CGFloat = 18
    /// The hole is the banner grown by this much on every side.
    static let promptHoleGrowth: CGFloat = 4
    /// The hint's font size.
    static let promptHintFontSize: CGFloat = 15
    /// The hint's left edge is this far right of the banner's.
    static let promptHintIndent: CGFloat = 4
    /// The hint's top is this far below the banner's bottom edge.
    static let promptHintDrop: CGFloat = 3 + 12
    /// The prompt guide fades in and out over this long.
    static let promptFade: TimeInterval = 0.18

    /// Where macOS puts its notification banner: its size, and how far it sits
    /// from the right and top edges of the primary screen's visible frame.
    struct BannerPlacement: Equatable, Sendable {
        var size: CGSize
        var right: CGFloat
        var top: CGFloat
    }

    /// Below macOS 26: 344 × 76, 16 pt from the right and 12.5 from the top.
    static let bannerBefore26 = BannerPlacement(size: CGSize(width: 344, height: 76), right: 16, top: 12.5)
    /// macOS 26: 343 × 73, 16.5 and 16.
    static let banner26 = BannerPlacement(size: CGSize(width: 343, height: 73), right: 16.5, top: 16)
    /// macOS 27 and later: 344 × 74, 17 and 12.
    static let banner27 = BannerPlacement(size: CGSize(width: 344, height: 74), right: 17, top: 12)

    /// The banner's placement on macOS `osMajor`. The minor version doesn't
    /// change it on any version known so far.
    static func bannerPlacement(osMajor: Int) -> BannerPlacement {
        switch osMajor {
        case ..<26: bannerBefore26
        case 26: banner26
        default: banner27
        }
    }
}
