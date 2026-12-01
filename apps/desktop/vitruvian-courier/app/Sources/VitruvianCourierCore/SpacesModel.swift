// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Combine
import Foundation

/// The spaces bar: the inbox, the built-in spaces, an account's chats and a label's chats, and which of them the
/// inbox shows.
///
/// The engine owns the bar (its order, what is hidden, the counts); this model holds the last list it read. It
/// reads when the engine is greeted (or at once, when it already is) and when a change says the bar may have
/// changed: a `spaces` change (labels, layout, settings), and a chat, message or read change, which move the
/// counts. Changes are gathered for a short window and read once, as `InboxModel` does. A failed read leaves the
/// bar as it was: the next change reads again.
@MainActor
public final class SpacesModel: ObservableObject {
    /// Choosing a space puts these filters away: they are places of their own, so they don't make sense inside
    /// another place.
    public static let placeFilters: [InboxFilter] = [.archived, .lowPriority, .hidden, .requests, .reminders, .sendLater]

    /// The spaces, visible ones first and then the hidden ones, as spaces.list orders them.
    @Published public private(set) var spaces: [Space] = []
    /// The Edit spaces screen is wanted: the command (and the bar's own button) turn it on, the view turns it off.
    @Published public var isEditing = false

    /// The spaces on the bar, in its order. ⌘1–⌘9 count these.
    public var visible: [Space] { spaces.filter { !$0.hidden } }

    /// The Dock badge and the menu bar's count: the inbox's unread chats that nothing mutes, as the engine counts
    /// them (its inbox entry's attention_chats). It follows the inbox space, never the space or filters shown, and
    /// is 0 before the bar is read.
    public var badgeCount: Int { Self.badgeCount(of: spaces, mode: .unreadChats, snoozed: inbox.preferences.snooze) }

    /// badgeCount each time it changes, starting with the current one.
    public var badgeCountPublisher: AnyPublisher<Int, Never> {
        let snooze = inbox.preferences.snooze
        return Publishers.CombineLatest($spaces, snooze.$snoozed)
            .map { spaces, _ in Self.badgeCount(of: spaces, mode: .unreadChats, snoozed: snooze) }
            .removeDuplicates()
            .eraseToAnyPublisher()
    }

    public static func badgeCount(of spaces: [Space]) -> Int {
        badgeCount(of: spaces, mode: .unreadChats)
    }

    /// - Parameter snoozed: the chats snoozed on this Mac. The engine counts them, as it knows nothing of a snooze; a
    ///   snoozed chat makes no badge, so what it would have counted is taken off.
    public static func badgeCount(of spaces: [Space], mode: DockBadgeMode, snoozed: SnoozeStore? = nil) -> Int {
        guard let inbox = spaces.first(where: { $0.spaceID == "inbox" }) else { return 0 }
        return unreadCount(of: inbox, mode: mode, snoozed: snoozed, among: spaces)
    }

    /// A space's unread count as it is shown anywhere (the Dock, the menu bar, a space's badge on the bar): the
    /// engine's, less the snoozed chats in that space. `.unreadChats` counts chats nothing mutes (the engine's
    /// attention count, only the inbox has one); `.allChats` every unread chat.
    /// `among` is every space, for the Show in Inbox settings that decide which snoozed chats the inbox counted.
    public static func unreadCount(of space: Space, mode: DockBadgeMode, snoozed: SnoozeStore? = nil,
                                   among spaces: [Space] = []) -> Int {
        switch mode {
        case .unreadChats:
            return max(0, space.attentionChats - (snoozed?.unreadCount(in: space, among: spaces, attentionOnly: true) ?? 0))
        case .allChats:
            return max(0, space.unreadChats - (snoozed?.unreadCount(in: space, among: spaces, attentionOnly: false) ?? 0))
        case .none:
            return 0
        }
    }

    private let appModel: AppModel
    private let inbox: InboxModel
    private let window: TimeInterval
    private let sleep: @Sendable (TimeInterval) async -> Void
    private var subscription: AnyCancellable?
    private var lockSubscription: AnyCancellable?
    private weak var observedLifecycle: SystemLifecycleModel?

    /// The task that reads, from the first change until the last read is done. Nil when idle.
    private var reading: Task<Void, Never>?
    private var readInFlight = false
    private var readAgain = false

    public var lifecycle: SystemLifecycleModel {
        observedLifecycle ?? inbox.lifecycle
    }

    public var isLocked: Bool {
        !AppLockGate.shared.canPerform(.other, lifecycle: observedLifecycle ?? inbox.lifecycle)
    }

    /// - Parameters:
    ///   - window: how long changes are gathered before one read, in seconds.
    ///   - sleep: waits `window`; tests give one they can open.
    public init(appModel: AppModel, inbox: InboxModel, window: TimeInterval = 0.1,
                sleep: @escaping @Sendable (TimeInterval) async -> Void = { await waitForInboxWindow($0) },
                lifecycle: SystemLifecycleModel? = nil) {
        self.appModel = appModel
        self.inbox = inbox
        self.window = window
        self.sleep = sleep
        self.observedLifecycle = lifecycle
        // The views watch this model; the inbox's query (the space shown) is the inbox's.
        subscription = inbox.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() }
        lockSubscription = NotificationCenter.default
            .publisher(for: SystemLifecycleModel.didLockNotification)
            .sink { [weak self] notification in
                self?.observedLifecycle = notification.object as? SystemLifecycleModel
                self?.isEditing = false
            }
        appModel.onConnect { [weak self] _ in self?.requestRead(waiting: false) }
        appModel.onChange { [weak self] change in self?.handle(change) }
        // Built after the engine was greeted: its greeting is gone, so read now.
        if appModel.client != nil { requestRead(waiting: false) }
    }

    // MARK: - Choosing a space

    /// Shows a space's chats. The place filters (Archived, Low priority, Hidden, Requests, Reminders, Send later)
    /// go, since the space is the place; Unread, DMs and the others stay.
    public func select(_ spaceID: String) {
        guard !isLocked else { return }
        applySpace(spaceID)
    }

    private func applySpace(_ spaceID: String) {
        var query = inbox.query
        query.space = spaceID
        query.filters.subtract(Self.placeFilters)
        inbox.query = query
    }

    /// ⌘1–⌘9: the nth space on the bar. Past the last one, nothing happens.
    public func selectNumber(_ n: Int) {
        guard !isLocked else { return }
        let bar = visible
        guard n >= 1, n <= bar.count else { return }
        select(bar[n - 1].spaceID)
    }

    /// ⌘⇧]: the next space on the bar, and after the last the first. From a hidden space, the first.
    public func selectNextAccount() {
        guard !isLocked else { return }
        move(by: 1)
    }

    /// ⌘⇧[: the previous space on the bar, and before the first the last. From a hidden space, the last.
    public func selectPreviousAccount() {
        guard !isLocked else { return }
        move(by: -1)
    }

    private func move(by step: Int) {
        let bar = visible
        guard !bar.isEmpty else { return }
        let target: Int
        if let current = bar.firstIndex(where: { $0.spaceID == inbox.query.space }) {
            target = (current + step + bar.count) % bar.count
        } else {
            target = step > 0 ? 0 : bar.count - 1
        }
        select(bar[target].spaceID)
    }

    // MARK: - Changing the bar

    /// Saves the bar's order and what is hidden. The toast says so; a layout the engine refuses says why instead.
    public func saveLayout(order: [String], hidden: [String]) async {
        guard !isLocked else { return }
        guard let client = appModel.client else { return }
        do {
            let _: Empty = try await client.call("spaces.setLayout", SpaceLayoutParams(order: order, hidden: hidden))
            inbox.announce(String(localized: "Sidebar updated"))
        } catch {
            inbox.report(error)
        }
        requestRead(waiting: false)
    }

    /// Mutes or unmutes an account's or a label's chats. A built-in space has no such setting.
    public func setMuted(_ spaceID: String, _ muted: Bool) async {
        guard !isLocked else { return }
        await update(SpaceUpdateParams(spaceID: spaceID, muted: muted))
    }

    /// Which of an account's or a label's chats also show in the inbox: "all", "dms" or "none". Anything else is
    /// not asked of the engine.
    public func setShowInInbox(_ spaceID: String, _ value: String) async {
        guard !isLocked else { return }
        let value = ShowInInbox(rawValue: value)
        guard ShowInInbox.settable.contains(value) else { return }
        await update(SpaceUpdateParams(spaceID: spaceID, showInInbox: value))
    }

    private func update(_ params: SpaceUpdateParams) async {
        guard let client = appModel.client else { return }
        do {
            let _: Empty = try await client.call("spaces.update", params)
        } catch {
            inbox.report(error)
        }
        requestRead(waiting: false)
    }

    // MARK: - Keeping the bar right

    /// Counts move with chats, messages and reads and reminders, with a status change (Delete for Me takes an unread
    /// message away; a refused unsend brings one back) and with scheduled messages (the Send Later space); the bar
    /// itself moves with a `spaces` change. Typing, a receipt and a bridge's state change neither.
    func handle(_ change: Change) {
        switch change {
        case .spaces, .room, .event, .read, .reminder, .status, .scheduled:
            requestRead(waiting: true)
        case .resync:
            requestRead(waiting: false)
        case .typing, .bridge, .receipt:
            break
        }
    }

    /// Asks for the bar to be read. `waiting`: gather changes for the window first.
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

    private func readUntilQuiet() async {
        readInFlight = true
        repeat {
            readAgain = false
            await read()
        } while readAgain
        readInFlight = false
        reading = nil
    }

    private func read() async {
        guard let client = appModel.client else { return }
        guard let result: SpacesResult = try? await client.call("spaces.list", Empty()),
              client === appModel.client else { return }
        if spaces != result.spaces { spaces = result.spaces }
        // The space shown is gone (its label was deleted): the inbox is what is left to show.
        if !result.spaces.isEmpty, !result.spaces.contains(where: { $0.spaceID == inbox.query.space }) {
            applySpace("inbox")
        }
    }

    /// Populates `spaces` directly for deterministic tests without an engine.
    public func setSpacesForTesting(_ spaces: [Space]) {
        self.spaces = spaces
    }
}

/// The Edit Spaces list while the person drags it: the spaces in the bar's order, then the "Hidden" divider, then
/// the hidden ones. Dragging an entry below the divider hides it; above, shows it. The inbox stays first and is
/// never hidden, whatever is dropped where.
public struct SpacesLayoutDraft: Equatable, Sendable {
    public enum Entry: Hashable, Sendable {
        case space(String)
        case divider
    }

    public private(set) var entries: [Entry]

    public init(spaces: [Space]) {
        let ids = spaces.map(\.spaceID)
        let hidden = spaces.filter { $0.hidden && $0.spaceID != "inbox" }.map(\.spaceID)
        let shown = ids.filter { !hidden.contains($0) }
        entries = shown.map(Entry.space) + [.divider] + hidden.map(Entry.space)
        normalize()
    }

    /// Every space, in order: spaces.setLayout's `order`.
    public var order: [String] {
        entries.compactMap { if case let .space(id) = $0 { id } else { nil } }
    }

    /// The spaces below the divider: spaces.setLayout's `hidden`.
    public var hidden: [String] {
        guard let divider = entries.firstIndex(of: .divider) else { return [] }
        return entries[(divider + 1)...].compactMap { if case let .space(id) = $0 { id } else { nil } }
    }

    public func isHidden(_ id: String) -> Bool { hidden.contains(id) }

    /// A drag, as a list's onMove gives it.
    public mutating func move(fromOffsets source: IndexSet, toOffset destination: Int) {
        let moving = source.sorted().map { entries[$0] }
        var kept = entries.enumerated().filter { !source.contains($0.offset) }.map(\.element)
        let insertAt = destination - source.filter { $0 < destination }.count
        kept.insert(contentsOf: moving, at: min(max(insertAt, 0), kept.count))
        entries = kept
        normalize()
    }

    /// The eye button: a space goes to the end of the bar (shown) or the top of the hidden ones.
    public mutating func setHidden(_ id: String, _ hide: Bool) {
        guard id != "inbox", let index = entries.firstIndex(of: .space(id)) else { return }
        entries.remove(at: index)
        let divider = entries.firstIndex(of: .divider) ?? entries.endIndex
        entries.insert(.space(id), at: hide ? divider + 1 : divider)
        normalize()
    }

    /// The inbox first, one divider, the inbox above it.
    private mutating func normalize() {
        let hasInbox = entries.contains(.space("inbox"))
        entries.removeAll { $0 == .space("inbox") }
        if !entries.contains(.divider) { entries.append(.divider) }
        if hasInbox { entries.insert(.space("inbox"), at: 0) }
    }
}
