// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// "Message yourself": the chat a person has with themselves, on the networks that have one. Each network's bridge
/// starts it the way it starts a chat with anyone else, from the person's own ID on that network, so all the app has to
/// know is what to ask for.
///
/// Signal calls it Note to Self, Telegram Saved Messages. WhatsApp has the person's own number, and Slack a direct
/// message with yourself. Google Messages has the person's own phone number, which the bridge reports with the phone's
/// SIMs (`Login.ownNumbers`). Never found by a chat's display name. The other networks have no such chat, or their
/// bridge doesn't say who the person is, so they are left out rather than offered and failing.
public enum SelfChat {
    /// The networks that have a self chat.
    public static let networks: Set<String> = ["signal", "telegram", "whatsapp", "slack", "gmessages"]

    /// What to ask `people.resolve` for to reach the account's own chat; nil when the network has none or the account's
    /// ID or number isn't known.
    public static func identifier(network: String, login: Login) -> String? {
        switch network {
        case "signal", "telegram", "slack":
            // The account's ID on these networks is the person's own user ID.
            return login.accountID.isEmpty ? nil : login.accountID
        case "whatsapp":
            // The account is named by its phone number, "+1 555 0100".
            let digits = login.remoteName.filter(\.isNumber)
            guard login.remoteName.hasPrefix("+"), digits.count >= 7 else { return nil }
            return "+" + digits
        case "gmessages":
            return identifiers(network: network, login: login).first
        default:
            return nil
        }
    }

    /// Everything to try, in turn, to reach the account's own chat: one identifier, except for Google Messages, which
    /// has one per SIM (`Login.ownNumbers`, in international form where the engine knows the country code).
    public static func identifiers(network: String, login: Login) -> [String] {
        guard network == "gmessages" else { return identifier(network: network, login: login).map { [$0] } ?? [] }
        // As the bridge reports each SIM's number, never rewritten: the bridge and the phone read a national number in the
        // phone's own region. Only numbers too short to be one are left out.
        return login.ownNumbers.compactMap { number in
            let trimmed = number.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.filter(\.isNumber).count >= 7 ? trimmed : nil
        }
    }

    /// What the network calls the chat, for the command's second line.
    public static func chatKind(network: String) -> String? {
        switch network {
        case "signal": String(localized: "Note to Self")
        case "telegram": String(localized: "Saved Messages")
        case "whatsapp": String(localized: "Your own number")
        case "slack": String(localized: "Message to yourself")
        case "gmessages": String(localized: "Your own number")
        default: nil
        }
    }

    /// One account that can message itself.
    public struct Target: Equatable, Sendable {
        public let network: String
        public let displayName: String
        public let accountID: String
        public let remoteName: String
        public let identifier: String
        /// Every identifier to try, in turn (`identifier` first).
        public let identifiers: [String]
        /// More than one connected account is on this network, so the account is named in the command.
        public let needsAccountName: Bool

        public var id: String { "chat.messageYourself.\(network).\(accountID)" }
    }

    /// The connected accounts that have a self chat, in the engine's order.
    public static func targets(accounts: [Account]) -> [Target] {
        var out: [Target] = []
        for account in accounts where networks.contains(account.network) {
            let connected = account.logins.filter { $0.state == .connected }
            for login in connected {
                let identifiers = identifiers(network: account.network, login: login)
                guard let identifier = identifiers.first else { continue }
                out.append(Target(network: account.network, displayName: account.displayName, accountID: login.accountID,
                                  remoteName: login.remoteName, identifier: identifier, identifiers: identifiers,
                                  needsAccountName: connected.count > 1))
            }
        }
        return out
    }
}
