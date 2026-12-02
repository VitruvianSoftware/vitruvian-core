// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore
import SwiftUI

/// The Chat menu: the inbox's keys, where the menu bar shows them; the View menu's space bar and labels; Undo,
/// which undoes the toast's action while it shows; and search: Search… (⌘K) in the Vitruvian Courier menu, Search in Chat…
/// (⌘F) in the Chat menu. (⌘⌥↓ and ⌘⌥↑ also move between chats; they are in MainWindow,
/// since a menu item has one key. E, x, ⇧J, ⇧K and ⌘A work on the list itself: see InboxList.)
struct InboxCommands: Commands {
    @ObservedObject var inbox: InboxModel
    @ObservedObject var login: LoginFlowModel
    @ObservedObject var spaces: SpacesModel
    @ObservedObject var preferences: InboxPreferences
    let ui: InboxUI
    @ObservedObject var search: SearchModel
    /// The open chat: ⌘Z and ⌘⇧Z act on its held (undo send) messages while it has some. (⌘C on a selected message
    /// is MainWindow's.)
    let conversation: ConversationModel
    @ObservedObject var lifecycle: SystemLifecycleModel
    @ObservedObject var menuCoordinator: AppMenuCoordinator
    let minimizeToMenuBar: @MainActor () -> Void
    @ObservedObject var hotkeys: HotkeyRegistry
    @ObservedObject var hotkeyDispatcher: HotkeyDispatcher
    /// Vitruvian Courier ▸ Check for Updates…, which names the newer version once a check has found one.
    @ObservedObject var updates: UpdateModel
    /// Opens Settings for the items that show a pane of it (`AppMenuCoordinator.openSettings`): each item hands it
    /// this menu's `openSettings` first, so Settings opens even if the main window never showed.
    let windowOpener: MainWindowOpener
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings

    var body: some Commands {
        CommandGroup(replacing: .appInfo) {
            Button(String(localized: "About Vitruvian Courier")) {
                openSettingsPane(.about)
            }
            .disabled(lifecycle.isLocked)
            // Installs the version on offer (or checks, when none is), and opens Settings ▸ About, where the
            // download's progress and any refusal show.
            Button(checkForUpdatesMenuTitle) {
                openSettingsPane(.updates)
                Task { await updates.menuItemChosen() }
            }
            .disabled(lifecycle.isLocked || updates.isBusy)
        }
        CommandGroup(replacing: .appSettings) {
            Button(String(localized: "Settings…")) {
                dispatch("Settings")
            }
            .registryShortcut("Settings", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Settings"))
        }
        // 02 §3.1's Accounts…, Search…, and Lock App, after Settings.
        CommandGroup(after: .appSettings) {
            Button(String(localized: "Accounts…")) {
                openSettingsPane(.accounts)
            }
            .disabled(lifecycle.isLocked)

            Button(String(localized: "Search…")) {
                dispatch("Search")
            }
            .registryShortcut("Search", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Search"))

            Button(String(localized: "Command Bar…")) {
                dispatch(HotkeyID.commandBar)
            }
            .registryShortcut(HotkeyID.commandBar, in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform(HotkeyID.commandBar))

            Button(String(localized: "Focus Vitruvian Courier")) {
                dispatch("Focus App")
            }
            .registryShortcut("Focus App", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Focus App"))

            Button(String(localized: "Focus Vitruvian Courier and Command Bar")) {
                dispatch("Focus App and Command Bar")
            }
            .registryShortcut("Focus App and Command Bar", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Focus App and Command Bar"))

            Divider()

            Button(lifecycle.isLocked ? String(localized: "Unlock Vitruvian Courier…") : String(localized: "Lock App")) {
                if lifecycle.isLocked {
                    _ = bringMainWindowForward()
                }
                Task { await menuCoordinator.lockOrUnlockApp() }
            }
        }
        // Minimize to Menu Bar goes in the group it sits beside: a group placed before one the app also replaces
        // never shows (MenuBarAuditTests).
        CommandGroup(replacing: .appTermination) {
            Button(String(localized: "Minimize to Menu Bar")) {
                dispatch("Minimize To Menu Bar")
            }
            .registryShortcut("Minimize To Menu Bar", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Minimize To Menu Bar"))
            Button(String(localized: "Quit Vitruvian Courier")) {
                dispatch("Quit App")
            }
            .registryShortcut("Quit App", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Quit App"))
        }
        // The first-run window has its own button; once a network is linked, this is the way to add another.
        CommandGroup(replacing: .newItem) {
            Button(String(localized: "New Chat")) {
                dispatch("Chat: Start New")
            }
            .registryShortcut("Chat: Start New", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Chat: Start New"))

            Button(String(localized: "New Group or Blast…")) {
                dispatch("Chat: Create New Group")
            }
            .registryShortcut("Chat: Create New Group", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Chat: Create New Group"))

            Button(String(localized: "Open Chat in New Window"), action: menuCoordinator.openChatInNewWindow)
                .disabled(conversation.roomID == nil || lifecycle.isLocked)

            Divider()

            Button(String(localized: "Add a Network…"), action: inbox.addNetwork)
                .disabled(inbox.accounts.isEmpty || login.screen != .closed || lifecycle.isLocked)
        }
        // File ▸ Close (⌘W) and Close All (⌥⌘W) are the system's own: a detached chat window closes through them too
        // (DetachedWindows' windowWillClose), so the app adds no second pair.
        // ⌘Z takes back my newest held message while the open chat has one (undo send); otherwise it undoes what
        // the toast says was just done, and otherwise it is the text's own undo. ⌘⇧Z sends the held messages now,
        // or else is the text's redo.
        CommandGroup(replacing: .undoRedo) {
            Button(String(localized: "Undo")) {
                dispatch("Undo Pending Send")
            }
            .registryShortcut("Undo Pending Send", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Undo Pending Send"))
            Button(String(localized: "Redo")) {
                if let composer = hotkeyDispatcher.heldComposer {
                    Task { await composer.sendHeldNow() }
                } else {
                    NSApp.sendAction(Selector(("redo:")), to: nil, from: nil)
                }
            }
            .keyboardShortcut("z", modifiers: [.command, .shift])
            .disabled(lifecycle.isLocked)
        }
        CommandGroup(before: .sidebar) {
            Button(spaceBarMenuTitle) {
                dispatch("Toggle Space Bar")
            }
            .registryShortcut("Toggle Space Bar", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Toggle Space Bar"))
            Button(sidebarMenuTitle) {
                dispatch("Toggle Sidebar")
            }
            .registryShortcut("Toggle Sidebar", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Toggle Sidebar"))
            Button(incognitoMenuTitle) {
                dispatch("Toggle Incognito Mode")
            }
            .registryShortcut("Toggle Incognito Mode", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Toggle Incognito Mode"))
            Button(String(localized: "Edit Spaces…")) {
                spaces.isEditing = true
                openWindow(id: WindowID.editSpaces)
            }
            .disabled(lifecycle.isLocked)
            Button(String(localized: "Edit Labels…")) { openWindow(id: WindowID.editLabels) }
                .disabled(lifecycle.isLocked)
            Button(String(localized: "New Label…")) {
                openWindow(id: WindowID.label, value: LabelWindowTarget.new(applyTo: []))
            }
            .disabled(lifecycle.isLocked)
            Divider()
            Button(String(localized: "Zoom In")) {
                dispatch(HotkeyID.zoomIn)
            }
            .registryShortcut(HotkeyID.zoomIn, in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform(HotkeyID.zoomIn))
            Button(String(localized: "Zoom Out")) {
                dispatch(HotkeyID.zoomOut)
            }
            .registryShortcut(HotkeyID.zoomOut, in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform(HotkeyID.zoomOut))
            Button(String(localized: "Actual Size")) {
                dispatch(HotkeyID.resetZoom)
            }
            .registryShortcut(HotkeyID.resetZoom, in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform(HotkeyID.resetZoom))
            Divider()
            // Reconnects the engine and reads everything again; the app itself keeps running.
            Button(String(localized: "Reload App")) {
                dispatch(HotkeyID.reloadApp)
            }
            .registryShortcut(HotkeyID.reloadApp, in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform(HotkeyID.reloadApp))
            Divider()
        }
        CommandMenu(String(localized: "Chat")) {
            Button(String(localized: "Next Chat")) { dispatch("Select Next Chat") }
                .registryShortcut("Select Next Chat", in: hotkeys)
                .disabled(!hotkeyDispatcher.canPerform("Select Next Chat"))
            Button(String(localized: "Previous Chat")) { dispatch("Select Previous Chat") }
                .registryShortcut("Select Previous Chat", in: hotkeys)
                .disabled(!hotkeyDispatcher.canPerform("Select Previous Chat"))
            Button(String(localized: "Next Unread Chat")) { dispatch("Select Next Unread Chat") }
                .registryShortcut("Select Next Unread Chat", in: hotkeys)
                .disabled(!hotkeyDispatcher.canPerform("Select Next Unread Chat"))
            Button(String(localized: "Show Unread Threads")) { dispatch(HotkeyID.showUnreadThreads) }
                .registryShortcut(HotkeyID.showUnreadThreads, in: hotkeys)
                .disabled(!hotkeyDispatcher.canPerform(HotkeyID.showUnreadThreads))
            Button(String(localized: "Previous Viewed Chat")) { dispatch("History: Previous Chat") }
                .registryShortcut("History: Previous Chat", in: hotkeys)
                .disabled(!hotkeyDispatcher.canPerform("History: Previous Chat"))
            Button(String(localized: "Next Viewed Chat")) { dispatch("History: Next Chat") }
                .registryShortcut("History: Next Chat", in: hotkeys)
                .disabled(!hotkeyDispatcher.canPerform("History: Next Chat"))
            Menu(String(localized: "Go to Chat")) {
                if hotkeyDispatcher.canPerform("Switch First 9 Chats Modifier") {
                    let chatMod = modifierFlags(for: "Switch First 9 Chats Modifier", fallback: .control)
                    ForEach(Array(inbox.rows.prefix(9).enumerated()), id: \.element.id) { index, row in
                        Button(row.name.isEmpty ? String(localized: "Unnamed chat") : row.name) {
                            _ = hotkeyDispatcher.performSwitchChat(number: index + 1)
                        }
                        .keyboardShortcut(KeyEquivalent(Character(String(index + 1))), modifiers: chatMod)
                    }
                }
            }
            .disabled(!hotkeyDispatcher.canPerform("Switch First 9 Chats Modifier"))
            // The open chat's messages; with none open, every chat (as ⌘K). MainWindow also takes ⌘F, so that it
            // wins over the Edit menu's Find while typing.
            Button(String(localized: "Search in Chat…")) {
                dispatch("Search: Room")
            }
            .registryShortcut("Search: Room", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Search: Room"))
            // Replies in followed threads notify; this follows every thread of the open chat (on this Mac only).
            if conversation.followsAllThreads == true {
                Button(String(localized: "Unfollow All Threads")) { conversation.setFollowingAllThreads(false) }
                    .disabled(lifecycle.isLocked)
            } else {
                Button(String(localized: "Follow All Threads")) { conversation.setFollowingAllThreads(true) }
                    .disabled(lifecycle.isLocked || conversation.followsAllThreads == nil)
            }
            Divider()
            actions
                .disabled(lifecycle.isLocked)
            Divider()
            selecting
                .disabled(lifecycle.isLocked)
            Divider()
            sweeps
                .disabled(lifecycle.isLocked)
            Divider()
            filters
                .disabled(lifecycle.isLocked)
            Divider()
            spaceKeys
                .disabled(lifecycle.isLocked)
        }
        // Vitruvian Courier has no help book, so the standard Help ▸ Vitruvian Courier Help would only say that help isn't available.
        CommandGroup(replacing: .help) {
            Button(String(localized: "Report a Problem…")) {
                dispatch("Report a Problem")
            }
            .registryShortcut("Report a Problem", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Report a Problem"))

            Button(String(localized: "Send Feedback…")) {
                dispatch(HotkeyID.sendFeedback)
            }
            .registryShortcut(HotkeyID.sendFeedback, in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform(HotkeyID.sendFeedback))

            Button(String(localized: "Keyboard Shortcuts")) {
                dispatch("Keyboard Shortcuts")
            }
            .registryShortcut("Keyboard Shortcuts", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Keyboard Shortcuts"))

            Button(String(localized: "Privacy & Security")) {
                openSettingsPane(.privacy)
            }
            .disabled(lifecycle.isLocked)

            Button(String(localized: "Changelog")) {
                openSettingsPane(.changelog)
            }
            .disabled(lifecycle.isLocked)
        }
    }

    /// Settings at `section`, through SwiftUI's `openSettings` (MainWindowOpener.showSettings).
    private func openSettingsPane(_ section: SettingsSection) {
        windowOpener.registerSettings { [openSettings] in openSettings() }
        menuCoordinator.openSettings(section)
    }

    private func dispatch(_ id: String) {
        windowOpener.registerSettings { [openSettings] in openSettings() }
        hotkeyDispatcher.bringMainWindowForward = { [ui, openWindow] in
            guard !ui.isMainWindowKey else { return true }
            NSApp.activate()
            openWindow(id: "main")
            return false
        }
        _ = hotkeyDispatcher.perform(id)
    }

    private func modifierFlags(for id: String, fallback: EventModifiers) -> EventModifiers {
        guard let chord = hotkeys.primaryChord(for: id) else { return fallback }
        var mods: EventModifiers = []
        if chord.command { mods.insert(.command) }
        if chord.shift { mods.insert(.shift) }
        if chord.option { mods.insert(.option) }
        if chord.control { mods.insert(.control) }
        return mods.isEmpty ? fallback : mods
    }

    /// The panel is drawn over the main window, so search first brings it forward (making it again if it was
    /// closed). True when it already was in front.
    private func bringMainWindowForward() -> Bool {
        guard !ui.isMainWindowKey else { return true }
        NSApp.activate()
        openWindow(id: "main")
        return false
    }

    var checkForUpdatesMenuTitle: String {
        guard !lifecycle.isLocked, case let .available(version) = updates.phase else {
            return String(localized: "Check for Updates…")
        }
        return String(localized: "Update to Vitruvian Courier \(version.description)…")
    }

    // MARK: The open chat (or the chats selected)

    var spaceBarMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Show Space Bar") }
        return preferences.showSpaceBar ? String(localized: "Hide Space Bar") : String(localized: "Show Space Bar")
    }

    var sidebarMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Show Sidebar") }
        return menuCoordinator.isSidebarVisible ? String(localized: "Hide Sidebar") : String(localized: "Show Sidebar")
    }

    var incognitoMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Turn On Incognito Mode") }
        return conversation.incognitoIsOn ? String(localized: "Turn Off Incognito Mode") : String(localized: "Turn On Incognito Mode")
    }

    var archiveMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Archive") }
        let rows = inbox.targetRows()
        let allArchived = !rows.isEmpty && rows.allSatisfy(\.archived)
        return allArchived ? String(localized: "Unarchive") : String(localized: "Archive")
    }

    /// Snooze… for a chat in the inbox, Unsnooze for one in the Snoozed view.
    var snoozeMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Snooze…") }
        return inbox.targetsAreSnoozed() ? String(localized: "Unsnooze") : String(localized: "Snooze…")
    }

    var markReadMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Mark as Read") }
        return inbox.toggleReadMarksRead ? String(localized: "Mark as Read") : String(localized: "Mark as Unread")
    }

    var muteMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Mute Chat") }
        let rows = inbox.targetRows()
        let allMuted = !rows.isEmpty && rows.allSatisfy(\.muted)
        return allMuted ? String(localized: "Unmute Chat") : String(localized: "Mute Chat")
    }

    var pinMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Pin") }
        let rows = inbox.targetRows()
        let allPinned = !rows.isEmpty && rows.allSatisfy(\.pinned)
        return allPinned ? String(localized: "Unpin") : String(localized: "Pin")
    }

    var selectingMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Begin Selecting") }
        return inbox.isSelecting ? String(localized: "End Selecting") : String(localized: "Begin Selecting")
    }

    var unreadFilterMenuTitle: String {
        guard !lifecycle.isLocked else { return String(localized: "Show Only Unread Chats") }
        return inbox.query.filters.contains(.unread) ? String(localized: "Show All Chats") : String(localized: "Show Only Unread Chats")
    }

    @ViewBuilder
    private var actions: some View {
        Button(archiveMenuTitle) {
            dispatch("Chat: Toggle Archive")
        }
        .registryShortcut("Chat: Toggle Archive", in: hotkeys)
        .disabled(!hotkeyDispatcher.canPerform("Chat: Toggle Archive"))
        Button(markReadMenuTitle) {
            dispatch("Chat: Toggle Mark As Read")
        }
        .registryShortcut("Chat: Toggle Mark As Read", in: hotkeys)
        .disabled(!hotkeyDispatcher.canPerform("Chat: Toggle Mark As Read"))
        Button(muteMenuTitle) {
            dispatch("Chat: Toggle Mute")
        }
        .registryShortcut("Chat: Toggle Mute", in: hotkeys)
        .disabled(!hotkeyDispatcher.canPerform("Chat: Toggle Mute"))
        Button(pinMenuTitle) {
            dispatch("Chat: Toggle Pin")
        }
        .registryShortcut("Chat: Toggle Pin", in: hotkeys)
        .disabled(!hotkeyDispatcher.canPerform("Chat: Toggle Pin"))
        Button(String(localized: "Remind Me…")) {
            dispatch("Remind Later")
        }
        .registryShortcut("Remind Later", in: hotkeys)
        .disabled(!hotkeyDispatcher.canPerform("Remind Later"))
        Button(snoozeMenuTitle) {
            if inbox.targetsAreSnoozed() {
                Task { await inbox.unsnooze() }
            } else {
                _ = bringMainWindowForward()
                inbox.snoozeRequest = ReminderRequest(ids: inbox.targets)
            }
        }
        .disabled(inbox.targets.isEmpty || !inbox.isEntitled(.reminders))
        Button(String(localized: "Dismiss All Reminders…")) {
            _ = bringMainWindowForward()
            Task { await Confirm.dismissAllReminders(inbox) }
        }
        .disabled(!inbox.isEntitled(.reminders))
    }

    @ViewBuilder
    private var selecting: some View {
        Button(selectingMenuTitle) {
            if inbox.isSelecting { inbox.endSelecting() } else { inbox.beginSelecting() }
        }
        .disabled(!inbox.isSelecting && inbox.rows.isEmpty)
        Button(String(localized: "Select All Chats"), action: inbox.selectAll)
            .disabled(inbox.rows.isEmpty)
    }

    /// The four bulk commands, each asking first (Ruling 26). ⌘⇧E counts what it would archive.
    @ViewBuilder
    private var sweeps: some View {
        let commands = CommandSet.inbox(inbox, spaces)
        let byID = Dictionary(commands.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        Button(String(localized: "Archive All Read Chats…")) {
            dispatch("Chat: Archive All Read")
        }
        .registryShortcut("Chat: Archive All Read", in: hotkeys)
        .disabled(!hotkeyDispatcher.canPerform("Chat: Archive All Read"))
        ForEach(["Archive all chats", "Archive all chats older than a week", "Mark all chats as read"], id: \.self) { id in
            if let command = byID[id] {
                Button(command.title + "…") { Confirm.run(command) }
                    .disabled(!command.isEnabled() || lifecycle.isLocked)
            }
        }
    }

    @ViewBuilder
    private var filters: some View {
        Button(String(localized: "Cycle Filters")) { dispatch("Cycle Filters") }
            .registryShortcut("Cycle Filters", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Cycle Filters"))
        Button(String(localized: "Filter: All")) { dispatch("Filter: All") }
            .registryShortcut("Filter: All", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Filter: All"))
        Button(unreadFilterMenuTitle) { dispatch("Filter: Unread") }
            .registryShortcut("Filter: Unread", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Filter: Unread"))
        Button(String(localized: "Filter: Drafts")) { dispatch("Filter: Drafts") }
            .registryShortcut("Filter: Drafts", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Filter: Drafts"))
        Button(String(localized: "Filter: Unanswered")) { dispatch("Filter: Unanswered") }
            .registryShortcut("Filter: Unanswered", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Filter: Unanswered"))
        Button(String(localized: "Filter: DMs")) { dispatch("Filter: DMs") }
            .registryShortcut("Filter: DMs", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Filter: DMs"))
        Button(String(localized: "Filter: Groups")) { dispatch("Filter: Groups") }
            .registryShortcut("Filter: Groups", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Filter: Groups"))
        Button(String(localized: "Filter by Account…")) { dispatch("Filter By Account") }
            .registryShortcut("Filter By Account", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Filter By Account"))
    }

    @ViewBuilder
    private var spaceKeys: some View {
        Button(String(localized: "Next Account")) { dispatch("Select Next Account") }
            .registryShortcut("Select Next Account", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Select Next Account"))
        Button(String(localized: "Previous Account")) { dispatch("Select Previous Account") }
            .registryShortcut("Select Previous Account", in: hotkeys)
            .disabled(!hotkeyDispatcher.canPerform("Select Previous Account"))
        Menu(String(localized: "Go to Space")) {
            if hotkeyDispatcher.canPerform("Switch First 9 Spaces Modifier") {
                let spaceMod = modifierFlags(for: "Switch First 9 Spaces Modifier", fallback: .command)
                ForEach(Array(spaces.visible.prefix(9).enumerated()), id: \.element.spaceID) { index, space in
                    Button(SpaceLook.title(space)) {
                        _ = hotkeyDispatcher.performSwitchSpace(number: index + 1)
                    }
                    .keyboardShortcut(KeyEquivalent(Character(String(index + 1))), modifiers: spaceMod)
                }
            }
        }
        .disabled(!hotkeyDispatcher.canPerform("Switch First 9 Spaces Modifier"))
    }
}
