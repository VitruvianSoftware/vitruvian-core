// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// "Ana has notifications silenced": the other person in a one-to-one chat is in Do Not Disturb (Slack's), so a message
/// to them will arrive without a sound. There is no "Notify Anyway": no network the app reads this from has one.
public struct SilencedNotice: Equatable, Sendable {
    public let name: String
    /// When their silence ends, if the network said.
    public let until: Date?

    public init(name: String, until: Date? = nil) {
        self.name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        self.until = until
    }

    /// The line above the composer.
    public var text: String {
        name.isEmpty ? String(localized: "They have notifications silenced")
            : String(localized: "\(name) has notifications silenced")
    }
}
