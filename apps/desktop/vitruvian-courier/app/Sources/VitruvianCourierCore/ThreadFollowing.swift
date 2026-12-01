// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// What following a thread needs to know about a message.
public enum ThreadFollowing {
    /// The message mentions me, by name or as @room (`m.mentions`): it reaches me through a thread I don't follow.
    public static func mentionsMe(_ event: Event, me: String) -> Bool {
        guard let mentions = event.content["m.mentions"] else { return false }
        if mentions["room"] == .bool(true) { return true }
        if case let .array(users)? = mentions["user_ids"] {
            return users.contains { $0.stringValue == me }
        }
        return false
    }

    /// The thread the message is in (a reply that stays in its thread: its root), or, for a message that starts one, nil.
    /// Wrapper so views and models name one thing.
    public static func root(of event: Event) -> String? { Timeline.threadRoot(of: event) }
}
