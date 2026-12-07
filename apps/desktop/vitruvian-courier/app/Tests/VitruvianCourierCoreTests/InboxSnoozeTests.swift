// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Snoozing a chat, and Dismiss All Reminders, against a stand-in engine. A snooze is the Mac's own: the engine is
/// asked for nothing but the unread mark a chat gets when it comes back.
@MainActor
final class InboxSnoozeTests: XCTestCase {
    private var harnesses: [InboxHarness] = []

    override func tearDown() async throws {
        for harness in harnesses {
            await harness.app.stop()
            harness.cleanUp()
        }
        harnesses = []
    }

    private func start(rooms: [[String: Any]], entitlement: any EntitlementProvider = AlwaysEntitled()) async throws
        -> InboxHarness {
        let harness = try await startInbox(rooms: rooms, autoRelease: true, entitlement: entitlement)
        harnesses.append(harness)
        return harness
    }

    /// A clock the test moves, for the inbox's snoozes.
    private final class Clock: @unchecked Sendable {
        var now = Date(timeIntervalSince1970: 1_800_000_000)
    }

    private func abc() -> [[String: Any]] {
        [room("!a", ts: 300), room("!b", ts: 200), room("!c", ts: 100)]
    }

    // MARK: - Snoozing

    func testASnoozedChatLeavesTheInboxAndAsksNothingOfTheEngine() async throws {
        let h = try await start(rooms: abc())
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        await h.inbox.snooze(until: clock.now.addingTimeInterval(3600), ids: ["!b"])
        XCTAssertEqual(h.inbox.rows.map(\.roomID), ["!a", "!c"])
        XCTAssertTrue(h.preferences.snooze.isSnoozed("!b"))
        for method in ["reminder.set", "room.setArchived", "room.setMuted", "room.setHidden", "room.setLowPriority"] {
            XCTAssertEqual(h.count(method), 0, "a snooze is not \(method)")
        }
        // The next read of the engine's list (it still has the chat) shows it gone too.
        h.server.notify(["kind": "room"])
        try await waitUntil { h.count("inbox.list") >= 2 }
        try await Task.sleep(nanoseconds: 100_000_000)
        XCTAssertEqual(h.inbox.rows.map(\.roomID), ["!a", "!c"])
    }

    func testANewMessageDoesNotBringASnoozedChatBack() async throws {
        let h = try await start(rooms: abc())
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        await h.inbox.snooze(until: clock.now.addingTimeInterval(3600), ids: ["!c"])
        // They write: the engine puts the chat first with an unread message.
        h.script.rooms = [room("!c", ts: 400, unread: 1), room("!a", ts: 300), room("!b", ts: 200)]
        h.server.notify(["kind": "event", "room_id": "!c", "event_id": "$1"])
        try await waitUntil { h.count("inbox.list") >= 2 }
        try await waitUntil { h.inbox.rows.map(\.roomID) == ["!a", "!b"] }
        XCTAssertTrue(h.preferences.snooze.isSnoozed("!c"), "still snoozed")
        XCTAssertEqual(h.preferences.snooze.snoozed["!c"]?.row.unread, 1, "its picture is kept current for the Snoozed view")
    }

    func testSnoozingTheOpenChatOpensTheNextOne() async throws {
        let h = try await start(rooms: abc())
        h.preferences.afterArchive = .selectNext
        h.inbox.select("!b")
        await h.inbox.snooze(until: Date().addingTimeInterval(3600))
        XCTAssertEqual(h.inbox.selectedRoomID, "!c")
        XCTAssertEqual(h.inbox.rows.map(\.roomID), ["!a", "!c"])
    }

    func testSnoozeSaysWhenAndUndoTakesItBack() async throws {
        let h = try await start(rooms: abc())
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        await h.inbox.snooze(until: clock.now.addingTimeInterval(3600), ids: ["!a"])
        XCTAssertTrue(try XCTUnwrap(h.inbox.toast?.message).hasPrefix("Snoozed until "))
        XCTAssertEqual(h.inbox.toast?.canUndo, true)
        await h.inbox.undo()
        XCTAssertFalse(h.preferences.snooze.isSnoozed("!a"))
        try await waitUntil { h.inbox.rows.map(\.roomID) == ["!a", "!b", "!c"] }
    }

    func testTheSnoozeTimeIsAtLeastAMinuteAway() async throws {
        let h = try await start(rooms: abc())
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        await h.inbox.snooze(until: clock.now, ids: ["!a"])
        XCTAssertEqual(h.preferences.snooze.snoozed["!a"]?.until, clock.now.addingTimeInterval(60))
    }

    func testWithoutThePlanNothingIsSnoozed() async throws {
        struct NoReminders: EntitlementProvider {
            func isEntitled(_ feature: Feature) -> Bool { feature != .reminders }
        }
        let h = try await start(rooms: abc(), entitlement: NoReminders())
        await h.inbox.snooze(until: Date().addingTimeInterval(3600), ids: ["!a"])
        XCTAssertTrue(h.preferences.snooze.isEmpty)
        XCTAssertEqual(h.inbox.toast?.message, "Available with a plan")
        XCTAssertEqual(h.inbox.rows.count, 3)
    }

    // MARK: - The Snoozed view

    func testTheSnoozedViewListsSnoozedChatsAndUnsnoozeBringsThemBack() async throws {
        let h = try await start(rooms: abc())
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        await h.inbox.snooze(until: clock.now.addingTimeInterval(7200), ids: ["!c"])
        await h.inbox.snooze(until: clock.now.addingTimeInterval(3600), ids: ["!a"])

        var query = h.inbox.query
        query.space = SnoozeStore.spaceID
        h.inbox.query = query
        try await waitUntil { h.inbox.rows.map(\.roomID) == ["!a", "!c"] }
        XCTAssertTrue(h.inbox.isShowingSnoozed)
        XCTAssertFalse(h.inbox.hasMore)
        XCTAssertEqual(EmptyState.of(h.inbox.query).title, "No snoozed chats", "an empty one says so")
        XCTAssertTrue(try XCTUnwrap(h.inbox.snoozeHint(for: h.inbox.rows[0])).hasPrefix("Snoozed until "))
        XCTAssertTrue(h.inbox.targetsAreSnoozed(["!a"]))

        await h.inbox.unsnooze(ids: ["!a"])
        XCTAssertFalse(h.preferences.snooze.isSnoozed("!a"))
        try await waitUntil { h.inbox.rows.map(\.roomID) == ["!c"] }
        XCTAssertEqual(h.inbox.toast?.message, "Unsnoozed 1 chat")

        query.space = "inbox"
        h.inbox.query = query
        try await waitUntil { h.inbox.rows.map(\.roomID) == ["!a", "!b"] }
    }

    func testTheSnoozedViewAsksTheEngineForTheChatsAsTheyAreNow() async throws {
        let h = try await start(rooms: abc())
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        await h.inbox.snooze(until: clock.now.addingTimeInterval(3600), ids: ["!b"])
        h.script.rooms = [room("!b", ts: 500, unread: 4, name: "Renamed"), room("!a", ts: 300), room("!c", ts: 100)]
        var query = h.inbox.query
        query.space = SnoozeStore.spaceID
        h.inbox.query = query
        try await waitUntil { h.inbox.rows.first?.name == "Renamed" }
        XCTAssertEqual(h.inbox.rows.first?.unread, 4)
        XCTAssertFalse(h.server.receivedParams("inbox.list").contains { $0["space"] as? String == SnoozeStore.spaceID },
                       "the engine knows no such space")
    }

    // MARK: - Coming back

    func testASnoozeEndsAtItsTimeTheChatReturnsUnreadAtTheTopAndTellsThePerson() async throws {
        let h = try await start(rooms: abc())
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        var told: [String] = []
        h.inbox.onSnoozeEnded = { told.append($0.roomID) }
        await h.inbox.snooze(until: clock.now.addingTimeInterval(3600), ids: ["!c"])

        await h.inbox.wakeDueSnoozes()
        XCTAssertTrue(told.isEmpty, "an hour has not passed")
        XCTAssertTrue(h.preferences.snooze.isSnoozed("!c"))

        clock.now = clock.now.addingTimeInterval(3601)
        await h.inbox.wakeDueSnoozes()
        XCTAssertEqual(told, ["!c"], "the person is told once")
        XCTAssertFalse(h.preferences.snooze.isSnoozed("!c"))
        XCTAssertEqual(h.server.receivedParams("room.setMarkedUnread").last as NSDictionary?,
                       ["room_ids": ["!c"], "on": true] as NSDictionary, "it comes back unread")
        // At the top, though its last message is the oldest.
        try await waitUntil { h.inbox.rows.map(\.roomID) == ["!c", "!a", "!b"] && h.inbox.rows.first?.markedUnread == true }
        XCTAssertEqual(h.inbox.snoozeHint(for: h.inbox.rows[0]), "Back from snooze")

        // A second look tells nothing more.
        await h.inbox.wakeDueSnoozes()
        XCTAssertEqual(told, ["!c"])

        // Opening it ends "back from snooze": it goes where its messages put it.
        h.inbox.select("!c")
        XCTAssertNil(h.inbox.snoozeHint(for: h.inbox.rows[0]))
        XCTAssertTrue(h.preferences.snooze.returned.isEmpty)
    }

    func testAChatBackFromSnoozeThatIsDeepInTheListIsLookedUpToShowAtTheTop() async throws {
        let h = try await start(rooms: manyRooms(250))
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        await h.inbox.snooze(until: clock.now.addingTimeInterval(60), ids: ["!r5"])
        // It is far down the engine's list by the time it returns.
        var deep = h.script.rooms.filter { $0["room_id"] as? String != "!r5" }
        deep.append(room("!r5", ts: 1))
        h.script.rooms = deep
        clock.now = clock.now.addingTimeInterval(120)
        await h.inbox.wakeDueSnoozes()
        try await waitUntil { h.inbox.rows.first?.roomID == "!r5" }
        XCTAssertEqual(h.inbox.rows.filter { $0.roomID == "!r5" }.count, 1)
    }

    func testTheDockBadgeLeavesOutWhatIsSnoozed() async throws {
        let h = try await start(rooms: [room("!a", ts: 300, unread: 2), room("!b", ts: 200)])
        let spaces = [Space(spaceID: "inbox", kind: .builtin, chats: 2, unreadChats: 1, attentionChats: 1)]
        XCTAssertEqual(SpacesModel.badgeCount(of: spaces, mode: .unreadChats, snoozed: h.preferences.snooze), 1)
        await h.inbox.snooze(until: Date().addingTimeInterval(3600), ids: ["!a"])
        XCTAssertEqual(SpacesModel.badgeCount(of: spaces, mode: .unreadChats, snoozed: h.preferences.snooze), 0)
    }

    // MARK: - Dismiss All Reminders

    private func withReminder(_ id: String, ts: Int64, due: Int64 = 4_000_000_000_000) -> [String: Any] {
        var row = room(id, ts: ts)
        row["reminder"] = ["due_at": due, "condition": "if_no_reply", "fired": false]
        return row
    }

    func testDismissAllRemindersClearsEveryReminderAtOnce() async throws {
        let h = try await start(rooms: [withReminder("!a", ts: 300), room("!b", ts: 200), withReminder("!c", ts: 100)])
        let reminders = await h.inbox.chatsWithReminders()
        let found = try XCTUnwrap(reminders)
        XCTAssertEqual(found.map(\.roomID), ["!a", "!c"], "the chats that have one")
        XCTAssertEqual(ReminderDismissal.question(count: found.count), "Dismiss 2 reminders?")

        let count = await h.inbox.dismissAllReminders(known: found)
        XCTAssertEqual(count, 2)
        XCTAssertEqual(h.count("reminder.clearAll"), 1, "one call ends them all")
        XCTAssertEqual(h.inbox.toast?.message, "Dismissed 2 reminders")
        XCTAssertEqual(h.inbox.toast?.canUndo, true)
    }

    func testUndoPutsTheRemindersBack() async throws {
        let h = try await start(rooms: [withReminder("!a", ts: 300), withReminder("!c", ts: 100)])
        let reminders = await h.inbox.chatsWithReminders()
        let found = try XCTUnwrap(reminders)
        await h.inbox.dismissAllReminders(known: found)
        await h.inbox.undo()
        let sets = h.server.receivedParams("reminder.set")
        XCTAssertEqual(sets.flatMap { $0["room_ids"] as? [String] ?? [] }.sorted(), ["!a", "!c"])
        XCTAssertEqual(sets.first?["due_at"] as? Int64, 4_000_000_000_000)
    }

    private func fired(_ id: String, ts: Int64) -> [String: Any] {
        var row = room(id, ts: ts, markedUnread: true)
        row["reminder"] = ["due_at": 1_000_000_000_000, "condition": "always", "fired": true]
        return row
    }

    /// A reminder that has already fired is in the Reminders view, so in the count, and is cleared. Undo sets only the
    /// ones that had not gone off, exactly as they were: the fired one stays dismissed and is not set again later.
    func testUndoRestoresPendingRemindersExactlyAndLeavesFiredOnesDismissed() async throws {
        let h = try await start(rooms: [withReminder("!a", ts: 300), fired("!b", ts: 200), room("!c", ts: 100)])
        let reminders = await h.inbox.chatsWithReminders()
        let found = try XCTUnwrap(reminders)
        XCTAssertEqual(found.map(\.roomID), ["!a", "!b"], "a fired one is in the Reminders view, so in the count")
        XCTAssertEqual(ReminderDismissal.firedCount(found), 1)
        await h.inbox.dismissAllReminders(known: found)
        XCTAssertEqual(h.inbox.toast?.message, "Dismissed 2 reminders (1 had already gone off)")
        XCTAssertEqual(h.inbox.toast?.canUndo, true)
        await h.inbox.undo()
        let sets = h.server.receivedParams("reminder.set")
        XCTAssertEqual(sets.count, 1, "one set, for the one that had not gone off")
        XCTAssertEqual(sets.first?["room_ids"] as? [String], ["!a"])
        XCTAssertEqual(sets.first?["due_at"] as? Int64, 4_000_000_000_000, "its own time")
        XCTAssertEqual(sets.first?["condition"] as? String, "if_no_reply", "its own condition")
        XCTAssertEqual(h.inbox.toast?.message, "Restored 1 reminder")
    }

    /// With only fired reminders there is nothing for Undo to bring back, and the toast has no Undo.
    func testWhenEveryReminderHadGoneOffThereIsNothingToUndo() async throws {
        let h = try await start(rooms: [fired("!a", ts: 300), fired("!b", ts: 200)])
        let reminders = await h.inbox.chatsWithReminders()
        await h.inbox.dismissAllReminders(known: try XCTUnwrap(reminders))
        XCTAssertEqual(h.inbox.toast?.message, "Dismissed 2 reminders (2 had already gone off)")
        XCTAssertEqual(h.inbox.toast?.canUndo, false)
        XCTAssertEqual(h.count("reminder.set"), 0)
    }

    func testTheConfirmationAndToastsSayHowManyHadAlreadyGoneOff() {
        XCTAssertEqual(ReminderDismissal.question(count: 6), "Dismiss 6 reminders?")
        XCTAssertTrue(ReminderDismissal.detail(fired: 2).hasPrefix("2 have already gone off."), ReminderDismissal.detail(fired: 2))
        XCTAssertTrue(ReminderDismissal.detail(fired: 1).hasPrefix("1 has already gone off."))
        XCTAssertEqual(ReminderDismissal.detail(fired: 0), "The chats stay where they are. You can undo this.")
        XCTAssertEqual(ReminderDismissal.dismissedMessage(total: 6, fired: 0), "Dismissed 6 reminders")
        XCTAssertEqual(ReminderDismissal.dismissedMessage(total: 6, fired: 2), "Dismissed 6 reminders (2 had already gone off)")
        XCTAssertEqual(ReminderDismissal.restoredMessage(count: 4), "Restored 4 reminders")
        XCTAssertEqual(ReminderDismissal.restoredMessage(count: 1), "Restored 1 reminder")
    }

    /// What is cleared is read just before it is cleared: a reminder set while the confirmation was open is cleared, so
    /// Undo has it too.
    func testUndoRestoresWhatWasThereWhenItWasCleared() async throws {
        let h = try await start(rooms: [withReminder("!a", ts: 300), room("!b", ts: 200)])
        let reminders = await h.inbox.chatsWithReminders()
        let confirmed = try XCTUnwrap(reminders)
        XCTAssertEqual(confirmed.map(\.roomID), ["!a"])
        // Meanwhile another reminder is set.
        h.script.rooms = [withReminder("!a", ts: 300), withReminder("!b", ts: 200)]
        let count = await h.inbox.dismissAllReminders(known: confirmed)
        XCTAssertEqual(count, 2)
        await h.inbox.undo()
        let ids = h.server.receivedParams("reminder.set").flatMap { $0["room_ids"] as? [String] ?? [] }
        XCTAssertEqual(ids.sorted(), ["!a", "!b"])
    }

    /// The count is the Reminders view's own list, not a count of its own.
    func testTheConfirmationCountIsWhatTheRemindersViewShows() async throws {
        let h = try await start(rooms: [withReminder("!a", ts: 300), fired("!b", ts: 200), room("!c", ts: 100),
                                        withReminder("!d", ts: 50)])
        var query = h.inbox.query
        query.space = "reminders"
        h.inbox.query = query
        try await waitUntil { h.inbox.rows.map(\.roomID) == ["!a", "!b", "!d"] }
        let reminders = await h.inbox.chatsWithReminders()
        XCTAssertEqual(try XCTUnwrap(reminders).map(\.roomID), h.inbox.rows.map(\.roomID))
        XCTAssertEqual(ReminderDismissal.question(count: reminders?.count), "Dismiss 3 reminders?")
    }

    /// The count, the toast and Undo are the engine's Reminders space, whatever the inbox is showing: with a filter on,
    /// or in the inbox with the Reminders filter, or with an archived chat that has a reminder (reminder.clearAll
    /// clears that one too).
    func testDismissAllCountsEveryReminderWhateverTheViewFilters() async throws {
        let h = try await start(rooms: [withReminder("!a", ts: 300), room("!b", ts: 200, unread: 1), withReminder("!c", ts: 100)])
        // Unread, and a reminder: only !a would show with the Unread filter on.
        var unread = withReminder("!a", ts: 300)
        unread["unread"] = 1
        h.script.rooms = [unread, room("!b", ts: 200, unread: 1), withReminder("!c", ts: 100)]
        h.script.archivedRooms = [withReminder("!d", ts: 10)]

        func ids() async throws -> [String] {
            let found = await h.inbox.chatsWithReminders()
            return try XCTUnwrap(found).map(\.roomID).sorted()
        }
        // The Reminders space with the Unread filter.
        h.inbox.query = InboxQuery(space: "reminders", filters: [.unread])
        var listed = try await ids()
        XCTAssertEqual(listed, ["!a", "!c", "!d"], "Reminders space + Unread filter")
        // The inbox with the Reminders filter (which leaves out the archived chat).
        h.inbox.query = InboxQuery(space: "inbox", filters: [.reminders])
        listed = try await ids()
        XCTAssertEqual(listed, ["!a", "!c", "!d"], "inbox + Reminders filter")
        // The Reminders space sorted another way.
        h.inbox.query = InboxQuery(space: "reminders", filters: [], sort: .oldest)
        listed = try await ids()
        XCTAssertEqual(listed, ["!a", "!c", "!d"])
        // The request itself: the Reminders space, no filters, no sort. Each query change above reads the list in the
        // background (with that query's filters and sort), so wait for those reads to finish before counting, and
        // take the first request after the count: chatsWithReminders's own, whatever comes after it.
        await h.inbox.readsFinished()
        let before = h.server.receivedParams("inbox.list").count
        _ = await h.inbox.chatsWithReminders()
        let asked = try XCTUnwrap(h.server.receivedParams("inbox.list").dropFirst(before).first)
        XCTAssertEqual(asked["space"] as? String, "reminders")
        XCTAssertNil(asked["filters"])
        XCTAssertNil(asked["sort"])

        let reminders = await h.inbox.chatsWithReminders()
        let count = await h.inbox.dismissAllReminders(known: try XCTUnwrap(reminders))
        XCTAssertEqual(count, 3, "the toast's count is what reminder.clearAll cleared")
        await h.inbox.undo()
        let restored = h.server.receivedParams("reminder.set").flatMap { $0["room_ids"] as? [String] ?? [] }.sorted()
        XCTAssertEqual(restored, ["!a", "!c", "!d"], "Undo puts back all three, the archived chat's too")
    }

    /// One rule for the view and the count: the Reminders view lists a snoozed chat that has a reminder (marked), so
    /// it is in the count and in Undo. Every other list still leaves snoozed chats out.
    func testTheRemindersViewShowsSnoozedChatsSoTheCountAndTheViewAgree() async throws {
        let h = try await start(rooms: [withReminder("!a", ts: 300), withReminder("!b", ts: 200), room("!c", ts: 100)])
        await h.inbox.snooze(until: Date().addingTimeInterval(3600), ids: ["!b"])
        XCTAssertEqual(h.inbox.rows.map(\.roomID), ["!a", "!c"], "the inbox leaves it out")

        h.inbox.query = InboxQuery(space: "reminders")
        try await waitUntil { h.inbox.rows.map(\.roomID) == ["!a", "!b"] }
        XCTAssertNotNil(h.inbox.snoozeHint(for: try XCTUnwrap(h.inbox.rows.last)), "marked as snoozed")
        let reminders = await h.inbox.chatsWithReminders()
        let found = try XCTUnwrap(reminders)
        XCTAssertEqual(found.map(\.roomID), h.inbox.rows.map(\.roomID), "the count is the view's own list")
        let count = await h.inbox.dismissAllReminders(known: found)
        XCTAssertEqual(count, 2)
        await h.inbox.undo()
        XCTAssertEqual(h.server.receivedParams("reminder.set").flatMap { $0["room_ids"] as? [String] ?? [] }.sorted(), ["!a", "!b"])
    }

    func testDismissAllRemindersWithNoneSaysNothing() async throws {
        let h = try await start(rooms: abc())
        let reminders = await h.inbox.chatsWithReminders()
        let found = try XCTUnwrap(reminders)
        XCTAssertTrue(found.isEmpty)
        let count = await h.inbox.dismissAllReminders(known: found)
        XCTAssertEqual(count, 0)
        XCTAssertNil(h.inbox.toast, "nothing was dismissed, nothing is said")
    }

    func testDismissAllRemindersNeedsThePlan() async throws {
        struct NoReminders: EntitlementProvider {
            func isEntitled(_ feature: Feature) -> Bool { feature != .reminders }
        }
        let h = try await start(rooms: [withReminder("!a", ts: 300)], entitlement: NoReminders())
        await h.inbox.dismissAllReminders()
        XCTAssertEqual(h.count("reminder.clearAll"), 0)
        XCTAssertEqual(h.inbox.toast?.message, "Available with a plan")
    }

    func testTheConfirmationCountsOneAndNone() {
        XCTAssertEqual(ReminderDismissal.question(count: 1), "Dismiss 1 reminder?")
        XCTAssertEqual(ReminderDismissal.question(count: 6), "Dismiss 6 reminders?")
        XCTAssertEqual(ReminderDismissal.question(count: nil), "Dismiss all reminders?")
        XCTAssertTrue(ReminderDismissal.isShowingReminders(InboxQuery(space: "reminders")))
        XCTAssertTrue(ReminderDismissal.isShowingReminders(InboxQuery(filters: [.reminders])))
        XCTAssertFalse(ReminderDismissal.isShowingReminders(InboxQuery()))
    }

    // MARK: - Still findable

    func testTheCommandBarStillListsSnoozedChats() {
        func chat(_ id: String) -> InboxRow {
            InboxRow(roomID: id, network: "whatsapp", name: "Chat \(id)", avatarPath: "", isDirect: true, lastTS: 1,
                     preview: "", previewKind: .text, previewMine: false, unread: 0, muted: false)
        }
        let listed = CommandBarModel.chats(inboxRows: [chat("!a"), chat("!b")], recentlyViewed: ["!b"], snoozed: [chat("!z")])
        XCTAssertEqual(listed.map(\.roomID), ["!b", "!z"], "recently viewed, then the snoozed one, which is not in the inbox")
        // A snoozed chat that was also viewed lately is listed once.
        XCTAssertEqual(CommandBarModel.chats(inboxRows: [chat("!a")], recentlyViewed: ["!z", "!a"], snoozed: [chat("!z")])
            .map(\.roomID), ["!a", "!z"])
        XCTAssertEqual(CommandBarModel.chats(inboxRows: [chat("!a")], recentlyViewed: [], snoozed: [chat("!z")]).map(\.roomID),
                       ["!a", "!z"])
    }

    func testTheSpaceBadgesTakeOffTheSnoozedChatsOfThatSpace() async throws {
        let h = try await start(rooms: [room("!a", ts: 300, unread: 1), room("!b", ts: 200, unread: 1)])
        let store = h.preferences.snooze
        var work = InboxRow(roomID: "!w", network: "signal", name: "W", avatarPath: "", isDirect: true, lastTS: 1,
                            preview: "", previewKind: .text, previewMine: false, unread: 2, muted: false)
        work.labels = [7]
        var muted = InboxRow(roomID: "!m", network: "whatsapp", name: "M", avatarPath: "", isDirect: true, lastTS: 1,
                             preview: "", previewKind: .text, previewMine: false, unread: 1, muted: true)
        muted.labels = [7]
        store.snooze([work, muted], until: Date().addingTimeInterval(3600))
        let inbox = Space(spaceID: "inbox", kind: .builtin, chats: 5, unreadChats: 4, attentionChats: 3)
        let label = Space(spaceID: "label:7", kind: .label, labelID: 7, chats: 2, unreadChats: 2)
        let signal = Space(spaceID: "account:signal", kind: .account, network: "signal", chats: 1, unreadChats: 1)
        let archive = Space(spaceID: "archive", kind: .builtin, chats: 3, unreadChats: 3)
        // One function, whoever asks (the Dock, the menu bar, a space's badge on the bar).
        XCTAssertEqual(SpacesModel.unreadCount(of: inbox, mode: .unreadChats, snoozed: store), 2, "the muted one was never counted")
        XCTAssertEqual(SpacesModel.unreadCount(of: inbox, mode: .allChats, snoozed: store), 2)
        XCTAssertEqual(SpacesModel.badgeCount(of: [inbox], mode: .unreadChats, snoozed: store), 2)
        XCTAssertEqual(SpacesModel.unreadCount(of: label, mode: .allChats, snoozed: store), 0)
        XCTAssertEqual(SpacesModel.unreadCount(of: signal, mode: .allChats, snoozed: store), 0)
        XCTAssertEqual(SpacesModel.unreadCount(of: archive, mode: .allChats, snoozed: store), 3, "snoozed chats are not in the Archive")
        XCTAssertEqual(SpacesModel.unreadCount(of: label, mode: .allChats, snoozed: nil), 2)
    }

    /// The Dock badge reads what the engine says of a snoozed chat now: a message that came while it was snoozed
    /// counts as unread there, however far down the list the chat is.
    func testASnoozedChatsPictureFollowsTheEngineEvenFarDownTheList() async throws {
        let h = try await start(rooms: manyRooms(250))
        await h.inbox.snooze(until: Date().addingTimeInterval(3600), ids: ["!r240"])
        XCTAssertEqual(h.preferences.snooze.snoozed["!r240"]?.row.unread, 0)
        var rooms = h.script.rooms
        if let index = rooms.firstIndex(where: { $0["room_id"] as? String == "!r240" }) { rooms[index]["unread"] = 3 }
        h.script.rooms = rooms
        h.server.notify(["kind": "event", "room_id": "!r240", "event_id": "$1"])
        try await waitUntil { h.preferences.snooze.snoozed["!r240"]?.row.unread == 3 }
        XCTAssertEqual(h.preferences.snooze.unreadCount, 1)
    }

    // MARK: - The menus

    func testTheChatMenuOffersSnoozeOrUnsnooze() {
        var context = ChatMenuContext(rows: [InboxRow(roomID: "!a", network: "whatsapp", name: "A", avatarPath: "",
                                                      isDirect: true, lastTS: 1, preview: "", previewKind: .text,
                                                      previewMine: false, unread: 0, muted: false)])
        func ids(_ context: ChatMenuContext) -> [String] { ChatMenuPlan.sections(context).flatMap { $0 }.map(\.id) }
        XCTAssertTrue(ids(context).contains("snooze"))
        XCTAssertEqual(ChatMenuPlan.sections(context).flatMap { $0 }.first { $0.id == "snooze" }?.command, .snooze)
        XCTAssertEqual(ChatMenuPlan.sections(context).flatMap { $0 }.first { $0.id == "snooze" }?.title, "Snooze…")
        context.isSnoozed = true
        XCTAssertFalse(ids(context).contains("snooze"))
        XCTAssertEqual(ChatMenuPlan.sections(context).flatMap { $0 }.first { $0.id == "unsnooze" }?.command, .unsnooze)
        context.isSnoozed = false
        context.remindersEntitled = false
        XCTAssertFalse(ids(context).contains("snooze"), "a plan without reminders has no snooze")
    }

    // MARK: - The command bar

    func testTheCommandBarOffersSnoozeTheSnoozedViewAndDismissAll() async throws {
        let h = try await start(rooms: [withReminder("!a", ts: 300), room("!b", ts: 200)])
        h.script.spaces = [spaceJSON("inbox", chats: 2), spaceJSON("reminders", chats: 1)]
        let spaces = SpacesModel(appModel: h.app, inbox: h.inbox, sleep: { _ in })
        try await waitUntil { !spaces.spaces.isEmpty }
        h.inbox.select("!b")
        let all = CommandSet.all(inbox: h.inbox, spaces: spaces)
        func command(_ id: String) throws -> CourierCommand { try XCTUnwrap(all.first { $0.id == id }, id) }

        let snooze = try command("chat.snooze")
        XCTAssertEqual(snooze.title, "Snooze…")
        XCTAssertTrue(snooze.isEnabled())
        snooze.run()
        XCTAssertEqual(h.inbox.snoozeRequest?.ids, ["!b"], "it opens the Snooze sheet for the open chat")
        XCTAssertFalse(try command("chat.unsnooze").isEnabled(), "nothing here is snoozed")

        let dismiss = try command("inbox.dismissAllReminders")
        XCTAssertEqual(dismiss.confirmation, "Dismiss 1 reminder?", "the bar asks with the count the Reminders space has")
        dismiss.run()
        try await waitUntil { h.count("reminder.clearAll") == 1 }

        try command("inbox.showSnoozed").run()
        XCTAssertEqual(h.inbox.query.space, SnoozeStore.spaceID)
    }
}
