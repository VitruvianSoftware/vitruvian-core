// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import Combine
import VitruvianCourierCore
import SwiftUI

/// Brings the main window forward, opening it again if it was closed, and opens the Settings window. A clicked
/// notification and the menu both ask for them, and neither has a SwiftUI environment to ask in, so the window scene
/// and the menus register the way to open them.
@MainActor
final class MainWindowOpener {
    private var open: (() -> Void)?
    private var openChatWindow: ((String) -> Void)?
    private var openSettingsWindow: (() -> Void)?

    func register(
        _ open: @escaping () -> Void,
        openChatWindow: @escaping (String) -> Void = { _ in }
    ) {
        self.open = open
        self.openChatWindow = openChatWindow
    }

    func show() {
        NSApp.activate()
        // openWindow brings the window forward if it is open, and makes it again if the person closed it.
        open?()
    }

    /// Hands over SwiftUI's `openSettings`. The way the app opened Settings before, sending `showSettingsWindow:`,
    /// does nothing since macOS 14: SwiftUI only logs "Please use SettingsLink for opening the Settings scene."
    func registerSettings(_ openSettings: @escaping () -> Void) {
        openSettingsWindow = openSettings
    }

    /// Whether a way to open Settings has been registered yet.
    var canShowSettings: Bool { openSettingsWindow != nil }

    /// Brings Vitruvian Courier forward and opens Settings (or brings its window forward if it is open). The menu's Settings…,
    /// About Vitruvian Courier, Accounts…, Check for Updates…, Help's items and the command bar's settings commands all come
    /// here, through `AppMenuCoordinator.openSettings`.
    func showSettings() {
        NSApp.activate()
        openSettingsWindow?()
    }

    func openChatInfo(_ roomID: String) {
        NSApp.activate()
        openChatWindow?(roomID)
    }
}

/// Hands the opener the window scene's `openWindow` and `openSettings`.
struct OpenWindowRegistrar: View {
    let opener: MainWindowOpener
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Color.clear
            .frame(width: 0, height: 0)
            .onAppear {
                opener.register(
                    { openWindow(id: "main") },
                    openChatWindow: { roomID in openWindow(id: WindowID.chatInfo, value: roomID) }
                )
                opener.registerSettings { openSettings() }
            }
    }
}

/// Keeps the Dock icon's badge synchronized with `SpacesModel.badgeCount(of:mode:)` and `SystemLifecycleModel.isLocked`.
@MainActor
final class DockBadge {
    private var subscription: AnyCancellable?

    init(
        spaces: SpacesModel,
        dockPreferences: DockAndTrayPreferences,
        lifecycle: SystemLifecycleModel,
        snooze: SnoozeStore? = nil
    ) {
        // A snooze or a chat coming back changes the count: the engine's own doesn't know of it.
        let snoozeChanges: AnyPublisher<Void, Never> = snooze.map { $0.$snoozed.map { _ in () }.eraseToAnyPublisher() }
            ?? Just(()).eraseToAnyPublisher()
        subscription = Publishers.CombineLatest4(
            spaces.$spaces,
            dockPreferences.$badgeMode,
            lifecycle.$isLocked,
            snoozeChanges
        )
        .map { spacesList, mode, isLocked, _ -> String? in
            guard !isLocked else { return nil }
            let count = SpacesModel.badgeCount(of: spacesList, mode: mode, snoozed: snooze)
            return NotificationPolicy.badgeLabel(count: count)
        }
        .removeDuplicates()
        .sink { label in
            NSApp.dockTile.badgeLabel = label
        }
    }
}

/// `File ▸ Open…` (`menu:File Open…`, `⌘O`) command item opening the file picker to attach files to the active composer.
struct FileOpenCommandItem: View {
    let composer: ComposerModel
    var hotkeys: HotkeyRegistry = HotkeyRegistry()
    var hotkeyDispatcher: HotkeyDispatcher? = nil
    let isDisabled: Bool

    var body: some View {
        Button(String(localized: "Open…")) {
            if let hotkeyDispatcher {
                _ = hotkeyDispatcher.perform("Chat: Send File")
            } else {
                AttachmentPicker.run(into: composer)
            }
        }
        .registryShortcut("Chat: Send File", in: hotkeys)
        .disabled(isDisabled || (hotkeyDispatcher.map { !$0.canPerform("Chat: Send File") } ?? false))
    }
}
