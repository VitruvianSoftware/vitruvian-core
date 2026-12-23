// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import AppKit
import VitruvianAtriumCore
import VitruvianAtriumDesign

/// Reads how much of the menu bar beside the camera the menus leave free:
/// at once when started, then as a 5-second fallback until stopped, and again
/// whenever the island asks (app switch, launch/terminate, geometry change).
///
/// Each read measures off the main thread, through the accessibility API, and
/// hands its answer back on the main thread. One read runs at a time. An
/// answer that arrives after the island invalidated the reader (it moved to
/// another display or changed its layout), or after the menu bar changed
/// owner, is dropped and read again. A stopped reader drops whatever is still
/// in flight.
///
/// It only measures. Whether to read at all, and what an answer does to the
/// island, stay with `NotchService`.
package final class NotchMenuSpaceReader {
    /// What one read measures against, taken on the main thread as it starts.
    package struct Subject {
        package let geometry: NotchGeometry
        /// The top of the display that holds the menu bar, which
        /// accessibility frames are flipped against.
        package let primaryTop: CGFloat
        /// The island's own window, which is not a status item.
        package let ownWindow: Int

        package init(geometry: NotchGeometry, primaryTop: CGFloat, ownWindow: Int) {
            self.geometry = geometry
            self.primaryTop = primaryTop
            self.ownWindow = ownWindow
        }
    }

    /// What the reader needs from the system. The app uses `system`; a test
    /// runs each step by hand.
    package struct Environment {
        /// The process whose menus are on show.
        package var menuBarOwner: () -> pid_t?
        package var measure: (pid_t, Subject) -> CGFloat?
        /// Runs a read off the main thread.
        package var background: (@escaping () -> Void) -> Void
        /// Brings an answer back to the main thread.
        package var main: (@escaping () -> Void) -> Void
        /// Calls its closure every 5 seconds until the returned closure
        /// cancels it. Event-driven triggers handle immediate updates.
        package var ticks: (@escaping () -> Void) -> () -> Void
        /// Calls its closure on the main thread once `delay` seconds have
        /// passed, unless the returned closure cancels it first.
        package var after: (_ delay: TimeInterval, _ work: @escaping () -> Void) -> () -> Void

        package init(menuBarOwner: @escaping () -> pid_t?,
                     measure: @escaping (pid_t, Subject) -> CGFloat?,
                     background: @escaping (@escaping () -> Void) -> Void,
                     main: @escaping (@escaping () -> Void) -> Void,
                     ticks: @escaping (@escaping () -> Void) -> () -> Void,
                     after: @escaping (TimeInterval, @escaping () -> Void) -> () -> Void = { _, _ in {} }) {
            self.menuBarOwner = menuBarOwner
            self.measure = measure
            self.background = background
            self.main = main
            self.ticks = ticks
            self.after = after
        }

        package static var system: Environment {
            let queue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.notch-menu-space", qos: .utility)
            return Environment(
                menuBarOwner: {
                    // The reader asks on the main thread, from its ticks and its answers.
                    Environment.menusOnShow(in: NSWorkspace.shared,
                                            appIsActive: MainActor.assumeIsolated { NSApp.isActive })
                },
                measure: { pid, subject in
                    NotchMenuBarSpace.measure(pid: pid, geometry: subject.geometry,
                                              primaryTop: subject.primaryTop, ownWindow: subject.ownWindow)
                },
                background: { work in queue.async { work() } },
                main: { work in
                    // Made by a read on the background queue and run only here.
                    nonisolated(unsafe) let work = work
                    DispatchQueue.main.async { work() }
                },
                ticks: { tick in
                    let timer = Timer(timeInterval: 5, repeats: true) { _ in tick() }
                    timer.tolerance = 1.5
                    RunLoop.main.add(timer, forMode: .common)
                    return { timer.invalidate() }
                },
                after: { delay, work in
                    // Made and run on the main thread only.
                    nonisolated(unsafe) let work = work
                    let item = DispatchWorkItem { work() }
                    DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: item)
                    return { item.cancel() }
                })
        }

        /// The process whose menus `workspace` has on show. The displayed menus
        /// belong to the menu bar's owner, which is not the frontmost
        /// application while an accessory app such as a launcher has focus;
        /// that app's own menu geometry was never laid out. When our own
        /// Settings has focus, the menu owner can briefly be nil, and the
        /// menus are ours while the app is active.
        nonisolated package static func menusOnShow(in workspace: NSWorkspace,
                                                    appIsActive: @autoclosure () -> Bool) -> pid_t? {
            workspace.menuBarOwningApplication?.processIdentifier ?? (appIsActive() ? getpid() : nil)
        }
    }

    private let environment: Environment
    private let subject: () -> Subject?
    private let apply: (CGFloat?) -> Void
    private var cancelTicks: (() -> Void)?
    private var reading = false
    private var generation = 0

    /// `subject` describes the island when a read starts, or nil to skip it;
    /// `apply` receives each answer that is still current.
    package init(environment: Environment = .system,
                 subject: @escaping () -> Subject?,
                 apply: @escaping (CGFloat?) -> Void) {
        self.environment = environment
        self.subject = subject
        self.apply = apply
    }

    deinit { cancelTicks?() }

    package var isRunning: Bool { cancelTicks != nil }

    /// Reads now, then about once a second until `stop()`. A running reader
    /// keeps its schedule.
    package func start() {
        guard cancelTicks == nil else { return }
        cancelTicks = environment.ticks { [weak self] in self?.read() }
        read()
    }

    /// Stops the schedule and drops the answer in flight.
    package func stop() {
        cancelTicks?()
        cancelTicks = nil
        generation += 1
    }

    /// The island moved or changed shape: the answer in flight, if any,
    /// measured something else, so it is read again when it arrives.
    package func invalidate() {
        generation += 1
    }

    /// How long a read may take before the island stops trusting the old
    /// answer, which may leave room over a status item that has since come.
    package static let readTimeout: TimeInterval = 0.30

    /// Reads now, unless the reader is stopped or a read is still running.
    /// With no menus on show there is nothing to leave room for.
    package func read() {
        guard cancelTicks != nil, !reading else { return }
        guard let pid = environment.menuBarOwner() else { apply(nil); return }
        guard let subject = subject() else { return }
        reading = true
        let generation = generation
        let environment = environment
        let cancelTimeout = environment.after(Self.readTimeout) { [weak self] in
            guard let self, self.cancelTicks != nil, self.reading else { return }
            self.apply(nil)
        }
        environment.background { [weak self] in
            let room = environment.measure(pid, subject)
            environment.main {
                cancelTimeout()
                guard let self else { return }
                self.reading = false
                // A stop moves the generation on as well, and a stopped
                // reader does not read again.
                guard self.generation == generation, environment.menuBarOwner() == pid else {
                    self.read(); return
                }
                self.apply(room)
            }
        }
    }
}
