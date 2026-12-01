// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Following threads: which threads are followed, that the choice is kept on this Mac and never reaches the engine, that
/// writing in a thread follows it, that a followed thread notifies and is listed in the chat's "New replies" line, and
/// that one that isn't followed is quiet unless it mentions me.
@MainActor
final class ThreadFollowTests: XCTestCase {
    private var harnesses: [ConversationHarness] = []
    private let defaults = TestDefaults()

    override func tearDown() async throws {
        ThreadFollowStore.install(nil)
        for harness in harnesses { await harness.stop() }
        harnesses = []
        defaults.remove()
    }

    // MARK: - The store

    func testAThreadIsFollowedAndUnfollowedByHand() {
        let store = ThreadFollowStore(defaults: defaults.defaults)
        XCTAssertFalse(store.isFollowing(root: "$r", in: "!a"), "nothing is followed until the person says so")
        store.follow(root: "$r", in: "!a")
        XCTAssertTrue(store.isFollowing(root: "$r", in: "!a"))
        XCTAssertFalse(store.isFollowing(root: "$r", in: "!b"), "follows are per chat")
        XCTAssertFalse(store.isFollowing(root: "$other", in: "!a"))
        store.unfollow(root: "$r", in: "!a")
        XCTAssertFalse(store.isFollowing(root: "$r", in: "!a"))
    }

    func testFollowAllCoversEveryThreadOfTheChatExceptOnesUnfollowedAfterwards() {
        let store = ThreadFollowStore(defaults: defaults.defaults)
        store.followAll(in: "!a")
        XCTAssertTrue(store.followsAll(in: "!a"))
        XCTAssertTrue(store.isFollowing(root: "$any", in: "!a"), "a thread started later too")
        XCTAssertFalse(store.isFollowing(root: "$any", in: "!b"))
        store.unfollow(root: "$quiet", in: "!a")
        XCTAssertFalse(store.isFollowing(root: "$quiet", in: "!a"), "one unfollowed by hand stays out")
        XCTAssertTrue(store.isFollowing(root: "$any", in: "!a"))
        store.unfollowAll(in: "!a")
        XCTAssertFalse(store.isFollowing(root: "$any", in: "!a"))
    }

    func testFollowingAllAgainBringsBackThreadsUnfollowedByHand() {
        let store = ThreadFollowStore(defaults: defaults.defaults)
        store.followAll(in: "!a")
        store.unfollow(root: "$quiet", in: "!a")
        store.followAll(in: "!a")
        XCTAssertTrue(store.isFollowing(root: "$quiet", in: "!a"), "the person has just asked for all of them")
    }

    func testWritingInAThreadFollowsItUnlessItWasUnfollowedByHand() {
        let store = ThreadFollowStore(defaults: defaults.defaults)
        store.autoFollow(root: "$mine", in: "!a")
        XCTAssertTrue(store.isFollowing(root: "$mine", in: "!a"))
        store.unfollow(root: "$mine", in: "!a")
        store.autoFollow(root: "$mine", in: "!a")
        XCTAssertFalse(store.isFollowing(root: "$mine", in: "!a"), "an unfollow was a choice")
        store.follow(root: "$mine", in: "!a")
        XCTAssertTrue(store.isFollowing(root: "$mine", in: "!a"))
    }

    func testFollowsStayAfterARestart() {
        let first = ThreadFollowStore(defaults: defaults.defaults)
        first.follow(root: "$r", in: "!a")
        first.followAll(in: "!b")
        first.unfollow(root: "$u", in: "!b")
        let second = ThreadFollowStore(defaults: defaults.defaults)
        XCTAssertTrue(second.isFollowing(root: "$r", in: "!a"))
        XCTAssertTrue(second.followsAll(in: "!b"))
        XCTAssertFalse(second.isFollowing(root: "$u", in: "!b"))
    }

    func testAMentionGetsThroughAThreadThatIsNotFollowed() {
        let store = ThreadFollowStore(defaults: defaults.defaults)
        XCTAssertFalse(store.delivers(root: "$r", in: "!a", mentionsMe: false))
        XCTAssertTrue(store.delivers(root: "$r", in: "!a", mentionsMe: true))
        store.follow(root: "$r", in: "!a")
        XCTAssertTrue(store.delivers(root: "$r", in: "!a", mentionsMe: false))
    }

    func testMentionsAreReadFromTheMessage() {
        func event(_ mentions: JSONValue?) -> Event {
            var content: [String: JSONValue] = ["msgtype": .string("m.text"), "body": .string("hi")]
            if let mentions { content["m.mentions"] = mentions }
            return Event(eventID: "$1", roomID: "!a", sender: "@o:courier.local", senderName: "O", mine: false,
                         type: "m.room.message", content: .object(content), ts: 1, seq: 1, status: .sent)
        }
        let me = Timeline.meUserID
        XCTAssertFalse(ThreadFollowing.mentionsMe(event(nil), me: me))
        XCTAssertTrue(ThreadFollowing.mentionsMe(event(.object(["user_ids": .array([.string(me)])])), me: me))
        XCTAssertFalse(ThreadFollowing.mentionsMe(event(.object(["user_ids": .array([.string("@x:courier.local")])])), me: me))
        XCTAssertTrue(ThreadFollowing.mentionsMe(event(.object(["room": .bool(true)])), me: me))
    }

    // MARK: - Notifications

    private func threadReplyEvent(mentions: Bool = false) -> Event {
        var content: [String: JSONValue] = [
            "msgtype": .string("m.text"), "body": .string("count me in"),
            "m.relates_to": .object(["rel_type": .string("m.thread"), "event_id": .string("$root"),
                                     "is_falling_back": .bool(true)]),
        ]
        if mentions { content["m.mentions"] = .object(["user_ids": .array([.string(Timeline.meUserID)])]) }
        return Event(eventID: "$t1", roomID: "!a", sender: "@o:courier.local", senderName: "Sam", mine: false,
                     type: "m.room.message", content: .object(content), ts: 1_020_000, seq: 1, status: .sent)
    }

    private var room: InboxRow {
        InboxRow(roomID: "!a", network: "slack", name: "Team", avatarPath: "", isDirect: false, lastTS: 0, preview: "",
                 previewKind: .text, previewMine: false, unread: 0, muted: false)
    }

    private var context: NotificationPolicy.Context {
        NotificationPolicy.Context(me: Timeline.meUserID, connectedAt: 1_000_000, now: 1_030_000, openRoomID: nil,
                                   isLooking: false)
    }

    func testAFollowedThreadNotifiesAndAnUnfollowedOneIsQuietUnlessItMentionsMe() {
        let notifies = { (event: Event, followed: Bool?) in
            NotificationPolicy.evaluate(event: event, room: self.room, context: self.context,
                                        followedThread: followed).shouldNotify
        }
        XCTAssertTrue(notifies(threadReplyEvent(), true), "a followed thread notifies")
        XCTAssertFalse(notifies(threadReplyEvent(), false), "a thread that isn't followed is quiet")
        XCTAssertTrue(notifies(threadReplyEvent(mentions: true), false), "unless it mentions me")
        XCTAssertTrue(notifies(threadReplyEvent(), nil), "follows aren't kept: every thread reply notifies, as before")
    }

    func testOnlyThreadRepliesAreAffectedByFollows() {
        let plain = Event(eventID: "$p", roomID: "!a", sender: "@o:courier.local", senderName: "Sam", mine: false,
                          type: "m.room.message",
                          content: .object(["msgtype": .string("m.text"), "body": .string("hi")]),
                          ts: 1_020_000, seq: 1, status: .sent)
        XCTAssertTrue(NotificationPolicy.evaluate(event: plain, room: room, context: context, followedThread: false)
            .shouldNotify, "a message of the chat itself is not in a thread")
    }

    // MARK: - The chat's "New replies" line

    /// !a: $r has an unread reply that mentions me, $q one that doesn't.
    private func startChat() async throws -> ConversationHarness {
        let store = ThreadFollowStore(defaults: defaults.defaults)
        ThreadFollowStore.install(store)
        let h = try await startConversation(
            ["!a": [threadRoot(id: "$r", room: "!a", at: 1, replies: 1, unread: 1, mentionsMe: true),
                    threadReply(id: "$r1", root: "$r", room: "!a", at: 2),
                    threadRoot(id: "$q", room: "!a", at: 3, replies: 1, unread: 1),
                    threadReply(id: "$q1", root: "$q", room: "!a", at: 4),
                    textEvent(id: "$5", room: "!a", at: 5)]],
            features: ["!a": featuresJSON(replyIsThread: true)],
            rows: ["!a": chatRow("!a", name: "Team", network: "slack", direct: false)])
        harnesses.append(h)
        h.script.unreadThreads["!a"] = ["$r", "$q"].map { root in
            ["root_id": root, "unread": 1, "unread_mentions_me": root == "$r", "first_unread_id": root + "1"]
        }
        try await h.open("!a")
        return h
    }

    /// Chat !a with one thread, `$m`, whose unread reply is someone else's. `events` is what the chat holds.
    private func startOneThread(_ events: [[String: Any]]) async throws -> ConversationHarness {
        ThreadFollowStore.install(ThreadFollowStore(defaults: defaults.defaults))
        let h = try await startConversation(
            ["!a": events],
            features: ["!a": featuresJSON(replyIsThread: true)],
            rows: ["!a": chatRow("!a", name: "Team", network: "slack", direct: false)])
        harnesses.append(h)
        h.script.unreadThreads["!a"] = [["root_id": "$m", "unread": 1, "unread_mentions_me": false,
                                         "first_unread_id": "$m2"]]
        try await h.open("!a")
        return h
    }

    /// Threads from before follows were kept, with an empty store: a thread I started is followed, so its unread
    /// reply is listed at once and not only after I next write in it.
    func testAThreadIStartedBeforeFollowsWereKeptIsListed() async throws {
        var root = threadRoot(id: "$m", room: "!a", at: 1, replies: 1, unread: 1)
        root["mine"] = true
        root["sender"] = Timeline.meUserID
        let h = try await startOneThread([root, threadReply(id: "$m2", root: "$m", room: "!a", at: 2)])
        try await waitUntil { h.conversation.unreadThreadsBanner != nil }
        XCTAssertEqual(h.conversation.unreadThreadsBanner, "New replies in 1 thread")
        XCTAssertEqual(h.conversation.isFollowingThread("$m"), true)
    }

    func testAThreadIOnlyRepliedInBeforeFollowsWereKeptIsListed() async throws {
        let h = try await startOneThread([
            threadRoot(id: "$m", room: "!a", at: 1, replies: 2, unread: 1),
            threadReply(id: "$m1", root: "$m", room: "!a", at: 2, mine: true),
            threadReply(id: "$m2", root: "$m", room: "!a", at: 3),
        ])
        try await waitUntil { h.conversation.unreadThreadsBanner != nil }
        XCTAssertEqual(h.conversation.unreadThreadsBanner, "New replies in 1 thread")
        XCTAssertEqual(h.conversation.isFollowingThread("$m"), true)
    }

    func testAThreadThatIsNotMineIsLookedAtOnceAndNotListed() async throws {
        let h = try await startOneThread([
            threadRoot(id: "$m", room: "!a", at: 1, replies: 1, unread: 1),
            threadReply(id: "$m2", root: "$m", room: "!a", at: 2),
        ])
        try await waitUntil { ThreadFollowStore.installed?.isUnknown(root: "$m", in: "!a") == false }
        XCTAssertNil(h.conversation.unreadThreadsBanner)
        XCTAssertEqual(h.conversation.isFollowingThread("$m"), false)
        let looked = h.server.receivedParams("room.events").filter { $0["thread"] != nil }.count
        XCTAssertEqual(looked, 1, "and not read again by the next read of the chat's threads")
    }

    /// A thread that couldn't be found out about (the engine didn't answer) is not asked about again for an hour, so
    /// the replies that come don't each cost a read.
    func testAThreadThatCouldNotBeSettledIsNotAskedAboutAgainForAnHour() async throws {
        var now = Date(timeIntervalSince1970: 1_000_000)
        let store = ThreadFollowStore(defaults: defaults.defaults, now: { now })
        let h = try await startConversation(
            ["!a": [threadRoot(id: "$q", room: "!a", at: 1, replies: 1, unread: 1)]],
            features: ["!a": featuresJSON(replyIsThread: true)],
            rows: ["!a": chatRow("!a", name: "Team", network: "slack", direct: false)])
        harnesses.append(h)
        h.script.overrides["room.events"] = .error(code: -32000, message: "example failure")
        let client = try XCTUnwrap(h.app.client)
        func reads() -> Int { h.server.receivedParams("room.events").filter { $0["thread"] != nil }.count }

        for _ in 0 ..< 5 { await store.settle(root: "$q", in: "!a", client: client) }
        XCTAssertEqual(reads(), 1, "five replies, one attempt")
        XCTAssertTrue(store.isUnknown(root: "$q", in: "!a"), "still not known")

        now = now.addingTimeInterval(ThreadFollowStore.retryDelay - 1)
        await store.settle(root: "$q", in: "!a", client: client)
        XCTAssertEqual(reads(), 1)
        now = now.addingTimeInterval(2)
        await store.settle(root: "$q", in: "!a", client: client)
        XCTAssertEqual(reads(), 2, "an hour later it is tried again")
    }

    func testTheNewRepliesLineListsFollowedThreadsAndThoseThatMentionMe() async throws {
        let h = try await startChat()
        try await waitUntil { h.conversation.unreadThreadsBanner != nil }
        XCTAssertEqual(h.conversation.unreadThreadsBanner, "New replies in 1 thread",
                       "$q isn't followed and doesn't mention me; $r mentions me")

        let store = try XCTUnwrap(ThreadFollowStore.installed)
        store.follow(root: "$q", in: "!a")
        try await waitUntil { h.conversation.unreadThreadsBanner == "New replies in 2 threads" }

        store.unfollow(root: "$q", in: "!a")
        try await waitUntil { h.conversation.unreadThreadsBanner == "New replies in 1 thread" }

        XCTAssertTrue(h.server.receivedMethods().allSatisfy { !$0.lowercased().contains("follow") },
                      "following is kept on this Mac: the engine is never told")
    }

    func testFollowAllThreadsListsEveryThreadOfTheOpenChat() async throws {
        let h = try await startChat()
        try await waitUntil { h.conversation.unreadThreadsBanner != nil }
        XCTAssertEqual(h.conversation.followsAllThreads, false)
        h.conversation.setFollowingAllThreads(true)
        XCTAssertEqual(h.conversation.followsAllThreads, true)
        try await waitUntil { h.conversation.unreadThreadsBanner == "New replies in 2 threads" }
        h.conversation.setFollowingAllThreads(false)
        try await waitUntil { h.conversation.unreadThreadsBanner == "New replies in 1 thread" }
    }

    func testFollowThreadFromTheConversationModel() async throws {
        let h = try await startChat()
        XCTAssertEqual(h.conversation.isFollowingThread("$q"), false)
        h.conversation.setFollowingThread("$q", to: true)
        XCTAssertEqual(h.conversation.isFollowingThread("$q"), true)
        h.conversation.setFollowingThread("$q", to: false)
        XCTAssertEqual(h.conversation.isFollowingThread("$q"), false)
    }

    func testWithoutFollowsEveryUnreadThreadIsListedAsBefore() async throws {
        let h = try await startConversation(
            ["!a": [threadRoot(id: "$q", room: "!a", at: 1, replies: 1, unread: 1)]],
            features: ["!a": featuresJSON(replyIsThread: true)],
            rows: ["!a": chatRow("!a", name: "Team", network: "slack", direct: false)])
        harnesses.append(h)
        h.script.unreadThreads["!a"] = [["root_id": "$q", "unread": 1, "unread_mentions_me": false, "first_unread_id": "$q1"]]
        try await h.open("!a")
        try await waitUntil { h.conversation.unreadThreadsBanner != nil }
        XCTAssertNil(h.conversation.isFollowingThread("$q"), "no store: nothing to follow")
    }

    // MARK: - Writing in a thread follows it

    func testReplyingInAThreadFollowsIt() async throws {
        let h = try await startChat()
        h.conversation.openThread("$q")
        try await waitUntil { h.conversation.thread.isLoaded }
        XCTAssertEqual(h.conversation.isFollowingThread("$q"), false)

        h.script.overrides["message.send"] = .result(["event_id": "$t9"])
        h.conversation.thread.composer.text = "I'm in"
        await h.conversation.thread.composer.submit()?.value
        try await waitUntil { h.count("message.send") == 1 }
        try await waitUntil { h.conversation.isFollowingThread("$q") == true }
        XCTAssertEqual(h.conversation.isFollowingThread("$r"), false, "only the thread written in")
    }

    func testAMessageOutsideAThreadFollowsNothing() async throws {
        let store = ThreadFollowStore(defaults: defaults.defaults)
        ThreadFollowStore.install(store)
        await ThreadFollowStore.noteSent(inThread: nil, in: "!a")
        await ThreadFollowStore.noteSent(inThread: "", in: "!a")
        XCTAssertFalse(store.followsAll(in: "!a"))
        XCTAssertFalse(store.isFollowing(root: "", in: "!a"))
        await ThreadFollowStore.noteSent(inThread: "$r", in: "!a")
        XCTAssertTrue(store.isFollowing(root: "$r", in: "!a"))
    }

    // MARK: - The message menu

    func testAThreadRootsMenuOffersFollowAndUnfollow() async throws {
        let h = try await startChat()
        let root = try XCTUnwrap(h.message("$q"))
        func items(_ follows: Bool?) -> [MessageMenuItem] {
            MessageMenu.sections(for: root, available: h.conversation.availableActions(for: root),
                                 features: h.conversation.features, disappearsIn: nil, time: { _ in "" },
                                 followsThread: follows).flatMap { $0 }
        }
        let follow = try XCTUnwrap(items(false).first { $0.title == "Follow Thread" })
        XCTAssertEqual(follow.command, .followThread(follow: true))
        let unfollow = try XCTUnwrap(items(true).first { $0.title == "Unfollow Thread" })
        XCTAssertEqual(unfollow.command, .followThread(follow: false))
        XCTAssertFalse(items(nil).contains { $0.title.hasSuffix("Thread") && $0.title != "Reply in Thread…" },
                       "without follows there is nothing to offer")

        let plain = try XCTUnwrap(h.message("$5"))
        let plainItems = MessageMenu.sections(for: plain, available: h.conversation.availableActions(for: plain),
                                              features: h.conversation.features, disappearsIn: nil, time: { _ in "" },
                                              followsThread: false).flatMap { $0 }
        XCTAssertFalse(plainItems.contains { $0.title == "Follow Thread" }, "a message that isn't a thread's root")
    }

    // MARK: - The chat's menu and the command bar

    func testTheChatMenuOffersFollowAllThreadsOnlyWhereFollowsAreKept() throws {
        let row = InboxRow(roomID: "!a", network: "slack", name: "Team", avatarPath: "", isDirect: false, lastTS: 1,
                           preview: "", previewKind: .text, previewMine: false, unread: 0, muted: false)
        var context = ChatMenuContext(rows: [row])
        XCTAssertFalse(ChatMenuPlan.sections(context).flatMap { $0 }.contains { $0.id == "followAllThreads" })
        context.followsAllThreads = { _ in false }
        let item = try XCTUnwrap(ChatMenuPlan.sections(context).flatMap { $0 }.first { $0.id == "followAllThreads" })
        XCTAssertEqual(item.title, "Follow All Threads")
        XCTAssertEqual(item.command, .followAllThreads(roomID: "!a", on: true))
        context.followsAllThreads = { _ in true }
        let off = try XCTUnwrap(ChatMenuPlan.sections(context).flatMap { $0 }.first { $0.id == "followAllThreads" })
        XCTAssertEqual(off.title, "Unfollow All Threads")
        XCTAssertEqual(off.command, .followAllThreads(roomID: "!a", on: false))
    }

    func testTheCommandBarFollowsThreads() async throws {
        let h = try await startChat()
        let commands = CommandSet.threadFollowCommands(conversation: h.conversation)
        let all = try XCTUnwrap(commands.first { $0.id == "chat.followAllThreads" })
        XCTAssertEqual(all.title, "Follow All Threads")
        XCTAssertTrue(all.isEnabled())
        all.run()
        XCTAssertEqual(h.conversation.followsAllThreads, true)

        let thread = try XCTUnwrap(commands.first { $0.id == "thread.follow" })
        XCTAssertFalse(thread.isEnabled(), "no thread is open")
        h.conversation.openThread("$q")
        let open = try XCTUnwrap(CommandSet.threadFollowCommands(conversation: h.conversation).first { $0.id == "thread.follow" })
        XCTAssertTrue(open.isEnabled())
    }
}
