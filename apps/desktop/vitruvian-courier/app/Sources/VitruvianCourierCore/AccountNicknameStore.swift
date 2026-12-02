// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Combine
import Foundation

/// The names a person gives their accounts ("Work Slack", "Mum's phone"), kept on this Mac only. A nickname replaces what
/// the account is called by the network (its phone number, a workspace's name) wherever an account is named: the inbox's
/// account tags and tooltips, Settings, the new-chat chips and the command bar. It is never sent to the engine or a network.
///
/// An account is a network and the account's ID on it (`Login.accountID`), the same pair everything else keys accounts by.
///
/// Read from anywhere (the new-chat sheet's lookups are computed off the main actor), changed from the main actor only.
public final class AccountNicknameStore: ObservableObject, @unchecked Sendable {
    public static let defaultsKey = "courier.accounts.nicknames"

    private nonisolated(unsafe) static var replacement: AccountNicknameStore?
    private static let appStore = AccountNicknameStore(defaults: .standard)
    /// The app's store.
    public static var shared: AccountNicknameStore { replacement ?? appStore }

    /// Makes `store` what `shared` returns (nil puts the app's own back). For tests.
    public static func useSharedStoreForTesting(_ store: AccountNicknameStore?) { replacement = store }

    /// The longest nickname kept; a longer one is cut.
    public static let maxLength = 40

    /// Every nickname, by account. Views watching the store redraw when one changes.
    @Published public private(set) var nicknames: [String: String]
    private let defaults: UserDefaults
    private let lock = NSLock()
    private var mirror: [String: String]

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        let saved = (defaults.dictionary(forKey: Self.defaultsKey) as? [String: String]) ?? [:]
        nicknames = saved
        mirror = saved
    }

    static func key(network: String, accountID: String) -> String { network + "\t" + accountID }

    /// The nickname of the account, nil when it has none.
    public func nickname(network: String, accountID: String) -> String? {
        lock.lock()
        defer { lock.unlock() }
        return mirror[Self.key(network: network, accountID: accountID)]
    }

    /// Gives the account a nickname. An empty one (or only spaces) takes the nickname away.
    public func setNickname(_ nickname: String, network: String, accountID: String) {
        let trimmed = String(nickname.trimmingCharacters(in: .whitespacesAndNewlines).prefix(Self.maxLength))
        var next = mirror
        if trimmed.isEmpty {
            next[Self.key(network: network, accountID: accountID)] = nil
        } else {
            next[Self.key(network: network, accountID: accountID)] = trimmed
        }
        guard next != mirror else { return }
        lock.lock()
        mirror = next
        lock.unlock()
        nicknames = next
        defaults.set(next, forKey: Self.defaultsKey)
    }

    /// What the account is called: its nickname, else `fallback` (what the network calls it).
    public func label(network: String, accountID: String, fallback: String) -> String {
        nickname(network: network, accountID: accountID) ?? fallback
    }

    /// The label for the account of `network` that the network calls `networkName` (a chat row's `loginName`, which is an
    /// account's name rather than its ID): the nickname of the matching account in `accounts`, else `networkName` itself.
    public func label(network: String, networkName: String, accounts: [Account]) -> String {
        guard !networkName.isEmpty,
              let login = accounts.first(where: { $0.network == network })?.logins.first(where: {
                  $0.remoteName == networkName || $0.accountID == networkName
              })
        else { return networkName }
        return label(network: network, accountID: login.accountID, fallback: networkName)
    }
}
