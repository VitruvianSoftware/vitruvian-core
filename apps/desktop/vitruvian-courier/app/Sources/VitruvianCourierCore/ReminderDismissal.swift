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

    public static var detail: String {
        String(localized: "The chats stay where they are. You can undo this.")
    }

    /// The Reminders view is the place shown: its space, or the filter in any other.
    public static func isShowingReminders(_ query: InboxQuery) -> Bool {
        query.space == "reminders" || query.filters.contains(.reminders)
    }
}
