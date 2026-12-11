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

    private static var current: PermissionsWindowController?
    static var isPresented: Bool { current != nil }

    /// Runs once, when the window closes by Continue, Skip or the close button.
    private var onClose: (() -> Void)?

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

    private static func show(appName: String, center: PermissionCenter, onClose: (() -> Void)?) {
        let controller: PermissionsWindowController
        if let current, current.window?.isVisible == true {
            controller = current
            if controller.onClose == nil { controller.onClose = onClose }
        } else {
            controller = PermissionsWindowController(appName: appName, center: center, onClose: onClose)
            controller.window?.center()
            current = controller
        }
        // A menu bar app has no Dock icon; without activating, its window opens
        // behind the app the person is using.
        NSApplication.shared.activate(ignoringOtherApps: true)
        controller.window?.makeKeyAndOrderFront(nil)
    }

    /// "Continue" and "Skip for now".
    func finish() {
        close()
    }

    public func windowWillClose(_ notification: Notification) {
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
