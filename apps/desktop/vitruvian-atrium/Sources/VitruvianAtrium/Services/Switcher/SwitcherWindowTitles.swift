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
    private let queue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.switcher.titles", qos: .utility)
    private let lifecycleLock = NSLock()
    /// Written on main under `lifecycleLock`, and read under it on `queue`.
    nonisolated(unsafe) private var generation = UUID()
    var onChange: ((pid_t) -> Void)?

    nonisolated private static let callback: AXObserverCallback = { _, element, _, context in
        guard let context else { return }
        let watcher = Unmanaged<SwitcherWindowTitles>.fromOpaque(context).takeUnretainedValue()
        var pid: pid_t = 0
        AXUIElementGetPid(element, &pid)
        let owner = pid
        // The observer's source is on the main run loop.
        MainActor.assumeIsolated { watcher.onChange?(owner) }
    }

    func update(_ current: [CGWindowID: AXUIElement]) {
        var grouped: [pid_t: [CGWindowID: AXUIElement]] = [:]
        for (id, element) in current {
            var pid: pid_t = 0
            AXUIElementGetPid(element, &pid)
            grouped[pid, default: [:]][id] = element
        }
        for pid in Set(elements.keys).subtracting(grouped.keys) { remove(pid: pid) }
        for (pid, windows) in grouped {
            if let previous = elements[pid], observers[pid] != nil || pending[pid] != nil,
               previous.count == windows.count,
               windows.allSatisfy({ id, element in previous[id].map { CFEqual($0, element) } == true }) {
                continue
            }
            elements[pid] = windows
            let request = UUID()
            let generation = generation
            pending[pid] = request
            let watched = SwitcherAXHandoff(value: Array(windows.values))
            queue.async { [self] in
                guard lifecycleLock.withLock({ self.generation == generation }) else { return }
                var created: AXObserver?
                let result = AXObserverCreate(pid, SwitcherWindowTitles.callback, &created)
                if result == .success, let created {
                    let context = Unmanaged.passUnretained(self).toOpaque()
                    for element in watched.value {
                        AXUIElementSetMessagingTimeout(element, 0.1)
                        _ = AXObserverAddNotification(created, element, kAXTitleChangedNotification as CFString, context)
                    }
                }
                let handoff = SwitcherAXHandoff(value: created)
                DispatchQueue.main.async { [self] in
                    guard self.generation == generation, pending[pid] == request else { return }
                    detach(pid: pid)
                    pending.removeValue(forKey: pid)
                    if let observer = handoff.value {
                        observers[pid] = observer
                        CFRunLoopAddSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(observer), .commonModes)
                    }
                }
            }
        }
    }

    func stop() {
        lifecycleLock.withLock { generation = UUID() }
        for pid in Array(elements.keys) { remove(pid: pid) }
    }

    private func remove(pid: pid_t) {
        pending.removeValue(forKey: pid)
        elements.removeValue(forKey: pid)
        detach(pid: pid)
    }

    private func detach(pid: pid_t) {
        if let observer = observers.removeValue(forKey: pid) {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(observer), .commonModes)
        }
    }
}
