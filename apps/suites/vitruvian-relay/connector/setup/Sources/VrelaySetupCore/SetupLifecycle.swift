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

/// When the setup app ends: only when the person closes the permissions panel
/// (Continue, Skip for now, the close button or Cmd-W), never because the
/// panel is out of sight. The docking code orders the panel out while System
/// Settings covers it, and on macOS 27.2.1 AppKit then quit the app with no
/// click ("No windows open yet", then `terminate:`). So the app doesn't quit
/// on its last window closing, and while the panel is up, hidden or not,
/// automatic and sudden termination are off.
@MainActor
public final class SetupLifecycle {
    /// What `NSApplicationDelegate.applicationShouldTerminateAfterLastWindowClosed`
    /// answers: no. An ordered-out panel can look like no window to AppKit.
    public static let terminatesAfterLastWindowClosed = false

    /// The reason given to macOS for keeping the app alive.
    public static let keepAliveReason = "The permissions window is open."

    /// What the lifecycle does to the process. Tests record the calls instead.
    public struct Environment {
        public var terminate: @MainActor () -> Void
        public var disableAutomaticTermination: (String) -> Void
        public var enableAutomaticTermination: (String) -> Void
        public var disableSuddenTermination: () -> Void
        public var enableSuddenTermination: () -> Void
        public var notifications: NotificationCenter

        public init(
            terminate: @escaping @MainActor () -> Void = { NSApp.terminate(nil) },
            disableAutomaticTermination: @escaping (String) -> Void = {
                ProcessInfo.processInfo.disableAutomaticTermination($0)
            },
            enableAutomaticTermination: @escaping (String) -> Void = {
                ProcessInfo.processInfo.enableAutomaticTermination($0)
            },
            disableSuddenTermination: @escaping () -> Void = { ProcessInfo.processInfo.disableSuddenTermination() },
            enableSuddenTermination: @escaping () -> Void = { ProcessInfo.processInfo.enableSuddenTermination() },
            notifications: NotificationCenter = .default
        ) {
            self.terminate = terminate
            self.disableAutomaticTermination = disableAutomaticTermination
            self.enableAutomaticTermination = enableAutomaticTermination
            self.disableSuddenTermination = disableSuddenTermination
            self.enableSuddenTermination = enableSuddenTermination
            self.notifications = notifications
        }
    }

    private let environment: Environment
    private let stopAsking: @MainActor () -> Void
    /// SIGTERM's handler, once `quitOnSignal` installs it.
    private var signalHandler: SignalHandler?
    /// The panel being watched, and the observer of its closing.
    private weak var window: NSWindow?
    private var observer: (any NSObjectProtocol)?

    /// `stopAsking` runs as the panel closes, before the app ends, so an ask
    /// still waiting on a dialog is taken back.
    public init(environment: Environment = Environment(), stopAsking: @escaping @MainActor () -> Void) {
        self.environment = environment
        self.stopAsking = stopAsking
    }

    /// Whether a panel is being watched: the app is kept alive.
    public var isWatching: Bool { observer != nil }

    /// Keeps the app alive while `window` is open, and ends it once `window`
    /// closes. Watching the same window again does nothing; a new window
    /// (the old one closed) is watched in its place.
    public func watch(_ window: NSWindow) {
        guard window !== self.window || observer == nil else { return }
        stopWatching()
        self.window = window
        observer = environment.notifications.addObserver(
            forName: NSWindow.willCloseNotification, object: window, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.panelClosed() }
        }
        environment.disableAutomaticTermination(Self.keepAliveReason)
        environment.disableSuddenTermination()
    }

    /// Quits cleanly when `handler`'s signal (SIGTERM unless a test picks
    /// another) arrives: takes back any ask still waiting on a dialog, so
    /// `vrelay` withdraws it, then ends the app. Without it SIGTERM ends the
    /// process at once and the ask stays with `vrelay` for up to 10 minutes.
    public func quitOnSignal(_ handler: SignalHandler = SignalHandler()) {
        signalHandler = handler
        handler.start { [weak self] in self?.signalled() }
    }

    private func signalled() {
        stopAsking()
        environment.terminate()
    }

    /// The person closed the panel: take back any ask, let macOS end the app
    /// again, and quit. Quitting waits a turn of the run loop, so the panel
    /// finishes closing (and tearing down its guides) first.
    private func panelClosed() {
        stopWatching()
        stopAsking()
        let terminate = environment.terminate
        Task { @MainActor in terminate() }
    }

    private func stopWatching() {
        guard let observer else { return }
        environment.notifications.removeObserver(observer)
        self.observer = nil
        window = nil
        environment.enableAutomaticTermination(Self.keepAliveReason)
        environment.enableSuddenTermination()
    }
}
