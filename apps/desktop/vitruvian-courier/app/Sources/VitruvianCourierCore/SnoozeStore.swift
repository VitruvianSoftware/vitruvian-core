// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Combine
import Foundation

/// A chat that is snoozed: out of the inbox, and quiet, until `until`.
public struct SnoozedChat: Codable, Equatable, Identifiable, Sendable {
    public var id: String { roomID }
    public let roomID: String
    /// When it comes back.
    public var until: Date
    public let snoozedAt: Date
    /// The chat as the inbox last saw it, so the Snoozed view can list it without asking the engine, and the Dock
    /// badge can leave out what it would have counted.
    public var row: InboxRow

    public init(roomID: String, until: Date, snoozedAt: Date, row: InboxRow) {
        self.roomID = roomID
        self.until = until
        self.snoozedAt = snoozedAt
        self.row = row
    }
}

/// Which chats are snoozed on this Mac, and which have just come back.
///
/// Snoozing is Vitruvian Courier's own: the engine and the networks are not told. A snoozed chat leaves every list but
/// the Snoozed one and makes no notification and no badge. A new message in it changes nothing: it stays snoozed. When
/// the time comes it is marked unread and put at the top of the inbox until it is looked at, with a notification.
/// Kept in UserDefaults, so a snooze survives a restart (and one that came due while Vitruvian Courier was closed is
/// told at the next launch).
public final class SnoozeStore: ObservableObject {
    /// The pseudo-space the Snoozed view is.
    public static let spaceID = "snoozed"

    /// The snoozed chats, by chat.
    @Published public private(set) var snoozed: [String: SnoozedChat] = [:]
    /// The chats that came back from snooze and haven't been looked at, and when they came back.
    @Published public private(set) var returned: [String: Date] = [:]
    /// Chats that were just snoozed: the notifications for them come down.
    public let didSnooze = PassthroughSubject<[String], Never>()

    private struct Saved: Codable {
        var snoozed: [SnoozedChat]
        var returned: [String: Date]
    }

    private let defaults: UserDefaults?
    private let key: String

    /// - Parameter defaults: where it is kept; nil keeps it in memory only (tests, and models with no store of their own).
    public init(defaults: UserDefaults? = nil, key: String = InboxPreferences.key("snoozed")) {
        self.defaults = defaults
        self.key = key
        guard let data = defaults?.data(forKey: key), let saved = try? JSONDecoder().decode(Saved.self, from: data) else {
            return
        }
        snoozed = Dictionary(saved.snoozed.map { ($0.roomID, $0) }, uniquingKeysWith: { first, _ in first })
        returned = saved.returned
    }

    private func save() {
        guard let defaults else { return }
        let saved = Saved(snoozed: Array(snoozed.values).sorted { $0.roomID < $1.roomID }, returned: returned)
        if let data = try? JSONEncoder().encode(saved) { defaults.set(data, forKey: key) }
    }

    // MARK: - Asking

    public var isEmpty: Bool { snoozed.isEmpty }
    public var count: Int { snoozed.count }

    public func isSnoozed(_ roomID: String) -> Bool { snoozed[roomID] != nil }

    /// The snoozed chats, the ones that come back first.
    public var ordered: [SnoozedChat] {
        snoozed.values.sorted { ($0.until, $0.roomID) < ($1.until, $1.roomID) }
    }

    /// When the next one comes back; nil with none snoozed.
    public var nextDue: Date? { snoozed.values.map(\.until).min() }

    /// The snoozed chats with something unread.
    public var unreadCount: Int {
        snoozed.values.filter { $0.row.unread > 0 || $0.row.markedUnread }.count
    }

    /// The snoozed chats that `space` would have counted unread: those the engine counts in it, with something unread,
    /// and when `attentionOnly` not muted. The one count the Dock, the menu bar and the space bar all take off.
    /// - Parameter spaces: every space, for the Show in Inbox settings of a chat's account and labels.
    public func unreadCount(in space: Space, among spaces: [Space] = [], attentionOnly: Bool) -> Int {
        snoozed.values.filter { entry in
            let row = entry.row
            guard Self.engineCounts(row, in: space, among: spaces), row.unread > 0 || row.markedUnread else { return false }
            return !attentionOnly || (!row.muted && row.mutedBy == .none)
        }.count
    }

    /// Whether the engine counts a chat in a space: the rules of spaceCountsSQL (engine/internal/store/spaces.go).
    /// - The inbox: the chat's place is the inbox (not hidden, a request, low priority or archived: placeSQL, in that
    ///   order of precedence), and its account and every label allow it there (Show in Inbox: shownInInboxSQL).
    /// - An account's space, a label's space: the place is the inbox, whatever Show in Inbox says (scopedPlaceRule).
    /// - Any other built-in space: none here (a snoozed chat is not taken off Archive, Requests and the rest).
    /// A sub-account's own Show in Inbox setting isn't known to the app, so it isn't applied.
    static func engineCounts(_ row: InboxRow, in space: Space, among spaces: [Space]) -> Bool {
        guard !row.hidden, !row.request, !row.lowPriority, !row.archived else { return false }
        switch space.kind {
        case .account: return row.network == space.network
        case .label: return row.labels.contains(space.labelID)
        default:
            guard space.spaceID == "inbox" else { return false }
            let account = spaces.first { $0.kind == .account && $0.network == row.network }
            guard allows(account?.showInInbox, direct: row.isDirect) else { return false }
            return row.labels.allSatisfy { id in
                allows(spaces.first { $0.kind == .label && $0.labelID == id }?.showInInbox, direct: row.isDirect)
            }
        }
    }

    /// showAllowsSQL: all lets a chat in, dms only a one-to-one chat, none never. No setting is all.
    private static func allows(_ setting: ShowInInbox?, direct: Bool) -> Bool {
        guard let setting else { return true }
        if setting == ShowInInbox.none { return false }
        if setting == ShowInInbox.dms { return direct }
        return true
    }

    /// The snoozed chats the Dock badge would have counted: unread, and not muted.
    public var attentionCount: Int {
        snoozed.values.filter {
            ($0.row.unread > 0 || $0.row.markedUnread) && !$0.row.muted && $0.row.mutedBy == .none
        }.count
    }

    /// What a chat's row says under its name: when it comes back, or that it did. Nil for any other chat.
    public func hint(for roomID: String, calendar: Calendar = .current, locale: Locale = .current) -> String? {
        if let entry = snoozed[roomID] {
            let time = TimePhrase.describe(entry.until, now: Date(), calendar: calendar, locale: locale)
            return String(localized: "Snoozed until \(time)")
        }
        if returned[roomID] != nil { return String(localized: "Back from snooze") }
        return nil
    }

    // MARK: - Changing

    /// Snoozes the chats until `until`. A chat already snoozed has its time changed.
    public func snooze(_ rows: [InboxRow], until: Date, now: Date = Date()) {
        guard !rows.isEmpty else { return }
        for row in rows {
            snoozed[row.roomID] = SnoozedChat(roomID: row.roomID, until: until,
                                              snoozedAt: snoozed[row.roomID]?.snoozedAt ?? now, row: row)
            returned.removeValue(forKey: row.roomID)
        }
        save()
        didSnooze.send(rows.map(\.roomID))
    }

    /// Ends the snooze of these chats, with no notification and no unread mark; returns the entries it ended.
    @discardableResult
    public func unsnooze(_ roomIDs: [String]) -> [SnoozedChat] {
        let ended = roomIDs.compactMap { snoozed.removeValue(forKey: $0) }
        if !ended.isEmpty { save() }
        return ended
    }

    /// Ends the snoozes that are due at `now`: those chats are now "back from snooze" until they are looked at.
    public func expire(now: Date) -> [SnoozedChat] {
        let due = ordered.filter { $0.until <= now }
        guard !due.isEmpty else { return [] }
        for entry in due {
            snoozed.removeValue(forKey: entry.roomID)
            returned[entry.roomID] = now
        }
        save()
        return due
    }

    /// Keeps the picture of a snoozed chat current with the row the engine gave.
    public func refresh(_ row: InboxRow) {
        guard var entry = snoozed[row.roomID], entry.row != row else { return }
        entry.row = row
        snoozed[row.roomID] = entry
        save()
    }

    /// The chat was looked at (opened or read): it is no longer "back from snooze".
    public func markSeen(_ roomID: String) {
        guard returned.removeValue(forKey: roomID) != nil else { return }
        save()
    }

    /// Forgets a chat that is gone.
    public func forget(_ roomID: String) {
        let hadSnooze = snoozed.removeValue(forKey: roomID) != nil
        let hadReturn = returned.removeValue(forKey: roomID) != nil
        if hadSnooze || hadReturn { save() }
    }
}

/// The times Snooze offers beside the typed one: an hour, this evening, tomorrow morning, next week.
public enum SnoozePresets {
    public static func presets(now: Date, calendar: Calendar) -> [(title: String, date: Date)] {
        let items: [(title: String, suggestion: String)] = [
            (String(localized: "In an Hour"), "In an Hour"),
            (String(localized: "This Evening"), "This Evening"),
            (String(localized: "Tomorrow Morning"), "Tomorrow"),
            (String(localized: "Next Week"), "Next Week"),
        ]
        return items.compactMap { item in
            ReminderPresets.resolveDate(for: item.suggestion, now: now, calendar: calendar).map { (item.title, $0) }
        }
    }
}
