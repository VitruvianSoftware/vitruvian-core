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
