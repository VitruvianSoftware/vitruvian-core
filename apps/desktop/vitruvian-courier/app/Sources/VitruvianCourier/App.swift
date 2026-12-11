// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import MacPermissions
import VitruvianCourierCore
import SwiftUI

/// The program's entry. A permissions read starts this executable again with `--macpermissions-probe` (macOS caches
/// a permission answer inside a running app, so the answer has to come from a fresh process); the probe answers and
/// exits before any UI. It must be the first statement, or every read would open a second copy of the app.
@main
enum CourierLauncher {
    static func main() {
        PermissionProbe.runIfRequested()
        CourierApp.main()
    }
}

struct CourierApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        Window("Vitruvian Courier", id: "main") {
            MainWindow(model: delegate.model, inbox: delegate.inbox, conversation: delegate.conversation,
                       login: delegate.login, spaces: delegate.spaces, preferences: delegate.inbox.preferences,
                       ui: delegate.inboxUI, search: delegate.search, lifecycle: delegate.lifecycle,
                       labels: delegate.labels, messageActions: delegate.messageActions,
                       scheduled: delegate.scheduled, composerPreferences: delegate.composerPreferences,
                       focus: delegate.messageFocus, detachedWindows: delegate.detachedWindows,
                       hotkeys: delegate.hotkeys,
                       hotkeyDispatcher: delegate.hotkeyDispatcher,
                       commandBar: delegate.commandBar,
                       appearance: delegate.appearance,
                       onOpenShortcutsSettings: {
                           delegate.settingsNavigation.openPane(.hotkeys)
                           delegate.menuCoordinator.openSettings(.shortcuts)
                       },
                       incomingCalls: delegate.incomingCalls,
                       menuCoordinator: delegate.menuCoordinator)
                .background(OpenWindowRegistrar(opener: delegate.windowOpener))
        }
        .defaultSize(width: 1020, height: 660)
        .commands {
            InboxCommands(inbox: delegate.inbox, login: delegate.login, spaces: delegate.spaces,
                          preferences: delegate.inbox.preferences, ui: delegate.inboxUI, search: delegate.search,
                          conversation: delegate.conversation, lifecycle: delegate.lifecycle,
                          menuCoordinator: delegate.menuCoordinator,
                          minimizeToMenuBar: delegate.minimizeToMenuBar,
                          hotkeys: delegate.hotkeys,
                          hotkeyDispatcher: delegate.hotkeyDispatcher,
                          updates: delegate.updates,
                          windowOpener: delegate.windowOpener)
            ConversationCommands(conversation: delegate.conversation, chatComposer: delegate.conversation.composer,
                                 paneComposer: delegate.conversation.thread.composer,
                                 messageActions: delegate.messageActions, focus: delegate.messageFocus,
                                 hotkeys: delegate.hotkeys,
                                 hotkeyDispatcher: delegate.hotkeyDispatcher,
                                 lifecycle: delegate.lifecycle)
        }

        // The windows the space bar, the menus and the chat menu open.
        Window(String(localized: "Edit Spaces"), id: WindowID.editSpaces) {
            LockableWindowContent(lifecycle: delegate.lifecycle) {
                EditSpacesWindow(spaces: delegate.spaces, inbox: delegate.inbox)
            }
        }
        .defaultSize(width: 360, height: 520)
        .windowResizability(.contentMinSize)

        WindowGroup(String(localized: "Label"), id: WindowID.label, for: LabelWindowTarget.self) { $target in
            if let target {
                LockableWindowContent(lifecycle: delegate.lifecycle) {
                    LabelEditorWindow(target: target, labels: delegate.labels, spaces: delegate.spaces,
                                      inbox: delegate.inbox)
                }
            }
        }
        .windowResizability(.contentSize)

        Window(String(localized: "Edit Labels"), id: WindowID.editLabels) {
            LockableWindowContent(lifecycle: delegate.lifecycle) {
                EditLabelsWindow(spaces: delegate.spaces, labels: delegate.labels)
            }
        }
        .defaultSize(width: 420, height: 360)

        WindowGroup(String(localized: "Auto-archive"), id: WindowID.autoArchive, for: String.self) { $spaceID in
            if let spaceID {
                LockableWindowContent(lifecycle: delegate.lifecycle) {
                    AutoArchiveWindow(spaceID: spaceID, spaces: delegate.spaces, labels: delegate.labels,
                                      inbox: delegate.inbox)
                }
            }
        }
        .windowResizability(.contentSize)

        WindowGroup(String(localized: "Chat Info"), id: WindowID.chatInfo, for: String.self) { $roomID in
            if let roomID {
                LockableWindowContent(lifecycle: delegate.lifecycle) {
                    ChatInfoWindow(roomID: roomID, conversation: delegate.conversation)
                        .environment(\.chatInfoSpaces, delegate.spaces)
                }
            }
        }
        .defaultSize(width: 340, height: 620)
        .windowResizability(.contentMinSize)

        WindowGroup(String(localized: "Media Viewer"), id: WindowID.mediaViewer, for: MediaViewerTarget.self) { $target in
            LockableWindowContent(lifecycle: delegate.lifecycle) {
                MediaViewerWindow(
                    target: target ?? MediaViewerTarget(roomID: delegate.model.selectedRoomID, tab: .media),
                    appModel: delegate.model,
                    conversation: delegate.conversation,
                    preferences: delegate.composerPreferences
                )
            }
        }
        .defaultSize(width: 780, height: 560)
        .windowResizability(.contentMinSize)

        WindowGroup(String(localized: "Chat Theme"), id: WindowID.chatTheme, for: ChatThemeWindowTarget.self) { $target in
            if let target {
                LockableWindowContent(lifecycle: delegate.lifecycle) {
                    ChatThemeWindow(
                        roomID: target.roomID,
                        chatTitle: target.chatTitle,
                        appearance: delegate.appearance
                    )
                }
            }
        }
        .defaultSize(width: 460, height: 520)
        .windowResizability(.contentMinSize)

        Window(String(localized: "Browse Chat Themes"), id: WindowID.chatThemeBrowser) {
            LockableWindowContent(lifecycle: delegate.lifecycle) {
                ChatThemeBrowserWindow(
                    appearance: delegate.appearance
                )
            }
        }
        .defaultSize(width: 580, height: 520)
        .windowResizability(.contentMinSize)

        Settings {
            LockableWindowContent(lifecycle: delegate.lifecycle) {
                SettingsView(
                    appModel: delegate.model,
                    inbox: delegate.inbox,
                    spaces: delegate.spaces,
                    labels: delegate.labels,
                    conversation: delegate.conversation,
                    composerPreferences: delegate.composerPreferences,
                    quickReplies: delegate.quickReplies,
                    hotkeys: delegate.hotkeys,
                    lifecycle: delegate.lifecycle,
                    navigation: delegate.settingsNavigation,
                    notificationPreferences: delegate.notificationPreferences,
                    dockPreferences: delegate.dockPreferences,
                    accountsAndBridges: delegate.accountsAndBridges,
                    loginFlow: delegate.login,
                    problemReport: delegate.problemReport,
                    appearance: delegate.appearance,
                    aiPreferences: delegate.aiPreferences,
                    aiProviderStore: delegate.aiProviderStore,
                    storage: delegate.storage,
                    integrations: delegate.integrations,
                    updates: delegate.updates,
                    permissionCenter: delegate.permissionCenter,
                    onRestartNotificationCenter: {
                        delegate.notifier.restartNotificationCenter()
                    }
                )
                .onDisappear {
                    delegate.aiProviderStore.stopSettingsDetection()
                }
            }
        }
        .defaultSize(width: 820, height: 600)
        // Needed with `SettingsWindowResizer`: left at the default, the scene sizes the window to its content (once
        // 980 × 1866) and fixes it there, whatever the window's style says. Checked on screen.
        .windowResizability(.contentMinSize)
        // InboxCommands' Settings… is the menu's only one: it follows the shortcut set in Settings ▸ Shortcuts and is
        // off while Vitruvian Courier is locked. Without this the scene adds its own Settings… (⌘,) beside it.
        .commandsRemoved()
    }
}
