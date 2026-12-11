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
import MacPermissions
import SwiftUI
import VrelaySetupCore

/// The Vitruvian Desktop Relay setup window: the shared permissions window,
/// filled with the permissions the relay agent needs. It asks macOS for
/// nothing itself and needs no permission of its own.
@main
struct VrelaySetupApp: App {
    @NSApplicationDelegateAdaptor(SetupAppDelegate.self) private var delegate

    var body: some Scene {
        // A scene is required; the real window is the package's. No Settings item to open this empty one.
        Settings { EmptyView() }
            .commands { CommandGroup(replacing: .appSettings) {} }
    }
}

@MainActor
final class SetupAppDelegate: NSObject, NSApplicationDelegate {
    static let appName = "Vitruvian Desktop Relay"

    private let bridge = VrelayBridge()
    private lazy var asker = VrelayAsker(bridge: bridge)
    private lazy var center: PermissionCenter = {
        let bridge = bridge
        return PermissionCenter(
            requirements: VrelayRequirements.all(appURL: bridge.appURL),
            helper: HelperStatusSource { try await bridge.report() },
            asker: asker)
    }()
    /// Ends the app when the person closes the panel, and only then.
    private lazy var lifecycle = SetupLifecycle { [asker] in asker.stopAsking() }
    /// Starts System Events and shows the window, at launch and on reopen.
    private lazy var presenter: SetupPresenter = {
        let center = center
        return SetupPresenter(refresh: { await center.refresh() }) { [weak self] in self?.showWindow() }
    }()

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        bridge.logIfVrelayIsMissing()
        // A plain SIGTERM takes back an ask in flight before the app ends.
        lifecycle.quitOnSignal()
        present()
    }

    /// No: the docking code orders the panel out while System Settings covers
    /// it, and AppKit can take that for the last window closing. The app ends
    /// when the panel closes (Continue, Skip for now, the red button, Cmd-W),
    /// through `SetupLifecycle`.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        SetupLifecycle.terminatesAfterLastWindowClosed
    }

    /// An ask still waiting on a dialog is stopped, so `vrelay` takes its
    /// request back and the next open starts clean. The panel closing stops
    /// it too; this covers Quit.
    func applicationWillTerminate(_ notification: Notification) {
        asker.stopAsking()
    }

    /// Opening the app again (the Dock, `open`) brings the window back.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        present()
        return true
    }

    private func present() {
        presenter.present()
    }

    private func showWindow() {
        if let window = PermissionsWindowController.present(appName: Self.appName, center: center) {
            lifecycle.watch(window)
        }
        NSApp.activate()
    }
}
