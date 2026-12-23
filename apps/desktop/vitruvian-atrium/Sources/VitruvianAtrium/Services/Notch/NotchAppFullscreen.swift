// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import CoreGraphics

/// Full screen an app draws on its own, without a macOS full-screen Space.
/// Games built on GLFW or SDL raise one borderless window over the menu bar
/// on the current desktop, so Space queries never report them. Apps like VLC
/// fill the display with a normal-level window and hide the menu bar themselves.
package enum NotchAppFullscreen {
    package struct WindowInfo: Equatable {
        package let number: CGWindowID
        package let ownerPID: pid_t
        package let layer: Int
        package let alpha: Double
        package let bounds: CGRect

        // Spelled out because a memberwise initializer never leaves its module.
        package init(number: CGWindowID, ownerPID: pid_t, layer: Int, alpha: Double, bounds: CGRect) {
            self.number = number
            self.ownerPID = ownerPID
            self.layer = layer
            self.alpha = alpha
            self.bounds = bounds
        }
    }

    /// Displays an app covers with its own full screen, judged per display.
    /// `windows` run front to back. The app in front on a display owns its
    /// topmost visible level 0 window, so a window of another app, or one
    /// the Dock raises over the display, never counts. That app covers the
    /// display with a window raised above normal windows (the frontmost app
    /// counts even with no level 0 window at all, as games), or with a level 0
    /// window it hid the menu bar for. A zoomed window under a menu bar the
    /// user auto-hides keeps the island. Only the frontmost app sets the
    /// presentation options, so a level 0 window is confirmed while its app
    /// is frontmost and stays so, by window number, while it still fills
    /// the display, even behind another window. The frontmost app's leading
    /// normal window rechecks the menu bar; its other windows keep their
    /// confirmation when focus moves to another display. Returns the covered
    /// displays and confirmed set.
    package static func coveredDisplays(windows: [WindowInfo], frontmostPID: pid_t?, ownPID: pid_t,
                                displays: [CGDirectDisplayID: CGRect], menuBarHidden: Bool,
                                confirmed: Set<CGWindowID>)
        -> (displays: Set<CGDirectDisplayID>, confirmed: Set<CGWindowID>) {
        var covered = Set<CGDirectDisplayID>(), kept = Set<CGWindowID>()
        let frontmostWindow = windows.first(where: {
            $0.layer == 0 && $0.alpha > 0 && $0.ownerPID == frontmostPID
        })?.number
        for (id, frame) in displays {
            let front = windows.first(where: {
                $0.layer == 0 && $0.alpha > 0 && $0.ownerPID != ownPID && !$0.bounds.intersection(frame).isEmpty
            })?.ownerPID
            for window in windows where window.alpha > 0 && window.ownerPID != ownPID
                && covers(window.bounds, frame) {
                if window.layer > 0 {
                    if window.ownerPID == front || window.ownerPID == frontmostPID { covered.insert(id) }
                } else if window.layer == 0,
                          (window.ownerPID == frontmostPID && menuBarHidden)
                            || (confirmed.contains(window.number) && window.number != frontmostWindow) {
                    kept.insert(window.number)
                    if window.ownerPID == front { covered.insert(id) }
                }
            }
        }
        return (covered, kept)
    }

    /// Allows a point of rounding on each edge.
    package static func covers(_ window: CGRect, _ display: CGRect) -> Bool {
        guard !display.isEmpty else { return false }
        return window.insetBy(dx: -1, dy: -1).contains(display)
    }

    /// Level 0 windows confirmed as full screen by an earlier read. Read and
    /// written on the main thread only, which its isolation states.
    @MainActor private static var confirmed = Set<CGWindowID>()

    /// Reads the windows on screen, front to back. The presentation options
    /// are the frontmost app's, as it sets them itself. On the main actor,
    /// which the presentation options and the confirmed set both ask for.
    @MainActor package static func coveredDisplays() -> Set<CGDirectDisplayID> {
        let ownPID = ProcessInfo.processInfo.processIdentifier
        guard let windows = onScreenWindows() else { return [] }
        let menuBarHidden = !NSApp.currentSystemPresentationOptions
            .intersection([.autoHideMenuBar, .hideMenuBar]).isEmpty
        let result = coveredDisplays(windows: windows,
                                     frontmostPID: NSWorkspace.shared.frontmostApplication?.processIdentifier,
                                     ownPID: ownPID, displays: activeDisplays(), menuBarHidden: menuBarHidden,
                                     confirmed: confirmed)
        confirmed = result.confirmed
        return result.displays
    }

    /// Reads a `CGWindowListCopyWindowInfo` array directly via CoreFoundation to
    /// avoid bridging every window dictionary into Swift collections.
    package static func parseWindows(from list: CFArray, ownerPID: pid_t? = nil) -> [WindowInfo] {
        let count = CFArrayGetCount(list)
        guard count > 0 else { return [] }
        var result: [WindowInfo] = []
        result.reserveCapacity(count)
        let pidKey = Unmanaged.passUnretained(kCGWindowOwnerPID).toOpaque()
        let numberKey = Unmanaged.passUnretained(kCGWindowNumber).toOpaque()
        let layerKey = Unmanaged.passUnretained(kCGWindowLayer).toOpaque()
        let boundsKey = Unmanaged.passUnretained(kCGWindowBounds).toOpaque()
        let alphaKey = Unmanaged.passUnretained(kCGWindowAlpha).toOpaque()
        for index in 0..<count {
            guard let rawEntry = CFArrayGetValueAtIndex(list, index) else { continue }
            let entryObj = Unmanaged<AnyObject>.fromOpaque(rawEntry).takeUnretainedValue()
            guard CFGetTypeID(entryObj) == CFDictionaryGetTypeID() else { continue }
            let dict = unsafeBitCast(entryObj, to: CFDictionary.self)
            guard let rawPID = CFDictionaryGetValue(dict, pidKey) else { continue }
            let pidObj = Unmanaged<AnyObject>.fromOpaque(rawPID).takeUnretainedValue()
            guard CFGetTypeID(pidObj) == CFNumberGetTypeID() else { continue }
            var pid: Int32 = 0
            guard CFNumberGetValue(unsafeBitCast(pidObj, to: CFNumber.self), .sInt32Type, &pid) else { continue }
            if let ownerPID, ownerPID != pid { continue }
            guard let rawNumber = CFDictionaryGetValue(dict, numberKey) else { continue }
            let numberObj = Unmanaged<AnyObject>.fromOpaque(rawNumber).takeUnretainedValue()
            guard CFGetTypeID(numberObj) == CFNumberGetTypeID() else { continue }
            var number: Int64 = 0
            guard CFNumberGetValue(unsafeBitCast(numberObj, to: CFNumber.self), .sInt64Type, &number) else { continue }
            guard let rawLayer = CFDictionaryGetValue(dict, layerKey) else { continue }
            let layerObj = Unmanaged<AnyObject>.fromOpaque(rawLayer).takeUnretainedValue()
            guard CFGetTypeID(layerObj) == CFNumberGetTypeID() else { continue }
            var layer: Int64 = 0
            guard CFNumberGetValue(unsafeBitCast(layerObj, to: CFNumber.self), .sInt64Type, &layer) else { continue }
            guard let rawBounds = CFDictionaryGetValue(dict, boundsKey) else { continue }
            let boundsObj = Unmanaged<AnyObject>.fromOpaque(rawBounds).takeUnretainedValue()
            guard CFGetTypeID(boundsObj) == CFDictionaryGetTypeID(),
                  let rect = CGRect(dictionaryRepresentation: unsafeBitCast(boundsObj, to: CFDictionary.self)) else { continue }
            var alpha: Double = 1
            if let rawAlpha = CFDictionaryGetValue(dict, alphaKey) {
                let alphaObj = Unmanaged<AnyObject>.fromOpaque(rawAlpha).takeUnretainedValue()
                if CFGetTypeID(alphaObj) == CFNumberGetTypeID() {
                    _ = CFNumberGetValue(unsafeBitCast(alphaObj, to: CFNumber.self), .doubleType, &alpha)
                }
            }
            result.append(WindowInfo(number: CGWindowID(truncatingIfNeeded: number),
                                     ownerPID: pid, layer: Int(layer), alpha: alpha, bounds: rect))
        }
        return result
    }

    /// The windows on screen, front to back, or nil when the window server
    /// did not answer. Shared with the window switcher's exclusive full
    /// screen check.
    package static func onScreenWindows(ownerPID: pid_t? = nil) -> [WindowInfo]? {
        guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                                    kCGNullWindowID)
        else { return nil }
        return parseWindows(from: list, ownerPID: ownerPID)
    }

    package static func activeDisplays() -> [CGDirectDisplayID: CGRect] {
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(0, nil, &count) == .success, count > 0 else { return [:] }
        var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
        guard CGGetActiveDisplayList(count, &ids, &count) == .success else { return [:] }
        var frames: [CGDirectDisplayID: CGRect] = [:]
        for id in ids.prefix(Int(count)) { frames[id] = CGDisplayBounds(id) }
        return frames
    }
}
