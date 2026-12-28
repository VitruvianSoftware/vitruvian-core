// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import VitruvianAtriumCore
import VitruvianAtriumServices

/// The switcher's background window inventory: the guards around its
/// WindowServer subscription and Space tracking, and the selection a session
/// makes from the remembered windows with the preferences of the moment. Run
/// on the shipped types with synthetic windows; nothing subscribes to the
/// window server or reads a real window.
enum SwitcherRememberedSelectionTests {
    private static func window(
        _ id: CGWindowID,
        pid: pid_t? = nil,
        hiddenSpace: Bool = false,
        fullscreen: Bool = false,
        minimized: Bool = false,
        hiddenApp: Bool = false,
        x: CGFloat = 0
    ) -> SwitcherItem {
        SwitcherItem.window(
            id: id,
            title: "Window \(id)",
            appName: "App \(pid ?? pid_t(id))",
            pid: pid ?? pid_t(id),
            isOnScreen: !hiddenSpace && !minimized && !hiddenApp,
            isAppHidden: hiddenApp,
            isMinimized: minimized,
            isFullscreen: fullscreen,
            frame: CGRect(x: x, y: 0, width: 800, height: 600)).withHiddenSpaceState(hiddenSpace)
    }

    static func run(_ suite: TestSuite) {
        guardChecks(suite)
        selectionChecks(suite)
        ownWindowScreenChanges(suite)
        openingDuringDiscovery(suite)
        frontmostHelperRules(suite)
    }

    private static func guardChecks(_ suite: TestSuite) {
        let lifetime = SwitcherNotificationLifetime()
        lifetime.start()
        let queued = lifetime.current
        lifetime.stop()
        suite.expect(queued != nil && lifetime.current == nil, "a stopped switcher has no event lifetime to enqueue")
        lifetime.start()
        suite.expect(lifetime.current != queued, "work queued before disabling cannot deliver into a new session")
        var watch = SwitcherWindowWatch()
        var requests = 0
        let failed = watch.update(to: [4]) { _ in requests += 1; return false }
        let retried = watch.update(to: [4]) { _ in requests += 1; return true }
        let unchanged = watch.update(to: [4]) { _ in requests += 1; return false }
        suite.expect(!failed && retried && unchanged && requests == 2,
                     "a rejected notification subscription retries and an accepted subscription is reused")
        var spaces = SwitcherInventorySpaces()
        _ = spaces.changed(to: [1], notified: false)
        let inFlightRevision = spaces.revision
        suite.expect(spaces.changed(to: [2], notified: false) && spaces.revision != inFlightRevision,
                     "a shortcut detects a Space change before the notification and invalidates an in-flight scan")
        let newRevision = spaces.revision
        suite.expect(!spaces.changed(to: [2], notified: true) && spaces.revision == newRevision,
                     "a duplicate Space notification keeps the new Space's pending scan")
        suite.expect(spaces.changed(to: nil, notified: true) && spaces.changed(to: nil, notified: true)
                     && !spaces.changed(to: nil, notified: false),
                     "a system without Space IDs refreshes on notifications and can still open the switcher")
        let finder = SwitcherItem.appOnly(appName: "Finder", pid: 7)
        suite.expect(SwitcherWindowSelection.contains(finder, in: [window(42, pid: 7)]) &&
                     !SwitcherWindowSelection.contains(finder, in: [window(42, pid: 8)]) &&
                     !SwitcherWindowSelection.contains(window(41, pid: 7), in: [window(42, pid: 7)]),
                     "a windowless Finder selection follows its first window, while closed windows and apps stay gone")
        for number in [Int.min, -1, 0, Int.max, Int(UInt32.max) + 1] {
            suite.expect(!SwitcherWindowEvents.matchesWindowNumber(number, windowID: 1),
                         "an unavailable AppKit window number \(number) safely remains unmatched")
        }
        suite.expect(SwitcherWindowEvents.matchesWindowNumber(42, windowID: 42),
                     "an allocated AppKit window matches its WindowServer ID")
        suite.expect(!SwitcherWindowEvents.matchesWindowNumber(42, windowID: 43),
                     "another allocated window remains distinct")
    }

    private static func selectionChecks(_ suite: TestSuite) {
        let domain = "vitru.tests.switcher-remembered-selection"
        guard let defaults = ScratchDefaults.suite(named: domain) else {
            suite.expect(false, "a scratch preferences suite opens for the remembered selection")
            return
        }
        defaults.removePersistentDomain(forName: domain)
        defer { defaults.removePersistentDomain(forName: domain) }
        var history: [CGWindowID] = []
        defaults.set("finder", forKey: DefaultsKey.switcherWindowlessApps)
        defaults.set(true, forKey: DefaultsKey.switcherCurrentSpaceOnly)
        defaults.set(true, forKey: DefaultsKey.switcherShowFullscreenWindows)
        defaults.set("hidden", forKey: DefaultsKey.switcherMinimizedPlacement)
        defaults.set(true, forKey: DefaultsKey.switcherTreatHiddenAppsLikeMinimized)
        var remembered = WindowEnumerator.WindowList(
            items: [window(1), window(2), window(3, hiddenSpace: true, fullscreen: true),
                    window(4, hiddenSpace: true, fullscreen: true), window(5, minimized: true),
                    window(6, hiddenApp: true), .appOnly(appName: "Finder", pid: 7),
                    .appOnly(appName: "Other", pid: 8)],
            sourceItems: [])
        remembered.nativeFullscreenWindowIDs = [3]
        remembered.bundleIdentifiers = [7: Defaults.finderBundleIdentifier, 8: "test.other"]
        func select(
            scope: SwitcherSessionScope = .allApps,
            frontmostPID: pid_t = 1,
            focused: CGWindowID? = 1,
            display: WindowEnumerator.DisplayScope? = nil
        ) -> WindowEnumerator.WindowList {
            SwitcherWindowSelection.select(
                remembered: remembered,
                scope: scope,
                frontmostPID: frontmostPID,
                focusedWindowID: focused,
                displayScope: display,
                defaults: defaults,
                orderByUse: { windows, frontToBack in
                    let entries = windows.map { WindowUseOrder.Entry(windowID: $0.windowID, pid: $0.pid) }
                    return WindowUseOrder.order(entries, windowHistory: history, appHistory: [],
                                                frontToBack: frontToBack.windows)
                        .map { windows[$0] }
                })
        }
        let original = select()
        suite.expect(original.items.map(\.id) == ["w:1", "w:2", "w:3", "a:7"],
                     "remembered windows retain desktop, native fullscreen, minimized, hidden-app and Finder rules")
        defaults.set(["test.other": "showWithoutWindows"], forKey: DefaultsKey.switcherAppRules)
        suite.expect(select().items.contains { $0.pid == 8 }, "a windowless per-app override applies at shortcut press")
        defaults.set([Defaults.finderBundleIdentifier: "hidden"], forKey: DefaultsKey.switcherAppRules)
        suite.expect(!select().items.contains { $0.pid == 7 }, "a newly hidden app is filtered from remembered results")

        defaults.removePersistentDomain(forName: domain)
        defaults.set("all", forKey: DefaultsKey.switcherWindowlessApps)
        remembered = WindowEnumerator.WindowList(items: [window(1), window(2), window(3)], sourceItems: [])
        history = [3, 1, 2]
        suite.expect(select().items.compactMap(\.windowID) == [1, 3, 2],
                     "live recent-use history sorts the remembered list before selecting the next window")
        history = [2, 1, 3]
        suite.expect(select().items.compactMap(\.windowID) == [1, 2, 3],
                     "a later shortcut sees focus changes made since discovery")

        remembered = WindowEnumerator.WindowList(items: [window(1), window(2, x: 1000)], sourceItems: [])
        let displays = WindowEnumerator.DisplayScope(
            bounds: [CGRect(x: 0, y: 0, width: 1000, height: 800), CGRect(x: 1000, y: 0, width: 1000, height: 800)],
            targetIndex: 1)
        let onDisplay = select(display: displays)
        suite.expect(onDisplay.items.map(\.id) == ["w:2"] && onDisplay.sourceItems.contains { $0.windowID == 1 },
                     "display filtering retains the foreground source for activation")

        remembered = WindowEnumerator.WindowList(items: [window(1), window(2, pid: 1), window(3)], sourceItems: [])
        defaults.set(true, forKey: DefaultsKey.switcherMergeTabs)
        suite.expect(select().items.count == 2, "merged sessions show one representative per app")
        suite.expect(select(scope: .frontmostApp).items.compactMap(\.windowID) == [1, 2],
                     "the front-app shortcut retains its individual windows")
        defaults.set(true, forKey: DefaultsKey.switcherSimpleMode)
        suite.expect(Set(select().items.compactMap(\.windowID)) == [1, 2, 3],
                     "simple grouped mode retains backing windows for navigation")

        defaults.removePersistentDomain(forName: domain)
        history = []
        remembered = WindowEnumerator.WindowList(
            items: (1...80).map { window(CGWindowID($0), pid: 1) } + [window(300)], sourceItems: [])
        let capped = select()
        suite.expect(capped.items.count == WindowEnumerator.maximumCount && capped.items.contains { $0.pid == 300 },
                     "the visible cap reserves an entry for another app on a crowded desktop")
    }

    private final class Requests { var requests: [pid_t?] = [] }

    /// One of the app's windows as AppKit describes it, without showing it.
    private final class OwnWindow: NSWindow {
        var number = 42
        var takesKey = true
        var shown = true
        override var windowNumber: Int { number }
        override var canBecomeKey: Bool { takesKey }
        override var isVisible: Bool { shown }
        override var isMiniaturized: Bool { false }

        init() {
            super.init(contentRect: CGRect(x: 0, y: 0, width: 640, height: 480), styleMask: .titled,
                       backing: .buffered, defer: true)
            isReleasedWhenClosed = false
        }
    }

    /// Manual queues and synthetic desktop state for `SwitcherWindowInventory`.
    nonisolated private final class InventoryDesk: @unchecked Sendable {
        var items: [SwitcherItem] = []
        var reads: [pid_t?] = []
        var regularPIDs: Set<pid_t> = []
        var deliver: (@MainActor @Sendable (SwitcherWindowEvents.Event) -> Void)?
        var discoveries: [() -> Void] = []
        var scans: [() -> Void] = []
        var deliveries: [@MainActor () -> Void] = []
        var debounce: [@MainActor () -> Void] = []

        func drainDiscoveries() { while !discoveries.isEmpty { discoveries.removeFirst()() } }
        func drainScans() { while !scans.isEmpty { scans.removeFirst()() } }
        @MainActor func drainDeliveries() { while !deliveries.isEmpty { deliveries.removeFirst()() } }
        @MainActor func drainDebounce() { while !debounce.isEmpty { debounce.removeFirst()() } }
    }

    private static func openingDuringDiscovery(_ suite: TestSuite) {
        let domain = "vitru.tests.switcher-opening-\(UUID().uuidString)"
        guard let defaults = ScratchDefaults.suite(named: domain) else {
            suite.expect(false, "a scratch preferences suite opens for openingDuringDiscovery")
            return
        }
        defaults.removePersistentDomain(forName: domain)
        defer { defaults.removePersistentDomain(forName: domain) }
        defaults.set("off", forKey: DefaultsKey.switcherWindowlessApps)
        defaults.set(["test.excluded": "hidden"], forKey: DefaultsKey.switcherAppRules)

        let desk = InventoryDesk()
        let other = window(1, pid: 9), new = window(2, pid: 10)
        desk.regularPIDs = [10]
        desk.items = [other]
        let env = SwitcherWindowInventory.Environment(
            startEvents: { handler in
                desk.deliver = handler
                return true
            },
            watchEvents: { _ in true },
            stopEvents: { desk.deliver = nil },
            visibleSpaces: { [1] },
            ownWindows: { [] },
            frontmostPID: { nil },
            focusedWindows: { [] },
            recordFocus: { _, _ in },
            accessibilityGranted: { false },
            runningApplications: { [] },
            snapshot: {
                WindowEnumerator.Snapshot(accessibilityGranted: false, runningApps: [], ownWindowTitles: [:],
                                          screenFrames: [], displayIDsByUUID: [:])
            },
            rememberWindows: { _, filterPID, _ in
                desk.reads.append(filterPID)
                return .init(items: desk.items.filter { filterPID == nil || $0.pid == filterPID }, sourceItems: [])
            },
            windowInfo: { id in
                guard let owner = desk.items.first(where: { $0.windowID == id })?.pid else { return nil }
                return (owner, 0)
            },
            isRegularApp: { desk.regularPIDs.contains($0) },
            observeWorkspace: false,
            enqueueDiscovery: { desk.discoveries.append($0) },
            enqueueScan: { desk.scans.append($0) },
            enqueueMain: { work in desk.deliveries.append(work) },
            scheduleDebounce: { work in
                var cancelled = false
                desk.debounce.append { if !cancelled { work() } }
                return { cancelled = true }
            }
        )
        let inventory = SwitcherWindowInventory(environment: env, defaults: defaults)
        defer {
            inventory.onReady = nil
            inventory.stop()
        }
        func finishScan() {
            desk.drainScans()
            desk.drainDeliveries()
        }
        inventory.start()
        suite.expect(inventory.excludesFrontmostApp(pid: new.pid, regularBundleIdentifier: "test.excluded")
                     && !inventory.isReady && desk.reads.isEmpty && desk.debounce.isEmpty
                     && desk.scans.count == 1,
                     "Never show resolves a regular front app before the startup scan without requesting another read")
        finishScan()

        var pending: UInt64?
        var results: [UInt64: [CGWindowID]] = [:]
        func resume() {
            guard let generation = pending, inventory.readyForSession(currentSpaceOnly: true),
                  let selection = inventory.selection(for: generation, scope: .frontmostApp,
                                                      frontmostPID: new.pid, displayScope: nil) else { return }
            results[generation] = selection.list.items.compactMap(\.windowID)
            pending = nil
        }
        inventory.onReady = { _ in resume() }
        func press(_ generation: UInt64) {
            pending = generation
            resume()
        }

        // An earlier scan already saw the old desktop, but main has not yet adopted it.
        desk.deliver?(.membershipChanged)
        desk.drainDebounce()
        desk.drainScans()
        desk.items.append(new)
        desk.deliver?(.changed(2))
        press(1)
        suite.expect(pending == 1 && inventory.isReady && desk.discoveries.count == 1,
                     "the shortcut waits for the new front-app window while its owner is still being discovered")
        desk.drainDeliveries()
        suite.expect(pending == 1 && results.isEmpty,
                     "a scan captured before the shortcut cannot confirm its empty list")
        desk.drainDiscoveries()
        desk.drainDeliveries()
        desk.drainDebounce()
        finishScan()
        suite.expect(results[1] == [2] && desk.reads == [nil, nil, nil],
                     "one coalesced scan delivers the new window to the original shortcut")

        // A nonempty selection stays on the remembered path even during an invalidation.
        desk.deliver?(.changed(2))
        press(2)
        suite.expect(results[2] == [2] && desk.reads.count == 3 && desk.scans.isEmpty,
                     "a warm shortcut opens immediately during the event debounce")
        desk.drainDebounce()
        finishScan()
        suite.expect(desk.reads == [nil, nil, nil, new.pid],
                     "the successful warm shortcut leaves the scheduled refresh scoped to the changed app")

        desk.deliver?(.destroyed(2))
        desk.items = [other]
        desk.drainDebounce()
        finishScan()
        // A shortcut can beat even the window-created notification. Its fresh scan may be
        // superseded by another shortcut after the worker captured an empty desktop.
        press(3)
        desk.drainDebounce()
        desk.drainScans()
        press(4)
        desk.drainDeliveries()
        suite.expect(pending == 4 && results[3] == nil && results[4] == nil,
                     "an older shortcut's empty result cannot consume its replacement")
        desk.items.append(new)
        desk.drainDebounce()
        finishScan()
        suite.expect(results[3] == nil && results[4] == [2],
                     "the replacement gets the new window even before its creation notification arrives")

        desk.deliver?(.destroyed(2))
        desk.items = [other]
        press(5)
        desk.drainDebounce()
        finishScan()
        suite.expect(results[5] == [] && pending == nil && desk.debounce.isEmpty && desk.scans.isEmpty,
                     "a still-empty front-app scope finishes once without queuing another scan")

        press(6)
        desk.drainDebounce()
        desk.drainScans()
        // This scan belongs to the shortcut, but a window appeared after it captured the desktop.
        desk.items.append(new)
        desk.deliver?(.changed(2))
        desk.drainDeliveries()
        suite.expect(pending == 6 && results[6] == nil,
                     "a window discovered after the confirmation captured an empty list keeps the shortcut pending")
        desk.drainDiscoveries()
        desk.drainDeliveries()
        desk.drainDebounce()
        finishScan()
        suite.expect(pending == nil && results[6] == [2],
                     "the next scan includes the window that appeared during confirmation")

        desk.deliver?(.destroyed(2))
        desk.items = [other]
        let previousReads = desk.reads.count
        press(7)
        desk.drainDebounce()
        desk.drainScans()
        desk.deliver?(.changed(99)) // Gone before its owner can be looked up.
        desk.drainDeliveries()
        suite.expect(pending == 7, "a discovery already known at confirmation keeps the shortcut pending")
        desk.drainDiscoveries()
        desk.drainDeliveries()
        desk.drainDebounce()
        desk.drainScans()
        desk.deliver?(.changed(1)) // Another app changes during the final scan.
        desk.drainDeliveries()
        suite.expect(results[7] == [] && pending == nil && desk.reads.count == previousReads + 2,
                     "an ignored discovery wakes the shortcut and later background traffic cannot extend its final read")
        desk.drainDebounce()
        finishScan()
        suite.expect(Array(desk.reads.dropFirst(previousReads)) == [nil, nil, other.pid] && desk.debounce.isEmpty,
                     "only the other app is refreshed after the shortcut has finished")
    }

    private static func frontmostHelperRules(_ suite: TestSuite) {
        let domain = "vitru.tests.switcher-front-helper-\(UUID().uuidString)"
        guard let defaults = ScratchDefaults.suite(named: domain) else {
            suite.expect(false, "a scratch preferences suite opens for frontmostHelperRules")
            return
        }
        defaults.removePersistentDomain(forName: domain)
        defer { defaults.removePersistentDomain(forName: domain) }

        let hosted = SwitcherItem.window(id: 5, title: "Document", appName: "Editor",
                                         pid: 10, windowOwnerPID: 11, isOnScreen: true, frame: .zero)
        var remembered = WindowEnumerator.WindowList(items: [hosted], sourceItems: [])
        remembered.bundleIdentifiers = [10: "test.editor", 11: "test.helper", 12: "test.helper"]
        func excluded(_ pid: pid_t, regularBundleIdentifier: String? = nil) -> Bool {
            SwitcherWindowSelection.excludesFrontmostApp(pid: pid, regularBundleIdentifier: regularBundleIdentifier,
                                                         remembered: remembered, defaults: defaults)
        }

        defaults.set(["test.editor": "hidden"], forKey: DefaultsKey.switcherAppRules)
        suite.expect(excluded(10) && excluded(11), "the host and its known helper both use the host's Never show rule")
        defaults.set(["test.helper": "hidden", "test.editor": "windowsOnly"], forKey: DefaultsKey.switcherAppRules)
        suite.expect(!excluded(11) && !excluded(12),
                     "a helper's own rule cannot hide its allowed host or preempt discovery of an unknown host")
        suite.expect(!excluded(10, regularBundleIdentifier: "test.editor"),
                     "a Windows only app can still gain its first window")
        defaults.set(["test.editor": "showWithoutWindows"], forKey: DefaultsKey.switcherAppRules)
        suite.expect(!excluded(10, regularBundleIdentifier: "test.editor"),
                     "Show without windows leaves the front-app shortcut available")
    }
    private static func ownWindowScreenChanges(_ suite: TestSuite) {
        let editor = OwnWindow()
        suite.expect(WindowEnumerator.ownWindowID(for: editor) == 42,
                     "a visible titled capture editor is eligible for the inventory")
        let pid = ProcessInfo.processInfo.processIdentifier
        let inventory = Requests()
        let center = NotificationCenter()
        let observers = SwitcherWindowInventory.observeScreenChanges(in: center) { inventory.requests.append($0) }
        defer { for observer in observers { center.removeObserver(observer) } }
        center.post(name: NSWindow.didMoveNotification, object: editor)
        suite.expect(inventory.requests.isEmpty, "ordinary movement leaves the inventory idle")
        center.post(name: NSWindow.didChangeScreenNotification, object: editor)
        suite.expect(inventory.requests == [pid], "a screen change refreshes only the editor's process")

        let helpers: [(String, (OwnWindow) -> Void)] = [
            ("the Switcher panel", {
                $0.styleMask = .borderless
                $0.level = .statusBar
            }),
            ("a borderless window", { $0.styleMask = .borderless }),
            ("a floating titled window", { $0.level = .floating }),
            ("a window unable to become key", { $0.takesKey = false }),
            ("a hidden window", { $0.shown = false }),
            ("an unallocated window", { $0.number = -1 }),
        ]
        for (name, configure) in helpers {
            let helper = OwnWindow()
            helper.number = 43
            configure(helper)
            center.post(name: NSWindow.didChangeScreenNotification, object: helper)
            suite.expect(inventory.requests == [pid], "a screen change for \(name) leaves the inventory idle")
        }
        center.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        suite.expect(inventory.requests == [pid, nil], "a display configuration change still refreshes the whole inventory")
    }
}
