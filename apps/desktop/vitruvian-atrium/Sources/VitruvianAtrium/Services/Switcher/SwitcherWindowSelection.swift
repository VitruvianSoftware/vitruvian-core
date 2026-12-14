// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import VitruvianAtriumCore

/// Turns the inventory's remembered windows into one session's list, with the
/// switcher's preferences as they are at the moment the shortcut is pressed.
package enum SwitcherWindowSelection {
    /// Whether a session's entry is still among the remembered windows. An
    /// app-only entry (a windowless Finder) follows the app's first window.
    package static func contains(_ selected: SwitcherItem, in current: [SwitcherItem]) -> Bool {
        current.contains { $0.id == selected.id || (selected.isAppEntry && $0.pid == selected.pid) }
    }

    /// `defaults` holds the switcher's preferences; `orderByUse` puts the
    /// windows in the order they were last used, the tracker's by default.
    package static func select(
        remembered: WindowEnumerator.WindowList,
        scope: SwitcherSessionScope,
        frontmostPID: pid_t,
        focusedWindowID: CGWindowID?,
        displayScope: WindowEnumerator.DisplayScope?,
        defaults: UserDefaults = .standard,
        orderByUse: ([SwitcherItem], WindowUseTracker.FrontToBack) -> [SwitcherItem] = {
            WindowEnumerator.orderByUse($0, frontToBack: $1)
        }
    ) -> WindowEnumerator.WindowList {
        let preferences = WindowEnumerator.SwitcherPreferences(defaults: defaults)
        let rules = SwitcherAppRule.rules(storedValue: defaults[Preferences.switcherAppRules])
        let windowlessMode = preferences.windowlessApps
        let candidates = remembered.items.filter(\.isAppEntry).map {
            SwitcherAppCandidate(pid: $0.pid, bundleIdentifier: remembered.bundleIdentifiers[$0.pid])
        }
        let windowlessPIDs = Set(SwitcherSupport.windowlessAppPIDs(
            mode: windowlessMode,
            candidates: candidates,
            pidsWithWindows: Set(remembered.items.filter { !$0.isAppEntry }.map(\.pid)),
            pidsWithWithheldWindows: [],
            desktopAppBundleIdentifier: Defaults.finderBundleIdentifier,
            appRules: rules))
        let currentSpaceOnly = preferences.currentSpaceOnly
        let showFullscreen = preferences.showFullscreenWindows
        let mergeWindows = defaults[Preferences.switcherMergeTabs]
        let groupByApp = scope == .allApps && mergeWindows
        let preservesGroupedWindows = SwitcherSupport.preservesGroupedWindowsDuringEnumeration(
            allApps: scope == .allApps,
            mergeWindowsByApp: mergeWindows,
            simpleMode: defaults[Preferences.switcherSimpleMode])
        let filtered = remembered.items.filter { item in
            if SwitcherSupport.hidesApp(bundleIdentifier: remembered.bundleIdentifiers[item.pid], appRules: rules) {
                return false
            }
            if item.isAppEntry, !windowlessPIDs.contains(item.pid) { return false }
            if currentSpaceOnly, item.isOnHiddenSpace,
               !(showFullscreen && item.windowID.map { remembered.nativeFullscreenWindowIDs.contains($0) } == true) {
                return false
            }
            return true
        }
        let sessionItems = SwitcherSupport.windowsForSession(filtered, scope: scope, frontmostPID: frontmostPID)
        let hiddenSpaceIDs = Set(sessionItems.filter(\.isOnHiddenSpace).compactMap(\.windowID))
        let frontToBack = WindowUseTracker.FrontToBack(windows: sessionItems.compactMap(\.windowID), apps: [])
        var list = WindowEnumerator.shaped(
            sessionItems,
            by: WindowEnumerator.Shaping(
                minimizedPlacement: preferences.minimizedPlacement,
                treatHiddenAppsLikeMinimized: preferences.treatHiddenAppsLikeMinimized,
                showFullscreenWindows: showFullscreen,
                groupByApp: groupByApp,
                preservingGroupedWindows: preservesGroupedWindows,
                windowlessApps: windowlessMode,
                maximumCount: WindowEnumerator.maximumCount,
                scopedToFrontmostPID: scope == .frontmostApp ? frontmostPID : nil,
                displayScope: displayScope,
                currentSpaceOnly: currentSpaceOnly,
                windowsOnly: scope == .allWindows),
            orderByUse: { orderByUse($0, frontToBack) },
            resolveSource: { items in
                SwitcherSupport.sessionSourceItem(
                    frontmostPID: frontmostPID,
                    focusedWindowID: focusedWindowID,
                    items: items)
            },
            isOnHiddenSpace: { hiddenSpaceIDs.contains($0) })
        list.activationSnapshot = remembered.activationSnapshot
        return list
    }
}
