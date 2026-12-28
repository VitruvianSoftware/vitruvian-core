// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import ApplicationServices
import VitruvianAtriumCore

/// An Accessibility reference handed from one queue to another. Elements and
/// observers are immutable CF references the API takes on any thread, so the
/// handoff is `@unchecked Sendable`.
private struct SwitcherAXHandoff<Value>: @unchecked Sendable {
    let value: Value
}

/// Watches the remembered windows' titles, so a renamed window is read again.
@MainActor
final class SwitcherWindowTitles {
    private var observers: [pid_t: AXObserver] = [:]
    private var elements: [pid_t: [CGWindowID: AXUIElement]] = [:]
    private var pending: [pid_t: UUID] = [:]
    private var observed: [pid_t: Set<CGWindowID>] = [:]
    private let queue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.switcher.titles", qos: .utility)
    private let lifecycleLock = NSLock()
    /// Written on main under `lifecycleLock`, and read under it on `queue`.
    nonisolated(unsafe) private var generation: UUID?
    var onChange: ((pid_t) -> Void)?

    nonisolated private static let callback: AXObserverCallback = { observer, element, _, context in
        guard let context else { return }
        let watcher = Unmanaged<SwitcherWindowTitles>.fromOpaque(context).takeUnretainedValue()
        var pid: pid_t = 0
        guard AXUIElementGetPid(element, &pid) == .success else { return }
        let owner = pid
        let source = ObjectIdentifier(observer)
        // The observer's source is on the main run loop.
        MainActor.assumeIsolated {
            guard watcher.observers[owner].map({ ObjectIdentifier($0) }) == source else { return }
            watcher.onChange?(owner)
        }
    }

    func update(_ current: [CGWindowID: AXUIElement]) {
        if generation == nil { lifecycleLock.withLock { generation = UUID() } }
        var grouped: [pid_t: [CGWindowID: AXUIElement]] = [:]
        for (id, element) in current {
            var pid: pid_t = 0
            guard AXUIElementGetPid(element, &pid) == .success else { continue }
            grouped[pid, default: [:]][id] = element
        }
        for pid in Set(elements.keys).subtracting(grouped.keys) { remove(pid: pid) }
        for (pid, windows) in grouped {
            if let previous = elements[pid], previous.count == windows.count,
               windows.allSatisfy({ id, element in previous[id].map { CFEqual($0, element) } == true }) {
                continue
            }
            elements[pid] = windows
            observed.removeValue(forKey: pid)
            let request = UUID()
            let generation = generation
            pending[pid] = request
            let watched = SwitcherAXHandoff(value: windows)
            queue.async { [self] in
                func active() -> Bool { lifecycleLock.withLock { self.generation == generation } }
                guard active() else { return }
                var recovered = false
                func register(_ operation: () -> AXError) -> AXError {
                    let result = operation()
                    guard result == .cannotComplete, active() else { return result }
                    let retry = operation()
                    if retry == .success || retry == .notificationAlreadyRegistered { recovered = true }
                    return retry
                }
                var created: AXObserver?
                let result = register { AXObserverCreate(pid, SwitcherWindowTitles.callback, &created) }
                let observer = result == .success ? created : nil
                var accepted = Set<CGWindowID>()
                if let observer {
                    let context = Unmanaged.passUnretained(self).toOpaque()
                    for (id, element) in watched.value {
                        guard active() else { return }
                        AXUIElementSetMessagingTimeout(element, 0.1)
                        let added = register {
                            AXObserverAddNotification(observer, element, kAXTitleChangedNotification as CFString, context)
                        }
                        if added == .success || added == .notificationAlreadyRegistered { accepted.insert(id) }
                    }
                }
                let handoff = SwitcherAXHandoff(value: observer)
                DispatchQueue.main.async { [self, accepted, recovered] in
                    guard self.generation == generation, pending[pid] == request else { return }
                    detach(pid: pid)
                    pending.removeValue(forKey: pid)
                    observed[pid] = accepted
                    if let observer = handoff.value, !accepted.isEmpty {
                        observers[pid] = observer
                        CFRunLoopAddSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(observer), .commonModes)
                        // A change before the retry succeeded won't produce a notification.
                        if recovered { onChange?(pid) }
                    }
                }
            }
        }
    }

    /// WindowServer can list a window before AX supplies an element for it.
    /// Reread its owner on demand, just as for a refused or pending subscription.
    func refreshUnobserved(in items: [SwitcherItem], accessibilityGranted: Bool) {
        guard generation != nil, accessibilityGranted else { return }
        let owners = SwitcherSupport.ownersWithUnobservedTitles(
            in: items, observed: observed, ownPID: ProcessInfo.processInfo.processIdentifier)
        for pid in owners { onChange?(pid) }
    }

    func stop() {
        lifecycleLock.withLock { generation = nil }
        for pid in Array(elements.keys) { remove(pid: pid) }
    }

    private func remove(pid: pid_t) {
        pending.removeValue(forKey: pid)
        observed.removeValue(forKey: pid)
        elements.removeValue(forKey: pid)
        detach(pid: pid)
    }

    private func detach(pid: pid_t) {
        if let observer = observers.removeValue(forKey: pid) {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(observer), .commonModes)
        }
    }
}
