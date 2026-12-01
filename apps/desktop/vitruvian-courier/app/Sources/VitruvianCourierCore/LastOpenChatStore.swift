// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// The chat a window had open when the app last closed, so the app opens it again. One chat per window, kept in
/// `UserDefaults` on this Mac under the window's key (the main window's is "main"). A window that had no chat open keeps
/// none, and then opens on its inbox as before.
public struct LastOpenChatStore {
    public static let mainWindowKey = "main"
    static func defaultsKey(_ window: String) -> String { "courier.window.\(window).lastOpenChat" }

    private let defaults: UserDefaults
    private let window: String

    public init(defaults: UserDefaults = .standard, window: String = LastOpenChatStore.mainWindowKey) {
        self.defaults = defaults
        self.window = window
    }

    /// The chat to open again; nil when the window had none.
    public func load() -> String? {
        guard let id = defaults.string(forKey: Self.defaultsKey(window)), !id.isEmpty else { return nil }
        return id
    }

    /// Remembers `roomID` as the open chat, or (nil) that none is open.
    public func save(_ roomID: String?) {
        if let roomID, !roomID.isEmpty {
            defaults.set(roomID, forKey: Self.defaultsKey(window))
        } else {
            defaults.removeObject(forKey: Self.defaultsKey(window))
        }
    }
}
