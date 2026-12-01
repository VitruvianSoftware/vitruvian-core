// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Combine
import Foundation

/// When a label's chats may make a noise: "Active hours" (days, from and to times) and "Away", with whether an @-mention
/// still gets through while the label is quiet.
///
/// Local to this Mac. The engine and the networks are not told, and a quiet label's chats still arrive, still count
/// unread in the inbox and still show: only the notification and its sound are held back.
public struct LabelSchedule: Codable, Equatable, Sendable {
    /// Whether the active hours below apply.
    public var activeHoursEnabled = false
    /// The days the label is active, as `Calendar` numbers them (1 is Sunday). Monday to Friday to start.
    public var days: Set<Int> = [2, 3, 4, 5, 6]
    /// From and to, in minutes after midnight. A "to" before the "from" runs past midnight into the next day; equal
    /// ones are the whole day.
    public var fromMinutes = 9 * 60
    public var toMinutes = 17 * 60
    /// Away: quiet whatever the hours say.
    public var away = false
    /// While quiet, a message that mentions me still notifies.
    public var mentionsNotifyWhileAway = true

    public init() {}

    /// Nothing is set: the schedule is the same as having none.
    public var isUnused: Bool { !away && !activeHoursEnabled }

    /// Whether the label is quiet at `now`: away, or active hours that don't include now.
    public func isQuiet(at now: Date, calendar: Calendar = .current) -> Bool {
        if away { return true }
        guard activeHoursEnabled else { return false }
        return !isWithinActiveHours(at: now, calendar: calendar)
    }

    public func isWithinActiveHours(at now: Date, calendar: Calendar = .current) -> Bool {
        let weekday = calendar.component(.weekday, from: now)
        let minutes = calendar.component(.hour, from: now) * 60 + calendar.component(.minute, from: now)
        if fromMinutes == toMinutes { return days.contains(weekday) }
        if fromMinutes < toMinutes {
            return days.contains(weekday) && minutes >= fromMinutes && minutes < toMinutes
        }
        // Past midnight: the part after "from" belongs to this day, the part before "to" to yesterday's.
        let yesterday = weekday == 1 ? 7 : weekday - 1
        return (days.contains(weekday) && minutes >= fromMinutes) || (days.contains(yesterday) && minutes < toMinutes)
    }
}

/// Every label's schedule, kept in UserDefaults.
public final class LabelSchedules: ObservableObject {
    @Published public private(set) var schedules: [Int64: LabelSchedule] = [:]

    private let defaults: UserDefaults?
    private let key: String

    /// - Parameter defaults: where they are kept; nil keeps them in memory only.
    public init(defaults: UserDefaults? = nil, key: String = InboxPreferences.key("labelSchedules")) {
        self.defaults = defaults
        self.key = key
        guard let data = defaults?.data(forKey: key),
              let saved = try? JSONDecoder().decode([String: LabelSchedule].self, from: data)
        else { return }
        for (id, schedule) in saved { if let labelID = Int64(id) { schedules[labelID] = schedule } }
    }

    private func save() {
        guard let defaults else { return }
        var saved: [String: LabelSchedule] = [:]
        for (id, schedule) in schedules { saved[String(id)] = schedule }
        if let data = try? JSONEncoder().encode(saved) { defaults.set(data, forKey: key) }
    }

    /// The label's schedule; the unused one for a label that has none.
    public func schedule(for labelID: Int64) -> LabelSchedule { schedules[labelID] ?? LabelSchedule() }

    public func set(_ schedule: LabelSchedule, for labelID: Int64) {
        if schedule.isUnused && schedule == LabelSchedule() {
            guard schedules.removeValue(forKey: labelID) != nil else { return }
        } else {
            guard schedules[labelID] != schedule else { return }
            schedules[labelID] = schedule
        }
        save()
    }

    /// The labels that are quiet at `now`.
    public func quietLabelIDs(at now: Date, calendar: Calendar = .current) -> Set<Int64> {
        Set(schedules.filter { $0.value.isQuiet(at: now, calendar: calendar) }.keys)
    }

    public func isQuiet(_ labelID: Int64, at now: Date, calendar: Calendar = .current) -> Bool {
        schedule(for: labelID).isQuiet(at: now, calendar: calendar)
    }

    /// Whether the schedules keep `room` from notifying at `now`: one of its labels is quiet, and the message is not an
    /// @-mention that label lets through. As a label mutes a chat, any one quiet label is enough, and a mention gets
    /// through only when every quiet label of the chat lets mentions through.
    public func silences(room: InboxRow, mentionsMe: Bool, at now: Date, calendar: Calendar = .current) -> Bool {
        for labelID in room.labels {
            guard let schedule = schedules[labelID], schedule.isQuiet(at: now, calendar: calendar) else { continue }
            if mentionsMe, schedule.mentionsNotifyWhileAway { continue }
            return true
        }
        return false
    }
}

/// Who "me" is in a chat, for a mention: the engine's own user (`@me`), and the account's own ghost on its network, which
/// is how a bridge writes a mention of me (Google Chat's `@gchat_<gaia id>:courier.local`; any bridge's
/// `@<network>_<account id>:courier.local`, the account ID the bridge keeps (`Login.accountID`) encoded as the engine
/// encodes a ghost's user ID).
public enum OwnMentionIDs {
    /// The user IDs a mention of me may carry in `room`: for every login of the room's network (just the room's own
    /// account when the row names it).
    public static func userIDs(for room: InboxRow, accounts: [Account]) -> Set<String> {
        var ids: Set<String> = [Timeline.meUserID]
        guard !room.network.isEmpty else { return ids }
        let logins = accounts.filter { $0.network == room.network }.flatMap(\.logins)
        let named = room.loginName.trimmingCharacters(in: .whitespacesAndNewlines)
        let mine = named.isEmpty ? logins
            : logins.filter { $0.accountID == named || $0.remoteName == named }
        for login in (mine.isEmpty ? logins : mine) where !login.accountID.isEmpty {
            ids.insert(ghostUserID(network: room.network, accountID: login.accountID))
        }
        return ids
    }

    /// `@<network>_<encoded id>:courier.local`: the engine's ghost user ID (ids.GhostMXID).
    public static func ghostUserID(network: String, accountID: String) -> String {
        "@" + network + "_" + encodeLocalpart(accountID) + ":courier.local"
    }

    /// Matrix's localpart encoding: lower-case letters, digits and `.-/=` stay; an upper-case letter is `_` and its
    /// lower case; `_` is `__`; any other byte is `=` and its hex.
    static func encodeLocalpart(_ text: String) -> String {
        var out = ""
        for byte in text.utf8 {
            switch byte {
            case UInt8(ascii: "a") ... UInt8(ascii: "z"), UInt8(ascii: "0") ... UInt8(ascii: "9"),
                 UInt8(ascii: "."), UInt8(ascii: "-"), UInt8(ascii: "/"), UInt8(ascii: "="):
                out.append(Character(UnicodeScalar(byte)))
            case UInt8(ascii: "A") ... UInt8(ascii: "Z"):
                out.append("_")
                out.append(Character(UnicodeScalar(byte + 32)))
            case UInt8(ascii: "_"):
                out.append("__")
            default:
                out += "=" + String(format: "%02x", byte)
            }
        }
        return out
    }
}

extension NotificationPolicy {
    /// Whether `event` is an @-mention of me: its `m.mentions` names the whole room, or one of `ownIDs` (see
    /// `OwnMentionIDs`). The engine counts a chat's unread mentions the same way (`InboxRow.unreadMentions`).
    public static func mentionsMe(_ event: Event, ownIDs: Set<String> = [Timeline.meUserID]) -> Bool {
        guard let mentions = event.content["m.mentions"] else { return false }
        if case .bool(true)? = mentions["room"] { return true }
        if case let .array(users)? = mentions["user_ids"] {
            return users.contains { $0.stringValue.map(ownIDs.contains) ?? false }
        }
        return false
    }
}
