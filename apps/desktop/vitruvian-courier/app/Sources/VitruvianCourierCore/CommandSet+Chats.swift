// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// Command bar entries for a chat's own name and photo, for messaging yourself, and for following threads.
extension CommandSet {
    /// Rename for Me… and Change Photo for Me…: the open chat's name and photo on this Mac only (the sheet's Just for Me).
    @MainActor
    static func localOverrideCommands(conversation: ConversationModel?, hasOpenRoom: @escaping @MainActor () -> Bool)
        -> [CourierCommand] {
        [
            CourierCommand(
                id: "chat.renameForMe",
                title: String(localized: "Rename for Me…"),
                subtitle: String(localized: "Only on this Mac"),
                category: .chat,
                keywords: ["rename", "name", "nickname", "local", "just for me"],
                icon: "pencil",
                shortcut: nil,
                isEnabled: hasOpenRoom
            ) {
                guard let conversation else { return }
                Task { await conversation.beginEditChat(scope: .justForMe) }
            },
            CourierCommand(
                id: "chat.changePhotoForMe",
                title: String(localized: "Change Photo for Me…"),
                subtitle: String(localized: "Only on this Mac"),
                category: .chat,
                keywords: ["photo", "picture", "avatar", "image", "local", "just for me"],
                icon: "person.crop.circle",
                shortcut: nil,
                isEnabled: hasOpenRoom
            ) {
                guard let conversation else { return }
                Task { await conversation.beginEditChat(scope: .justForMe, choosingPhoto: true) }
            },
        ]
    }

    /// "Message yourself on <Network>" for each connected account whose network has a chat with yourself (`SelfChat`).
    /// With two accounts on one network, each says which (by its nickname, else its name on the network).
    @MainActor
    public static func messageYourself(_ inbox: InboxModel) -> [CourierCommand] {
        SelfChat.targets(accounts: inbox.accounts).map { target in
            let account = target.needsAccountName
                ? AccountNicknameStore.shared.label(network: target.network, accountID: target.accountID,
                                                    fallback: target.remoteName)
                : ""
            let title = account.isEmpty
                ? String(localized: "Message yourself on \(target.displayName)")
                : String(localized: "Message yourself on \(target.displayName) (\(account))")
            return CourierCommand(
                id: target.id,
                title: title,
                subtitle: SelfChat.chatKind(network: target.network),
                category: .chat,
                keywords: ["message yourself", "note to self", "saved messages", "self", "me", "myself",
                           target.displayName],
                icon: "person.fill.questionmark",
                shortcut: nil,
                isEnabled: { !inbox.isLocked }
            ) {
                Task { await inbox.messageYourself(target) }
            }
        }
    }

    /// Follow Thread / Unfollow Thread for the thread the pane shows, and Follow All Threads for the open chat.
    @MainActor
    static func threadFollowCommands(conversation: ConversationModel?) -> [CourierCommand] {
        let followingOpenThread: @MainActor () -> Bool? = {
            guard let conversation, let root = conversation.thread.rootID else { return nil }
            return conversation.isFollowingThread(root)
        }
        return [
            CourierCommand(
                id: "thread.follow",
                title: followingOpenThread() == true ? String(localized: "Unfollow Thread") : String(localized: "Follow Thread"),
                category: .chat,
                keywords: ["follow", "unfollow", "thread", "replies", "notify"],
                icon: "bell.badge",
                shortcut: nil,
                isEnabled: { followingOpenThread() != nil }
            ) {
                guard let conversation, let root = conversation.thread.rootID,
                      let following = conversation.isFollowingThread(root) else { return }
                conversation.setFollowingThread(root, to: !following)
            },
            CourierCommand(
                id: "chat.followAllThreads",
                title: conversation?.followsAllThreads == true
                    ? String(localized: "Unfollow All Threads") : String(localized: "Follow All Threads"),
                category: .chat,
                keywords: ["follow", "threads", "all", "replies", "notify"],
                icon: "bell.badge",
                shortcut: nil,
                isEnabled: { conversation?.followsAllThreads != nil }
            ) {
                guard let conversation, let following = conversation.followsAllThreads else { return }
                conversation.setFollowingAllThreads(!following)
            },
        ]
    }
}
