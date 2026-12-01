// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// What Dismiss All Reminders asks before it clears every reminder.
public enum ReminderDismissal {
    /// "Dismiss 6 reminders?"; with no count (the engine couldn't say), "Dismiss all reminders?".
    public static func question(count: Int?) -> String {
        switch count {
        case 1?: String(localized: "Dismiss 1 reminder?")
        case let count?: String(localized: "Dismiss \(count) reminders?")
        case nil: String(localized: "Dismiss all reminders?")
        }
    }

    /// The line under the question. When some reminders have already gone off it says so: Undo can't set those again.
    public static func detail(fired: Int = 0) -> String {
        let base = String(localized: "The chats stay where they are. You can undo this.")
        switch fired {
        case 0: return base
        case 1: return String(localized: "1 has already gone off. Undo won’t set that one again.") + " " + base
        default: return String(localized: "\(fired) have already gone off. Undo won’t set those again.") + " " + base
        }
    }

    /// How many of these chats have a reminder that already went off.
    public static func firedCount(_ rows: [InboxRow]) -> Int {
        rows.filter { $0.reminder?.fired == true }.count
    }

    /// The toast after Dismiss All: "Dismissed 6 reminders", and when some had already gone off, how many.
    public static func dismissedMessage(total: Int, fired: Int) -> String {
        let base = total == 1 ? String(localized: "Dismissed 1 reminder") : String(localized: "Dismissed \(total) reminders")
        guard fired > 0, fired <= total else { return base }
        let note = fired == 1 ? String(localized: "1 had already gone off") : String(localized: "\(fired) had already gone off")
        return base + " (" + note + ")"
    }

    /// The toast after Undo: how many came back.
    public static func restoredMessage(count: Int) -> String {
        count == 1 ? String(localized: "Restored 1 reminder") : String(localized: "Restored \(count) reminders")
    }

    /// The Reminders view is the place shown: its space, or the filter in any other.
    public static func isShowingReminders(_ query: InboxQuery) -> Bool {
        query.space == "reminders" || query.filters.contains(.reminders)
    }
}
