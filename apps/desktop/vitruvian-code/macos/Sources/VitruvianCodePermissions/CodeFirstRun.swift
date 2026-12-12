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

/// When Code asks for notification permission at launch. The permissions step
/// has a Notifications row of its own, so asking while the step is on screen
/// would put two requests for the same thing in front of the person at once.
public enum LaunchNotificationAsk: Equatable, Sendable {
    /// The step won't show: ask now, as Code always has.
    case now
    /// The step will show: ask once its window closes, by Continue, Skip for
    /// now or the close button, so someone who skips is still asked once.
    case whenTheStepCloses

    /// Reads the same record the step does (`PermissionsOnboarding`), so the
    /// answer matches whether `presentIfNeeded` will show the window.
    public static func decide(requirements: [PermissionRequirement], defaults: UserDefaults) -> Self {
        PermissionsOnboarding.shouldShow(requirements, defaults: defaults) ? .whenTheStepCloses : .now
    }
}

/// Runs an action once, the first time the permissions step's window closes.
@MainActor
public final class StepCloseWatcher {
    private let notificationCenter: NotificationCenter
    private var action: (() -> Void)?
    // Only read in deinit, to remove the observer.
    nonisolated(unsafe) private var observer: (any NSObjectProtocol)?

    /// `isStep` picks the step's window out of every window that closes; the
    /// default knows it by its controller.
    public init(
        notificationCenter: NotificationCenter = .default,
        isStep: @escaping @MainActor (NSWindow) -> Bool = { $0.windowController is PermissionsWindowController },
        action: @escaping @MainActor () -> Void
    ) {
        self.notificationCenter = notificationCenter
        self.action = action
        observer = notificationCenter.addObserver(
            forName: NSWindow.willCloseNotification, object: nil, queue: nil
        ) { [weak self] note in
            // AppKit posts this on the main thread, as the window closes, so
            // the window never leaves the thread it belongs to.
            nonisolated(unsafe) let closing = note.object
            MainActor.assumeIsolated {
                guard let window = closing as? NSWindow, isStep(window) else { return }
                self?.fire()
            }
        }
    }

    deinit {
        if let observer { notificationCenter.removeObserver(observer) }
    }

    private func fire() {
        guard let action else { return }
        self.action = nil
        if let observer {
            notificationCenter.removeObserver(observer)
            self.observer = nil
        }
        action()
    }
}
