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
    private var remembered = WindowEnumerator.WindowList(items: [], sourceItems: [])
    private var observers: [NSObjectProtocol] = []
    private var screenObservers: [NSObjectProtocol] = []
    private var pendingRefresh: DispatchWorkItem?
    private var refreshInFlight = false
    private var spaces = SwitcherInventorySpaces()
    private var fallbackTimer: Timer?
    private var observesWindowEvents = false
    private var needsFullRefresh = false
    private var pendingPIDs: Set<pid_t> = []
    private var pendingWindowIDs: Set<CGWindowID> = []
    private var destroyedDuringRefresh: Set<CGWindowID> = []
    private var terminatedDuringRefresh: Set<pid_t> = []
    private let lifetimeLock = NSLock()
    /// Written on main under `lifetimeLock`. Main reads it as it is; a walk or
    /// a lookup on a queue reads it under the lock.
    nonisolated(unsafe) private var lifetime: UUID?
    private let queue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.switcher.inventory", qos: .userInitiated)
    private let discoveryQueue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.switcher.discovery", qos: .utility)
    private let titles = SwitcherWindowTitles()

    var onReady: (([SwitcherItem]) -> Void)?
    private(set) var isReady = false

    func start() {
        guard lifetime == nil else { return }
        lifetimeLock.withLock { lifetime = UUID() }
        titles.onChange = { [weak self] pid in self?.invalidate(pid: pid) }
        observesWindowEvents = SwitcherWindowEvents.shared.start { [weak self] event in self?.receive(event) }
        setFallbackPolling(!observesWindowEvents)
        _ = spaces.changed(to: SpaceWindowBridge.topology()?.visibleSpaces, notified: false)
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

    func stop() {
        lifetimeLock.withLock { lifetime = nil }
        setFallbackPolling(false)
        spaces = SwitcherInventorySpaces()
        pendingRefresh?.cancel()
        pendingRefresh = nil
        refreshInFlight = false
        needsFullRefresh = false
        pendingPIDs = []
        pendingWindowIDs = []
        for observer in observers { NSWorkspace.shared.notificationCenter.removeObserver(observer) }
        observers = []
        for observer in screenObservers { NotificationCenter.default.removeObserver(observer) }
        screenObservers = []
        SwitcherWindowEvents.shared.stop()
        titles.stop()
        remembered = WindowEnumerator.WindowList(items: [], sourceItems: [])
        isReady = false
    }

    func selection(
        scope: SwitcherSessionScope,
        frontmostPID: pid_t,
        displayScope: WindowEnumerator.DisplayScope?
    ) -> (list: WindowEnumerator.WindowList, focusedWindowID: CGWindowID?) {
        let appPID = SwitcherSupport.appPID(forFrontmost: frontmostPID, items: remembered.items)
        let focused = WindowUseTracker.shared.windows.first { id in
            remembered.items.contains { $0.windowID == id && $0.pid == appPID && $0.isOnScreen && !$0.isMinimized }
        }
        let list = SwitcherWindowSelection.select(
            remembered: remembered,
            scope: scope,
            frontmostPID: frontmostPID,
            focusedWindowID: focused,
            displayScope: displayScope)
        titles.refreshUnobserved(in: list.items, accessibilityGranted: Permissions.shared.accessibility)
        return (list, focused)
    }

    func contains(_ item: SwitcherItem) -> Bool {
        SwitcherWindowSelection.contains(item, in: remembered.items)
    }

    /// The shortcut can precede the workspace notification for its new Space.
    func readyForSession(currentSpaceOnly: Bool) -> Bool {
        if currentSpaceOnly { checkSpaces(notified: false) }
        return isReady
    }

    private func checkSpaces(notified: Bool) {
        guard spaces.changed(to: SpaceWindowBridge.topology()?.visibleSpaces, notified: notified) else { return }
        isReady = false
        needsFullRefresh = true
        pendingRefresh?.cancel()
        pendingRefresh = nil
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
        guard !NSApp.windows.contains(where: { SwitcherWindowEvents.matchesWindowNumber($0.windowNumber, windowID: windowID) }) else {
            return
        }
        let item = remembered.items.first { $0.windowID == windowID }
        switch event {
        case .focused:
            if let item,
               let frontPID = NSWorkspace.shared.frontmostApplication?.processIdentifier,
               item.pid == frontPID || item.windowOwnerPID == frontPID {
                WindowUseTracker.shared.recordObservedFocus(windowID: windowID, pid: frontPID)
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
        discoveryQueue.async { [weak self] in
            guard let self, self.lifetimeLock.withLock({ self.lifetime == generation }) else { return }
            let info = CGWindowListCopyWindowInfo(.optionIncludingWindow, windowID) as? [[String: Any]]
            let window = info?.first
            let owner = (window?[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value
            let layer = (window?[kCGWindowLayer as String] as? NSNumber)?.intValue
            let regular = owner.flatMap { NSRunningApplication(processIdentifier: $0) }?.activationPolicy == .regular
            DispatchQueue.main.async { [weak self] in
                guard let self, self.lifetime == generation else { return }
                self.pendingWindowIDs.remove(windowID)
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
        pendingRefresh = nil
        let spaceRevision = spaces.revision
        let pids = needsFullRefresh ? nil : pendingPIDs
        needsFullRefresh = false
        pendingPIDs = []
        destroyedDuringRefresh = []
        terminatedDuringRefresh = []
        refreshInFlight = true
        let appKitSnapshot = WindowEnumerator.snapshot(includingRunningApps: false)
        let isCancelled: @Sendable () -> Bool = { [weak self] in
            guard let self else { return true }
            return self.lifetimeLock.withLock { self.lifetime != generation }
        }
        queue.async { [weak self] in
            guard !isCancelled() else { return }
            let snapshot = WindowEnumerator.Snapshot(
                accessibilityGranted: appKitSnapshot.accessibilityGranted,
                runningApps: WindowEnumerator.runningApplications(),
                ownWindowTitles: appKitSnapshot.ownWindowTitles,
                screenFrames: appKitSnapshot.screenFrames,
                displayIDsByUUID: appKitSnapshot.displayIDsByUUID)
            let result: WindowEnumerator.WindowList
            if let pids {
                var combined = WindowEnumerator.WindowList(items: [], sourceItems: [])
                for pid in pids {
                    guard !isCancelled() else { return }
                    let part = WindowEnumerator.rememberSwitcherWindows(snapshot: snapshot, filterPID: pid, isCancelled: isCancelled)
                    combined.items += part.items.filter { $0.pid == pid }
                    combined.bundleIdentifiers.merge(part.bundleIdentifiers) { _, new in new }
                    combined.nativeFullscreenWindowIDs.formUnion(part.nativeFullscreenWindowIDs)
                    combined.observedWindowIDs.formUnion(part.observedWindowIDs)
                    combined.accessibilityElements.merge(part.accessibilityElements) { _, new in new }
                    combined.activationSnapshot = part.activationSnapshot
                }
                result = combined
            } else {
                result = WindowEnumerator.rememberSwitcherWindows(snapshot: snapshot, isCancelled: isCancelled)
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, !isCancelled() else { return }
                self.refreshInFlight = false
                guard self.spaces.revision == spaceRevision else {
                    self.refresh()
                    return
                }
                self.adopt(result, replacing: pids)
                if self.needsFullRefresh || !self.pendingPIDs.isEmpty { self.invalidatePendingRefresh() }
            }
        }
    }

    private func invalidatePendingRefresh() {
        guard let generation = lifetime, !refreshInFlight, pendingRefresh == nil else { return }
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.lifetime == generation else { return }
            self.pendingRefresh = nil
            self.refresh()
        }
        pendingRefresh = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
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
        let watching = SwitcherWindowEvents.shared.watch(updated.observedWindowIDs.subtracting(destroyedDuringRefresh))
        setFallbackPolling(!observesWindowEvents || !watching)
        titles.update(updated.accessibilityElements)
        isReady = true
        onReady?(refreshedItems)
    }
}
