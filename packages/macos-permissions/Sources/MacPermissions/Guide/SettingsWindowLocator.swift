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
import CoreGraphics

/// One window as the window server lists it. Only the fields that need no
/// permission: never the window's name or its owner's name, which need Screen
/// Recording.
struct WindowInfo: Sendable, Equatable {
    var number: Int
    var pid: pid_t
    /// Quartz coordinates: origin at the primary screen's top left, y grows down.
    var bounds: CGRect
    var layer: Int
    var alpha: Double
    var isOnScreen: Bool

    /// One entry of `CGWindowListCopyWindowInfo`. Nil when it lacks a number,
    /// an owner or bounds. A missing alpha reads as 1, a missing layer as 0.
    init?(entry: [String: Any]) {
        guard let number = (entry[kCGWindowNumber as String] as? NSNumber)?.intValue,
            let pid = (entry[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value,
            let boundsEntry = entry[kCGWindowBounds as String] as? NSDictionary,
            let bounds = CGRect(dictionaryRepresentation: boundsEntry as CFDictionary)
        else { return nil }
        self.init(
            number: number, pid: pid, bounds: bounds,
            layer: (entry[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0,
            alpha: (entry[kCGWindowAlpha as String] as? NSNumber)?.doubleValue ?? 1,
            isOnScreen: (entry[kCGWindowIsOnscreen as String] as? NSNumber)?.boolValue ?? false)
    }

    init(number: Int, pid: pid_t, bounds: CGRect, layer: Int = 0, alpha: Double = 1, isOnScreen: Bool = true) {
        self.number = number
        self.pid = pid
        self.bounds = bounds
        self.layer = layer
        self.alpha = alpha
        self.isOnScreen = isOnScreen
    }
}

/// Where the window list comes from. Tests pass a fake one.
protocol WindowListSource: Sendable {
    /// The windows on screen now, front to back.
    func snapshot() -> [WindowInfo]
    /// `pids`' windows that aren't on screen: minimised, or on another Space.
    /// Read only when System Settings' main window isn't on screen, since the
    /// full list is much longer.
    func offScreenWindows(of pids: Set<pid_t>) -> [WindowInfo]
}

extension WindowListSource {
    func offScreenWindows(of pids: Set<pid_t>) -> [WindowInfo] { [] }
}

/// The window server's list, with no desktop elements. Needs no permission:
/// it reads only `WindowInfo`'s fields.
struct LiveWindowListSource: WindowListSource {
    func snapshot() -> [WindowInfo] {
        // Every window in this list is on screen, whether or not its entry says so.
        Self.list([.optionOnScreenOnly, .excludeDesktopElements]).map {
            var window = $0
            window.isOnScreen = true
            return window
        }
    }

    func offScreenWindows(of pids: Set<pid_t>) -> [WindowInfo] {
        Self.list([.optionAll, .excludeDesktopElements]).filter { pids.contains($0.pid) && !$0.isOnScreen }
    }

    private static func list(_ options: CGWindowListOption) -> [WindowInfo] {
        guard let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else { return [] }
        return list.compactMap(WindowInfo.init(entry:))
    }
}

/// Finds System Settings' window (or the Open panel its "+" button shows) in
/// a window list, with no Accessibility API.
enum SettingsWindowLocator {
    static let bundleID = "com.apple.systempreferences"
    /// System Settings' main window sits on the normal layer.
    static let mainLayer = 0
    /// Windows this faint or fainter don't count: they are fading in or out.
    static let minimumAlpha = 0.05
    /// Smaller windows are sheets, popovers and the like, not the main window.
    static let minimumSize = CGSize(width: 300, height: 200)

    /// The layer of the Open panel that "+" shows (the modal-panel level).
    static var openPanelLayer: Int { Int(CGWindowLevelForKey(.modalPanelWindow)) }

    /// System Settings' process ids, from the running apps.
    @MainActor
    static func runningSettingsPIDs() -> Set<pid_t> {
        Set(NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).map(\.processIdentifier))
    }

    /// The largest window of `pids` on `layer` that is visible enough and big
    /// enough, and has `knownNumber` when one is given. Of two the same size,
    /// the one nearer the front.
    static func find(in windows: [WindowInfo], pids: Set<pid_t>, layer: Int, knownNumber: Int? = nil) -> WindowInfo? {
        windows
            .filter {
                pids.contains($0.pid) && $0.layer == layer && $0.alpha > minimumAlpha
                    && $0.bounds.width >= minimumSize.width && $0.bounds.height >= minimumSize.height
                    && (knownNumber == nil || $0.number == knownNumber)
            }
            .max { $0.bounds.width * $0.bounds.height < $1.bounds.width * $1.bounds.height }
    }

    /// A Quartz rectangle (origin top left) in Cocoa coordinates (origin bottom
    /// left), given the primary screen's height. The flip is its own inverse.
    static func cocoaFrame(_ quartz: CGRect, primaryHeight: CGFloat) -> CGRect {
        CGRect(x: quartz.minX, y: primaryHeight - quartz.maxY, width: quartz.width, height: quartz.height)
    }
}
