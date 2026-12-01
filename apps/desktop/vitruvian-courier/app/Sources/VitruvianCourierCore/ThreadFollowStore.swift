// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Combine
import Foundation

/// Which threads a person follows. A followed thread notifies on each new reply and shows in the chat's "New replies in
/// N threads" line; a thread that isn't followed does neither, unless a reply mentions the person.
///
/// A thread is followed when the person followed it by hand (Follow Thread), when they wrote in it or started it
/// (`autoFollow`), or when they follow all of its chat's threads (`followAll`) and haven't unfollowed it by hand.
/// Everything is kept in `UserDefaults` on this Mac and nothing is sent to the engine or a network.
@MainActor
public final class ThreadFollowStore: ObservableObject {
    /// The store the app's models read. Nil until the app installs one, and then every thread behaves as it did before
    /// follows existed (all thread replies notify, the chat's line lists every unread thread): tests that don't ask
    /// for follows never see them.
    public private(set) static var installed: ThreadFollowStore?

    public static func install(_ store: ThreadFollowStore?) { installed = store }

    private struct Saved: Codable, Equatable {
        /// Followed roots, by chat.
        var followed: [String: [String]] = [:]
        /// Roots the person unfollowed by hand, by chat: they stay unfollowed even while the chat's `followAll` is on.
        var unfollowed: [String: [String]] = [:]
        /// Chats whose every thread is followed.
        var followAll: [String] = []
    }

    public static let defaultsKey = "courier.threads.follows"

    @Published private var saved: Saved
    private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        if let data = defaults.data(forKey: Self.defaultsKey), let decoded = try? JSONDecoder().decode(Saved.self, from: data) {
            saved = decoded
        } else {
            saved = Saved()
        }
    }

    /// A message was sent in the thread rooted at `root` (nil: not in a thread): the person follows it from now on.
    public nonisolated static func noteSent(inThread root: String?, in roomID: String) async {
        guard let root, !root.isEmpty else { return }
        await MainActor.run { installed?.autoFollow(root: root, in: roomID) }
    }

    // MARK: - Asking

    /// Whether the thread rooted at `rootID` in `roomID` is followed.
    public func isFollowing(root rootID: String, in roomID: String) -> Bool {
        if saved.unfollowed[roomID]?.contains(rootID) == true { return false }
        if saved.followed[roomID]?.contains(rootID) == true { return true }
        return saved.followAll.contains(roomID)
    }

    /// Whether every thread of `roomID` is followed (Follow All Threads is on).
    public func followsAll(in roomID: String) -> Bool {
        saved.followAll.contains(roomID)
    }

    /// Whether a thread reply makes a notification or an unread-thread line: the thread is followed, or the reply
    /// mentions the person.
    public func delivers(root rootID: String, in roomID: String, mentionsMe: Bool) -> Bool {
        mentionsMe || isFollowing(root: rootID, in: roomID)
    }

    // MARK: - Changing

    public func follow(root rootID: String, in roomID: String) {
        var next = saved
        next.unfollowed[roomID]?.removeAll { $0 == rootID }
        if next.unfollowed[roomID]?.isEmpty == true { next.unfollowed[roomID] = nil }
        var roots = next.followed[roomID] ?? []
        if !roots.contains(rootID) { roots.append(rootID) }
        next.followed[roomID] = roots
        commit(next)
    }

    public func unfollow(root rootID: String, in roomID: String) {
        var next = saved
        next.followed[roomID]?.removeAll { $0 == rootID }
        if next.followed[roomID]?.isEmpty == true { next.followed[roomID] = nil }
        var roots = next.unfollowed[roomID] ?? []
        if !roots.contains(rootID) { roots.append(rootID) }
        next.unfollowed[roomID] = roots
        commit(next)
    }

    /// The person wrote in the thread, or started it: it is followed from now on. A thread they unfollowed by hand stays
    /// unfollowed (that was a choice; Follow Thread undoes it).
    public func autoFollow(root rootID: String, in roomID: String) {
        guard saved.unfollowed[roomID]?.contains(rootID) != true else { return }
        guard !isFollowing(root: rootID, in: roomID) else { return }
        follow(root: rootID, in: roomID)
    }

    /// Follow All Threads: every thread of the chat, the ones started later too. Threads unfollowed by hand before are
    /// followed again, because the person has just asked for all of them.
    public func followAll(in roomID: String) {
        var next = saved
        if !next.followAll.contains(roomID) { next.followAll.append(roomID) }
        next.unfollowed[roomID] = nil
        commit(next)
    }

    /// Turns Follow All Threads off for the chat. The threads followed one by one, by hand or by writing in them, stay
    /// followed.
    public func unfollowAll(in roomID: String) {
        var next = saved
        next.followAll.removeAll { $0 == roomID }
        commit(next)
    }

    private func commit(_ next: Saved) {
        guard next != saved else { return }
        saved = next
        if let data = try? JSONEncoder().encode(next) {
            defaults.set(data, forKey: Self.defaultsKey)
        }
    }
}
