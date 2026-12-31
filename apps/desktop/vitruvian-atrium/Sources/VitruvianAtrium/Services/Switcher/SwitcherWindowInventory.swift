// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import VitruvianAtriumCore

/// The Spaces on screen when the inventory last walked. A change outdates
/// every remembered "on another desktop" mark, and any walk already running.
package struct SwitcherInventorySpaces {
    package private(set) var visible: Set<UInt64>?
    package private(set) var revision = 0

    package init() {}

    package mutating func changed(to newSpaces: Set<UInt64>?, notified: Bool) -> Bool {
        guard visible != newSpaces || (notified && newSpaces == nil) else { return false }
        visible = newSpaces
        revision += 1
        return true
    }
}

/// The switcher's windows, kept up to date in the background so a session
/// opens from what is already known instead of walking every app first.
/// Window server and workspace notifications mark what to read again; the
/// walk runs on `queue` and main adopts its result.
@MainActor
package final class SwitcherWindowInventory {
    package struct Environment: Sendable {
        package var startEvents: @MainActor @Sendable (@escaping @MainActor @Sendable (SwitcherWindowEvents.Event) -> Void) -> Bool
        package var watchEvents: @MainActor @Sendable (Set<CGWindowID>) -> Bool
        package var stopEvents: @MainActor @Sendable () -> Void
        package var visibleSpaces: @MainActor @Sendable () -> Set<UInt64>?
        package var ownWindows: @MainActor @Sendable () -> [Int]
        package var frontmostPID: @MainActor @Sendable () -> pid_t?
        package var focusedWindows: @MainActor @Sendable () -> [CGWindowID]
        package var recordFocus: @MainActor @Sendable (CGWindowID, pid_t) -> Void
        package var accessibilityGranted: @MainActor @Sendable () -> Bool
        package var runningApplications: @Sendable () -> [WindowEnumerator.AppSnapshot]
        package var snapshot: @MainActor @Sendable () -> WindowEnumerator.Snapshot
        package var rememberWindows: @Sendable (WindowEnumerator.Snapshot, pid_t?, @escaping @Sendable () -> Bool) -> WindowEnumerator.WindowList
        package var windowInfo: @Sendable (CGWindowID) -> (owner: pid_t, layer: Int)?
        package var isRegularApp: @Sendable (pid_t) -> Bool
        package var observeWorkspace: Bool
        package var enqueueDiscovery: @MainActor @Sendable (@escaping @Sendable () -> Void) -> Void
        package var enqueueScan: @MainActor @Sendable (@escaping @Sendable () -> Void) -> Void
        package var enqueueMain: @Sendable (@escaping @MainActor @Sendable () -> Void) -> Void
        package var scheduleDebounce: @MainActor @Sendable (@escaping @MainActor @Sendable () -> Void) -> () -> Void

        package init(
            startEvents: @escaping @MainActor @Sendable (@escaping @MainActor @Sendable (SwitcherWindowEvents.Event) -> Void) -> Bool,
            watchEvents: @escaping @MainActor @Sendable (Set<CGWindowID>) -> Bool,
            stopEvents: @escaping @MainActor @Sendable () -> Void,
            visibleSpaces: @escaping @MainActor @Sendable () -> Set<UInt64>?,
            ownWindows: @escaping @MainActor @Sendable () -> [Int],
            frontmostPID: @escaping @MainActor @Sendable () -> pid_t?,
            focusedWindows: @escaping @MainActor @Sendable () -> [CGWindowID],
            recordFocus: @escaping @MainActor @Sendable (CGWindowID, pid_t) -> Void,
            accessibilityGranted: @escaping @MainActor @Sendable () -> Bool,
            runningApplications: @escaping @Sendable () -> [WindowEnumerator.AppSnapshot],
            snapshot: @escaping @MainActor @Sendable () -> WindowEnumerator.Snapshot,
            rememberWindows: @escaping @Sendable (WindowEnumerator.Snapshot, pid_t?, @escaping @Sendable () -> Bool) -> WindowEnumerator.WindowList,
            windowInfo: @escaping @Sendable (CGWindowID) -> (owner: pid_t, layer: Int)?,
            isRegularApp: @escaping @Sendable (pid_t) -> Bool,
            observeWorkspace: Bool = true,
            enqueueDiscovery: @escaping @MainActor @Sendable (@escaping @Sendable () -> Void) -> Void,
            enqueueScan: @escaping @MainActor @Sendable (@escaping @Sendable () -> Void) -> Void,
            enqueueMain: @escaping @Sendable (@escaping @MainActor @Sendable () -> Void) -> Void,
            scheduleDebounce: @escaping @MainActor @Sendable (@escaping @MainActor @Sendable () -> Void) -> () -> Void
        ) {
            self.startEvents = startEvents
            self.watchEvents = watchEvents
            self.stopEvents = stopEvents
            self.visibleSpaces = visibleSpaces
            self.ownWindows = ownWindows
            self.frontmostPID = frontmostPID
            self.focusedWindows = focusedWindows
            self.recordFocus = recordFocus
            self.accessibilityGranted = accessibilityGranted
            self.runningApplications = runningApplications
            self.snapshot = snapshot
            self.rememberWindows = rememberWindows
            self.windowInfo = windowInfo
            self.isRegularApp = isRegularApp
            self.observeWorkspace = observeWorkspace
            self.enqueueDiscovery = enqueueDiscovery
            self.enqueueScan = enqueueScan
            self.enqueueMain = enqueueMain
            self.scheduleDebounce = scheduleDebounce
        }

        package static var live: Environment {
            let queue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.switcher.inventory", qos: .userInitiated)
            let discoveryQueue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.switcher.discovery", qos: .utility)
            return Environment(
                startEvents: { SwitcherWindowEvents.shared.start(handler: $0) },
                watchEvents: { SwitcherWindowEvents.shared.watch($0) },
                stopEvents: { SwitcherWindowEvents.shared.stop() },
                visibleSpaces: { SpaceWindowBridge.topology()?.visibleSpaces },
                ownWindows: { NSApp.windows.map(\.windowNumber) },
                frontmostPID: { NSWorkspace.shared.frontmostApplication?.processIdentifier },
                focusedWindows: { WindowUseTracker.shared.windows },
                recordFocus: { WindowUseTracker.shared.recordObservedFocus(windowID: $0, pid: $1) },
                accessibilityGranted: { Permissions.shared.accessibility },
                runningApplications: { WindowEnumerator.runningApplications() },
                snapshot: { WindowEnumerator.snapshot(includingRunningApps: false) },
                rememberWindows: { WindowEnumerator.rememberSwitcherWindows(snapshot: $0, filterPID: $1, isCancelled: $2) },
                windowInfo: { windowID in
                    let info = CGWindowListCopyWindowInfo(.optionIncludingWindow, windowID) as? [[String: Any]]
                    guard let window = info?.first,
                          let owner = (window[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value,
                          let layer = (window[kCGWindowLayer as String] as? NSNumber)?.intValue else { return nil }
                    return (owner, layer)
                },
                isRegularApp: { NSRunningApplication(processIdentifier: $0)?.activationPolicy == .regular },
                observeWorkspace: true,
                enqueueDiscovery: { discoveryQueue.async(execute: $0) },
                enqueueScan: { queue.async(execute: $0) },
                enqueueMain: { work in DispatchQueue.main.async { work() } },
                scheduleDebounce: { body in
                    let work = DispatchWorkItem(block: body)
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
                    return { work.cancel() }
                }
            )
        }
    }

    private struct EmptySelectionRefresh: Equatable {
        let generation: UInt64
        let isFollowup: Bool
        var discoveries: Set<CGWindowID>
        var completed = false
    }

    private var remembered = WindowEnumerator.WindowList(items: [], sourceItems: [])
    private var observers: [NSObjectProtocol] = []
    private var screenObservers: [NSObjectProtocol] = []
    private var cancelPendingRefresh: (() -> Void)?
    private var refreshInFlight = false
    private var spaces = SwitcherInventorySpaces()
    private var fallbackTimer: Timer?
    private var observesWindowEvents = false
    private var needsFullRefresh = false
    private var emptySelectionRefresh: EmptySelectionRefresh?
    private var pendingPIDs: Set<pid_t> = []
    private var pendingWindowIDs: Set<CGWindowID> = []
    private var destroyedDuringRefresh: Set<CGWindowID> = []
    private var terminatedDuringRefresh: Set<pid_t> = []
    private let lifetimeLock = NSLock()
    /// Written on main under `lifetimeLock`. Main reads it as it is; a walk or
    /// a lookup on a queue reads it under the lock.
    nonisolated(unsafe) private var lifetime: UUID?
    private let environment: Environment
    private let defaults: UserDefaults
    private let titles = SwitcherWindowTitles()

    package var onReady: (([SwitcherItem]) -> Void)?
    package private(set) var isReady = false

    package init(environment: Environment = .live, defaults: UserDefaults = .standard) {
        self.environment = environment
        self.defaults = defaults
    }

    package func start() {
        guard lifetime == nil else { return }
        lifetimeLock.withLock { lifetime = UUID() }
        titles.onChange = { [weak self] pid in self?.invalidate(pid: pid) }
        observesWindowEvents = environment.startEvents { [weak self] event in self?.receive(event) }
        if environment.observeWorkspace { setFallbackPolling(!observesWindowEvents) }
        _ = spaces.changed(to: environment.visibleSpaces(), notified: false)
        if environment.observeWorkspace {
            let center = NSWorkspace.shared.notificationCenter
            let notifications = [NSWorkspace.didLaunchApplicationNotification,
                                 NSWorkspace.didTerminateApplicationNotification,
                                 NSWorkspace.didActivateApplicationNotification,
                                 NSWorkspace.didHideApplicationNotification,
                                 NSWorkspace.didUnhideApplicationNotification,
                                 NSWorkspace.activeSpaceDidChangeNotification,
                                 NSWorkspace.didWakeNotification]
            observers = notifications.map { name in
                center.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                    let name = note.name
                    let pid = (note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?
                        .processIdentifier
                    // Delivered on the main queue.
                    MainActor.assumeIsolated { self?.workspaceChanged(name, pid: pid) }
                }
            }
            screenObservers = Self.observeScreenChanges { [weak self] in self?.invalidate(pid: $0) }
        }
        needsFullRefresh = true
        refresh()
    }

    /// `invalidate` takes the process whose windows to read again, or nil for all.
    package static func observeScreenChanges(in center: NotificationCenter = .default,
                                             invalidate: @escaping @MainActor @Sendable (pid_t?) -> Void)
        -> [NSObjectProtocol] {
        // Both are delivered on the main queue.
        let displays = center.addObserver(forName: NSApplication.didChangeScreenParametersNotification,
                                          object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { invalidate(nil) }
        }
        // Displays can share a Space, and receive(_:) ignores WindowServer moves for our own windows.
        let windowScreen = center.addObserver(forName: NSWindow.didChangeScreenNotification,
                                              object: nil, queue: .main) { note in
            let window = note.object as? NSWindow
            MainActor.assumeIsolated {
                guard let window, window.level == .normal,
                      WindowEnumerator.ownWindowID(for: window) != nil else { return }
                invalidate(ProcessInfo.processInfo.processIdentifier)
            }
        }
        return [displays, windowScreen]
    }

    private func workspaceChanged(_ name: NSNotification.Name, pid: pid_t?) {
        if let pid {
            if name == NSWorkspace.didTerminateApplicationNotification {
                remove(pid: pid)
            }
            invalidate(pid: pid)
        } else if name == NSWorkspace.activeSpaceDidChangeNotification {
            checkSpaces(notified: true)
        } else {
            invalidate()
        }
    }

    private func setFallbackPolling(_ needed: Bool) {
        if !needed {
            fallbackTimer?.invalidate()
            fallbackTimer = nil
        } else if fallbackTimer == nil {
            fallbackTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
                // Scheduled on the main run loop.
                MainActor.assumeIsolated { self?.invalidate() }
            }
        }
    }

    package func stop() {
        lifetimeLock.withLock { lifetime = nil }
        setFallbackPolling(false)
        spaces = SwitcherInventorySpaces()
        cancelPendingRefresh?()
        cancelPendingRefresh = nil
        refreshInFlight = false
        needsFullRefresh = false
        emptySelectionRefresh = nil
        pendingPIDs = []
        pendingWindowIDs = []
        for observer in observers { NSWorkspace.shared.notificationCenter.removeObserver(observer) }
        observers = []
        for observer in screenObservers { NotificationCenter.default.removeObserver(observer) }
        screenObservers = []
        environment.stopEvents()
        titles.stop()
        remembered = WindowEnumerator.WindowList(items: [], sourceItems: [])
        isReady = false
    }

    package func excludesFrontmostApp(pid: pid_t, regularBundleIdentifier: String?) -> Bool {
        SwitcherWindowSelection.excludesFrontmostApp(pid: pid, regularBundleIdentifier: regularBundleIdentifier,
                                                     remembered: remembered, defaults: defaults)
    }

    package func selection(
        for generation: UInt64,
        scope: SwitcherSessionScope,
        frontmostPID: pid_t,
        displayScope: WindowEnumerator.DisplayScope?
    ) -> (list: WindowEnumerator.WindowList, focusedWindowID: CGWindowID?)? {
        // An older scan may publish while this shortcut's confirmation is queued.
        if let request = emptySelectionRefresh, request.generation == generation, !request.completed { return nil }
        let appPID = SwitcherSupport.appPID(forFrontmost: frontmostPID, items: remembered.items)
        let focused = environment.focusedWindows().first { id in
            remembered.items.contains { $0.windowID == id && $0.pid == appPID && $0.isOnScreen && !$0.isMinimized }
        }
        let list = SwitcherWindowSelection.select(
            remembered: remembered,
            scope: scope,
            frontmostPID: frontmostPID,
            focusedWindowID: focused,
            displayScope: displayScope,
            defaults: defaults)
        if list.items.isEmpty, !confirmedEmptySelection(for: generation) { return nil }
        emptySelectionRefresh = nil
        titles.refreshUnobserved(in: list.items, accessibilityGranted: environment.accessibilityGranted())
        return (list, focused)
    }

    private func confirmedEmptySelection(for generation: UInt64) -> Bool {
        let isFollowup = emptySelectionRefresh?.generation == generation
        if let request = emptySelectionRefresh, isFollowup {
            // If a window event overtook the scan, include the work already known
            // at its return. Later background traffic cannot prolong this request.
            if request.isFollowup || (pendingWindowIDs.isEmpty && pendingPIDs.isEmpty && !needsFullRefresh) {
                return true
            }
        }
        // The shortcut can beat even the notification that introduces a new window.
        let discoveries = isFollowup ? pendingWindowIDs : []
        emptySelectionRefresh = EmptySelectionRefresh(generation: generation, isFollowup: isFollowup,
                                                     discoveries: discoveries)
        if discoveries.isEmpty { invalidate() }
        return false
    }

    func contains(_ item: SwitcherItem) -> Bool {
        SwitcherWindowSelection.contains(item, in: remembered.items)
    }

    /// The shortcut can precede the workspace notification for its new Space.
    package func readyForSession(currentSpaceOnly: Bool) -> Bool {
        if currentSpaceOnly { checkSpaces(notified: false) }
        return isReady
    }

    private func checkSpaces(notified: Bool) {
        guard spaces.changed(to: environment.visibleSpaces(), notified: notified) else { return }
        isReady = false
        needsFullRefresh = true
        cancelPendingRefresh?()
        cancelPendingRefresh = nil
        refresh()
    }

    func invalidate(pid: pid_t? = nil) {
        guard lifetime != nil else { return }
        if let pid {
            let appPID = remembered.items.first { $0.windowOwnerPID == pid }?.pid ?? pid
            pendingPIDs.insert(appPID)
        }
        else { needsFullRefresh = true }
        guard !refreshInFlight else { return }
        invalidatePendingRefresh()
    }

    private func receive(_ event: SwitcherWindowEvents.Event) {
        let windowID: CGWindowID
        switch event {
        case .spacesChanged:
            checkSpaces(notified: true)
            return
        case .membershipChanged:
            invalidate()
            return
        case .changed(let id), .destroyed(let id), .focused(let id):
            windowID = id
        }
        guard !environment.ownWindows().contains(where: { SwitcherWindowEvents.matchesWindowNumber($0, windowID: windowID) }) else {
            return
        }
        let item = remembered.items.first { $0.windowID == windowID }
        switch event {
        case .focused:
            if let item,
               let frontPID = environment.frontmostPID(),
               item.pid == frontPID || item.windowOwnerPID == frontPID {
                environment.recordFocus(windowID, frontPID)
            } else if item == nil {
                discover(windowID)
            }
        case .destroyed:
            destroyedDuringRefresh.insert(windowID)
            remembered.items.removeAll { $0.windowID == windowID }
            remembered.observedWindowIDs.remove(windowID)
            if let item { invalidate(pid: item.pid) }
        case .changed:
            if let item { invalidate(pid: item.pid) }
            else { discover(windowID) }
        case .spacesChanged, .membershipChanged:
            break
        }
    }

    private func discover(_ windowID: CGWindowID) {
        guard let generation = lifetime, pendingWindowIDs.insert(windowID).inserted else { return }
        let windowInfo = environment.windowInfo
        let isRegularApp = environment.isRegularApp
        let enqueueMain = environment.enqueueMain
        environment.enqueueDiscovery { [weak self] in
            guard let self, self.lifetimeLock.withLock({ self.lifetime == generation }) else { return }
            let info = windowInfo(windowID)
            let owner = info?.owner
            let layer = info?.layer
            let regular = owner.map(isRegularApp) ?? false
            enqueueMain { [weak self] in
                guard let self, self.lifetime == generation else { return }
                self.pendingWindowIDs.remove(windowID)
                if self.emptySelectionRefresh?.discoveries.remove(windowID) != nil,
                   self.emptySelectionRefresh?.discoveries.isEmpty == true {
                    self.invalidate()
                }
                guard layer == 0, let owner, owner != ProcessInfo.processInfo.processIdentifier else { return }
                self.invalidate(pid: regular ? owner : nil)
            }
        }
    }

    private func remove(pid: pid_t) {
        terminatedDuringRefresh.insert(pid)
        let removed = remembered.items.filter { $0.pid == pid || $0.windowOwnerPID == pid }
        let affectedPIDs = Set(removed.map(\.pid))
        remembered.items.removeAll { $0.pid == pid || $0.windowOwnerPID == pid }
        for item in removed {
            if let windowID = item.windowID {
                destroyedDuringRefresh.insert(windowID)
                remembered.observedWindowIDs.remove(windowID)
            }
        }
        for affectedPID in affectedPIDs { invalidate(pid: affectedPID) }
    }

    private func refresh() {
        guard let generation = lifetime, !refreshInFlight,
              needsFullRefresh || !pendingPIDs.isEmpty else { return }
        cancelPendingRefresh = nil
        let spaceRevision = spaces.revision
        let sessionRefresh = emptySelectionRefresh
        let pids = needsFullRefresh ? nil : pendingPIDs
        needsFullRefresh = false
        pendingPIDs = []
        destroyedDuringRefresh = []
        terminatedDuringRefresh = []
        refreshInFlight = true
        let appKitSnapshot = environment.snapshot()
        let runningApplications = environment.runningApplications
        let rememberWindows = environment.rememberWindows
        let enqueueMain = environment.enqueueMain
        let isCancelled: @Sendable () -> Bool = { [weak self] in
            guard let self else { return true }
            return self.lifetimeLock.withLock { self.lifetime != generation }
        }
        environment.enqueueScan { [weak self] in
            guard !isCancelled() else { return }
            let snapshot = WindowEnumerator.Snapshot(
                accessibilityGranted: appKitSnapshot.accessibilityGranted,
                runningApps: runningApplications(),
                ownWindowTitles: appKitSnapshot.ownWindowTitles,
                screenFrames: appKitSnapshot.screenFrames,
                displayIDsByUUID: appKitSnapshot.displayIDsByUUID)
            let result: WindowEnumerator.WindowList
            if let pids {
                var combined = WindowEnumerator.WindowList(items: [], sourceItems: [])
                for pid in pids {
                    guard !isCancelled() else { return }
                    let part = rememberWindows(snapshot, pid, isCancelled)
                    combined.items += part.items.filter { $0.pid == pid }
                    combined.bundleIdentifiers.merge(part.bundleIdentifiers) { _, new in new }
                    combined.nativeFullscreenWindowIDs.formUnion(part.nativeFullscreenWindowIDs)
                    combined.observedWindowIDs.formUnion(part.observedWindowIDs)
                    combined.accessibilityElements.merge(part.accessibilityElements) { _, new in new }
                    combined.activationSnapshot = part.activationSnapshot
                }
                result = combined
            } else {
                result = rememberWindows(snapshot, nil, isCancelled)
            }
            enqueueMain { [weak self] in
                guard let self, !isCancelled() else { return }
                self.refreshInFlight = false
                guard self.spaces.revision == spaceRevision else {
                    self.refresh()
                    return
                }
                if pids == nil, let sessionRefresh, sessionRefresh.discoveries.isEmpty,
                   self.emptySelectionRefresh == sessionRefresh {
                    self.emptySelectionRefresh?.completed = true
                }
                self.adopt(result, replacing: pids)
                if self.needsFullRefresh || !self.pendingPIDs.isEmpty { self.invalidatePendingRefresh() }
            }
        }
    }

    private func invalidatePendingRefresh() {
        guard let generation = lifetime, !refreshInFlight, cancelPendingRefresh == nil else { return }
        cancelPendingRefresh = environment.scheduleDebounce { [weak self] in
            guard let self, self.lifetime == generation else { return }
            self.cancelPendingRefresh = nil
            self.refresh()
        }
    }

    private func adopt(_ result: WindowEnumerator.WindowList, replacing pids: Set<pid_t>?) {
        var updated = result
        updated.items.removeAll { item in
            terminatedDuringRefresh.contains(item.pid) || terminatedDuringRefresh.contains(item.windowOwnerPID)
                || item.windowID.map { destroyedDuringRefresh.contains($0) } == true
        }
        let refreshedItems = updated.items
        if let pids {
            let retained = remembered.items.filter { !pids.contains($0.pid) }
            updated.items = retained + updated.items
            updated.bundleIdentifiers = remembered.bundleIdentifiers.merging(updated.bundleIdentifiers) { _, new in new }
            let retainedIDs = Set(retained.compactMap(\.windowID))
            updated.observedWindowIDs.formUnion(retainedIDs)
            updated.nativeFullscreenWindowIDs.formUnion(remembered.nativeFullscreenWindowIDs.intersection(retainedIDs))
            updated.accessibilityElements.merge(remembered.accessibilityElements.filter { retainedIDs.contains($0.key) }) { new, _ in new }
        }
        let currentIDs = Set(updated.items.compactMap(\.windowID))
        updated.accessibilityElements = updated.accessibilityElements.filter { currentIDs.contains($0.key) }
        remembered = updated
        let watching = environment.watchEvents(updated.observedWindowIDs.subtracting(destroyedDuringRefresh))
        if environment.observeWorkspace { setFallbackPolling(!observesWindowEvents || !watching) }
        titles.update(updated.accessibilityElements)
        isReady = true
        onReady?(refreshedItems)
    }
}
