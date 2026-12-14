// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import VitruvianAtriumCore

/// A game can change its window level or size without activating a new app,
/// Space or display mode. Watch independently of switcher sessions and their
/// filtered window lists. Only the WindowServer read runs off the main thread.
@MainActor
package final class SwitcherExclusiveFullscreenWatch {
    package typealias Completion = @MainActor @Sendable (Bool?) -> Void
    package typealias Read = @MainActor (pid_t, @escaping Completion) -> Void

    private let frontmostPID: @MainActor () -> pid_t?
    private let read: Read
    private let onObservation: @MainActor (Bool) -> Void
    private var observers: [(NotificationCenter, NSObjectProtocol)] = []
    private var timer: Timer?
    private var reading = false
    private var needsFreshRead = false

    // No deinit: its cleanup would touch main-actor state. The owner stops
    // the watch, and every callback holds it weakly.
    package init(frontmostPID: @escaping @MainActor () -> pid_t? = {
                     NSWorkspace.shared.frontmostApplication?.processIdentifier
                 },
                 read: @escaping Read = SwitcherExclusiveFullscreenWatch.readWindowServer,
                 onObservation: @escaping @MainActor (Bool) -> Void) {
        self.frontmostPID = frontmostPID
        self.read = read
        self.onObservation = onObservation
    }

    nonisolated package static func readWindowServer(for pid: pid_t, completion: @escaping Completion) {
        DispatchQueue.global(qos: .utility).async {
            let result = SwitcherSupport.frontmostAppRaisesFullscreen(
                windows: NotchAppFullscreen.onScreenWindows(ownerPID: pid),
                frontmostPID: pid, ownPID: ProcessInfo.processInfo.processIdentifier,
                displays: Array(NotchAppFullscreen.activeDisplays().values))
            DispatchQueue.main.async {
                MainActor.assumeIsolated { completion(result) }
            }
        }
    }

    package func start() {
        guard timer == nil else { return }
        let workspace = NSWorkspace.shared.notificationCenter
        let notifications: [(NotificationCenter, Notification.Name)] = [
            (workspace, NSWorkspace.didActivateApplicationNotification),
            (workspace, NSWorkspace.activeSpaceDidChangeNotification),
            (.default, NSApplication.didChangeScreenParametersNotification)
        ]
        observers = notifications.map { center, name in
            let token = center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                // Delivered on the main queue.
                MainActor.assumeIsolated { self?.refresh(environmentChanged: true) }
            }
            return (center, token)
        }
        let timer = Timer(timeInterval: 1, repeats: true) { [weak self] _ in
            // Scheduled on the main run loop.
            MainActor.assumeIsolated { self?.refresh() }
        }
        timer.tolerance = 0.3
        self.timer = timer
        RunLoop.main.add(timer, forMode: .common)
        refresh(environmentChanged: true)
    }

    package func stop() {
        timer?.invalidate()
        timer = nil
        for (center, token) in observers { center.removeObserver(token) }
        observers.removeAll()
        needsFreshRead = false
    }

    package func refresh(environmentChanged: Bool = false) {
        guard timer != nil else { return }
        if reading {
            // Timer ticks may share a read. An activation, display change or
            // restart needs a new sample even if the frontmost PID is the same.
            if environmentChanged { needsFreshRead = true }
            return
        }
        guard let pid = frontmostPID() else { return }
        reading = true
        read(pid) { [weak self] result in
            guard let self else { return }
            self.reading = false
            guard self.timer != nil else { return }
            if self.needsFreshRead || self.frontmostPID() != pid {
                self.needsFreshRead = false
                self.refresh()
            } else if let result {
                self.onObservation(result)
            }
        }
    }
}

extension SwitcherSupport {
    /// A frontmost game can cover the switcher with a window at or above its
    /// status-bar level. An incomplete snapshot leaves the last decision in effect.
    /// Lives beside the watch rather than in Core because it reads
    /// `NotchAppFullscreen`'s window snapshot, which is in Services.
    nonisolated package static func frontmostAppRaisesFullscreen(windows: [NotchAppFullscreen.WindowInfo]?,
                                                                 frontmostPID: pid_t?, ownPID: pid_t,
                                                                 displays: [CGRect]) -> Bool? {
        guard let windows, let frontmostPID, !displays.isEmpty,
              displays.allSatisfy({ frame in
                  !frame.isInfinite && frame.origin.x.isFinite && frame.origin.y.isFinite
                      && frame.size.width.isFinite && frame.size.height.isFinite
                      && frame.size.width > 0 && frame.size.height > 0
              }) else { return nil }
        guard frontmostPID != ownPID else { return false }
        // NSWindow.Level.statusBar, read through CoreGraphics so it is
        // available off the main thread.
        let statusBarLevel = Int(CGWindowLevelForKey(.statusWindow))
        return windows.contains { window in
            window.ownerPID == frontmostPID && window.layer >= statusBarLevel && window.alpha > 0
                && displays.contains { NotchAppFullscreen.covers(window.bounds, $0) }
        }
    }
}
