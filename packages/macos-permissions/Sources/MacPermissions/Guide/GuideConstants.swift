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
/// real Mac shows a reason not to.
enum GuideConstants {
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

    // MARK: Docking

    /// The longest the panel waits at home for an off-screen System Settings
    /// window to come back on screen. Past it the sidecar stops, so a closed
    /// window macOS keeps off screen while System Settings runs isn't polled for ever.
    static let parkedTimeout: TimeInterval = 10 * 60
}
