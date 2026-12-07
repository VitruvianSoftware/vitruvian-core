// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Combine
import Foundation

/// The chats a Custom… reminder is for, fixed when Custom… was chosen.
public struct ReminderRequest: Identifiable, Equatable, Sendable {
    public let id: UUID
    public let ids: [String]

    public init(id: UUID = UUID(), ids: [String]) {
        self.id = id
        self.ids = ids
    }
}

/// A banner above the inbox: an account that needs the person.
public struct AccountBanner: Equatable, Identifiable, Sendable {
    public enum Reason: Equatable, Sendable {
        /// The network ended the session.
        case loggedOut
        /// The network refused the saved sign-in.
        case badCredentials
        /// The bridge hit an error it could not get past; `detail` is its message.
        case unknownError
        /// The engine could not start the network; `detail` says why.
        case notStarted
    }

    /// The button on the banner.
    public enum Action: Equatable, Sendable {
        /// Starts that network's login again.
        case reconnect
    }

    public let network: String
    public let displayName: String
    public let reason: Reason
    /// The engine's own words: the bridge's message, or why the network did not start. May be empty. Help only,
    /// never the banner's title (no bridge English reaches a person as Vitruvian Courier's copy).
    public let detail: String
    public let action: Action?
    /// The account that needs the person (a `Login.accountID`): what Reconnect signs in again. Nil for a banner about
    /// the network as a whole (it did not start, or the engine lists no account for it).
    public let accountID: String?
    /// What the network calls that account, set only when the network has more than one: the banner names it.
    public let accountName: String?

    public init(network: String, displayName: String, reason: Reason, detail: String, action: Action?,
                accountID: String? = nil, accountName: String? = nil) {
        self.network = network
        self.displayName = displayName
        self.reason = reason
        self.detail = detail
        self.action = action
        self.accountID = accountID
        self.accountName = accountName
    }

    /// Network and account (C17): two accounts of one network are two banners.
    public var id: String { accountID.map { network + "\t" + $0 } ?? network }

    /// The network as the banner's title names it: "WhatsApp", or with more than one account "WhatsApp (+1 555 0101)".
    public var titleName: String {
        guard let accountName else { return displayName }
        return String(localized: "\(displayName) (\(accountName))")
    }
}

/// One linked account in the strip at the top of the inbox.
public struct AccountStatusItem: Equatable, Identifiable, Sendable {
    public let network: String
    public let displayName: String
    /// The bridge is connecting, or has lost its connection and is trying again.
    public let isReconnecting: Bool
    /// The engine hasn't started the network yet this session (STARTING): "Starting…".
    public let isStarting: Bool
    /// The account (a `Login.accountID`); nil when the engine lists none for a linked network.
    public let accountID: String?
    /// What the network calls the account, set only when the network has more than one.
    public let accountName: String?

    public init(network: String, displayName: String, isReconnecting: Bool, isStarting: Bool = false,
                accountID: String? = nil, accountName: String? = nil) {
        self.network = network
        self.displayName = displayName
        self.isReconnecting = isReconnecting
        self.isStarting = isStarting
        self.accountID = accountID
        self.accountName = accountName
    }

    /// Network and account (C17): two accounts of one network are two items.
    public var id: String { accountID.map { network + "\t" + $0 } ?? network }

    /// What the strip says beside the item's mark: "Starting…" while the engine hasn't started the network,
    /// "Reconnecting…" while the bridge is trying again; nil for a connected account, which says nothing.
    public var statusLabel: String? {
        if isStarting { return NetworkChoice.startingLabel }
        if isReconnecting { return String(localized: "Reconnecting…") }
        return nil
    }

    /// The item's tooltip: the network, named with its account when it has more than one ("WhatsApp (+1 555
    /// 0101)"), then the status, if any ("WhatsApp: Starting…").
    public var tooltip: String {
        let name = accountName.map { String(localized: "\(displayName) (\($0))") } ?? displayName
        guard let statusLabel else { return name }
        return String(localized: "account-status-tooltip", defaultValue: "\(name): \(statusLabel)",
                      comment: "The status strip's tooltip: the account, then its status.")
    }
}

/// The inbox: the chats a query lists, a page at a time, the open chat, the chats selected, and what the accounts
/// need.
///
/// **Pages.** The engine sorts and filters; the list is in its order. The first page is `pageSize` chats, and
/// `loadMore` reads the next with the last page's cursor. Only a null cursor is the last page: a page may hold
/// fewer chats than asked for (it ends early before 1 MiB) and still have more after it. A chat that moved between
/// two pages can come twice; the first copy is kept. Changing `query` reads its first page; no old cursor is
/// reused.
///
/// **Keeping the list right.** The model reads when the engine is greeted, on a resync, and when a change says a
/// row may have changed. A read starts at the top and reads as many chats as are shown (at least a page), in pages
/// of `refreshPageSize`, so a chat further down that changed is read again too. A burst of changes is read once:
/// the first change opens a short window, changes inside it add nothing, and the read follows. A change that comes
/// while a read is in flight asks for one more read after it, however many come.
///
/// An answer is written only if it came from the client that is up now, for the query that is shown now. A read
/// that was in flight when the engine restarted is dropped, and the new engine's greeting reads again.
///
/// **Actions** act on `targets`: the chats selected while selecting, else the open chat. A bulk action is one call
/// per 500 chats (the most the engine takes). What can be undone shows a toast with Undo, which reverses exactly the
/// chats the engine said it changed. Every state here is Vitruvian Courier's own, on this Mac; which of them a network also
/// hears is the engine's business (Account.syncs), and an unread mark never reaches one.
@MainActor
public final class InboxModel: ObservableObject {
    /// The chats in a page that `loadMore` reads, and the least a refresh reads.
    public static let pageSize = 200
    /// The chats in each page of a refresh.
    public static let refreshPageSize = 500
    /// The most chats one call may name (protocol.json's "1 to 500 chats").
    static let batchSize = 500
    /// Maximum number of recently viewed chat room IDs retained for the Dock menu.
    public static let maxRecentlyViewed = 20
    /// Synthetic selection tag for the inline "New Chat" placeholder row at the top of the inbox list.
    public static let newChatRowID = "__vitruvian_courier_new_chat__"

    /// The chats shown, in the engine's order for `query`.
    @Published public private(set) var rows: [InboxRow] = [] {
        didSet {
            var map: [String: InboxRow] = [:]
            map.reserveCapacity(rows.count * 2)
            for row in rows {
                if map[row.id] == nil { map[row.id] = row }
                if map[row.roomID] == nil { map[row.roomID] = row }
            }
            cachedRowsByID = map
            if let openID = selectedRoomID, let current = map[openID] {
                onOpenRowUpdated(current)
            }
            refreshCandidateGroupMembersIfNeeded()
            refreshRequestHandlesIfNeeded()
        }
    }
    private var cachedRowsByID: [String: InboxRow] = [:]
    /// Most-recently-viewed chat room IDs (newest first), used by `DockMenuModel` for "Recent Chats".
    @Published public private(set) var recentlyViewedRoomIDs: [String] = []
    /// Whether the inbox has been read at least once from the engine that is up or was.
    @Published public private(set) var isLoaded = false
    /// What the inbox lists. A change reads the first page again.
    @Published public var query = InboxQuery() {
        didSet { if query != oldValue { queryChanged() } }
    }
    /// There are more chats after `rows`: `loadMore` reads them.
    @Published public private(set) var hasMore = false
    /// The chats selected, while selecting.
    @Published public private(set) var selection: Set<String> = []
    @Published public private(set) var isSelecting = false
    /// What was just done, with Undo when it can be. It goes after `toastDuration` or on the next action.
    @Published public private(set) var toast: Toast?
    /// Active Start New Chat / New Group / Blast modal draft (`⌘N` / `⌘⇧N`).
    @Published public var startNewChatDraft: StartNewChatDraft?
    /// Active Merge / Edit Merged Chat modal draft.
    @Published public var mergedChatEditorDraft: MergedChatEditorDraft?
    /// What each chat's network said its chat can do, and when (room.features). Not published: the menu reads it as it
    /// opens, and a change here should not draw the list again.
    private var chatFeaturesCache: [String: (features: ChatFeatures, at: Date)] = [:]
    private var featuresInFlight: Set<String> = []
    /// Active Custom… reminder sheet request (`RemindMeMenu`).
    @Published public var customReminder: ReminderRequest?
    /// Whether the ⌘L Remind Me popover is presented.
    @Published public var isRemindPopoverPresented = false
    /// The chats the Snooze… sheet is open for, fixed when it was chosen.
    @Published public var snoozeRequest: ReminderRequest?
    /// The time now, for snoozes; tests give one they move.
    public var snoozeNow: () -> Date = { Date() }
    /// Waits between looks at which snoozes are due; tests give one they can open.
    public var snoozeSleep: @Sendable (TimeInterval) async -> Void = { seconds in
        try? await Task.sleep(nanoseconds: UInt64(max(0, seconds) * 1_000_000_000))
    }
    /// A snooze ended: the chat is back, unread. The app points it at the notification.
    public var onSnoozeEnded: @MainActor (InboxRow) -> Void = { _ in }
    private var snoozeTicker: Task<Void, Never>?
    private var snoozeSubscription: AnyCancellable?
    private var snoozeViewSubscription: AnyCancellable?
    private var labelSchedulesSubscription: AnyCancellable?
    /// Whether the ⌘⌥A Filter by Account popover is presented.
    @Published public var isAccountPopoverPresented = false
    /// Known merged chats keyed by `mergeID` (`merge:xyz`), owned by `AppModel.mergedChats`.
    public var mergedChats: [String: MergedChat] {
        get { appModel.mergedChats }
        set { appModel.setMergedChats(newValue) }
    }

    /// The open chat's row was looked up because the list doesn't have it: its unread count is known only now,
    /// after the chat opened, for the conversation's "New" divider. The app sets it.
    public var onSelectedRowLookedUp: @MainActor (InboxRow) -> Void = { _ in }
    /// Called whenever `rows` refreshes and includes a fresh copy of the currently open chat's row.
    public var onOpenRowUpdated: @MainActor (InboxRow) -> Void = { _ in }
    /// "Reconnect" on a banner: sign that account in again (`accountID`), or with nil the network's own sign-in. The
    /// app points it at the sign-in flow.
    public var onReconnect: @MainActor (_ network: String, _ accountID: String?) -> Void = { _, _ in }
    /// Incognito is on (`ConversationModel.incognitoIsOn`): "Mark chats read when I archive them" marks nothing read
    /// then. The app points it at the conversation.
    public var isIncognito: @MainActor () -> Bool = { false }
    /// "Add a network". The app points it at the sign-in flow's picker.
    public var onAddNetwork: @MainActor () -> Void = {}
    /// Opens a merged chat in the conversation view when a merged inbox row is selected.
    public var onOpenMergedChat: @MainActor (MergedChat) -> Void = { _ in }

    public let preferences: InboxPreferences
    private let entitlement: any EntitlementProvider
    private let appModel: AppModel
    private let hasTelegramCredentials: @MainActor () -> Bool
    /// What `hasTelegramCredentials` said, and for which accounts and which engine: reading the app bundle and the
    /// Keychain on every redraw of a view that shows `banners` would be wasteful, so it is asked once per change.
    private var telegramKeysAnswer: (accounts: [Account], connectedAt: Date?, has: Bool)?
    private let window: TimeInterval
    private let retryDelay: TimeInterval
    private let sleep: @Sendable (TimeInterval) async -> Void
    private let toastDuration: TimeInterval
    private let toastSleep: @Sendable (TimeInterval) async -> Void
    private var subscription: AnyCancellable?

    /// The task that reads, from the first change until the last read is done. Nil when idle.
    private var reading: Task<Void, Never>?
    /// A read is in flight (or about to be, once the window is over): changes now ask for one more read.
    private var readInFlight = false
    private var readAgain = false

    /// The cursor of the page after `rows`; nil when `rows` ends the list.
    private var nextCursor: String?
    /// Goes up with each new query: an answer for an older one is dropped.
    private var queryGeneration = 0
    /// Goes up each time a read replaces `rows`: a page read for the rows before it is dropped.
    private var listVersion = 0
    /// The next read is a new query's: its first page, not as many chats as the old query showed.
    private var firstPageOnly = false
    private var loadingMore: Task<Void, Never>?

    /// The chat a shift-click extends the selection from: the last one selected.
    private var anchor: String?
    /// The chat ⇧J and ⇧K last reached, where the next one moves from.
    private var cursor: String?
    private var undoAction: (@MainActor () async -> Void)?
    private var toastTimer: Task<Void, Never>?
    private var startNewChatSearchTask: Task<Void, Never>?

    /// The open chat's row when the list doesn't have it (a search opened an archived, hidden, low priority or
    /// request chat, or one past the pages read): looked up once by id when it opened, and kept until another chat
    /// opens. The list's own row wins whenever it has the chat.
    @Published private var lookedUpRow: InboxRow? {
        didSet { refreshCandidateGroupMembersIfNeeded() }
    }
    private var memberLookupAttempted = Set<String>()
    /// Message requests from someone the bridge could not name, and the handle (username, number or email) the
    /// engine has for them in the chat's member profile.
    @Published public private(set) var requestHandles: [String: String] = [:]
    private let requestHandleLoader = RequestHandleLoader()
    private var requestHandleRetry: Task<Void, Never>?
    private var knownMembersSubscription: AnyCancellable?
    private var nicknameSubscription: AnyCancellable?
    /// Remembers the open chat for the next launch (the main window's inbox only; nil keeps nothing).
    private let lastOpenChat: LastOpenChatStore?
    /// The last open chat has been looked for, once, after the first read of the list. Until then the selection is not
    /// remembered: the app starts with no chat open, and that must not wipe the chat it is about to open again.
    private var lastChatRestoreDone = false
    private var lastChatRestoreInFlight = false
    /// How many times the engine couldn't be asked whether the chat exists (a failed lookup is tried once more, on the
    /// next load of the list, and then given up on without forgetting the chat).
    private var lastChatRestoreFailures = 0
    private var unlockObserver: AnyCancellable?
    /// The last open chat is being looked for: the window shows its loading state, not "no chat open", so the inbox
    /// doesn't flash its empty pane and then jump to the chat.
    @Published public private(set) var isRestoringLastChat = false
    /// The lookup in flight for the open chat, which a draft asked for meanwhile shares. `serial` tells a lookup
    /// from an older one for the same chat.
    private var rowLookup: (roomID: String, serial: Int, task: Task<InboxRow?, Never>)?
    private var lookupSerial = 0
    private var selectionSubscription: AnyCancellable?
    private weak var observedLifecycle: SystemLifecycleModel?
    private var lockObserver: AnyCancellable?
    private let followsAppSelection: Bool
    @Published private var detachedSelectedRoomID: String?
    public var onSelectDetachedRoom: (@MainActor (String?) -> Void)?
    private var chatHistory: [String] = []
    private var chatHistoryIndex: Int = -1
    private var navigatingHistory = false

    /// - Parameters:
    ///   - hasTelegramCredentials: whether the app has an app ID to start Telegram with (its own, or one the person
    ///     saved). Without one Telegram is "not started" by design, and Add a network asks for the keys, so that
    ///     is no banner; with one, a Telegram that did not start is a fault and says so. The default says it has.
    ///   - preferences: the inbox's settings. Required: the Settings screen, the notifications and this model must
    ///     share one object, because it reads the defaults once and a second copy would not see a change.
    ///   - entitlement: what the person's plan includes. A feature it doesn't is never asked of the engine.
    ///   - window: how long changes are gathered before one read, in seconds.
    ///   - retryDelay: how long after a failed read the next one waits, in seconds.
    ///   - sleep: waits `window` and `retryDelay`; tests give one they can open.
    ///   - toastDuration: how long a toast shows, in seconds.
    ///   - toastSleep: waits `toastDuration`; tests give one they can open.
    public init(appModel: AppModel, hasTelegramCredentials: @escaping @MainActor () -> Bool = { true },
                preferences: InboxPreferences, entitlement: any EntitlementProvider = AlwaysEntitled(),
                followsAppSelection: Bool = true, lastOpenChat: LastOpenChatStore? = nil,
                window: TimeInterval = 0.1, retryDelay: TimeInterval = 2,
                sleep: @escaping @Sendable (TimeInterval) async -> Void = { await waitForInboxWindow($0) },
                toastDuration: TimeInterval = 6,
                toastSleep: @escaping @Sendable (TimeInterval) async -> Void = { await waitForInboxWindow($0) },
                lifecycle: SystemLifecycleModel? = nil) {
        self.appModel = appModel
        self.hasTelegramCredentials = hasTelegramCredentials
        self.preferences = preferences
        self.entitlement = entitlement
        self.followsAppSelection = followsAppSelection
        self.lastOpenChat = lastOpenChat
        self.window = window
        self.retryDelay = retryDelay
        self.sleep = sleep
        self.toastDuration = toastDuration
        self.toastSleep = toastSleep
        self.observedLifecycle = lifecycle
        // The views watch this model; the open chat and the accounts are the app model's.
        subscription = appModel.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() }
        nicknameSubscription = AccountNicknameStore.shared.objectWillChange.sink { [weak self] _ in
            self?.objectWillChange.send()
        }
        knownMembersSubscription = KnownGroupMembersStore.shared.didUpdate.sink { [weak self] appID in
            guard let self, appID == ObjectIdentifier(self.appModel) else { return }
            self.objectWillChange.send()
        }
        appModel.onConnect { [weak self] _ in
            guard let self else { return }
            self.memberLookupAttempted.removeAll()
            self.requestHandleLoader.reset()
            self.requestHandles = [:]
            KnownGroupMembersStore.shared.clear(in: self.appModel)
            self.requestRead(waiting: false)
        }
        appModel.onChange { [weak self] change in self?.handle(change) }
        if followsAppSelection {
            selectionSubscription = appModel.$selectedRoomID.removeDuplicates().sink { [weak self] roomID in
                self?.selectionChanged(to: roomID)
            }
        }
        // A chat to reopen while the app was locked at launch is opened once it is unlocked.
        unlockObserver = NotificationCenter.default
            .publisher(for: SystemLifecycleModel.didUnlockNotification)
            .sink { [weak self] _ in self?.restoreLastOpenChat() }
        if followsAppSelection, lastOpenChat?.load() != nil { isRestoringLastChat = true }
        self.lockObserver = NotificationCenter.default
            .publisher(for: SystemLifecycleModel.didLockNotification)
            .sink { [weak self] notification in
                self?.observedLifecycle = notification.object as? SystemLifecycleModel
                self?.dismissAllPresentations()
            }
        // The views watch this model; a snooze changes what they show. The Snoozed view lists the store, so it is
        // read again when the store changes.
        snoozeSubscription = preferences.snooze.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() }
        labelSchedulesSubscription = preferences.labelSchedules.objectWillChange
            .sink { [weak self] _ in self?.objectWillChange.send() }
        snoozeViewSubscription = preferences.snooze.$snoozed.dropFirst().sink { [weak self] _ in
            guard let self, self.query.space == SnoozeStore.spaceID else { return }
            self.requestRead(waiting: false)
        }
        if followsAppSelection {
            appModel.onConnect { [weak self] _ in await self?.wakeDueSnoozes() }
            ensureSnoozeTicker()
        }
    }

    /// Clears all sheets, popovers, and bulk-selection mode owned by `InboxModel`.
    public func dismissAllPresentations() {
        startNewChatSearchTask?.cancel()
        startNewChatSearchTask = nil
        startNewChatDraft = nil
        mergedChatEditorDraft = nil
        customReminder = nil
        snoozeRequest = nil
        isRemindPopoverPresented = false
        isAccountPopoverPresented = false
        if isSelecting {
            endSelecting()
        }
    }

    public var lifecycle: SystemLifecycleModel {
        observedLifecycle ?? appModel.lifecycle
    }

    public var isLocked: Bool {
        !AppLockGate.shared.canPerform(.other, lifecycle: observedLifecycle ?? appModel.lifecycle)
    }

    // MARK: - What the views show

    public var accounts: [Account] { appModel.accounts }

    /// The open chat's id. It is the app model's (or, in a detached space window, that window's); a refresh never changes it.
    public var selectedRoomID: String? {
        followsAppSelection ? appModel.selectedRoomID : detachedSelectedRoomID
    }

    /// Whether `roomID` is currently open in the conversation pane (directly or as a member of the open merged chat).
    public func isOpen(_ roomID: String) -> Bool {
        if followsAppSelection {
            return appModel.isOpen(roomID: roomID)
        }
        guard let selected = detachedSelectedRoomID else { return false }
        if selected == roomID { return true }
        if let merge = mergedChats[selected], merge.roomIDs.contains(roomID) {
            return true
        }
        return false
    }

    /// The open chat's row: the list's, or for a chat the list doesn't have, the one looked up when it opened. Nil
    /// when nothing is open, or the open chat is neither in the list nor looked up (yet).
    public var selectedRow: InboxRow? {
        guard let id = selectedRoomID else { return nil }
        return knownRow(id)
    }

    /// A chat's unread count as the inbox knows it (its row's), for the "New" divider; 0 when it doesn't know.
    public func unreadCount(of roomID: String) -> Int {
        knownRow(roomID)?.unread ?? 0
    }

    /// A chat's draft as the engine keeps it, from the row the inbox has; nil when it has none (then
    /// `lookUpDraft`).
    public func savedDraft(of roomID: String) -> String? {
        knownRow(roomID)?.draft
    }

    /// A chat's row as the inbox knows it: the list's, else the open chat's looked-up row; nil when it has neither.
    public func row(of roomID: String) -> InboxRow? {
        knownRow(roomID)
    }

    /// Populates `rows` and `isLoaded` directly for deterministic view snapshots without an engine.
    public func setSnapshotRowsForTesting(_ rows: [InboxRow]) {
        self.rows = rows
        self.isLoaded = true
    }

    /// Display title for `row`, preferring confirmed room members in `KnownGroupMembersStore` over `memberPreview`.
    public func displayTitle(for row: InboxRow) -> String {
        if let entry = KnownGroupMembersStore.shared.entry(for: row.roomID, in: appModel) {
            return row.displayTitle(knownMembers: entry.members, isCompleteMemberList: entry.isComplete)
        }
        return row.displayTitle
    }

    /// Records confirmed members for `roomID` (for tests or pre-populated member lists).
    public func setKnownMembers(_ members: [GroupTitleMember], isComplete: Bool = true, for roomID: String) {
        KnownGroupMembersStore.shared.record(members, isComplete: isComplete, for: roomID, in: appModel)
    }

    private func refreshCandidateGroupMembersIfNeeded() {
        guard let client = appModel.client else { return }
        var candidates: [String] = []
        var allRows = rows
        if let lookedUpRow { allRows.append(lookedUpRow) }
        for row in allRows {
            guard !row.roomID.hasPrefix("merge:"),
                  row.mergeID.isEmpty,
                  ChatDisplayTitle.isCandidateGroupList(name: row.name, isDirect: row.isDirect, localName: row.localName),
                  KnownGroupMembersStore.shared.entry(for: row.roomID, in: appModel) == nil,
                  row.displayTitle == row.name,
                  !memberLookupAttempted.contains(row.roomID)
            else { continue }
            memberLookupAttempted.insert(row.roomID)
            candidates.append(row.roomID)
            if candidates.count >= 20 { break }
        }
        guard !candidates.isEmpty else { return }
        Task { [weak self] in
            for roomID in candidates {
                guard let self, client === self.appModel.client else { return }
                let result: MembersResult? = try? await client.call(
                    "room.members",
                    MembersParams(roomID: roomID, query: "", limit: 50)
                )
                guard client === self.appModel.client else { return }
                if let members = result?.members, !members.isEmpty {
                    let mapped = members.map { GroupTitleMember(userID: $0.userID, name: $0.name, isBot: $0.isBot) }
                    KnownGroupMembersStore.shared.record(
                        mapped,
                        isComplete: members.count < 50,
                        for: roomID,
                        in: self.appModel
                    )
                }
            }
        }
    }

    /// The sender's handle for a request the bridge gave a placeholder name; "" when the engine has none.
    public func requestHandle(for row: InboxRow) -> String {
        requestHandles[row.roomID] ?? ""
    }

    private func refreshRequestHandlesIfNeeded() {
        guard let client = appModel.client else { return }
        Task { [weak self] in
            guard let self else { return }
            let delay = await self.requestHandleLoader.run(
                candidates: { [weak self] in RequestHandleLoader.candidates(in: self?.rows ?? []) },
                fetch: { roomID in
                    let result: MembersResult = try await client.call(
                        "room.members", MembersParams(roomID: roomID, query: "", limit: 5))
                    return result.members
                },
                onUpdate: { [weak self] in
                    guard let self else { return }
                    self.requestHandles = self.requestHandleLoader.handles
                })
            guard let delay, client === self.appModel.client else { return }
            // A lookup failed: try again once its wait is over.
            self.requestHandleRetry?.cancel()
            self.requestHandleRetry = Task { [weak self] in
                try? await Task.sleep(for: .seconds(delay))
                guard !Task.isCancelled else { return }
                self?.refreshRequestHandlesIfNeeded()
            }
        }
    }

    /// The list's row of a chat, else the open chat's looked-up row.
    private func knownRow(_ roomID: String) -> InboxRow? {
        cachedRowsByID[roomID]
            ?? lookedUpRow.flatMap { ($0.id == roomID || $0.roomID == roomID) ? $0 : nil }
    }

    /// Records `roomID` at the front of `recentlyViewedRoomIDs` (deduplicated, capped at `maxRecentlyViewed`).
    public func recordRecentlyViewed(_ roomID: String) {
        guard !roomID.isEmpty, !roomID.hasPrefix("merge:") else { return }
        var updated = recentlyViewedRoomIDs.filter { $0 != roomID }
        updated.insert(roomID, at: 0)
        if updated.count > Self.maxRecentlyViewed {
            updated = Array(updated.prefix(Self.maxRecentlyViewed))
        }
        recentlyViewedRoomIDs = updated
        if !navigatingHistory {
            if chatHistoryIndex >= 0, chatHistoryIndex < chatHistory.count, chatHistory[chatHistoryIndex] == roomID {
                return
            }
            if chatHistoryIndex >= 0, chatHistoryIndex + 1 < chatHistory.count {
                chatHistory.removeSubrange((chatHistoryIndex + 1)..<chatHistory.count)
            }
            chatHistory.append(roomID)
            if chatHistory.count > Self.maxRecentlyViewed {
                chatHistory.removeFirst(chatHistory.count - Self.maxRecentlyViewed)
            }
            chatHistoryIndex = chatHistory.count - 1
        }
    }

    /// Another chat opened: the row looked up for the last is let go, and one the list doesn't have is looked up,
    /// once, by id (as SearchModel reads the chat it searches in).
    private func selectionChanged(to roomID: String?) {
        if startNewChatDraft != nil {
            cancelStartNewChat()
        }
        // A chat opened is always the one remembered. "No chat open" is, only once the last chat has been looked for: the
        // app starts with none, and that must not wipe the chat about to be opened again.
        if followsAppSelection, roomID != nil || lastChatRestoreDone { lastOpenChat?.save(roomID) }
        if let roomID {
            recordRecentlyViewed(roomID)
            markSeenAfterSnooze(roomID)
        }
        // A lookup still out for the chat left behind isn't cancelled: a draft may be waiting on its answer.
        lookedUpRow = nil
        rowLookup = nil
        guard let roomID, !roomID.hasPrefix("merge:"),
              cachedRowsByID[roomID] == nil,
              let client = appModel.client else { return }
        lookupSerial += 1
        let serial = lookupSerial
        let task = Task<InboxRow?, Never> {
            let result: InboxResult? = try? await client.call("inbox.list", InboxListParams(roomIDs: [roomID]))
            return result?.rooms.first { $0.roomID == roomID }
        }
        rowLookup = (roomID, serial, task)
        Task { [weak self] in
            let row = await task.value
            guard let self, self.rowLookup?.serial == serial, client === self.appModel.client, let row else { return }
            self.lookedUpRow = row
            self.onSelectedRowLookedUp(row)
        }
    }

    /// Opens again the chat the window had open when the app last closed, once the list has loaded (and the app is
    /// unlocked). The chat is forgotten only when the engine says it doesn't exist: if the engine couldn't be asked, it
    /// is kept and asked again on the next load of the list, once. A chat opened by then (a click on a notification at
    /// launch, say) wins, and is the one remembered.
    private func restoreLastOpenChat() {
        guard followsAppSelection, isLoaded, !lastChatRestoreDone, !lastChatRestoreInFlight,
              let store = lastOpenChat else { return }
        guard let id = store.load() else {
            finishRestoringLastChat()
            return
        }
        if !appModel.openRoomIDs.isEmpty {
            store.save(appModel.selectedRoomID)
            finishRestoringLastChat()
            return
        }
        guard !isLocked else { return } // asked again when unlocked
        lastChatRestoreInFlight = true
        Task { [weak self] in
            guard let self else { return }
            let outcome: RowLookup = id.hasPrefix("merge:")
                ? (self.mergedChats[id] != nil ? .found : .missing)
                : await self.lookUpRowOutcome(id)
            self.lastChatRestoreInFlight = false
            if !self.appModel.openRoomIDs.isEmpty {
                store.save(self.appModel.selectedRoomID) // chosen while the lookup was out
                self.finishRestoringLastChat()
                return
            }
            switch outcome {
            case .found:
                self.select(id)
                self.finishRestoringLastChat()
            case .missing:
                store.save(nil)
                self.finishRestoringLastChat()
            case .failed:
                // Kept. The inbox shows meanwhile; the next load of the list asks once more.
                self.lastChatRestoreFailures += 1
                self.isRestoringLastChat = false
                if self.lastChatRestoreFailures >= 2 { self.finishRestoringLastChat() }
            }
        }
    }

    private func finishRestoringLastChat() {
        lastChatRestoreDone = true
        isRestoringLastChat = false
    }

    /// What the engine said when asked for one chat.
    enum RowLookup { case found, missing, failed }

    /// Whether the engine has the chat: `.missing` only when it answered and doesn't; `.failed` when it couldn't answer.
    func lookUpRowOutcome(_ roomID: String) async -> RowLookup {
        if knownRow(roomID) != nil { return .found }
        guard let client = appModel.client else { return .failed }
        do {
            let result: InboxResult = try await client.call("inbox.list", InboxListParams(roomIDs: [roomID]))
            guard client === appModel.client else { return .failed }
            return result.rooms.contains { $0.roomID == roomID } ? .found : .missing
        } catch {
            return .failed
        }
    }

    public func select(_ roomID: String?) {
        guard !isLocked else { return }
        if startNewChatDraft != nil {
            cancelStartNewChat()
        }
        var resolved = roomID
        if let roomID, !query.space.hasPrefix("account:") {
            if let merged = mergedChats[roomID] {
                onOpenMergedChat(merged)
                resolved = merged.mergeID
            } else if let row = cachedRowsByID[roomID], !row.mergeID.isEmpty,
                      let merged = mergedChats[row.mergeID] {
                onOpenMergedChat(merged)
                resolved = merged.mergeID
            }
        }
        if followsAppSelection {
            appModel.selectedRoomID = resolved
        } else {
            let changed = detachedSelectedRoomID != resolved
            detachedSelectedRoomID = resolved
            if changed {
                selectionChanged(to: resolved)
            }
            onSelectDetachedRoom?(resolved)
        }
    }

    /// The small account tag after a chat's name (shown while the network has more than one account): the nickname the
    /// person gave the account, else what the network calls it. Nil when the chat shows no tag.
    public func accountTag(for row: InboxRow) -> String? {
        guard let tag = row.accountTag else { return nil }
        return AccountNicknameStore.shared.label(network: row.network, networkName: tag, accounts: accounts)
    }

    /// A network's name for people, for its badge's tooltip: the engine's, or the network's own id before the
    /// accounts are read.
    public func networkName(_ network: String) -> String {
        accounts.first { $0.network == network }?.displayName ?? network
    }

    /// Whether Telegram has an app ID, asked again only when the accounts or the engine that is up change.
    private var telegramHasKeys: Bool {
        let accounts = self.accounts
        let connectedAt = appModel.connectedAt
        if let answer = telegramKeysAnswer, answer.accounts == accounts, answer.connectedAt == connectedAt {
            return answer.has
        }
        let has = hasTelegramCredentials()
        telegramKeysAnswer = (accounts, connectedAt, has)
        return has
    }

    /// What needs the person, in the engine's order: one banner per account (login) that the network signed out,
    /// refused or stuck on an error, naming the account when the network has more than one; or one for a network
    /// that did not start. A network still starting (STARTING) has none, whatever its accounts last were. A network
    /// whose engine lists no account is read from its summary state, as before accounts had logins.
    public var banners: [AccountBanner] {
        accounts.flatMap { account -> [AccountBanner] in
            switch account.state {
            case .starting:
                return []
            case .notStarted:
                // Telegram without an app ID is not a fault: Add a network asks for the keys when it is picked.
                // Nor is the "not started" of a list that is not the connected engine's word: the engine is not up,
                // or it is up and has not yet answered accounts.list, so the list is still the previous engine's (as
                // when the engine restarts to start Telegram with keys just saved).
                if account.network == "telegram",
                   appModel.engineState != .connected || appModel.accountsReadAt == nil || !telegramHasKeys {
                    return []
                }
                return [AccountBanner(network: account.network, displayName: account.displayName,
                                      reason: .notStarted, detail: account.notStarted, action: nil)]
            default:
                break
            }
            guard !account.logins.isEmpty else {
                return Self.reason(of: account.state).map {
                    [AccountBanner(network: account.network, displayName: account.displayName, reason: $0,
                                   detail: account.error, action: .reconnect)]
                } ?? []
            }
            let named = account.logins.count > 1
            return account.logins.compactMap { login in
                Self.reason(of: login.state).map {
                    AccountBanner(network: account.network, displayName: account.displayName, reason: $0,
                                  detail: login.error, action: .reconnect, accountID: login.accountID,
                                  accountName: named ? Self.name(of: login, on: account.network) : nil)
                }
            }
        }
    }

    /// Why an account in `state` needs the person; nil when it doesn't.
    private static func reason(of state: AccountState) -> AccountBanner.Reason? {
        switch state {
        case .loggedOut: .loggedOut
        case .badCredentials: .badCredentials
        case .unknownError: .unknownError
        default: nil
        }
    }

    /// An account's name for a banner or the strip: the nickname the person gave it, else what the network calls it;
    /// nil when it has neither.
    private static func name(of login: Login, on network: String) -> String? {
        let label = AccountNicknameStore.shared.label(network: network, accountID: login.accountID,
                                                      fallback: login.remoteName)
        return label.isEmpty ? nil : label
    }

    /// One item per linked account (each login, named when the network has more than one), in the engine's order.
    /// A network still starting shows its accounts as starting.
    public var statusItems: [AccountStatusItem] {
        accounts.filter(Self.isLinked).flatMap { account -> [AccountStatusItem] in
            let starting = account.state == .starting
            guard !account.logins.isEmpty else {
                return [AccountStatusItem(network: account.network, displayName: account.displayName,
                                          isReconnecting: !starting && Self.reconnectingStates.contains(account.state),
                                          isStarting: starting)]
            }
            let named = account.logins.count > 1
            return account.logins.map { login in
                AccountStatusItem(network: account.network, displayName: account.displayName,
                                  isReconnecting: !starting && Self.reconnectingStates.contains(login.state),
                                  isStarting: starting, accountID: login.accountID,
                                  accountName: named ? Self.name(of: login, on: account.network) : nil)
            }
        }
    }

    /// Each network with an account linked, once, in the engine's order: what filters by network (search's account
    /// chip) lists, however many accounts a network has.
    public var linkedNetworks: [AccountStatusItem] {
        var seen = Set<String>()
        return statusItems.filter { seen.insert($0.network).inserted }
    }

    /// No network is linked yet, so the window offers to add one. False until the engine has listed its accounts,
    /// and while any network is still starting (its account may be about to come back).
    public var showsAddNetwork: Bool {
        !accounts.isEmpty && !accounts.contains(where: Self.isLinked)
            && !accounts.contains { $0.state == .starting }
    }

    /// The states in which the bridge is trying to get (back) online (spec §5, "Network drops").
    static let reconnectingStates: Set<AccountState> = [.connecting, .transientDisconnect, .bridgeUnreachable]

    /// States only an account that has been logged in reaches. The others (not started, unconfigured, starting,
    /// running) say nothing about a login, so a network is linked there only if the engine names its account.
    private static let linkedStates: Set<AccountState> = [
        .connecting, .backfilling, .connected, .transientDisconnect, .badCredentials, .unknownError, .loggedOut,
        .bridgeUnreachable,
    ]

    static func isLinked(_ account: Account) -> Bool {
        linkedStates.contains(account.state) || !account.remoteName.isEmpty || !account.logins.isEmpty
    }

    public func perform(_ banner: AccountBanner) {
        switch banner.action {
        case .reconnect: onReconnect(banner.network, banner.accountID)
        case nil: break
        }
    }

    public func addNetwork() {
        onAddNetwork()
    }

    /// A chat's draft as the engine keeps it, wherever the chat is: its row when loaded, else looked up by id.
    /// Nil when the engine doesn't answer or doesn't have the chat: the draft is unknown, not empty.
    /// The chat's row: the one loaded, or with none, the engine's; nil when the engine has no such chat.
    public func lookUpRow(_ roomID: String) async -> InboxRow? {
        if let row = knownRow(roomID) { return row }
        guard let client = appModel.client else { return nil }
        let result: InboxResult? = try? await client.call("inbox.list", InboxListParams(roomIDs: [roomID]))
        guard client === appModel.client else { return nil }
        return result?.rooms.first { $0.roomID == roomID }
    }

    public func lookUpDraft(_ roomID: String) async -> String? {
        if let row = knownRow(roomID) { return row.draft }
        if let lookup = rowLookup, lookup.roomID == roomID {
            // The open chat's row is being looked up already: its answer has the draft.
            let client = appModel.client
            let row = await lookup.task.value
            guard client === appModel.client else { return nil }
            return row?.draft
        }
        guard let client = appModel.client else { return nil }
        let result: InboxResult? = try? await client.call("inbox.list", InboxListParams(roomIDs: [roomID]))
        guard client === appModel.client else { return nil }
        return result?.rooms.first { $0.roomID == roomID }?.draft
    }

    // MARK: - Moving through the list

    public func selectNext() { move(by: 1) }
    public func selectPrevious() { move(by: -1) }

    /// `History: Previous Chat` (`⌃⌥←`): navigates back in recently viewed chat history.
    public func selectPreviousRecentChat() {
        guard chatHistoryIndex > 0 else { return }
        chatHistoryIndex -= 1
        let target = chatHistory[chatHistoryIndex]
        navigatingHistory = true
        defer { navigatingHistory = false }
        select(target)
    }

    /// `History: Next Chat` (`⌃⌥→`): navigates forward in recently viewed chat history.
    public func selectNextRecentChat() {
        guard chatHistoryIndex >= 0, chatHistoryIndex + 1 < chatHistory.count else { return }
        chatHistoryIndex += 1
        let target = chatHistory[chatHistoryIndex]
        navigatingHistory = true
        defer { navigatingHistory = false }
        select(target)
    }

    /// `Cycle Chats (hold shift to reverse)` (`⌃Tab` / `⌃⇧Tab`): cycles through `rows` wrapping at the ends.
    public func cycleChat(reverse: Bool = false) {
        guard !rows.isEmpty else { return }
        let step = reverse ? -1 : 1
        let target: Int
        if let current = selectedIndex {
            target = (current + step + rows.count) % rows.count
        } else {
            target = reverse ? rows.count - 1 : 0
        }
        select(rows[target].id)
    }

    /// With nothing open, next opens the first chat and previous the last. The list does not wrap.
    private func move(by step: Int) {
        guard !rows.isEmpty else { return }
        let target: Int
        if let current = selectedIndex {
            target = min(max(current + step, 0), rows.count - 1)
        } else {
            target = step > 0 ? 0 : rows.count - 1
        }
        select(rows[target].id)
    }

    /// The next unread chat after the open one (unread messages, or marked unread, which a fired reminder also
    /// does: `InboxRow.isUnread`), and after the last, the first. Nothing moves when no other chat is unread.
    public func selectNextUnread() {
        guard !rows.isEmpty else { return }
        let start = selectedIndex ?? -1
        for step in 1 ... rows.count {
            let index = (start + step) % rows.count
            guard index != start else { continue }
            if rows[index].isUnread {
                select(rows[index].id)
                return
            }
        }
    }

    private var selectedIndex: Int? {
        guard let id = selectedRoomID else { return nil }
        return rows.firstIndex { $0.id == id || $0.roomID == id }
    }

    // MARK: - Filters

    /// Cycle Filters (⌥Tab): Unread, Drafts, Unanswered, DMs, Groups, then All, one at a time. From any other
    /// filters it starts at Unread.
    public func cycleFilter() {
        guard !isLocked else { return }
        let cycle = InboxFilter.cycle
        if query.filters.count == 1, let current = query.filters.first, let index = cycle.firstIndex(of: current) {
            query.filters = index + 1 < cycle.count ? [cycle[index + 1]] : []
        } else {
            query.filters = [cycle[0]]
        }
    }

    /// ⌘⇧Y: the Unread filter on or off, the other filters as they are.
    public func toggleUnreadFilter() {
        guard !isLocked else { return }
        if query.filters.contains(.unread) {
            query.filters.remove(.unread)
        } else {
            query.filters.insert(.unread)
        }
    }

    // MARK: - Pages

    /// Reads the page after the chats shown. It does nothing on the last page, and waits for a refresh that is in
    /// flight so the two never write over each other.
    public func loadMore() async {
        if let running = loadingMore {
            await running.value
            return
        }
        if let reading { await reading.value }
        if let running = loadingMore { // another loadMore started while this one waited
            await running.value
            return
        }
        guard let cursor = nextCursor, let client = appModel.client else { return }
        let generation = queryGeneration
        let version = listVersion
        let params = query.params(cursor: cursor, limit: Self.pageSize)
        let task = Task { [weak self] in
            let result: InboxResult? = try? await client.call("inbox.list", params)
            guard let self, let result, client === self.appModel.client, generation == self.queryGeneration,
                  version == self.listVersion else { return }
            // A chat that moved up between the pages is in both: the first copy stays.
            var seenRooms = Set(self.rows.map(\.roomID))
            var seenIDs = Set(self.rows.map(\.id))
            let isAccountSpace = self.query.space.hasPrefix("account:")
            let listed: [InboxRow] = self.dropSnoozed(from: result.rooms, inSpace: self.query.space)
            let pageRows: [InboxRow] = isAccountSpace
                ? listed.map { var r = $0; r.mergeID = ""; return r }
                : listed
            let combined = self.rows + pageRows.filter {
                seenRooms.insert($0.roomID).inserted && seenIDs.insert($0.id).inserted
            }
            self.rows = isAccountSpace
                ? combined
                : Self.collapseMergedRows(combined, mergedChats: self.mergedChats)
            self.nextCursor = result.nextCursor
            self.hasMore = result.nextCursor != nil
        }
        loadingMore = task
        await task.value
        loadingMore = nil
    }

    private func queryChanged() {
        queryGeneration += 1
        nextCursor = nil
        hasMore = false
        firstPageOnly = true
        requestRead(waiting: false)
    }

    // MARK: - Selecting

    /// The chats an action acts on: the selection while selecting (in the list's order), else the open chat.
    public var targets: [String] {
        guard isSelecting else { return selectedRoomID.map { [$0] } ?? [] }
        let shown = rows.map(\.id).filter(selection.contains)
        return shown + selection.subtracting(shown).sorted()
    }

    /// The rows of the chats an action would act on (`ids`, else `targets`) that are loaded, in that order. A menu
    /// reads them to say Archive or Unarchive, Pin or Unpin.
    public func targetRows(_ ids: [String]? = nil) -> [InboxRow] {
        let shown = rowsByID
        return (ids ?? targets).compactMap { shown[$0] }
    }

    /// Whether the person's plan includes a feature. A menu shows "Available with a plan" in place of an action
    /// it doesn't.
    public func isEntitled(_ feature: Feature) -> Bool { entitlement.isEntitled(feature) }

    /// Starts selecting, with the open chat selected.
    public func beginSelecting() {
        guard !isLocked, !isSelecting else { return }
        isSelecting = true
        selection = selectedRoomID.map { [$0] } ?? []
        anchor = selectedRoomID
        cursor = selectedRoomID
    }

    /// ⇧J (`step` 1) and ⇧K (-1): the chat below (above) the last one reached joins the selection. It starts
    /// selecting; from nothing open and nothing selected, ⇧J takes the first chat and ⇧K the last.
    public func extendSelection(by step: Int) {
        guard !rows.isEmpty else { return }
        beginSelecting()
        let start = (cursor ?? anchor).flatMap { id in rows.firstIndex { $0.id == id || $0.roomID == id } }
        let index: Int
        if let start {
            index = min(max(start + step, 0), rows.count - 1)
        } else {
            index = step > 0 ? 0 : rows.count - 1
        }
        let id = rows[index].id
        selection.insert(id)
        if anchor == nil { anchor = id }
        cursor = id
    }

    /// What plain E acts on: the chats selected while selecting; else, with no chat open, the chat the pointer or
    /// keyboard is on (`pointedAt`); else nothing (with a chat open, E is a letter, not a key).
    public func plainKeyTargets(pointedAt pointed: String?) -> [String] {
        if isSelecting { return targets }
        guard appModel.openRoomIDs.isEmpty, let pointed else { return [] }
        return [pointed]
    }

    /// ⌃1–⌃9: opens the nth chat of the list. Past the last one, nothing happens.
    public func selectChat(number n: Int) {
        guard n >= 1, n <= rows.count else { return }
        select(rows[n - 1].id)
    }

    /// A row came into view. Within the last `loadMoreMargin` rows, the next page is read.
    public func rowAppeared(at index: Int) {
        guard hasMore, index >= rows.count - Self.loadMoreMargin else { return }
        Task { await loadMore() }
    }

    /// How close to the end of the list a row that appears reads the next page.
    public static let loadMoreMargin = 20

    /// ⌘-click: a chat in or out of the selection. It starts selecting.
    public func toggleSelected(_ roomID: String) {
        beginSelecting()
        if selection.remove(roomID) == nil {
            selection.insert(roomID)
            anchor = roomID
        }
        cursor = roomID
    }

    /// ⇧-click: every chat from the last one selected to this one, in the list's order.
    public func extendSelection(to roomID: String) {
        beginSelecting()
        guard let from = anchor.flatMap({ id in rows.firstIndex { $0.id == id || $0.roomID == id } }),
              let to = rows.firstIndex(where: { $0.id == roomID || $0.roomID == roomID }) else {
            selection.insert(roomID)
            anchor = roomID
            return
        }
        for row in rows[min(from, to) ... max(from, to)] { selection.insert(row.id) }
        cursor = roomID
    }

    /// ⌘A: every chat shown.
    public func selectAll() {
        beginSelecting()
        selection = Set(rows.map(\.id))
    }

    public func endSelecting() {
        isSelecting = false
        selection = []
        anchor = nil
        cursor = nil
    }

    /// Escape: ends selecting first, then cancels an inline New Chat. False when there was nothing to end, so the
    /// key can do something else.
    public func escape() -> Bool {
        if isSelecting {
            endSelecting()
            return true
        }
        if startNewChatDraft != nil {
            cancelStartNewChat()
            return true
        }
        return false
    }

    // MARK: - Reading and muting

    /// Toggle read (⌘⇧U) has something to act on.
    public var canToggleRead: Bool { !targets.isEmpty }

    /// Toggle read would mark the targets read (one of them is unread or marked unread), not unread.
    public var toggleReadMarksRead: Bool {
        let shown = rowsByID
        return targets.contains { shown[$0]?.isUnread ?? false }
    }

    public var selectedRowIsMuted: Bool { selectedRow?.muted ?? false }

    /// An unread or marked-unread chat is marked read; a read one is marked unread. The mark stays on this Mac:
    /// no network is told. Then `afterToggleRead` says which chat opens.
    ///
    /// Every action that takes `ids` acts on those chats (a context menu's), and with none on `targets`.
    public func toggleRead(ids: [String]? = nil) async {
        let chosen = ids ?? targets
        let shown = rowsByID
        await setRead(chosen.contains { shown[$0]?.isUnread ?? false }, ids: chosen)
    }

    /// Mark as Read (`read`) or Mark as Unread, whatever the chats are now. Marking read reaches the networks, as
    /// opening the chat does, and reads its threads too (`room.markRead` with threads); an unread mark stays on
    /// this Mac. Then `afterToggleRead` says which chat opens.
    public func setRead(_ read: Bool, ids: [String]? = nil) async {
        let rawIDs = beginAction(ids)
        let expandedIDs = expandRoomIDs(rawIDs)
        guard !expandedIDs.isEmpty, let client = appModel.client else { return }
        let shown = rowsByID
        let mergedMemberSet = mergedMemberRoomSet(for: rawIDs)
        let after = planAfterToggleRead()
        if read {
            // room.markRead also clears an unread mark and a reminder that fired. A failure is shown by the read
            // below, which has the chat as the engine has it. A chat that isn't loaded is marked too.
            for id in expandedIDs where mergedMemberSet.contains(id) || (shown[id]?.isUnread ?? true) {
                let _: Empty? = try? await client.call("room.markRead", MarkReadParams(roomID: id, threads: true))
            }
        } else {
            _ = try? await changeEach("room.setMarkedUnread", expandedIDs) { RoomsFlagParams(roomIDs: $0, on: true) }
        }
        finishBulk()
        if rawIDs.contains(where: { appModel.isOpen(roomID: $0) })
            || expandedIDs.contains(where: { appModel.isOpen(roomID: $0) }) {
            after()
        }
        requestRead(waiting: false)
    }

    /// What "After marking the open chat read or unread" (`afterToggleRead`) does, worked out from the list as it is
    /// now; call what it returns once the mark is made. The one rule for Mark as Read and Unread here and for Mark as
    /// Unread from a message (`ConversationModel.markUnread`), which the app points at this.
    public func planAfterToggleRead() -> @MainActor () -> Void {
        let next = neighbor(for: preferences.afterToggleRead, leaving: [], fallBack: false)
        return { [weak self] in self?.apply(next) }
    }

    /// Mutes the chats, or unmutes them when every one is muted already. A network that takes mutes hears it.
    public func toggleMute(ids: [String]? = nil) async {
        let rawIDs = beginAction(ids)
        let expandedIDs = expandRoomIDs(rawIDs)
        guard !expandedIDs.isEmpty, let client = appModel.client else { return }
        let shown = rowsByID
        let mergedMemberSet = mergedMemberRoomSet(for: rawIDs)
        let mute = !rawIDs.allSatisfy { shown[$0]?.muted ?? false }
        for id in expandedIDs where mergedMemberSet.contains(id) || shown[id]?.muted != mute {
            // Ignored on failure: the read below shows the truth.
            let _: Empty? = try? await client.call("room.setMuted", SetMutedParams(roomID: id, muted: mute))
        }
        finishBulk()
        requestRead(waiting: false)
    }

    // MARK: - Archive, pin, low priority, hide, labels

    /// Archives the targets, or brings them back. A pinned chat is never archived: when every one is, the toast
    /// says to unpin. Archiving says how many with Undo, and then `afterArchive` says which chat opens.
    public func archive(_ on: Bool, ids: [String]? = nil) async {
        let rawIDs = beginAction(ids)
        let expandedIDs = expandRoomIDs(rawIDs)
        guard !expandedIDs.isEmpty else { return }
        let beforeRows = await rowsBeforeAction(expandedIDs, mergedMemberSet: mergedMemberRoomSet(for: rawIDs))
        let leavingSet = Set(rawIDs).union(expandedIDs)
        let next = neighbor(for: preferences.afterArchive, leaving: leavingSet, fallBack: true)
        // Incognito's promise wins: in it, the chat archives unread.
        let markRead: Bool? = on && preferences.markReadOnArchive && !isIncognito() ? true : nil
        do {
            let rawChanged = try await changeEach("room.setArchived", expandedIDs) {
                ArchiveParams(roomIDs: $0, archived: on, markRead: markRead)
            }
            let changed = rawChanged.filter { id in
                beforeRows[id].map { $0.archived != on && (!on || !$0.pinned) } ?? true
            }
            finishBulk()
            if on {
                if changed.contains(where: { appModel.isOpen(roomID: $0) })
                    || (!changed.isEmpty && leavingSet.contains(where: { appModel.isOpen(roomID: $0) })) {
                    apply(next)
                }
                showArchived(changed)
            }
        } catch {
            fail(error)
        }
        requestRead(waiting: false)
    }

    // MARK: - What a chat's network can do (the right-click menu), and Delete

    /// How long what a chat can do is trusted before it is asked again: a login that drops or reconnects changes it.
    public static let featuresFreshFor: TimeInterval = 120

    /// What `roomID`'s network says its chat can do (room.features), when it was asked lately; nil when it hasn't
    /// been, or the answer is old. The menu reads this, so Delete Chat… is only ever offered where it can work.
    public func cachedFeatures(for roomID: String, now: Date = Date()) -> ChatFeatures? {
        guard let kept = chatFeaturesCache[roomID], now.timeIntervalSince(kept.at) < Self.featuresFreshFor else { return nil }
        return kept.features
    }

    /// Asks the engine what `roomID` can do, unless that is known already or being asked. A chat that stands for
    /// several (a merged chat) has no features of its own. Never throws: with no answer, the menu leaves out what
    /// depends on it.
    public func loadFeatures(for roomID: String) async {
        guard !isLocked, !roomID.hasPrefix("merge:"), cachedFeatures(for: roomID) == nil,
              !featuresInFlight.contains(roomID), let client = appModel.client else { return }
        featuresInFlight.insert(roomID)
        defer { featuresInFlight.remove(roomID) }
        let read: ChatFeatures? = try? await client.call("room.features", RoomParams(roomID: roomID))
        guard client === appModel.client, let read else { return }
        chatFeaturesCache[roomID] = (read, Date())
    }

    /// Starts `loadFeatures` for the chat a pointer is on, so the menu has the answer by the time it is opened.
    public func prefetchFeatures(for row: InboxRow) {
        guard row.mergeID.isEmpty, cachedFeatures(for: row.roomID) == nil, !featuresInFlight.contains(row.roomID) else { return }
        let roomID = row.roomID
        Task { [weak self] in await self?.loadFeatures(for: roomID) }
    }

    /// What Delete Chat… finds out when it is chosen.
    public enum DeleteResolution: Equatable, Sendable {
        /// The network can delete it: ask first, with these features.
        case ask(ChatFeatures)
        /// The network says it can't.
        case unsupported
        /// The engine could not say.
        case unknown
    }

    /// Whether `roomID` can be deleted, asked of the engine if it isn't known yet. Delete Chat… is shown while the
    /// answer is not in, so this is what decides when it is chosen.
    public func resolveDelete(roomID: String) async -> DeleteResolution {
        await loadFeatures(for: roomID)
        guard let features = cachedFeatures(for: roomID) else { return .unknown }
        return features.canDelete ? .ask(features) : .unsupported
    }

    /// Waits up to `limit` seconds for what `roomID`'s network can do, asking the engine if it hasn't been asked, so a
    /// menu opened on a chat the pointer never rested on still knows. The ask goes on past `limit`, so the next menu has
    /// it. nil when it isn't known in time: the menu then offers Delete Chat… and finds out when it is chosen.
    public func featuresWaiting(for roomID: String, upTo limit: TimeInterval = 0.15) async -> ChatFeatures? {
        if let known = cachedFeatures(for: roomID) { return known }
        guard !roomID.hasPrefix("merge:") else { return nil }
        Task { [weak self] in await self?.loadFeatures(for: roomID) }
        let deadline = Date().addingTimeInterval(limit)
        while Date() < deadline, cachedFeatures(for: roomID) == nil {
            try? await Task.sleep(nanoseconds: 10_000_000)
        }
        return cachedFeatures(for: roomID)
    }

    /// Deletes a chat (room.delete): it is hidden on this Mac and deleted for the person on the network; the others in
    /// the chat keep their copy, and where deleting a group also leaves it (WhatsApp) the person leaves too. The chat
    /// that was open moves to a neighbour as it does when it is archived. A refusal is said in the toast, and the chat
    /// stays. True once it is gone.
    @discardableResult
    public func deleteChat(roomID: String) async -> Bool {
        guard !beginAction([roomID]).isEmpty, !roomID.hasPrefix("merge:"), let client = appModel.client else { return false }
        let next = neighbor(for: preferences.afterArchive, leaving: [roomID], fallBack: true)
        let wasOpen = appModel.isOpen(roomID: roomID)
        do {
            let _: Empty = try await client.call("room.delete", RoomParams(roomID: roomID))
        } catch {
            showToast(EngineErrorText.text(for: error, network: rowsByID[roomID]?.network,
                                           fallback: String(localized: "Couldn’t delete the chat.")))
            requestRead(waiting: false)
            return false
        }
        chatFeaturesCache[roomID] = nil
        if wasOpen { apply(next) }
        showToast(String(localized: "Chat deleted"))
        requestRead(waiting: false)
        return true
    }

    /// Pins the targets, or unpins them when every one is pinned already. A network that takes pins hears it.
    public func togglePin(ids: [String]? = nil) async {
        let rawIDs = beginAction(ids)
        let expandedIDs = expandRoomIDs(rawIDs)
        guard !expandedIDs.isEmpty, let client = appModel.client else { return }
        let shown = rowsByID
        let pin = !rawIDs.allSatisfy { shown[$0]?.pinned ?? false }
        for id in expandedIDs {
            // Ignored on failure, as toggleMute: the read below shows the truth.
            let _: Empty? = try? await client.call("room.setPinned", SetPinnedParams(roomID: id, pinned: pin))
        }
        finishBulk()
        requestRead(waiting: false)
    }

    /// Reorders pinned chats to `orderedRowIDs` (expanding merged rows so each row's member rooms stay together in
    /// row order). Reorders pinned rows locally at once so the strip doesn't snap back while the RPC runs.
    public func reorderPinned(_ orderedRowIDs: [String]) async {
        guard !isLocked else { return }
        let expandedIDs = expandRoomIDs(orderedRowIDs)
        guard !expandedIDs.isEmpty, let client = appModel.client else { return }
        let pinnedByID = Dictionary(
            rows.filter(\.pinned).map { ($0.id, $0) },
            uniquingKeysWith: { first, _ in first }
        )
        var seenRowIDs = Set<String>()
        let validOrderedIDs = orderedRowIDs.filter { pinnedByID[$0] != nil && seenRowIDs.insert($0).inserted }
        if validOrderedIDs.count > 1 {
            let namedSet = Set(validOrderedIDs)
            var reordered = rows
            let slotIndices = reordered.indices.filter { reordered[$0].pinned && namedSet.contains(reordered[$0].id) }
            if slotIndices.count == validOrderedIDs.count {
                for (slotIndex, rowID) in zip(slotIndices, validOrderedIDs) {
                    if let row = pinnedByID[rowID] {
                        reordered[slotIndex] = row
                    }
                }
                if reordered != rows {
                    rows = reordered
                }
            }
        }
        // Ignored on failure, as togglePin: the read below restores the engine's truth.
        let _: Empty? = try? await client.call("room.reorderPins", ReorderPinsParams(roomIDs: expandedIDs))
        requestRead(waiting: false)
    }

    /// Moves the targets to Low priority (part of a plan), or back (always).
    public func setLowPriority(_ on: Bool, ids: [String]? = nil) async {
        if on, !entitlement.isEntitled(.lowPriority) {
            denied()
            return
        }
        await setFlag("room.setLowPriority", on, ids: ids, toast: String(localized: "Moved to Low Priority"))
    }

    /// Sets the per-chat Vitruvian Speaker announcement preference (`""`, `"always"`, `"never"`).
    public func setReadAloud(_ value: ChatReadAloud, ids: [String]? = nil) async {
        let expandedIDs = expandRoomIDs(beginAction(ids))
        guard !expandedIDs.isEmpty else { return }
        do {
            _ = try await changeEach("room.setReadAloud", expandedIDs) {
                SetReadAloudParams(roomIDs: $0, readAloud: value)
            }
            finishBulk()
        } catch {
            fail(error)
        }
        requestRead(waiting: false)
    }

    /// Hides the targets on this Mac, or shows them again.
    public func setHidden(_ on: Bool, ids: [String]? = nil) async {
        await setFlag("room.setHidden", on, ids: ids, toast: String(localized: "Hidden"))
    }

    /// Puts a label on the targets, or takes it off.
    public func setLabel(_ id: Int64, on: Bool, ids: [String]? = nil) async {
        let expandedIDs = expandRoomIDs(beginAction(ids))
        guard !expandedIDs.isEmpty else { return }
        do {
            _ = try await changeEach("room.setLabel", expandedIDs) { SetLabelParams(roomIDs: $0, labelID: id, on: on) }
            finishBulk()
        } catch {
            fail(error)
        }
        requestRead(waiting: false)
    }

    /// Low priority and hidden: a toast with Undo when turned on, which turns it off for exactly the chats changed.
    private func setFlag(_ method: String, _ on: Bool, ids: [String]?, toast message: String) async {
        let expandedIDs = expandRoomIDs(beginAction(ids))
        guard !expandedIDs.isEmpty else { return }
        do {
            let changed = try await changeEach(method, expandedIDs) { RoomsFlagParams(roomIDs: $0, on: on) }
            finishBulk()
            if on, !changed.isEmpty {
                showToast(message) { [weak self] in
                    _ = try? await self?.changeEach(method, changed) { RoomsFlagParams(roomIDs: $0, on: false) }
                }
            }
        } catch {
            fail(error)
        }
        requestRead(waiting: false)
    }

    // MARK: - Reminders and requests

    /// Sets a reminder on the targets (part of a plan). With "Archive after setting a reminder" on, they are
    /// archived until it brings them back. Undo puts back the reminders they had and unarchives what it archived.
    public func remind(at due: Date, condition: RemindCondition, ids: [String]? = nil) async {
        guard entitlement.isEntitled(.reminders) else {
            denied()
            return
        }
        let rawIDs = beginAction(ids)
        let expandedIDs = expandRoomIDs(rawIDs)
        guard !expandedIDs.isEmpty, let client = appModel.client else { return }
        let beforeRows = await rowsBeforeAction(expandedIDs, mergedMemberSet: mergedMemberRoomSet(for: rawIDs))
        let archive = preferences.archiveAfterReminder
        let leavingSet = Set(rawIDs).union(expandedIDs)
        let next = neighbor(for: preferences.afterArchive, leaving: leavingSet, fallBack: true)
        let dueAt = Self.millis(due)
        do {
            for chunk in expandedIDs.chunked(Self.batchSize) {
                let _: Empty = try await client.call("reminder.set", ReminderParams(
                    roomIDs: chunk, dueAt: dueAt, condition: condition.wire, archive: archive ? true : nil))
            }
        } catch {
            fail(error)
            requestRead(waiting: false)
            return
        }
        finishBulk()
        preferences.lastUsedReminder = due
        // What to put back: the reminders the chats had, and which of them this archived (not ones archived
        // already, and never a pinned one, which the engine leaves where it is).
        let before = expandedIDs.map { (id: $0, reminder: beforeRows[$0]?.reminder) }
        let archived = archive ? expandedIDs.filter { beforeRows[$0].map { !$0.archived && !$0.pinned } ?? false } : []
        if archived.contains(where: { appModel.isOpen(roomID: $0) })
            || (archive && leavingSet.contains(where: { appModel.isOpen(roomID: $0) })) {
            apply(next)
        }
        let time = due.formatted(date: .abbreviated, time: .shortened)
        showToast(String(localized: "Reminder set for \(time)")) { [weak self] in
            await self?.restoreReminders(before, unarchiving: archived)
        }
        requestRead(waiting: false)
    }

    /// Undo of a reminder: a chat that had one still to come gets it back, the others lose theirs.
    private func restoreReminders(_ before: [(id: String, reminder: Reminder?)], unarchiving archived: [String]) async {
        guard let client = appModel.client else { return }
        let now = Self.millis(Date())
        var restore: [Reminder: [String]] = [:]
        var clear: [String] = []
        for item in before {
            if let reminder = item.reminder, !reminder.fired, reminder.dueAt > now {
                restore[reminder, default: []].append(item.id)
            } else {
                clear.append(item.id)
            }
        }
        for chunk in clear.chunked(Self.batchSize) {
            let _: Empty? = try? await client.call("reminder.clear", RoomsParams(roomIDs: chunk))
        }
        for (reminder, ids) in restore {
            for chunk in ids.chunked(Self.batchSize) {
                let _: Empty? = try? await client.call("reminder.set", ReminderParams(
                    roomIDs: chunk, dueAt: reminder.dueAt, condition: reminder.condition))
            }
        }
        _ = try? await changeEach("room.setArchived", archived) { ArchiveParams(roomIDs: $0, archived: false) }
    }

    /// Ends the targets' reminders, set or fired.
    public func dismissReminder(ids: [String]? = nil) async {
        let expandedIDs = expandRoomIDs(beginAction(ids))
        guard !expandedIDs.isEmpty, let client = appModel.client else { return }
        for chunk in expandedIDs.chunked(Self.batchSize) {
            let _: Empty? = try? await client.call("reminder.clear", RoomsParams(roomIDs: chunk))
        }
        finishBulk()
        requestRead(waiting: false)
    }

    // MARK: - Dismiss all reminders

    /// The chats that have a reminder, set or fired: the engine's Reminders space, whatever the view shows now (no
    /// filters, no sort), so the confirmation's count, the toast's and Undo's are the chats `reminder.clearAll` clears,
    /// archived ones too. Snoozed chats are in it (the Reminders view lists them: `dropSnoozed`). Nil when the engine
    /// can't be asked.
    public func chatsWithReminders() async -> [InboxRow]? {
        guard let client = appModel.client else { return nil }
        let view = InboxQuery(space: "reminders")
        var found: [InboxRow] = []
        var seen = Set<String>()
        var cursor: String?
        repeat {
            let result: InboxResult
            do {
                result = try await client.call("inbox.list", view.params(cursor: cursor, limit: Self.refreshPageSize))
            } catch {
                return nil
            }
            guard client === appModel.client else { return nil }
            for row in result.rooms where seen.insert(row.roomID).inserted { found.append(row) }
            cursor = result.rooms.isEmpty ? nil : result.nextCursor
        } while cursor != nil
        return found
    }

    /// Ends every reminder (reminder.clearAll), with Undo, and says how many. The reminders are read again just before
    /// they are cleared (`known`, from the confirmation, is used only if that read fails). Undo sets the ones that had not
    /// gone off again, exactly as they were; one that had already fired stays dismissed (it can't be set in the past, and
    /// setting it ahead would make it go off again). Returns how many were ended.
    @discardableResult
    public func dismissAllReminders(known: [InboxRow]? = nil) async -> Int {
        guard !isLocked else { return 0 }
        guard entitlement.isEntitled(.reminders) else {
            denied()
            return 0
        }
        dismissToast()
        guard let client = appModel.client else { return 0 }
        let before: [InboxRow]
        if let fresh = await chatsWithReminders() { before = fresh } else { before = known ?? [] }
        do {
            let _: Empty = try await client.call("reminder.clearAll", Empty())
        } catch {
            fail(error)
            requestRead(waiting: false)
            return 0
        }
        finishBulk()
        if !before.isEmpty {
            let message = ReminderDismissal.dismissedMessage(total: before.count, fired: ReminderDismissal.firedCount(before))
            let now = Self.millis(Date())
            let pending = before.compactMap { row in
                row.reminder.flatMap { !$0.fired && $0.dueAt > now ? (id: row.roomID, reminder: $0) : nil }
            }
            if pending.isEmpty {
                showToast(message)
            } else {
                showToast(message) { [weak self] in
                    await self?.restoreAllReminders(pending)
                }
            }
        }
        requestRead(waiting: false)
        return before.count
    }

    /// Undo of Dismiss All: every reminder that had not gone off is set again, with the time and condition it had. Says
    /// how many came back.
    private func restoreAllReminders(_ items: [(id: String, reminder: Reminder)]) async {
        guard let client = appModel.client else { return }
        let now = Self.millis(Date())
        var groups: [Reminder: [String]] = [:]
        for item in items where item.reminder.dueAt > now {
            groups[Reminder(dueAt: item.reminder.dueAt, condition: item.reminder.condition), default: []].append(item.id)
        }
        var restored = 0
        for (reminder, ids) in groups {
            for chunk in ids.chunked(Self.batchSize) {
                let done: Empty? = try? await client.call("reminder.set", ReminderParams(
                    roomIDs: chunk, dueAt: reminder.dueAt, condition: reminder.condition))
                if done != nil { restored += chunk.count }
            }
        }
        showToast(ReminderDismissal.restoredMessage(count: restored))
    }

    // MARK: - Snooze

    /// How often, at most, the snoozes are looked at: a Mac that slept through a snooze's time wakes it within this.
    static let snoozeLookInterval: TimeInterval = 30

    /// Snoozes the targets until `due`: they leave the inbox and make no sound until then; at that time they come back
    /// at the top, unread, with a notification. Nothing is asked of a network. Undo takes the snooze off. Needs the
    /// plan that includes reminders, as Remind Me does.
    public func snooze(until due: Date, ids: [String]? = nil) async {
        guard entitlement.isEntitled(.reminders) else {
            denied()
            return
        }
        let rawIDs = beginAction(ids)
        let expandedIDs = expandRoomIDs(rawIDs)
        guard !expandedIDs.isEmpty else { return }
        var byRoom = await rowsBeforeAction(expandedIDs, mergedMemberSet: mergedMemberRoomSet(for: rawIDs))
        let missing = expandedIDs.filter { byRoom[$0] == nil }
        if !missing.isEmpty, let client = appModel.client {
            for chunk in missing.chunked(Self.batchSize) {
                if let result: InboxResult = try? await client.call("inbox.list", InboxListParams(roomIDs: chunk)) {
                    for row in result.rooms { byRoom[row.roomID] = row }
                }
            }
        }
        let chats = expandedIDs.compactMap { byRoom[$0] }
        guard !chats.isEmpty else { return }
        let now = snoozeNow()
        let until = max(due, now.addingTimeInterval(60))
        let leavingSet = Set(rawIDs).union(expandedIDs)
        let next = neighbor(for: preferences.afterArchive, leaving: leavingSet, fallBack: true)
        let openWasLeaving = leavingSet.contains(where: { isOpen($0) })
        preferences.snooze.snooze(chats, until: until, now: now)
        finishBulk()
        if query.space != SnoozeStore.spaceID {
            rows = rows.filter { !($0.mergeID.isEmpty && preferences.snooze.isSnoozed($0.roomID)) }
        }
        if openWasLeaving { apply(next) }
        let time = TimePhrase.describe(until, now: now)
        let roomIDs = chats.map(\.roomID)
        showToast(String(localized: "Snoozed until \(time)")) { [weak self] in
            self?.preferences.snooze.unsnooze(roomIDs)
            self?.requestRead(waiting: false)
        }
        ensureSnoozeTicker()
        requestRead(waiting: false)
    }

    /// Takes the snooze off the targets (the Snoozed view's Unsnooze): they are in the inbox again, as they were.
    public func unsnooze(ids: [String]? = nil) async {
        let expandedIDs = expandRoomIDs(beginAction(ids))
        let ended = preferences.snooze.unsnooze(expandedIDs)
        finishBulk()
        guard !ended.isEmpty else { return }
        let count = visibleChatCount(for: ended.map(\.roomID))
        showToast(count == 1 ? String(localized: "Unsnoozed 1 chat") : String(localized: "Unsnoozed \(count) chats"))
        requestRead(waiting: false)
    }

    /// The targets are snoozed (all of them): the menu offers Unsnooze in place of Snooze.
    public func targetsAreSnoozed(_ ids: [String]? = nil) -> Bool {
        let expanded = expandRoomIDs(ids ?? targets)
        return !expanded.isEmpty && expanded.allSatisfy(preferences.snooze.isSnoozed)
    }

    /// Whether the Snoozed view is the place shown.
    public var isShowingSnoozed: Bool { query.space == SnoozeStore.spaceID }

    /// What a row says under its name: "Snoozed until …", or "Back from snooze" for a chat a snooze just returned.
    public func snoozeHint(for row: InboxRow) -> String? {
        preferences.snooze.hint(for: row.roomID)
            ?? mergedChats[row.mergeID]?.roomIDs.lazy.compactMap { self.preferences.snooze.hint(for: $0) }.first
    }

    /// Ends the snoozes that are due: each chat is marked unread (a mark that stays on this Mac), comes back to the top
    /// of the inbox, and tells the person. Does nothing with no engine up, so a snooze that came due while Vitruvian
    /// Courier was closed is told once it is.
    public func wakeDueSnoozes() async {
        guard appModel.client != nil else { return }
        let due = preferences.snooze.expire(now: snoozeNow())
        guard !due.isEmpty else { return }
        _ = try? await changeEach("room.setMarkedUnread", due.map(\.roomID)) { RoomsFlagParams(roomIDs: $0, on: true) }
        for entry in due { onSnoozeEnded(entry.row) }
        requestRead(waiting: false)
    }

    /// Looks at the snoozes in the background while there are any, from the main window's model only (one of them
    /// wakes a chat and tells the person once).
    private func ensureSnoozeTicker() {
        guard followsAppSelection, snoozeTicker == nil, !preferences.snooze.isEmpty else { return }
        let sleeper = snoozeSleep
        snoozeTicker = Task { [weak self] in
            while !Task.isCancelled {
                guard let wait = await self?.tickSnoozes() ?? nil else { return }
                await sleeper(wait)
            }
        }
    }

    /// One look: wakes what is due, and answers how long until the next look, or nil when nothing is snoozed.
    private func tickSnoozes() async -> TimeInterval? {
        await wakeDueSnoozes()
        guard let next = preferences.snooze.nextDue else {
            snoozeTicker = nil
            return nil
        }
        return min(max(next.timeIntervalSince(snoozeNow()), 1), Self.snoozeLookInterval)
    }

    /// The snoozed chats are out of every list but the Snoozed one; what the engine listed of them keeps their picture
    /// in the store fresh. Chats back from snooze that haven't been looked at come first in the inbox.
    private func applySnooze(to listed: [InboxRow], query: InboxQuery, client: EngineClient) async -> [InboxRow] {
        let store = preferences.snooze
        for row in listed where store.isSnoozed(row.roomID) { store.refresh(row) }
        // A snoozed chat further down than the pages read is asked for by id, so the picture the Dock badge and the
        // Snoozed view rely on is the engine's now, not what it was when the chat was snoozed.
        if query.space == "inbox", query.filters.isEmpty {
            let listedIDs = Set(listed.map(\.roomID))
            let unseen = store.ordered.map(\.roomID).filter { !listedIDs.contains($0) }
            for chunk in unseen.chunked(Self.batchSize) {
                guard let result: InboxResult = try? await client.call("inbox.list", InboxListParams(roomIDs: chunk))
                else { continue }
                for row in result.rooms { store.refresh(row) }
            }
        }
        var visible = dropSnoozed(from: listed, inSpace: query.space)
        guard query.space == "inbox", !store.returned.isEmpty else { return visible }
        // A chat that came back may be further down than the pages read: it is looked up by id.
        let have = Set(visible.map(\.roomID))
        let missing = store.returned.keys.filter { !have.contains($0) }.sorted()
        if !missing.isEmpty, query.filters.isEmpty {
            for chunk in missing.chunked(Self.batchSize) {
                guard let result: InboxResult = try? await client.call("inbox.list", InboxListParams(roomIDs: chunk))
                else { continue }
                for row in result.rooms where !row.archived && !row.hidden && !row.lowPriority && !row.request {
                    visible.append(row)
                }
            }
        }
        let pinnedCount = visible.prefix { $0.pinned }.count
        let back = visible[pinnedCount...].filter { store.returned[$0.roomID] != nil }
            .sorted { (store.returned[$0.roomID] ?? .distantPast) > (store.returned[$1.roomID] ?? .distantPast) }
        guard !back.isEmpty else { return visible }
        let backIDs = Set(back.map(\.roomID))
        let rest = visible[pinnedCount...].filter { !backIDs.contains($0.roomID) }
        return Array(visible[..<pinnedCount]) + back + rest
    }

    /// A snoozed chat is out of every list but the Snoozed one, except the Reminders: that view is the list Dismiss All
    /// Reminders clears, snoozed chats' reminders included, so it shows (and counts) them, marked "Snoozed until …".
    private func dropSnoozed(from listed: [InboxRow], inSpace space: String) -> [InboxRow] {
        let store = preferences.snooze
        guard !store.isEmpty, space != "reminders" else { return listed }
        return listed.filter { !store.isSnoozed($0.roomID) }
    }

    /// The Snoozed view: the snoozed chats, those that come back first, as the engine has them now where it answers
    /// and as they were when snoozed where it doesn't.
    private func readSnoozed(with client: EngineClient, generation: Int) async -> Bool {
        let store = preferences.snooze
        let ids = store.ordered.map(\.roomID)
        for chunk in ids.chunked(Self.batchSize) {
            if let result: InboxResult = try? await client.call("inbox.list", InboxListParams(roomIDs: chunk)) {
                for row in result.rooms { store.refresh(row) }
            }
        }
        guard client === appModel.client, generation == queryGeneration else { return true }
        let listed = Self.collapseMergedRows(store.ordered.map(\.row), mergedChats: mergedChats)
        if rows != listed { rows = listed }
        nextCursor = nil
        if hasMore { hasMore = false }
        firstPageOnly = false
        listVersion += 1
        if !isLoaded { isLoaded = true }
        return true
    }

    /// The chat was opened: it is no longer "back from snooze". For a merged chat, every member.
    private func markSeenAfterSnooze(_ roomID: String) {
        let store = preferences.snooze
        guard !store.returned.isEmpty else { return }
        store.markSeen(roomID)
        for member in mergedChats[roomID]?.roomIDs ?? [] { store.markSeen(member) }
    }

    /// Accepts the targets' message requests: they move to the inbox, and a network that takes accepts hears it.
    public func acceptRequest(ids: [String]? = nil) async {
        let ids = beginAction(ids)
        guard !ids.isEmpty, let client = appModel.client else { return }
        var failure: Error?
        for id in ids {
            do {
                let _: Empty = try await client.call("room.acceptRequest", RoomParams(roomID: id))
            } catch {
                failure = failure ?? error
            }
        }
        finishBulk()
        if let failure { fail(failure) }
        requestRead(waiting: false)
    }

    /// Declining a request hides the chat, on this Mac: the network is not told, and the chat is in Hidden.
    public func declineRequest(ids: [String]? = nil) async {
        await setHidden(true, ids: ids)
    }

    // MARK: - All at once

    /// The space shown can be swept: only the inbox, an account's or a label's can.
    public var canArchiveAll: Bool { Self.canSweep(query.space) }

    /// Only the inbox, an account's space or a label's can be swept.
    public static func canSweep(_ space: String) -> Bool {
        space == "inbox" || space.hasPrefix("account:") || space.hasPrefix("label:")
    }

    /// How many chats `archiveAll` would archive now, from the engine's dry run of the same sweep; nil when it
    /// couldn't say (no engine, a refusal): "couldn't check", never 0. `space` nil is the space shown.
    public func archiveAllCount(readOnly: Bool, olderThanDays days: Int = 0, space: String? = nil) async -> Int? {
        let space = space ?? query.space
        guard let client = appModel.client, Self.canSweep(space) else { return nil }
        let result: RoomsChanged? = try? await client.call("inbox.archiveMatching", ArchiveMatchingParams(
            space: space == "inbox" ? nil : space, readOnly: readOnly, olderThanMS: Int64(days) * 86_400_000,
            dryRun: true))
        return result?.roomIDs.count
    }

    /// "Archive all read": every chat the space lists with nothing unread, but pinned ones. Undo unarchives exactly
    /// those, and leaves alone the chats that were archived before. Returns how many it archived.
    public func archiveAllRead() async -> Int {
        await archiveAll(readOnly: true)
    }

    /// "Archive all" of the space shown: every chat it lists but pinned ones, or only the read ones, or only those
    /// whose newest message is older than `days` (0, or one of 3, 7, 14, 28, 90 or 365: the ages the engine
    /// offers). Undo unarchives exactly the chats this archived. Returns how many it archived.
    /// `space` nil is the space shown; an auto-archive section names its own.
    public func archiveAll(readOnly: Bool, olderThanDays days: Int = 0, space: String? = nil) async -> Int {
        guard !isLocked else { return 0 }
        dismissToast()
        let space = space ?? query.space
        guard let client = appModel.client, Self.canSweep(space) else { return 0 }
        let result: RoomsChanged
        do {
            result = try await client.call("inbox.archiveMatching", ArchiveMatchingParams(
                space: space == "inbox" ? nil : space, readOnly: readOnly, olderThanMS: Int64(days) * 86_400_000,
                dryRun: false))
        } catch {
            fail(error)
            return 0
        }
        showArchived(result.roomIDs)
        requestRead(waiting: false)
        return result.roomIDs.count
    }

    /// "Mark all chats as read": every unread chat the space shown lists. Each network is told, as when one chat is
    /// read. There is no Undo: a network has heard it. Returns how many it marked.
    @discardableResult
    public func markAllRead() async -> Int {
        guard !isLocked else { return 0 }
        dismissToast()
        guard let client = appModel.client else { return 0 }
        let space = query.space
        let result: RoomsChanged
        do {
            result = try await client.call("inbox.markAllRead", SpaceParams(space: space == "inbox" ? nil : space))
        } catch {
            fail(error)
            return 0
        }
        requestRead(waiting: false)
        return result.roomIDs.count
    }

    // MARK: - Toasts and undo

    /// ⌘Z while a toast with Undo shows: reverses what it did, for exactly the chats it changed.
    public func undo() async {
        guard !isLocked else { return }
        guard toast?.canUndo == true, let action = undoAction else { return }
        dismissToast()
        await action()
        requestRead(waiting: false)
    }

    /// Counts `roomIDs` in rows the person saw: outside account spaces, member rooms of the same merged chat count as 1.
    private func visibleChatCount(for roomIDs: [String]) -> Int {
        guard !query.space.hasPrefix("account:") else { return roomIDs.count }
        var roomToMerge: [String: String] = [:]
        for (mergeID, merge) in mergedChats {
            for roomID in merge.roomIDs {
                roomToMerge[roomID] = mergeID
            }
        }
        for row in rows where !row.mergeID.isEmpty {
            roomToMerge[row.roomID] = row.mergeID
        }
        var seen = Set<String>()
        for id in roomIDs {
            seen.insert(roomToMerge[id] ?? id)
        }
        return seen.count
    }

    /// Pre-action rows keyed by `roomID` for `roomIDs`, fetching any member rooms of a merged chat that are not
    /// currently in `rows` so their pre-action `archived`, `pinned`, and `reminder` states are known accurately.
    private func rowsBeforeAction(_ roomIDs: [String], mergedMemberSet: Set<String>) async -> [String: InboxRow] {
        var map = Dictionary(rows.map { ($0.roomID, $0) }, uniquingKeysWith: { first, _ in first })
        if let lookedUp = selectedRow {
            if map[lookedUp.roomID] == nil { map[lookedUp.roomID] = lookedUp }
        }
        let missing = roomIDs.filter { map[$0] == nil && mergedMemberSet.contains($0) }
        if !missing.isEmpty, let client = appModel.client {
            for chunk in missing.chunked(Self.batchSize) {
                if let result: InboxResult = try? await client.call("inbox.list", InboxListParams(roomIDs: chunk)) {
                    for row in result.rooms {
                        map[row.roomID] = row
                    }
                }
            }
        }
        return map
    }

    private func showArchived(_ changed: [String]) {
        guard !changed.isEmpty else { return }
        let count = visibleChatCount(for: changed)
        let message = count == 1
            ? String(localized: "Archived 1 chat") : String(localized: "Archived \(count) chats")
        showToast(message) { [weak self] in
            _ = try? await self?.changeEach("room.setArchived", changed) { ArchiveParams(roomIDs: $0, archived: false) }
        }
    }

    private func showToast(_ message: String, undo: (@MainActor () async -> Void)? = nil) {
        toastTimer?.cancel()
        let shown = Toast(message: message, canUndo: undo != nil)
        toast = shown
        undoAction = undo
        toastTimer = Task { [weak self, toastSleep, toastDuration] in
            await toastSleep(toastDuration)
            guard let self, self.toast?.id == shown.id else { return }
            self.toast = nil
            self.undoAction = nil
        }
    }

    private func dismissToast() {
        toastTimer?.cancel()
        toastTimer = nil
        toast = nil
        undoAction = nil
    }

    /// A toast about something done outside this model (the spaces bar saved, a message unsent). It has no Undo.
    public func announce(_ message: String) {
        dismissToast()
        showToast(message)
    }

    /// The toast for an error from something done outside this model.
    func report(_ error: Error) {
        dismissToast()
        fail(error)
    }

    /// A feature the plan doesn't include: nothing is asked of the engine.
    private func denied() {
        dismissToast()
        showToast(String(localized: "Available with a plan"))
    }

    /// What went wrong, in the toast. The list is read again either way, and shows what the engine has.
    private func fail(_ error: Error) {
        if case let .rpc(code, _, _)? = error as? EngineError {
            switch code {
            case .pinned:
                showToast(String(localized: "Unpin a chat to archive it."))
                return
            case .notEntitled:
                showToast(String(localized: "Available with a plan"))
                return
            default:
                break
            }
        }
        showToast(EngineErrorText.text(for: error, fallback: String(localized: "That didn’t work. Try again.")))
    }

    // MARK: - Doing it

    /// The chats an action acts on: those given, else `targets`. A new action takes the toast down.
    private func beginAction(_ ids: [String]? = nil) -> [String] {
        guard !isLocked else { return [] }
        dismissToast()
        return ids ?? targets
    }

    /// A bulk action is done: selecting ends.
    private func finishBulk() {
        if isSelecting { endSelecting() }
    }

    private var rowsByID: [String: InboxRow] {
        cachedRowsByID
    }

    /// Expands any merged row ID (`merge:...`, or a row with a non-empty `mergeID`) to all of its member room IDs
    /// so organise actions apply to every member room. In account spaces (`account:<network>`), rows are unmerged.
    private func expandRoomIDs(_ ids: [String]) -> [String] {
        guard !query.space.hasPrefix("account:") else { return ids }
        let shown = rowsByID
        var out: [String] = []
        var seen = Set<String>()
        for id in ids {
            if let merged = mergedChats[id] {
                for roomID in merged.roomIDs where seen.insert(roomID).inserted {
                    out.append(roomID)
                }
            } else if let row = shown[id], !row.mergeID.isEmpty, let merged = mergedChats[row.mergeID] {
                for roomID in merged.roomIDs where seen.insert(roomID).inserted {
                    out.append(roomID)
                }
            } else if seen.insert(id).inserted {
                out.append(id)
            }
        }
        return out
    }

    private func mergedMemberRoomSet(for ids: [String]) -> Set<String> {
        guard !query.space.hasPrefix("account:") else { return [] }
        let shown = rowsByID
        var out = Set<String>()
        for id in ids {
            if let merged = mergedChats[id] {
                out.formUnion(merged.roomIDs)
            } else if let row = shown[id], !row.mergeID.isEmpty, let merged = mergedChats[row.mergeID] {
                out.formUnion(merged.roomIDs)
            }
        }
        return out
    }

    /// Calls `method` for `ids`, at most `batchSize` a call, and answers every chat the engine said it changed, in
    /// order. A batch that fails is left out; when nothing changed and one failed, that failure is thrown.
    private func changeEach<P: Encodable & Sendable>(_ method: String, _ ids: [String],
                                                     _ params: ([String]) -> P) async throws -> [String] {
        guard !ids.isEmpty else { return [] }
        guard let client = appModel.client else { throw EngineError.notConnected }
        var changed: [String] = []
        var failure: Error?
        for chunk in ids.chunked(Self.batchSize) {
            do {
                let result: RoomsChanged = try await client.call(method, params(chunk))
                changed += result.roomIDs
            } catch {
                failure = failure ?? error
            }
        }
        if changed.isEmpty, let failure { throw failure }
        return changed
    }

    /// Where the open chat goes after an action.
    private enum Next {
        case keep
        case open(String?)
    }

    /// `leaving`: the chats the action takes out of the list, which are skipped. `fallBack`: with nothing after
    /// (or before) the open chat, take the other side, since the open chat is going.
    private func neighbor(for after: AfterAction, leaving: Set<String>, fallBack: Bool) -> Next {
        guard let index = selectedIndex else { return .keep }
        let following = rows[(index + 1)...].first { !leaving.contains($0.id) && !leaving.contains($0.roomID) }?.id
        let preceding = rows[..<index].last { !leaving.contains($0.id) && !leaving.contains($0.roomID) }?.id
        switch after {
        case .selectNext:
            if let following { return .open(following) }
            return fallBack ? .open(preceding) : .keep
        case .selectPrevious:
            if let preceding { return .open(preceding) }
            return fallBack ? .open(following) : .keep
        case .closeChat:
            return .open(nil)
        case .nothing:
            return .keep
        }
    }

    private func apply(_ next: Next) {
        if case let .open(id) = next { select(id) }
    }

    private static func millis(_ date: Date) -> Int64 {
        Int64((date.timeIntervalSince1970 * 1000).rounded())
    }

    // MARK: - Keeping the list right

    /// A change the engine reported. Rows change with a chat's events, read marker, name, typing and reminder, and
    /// with the spaces (a muted label changes many rows' muted_by with no room change). A status change can move a
    /// row's preview (Delete for Me, a refused edit or unsend), a scheduled one its place in Send Later, and a receipt
    /// its preview's status (sent, delivered, seen). The accounts are the app model's.
    public func handle(_ change: Change) {
        switch change {
        case let .room(roomID):
            if let roomID {
                memberLookupAttempted.remove(roomID)
            } else {
                memberLookupAttempted.removeAll()
            }
            requestRead(waiting: true)
        case let .read(roomID, _):
            // A chat that is read is no longer "back from snooze".
            preferences.snooze.markSeen(roomID)
            requestRead(waiting: true)
        case .event, .status, .spaces, .typing, .reminder, .scheduled, .receipt:
            requestRead(waiting: true)
        case .resync:
            memberLookupAttempted.removeAll()
            requestRead(waiting: false)
        case .bridge:
            break
        }
    }

    /// Waits until the read in flight, and every read it does again, is done. For tests: a query change reads in the
    /// background, so a test that counts the engine's requests waits for that read first.
    func readsFinished() async {
        while let reading { await reading.value }
    }

    /// Asks for the inbox to be read. `waiting`: gather changes for the window first.
    private func requestRead(waiting: Bool) {
        if readInFlight {
            readAgain = true
            return
        }
        guard reading == nil else { return } // inside the window already: this change is covered
        let window = waiting ? window : nil
        reading = Task { [weak self, sleep] in
            if let window { await sleep(window) }
            await self?.readUntilQuiet()
        }
    }

    /// Reads, and reads again for as long as changes came in during the read, each time after a window. A read
    /// that failed (the engine did not answer in time) is tried again after `retryDelay`, so the list does not
    /// wait for the next change to show up.
    private func readUntilQuiet() async {
        readInFlight = true
        var again: Bool
        repeat {
            readAgain = false
            if let loadingMore { await loadingMore.value } // the rows it adds are shown, so they are read again
            if await read() {
                again = readAgain
                if again { await sleep(window) }
            } else {
                again = true
                await sleep(retryDelay)
            }
        } while again
        readInFlight = false
        reading = nil
    }

    /// Reads from the top as many chats as are shown (for a new query, one page), in pages of `refreshPageSize`,
    /// until it has that many or the cursor ends. False when the engine that is up failed to answer: the caller
    /// tries again.
    private func read() async -> Bool {
        guard let client = appModel.client else { return true }
        let generation = queryGeneration
        let query = self.query
        if query.space == SnoozeStore.spaceID { return await readSnoozed(with: client, generation: generation) }
        let wanted = firstPageOnly ? Self.pageSize : max(rows.count, Self.pageSize)
        var collected: [InboxRow] = []
        var seen = Set<String>()
        var cursor: String?
        repeat {
            let limit = min(Self.refreshPageSize, wanted - collected.count)
            let result: InboxResult
            do {
                result = try await client.call("inbox.list", query.params(cursor: cursor, limit: limit))
            } catch {
                // A client that is gone has nothing to retry: the new engine's greeting reads again.
                return client !== appModel.client
            }
            // The engine may have restarted while this was in flight: its answer is not today's. And a new query
            // has asked for a read of its own.
            guard client === appModel.client, generation == queryGeneration else { return true }
            // A chat that moved between pages is in both: the first copy stays.
            for row in result.rooms where seen.insert(row.roomID).inserted { collected.append(row) }
            cursor = result.nextCursor
            if result.rooms.isEmpty { break } // never spin on a page with nothing in it
        } while cursor != nil && collected.count < wanted
        collected = await applySnooze(to: collected, query: query, client: client)
        guard client === appModel.client, generation == queryGeneration else { return true }
        if collected.contains(where: { !$0.mergeID.isEmpty || $0.roomID.hasPrefix("merge:") }) || !mergedChats.isEmpty {
            if let merges: MergeListResult = try? await client.call("merge.list", Empty()),
               client === appModel.client, generation == queryGeneration {
                let nextMerged = Dictionary(
                    merges.mergedChats.map { ($0.mergeID, $0) },
                    uniquingKeysWith: { first, _ in first }
                )
                if nextMerged != mergedChats {
                    mergedChats = nextMerged
                }
            }
        }
        let deduped: [InboxRow]
        if query.space.hasPrefix("account:") {
            deduped = collected.map { var r = $0; r.mergeID = ""; return r }
        } else {
            deduped = Self.collapseMergedRows(collected, mergedChats: mergedChats)
        }
        if rows != deduped {
            rows = deduped
        }
        nextCursor = cursor
        let nextHasMore = cursor != nil
        if hasMore != nextHasMore {
            hasMore = nextHasMore
        }
        firstPageOnly = false
        listVersion += 1
        if !isLoaded {
            isLoaded = true
        }
        restoreLastOpenChat()
        fileShortCodeSenders(in: deduped, isInbox: query.space == "inbox", using: client)
        return true
    }

    /// Looks at short-code chats the app has not seen before (`ShortCodeSenders`): records every one, and files those
    /// the person has not touched, if they are in the inbox, under Low Priority, quietly. Recording comes first and is
    /// kept whether or not the filing works, so a chat is dealt with at most once, ever. Filing needs a plan that
    /// includes Low Priority, as moving a chat there by hand does.
    private func fileShortCodeSenders(in listed: [InboxRow], isInbox: Bool, using client: EngineClient) {
        let seen = preferences.evaluatedShortCodeRoomIDs
        let evaluation = ShortCodeSenders.evaluate(listed, isInbox: isInbox, alreadySeen: seen)
        guard !evaluation.newlySeen.isEmpty else { return }
        preferences.recordEvaluatedShortCodes(evaluation.newlySeen)
        guard !evaluation.toFile.isEmpty, entitlement.isEntitled(.lowPriority) else { return }
        let ids = evaluation.toFile
        Task { [weak self] in
            guard let self else { return }
            var filed = false
            for chunk in ids.chunked(Self.batchSize) {
                let result: RoomsChanged? = try? await client.call(
                    "room.setLowPriority", RoomsFlagParams(roomIDs: chunk, on: true))
                filed = filed || !(result?.roomIDs.isEmpty ?? true)
            }
            if filed { self.requestRead(waiting: false) }
        }
    }

    /// Collapses member rows sharing a non-empty `mergeID` into a single row in the inbox,
    /// applying the merged chat's name/avatar and keeping the newest member row without re-summing unread counts
    /// (unread is summed across members in the engine only).
    public static func collapseMergedRows(_ input: [InboxRow], mergedChats: [String: MergedChat]) -> [InboxRow] {
        var result: [InboxRow] = []
        var firstIndexByMergeID: [String: Int] = [:]
        for var row in input {
            guard !row.mergeID.isEmpty else {
                result.append(row)
                continue
            }
            if let merged = mergedChats[row.mergeID] {
                if !merged.name.isEmpty { row.name = merged.name }
                if !merged.avatarPath.isEmpty { row.avatarPath = merged.avatarPath }
            }
            if let existingIndex = firstIndexByMergeID[row.mergeID] {
                if row.lastTS > result[existingIndex].lastTS {
                    result[existingIndex] = row
                }
            } else {
                firstIndexByMergeID[row.mergeID] = result.count
                result.append(row)
            }
        }
        return result
    }

    // MARK: - Start New Chat, New Group, Blasts, and Merged Chats (Task 11)

    /// Opens Start New Chat inline in the chat pane (`⌘N` when `multiSelect == false`, `⌘⇧N` when `multiSelect == true`).
    public func openStartNewChat(multiSelect: Bool = false) {
        guard !isLocked else { return }
        if isSelecting {
            endSelecting()
        }
        let draft = StartNewChatDraft(
            accounts: accounts,
            candidates: [],
            startsInMultiSelect: multiSelect,
            isSearching: true,
            mergedChats: mergedChats
        )
        startNewChatDraft = draft
        Task { [weak self] in
            await self?.refreshStartNewChatCandidates()
        }
    }

    /// Cancels New Chat and returns the chat pane to the previously open chat (if any).
    public func cancelStartNewChat() {
        startNewChatSearchTask?.cancel()
        startNewChatSearchTask = nil
        if startNewChatDraft != nil {
            startNewChatDraft = nil
        }
    }

    /// Updates the Start New Chat search query and/or account filter, debounced by 300 ms.
    public func updateStartNewChatQuery(_ query: String, accountFilter: String? = nil) {
        guard !isLocked, startNewChatDraft != nil else { return }
        startNewChatDraft?.query = query
        if let accountFilter {
            startNewChatDraft?.selectedAccountFilter = accountFilter
        }
        startNewChatDraft?.candidates = []
        startNewChatDraft?.isSearching = true
        startNewChatDraft?.searchFailed = false
        scheduleStartNewChatSearch()
    }

    /// Updates the Start New Chat draft, debouncing contact search by 300 ms when the query or account filter changed.
    public func updateStartNewChatDraft(_ updated: StartNewChatDraft) {
        guard !isLocked else { return }
        let queryChanged = startNewChatDraft?.query != updated.query
            || startNewChatDraft?.selectedAccountFilter != updated.selectedAccountFilter
        startNewChatDraft = updated
        if queryChanged {
            // The old query's contacts are not this query's answer: drop them now, and say we are waiting.
            startNewChatDraft?.candidates = []
            startNewChatDraft?.isSearching = true
            startNewChatDraft?.searchFailed = false
            scheduleStartNewChatSearch()
        }
    }

    private func scheduleStartNewChatSearch() {
        startNewChatSearchTask?.cancel()
        let sleep = self.sleep
        startNewChatSearchTask = Task { [weak self] in
            await sleep(0.3)
            guard !Task.isCancelled else { return }
            await self?.refreshStartNewChatCandidates()
        }
    }

    /// Runs the current query's contact search again after it failed (the sheet's Retry).
    public func retryStartNewChatSearch() async {
        guard !isLocked, startNewChatDraft != nil else { return }
        startNewChatSearchTask?.cancel()
        startNewChatDraft?.candidates = []
        startNewChatDraft?.isSearching = true
        startNewChatDraft?.searchFailed = false
        await refreshStartNewChatCandidates()
    }

    /// Queries `people.contacts` for the current `startNewChatDraft` query and optional account filter.
    public func refreshStartNewChatCandidates() async {
        guard !isLocked, let draft = startNewChatDraft else { return }
        guard let client = appModel.client else {
            startNewChatDraft?.isSearching = false
            startNewChatDraft?.searchFailed = true
            return
        }
        let query = draft.query
        let filter = draft.selectedAccountFilter
        let params: PeopleContactsParams
        if let filter, let sep = filter.firstIndex(of: ":") {
            let net = String(filter[..<sep])
            let acc = String(filter[filter.index(after: sep)...])
            params = PeopleContactsParams(network: net, accountID: acc.isEmpty ? nil : acc, query: query.isEmpty ? nil : query)
        } else if let filter {
            params = PeopleContactsParams(network: filter, query: query.isEmpty ? nil : query)
        } else {
            params = PeopleContactsParams(query: query.isEmpty ? nil : query)
        }
        let result: PeopleContactsResult? = try? await client.call("people.contacts", params)
        // An answer for an earlier query is dropped; a newer search is already on its way.
        guard startNewChatDraft?.query == query, startNewChatDraft?.selectedAccountFilter == filter else { return }
        startNewChatDraft?.candidates = result?.contacts ?? []
        startNewChatDraft?.isSearching = false
        startNewChatDraft?.searchFailed = result == nil
    }

    /// Opens or creates a 1:1 chat with `candidate` and closes the Start New Chat sheet.
    public func openDirectChat(with candidate: ContactCandidate) async {
        guard !isLocked else { return }
        if let existingRoomID = candidate.roomID, !existingRoomID.isEmpty {
            startNewChatDraft = nil
            select(existingRoomID)
            return
        }
        guard let client = appModel.client else { return }
        startNewChatDraft?.isSubmitting = true
        startNewChatDraft?.errorMessage = nil
        do {
            let res: RoomResult = try await client.call(
                "room.directChat",
                DirectChatParams(network: candidate.network, accountID: candidate.accountID.isEmpty ? nil : candidate.accountID, userID: candidate.userID)
            )
            startNewChatDraft = nil
            requestRead(waiting: false)
            select(res.roomID)
        } catch {
            startNewChatDraft?.isSubmitting = false
            startNewChatDraft?.errorMessage = EngineErrorText.text(
                for: error,
                fallback: String(localized: "Couldn’t start a chat with that person.")
            )
        }
    }

    /// Message yourself: opens, or first creates, the chat the person has with themselves on `target`'s account (Note to
    /// Self, Saved Messages…), the way any chat is started from an ID: `people.resolve` with the account's own.
    public func messageYourself(_ target: SelfChat.Target) async {
        guard !isLocked, let client = appModel.client else { return }
        let failure = String(localized: "Couldn’t open your chat with yourself on \(target.displayName).")
        var lastError: Error?
        // One identifier, or for Google Messages one per SIM: each in turn, until one gives a chat.
        for identifier in target.identifiers {
            do {
                let contact: ContactCandidate = try await client.call(
                    "people.resolve",
                    PeopleResolveParams(network: target.network, accountID: target.accountID,
                                        identifier: identifier, startChat: true)
                )
                guard client === appModel.client else { return }
                if let roomID = contact.roomID, !roomID.isEmpty {
                    requestRead(waiting: false)
                    select(roomID)
                    return
                }
            } catch {
                lastError = error
            }
        }
        guard client === appModel.client else { return }
        showToast(lastError.map { EngineErrorText.text(for: $0, network: target.network, fallback: failure) } ?? failure)
    }

    /// Resolves `action.query` on `action.network` / `action.accountID` via `people.resolve(startChat: true)`.
    public func performStartNewChatLookup(_ action: StartNewChatLookupAction) async {
        guard !isLocked else { return }
        guard let client = appModel.client else { return }
        startNewChatDraft?.isSubmitting = true
        startNewChatDraft?.errorMessage = nil
        do {
            let contact: ContactCandidate = try await client.call(
                "people.resolve",
                PeopleResolveParams(
                    network: action.network,
                    accountID: action.accountID.isEmpty ? nil : action.accountID,
                    identifier: action.query.trimmingCharacters(in: .whitespacesAndNewlines),
                    startChat: true
                )
            )
            if let draft = startNewChatDraft, draft.startsInMultiSelect || !draft.selectedRecipients.isEmpty {
                startNewChatDraft?.isSubmitting = false
                startNewChatDraft?.toggleRecipient(contact)
            } else {
                startNewChatDraft = nil
                requestRead(waiting: false)
                if let roomID = contact.roomID, !roomID.isEmpty {
                    select(roomID)
                }
            }
        } catch {
            startNewChatDraft?.isSubmitting = false
            startNewChatDraft?.errorMessage = EngineErrorText.text(
                for: error,
                fallback: String(localized: "Couldn’t find anyone matching that on \(action.networkDisplayName).")
            )
        }
    }

    /// Creates a group chat via `room.createGroup` for the selected recipients in `startNewChatDraft`.
    public func submitNewGroupChat() async {
        guard !isLocked else { return }
        guard let draft = startNewChatDraft,
              let first = draft.selectedRecipients.first,
              let client = appModel.client else { return }
        startNewChatDraft?.isSubmitting = true
        startNewChatDraft?.errorMessage = nil
        do {
            let result: RoomResult = try await client.call(
                "room.createGroup",
                CreateGroupParams(
                    network: first.network,
                    accountID: first.accountID.isEmpty ? nil : first.accountID,
                    name: draft.groupName.trimmingCharacters(in: .whitespacesAndNewlines),
                    userIDs: draft.selectedRecipients.map(\.userID)
                )
            )
            startNewChatDraft = nil
            requestRead(waiting: false)
            select(result.roomID)
        } catch {
            startNewChatDraft?.isSubmitting = false
            startNewChatDraft?.errorMessage = EngineErrorText.text(
                for: error,
                fallback: String(localized: "Couldn’t create the group.")
            )
        }
    }

    /// Ensures each recipient has a 1:1 `roomID`, then calls `blast.send` and records per-recipient outcomes.
    public func submitBlast() async {
        guard !isLocked else { return }
        guard let draft = startNewChatDraft, let client = appModel.client else { return }
        let text = draft.blastText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        startNewChatDraft?.isSubmitting = true
        startNewChatDraft?.errorMessage = nil
        do {
            var resolvedRecipients: [ContactCandidate] = []
            for var recipient in draft.selectedRecipients {
                if recipient.roomID == nil || recipient.roomID?.isEmpty == true {
                    let dm: RoomResult = try await client.call(
                        "room.directChat",
                        DirectChatParams(network: recipient.network, accountID: recipient.accountID.isEmpty ? nil : recipient.accountID, userID: recipient.userID)
                    )
                    recipient.roomID = dm.roomID
                }
                resolvedRecipients.append(recipient)
            }
            startNewChatDraft?.replaceSelectedRecipients(resolvedRecipients)
            let messages: [BlastMessage] = resolvedRecipients.compactMap { recipient -> BlastMessage? in
                guard let roomID = recipient.roomID, !roomID.isEmpty else { return nil }
                let trimmedName = recipient.name.trimmingCharacters(in: .whitespacesAndNewlines)
                let isHandleOrPhone = trimmedName.isEmpty
                    || trimmedName == recipient.userID
                    || trimmedName.hasPrefix("@")
                    || recipient.identifiers.contains(trimmedName)
                    || ContactsBridge.normalizePhone(trimmedName) != nil
                let fullName = isHandleOrPhone ? "" : trimmedName
                let account = accounts.first { $0.network == recipient.network }
                let rawSender = (account?.logins.first { $0.accountID == recipient.accountID }?.remoteName ?? account?.remoteName ?? "")
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                let senderIsHandle = rawSender.isEmpty || rawSender.hasPrefix("@") || ContactsBridge.normalizePhone(rawSender) != nil
                let senderFull = senderIsHandle ? "" : rawSender
                let expanded = QuickReplies.expand(
                    text,
                    context: QuickReplyContext(recipientFullName: fullName, senderFullName: senderFull)
                )
                return BlastMessage(roomID: roomID, text: expanded)
            }
            let result: BlastSendResult = try await client.call(
                "blast.send",
                BlastSendParams(messages: messages)
            )
            startNewChatDraft?.isSubmitting = false
            startNewChatDraft?.isConfirmingBlast = false
            startNewChatDraft?.applyBlastResults(result.events.map(BlastItemResult.init(event:)))
            requestRead(waiting: false)
        } catch {
            startNewChatDraft?.isSubmitting = false
            startNewChatDraft?.errorMessage = EngineErrorText.text(
                for: error,
                fallback: String(localized: "Couldn’t send the blast.")
            )
        }
    }

    /// Returns the merged chat definition for `row`, if it represents a merged chat.
    public func mergedChat(for row: InboxRow) -> MergedChat? {
        if !row.mergeID.isEmpty, let merged = mergedChats[row.mergeID] {
            return merged
        }
        if row.roomID.hasPrefix("merge:"), let merged = mergedChats[row.roomID] {
            return merged
        }
        return nil
    }

    /// Returns the list of networks for a merged row, or `[]` for an unmerged row.
    public func mergedNetworks(for row: InboxRow) -> [String] {
        mergedChat(for: row)?.networks ?? []
    }

    /// Replaces the cached merged chats dictionary (used by tests and `merge.*` updates).
    public func setMergedChats(_ chats: [MergedChat]) {
        let next = Dictionary(chats.map { ($0.mergeID, $0) }, uniquingKeysWith: { first, _ in first })
        guard mergedChats != next else { return }
        mergedChats = next
    }

    /// Opens `MergedChatEditorSheet` for creating a merge starting with `row` or editing an existing merged chat.
    public func openMergeEditor(for row: InboxRow) {
        guard !isLocked else { return }
        let existing = mergedChat(for: row)
        let directRooms = rows.filter { $0.isDirect && !$0.roomID.hasPrefix("merge:") }
        mergedChatEditorDraft = MergedChatEditorDraft(
            existingMerge: existing,
            initialRows: existing == nil ? [row] : [],
            suggestions: [],
            availableDirectRooms: directRooms.isEmpty ? [row] : directRooms,
            accounts: accounts
        )
        Task { [weak self] in
            guard let self, let client = self.appModel.client else { return }
            if let merges: MergeListResult = try? await client.call("merge.list", Empty()) {
                self.setMergedChats(merges.mergedChats)
                if self.mergedChatEditorDraft?.existingMerge == nil,
                   let found = self.mergedChat(for: row) {
                    self.mergedChatEditorDraft?.existingMerge = found
                    self.mergedChatEditorDraft?.name = found.name
                    self.mergedChatEditorDraft?.selectedRoomIDs = Set(found.roomIDs)
                    self.mergedChatEditorDraft?.orderedSelectedRoomIDs = found.roomIDs
                }
            }
            if let suggested: MergeSuggestResult = try? await client.call("merge.suggest", Empty()) {
                self.mergedChatEditorDraft?.suggestions = suggested.suggestions
            }
        }
    }

    /// Saves the active `mergedChatEditorDraft` via `merge.create` or `merge.update`.
    public func saveMergedChatEditor() async {
        guard !isLocked else { return }
        guard let draft = mergedChatEditorDraft, draft.canSave, let client = appModel.client else { return }
        mergedChatEditorDraft?.isSubmitting = true
        mergedChatEditorDraft?.errorMessage = nil
        let name = draft.name.trimmingCharacters(in: .whitespacesAndNewlines)
        let roomIDs = draft.orderedSelectedRoomIDs.filter { draft.selectedRoomIDs.contains($0) }
        do {
            let saved: MergedChat
            if let existing = draft.existingMerge {
                saved = try await client.call(
                    "merge.update",
                    MergeUpdateParams(
                        mergeID: existing.mergeID,
                        name: name,
                        roomIDs: roomIDs,
                        lastRoomID: roomIDs.contains(existing.lastRoomID) ? existing.lastRoomID : roomIDs.first
                    )
                )
            } else {
                saved = try await client.call(
                    "merge.create",
                    MergeCreateParams(name: name, roomIDs: roomIDs)
                )
            }
            mergedChats[saved.mergeID] = saved
            mergedChatEditorDraft = nil
            requestRead(waiting: false)
        } catch {
            mergedChatEditorDraft?.isSubmitting = false
            mergedChatEditorDraft?.errorMessage = EngineErrorText.text(
                for: error,
                fallback: String(localized: "Couldn’t save the merged chat.")
            )
        }
    }

    /// Unmerges `mergeID` via `merge.delete`.
    public func unmergeChat(_ mergeID: String) async {
        guard !isLocked else { return }
        guard let client = appModel.client else { return }
        mergedChatEditorDraft?.isSubmitting = true
        mergedChatEditorDraft?.errorMessage = nil
        do {
            let _: Empty = try await client.call("merge.delete", MergeDeleteParams(mergeID: mergeID))
            mergedChats.removeValue(forKey: mergeID)
            mergedChatEditorDraft = nil
            requestRead(waiting: false)
        } catch {
            mergedChatEditorDraft?.isSubmitting = false
            mergedChatEditorDraft?.errorMessage = EngineErrorText.text(
                for: error,
                fallback: String(localized: "Couldn’t unmerge the chat.")
            )
        }
    }
}

/// Which mode `StartNewChatView` is operating in.
public enum StartNewChatMode: String, Equatable, Sendable {
    case directChat
    case newGroup
    case blast
}

/// One room's delivery result from `blast.send`.
public struct BlastItemResult: Equatable, Sendable, Identifiable {
    public var id: String { roomID }
    public var roomID: String
    public var eventID: String
    public var status: String
    public var error: String

    public init(roomID: String, eventID: String = "", status: String, error: String = "") {
        self.roomID = roomID
        self.eventID = eventID
        self.status = status
        self.error = error
    }

    public init(event: Event) {
        self.roomID = event.roomID
        self.eventID = event.eventID
        self.status = event.status.rawValue
        self.error = Self.localizeStatusReason(event.statusReason)
    }

    /// Maps a fixed protocol `status_reason` code to localized Vitruvian Courier copy (never raw bridge text).
    public static func localizeStatusReason(_ reason: String) -> String {
        switch reason {
        case "":
            return ""
        case "not connected", "not_connected":
            return String(localized: "The account isn’t connected.")
        case "network_refused":
            return String(localized: "The network didn’t accept the message.")
        case "no account":
            return String(localized: "No account is signed in for this chat.")
        case "not sent":
            return String(localized: "Couldn’t send the message.")
        case "may have been sent":
            return String(localized: "The engine stopped before confirming whether this message was sent.")
        default:
            return String(localized: "Couldn’t send the message.")
        }
    }
}

/// Per-recipient blast status shown in `StartNewChatView` after sending.
public struct BlastRecipientOutcome: Equatable, Sendable, Identifiable {
    public var id: String { recipient.id }
    public let recipient: ContactCandidate
    public let roomID: String
    public let eventID: String
    public let status: String
    public let error: String

    public init(recipient: ContactCandidate, roomID: String, eventID: String, status: String, error: String) {
        self.recipient = recipient
        self.roomID = roomID
        self.eventID = eventID
        self.status = status
        self.error = error
    }
}

/// An action row offering to look up a phone number or `@username` on a specific connected account (`people.resolve`).
public struct StartNewChatLookupAction: Equatable, Sendable, Identifiable {
    public var id: String { "\(network):\(accountID)" }
    public let network: String
    public let networkDisplayName: String
    public let accountID: String
    public let accountLabel: String
    public let query: String

    public init(network: String, networkDisplayName: String, accountID: String, accountLabel: String, query: String) {
        self.network = network
        self.networkDisplayName = networkDisplayName
        self.accountID = accountID
        self.accountLabel = accountLabel
        self.query = query
    }

    public var title: String {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if accountLabel.isEmpty {
            return String(localized: "Look up \(trimmed) on \(networkDisplayName)")
        }
        return String(localized: "Look up \(trimmed) on \(networkDisplayName) (\(accountLabel))")
    }
}

/// Draft state for `StartNewChatView` (`⌘N` / `⌘⇧N`).
public struct StartNewChatDraft: Equatable, Sendable {
    public var accounts: [Account]
    public var candidates: [ContactCandidate]
    /// `nil` for All Networks, or `"<network>:<accountID>"` / `"<network>"`.
    public var selectedAccountFilter: String?
    public var startsInMultiSelect: Bool
    public var query: String
    public private(set) var selectedRecipients: [ContactCandidate]
    public var mode: StartNewChatMode
    public var groupName: String
    public var blastText: String
    public var isConfirmingBlast: Bool
    public private(set) var blastOutcomes: [BlastRecipientOutcome]
    public var errorMessage: String?
    public var isSubmitting: Bool
    /// Whether `candidates` is still being fetched for the current query and account filter. While it is, `candidates`
    /// is empty: the previous query's contacts are never shown as this query's results.
    public var isSearching: Bool
    /// Whether the engine failed to answer the current query's contact search. Not the same as an empty answer: the
    /// sheet offers a retry instead of saying nothing matched.
    public var searchFailed: Bool
    /// Merged chat definitions known when grouping multi-network contacts into one person row.
    public var mergedChats: [String: MergedChat]

    public init(
        accounts: [Account] = [],
        candidates: [ContactCandidate] = [],
        selectedAccountFilter: String? = nil,
        startsInMultiSelect: Bool = false,
        query: String = "",
        selectedRecipients: [ContactCandidate] = [],
        mode: StartNewChatMode = .directChat,
        groupName: String = "",
        blastText: String = "",
        isConfirmingBlast: Bool = false,
        blastOutcomes: [BlastRecipientOutcome] = [],
        errorMessage: String? = nil,
        isSubmitting: Bool = false,
        isSearching: Bool = false,
        searchFailed: Bool = false,
        mergedChats: [String: MergedChat] = [:]
    ) {
        self.accounts = accounts
        self.candidates = candidates
        self.selectedAccountFilter = selectedAccountFilter
        self.startsInMultiSelect = startsInMultiSelect
        self.query = query
        self.selectedRecipients = selectedRecipients
        self.mode = mode
        self.groupName = groupName
        self.blastText = blastText
        self.isConfirmingBlast = isConfirmingBlast
        self.blastOutcomes = blastOutcomes
        self.errorMessage = errorMessage
        self.isSubmitting = isSubmitting
        self.isSearching = isSearching
        self.searchFailed = searchFailed
        self.mergedChats = mergedChats
        if selectedRecipients.count >= 2 {
            recomputeMode()
        }
    }

    public func isSelected(_ candidate: ContactCandidate) -> Bool {
        selectedRecipients.contains { $0.id == candidate.id }
    }

    public mutating func toggleRecipient(_ candidate: ContactCandidate) {
        if let index = selectedRecipients.firstIndex(where: { $0.id == candidate.id }) {
            selectedRecipients.remove(at: index)
        } else {
            selectedRecipients.append(candidate)
        }
        recomputeMode()
    }

    public mutating func removeRecipient(_ candidate: ContactCandidate) {
        selectedRecipients.removeAll { $0.id == candidate.id }
        recomputeMode()
    }

    public mutating func replaceSelectedRecipients(_ recipients: [ContactCandidate]) {
        selectedRecipients = recipients
        recomputeMode()
    }

    private mutating func recomputeMode() {
        if selectedRecipients.count < 2 {
            mode = .directChat
            isConfirmingBlast = false
        } else if !isNewGroupEnabled {
            mode = .blast
        } else if mode == .directChat {
            mode = .newGroup
        }
    }

    /// Why **New Group** is unavailable when 2+ recipients are selected, or `nil` when **New Group** is allowed.
    /// Follows Ruling 1: checks single network, single account, and `Account`/`Login.canCreateGroup`, never network names.
    public var newGroupDisabledReason: String? {
        guard selectedRecipients.count >= 2, let first = selectedRecipients.first else { return nil }
        let networks = Set(selectedRecipients.map(\.network))
        if networks.count > 1 {
            return String(localized: "Group members must be on the same network")
        }
        let accountIDs = Set(selectedRecipients.map(\.accountID))
        if accountIDs.count > 1 {
            return String(localized: "Group members must be on the same account")
        }
        if let account = accounts.first(where: { $0.network == first.network }) {
            let canCreate: Bool
            if !first.accountID.isEmpty,
               let login = account.logins.first(where: { $0.accountID == first.accountID }) {
                canCreate = login.canCreateGroup
            } else {
                canCreate = account.canCreateGroup
            }
            if !canCreate {
                return String(localized: "This account can’t create groups")
            }
        }
        return nil
    }

    public var isNewGroupEnabled: Bool {
        selectedRecipients.count >= 2 && newGroupDisabledReason == nil
    }

    public var isBlastEnabled: Bool {
        selectedRecipients.count >= 2
    }

    /// Distinct networks among the selected recipients, in selection order.
    public var blastNetworks: [String] {
        var seen = Set<String>()
        var out: [String] = []
        for recipient in selectedRecipients where seen.insert(recipient.network).inserted {
            out.append(recipient.network)
        }
        return out
    }

    /// Confirmation copy required before sending a blast (Ruling 2: `"Send to 5 people on 3 networks?"`).
    public var blastConfirmationText: String {
        let peopleCount = selectedRecipients.count
        let networkCount = blastNetworks.count
        if networkCount == 1 {
            return String(localized: "Send to \(peopleCount) people on 1 network?")
        }
        return String(localized: "Send to \(peopleCount) people on \(networkCount) networks?")
    }

    public mutating func applyBlastResults(_ results: [BlastItemResult]) {
        var outcomes: [BlastRecipientOutcome] = []
        for (index, recipient) in selectedRecipients.enumerated() {
            if let recipientRoomID = recipient.roomID,
               !recipientRoomID.isEmpty,
               let matched = results.first(where: { $0.roomID == recipientRoomID }) {
                outcomes.append(
                    BlastRecipientOutcome(
                        recipient: recipient,
                        roomID: matched.roomID,
                        eventID: matched.eventID,
                        status: matched.status,
                        error: matched.error
                    )
                )
            } else if index < results.count {
                let item = results[index]
                outcomes.append(
                    BlastRecipientOutcome(
                        recipient: recipient,
                        roomID: item.roomID,
                        eventID: item.eventID,
                        status: item.status,
                        error: item.error
                    )
                )
            }
        }
        blastOutcomes = outcomes
    }

    /// Whether `raw` is a plausible email address (`local@domain.tld`, no whitespace).
    public static func isEmailAddress(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.hasPrefix("@"), !trimmed.contains(where: \.isWhitespace) else {
            return false
        }
        let parts = trimmed.split(separator: "@", omittingEmptySubsequences: false)
        guard parts.count == 2, !parts[0].isEmpty else { return false }
        let domain = parts[1]
        guard domain.contains("."), !domain.hasPrefix("."), !domain.hasSuffix(".") else { return false }
        let labels = domain.split(separator: ".", omittingEmptySubsequences: false)
        return labels.count >= 2 && labels.allSatisfy { !$0.isEmpty }
    }

    /// Whether `query` looks like a phone number (`+...` or >= 7 digits), `@username`, or email address for `people.resolve`.
    public var isLookupQuery: Bool {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        if trimmed.hasPrefix("@") && trimmed.count >= 2 { return true }
        if Self.isEmailAddress(trimmed) { return true }
        let digits = trimmed.filter(\.isNumber).count
        if trimmed.hasPrefix("+") && digits >= 5 { return true }
        return digits >= 7
    }

    /// Ruling 5: offers `"Look up <query> on <Network>"` on every connected account (filtered by `selectedAccountFilter`
    /// when set) without hard-coding per-network phone/username rules. For email addresses, only accounts/logins whose
    /// engine features advertise `canLookupEmail` are offered (never checking network names).
    public var lookupActions: [StartNewChatLookupAction] {
        guard isLookupQuery else { return [] }
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let isEmail = Self.isEmailAddress(trimmed)
        var actions: [StartNewChatLookupAction] = []
        for account in accounts {
            let matchingLogins = account.logins.filter { $0.state == .connected }
            let multipleLogins = matchingLogins.count > 1
            for login in matchingLogins {
                if isEmail && !(login.canLookupEmail || account.canLookupEmail) {
                    continue
                }
                if let filter = selectedAccountFilter {
                    let filterKey = "\(account.network):\(login.accountID)"
                    if filter != filterKey && filter != account.network && filter != login.accountID {
                        continue
                    }
                }
                actions.append(
                    StartNewChatLookupAction(
                        network: account.network,
                        networkDisplayName: account.displayName,
                        accountID: login.accountID,
                        accountLabel: multipleLogins
                            ? AccountNicknameStore.shared.label(network: account.network, accountID: login.accountID,
                                                                fallback: login.remoteName)
                            : "",
                        query: trimmed
                    )
                )
            }
        }
        return actions
    }

    /// Whether the sheet says "No matching contacts found": the person has typed, the engine has answered for exactly
    /// this query (with an answer, not an error), and there is neither a contact nor a phone / email / `@handle` lookup to offer.
    public var showsNoMatchingContacts: Bool {
        !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !isSearching
            && !searchFailed
            && filteredCandidates.isEmpty
            && lookupActions.isEmpty
    }

    /// Candidates filtered by the selected account pill and query text.
    public var filteredCandidates: [ContactCandidate] {
        let byAccount = candidates.filter { candidate in
            guard let filter = selectedAccountFilter else { return true }
            let key = "\(candidate.network):\(candidate.accountID)"
            return filter == key || filter == candidate.network || filter == candidate.accountID
        }
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return byAccount }
        let matches = byAccount.filter { candidate in
            candidate.name.localizedCaseInsensitiveContains(trimmed)
                || candidate.userID.localizedCaseInsensitiveContains(trimmed)
                || candidate.identifiers.contains { $0.localizedCaseInsensitiveContains(trimmed) }
        }
        return matches.isEmpty ? byAccount : matches
    }
}

/// Draft state for `MergedChatEditorSheet` (`merge.create`, `merge.update`, `merge.delete`, `merge.suggest`).
public struct MergedChatEditorDraft: Equatable, Sendable {
    public var existingMerge: MergedChat?
    public var name: String
    public var selectedRoomIDs: Set<String>
    public var orderedSelectedRoomIDs: [String]
    public var searchQuery: String
    public var suggestions: [MergeSuggestion]
    public var availableDirectRooms: [InboxRow]
    /// The accounts, to name a chat's account as the person does (their nickname for it).
    public var accounts: [Account]
    public var errorMessage: String?
    public var isSubmitting: Bool

    public init(
        existingMerge: MergedChat? = nil,
        initialRows: [InboxRow] = [],
        suggestions: [MergeSuggestion] = [],
        availableDirectRooms: [InboxRow] = [],
        accounts: [Account] = [],
        searchQuery: String = "",
        errorMessage: String? = nil,
        isSubmitting: Bool = false
    ) {
        self.existingMerge = existingMerge
        if let existingMerge {
            self.name = existingMerge.name
            self.selectedRoomIDs = Set(existingMerge.roomIDs)
            self.orderedSelectedRoomIDs = existingMerge.roomIDs
        } else {
            self.name = initialRows.first?.name ?? ""
            self.selectedRoomIDs = Set(initialRows.map(\.roomID))
            self.orderedSelectedRoomIDs = initialRows.map(\.roomID)
        }
        self.searchQuery = searchQuery
        self.suggestions = suggestions
        self.availableDirectRooms = availableDirectRooms
        self.accounts = accounts
        self.errorMessage = errorMessage
        self.isSubmitting = isSubmitting
    }

    /// The account a chat is on, for the checklist: its nickname, else what the network calls it; nil for no tag.
    public func accountName(for row: InboxRow) -> String? {
        guard let tag = row.accountTag else { return nil }
        return AccountNicknameStore.shared.label(network: row.network, networkName: tag, accounts: accounts)
    }

    public var canSave: Bool {
        selectedRoomIDs.count >= 2 && !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    public mutating func toggleRoom(_ row: InboxRow) {
        if selectedRoomIDs.contains(row.roomID) {
            selectedRoomIDs.remove(row.roomID)
            orderedSelectedRoomIDs.removeAll { $0 == row.roomID }
        } else {
            selectedRoomIDs.insert(row.roomID)
            orderedSelectedRoomIDs.append(row.roomID)
            if name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                name = row.name
            }
        }
    }

    public mutating func applySuggestion(_ suggestion: MergeSuggestion) {
        name = suggestion.displayName
        selectedRoomIDs = Set(suggestion.roomIDs)
        orderedSelectedRoomIDs = suggestion.roomIDs
    }

    public var filteredDirectRooms: [InboxRow] {
        let trimmed = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return availableDirectRooms }
        return availableDirectRooms.filter { row in
            row.name.localizedCaseInsensitiveContains(trimmed)
                || row.network.localizedCaseInsensitiveContains(trimmed)
                || row.loginName.localizedCaseInsensitiveContains(trimmed)
                || (accountName(for: row)?.localizedCaseInsensitiveContains(trimmed) ?? false)
        }
    }
}

extension Array {
    /// The array in pieces of at most `size`, in order.
    func chunked(_ size: Int) -> [[Element]] {
        stride(from: 0, to: count, by: size).map { Array(self[$0 ..< Swift.min($0 + size, count)]) }
    }
}

/// The coalescing window's wait.
public func waitForInboxWindow(_ seconds: TimeInterval) async {
    try? await Task.sleep(nanoseconds: UInt64(max(0, seconds) * 1_000_000_000))
}
