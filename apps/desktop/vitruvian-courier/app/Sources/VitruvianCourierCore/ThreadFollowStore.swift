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
        /// Roots looked at once and found not to be the person's (they didn't start them and haven't written in
        /// them), by chat: such a thread is known to be not followed, and isn't looked at again.
        var checked: [String: [String]] = [:]

        init() {}

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            followed = try c.decodeIfPresent([String: [String]].self, forKey: .followed) ?? [:]
            unfollowed = try c.decodeIfPresent([String: [String]].self, forKey: .unfollowed) ?? [:]
            followAll = try c.decodeIfPresent([String].self, forKey: .followAll) ?? []
            checked = try c.decodeIfPresent([String: [String]].self, forKey: .checked) ?? [:]
        }
    }

    public static let defaultsKey = "courier.threads.follows"

    @Published private var saved: Saved
    private let defaults: UserDefaults
    private let now: () -> Date
    /// Threads `settle` couldn't find out about (the engine didn't answer, or the thread is too long to read through),
    /// by chat and root, and when to try again.
    private var retryAt: [String: Date] = [:]
    /// How long after a failed attempt a thread is looked at again.
    public static let retryDelay: TimeInterval = 3600

    public init(defaults: UserDefaults = .standard, now: @escaping () -> Date = Date.init) {
        self.defaults = defaults
        self.now = now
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

    /// Nothing is known about the thread: it was never followed, unfollowed or looked at, and the chat doesn't follow
    /// everything. `settle` finds out whether the person started it or wrote in it.
    public func isUnknown(root rootID: String, in roomID: String) -> Bool {
        !saved.followAll.contains(roomID)
            && saved.followed[roomID]?.contains(rootID) != true
            && saved.unfollowed[roomID]?.contains(rootID) != true
            && saved.checked[roomID]?.contains(rootID) != true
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

    /// The thread was looked at and isn't the person's: it stays unfollowed, and isn't looked at again.
    func markChecked(root rootID: String, in roomID: String) {
        var next = saved
        var roots = next.checked[roomID] ?? []
        guard !roots.contains(rootID) else { return }
        roots.append(rootID)
        next.checked[roomID] = roots
        commit(next)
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

// MARK: - Threads that were there before follows were

extension ThreadFollowStore {
    /// Whether the person is in the thread: they started it (its root is theirs) or wrote in it (a reply of theirs).
    static func isMine(_ events: [Event]) -> Bool {
        events.contains { $0.mine || $0.sender == Timeline.meUserID }
    }

    /// How many pages of a thread are read at most to find the person in it.
    static let participationPages = 10

    /// Finds out, for a thread nothing is known about, whether it is the person's, and follows it if so: a thread
    /// started or written in before follows were kept is followed from the first reply, not from the next one the
    /// person writes. A thread that isn't theirs is remembered as such. Does nothing for a thread already known, and
    /// leaves one the engine couldn't be asked about unknown, to be asked again.
    public func settle(root rootID: String, in roomID: String, client: EngineClient) async {
        guard isUnknown(root: rootID, in: roomID) else { return }
        // One that couldn't be found out is not tried again for an hour, so a thread with many replies, or an engine
        // that isn't answering, doesn't cost up to ten reads for each reply that comes.
        let key = roomID + "\t" + rootID
        if let retry = retryAt[key], retry > now() { return }
        retryAt[key] = now().addingTimeInterval(Self.retryDelay)
        var cursor: Cursor?
        for _ in 0 ..< Self.participationPages {
            let page: EventsPage
            do {
                page = try await client.call(
                    "room.events", RoomEventsParams(roomID: roomID, thread: rootID, before: cursor, limit: 50))
            } catch {
                return
            }
            if Self.isMine(page.events) {
                retryAt[key] = nil
                autoFollow(root: rootID, in: roomID)
                return
            }
            guard let next = page.before, next != cursor else {
                // The oldest page, which ends with the root: nobody of mine is in it.
                retryAt[key] = nil
                markChecked(root: rootID, in: roomID)
                return
            }
            cursor = next
        }
    }

    /// `settle` for each thread the events reply in, once each, unknown ones only.
    public func settle(threadsOf events: [Event], client: EngineClient) async {
        var seen = Set<String>()
        for event in events where !event.mine && event.sender != Timeline.meUserID {
            guard let root = Timeline.threadRoot(of: event), isUnknown(root: root, in: event.roomID),
                  seen.insert(event.roomID + "\t" + root).inserted else { continue }
            await settle(root: root, in: event.roomID, client: client)
        }
    }
}
