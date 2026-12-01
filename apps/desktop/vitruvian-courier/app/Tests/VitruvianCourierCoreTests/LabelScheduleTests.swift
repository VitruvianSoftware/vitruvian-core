// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// A label's schedule: Active hours (days, from, to), Away, and "Mentions notify while away".
final class LabelScheduleTests: XCTestCase {
    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "America/Los_Angeles")!
        return calendar
    }

    /// December 2026: the 1st is a Tuesday.
    private func time(_ day: Int, _ hour: Int, _ minute: Int = 0) -> Date {
        calendar.date(from: DateComponents(year: 2026, month: 12, day: day, hour: hour, minute: minute))!
    }

    private func schedule(_ change: (inout LabelSchedule) -> Void) -> LabelSchedule {
        var schedule = LabelSchedule()
        change(&schedule)
        return schedule
    }

    func testALabelWithNoScheduleIsNeverQuiet() {
        XCTAssertTrue(LabelSchedule().isUnused)
        XCTAssertFalse(LabelSchedule().isQuiet(at: time(1, 3), calendar: calendar))
    }

    func testAwayIsQuietWhateverTheHours() {
        let away = schedule { $0.away = true }
        XCTAssertTrue(away.isQuiet(at: time(1, 10), calendar: calendar))
        let both = schedule { $0.away = true; $0.activeHoursEnabled = true }
        XCTAssertTrue(both.isQuiet(at: time(1, 10), calendar: calendar), "away wins over being inside the hours")
    }

    func testOutsideTheActiveHoursIsQuiet() {
        let work = schedule { $0.activeHoursEnabled = true } // Monday to Friday, 9 to 5
        XCTAssertFalse(work.isQuiet(at: time(1, 9), calendar: calendar), "Tuesday 9:00 is the start")
        XCTAssertFalse(work.isQuiet(at: time(1, 16, 59), calendar: calendar))
        XCTAssertTrue(work.isQuiet(at: time(1, 17), calendar: calendar), "5:00pm is the end")
        XCTAssertTrue(work.isQuiet(at: time(1, 8, 59), calendar: calendar))
        XCTAssertTrue(work.isQuiet(at: time(5, 12), calendar: calendar), "Saturday is not a day it is active")
        XCTAssertTrue(work.isQuiet(at: time(6, 12), calendar: calendar), "nor Sunday")
    }

    func testHoursThatRunPastMidnight() {
        let night = schedule { $0.activeHoursEnabled = true; $0.days = [3]; $0.fromMinutes = 22 * 60; $0.toMinutes = 6 * 60 }
        XCTAssertFalse(night.isQuiet(at: time(1, 23), calendar: calendar), "Tuesday 11pm")
        XCTAssertFalse(night.isQuiet(at: time(2, 5), calendar: calendar), "Wednesday 5am is still Tuesday's night")
        XCTAssertTrue(night.isQuiet(at: time(2, 7), calendar: calendar))
        XCTAssertTrue(night.isQuiet(at: time(2, 23), calendar: calendar), "Wednesday is no day it is active")
        XCTAssertTrue(night.isQuiet(at: time(1, 12), calendar: calendar))
    }

    func testEqualFromAndToIsTheWholeDay() {
        let allDay = schedule { $0.activeHoursEnabled = true; $0.days = [3]; $0.fromMinutes = 0; $0.toMinutes = 0 }
        XCTAssertFalse(allDay.isQuiet(at: time(1, 3), calendar: calendar))
        XCTAssertTrue(allDay.isQuiet(at: time(2, 3), calendar: calendar))
    }

    func testNoDaysSelectedIsNeverActive() {
        let none = schedule { $0.activeHoursEnabled = true; $0.days = [] }
        XCTAssertTrue(none.isQuiet(at: time(1, 12), calendar: calendar))
    }

    private func chat(labels: [Int64]) -> InboxRow {
        InboxRow(roomID: "!a", network: "whatsapp", name: "Chat", avatarPath: "", isDirect: true, lastTS: 0, preview: "",
                 previewKind: .text, previewMine: false, unread: 1, muted: false, labels: labels)
    }

    func testAQuietLabelSilencesItsChatsAndLetsMentionsThrough() {
        let schedules = LabelSchedules()
        schedules.set(schedule { $0.away = true }, for: 5)
        let now = time(1, 12)
        XCTAssertTrue(schedules.silences(room: chat(labels: [5]), mentionsMe: false, at: now, calendar: calendar))
        XCTAssertFalse(schedules.silences(room: chat(labels: [5]), mentionsMe: true, at: now, calendar: calendar),
                       "Mentions notify while away is on by default")
        XCTAssertFalse(schedules.silences(room: chat(labels: [6]), mentionsMe: false, at: now, calendar: calendar),
                       "another label has no schedule")
        XCTAssertFalse(schedules.silences(room: chat(labels: []), mentionsMe: false, at: now, calendar: calendar))
        // With the toggle off a mention is quiet too.
        schedules.set(schedule { $0.away = true; $0.mentionsNotifyWhileAway = false }, for: 5)
        XCTAssertTrue(schedules.silences(room: chat(labels: [5]), mentionsMe: true, at: now, calendar: calendar))
    }

    func testAnyOneQuietLabelOfSeveralIsEnough() {
        let schedules = LabelSchedules()
        schedules.set(schedule { $0.away = true }, for: 5)
        XCTAssertTrue(schedules.silences(room: chat(labels: [4, 5]), mentionsMe: false, at: time(1, 12), calendar: calendar))
    }

    func testTheQuietLabelsAtATime() {
        let schedules = LabelSchedules()
        schedules.set(schedule { $0.activeHoursEnabled = true }, for: 1)
        schedules.set(schedule { $0.away = true }, for: 2)
        XCTAssertEqual(schedules.quietLabelIDs(at: time(1, 12), calendar: calendar), [2])
        XCTAssertEqual(schedules.quietLabelIDs(at: time(1, 20), calendar: calendar), [1, 2])
    }

    func testSchedulesAreKeptAcrossARestart() {
        let store = TestDefaults()
        defer { store.remove() }
        LabelSchedules(defaults: store.defaults).set(schedule {
            $0.activeHoursEnabled = true
            $0.days = [2, 4]
            $0.fromMinutes = 8 * 60 + 30
            $0.mentionsNotifyWhileAway = false
        }, for: 9)
        let loaded = LabelSchedules(defaults: store.defaults).schedule(for: 9)
        XCTAssertTrue(loaded.activeHoursEnabled)
        XCTAssertEqual(loaded.days, [2, 4])
        XCTAssertEqual(loaded.fromMinutes, 510)
        XCTAssertFalse(loaded.mentionsNotifyWhileAway)
        // A schedule put back to nothing is forgotten.
        let schedules = LabelSchedules(defaults: store.defaults)
        schedules.set(LabelSchedule(), for: 9)
        XCTAssertTrue(LabelSchedules(defaults: store.defaults).schedules.isEmpty)
    }

    func testTheSchedulesAreOnTheInboxPreferences() {
        let store = TestDefaults()
        defer { store.remove() }
        InboxPreferences(defaults: store.defaults).labelSchedules.set(schedule { $0.away = true }, for: 3)
        XCTAssertTrue(InboxPreferences(defaults: store.defaults).labelSchedules.schedule(for: 3).away)
    }

    func testAMentionIsReadFromTheEventsMentions() throws {
        func event(_ mentions: String) throws -> Event {
            var json = message("$1", ts: 1, text: "hi")
            json["content"] = [
                "msgtype": "m.text", "body": "hi",
                "m.mentions": try JSONSerialization.jsonObject(with: Data(mentions.utf8)),
            ]
            return try JSONDecoder().decode(Event.self, from: JSONSerialization.data(withJSONObject: json))
        }
        XCTAssertTrue(NotificationPolicy.mentionsMe(try event("{\"user_ids\": [\"\(Timeline.meUserID)\"]}")))
        XCTAssertTrue(NotificationPolicy.mentionsMe(try event("{\"room\": true}")), "@room mentions everyone")
        XCTAssertFalse(NotificationPolicy.mentionsMe(try event("{\"user_ids\": [\"@someone:else\"]}")))
        XCTAssertFalse(NotificationPolicy.mentionsMe(try event("{\"room\": false}")))
        var plain = message("$2", ts: 1, text: "hi")
        plain["content"] = ["msgtype": "m.text", "body": "hi"]
        XCTAssertFalse(NotificationPolicy.mentionsMe(
            try JSONDecoder().decode(Event.self, from: JSONSerialization.data(withJSONObject: plain))))
    }

    // MARK: - Who "me" is in a mention

    private func account(_ network: String, logins: [(id: String, name: String, own: [String])]) -> Account {
        Account(network: network, displayName: network, flows: [], state: .connected,
                logins: logins.map { Login(accountID: $0.id, remoteName: $0.name, state: .connected, ownMentionIDs: $0.own) })
    }

    private func room(_ network: String, loginName: String = "") -> InboxRow {
        InboxRow(roomID: "!a", network: network, name: "Chat", avatarPath: "", isDirect: false, lastTS: 0, preview: "",
                 previewKind: .text, previewMine: false, unread: 1, muted: false, loginName: loginName)
    }

    private func mention(_ userIDs: [String], room: Bool = false) throws -> Event {
        var json = message("$m", ts: 1, text: "hi")
        json["content"] = ["msgtype": "m.text", "body": "hi", "m.mentions": ["user_ids": userIDs, "room": room]]
        return try JSONDecoder().decode(Event.self, from: JSONSerialization.data(withJSONObject: json))
    }

    /// The IDs come from the engine (`own_mention_ids`): nothing is built from an account ID here.
    func testAGoogleChatMentionOfMeIsRecognisedByTheIDTheEngineSays() throws {
        let accounts = [account("gchat", logins: [(id: "104829375610293847561", name: "me@example.com",
                                                   own: ["@me:courier.local", "@gchat_104829375610293847561:courier.local"])])]
        let ids = OwnMentionIDs.userIDs(for: room("gchat"), accounts: accounts)
        XCTAssertEqual(ids, [Timeline.meUserID, "@gchat_104829375610293847561:courier.local"])
        XCTAssertTrue(NotificationPolicy.mentionsMe(try mention(["@gchat_104829375610293847561:courier.local"]), ownIDs: ids))
        XCTAssertFalse(NotificationPolicy.mentionsMe(try mention(["@gchat_999:courier.local"]), ownIDs: ids), "someone else")
        XCTAssertTrue(NotificationPolicy.mentionsMe(try mention([], room: true), ownIDs: ids), "@room")
        // With only the engine's own `@me` known, the Google Chat mention would have been missed.
        XCTAssertFalse(NotificationPolicy.mentionsMe(try mention(["@gchat_104829375610293847561:courier.local"])))
        // The ID is the engine's word, whatever its shape: it is compared, never rebuilt.
        let odd = [account("slack", logins: [(id: "T01ABC-U02XYZ", name: "Acme", own: ["@me:courier.local", "@slack_whatever:courier.local"])])]
        XCTAssertEqual(OwnMentionIDs.userIDs(for: room("slack"), accounts: odd), [Timeline.meUserID, "@slack_whatever:courier.local"])
    }

    func testAnEngineThatSaysNothingLeavesOnlyTheSignedInUser() throws {
        let accounts = [account("whatsapp", logins: [(id: "15551234567", name: "+1 555", own: [])])]
        XCTAssertEqual(OwnMentionIDs.userIDs(for: room("whatsapp"), accounts: accounts), [Timeline.meUserID],
                       "an older engine: as before")
        let ids = OwnMentionIDs.userIDs(for: room("whatsapp"), accounts: accounts)
        XCTAssertTrue(NotificationPolicy.mentionsMe(try mention([Timeline.meUserID]), ownIDs: ids), "a bridge writes @me for me")
        XCTAssertFalse(NotificationPolicy.mentionsMe(try mention(["@whatsapp_15559999999:courier.local"]), ownIDs: ids))
    }

    func testTheRoomsOwnAccountIsTheOneThatIsMe() {
        let accounts = [account("gchat", logins: [
            (id: "111", name: "Work", own: ["@me:courier.local", "@gchat_111:courier.local"]),
            (id: "222", name: "Home", own: ["@me:courier.local", "@gchat_222:courier.local"]),
        ])]
        XCTAssertEqual(OwnMentionIDs.userIDs(for: room("gchat", loginName: "Home"), accounts: accounts),
                       [Timeline.meUserID, "@gchat_222:courier.local"])
        XCTAssertEqual(OwnMentionIDs.userIDs(for: room("gchat"), accounts: accounts),
                       [Timeline.meUserID, "@gchat_111:courier.local", "@gchat_222:courier.local"],
                       "a chat that doesn't say which account: any of them")
        XCTAssertEqual(OwnMentionIDs.userIDs(for: room("signal"), accounts: accounts), [Timeline.meUserID])
    }

    func testTheLoginCarriesTheEnginesOwnMentionIDs() throws {
        let json = """
        {"account_id": "1", "remote_name": "x", "state": "CONNECTED", "error": "", "can_create_group": true,
         "can_lookup_email": false, "own_mention_ids": ["@me:courier.local", "@gchat_1:courier.local"]}
        """
        let login = try JSONDecoder().decode(Login.self, from: Data(json.utf8))
        XCTAssertEqual(login.ownMentionIDs, ["@me:courier.local", "@gchat_1:courier.local"])
        let old = #"{"account_id": "1", "remote_name": "x", "state": "CONNECTED", "error": ""}"#
        XCTAssertEqual(try JSONDecoder().decode(Login.self, from: Data(old.utf8)).ownMentionIDs, [], "an engine without it")
        let again = try JSONDecoder().decode(Login.self, from: JSONEncoder().encode(login))
        XCTAssertEqual(again, login)
    }

    // MARK: - A chat with two labels

    func testWithTwoQuietLabelsAMentionGetsThroughOnlyIfBothAllowIt() {
        let schedules = LabelSchedules()
        schedules.set(schedule { $0.away = true }, for: 1) // lets mentions through (the default)
        schedules.set(schedule { $0.away = true; $0.mentionsNotifyWhileAway = false }, for: 2)
        let now = time(1, 12)
        let both = chat(labels: [1, 2])
        XCTAssertTrue(schedules.silences(room: both, mentionsMe: true, at: now, calendar: calendar),
                      "label 2 keeps even a mention quiet")
        XCTAssertTrue(schedules.silences(room: both, mentionsMe: false, at: now, calendar: calendar))
        // A label that is not quiet doesn't count either way.
        let active = LabelSchedules()
        active.set(schedule { $0.away = true }, for: 1)
        active.set(schedule { $0.activeHoursEnabled = true; $0.days = [3]; $0.fromMinutes = 0; $0.toMinutes = 0
            $0.mentionsNotifyWhileAway = false }, for: 2)
        XCTAssertFalse(active.silences(room: both, mentionsMe: true, at: now, calendar: calendar),
                       "label 2 is active now, so only label 1 is quiet, and it lets the mention through")
        XCTAssertTrue(active.silences(room: both, mentionsMe: false, at: now, calendar: calendar))
    }
}
