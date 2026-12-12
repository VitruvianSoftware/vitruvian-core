// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import Combine
import MacPermissions
#if canImport(SentryLite)
import SentryLite
#endif
import VitruvianCourierCore

/// Owns the app's model, and so the engine: starts it at launch and stops it before the app quits. Closing the
/// window does not quit (spec §2): Vitruvian Courier keeps running, with its Dock icon, to keep receiving.
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let model: AppModel
    let inbox: InboxModel
    let conversation: ConversationModel
    let login: LoginFlowModel
    /// The spaces bar, and the labels with their auto-archive rules.
    let spaces: SpacesModel
    let labels: LabelsModel
    /// ⌘K and ⌘F. Opening a result opens its chat through the app's model, at the message for a message.
    let search: SearchModel
    /// The message menu, its keys and commands; the open chat's scheduled messages.
    let messageActions: MessageActionsModel
    let scheduled: ScheduledModel
    /// Read Aloud: Vitruvian Speaker's `--say`, or this Mac's voice. One for every window.
    let readAloud: ReadAloudService
    /// Settings ▸ Messages: one object for the composers, the conversation and Settings, which reads the defaults
    /// once (a copy would miss a change until the next launch). The same for the quick replies.
    let composerPreferences: ComposerPreferences
    let quickReplies: QuickReplies
    /// Launch at login, Touch ID app lock, and window lifecycle settings.
    let lifecycle = SystemLifecycleModel()
    /// Dock badge mode and menu-bar status item settings.
    let dockPreferences = DockAndTrayPreferences()
    /// Shared Appearance preferences (`AppearancePreferences`: themes, zoom, fonts, confetti).
    let appearance = AppearancePreferences()
    /// The AI settings (slash commands, translation languages): one instance, so what Settings changes reaches the
    /// composers at once.
    let aiPreferences = AIPreferences()
    /// Shared AI provider store (`AIProviderStore`) driving Settings ▸ AI, the AI pane, composers, and message actions.
    let aiProviderStore: AIProviderStore
    /// Shared ⌘J Command Bar model (`CommandBarModel`).
    let commandBar: CommandBarModel
    /// Shared Settings navigation and search model (`⌘,`).
    let settingsNavigation = SettingsNavigationModel()
    /// Shared per-account and global notification preferences (the single instance owned by `inbox.preferences`).
    var notificationPreferences: NotificationPreferences { inbox.preferences.notifications }
    /// Accounts and Bridges settings model (`AccountsAndBridgesModel`).
    let accountsAndBridges: AccountsAndBridgesModel
    /// Local storage breakdown and media cleanup model (`StorageModel`).
    let storage: StorageModel
    /// Settings ▸ Integrations: the local API for MCP clients, its connections, and pairing requests.
    let integrations: IntegrationsModel
    private var pairingPrompt: PairingPrompt?
    /// An MCP client's focus_app: the chat, the message and the draft it asks for.
    private var focusRouter: FocusRouter?
    /// Local problem report bundle model (`ProblemReportModel`).
    let problemReport: ProblemReportModel
    /// Shared keyboard shortcut registry read by menus, the ⌘/ sheet, and the Settings ▸ Shortcuts recorder.
    let hotkeys: HotkeyRegistry
    /// Detached chat, space, and thread window registry and presenter.
    let detachedWindows: DetachedWindowRegistry
    private var detachedWindowManager: DetachedWindowManager?
    /// Shared menu coordinator invoked by the main menu bar, Dock menu, and menu-bar status item.
    private(set) lazy var menuCoordinator = AppMenuCoordinator(
        inbox: inbox,
        lifecycle: lifecycle,
        settingsNavigation: settingsNavigation,
        showMainWindow: { [weak self] in self?.windowOpener.show() },
        // SwiftUI's openSettings, which the main window and the menus register: sending showSettingsWindow: opens
        // nothing since macOS 14.
        showSettingsWindow: { [weak self] in self?.windowOpener.showSettings() },
        hideApp: { NSApp.hide(nil) },
        closeKeyWindow: { NSApp.keyWindow?.performClose(nil) },
        closeAllAppWindows: { [weak self] in
            self?.detachedWindows.closeAll()
            NSApp.windows.forEach { $0.performClose(nil) }
        },
        openDetachedChat: { [weak self] roomID in self?.detachedWindows.open(.chat(roomID: roomID)) },
        quitApplication: { AppDelegate.requestTermination() }
    )
    /// Single live dispatcher for all menu commands, window-scoped shortcuts, composer Return handling, and global hotkeys.
    private(set) lazy var hotkeyDispatcher = HotkeyDispatcher(
        inbox: inbox,
        spaces: spaces,
        conversation: conversation,
        messageActions: messageActions,
        search: search,
        lifecycle: lifecycle,
        menuCoordinator: menuCoordinator,
        focus: messageFocus,
        hotkeys: hotkeys,
        commandBar: commandBar,
        appearance: appearance,
        bringMainWindowForward: { [weak self] in
            guard let self else { return true }
            guard !self.inboxUI.isMainWindowKey else { return true }
            self.windowOpener.show()
            return false
        },
        onFilterByAccount: { [weak self] in self?.inboxUI.accountPopover = true },
        onRemindLater: { [weak self] in self?.inboxUI.remindPopover = true },
        onAttachFiles: { composer in AttachmentPicker.run(into: composer) },
        onArchiveAllRead: { [weak self] in
            guard let self else { return }
            await Confirm.archiveAllRead(self.inbox)
        },
        onReloadApp: { [weak self] in
            guard let self else { return }
            Task { await self.model.reloadApp() }
        }
    )
    private var globalHotkeyMonitor: GlobalHotkeyMonitor?
    /// The sheets and popovers the inbox's menus and keys open.
    let inboxUI = InboxUI()
    /// Whether the message keys act on the chat's selected message or the thread pane's.
    let messageFocus = MessageFocus()
    /// Whether the person is looking at the open chat: marking it read and keeping its notifications quiet use it.
    let attention: Attention
    let windowOpener = MainWindowOpener()
    /// The banner for a call that is ringing: the notification coordinator tells it, the main window shows it.
    let incomingCalls = IncomingCallModel()
    /// Settings ▸ About ▸ Updates and Vitruvian Courier ▸ Check for Updates…: checks at launch and daily, and installs a newer
    /// release only once its checksum, signatures and notarization check out.
    let updates = UpdateModel(
        currentVersion: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
        appURL: Bundle.main.bundleURL,
        environment: SystemUpdateEnvironment(),
        quit: { AppDelegate.requestTermination() }
    )

    /// Schedules `NSApp.terminate` on the main run loop outside any `@MainActor` async `Task`: `terminate(_:)` spins
    /// a nested modal run loop when `applicationShouldTerminate` returns `.terminateLater`, which deadlocks if
    /// entered while the main-actor Swift Concurrency executor is on the stack.
    private static func requestTermination() {
        RunLoop.main.perform(inModes: [.default, .modalPanel, .eventTracking]) {
            NSApp.terminate(nil)
        }
    }
    private var signInWindows: SignInWindowPresenter?
    private var notifications: NotificationCoordinator?
    let notifier = Notifier()
    private var dockBadge: DockBadge?
    private var statusItem: NSStatusItem?
    private var statusItemSubscriptions = Set<AnyCancellable>()
    /// The permissions Courier uses, for the first-run step and Settings ▸ Permissions: one center, so both show the
    /// same live statuses. Reading a status never asks; only a click on a row does.
    let permissionCenter = CourierPermissions.makeCenter()
    private var permissionsSubscriptions = Set<AnyCancellable>()
    /// True once this run has offered the permissions step (or found nothing to offer), so it opens at most once.
    private var permissionsStepOffered = false
    private var notificationAsker: LaunchNotificationAsker?
    private var stepCloseObserver: (any NSObjectProtocol)?
    /// Held for as long as Vitruvian Courier runs: without it, App Nap slows a Vitruvian Courier whose window is closed or hidden, and
    /// the engine's messages, and so notifications, come late. It still lets the Mac sleep when idle.
    private var appNapActivity: NSObjectProtocol?
    /// "Also hide that you're typing?", for every way Incognito is turned on.
    private var hideTypingQuestion: HideTypingQuestion?

    override init() {
#if canImport(SentryLite)
        SentryLite.start(
            dsn: "https://2fc1a74b9689b056842028164e4baaca@sentry-ingest.ipv1337.dev/13",
            release: Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "dev",
            tags: ["app": "vitruvian-courier", "platform": "macos"]
        )
#endif
        // Which threads the person follows, kept on this Mac. Installed before any model that reads it.
        ThreadFollowStore.install(ThreadFollowStore())
        let environment = ProcessInfo.processInfo.environment
        let enginePath = EngineLocation.enginePath(environment: environment)
        let supervisor = EngineSupervisor(
            enginePath: enginePath,
            dataDir: EngineLocation.dataDirectory(environment: environment),
            environment: environment,
            launcher: FoundationProcessLauncher()
        )
        model = AppModel(supervisor: supervisor, lifecycle: lifecycle)
        // Telegram's keys: Vitruvian Courier's own, packaged into the app, else the ones the person saved.
        let telegram = TelegramCredentialSource()
        // The person's plan, one for every model that asks (part 4.7 brings plans; until then, everything).
        let entitlement: any EntitlementProvider = AlwaysEntitled()
        let inbox = InboxModel(appModel: model, hasTelegramCredentials: { telegram.hasCredentials },
                              preferences: InboxPreferences(), entitlement: entitlement,
                              lastOpenChat: LastOpenChatStore(), lifecycle: lifecycle)
        self.inbox = inbox
        let attention = Attention(source: SystemPresence())
        self.attention = attention
        // The "New" divider goes above as many messages as the inbox counted unread when the chat was opened.
        // A chat opened with no text in the composer's memory takes the draft the engine keeps: its row's, or for a
        // chat the inbox hasn't loaded (a notification opened it from another space, say), one looked up by id. A
        // chat outside the list (a search result in the archive) has its row looked up as it opens; its unread
        // count reaches the conversation when that answer does.
        let composerPreferences = ComposerPreferences()
        self.composerPreferences = composerPreferences
        let quickReplies = QuickReplies()
        self.quickReplies = quickReplies
        // Its network, its name and whether it is one-to-one come from the chat's row: the composers need them for
        // what the chat allows and for quick replies.
        let conversation = ConversationModel(appModel: model, unreadCount: { id in
            inbox.unreadCount(of: id)
        }, attention: attention, savedDraft: { id in
            inbox.savedDraft(of: id)
        }, lookUpDraft: { id in
            await inbox.lookUpDraft(id)
        }, chat: { id in
            inbox.row(of: id)
        }, preferences: composerPreferences)
        conversation.bindInbox(inbox)
        self.conversation = conversation
        let aiProviderStore = AIProviderStore(
            preferences: aiPreferences,
            preferredMicrophoneUID: {
                let uid = UserDefaults.standard.string(forKey: ComposerPreferences.preferredMicrophoneUIDKey)?
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                return (uid?.isEmpty == false) ? uid : nil
            }
        )
        self.aiProviderStore = aiProviderStore
        // Both composers (the chat's and the thread pane's): the plan, the quick replies, ⌘↩ archiving as the inbox's
        // Archive does, and toasts where the inbox's show.
        for composer in [conversation.composer, conversation.thread.composer] {
            composer.entitlement = entitlement
            composer.quickReplies = quickReplies
            composer.aiPreferences = aiPreferences
            composer.onArchive = { [weak inbox] room in await inbox?.archive(true, ids: [room]) }
            composer.onToast = { [weak inbox] message in inbox?.announce(message) }
        }
        conversation.bindAIProviderStore(aiProviderStore)
        conversation.onToast = { [weak inbox] message in inbox?.announce(message) }
        // Mark as Unread from a message goes where the inbox's own Mark as Unread goes (one rule).
        conversation.planAfterToggleRead = { [weak inbox] in inbox?.planAfterToggleRead() ?? {} }
        // Incognito is part of the plan: the conversation asks the inbox, which holds the person's plan (C42).
        conversation.isEntitled = { [weak inbox] feature in inbox?.isEntitled(feature) ?? false }
        // Incognito wins over "Mark chats read when I archive them".
        inbox.isIncognito = { [weak conversation] in conversation?.incognitoIsOn ?? false }
        inbox.onSelectedRowLookedUp = { [weak conversation] row in
            conversation?.learnUnreadCount(row.unread, of: row.roomID)
            conversation?.learnChat(row)
        }
        inbox.onOpenRowUpdated = { [weak conversation] row in
            conversation?.learnChat(row)
        }
        inbox.onOpenMergedChat = { [weak conversation] merged in
            conversation?.openMergedChat(merged)
        }
        // One Read Aloud service for the app: a second Read Aloud on this Mac's voice stops the first, in any window.
        let readAloud = ReadAloudService()
        self.readAloud = readAloud
        // "Summarize" keeps each finished summary in the app's data folder, so a chat opened again doesn't send the
        // article to the AI service again.
        ArticleSummaryCache.shared.enablePersistence(
            at: EngineLocation.dataDirectory(environment: environment).appendingPathComponent(ArticleSummaryCache.fileName))
        let messageActions = MessageActionsModel(conversation: conversation, appModel: model,
                                                 preferences: composerPreferences, pasteboard: SystemPasteboard(),
                                                 readAloud: readAloud)
        messageActions.quickReplies = quickReplies
        messageActions.bindAIProviderStore(aiProviderStore)
        messageActions.onToast = { [weak inbox] message in inbox?.announce(message) }
        messageActions.openURL = { url in NSWorkspace.shared.open(url) }
        self.messageActions = messageActions
        // The thread pane's selection, for Copy, Forward and Delete on several of its messages.
        messageActions.focus = messageFocus
        let scheduled = ScheduledModel(appModel: model)
        scheduled.onToast = { [weak inbox] message in inbox?.announce(message) }
        self.scheduled = scheduled
        let login = LoginFlowModel(appModel: model)
        self.login = login
        let accountsAndBridges = AccountsAndBridgesModel(appModel: model, lifecycle: lifecycle)
        self.accountsAndBridges = accountsAndBridges
        settingsNavigation.bind(accountsAndBridges: accountsAndBridges)
        storage = StorageModel(appModel: model, lifecycle: lifecycle)
        integrations = IntegrationsModel(appModel: model, enginePath: enginePath, lifecycle: lifecycle,
                                       readAloudService: readAloud)
        problemReport = ProblemReportModel(appModel: model)
        spaces = SpacesModel(appModel: model, inbox: inbox, lifecycle: lifecycle)
        labels = LabelsModel(appModel: model, lifecycle: lifecycle)
        let lifecycleRef = lifecycle
        hotkeys = HotkeyRegistry(isAppLocked: { lifecycleRef.isLocked })
        for composer in [conversation.composer, conversation.thread.composer] {
            composer.hotkeys = hotkeys
        }
        detachedWindows = DetachedWindowRegistry(
            appModel: model,
            mainInbox: inbox,
            lifecycle: lifecycle,
            inboxPreferences: inbox.preferences,
            composerPreferences: composerPreferences,
            quickReplies: quickReplies,
            entitlement: entitlement,
            makePasteboard: { SystemPasteboard() },
            openURL: { url in NSWorkspace.shared.open(url) },
            hotkeys: hotkeys,
            aiProviderStore: aiProviderStore,
            readAloud: readAloud
        )
        search = SearchModel(appModel: model, recents: RecentSearches(), open: { [model] in model.open($0) })
        let commandBar = CommandBarModel(
            lifecycle: lifecycle,
            recentChatsProvider: { [weak inbox] in
                guard let inbox else { return [] }
                return CommandBarModel.chats(inboxRows: inbox.rows, recentlyViewed: inbox.recentlyViewedRoomIDs,
                                             snoozed: inbox.preferences.snooze.ordered.map(\.row))
            },
            onSelectRecentChat: { [weak inbox] roomID in
                inbox?.select(roomID)
            }
        )
        commandBar.isSnoozed = { [weak inbox] in inbox?.preferences.snooze.isSnoozed($0) ?? false }
        self.commandBar = commandBar
        // ⌘1 to ⌘9 in the command bar: the modifier is Settings ▸ Shortcuts ▸ Select First 9 Commands Modifier.
        commandBar.numberChord = { [hotkeys] in hotkeys.primaryChord(for: HotkeyID.selectFirstNineCommands) }
        // The inbox's buttons: Reconnect signs that account in again (the banner's account, or with none the network's
        // own sign-in), as Add does (Google Messages warns first).
        inbox.onAddNetwork = { login.showPicker() }
        inbox.onReconnect = { network, accountID in login.begin(network: network, accountID: accountID) }
        super.init()
        let openAISettings: () -> Void = { [weak self] in
            self?.menuCoordinator.openSettings(pane: .ai)
        }
        conversation.onOpenAISettings = openAISettings
        // "Open AI Settings" in Edit with AI: Settings ▸ AI at the key the edit needs, with the cursor in it.
        conversation.onOpenPhotoEditingSettings = { [weak self] kind in
            self?.menuCoordinator.openSettings(
                pane: .ai,
                highlightedSettingID: PhotoEditingChoice.settingID(forKeyOf: kind)
            )
        }
        conversation.onToggleMute = { [weak inbox] roomID in
            guard !roomID.isEmpty else { return }
            Task { await inbox?.toggleMute(ids: [roomID]) }
        }
        conversation.onTogglePin = { [weak inbox] roomID in
            guard !roomID.isEmpty else { return }
            Task { await inbox?.togglePin(ids: [roomID]) }
        }
        conversation.onToggleArchive = { [weak inbox] roomID in
            guard let inbox, !roomID.isEmpty else { return }
            let rows = inbox.row(of: roomID).map { [$0] } ?? inbox.targetRows([roomID])
            Task { await inbox.archive(ChatInfoPresentation.shouldArchive(rows), ids: [roomID]) }
        }
        conversation.onRemindLater = { [weak self] roomID in
            guard let self, !roomID.isEmpty else { return false }
            if !self.inbox.isSelecting,
               self.inboxUI.isMainWindowKey,
               roomID == self.inbox.selectedRoomID,
               self.menuCoordinator.isSidebarVisible,
               self.hotkeyDispatcher.perform("Remind Later") {
                return true
            }
            guard !self.lifecycle.isLocked, self.inbox.isEntitled(.reminders) else { return true }
            if !self.inboxUI.isMainWindowKey {
                self.windowOpener.show()
            }
            let request = ReminderRequest(ids: [roomID])
            self.inbox.customReminder = request
            self.inboxUI.customReminder = request
            return true
        }
        conversation.onSearchInChat = { [weak self] roomID in
            guard let self, !self.lifecycle.isLocked, !roomID.isEmpty else { return }
            self.windowOpener.show()
            self.search.show(in: roomID)
        }
        detachedWindows.onRemindLater = conversation.onRemindLater
        detachedWindows.onSearchInChat = conversation.onSearchInChat
        for composer in [conversation.composer, conversation.thread.composer] {
            composer.onOpenAISettings = openAISettings
        }
        messageActions.onOpenAISettings = openAISettings
        commandBar.commandsProvider = { [weak self] in
            guard let self else { return [] }
            return CommandSet.all(
                inbox: self.inbox,
                spaces: self.spaces,
                search: self.search,
                actions: self.messageActions,
                conversation: self.conversation,
                composer: self.conversation.composer,
                login: self.login,
                appearance: self.appearance,
                navigation: self.settingsNavigation,
                lifecycle: self.lifecycle,
                hotkeys: self.hotkeys,
                detachedRegistry: self.detachedWindows,
                openSettingsWindow: { [weak self] in self?.menuCoordinator.openSettings(.general) },
                presentReportProblem: { [weak self] in self?.menuCoordinator.openSettings(.reportProblem) },
                restartNotificationCenter: { [weak self] in self?.notifier.restartNotificationCenter() },
                performDeleteMedia: { [weak self] in
                    guard let self else { return }
                    self.menuCoordinator.openSettings(.storage)
                    Task { await self.storage.deleteMedia(olderThan: .allTime) }
                },
                openRecentlyViewedChats: { [weak self] in self?.commandBar.openInRecentChatsMode() },
                toggleSidebar: { [weak self] in self?.menuCoordinator.toggleSidebar() },
                focusApp: { [weak self] in self?.menuCoordinator.focusApp() }
            )
        }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        // The language this run started in, noted before Settings can change it: the Language row offers a restart
        // when the choice differs from it.
        _ = LanguagePreference.launchSelection
        menuCoordinator.onOpenCommandBar = { [weak self] in
            self?.commandBar.toggle()
        }
        appNapActivity = ProcessInfo.processInfo.beginActivity(
            options: .userInitiatedAllowingIdleSystemSleep,
            reason: "Vitruvian Courier receives messages and shows notifications while its window is closed")
        // The Dock shows the bundle's icon until the one chosen in Settings ▸ Appearance is put back.
        appearance.applySavedAppIcon()
        // Copies made to open received files last until the next launch.
        OpenFileCache.shared.clear()
        // Edited photos left in the scratch folder by "Add to Message" for over a day go too.
        Task.detached(priority: .utility) { PhotoEditScratch.sweep() }
        updates.startAutomaticChecks()
        PictureInPictureController.shared.onReturnToChat = { [windowOpener, model] roomID, messageID in
            windowOpener.show()
            model.open(.message(roomID: roomID, eventID: messageID))
        }
        signInWindows = SignInWindowPresenter(login: login)
        pairingPrompt = PairingPrompt(model: integrations, showMainWindow: { [windowOpener] in windowOpener.show() })
        focusRouter = FocusRouter(
            appModel: model,
            composer: conversation.composer,
            lookUpChat: { [inbox] id in await inbox.lookUpRow(id) != nil },
            activate: { [windowOpener] in windowOpener.show() }
        )
        globalHotkeyMonitor = GlobalHotkeyMonitor(registry: hotkeys, dispatcher: hotkeyDispatcher)
        detachedWindowManager = DetachedWindowManager(
            registry: detachedWindows,
            appModel: model,
            mainInbox: inbox,
            spaces: spaces,
            lifecycle: lifecycle,
            appearance: appearance,
            onSearchInChat: { [weak self] roomID in
                self?.conversation.onSearchInChat(roomID)
            }
        )
        hideTypingQuestion = HideTypingQuestion(conversation: conversation, present: Self.askToHideTyping)
        dockBadge = DockBadge(spaces: spaces, dockPreferences: dockPreferences, lifecycle: lifecycle,
                              snooze: inbox.preferences.snooze)
        configureStatusItemObservers()
        let coordinator = NotificationCoordinator(
            appModel: model, delivery: notifier,
            row: { [inbox] id in inbox.rows.first { $0.roomID == id } },
            isLooking: { [attention] in attention.isLooking },
            isAwayFromLatest: { [conversation] in conversation.isHeldAwayFromLatest },
            isIncognito: { [conversation] in conversation.incognitoIsOn },
            isAppLocked: { [lifecycle] in lifecycle.isLocked },
            restoreDraft: { [conversation] room, text, mayHaveBeenSent in
                conversation.composer.restoreUnsent(text: text, in: room, mayHaveBeenSent: mayHaveBeenSent)
            },
            showWindow: { [windowOpener] in windowOpener.show() },
            // The inbox's own object, which Settings changes: a copy would ignore the change until the next launch.
            preferences: inbox.preferences,
            clipboard: PasteboardClipboardSink(),
            soundEffects: SoundEffectPlayer(),
            incomingCalls: incomingCalls)
        notifier.coordinator = coordinator
        notifications = coordinator
        // A snooze that ends: the chat is back, with a notification.
        inbox.onSnoozeEnded = { [weak coordinator] row in coordinator?.announceSnoozeEnded(row) }
        startNotificationAsk(coordinator)
        model.start()
        presentPermissionsStepAfterSetup()
        if lifecycle.shouldHideMainWindowOnLaunch {
            DispatchQueue.main.async { NSApp.hide(nil) }
        }
    }

    /// The launch-time notification ask: now when the permissions step has been shown before, else when the step's
    /// window closes (the step has its own Notifications row; see `LaunchNotificationAsk`).
    private func startNotificationAsk(_ coordinator: NotificationCoordinator) {
        let asker = LaunchNotificationAsker(
            decision: LaunchNotificationAsk.decide(requirements: permissionCenter.requirements, defaults: .standard),
            ask: { [weak coordinator] in coordinator?.requestPermission() })
        notificationAsker = asker
        stepCloseObserver = NotificationCenter.default.addObserver(
            forName: NSWindow.willCloseNotification, object: nil, queue: .main
        ) { note in
            nonisolated(unsafe) let closing = note.object
            MainActor.assumeIsolated {
                guard let window = closing as? NSWindow, window.windowController is PermissionsWindowController else { return }
                asker.stepClosed()
            }
        }
        asker.launch()
    }

    /// Courier has no sign-in of its own: the first thing a person does is link a chat account, through the sign-in
    /// sheet. The permissions step opens once a network is linked and the sheet is closed (and not before, so it never
    /// covers a sheet that needs an answer), unless the app is locked. For someone who already has accounts it opens
    /// on the first launch after this step shipped. `presentIfNeeded` remembers what it showed, so it comes back only
    /// when a new permission is added to the list.
    private func presentPermissionsStepAfterSetup() {
        Publishers.CombineLatest4(model.$accounts, model.$accountsReadAt, login.$screen, lifecycle.$isLocked)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] accounts, readAt, screen, isLocked in
                guard let self, !self.permissionsStepOffered else { return }
                guard CourierPermissions.shouldOfferStep(
                    accountsLoaded: readAt != nil, hasLinkedAccount: CourierPermissions.hasLinkedAccount(in: accounts),
                    loginIsClosed: screen == .closed, isLocked: isLocked) else { return }
                self.permissionsStepOffered = true
                PermissionsWindowController.presentIfNeeded(appName: "Vitruvian Courier", center: self.permissionCenter)
            }
            .store(in: &permissionsSubscriptions)
    }

    func minimizeToMenuBar() {
        menuCoordinator.minimizeToMenuBar()
    }

    private func configureStatusItemObservers() {
        guard Notifier.isAvailable else { return }
        Publishers.CombineLatest4(
            dockPreferences.$showMenuBarIcon,
            spaces.$spaces,
            dockPreferences.$badgeMode,
            lifecycle.$isLocked
        )
        .sink { [weak self] showIcon, spacesList, badgeMode, isLocked in
            self?.updateStatusItem(
                showIcon: showIcon,
                spacesList: spacesList,
                badgeMode: badgeMode,
                isLocked: isLocked
            )
        }
        .store(in: &statusItemSubscriptions)
    }

    private func updateStatusItem(
        showIcon: Bool,
        spacesList: [Space],
        badgeMode: DockBadgeMode,
        isLocked: Bool
    ) {
        guard Notifier.isAvailable else { return }
        guard showIcon else {
            if let existing = statusItem {
                NSStatusBar.system.removeStatusItem(existing)
                statusItem = nil
            }
            return
        }
        let item = statusItem ?? NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        statusItem = item
        guard let button = item.button else { return }
        let count = isLocked ? 0 : SpacesModel.badgeCount(of: spacesList, mode: badgeMode, snoozed: inbox.preferences.snooze)
        let symbolName = count > 0 ? "bubble.left.and.bubble.right.fill" : "bubble.left.and.bubble.right"
        let image = NSImage(systemSymbolName: symbolName, accessibilityDescription: String(localized: "Vitruvian Courier"))
        image?.isTemplate = true
        button.image = image
        button.toolTip = String(localized: "Vitruvian Courier")
        button.target = self
        button.action = #selector(statusItemClicked(_:))
        button.sendAction(on: [.leftMouseUp, .rightMouseUp])
    }

    @objc private func statusItemClicked(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        let isRightClick = event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true
        if isRightClick, let item = statusItem {
            let menu = buildStatusItemMenu()
            item.menu = menu
            sender.performClick(nil)
            item.menu = nil
        } else {
            windowOpener.show()
        }
    }

    private func buildStatusItemMenu() -> NSMenu {
        let menu = NSMenu(title: "Vitruvian Courier")
        menu.autoenablesItems = false

        let unreadTitle: String
        if lifecycle.isLocked {
            unreadTitle = String(localized: "Vitruvian Courier is locked")
        } else {
            let count = SpacesModel.badgeCount(of: spaces.spaces, mode: dockPreferences.badgeMode,
                                               snoozed: inbox.preferences.snooze)
            switch count {
            case 0: unreadTitle = String(localized: "No unread chats")
            case 1: unreadTitle = String(localized: "1 unread chat")
            default: unreadTitle = String(localized: "\(count) unread chats")
            }
        }
        let statusHeader = NSMenuItem(title: unreadTitle, action: nil, keyEquivalent: "")
        statusHeader.isEnabled = false
        menu.addItem(statusHeader)

        let dockMenu = DockMenuModel.build(
            isLocked: lifecycle.isLocked,
            inboxRows: inbox.rows,
            recentlyViewedRoomIDs: inbox.recentlyViewedRoomIDs,
            currentRoomID: model.selectedRoomID
        )
        if !dockMenu.unreadChats.isEmpty {
            menu.addItem(.separator())
            let header = NSMenuItem(title: String(localized: "Unread Chats"), action: nil, keyEquivalent: "")
            header.isEnabled = false
            menu.addItem(header)
            for chat in dockMenu.unreadChats {
                let item = NSMenuItem(title: chat.title, action: #selector(selectDockMenuChat(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = chat.roomID
                item.isEnabled = true
                menu.addItem(item)
            }
        }
        if !dockMenu.recentChats.isEmpty {
            menu.addItem(.separator())
            let header = NSMenuItem(title: String(localized: "Recent Chats"), action: nil, keyEquivalent: "")
            header.isEnabled = false
            menu.addItem(header)
            for chat in dockMenu.recentChats {
                let item = NSMenuItem(title: chat.title, action: #selector(selectDockMenuChat(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = chat.roomID
                item.isEnabled = true
                menu.addItem(item)
            }
        }

        menu.addItem(.separator())
        let openItem = NSMenuItem(title: String(localized: "Open Vitruvian Courier"), action: #selector(openCourierFromMenu(_:)), keyEquivalent: "")
        openItem.target = self
        openItem.isEnabled = true
        menu.addItem(openItem)

        let commandBarItem = NSMenuItem(title: String(localized: "Command Bar…"), action: #selector(commandBarFromMenu(_:)),
                                        keyEquivalent: "")
        let canOpenCommandBar = !lifecycle.isLocked && hotkeyDispatcher.canPerform(HotkeyID.commandBar)
        applyMenuChord(hotkeys.primaryChord(for: HotkeyID.commandBar), to: commandBarItem, enabled: canOpenCommandBar)
        commandBarItem.target = self
        commandBarItem.isEnabled = canOpenCommandBar
        menu.addItem(commandBarItem)

        let minItem = NSMenuItem(title: String(localized: "Minimize to Menu Bar"), action: #selector(minimizeFromMenu(_:)), keyEquivalent: "")
        applyMenuChord(hotkeys.primaryChord(for: "Minimize To Menu Bar"), to: minItem, enabled: !lifecycle.isLocked)
        minItem.target = self
        minItem.isEnabled = !lifecycle.isLocked
        menu.addItem(minItem)

        let lockTitle = lifecycle.isLocked ? String(localized: "Unlock Vitruvian Courier…") : String(localized: "Lock App")
        let lockItem = NSMenuItem(title: lockTitle, action: #selector(lockOrUnlockFromMenu(_:)), keyEquivalent: "")
        lockItem.target = self
        lockItem.isEnabled = true
        menu.addItem(lockItem)

        menu.addItem(.separator())
        let quitItem = NSMenuItem(title: String(localized: "Quit Vitruvian Courier"), action: #selector(quitFromMenu(_:)), keyEquivalent: "")
        applyMenuChord(hotkeys.primaryChord(for: "Quit App"), to: quitItem, enabled: !lifecycle.isLocked)
        quitItem.target = self
        quitItem.isEnabled = !lifecycle.isLocked
        menu.addItem(quitItem)
        return menu
    }

    private func applyMenuChord(_ chord: KeyChord?, to item: NSMenuItem, enabled: Bool) {
        guard enabled, let chord else {
            item.keyEquivalent = ""
            item.keyEquivalentModifierMask = []
            return
        }
        item.keyEquivalent = chord.key
        var mask: NSEvent.ModifierFlags = []
        if chord.command { mask.insert(.command) }
        if chord.shift { mask.insert(.shift) }
        if chord.option { mask.insert(.option) }
        if chord.control { mask.insert(.control) }
        item.keyEquivalentModifierMask = mask
    }

    @objc private func openCourierFromMenu(_ sender: NSMenuItem) {
        windowOpener.show()
    }

    @objc private func commandBarFromMenu(_ sender: NSMenuItem) {
        _ = hotkeyDispatcher.perform(HotkeyID.commandBar)
    }

    @objc private func minimizeFromMenu(_ sender: NSMenuItem) {
        menuCoordinator.minimizeToMenuBar()
    }

    @objc private func quitFromMenu(_ sender: NSMenuItem) {
        menuCoordinator.quitApp()
    }

    @objc private func lockOrUnlockFromMenu(_ sender: NSMenuItem) {
        if lifecycle.isLocked {
            windowOpener.show()
        }
        Task { await menuCoordinator.lockOrUnlockApp() }
    }

    func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
        if lifecycle.isLocked {
            let menu = NSMenu(title: "Vitruvian Courier")
            menu.autoenablesItems = false
            let unlockItem = NSMenuItem(
                title: String(localized: "Unlock Vitruvian Courier…"),
                action: #selector(lockOrUnlockFromMenu(_:)),
                keyEquivalent: ""
            )
            unlockItem.target = self
            unlockItem.isEnabled = true
            menu.addItem(unlockItem)
            return menu
        }

        let dockMenu = DockMenuModel.build(
            isLocked: lifecycle.isLocked,
            inboxRows: inbox.rows,
            recentlyViewedRoomIDs: inbox.recentlyViewedRoomIDs,
            currentRoomID: model.selectedRoomID
        )
        guard !dockMenu.isEmpty else { return nil }

        let menu = NSMenu(title: "Vitruvian Courier")
        menu.autoenablesItems = false

        if !dockMenu.unreadChats.isEmpty {
            let header = NSMenuItem(title: String(localized: "Unread Chats"), action: nil, keyEquivalent: "")
            header.isEnabled = false
            menu.addItem(header)
            for chat in dockMenu.unreadChats {
                let item = NSMenuItem(title: chat.title, action: #selector(selectDockMenuChat(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = chat.roomID
                item.isEnabled = true
                menu.addItem(item)
            }
        }

        if !dockMenu.recentChats.isEmpty {
            if !dockMenu.unreadChats.isEmpty {
                menu.addItem(.separator())
            }
            let header = NSMenuItem(title: String(localized: "Recent Chats"), action: nil, keyEquivalent: "")
            header.isEnabled = false
            menu.addItem(header)
            for chat in dockMenu.recentChats {
                let item = NSMenuItem(title: chat.title, action: #selector(selectDockMenuChat(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = chat.roomID
                item.isEnabled = true
                menu.addItem(item)
            }
        }

        return menu
    }

    @objc private func selectDockMenuChat(_ sender: NSMenuItem) {
        guard let roomID = sender.representedObject as? String else { return }
        Task {
            _ = await menuCoordinator.openChatFromExternalMenu(roomID)
        }
    }

    /// The question as an alert: a sheet on the window in front (Settings, or the main window for the command bar),
    /// or on its own when no window is. Esc is Keep Showing. It returns how to take the alert down, for Incognito
    /// turned off while it is up (HideTypingQuestion): ending the sheet, or stopping the app-modal alert.
    private static func askToHideTyping(_ answer: @escaping @MainActor (Bool) -> Void) -> (@MainActor () -> Void) {
        let alert = NSAlert()
        alert.messageText = ConversationModel.hideTypingQuestion
        alert.addButton(withTitle: ConversationModel.hideTypingButton)
        alert.addButton(withTitle: ConversationModel.keepShowingTypingButton).keyEquivalent = "\u{1b}"
        if let window = NSApp.keyWindow {
            var lockObserver: NSObjectProtocol?
            lockObserver = NotificationCenter.default.addObserver(
                forName: SystemLifecycleModel.didLockNotification,
                object: nil,
                queue: .main
            ) { [weak window] _ in
                MainActor.assumeIsolated {
                    guard let window, window.attachedSheet === alert.window else { return }
                    window.endSheet(alert.window, returnCode: .abort)
                }
            }
            alert.beginSheetModal(for: window) { response in
                if let lockObserver { NotificationCenter.default.removeObserver(lockObserver) }
                let hide = response == .alertFirstButtonReturn
                Task { @MainActor in answer(hide) }
            }
            return { [weak window] in
                if let lockObserver { NotificationCenter.default.removeObserver(lockObserver) }
                guard let window, window.attachedSheet === alert.window else { return }
                window.endSheet(alert.window, returnCode: .abort)
            }
        }
        var lockObserver: NSObjectProtocol?
        lockObserver = NotificationCenter.default.addObserver(
            forName: SystemLifecycleModel.didLockNotification,
            object: nil,
            queue: .main
        ) { _ in
            MainActor.assumeIsolated {
                if NSApp.modalWindow === alert.window { NSApp.abortModal() }
            }
        }
        // Run on the next turn, so the way to take it down is handed back first: runModal doesn't return until the
        // alert is answered or stopped.
        DispatchQueue.main.async {
            let response = alert.runModal()
            if let lockObserver { NotificationCenter.default.removeObserver(lockObserver) }
            Task { @MainActor in answer(response == .alertFirstButtonReturn) }
        }
        return {
            if let lockObserver { NotificationCenter.default.removeObserver(lockObserver) }
            if NSApp.modalWindow === alert.window { NSApp.abortModal() }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        lifecycle.shouldTerminateWhenMainWindowClosed
    }

    /// Quitting first tells each chat I'm typing in that I stopped (both composers), then hands every held (undo
    /// send) message to the engine and waits for its answer, for at most `AppModel.sendHeldAtQuitTimeout` (5 s), so
    /// nothing held is left to the next start unless the engine is stuck. Then it waits for the engine to stop
    /// (SIGTERM, then SIGKILL after ten seconds), so it never outlives the app holding its data directory's lock.
    /// `AppModel.quit` does all three. Adding `.modalPanel` to the main run loop's common modes ensures the
    /// `@MainActor` dispatch queue continues draining while AppKit spins its modal `.terminateLater` loop.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        CFRunLoopAddCommonMode(CFRunLoopGetMain(), CFRunLoopMode(RunLoop.Mode.modalPanel.rawValue as CFString))
        PictureInPictureController.shared.stopForApplicationTermination()
        conversation.audioPlayer.stopForApplicationTermination()
        Task {
            await model.quit(conversation)
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}
