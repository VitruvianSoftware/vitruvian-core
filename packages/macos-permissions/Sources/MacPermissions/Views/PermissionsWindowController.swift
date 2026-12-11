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
import SwiftUI

/// The window that shows the permissions step. One at a time: presenting again
/// while it is open brings the same window to the front.
@MainActor
public final class PermissionsWindowController: NSWindowController, NSWindowDelegate {
    static let width: CGFloat = 560

    /// The step's window while it is open.
    private(set) static var current: PermissionsWindowController?

    /// Brings the window to the front. Tests swap it for one that shows the
    /// window invisibly, so they never take focus from the person at the Mac.
    static var bringToFront: @MainActor (NSWindow) -> Void = { window in
        // A menu bar app has no Dock icon; without activating, its window opens
        // behind the app the person is using. Since macOS 14 activation is
        // cooperative: `activate()` is a request the system may decline (and
        // `activate(ignoringOtherApps:)` is deprecated), so the window is also
        // ordered front on its own, which needs no activation.
        NSApplication.shared.activate()
        window.makeKeyAndOrderFront(nil)
        window.orderFrontRegardless()
    }

    /// Runs once, when the window closes by Continue, Skip or the close button.
    private var onClose: (() -> Void)?
    /// Set as the window closes, so presenting again opens a fresh window
    /// rather than reviving this one.
    private var isClosing = false

    init(appName: String, center: PermissionCenter, onClose: (() -> Void)?) {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: Self.width, height: 480),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: true)
        window.title = "Grant System Permissions"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isReleasedWhenClosed = false
        window.isRestorable = false
        self.onClose = onClose
        super.init(window: window)

        let root = PermissionsOnboardingView(appName: appName, center: center) { [weak self] in self?.finish() }
            .frame(width: Self.width)
        let hosting = NSHostingController(rootView: root)
        // The window follows the content's height as the rows' statuses arrive.
        hosting.sizingOptions = [.preferredContentSize]
        window.contentViewController = hosting
        // Setting the controller sizes the window to a view that hasn't been laid
        // out yet; size it to the content now so it opens at its real size.
        window.setContentSize(hosting.view.fittingSize)
        window.delegate = self
    }

    required init?(coder: NSCoder) { nil }

    /// Shows the permissions step, or brings it to the front if it is open.
    public static func present(appName: String, center: PermissionCenter) {
        show(appName: appName, center: center, onClose: nil)
    }

    /// Shows the step only when the app lists a permission it hasn't shown the
    /// person before, and records them as shown once the window closes.
    public static func presentIfNeeded(
        appName: String, center: PermissionCenter, defaults: UserDefaults = .standard
    ) {
        guard PermissionsOnboarding.shouldShow(center.requirements, defaults: defaults) else { return }
        let requirements = center.requirements
        show(appName: appName, center: center) {
            PermissionsOnboarding.markShown(requirements, defaults: defaults)
        }
    }

    static func show(appName: String, center: PermissionCenter, onClose: (() -> Void)?) {
        let controller: PermissionsWindowController
        // Reuse it even when it's off screen (the app was hidden), so a pending
        // "mark shown" isn't lost with a second window.
        if let current, !current.isClosing {
            controller = current
            if controller.onClose == nil { controller.onClose = onClose }
        } else {
            controller = PermissionsWindowController(appName: appName, center: center, onClose: onClose)
            controller.window?.center()
            current = controller
        }
        if let window = controller.window { bringToFront(window) }
    }

    /// "Continue" and "Skip for now".
    func finish() {
        close()
    }

    public func windowWillClose(_ notification: Notification) {
        isClosing = true
        let onClose = onClose
        self.onClose = nil
        if Self.current === self {
            // Let AppKit finish closing before the window and this controller go away.
            Task { @MainActor in
                if Self.current === self { Self.current = nil }
            }
        }
        onClose?()
    }
}
