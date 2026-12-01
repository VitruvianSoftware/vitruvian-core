// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// A snoozed chat, and a chat in a label that is away, make no notification; a snooze that ends makes one. Against a
/// stand-in engine and a fake notification centre, as the coordinator's other tests.
@MainActor
final class NotificationQuietTests: XCTestCase {
    private var servers: [TestEngineServer] = []
    private var stores: [TestDefaults] = []

    override func tearDown() async throws {
        AppLockGate.shared.resetForTesting()
        for server in servers { server.stop() }
        for store in stores { store.remove() }
        servers = []
        stores = []
    }

    private let connectedMillis: Int64 = 2_000_000

    private struct Harness {
        let script: NotificationScript
        let server: TestEngineServer
        let app: AppModel
        let delivery: FakeDelivery
        let coordinator: NotificationCoordinator
        let clock: FakeClock
        let preferences: InboxPreferences
        let rows: Rows
    }

    @MainActor
    final class Rows {
        var rows: [String: InboxRow] = ["!a": inboxRow("!a", name: "Chat A")]
    }

    private func start() async throws -> Harness {
        let script = NotificationScript()
        let server = try TestEngineServer(handler: script.handle)
        servers.append(server)
        let launcher = FakeLauncher { _, process in process.printReady(socket: server.path) }
        let supervisor = EngineSupervisor(
            enginePath: "/Applications/Vitruvian Courier.app/Contents/Helpers/vitruvian-courier-engine",
            dataDir: URL(fileURLWithPath: "/tmp/vitruvian-courier-test-data"), environment: [:], launcher: launcher,
            credentials: InMemoryCredentialStore(), clientName: "Vitruvian Courier/test", timing: FakeTime().timing())
        let clock = FakeClock(millis: connectedMillis)
        let app = AppModel(supervisor: supervisor, clock: { clock.date })
        let delivery = FakeDelivery()
        let rows = Rows()
        let store = TestDefaults()
        stores.append(store)
        let preferences = InboxPreferences(defaults: store.defaults)
        let coordinator = NotificationCoordinator(
            appModel: app, delivery: delivery, row: { rows.rows[$0] }, isLooking: { false },
            restoreDraft: { _, _, _ in }, showWindow: {}, preferences: preferences, window: 0.02,
            clock: { clock.date }, defaults: store.defaults)
        app.start()
        try await waitUntil { app.client != nil }
        return Harness(script: script, server: server, app: app, delivery: delivery, coordinator: coordinator,
                       clock: clock, preferences: preferences, rows: rows)
    }

    /// Waits until the chat has been read `fetches` times in all and the coordinator has dealt with every read.
    private func settle(_ h: Harness, fetches: Int) async throws {
        try await waitUntil { h.server.receivedMethods().filter { $0 == "room.events" }.count >= fetches }
        try await waitUntil { h.coordinator.isQuietForTesting }
    }

    private var live: Int64 { connectedMillis + 1000 }

    func testASnoozedChatMakesNoNotificationAndAnUnsnoozedOneDoes() async throws {
        let h = try await start()
        h.clock.advance(seconds: 5)
        h.preferences.snooze.snooze([inboxRow("!a", name: "Chat A")], until: h.clock.date.addingTimeInterval(3600),
                                    now: h.clock.date)
        h.script.events["!a"] = [message("$1", ts: live, text: "psst")]
        h.server.notify(["kind": "event", "room_id": "!a", "event_id": "$1"])
        try await settle(h, fetches: 1)
        XCTAssertTrue(h.delivery.delivered.isEmpty, "snoozed: quiet")

        // The same chat, snooze ended: a message tells as it always did.
        h.preferences.snooze.unsnooze(["!a"])
        h.script.events["!a"] = [message("$2", ts: live + 10, text: "hello?")]
        h.server.notify(["kind": "event", "room_id": "!a", "event_id": "$2"])
        try await settle(h, fetches: 2)
        XCTAssertEqual(h.delivery.delivered.map(\.eventID), ["$2"])
        await h.app.stop()
    }

    func testSnoozingTakesDownWhatTheChatHadOnScreen() async throws {
        let h = try await start()
        h.preferences.snooze.snooze([inboxRow("!a", name: "Chat A")], until: h.clock.date.addingTimeInterval(3600),
                                    now: h.clock.date)
        XCTAssertEqual(h.delivery.cleared, ["!a"])
        await h.app.stop()
    }

    func testAChatInAnAwayLabelIsQuietExceptForAMention() async throws {
        let h = try await start()
        h.clock.advance(seconds: 5)
        var chat = inboxRow("!a", name: "Chat A")
        chat.labels = [5]
        h.rows.rows["!a"] = chat
        var schedule = LabelSchedule()
        schedule.away = true
        h.preferences.labelSchedules.set(schedule, for: 5)

        h.script.events["!a"] = [message("$1", ts: live, text: "anyone?")]
        h.server.notify(["kind": "event", "room_id": "!a", "event_id": "$1"])
        try await settle(h, fetches: 1)
        XCTAssertTrue(h.delivery.delivered.isEmpty, "away: quiet")

        var mention = message("$2", ts: live + 10, text: "@you ping")
        mention["content"] = ["msgtype": "m.text", "body": "@you ping",
                              "m.mentions": ["user_ids": [Timeline.meUserID]]]
        h.script.events["!a"] = [mention]
        h.server.notify(["kind": "event", "room_id": "!a", "event_id": "$2"])
        try await settle(h, fetches: 2)
        XCTAssertEqual(h.delivery.delivered.map(\.eventID), ["$2"], "an @-mention gets through")

        // With "Mentions notify while away" off the mention is quiet too.
        schedule.mentionsNotifyWhileAway = false
        h.preferences.labelSchedules.set(schedule, for: 5)
        mention["event_id"] = "$3"
        h.script.events["!a"] = [mention]
        h.server.notify(["kind": "event", "room_id": "!a", "event_id": "$3"])
        try await settle(h, fetches: 3)
        XCTAssertEqual(h.delivery.delivered.map(\.eventID), ["$2"])

        // Away off: the label's chats make noise again.
        schedule.away = false
        h.preferences.labelSchedules.set(schedule, for: 5)
        h.script.events["!a"] = [message("$4", ts: live + 30, text: "back")]
        h.server.notify(["kind": "event", "room_id": "!a", "event_id": "$4"])
        try await settle(h, fetches: 4)
        XCTAssertEqual(h.delivery.delivered.map(\.eventID), ["$2", "$4"])
        await h.app.stop()
    }

    func testAChatWithoutThatLabelIsNotQuiet() async throws {
        let h = try await start()
        h.clock.advance(seconds: 5)
        var schedule = LabelSchedule()
        schedule.away = true
        h.preferences.labelSchedules.set(schedule, for: 5)
        h.script.events["!a"] = [message("$1", ts: live, text: "hi")]
        h.server.notify(["kind": "event", "room_id": "!a", "event_id": "$1"])
        try await waitUntil { h.delivery.delivered.count == 1 }
        await h.app.stop()
    }

    func testASnoozeThatEndedIsToldAsABackFromSnoozeReminder() async throws {
        let h = try await start()
        h.coordinator.announceSnoozeEnded(inboxRow("!a", name: "Chat A"))
        let told = try XCTUnwrap(h.delivery.delivered.first)
        XCTAssertEqual(told.title, "Chat A")
        XCTAssertEqual(told.body, "Back from snooze")
        XCTAssertEqual(told.category, .reminder, "the buttons a reminder has: no Reply")
        XCTAssertEqual(told.roomID, "!a")
        // Each one has an id of its own, so one never replaces another.
        h.coordinator.announceSnoozeEnded(inboxRow("!a", name: "Chat A"))
        XCTAssertEqual(Set(h.delivery.delivered.map(\.eventID)).count, 2)
        await h.app.stop()
    }

    func testTheLockRedactsASnoozeNotification() async throws {
        let content = NotificationPolicy.snoozeEndedContent(room: inboxRow("!a", name: "Private Chat"))
        let redacted = NotificationPolicy.redactIfLocked(content, isLocked: true)
        XCTAssertNotEqual(redacted.title, "Private Chat")
    }
}
