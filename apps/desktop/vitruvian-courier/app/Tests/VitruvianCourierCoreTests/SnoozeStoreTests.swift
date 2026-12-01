// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// What a snooze keeps and gives back: which chats are snoozed and until when, what the Snoozed view and the badge
/// need of them, what is kept across a restart, and the times Snooze offers.
final class SnoozeStoreTests: XCTestCase {
    private var stores: [TestDefaults] = []

    override func tearDown() {
        for store in stores { store.remove() }
        stores = []
    }

    private func defaults() -> UserDefaults {
        let store = TestDefaults()
        stores.append(store)
        return store.defaults
    }

    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func chat(_ id: String, unread: Int = 0, muted: Bool = false, marked: Bool = false) -> InboxRow {
        InboxRow(roomID: id, network: "whatsapp", name: "Chat \(id)", avatarPath: "", isDirect: true, lastTS: 5,
                 preview: "Hello", previewKind: .text, previewMine: false, unread: unread, muted: muted,
                 markedUnread: marked)
    }

    func testSnoozingKeepsTheChatUntilTheTime() {
        let store = SnoozeStore()
        store.snooze([chat("!a"), chat("!b")], until: now.addingTimeInterval(3600), now: now)
        XCTAssertTrue(store.isSnoozed("!a"))
        XCTAssertTrue(store.isSnoozed("!b"))
        XCTAssertFalse(store.isSnoozed("!c"))
        XCTAssertEqual(store.count, 2)
        XCTAssertEqual(store.nextDue, now.addingTimeInterval(3600))
    }

    func testTheSnoozedViewListsTheSoonestFirst() {
        let store = SnoozeStore()
        store.snooze([chat("!late")], until: now.addingTimeInterval(7200), now: now)
        store.snooze([chat("!soon")], until: now.addingTimeInterval(60), now: now)
        XCTAssertEqual(store.ordered.map(\.roomID), ["!soon", "!late"])
    }

    func testExpiringTakesOnlyTheDueOnesAndMarksThemBack() {
        let store = SnoozeStore()
        store.snooze([chat("!due")], until: now.addingTimeInterval(60), now: now)
        store.snooze([chat("!later")], until: now.addingTimeInterval(7200), now: now)
        XCTAssertTrue(store.expire(now: now).isEmpty, "nothing is due yet")
        let due = store.expire(now: now.addingTimeInterval(61))
        XCTAssertEqual(due.map(\.roomID), ["!due"])
        XCTAssertFalse(store.isSnoozed("!due"))
        XCTAssertTrue(store.isSnoozed("!later"))
        XCTAssertEqual(store.returned["!due"], now.addingTimeInterval(61))
        XCTAssertEqual(store.hint(for: "!due"), "Back from snooze")
        store.markSeen("!due")
        XCTAssertNil(store.hint(for: "!due"), "looked at: no longer back from snooze")
    }

    func testSnoozingAgainTakesTheChatOutOfBackFromSnooze() {
        let store = SnoozeStore()
        store.snooze([chat("!a")], until: now.addingTimeInterval(60), now: now)
        _ = store.expire(now: now.addingTimeInterval(61))
        XCTAssertNotNil(store.returned["!a"])
        store.snooze([chat("!a")], until: now.addingTimeInterval(9000), now: now.addingTimeInterval(62))
        XCTAssertNil(store.returned["!a"])
        XCTAssertEqual(store.snoozed["!a"]?.until, now.addingTimeInterval(9000))
    }

    func testUnsnoozingEndsItWithNothingToTellAbout() {
        let store = SnoozeStore()
        store.snooze([chat("!a")], until: now.addingTimeInterval(3600), now: now)
        XCTAssertEqual(store.unsnooze(["!a", "!nope"]).map(\.roomID), ["!a"])
        XCTAssertFalse(store.isSnoozed("!a"))
        XCTAssertTrue(store.returned.isEmpty)
    }

    func testTheHintSaysWhenItComesBack() throws {
        let store = SnoozeStore()
        store.snooze([chat("!a")], until: now.addingTimeInterval(3600), now: now)
        let hint = try XCTUnwrap(store.hint(for: "!a"))
        XCTAssertTrue(hint.hasPrefix("Snoozed until "), hint)
        XCTAssertNil(store.hint(for: "!other"))
    }

    func testARefreshKeepsThePictureOfTheChatCurrent() {
        let store = SnoozeStore()
        store.snooze([chat("!a")], until: now.addingTimeInterval(3600), now: now)
        store.refresh(chat("!a", unread: 3))
        XCTAssertEqual(store.snoozed["!a"]?.row.unread, 3)
        XCTAssertEqual(store.snoozed["!a"]?.until, now.addingTimeInterval(3600), "the time is not touched")
        store.refresh(chat("!not-snoozed", unread: 1))
        XCTAssertNil(store.snoozed["!not-snoozed"], "a chat that isn't snoozed is not added")
    }

    func testWhatTheBadgeWouldHaveCounted() {
        let store = SnoozeStore()
        store.snooze([chat("!read"), chat("!unread", unread: 2), chat("!muted", unread: 1, muted: true),
                      chat("!marked", marked: true)], until: now.addingTimeInterval(3600), now: now)
        XCTAssertEqual(store.unreadCount, 3, "unread, muted-unread and marked unread")
        XCTAssertEqual(store.attentionCount, 2, "the muted one is no badge")
    }

    @MainActor
    func testTheBadgeLeavesOutSnoozedChats() {
        let inbox = Space(spaceID: "inbox", kind: .builtin, chats: 9, unreadChats: 5, attentionChats: 4)
        let store = SnoozeStore()
        XCTAssertEqual(SpacesModel.badgeCount(of: [inbox], mode: .unreadChats, snoozed: store), 4)
        store.snooze([chat("!a", unread: 1), chat("!b", unread: 1, muted: true)], until: now.addingTimeInterval(60), now: now)
        XCTAssertEqual(SpacesModel.badgeCount(of: [inbox], mode: .unreadChats, snoozed: store), 3)
        XCTAssertEqual(SpacesModel.badgeCount(of: [inbox], mode: .allChats, snoozed: store), 3)
        XCTAssertEqual(SpacesModel.badgeCount(of: [inbox], mode: .none, snoozed: store), 0)
        XCTAssertEqual(SpacesModel.badgeCount(of: [inbox], mode: .unreadChats), 4, "no store, no change")
        // Never below nothing, even when the engine's count is behind the store's.
        store.snooze([chat("!c", unread: 1), chat("!d", unread: 1), chat("!e", unread: 1), chat("!f", unread: 1)],
                     until: now.addingTimeInterval(60), now: now)
        XCTAssertEqual(SpacesModel.badgeCount(of: [inbox], mode: .unreadChats, snoozed: store), 0)
    }

    /// The engine counts a chat in an account's or a label's space only if its place is the inbox (spaceCountsSQL's
    /// scopedPlaceRule), and in the inbox only if its account and labels also allow it (Show in Inbox). A snoozed chat
    /// is taken off a count only where the engine counted it.
    @MainActor
    func testASnoozedChatIsTakenOffOnlyWhereTheEngineCountedIt() {
        func snoozedRow(_ id: String, network: String = "signal", labels: [Int64] = [7], direct: Bool = true,
                        archived: Bool = false, lowPriority: Bool = false, hidden: Bool = false,
                        request: Bool = false) -> InboxRow {
            var row = InboxRow(roomID: id, network: network, name: id, avatarPath: "", isDirect: direct, lastTS: 1,
                               preview: "", previewKind: .text, previewMine: false, unread: 1, muted: false,
                               archived: archived, lowPriority: lowPriority, hidden: hidden, request: request)
            row.labels = labels
            return row
        }
        func count(_ rows: [InboxRow], in space: Space, among spaces: [Space] = []) -> Int {
            let store = SnoozeStore()
            store.snooze(rows, until: now.addingTimeInterval(3600), now: now)
            return store.unreadCount(in: space, among: spaces, attentionOnly: false)
        }
        let label = Space(spaceID: "label:7", kind: .label, labelID: 7)
        let account = Space(spaceID: "account:signal", kind: .account, network: "signal")
        let inbox = Space(spaceID: "inbox", kind: .builtin)
        // An archived, low priority, hidden or request chat is not in the inbox place: not counted in an account's
        // space or a label's, so not taken off.
        for place in [snoozedRow("!x", archived: true), snoozedRow("!x", lowPriority: true), snoozedRow("!x", hidden: true),
                      snoozedRow("!x", request: true)] {
            XCTAssertEqual(count([place], in: label), 0)
            XCTAssertEqual(count([place], in: account), 0)
            XCTAssertEqual(count([place], in: inbox), 0)
        }
        // In the inbox place it is.
        XCTAssertEqual(count([snoozedRow("!x")], in: label), 1)
        XCTAssertEqual(count([snoozedRow("!x")], in: account), 1)
        XCTAssertEqual(count([snoozedRow("!x")], in: inbox), 1)
        XCTAssertEqual(count([snoozedRow("!x", network: "whatsapp")], in: account), 0, "another network")
        XCTAssertEqual(count([snoozedRow("!x", labels: [8])], in: label), 0, "another label")
        // Show in Inbox decides the inbox's count only: not an account's or a label's.
        let noneAccount = Space(spaceID: "account:signal", kind: .account, network: "signal", showInInbox: .none)
        XCTAssertEqual(count([snoozedRow("!x")], in: inbox, among: [noneAccount]), 0, "the account keeps its chats out of the inbox")
        XCTAssertEqual(count([snoozedRow("!x")], in: noneAccount, among: [noneAccount]), 1, "but its own space counts them")
        let dmsLabel = Space(spaceID: "label:7", kind: .label, labelID: 7, showInInbox: .dms)
        XCTAssertEqual(count([snoozedRow("!x", direct: true)], in: inbox, among: [dmsLabel]), 1)
        XCTAssertEqual(count([snoozedRow("!x", direct: false)], in: inbox, among: [dmsLabel]), 0, "a group is not let in by Only DMs")
        XCTAssertEqual(count([snoozedRow("!x", direct: false)], in: dmsLabel, among: [dmsLabel]), 1)
        let noneLabel = Space(spaceID: "label:7", kind: .label, labelID: 7, showInInbox: .none)
        XCTAssertEqual(count([snoozedRow("!x", labels: [7, 8])], in: inbox, among: [noneLabel]), 0, "any label can keep it out")
        let all = Space(spaceID: "label:7", kind: .label, labelID: 7, showInInbox: .all)
        XCTAssertEqual(count([snoozedRow("!x")], in: inbox, among: [all]), 1)
        // Other built-in spaces are not adjusted.
        XCTAssertEqual(count([snoozedRow("!x", archived: true)], in: Space(spaceID: "archive", kind: .builtin)), 0)
    }

    func testASnoozeSurvivesARestart() throws {
        let suite = defaults()
        let first = SnoozeStore(defaults: suite)
        first.snooze([chat("!a", unread: 2)], until: now.addingTimeInterval(3600), now: now)
        first.snooze([chat("!b")], until: now.addingTimeInterval(60), now: now)
        _ = first.expire(now: now.addingTimeInterval(61))

        let second = SnoozeStore(defaults: suite)
        XCTAssertEqual(second.snoozed["!a"]?.until, now.addingTimeInterval(3600))
        XCTAssertEqual(second.snoozed["!a"]?.row.unread, 2)
        XCTAssertEqual(second.returned["!b"], now.addingTimeInterval(61), "back from snooze is kept too")
        second.unsnooze(["!a"])
        XCTAssertTrue(SnoozeStore(defaults: suite).snoozed.isEmpty, "an unsnooze is kept")
    }

    func testTheStoreIsPartOfTheInboxPreferences() {
        let suite = defaults()
        let preferences = InboxPreferences(defaults: suite)
        preferences.snooze.snooze([chat("!a")], until: now.addingTimeInterval(3600), now: now)
        XCTAssertTrue(InboxPreferences(defaults: suite).snooze.isSnoozed("!a"))
    }

    func testSnoozingTellsWhichChatsWentQuiet() {
        let store = SnoozeStore()
        var told: [[String]] = []
        let subscription = store.didSnooze.sink { told.append($0) }
        store.snooze([chat("!a"), chat("!b")], until: now.addingTimeInterval(60), now: now)
        XCTAssertEqual(told, [["!a", "!b"]])
        subscription.cancel()
    }

    func testThePresets() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "America/Los_Angeles")!
        let morning = calendar.date(from: DateComponents(year: 2026, month: 12, day: 1, hour: 10))! // a Tuesday
        let presets = SnoozePresets.presets(now: morning, calendar: calendar)
        XCTAssertEqual(presets.map(\.title), ["In an Hour", "This Evening", "Tomorrow Morning", "Next Week"])
        XCTAssertEqual(presets[0].date, morning.addingTimeInterval(3600))
        XCTAssertEqual(presets[1].date, calendar.date(from: DateComponents(year: 2026, month: 12, day: 1, hour: 18)))
        XCTAssertEqual(presets[2].date, calendar.date(from: DateComponents(year: 2026, month: 12, day: 2, hour: 9)))
        XCTAssertEqual(presets[3].date, calendar.date(from: DateComponents(year: 2026, month: 12, day: 7, hour: 9)))
        // This evening has gone by 5pm.
        let evening = calendar.date(from: DateComponents(year: 2026, month: 12, day: 1, hour: 19))!
        XCTAssertEqual(SnoozePresets.presets(now: evening, calendar: calendar).map(\.title),
                       ["In an Hour", "Tomorrow Morning", "Next Week"])
    }
}
