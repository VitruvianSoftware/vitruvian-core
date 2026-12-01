// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// The banner for a call that is ringing: only a call that rings now shows one, it names who and where, it goes when
/// the call is over or 30 seconds pass, and the coordinator feeds it from the notices it reads.
@MainActor
final class IncomingCallTests: XCTestCase {
    private var servers: [TestEngineServer] = []

    /// The app started at this moment, in ms.
    private let launchMillis: Int64 = 10_000_000

    private func callEvent(_ id: String, at ts: Int64, state: String = "ringing", media: String = "voice",
                           room: String = "!a", mine: Bool = false, sender: String = "@ana:courier.local",
                           senderName: String = "Ana Example") throws -> Event {
        let json: [String: Any] = [
            "event_id": id, "room_id": room, "sender": mine ? Timeline.meUserID : sender, "sender_name": senderName,
            "sender_avatar_path": "", "mine": mine, "type": "m.room.message",
            "content": [
                "msgtype": "m.notice", "body": "Incoming call. Use the WhatsApp app to answer.",
                "com.beeper.action_message": ["type": "call"],
                "fi.courier.call": ["state": state, "media": media],
            ] as [String: Any],
            "ts": ts, "seq": 1, "status": "sent", "status_reason": "", "media_path": "", "bookmarked": false,
            "poll": NSNull(), "thread": NSNull(), "expires_at": 0, "delivered": false, "read_by": [[String: Any]](),
        ]
        return try JSONDecoder().decode(Event.self, from: JSONSerialization.data(withJSONObject: json))
    }

    private func makeModel(nowMillis: Int64? = nil) -> (IncomingCallModel, FakeClock, ManualNotificationScheduler) {
        let clock = FakeClock(millis: nowMillis ?? launchMillis + 5_000)
        let scheduler = ManualNotificationScheduler()
        let model = IncomingCallModel(launchedAt: Date(timeIntervalSince1970: Double(launchMillis) / 1000),
                                      clock: { clock.date }, scheduler: scheduler)
        return (model, clock, scheduler)
    }

    private func direct(_ name: String = "Ana Example", network: String = "whatsapp") -> InboxRow {
        var row = inboxRow("!a", name: name)
        row.network = network
        return row
    }

    // MARK: - What makes a banner

    func testARingingCallNamesWhoAndWhere() throws {
        let (model, _, _) = makeModel()
        model.observe(try callEvent("$1", at: launchMillis + 4_000), in: direct())
        let call = try XCTUnwrap(model.current)
        XCTAssertEqual(call.roomID, "!a")
        XCTAssertEqual(call.caller, "Ana Example")
        XCTAssertEqual(call.title, "Ana Example is calling on WhatsApp")
        XCTAssertEqual(call.answerTitle, "Open WhatsApp to answer")
        XCTAssertEqual(call.answerApp?.url.absoluteString, "whatsapp://")
    }

    func testEachNetworkSendsThePersonToItsOwnApp() {
        XCTAssertEqual(CallAnswerApp.of(network: "signal")?.url.absoluteString, "sgnl://")
        XCTAssertEqual(CallAnswerApp.of(network: "telegram")?.url.absoluteString, "tg://")
        XCTAssertEqual(CallAnswerApp.of(network: "facebook")?.name, "Messenger")
        // Where the app isn't installed, the network's website; Signal has none.
        XCTAssertEqual(CallAnswerApp.of(network: "whatsapp")?.webURL?.absoluteString, "https://web.whatsapp.com")
        XCTAssertEqual(CallAnswerApp.of(network: "telegram")?.webURL?.absoluteString, "https://web.telegram.org")
        XCTAssertEqual(CallAnswerApp.of(network: "facebook")?.webURL?.absoluteString, "https://www.messenger.com")
        XCTAssertNil(CallAnswerApp.of(network: "signal")?.webURL)
        // No known app: the button opens the chat instead.
        let call = IncomingCall(id: "$1", roomID: "!a", network: "slack", caller: "Sam", avatarPath: "", initials: "S",
                                identity: "x", media: .unknown)
        XCTAssertNil(call.answerApp)
        XCTAssertEqual(call.answerTitle, "Open chat")
        XCTAssertEqual(call.title, "Sam is calling on Slack")
    }

    func testOnlyANewRingingCallShowsABanner() throws {
        let (model, clock, _) = makeModel()
        // History from long before the app started (more than a minute) never rings.
        model.observe(try callEvent("$old", at: launchMillis - 61_000), in: direct())
        XCTAssertNil(model.current, "a notice from before the app started is history")
        // Rung 25 seconds ago, which is before the app started but inside the minute's grace: it still rings.
        model.observe(try callEvent("$edge", at: launchMillis - 20_000), in: direct())
        XCTAssertEqual(model.current?.id, "$edge")
        model.dismiss()

        // A notice already more than 30 seconds old would stay up for nothing: the call is over by now.
        clock.advance(seconds: 60)
        model.observe(try callEvent("$stale", at: launchMillis + 1_000), in: direct())
        XCTAssertNil(model.current, "a call that rang a minute ago has stopped ringing")

        // Mine, a group call that started, and a call the notification policy would not announce never make one.
        let now = launchMillis + 65_000
        model.observe(try callEvent("$mine", at: now, mine: true), in: direct())
        model.observe(try callEvent("$started", at: now, state: "started", media: "video"), in: direct())
        model.observe(try callEvent("$silent", at: now), in: direct(), notifies: false)
        XCTAssertNil(model.current)
    }

    func testAGroupCallNamesWhoStartedIt() throws {
        let (model, _, _) = makeModel()
        var group = direct("Book club", network: "signal")
        group.isDirect = false
        model.observe(try callEvent("$1", at: launchMillis + 4_000, senderName: "Sam Rivera"), in: group)
        XCTAssertEqual(model.current?.caller, "Sam Rivera")
        XCTAssertEqual(model.current?.title, "Sam Rivera is calling on Signal")
    }

    func testTheSameNoticeShowsOnceAndANewerCallReplacesTheBanner() throws {
        let (model, _, _) = makeModel()
        let first = try callEvent("$1", at: launchMillis + 4_000)
        model.observe(first, in: direct())
        model.dismiss()
        model.observe(first, in: direct())
        XCTAssertNil(model.current, "a dismissed notice does not come back when it is read again")
        model.observe(try callEvent("$2", at: launchMillis + 4_500), in: direct("Ana"))
        model.observe(try callEvent("$3", at: launchMillis + 4_800, room: "!b"), in: direct("Bo"))
        XCTAssertEqual(model.current?.id, "$3")
    }

    // MARK: - How it goes

    func testTheBannerGoesWhenTheCallIsOver() throws {
        let (model, _, _) = makeModel()
        model.observe(try callEvent("$1", at: launchMillis + 4_000), in: direct())
        // Another chat's call ending leaves it.
        model.observe(try callEvent("$other", at: launchMillis + 4_500, state: "ended", room: "!b"), in: direct())
        XCTAssertNotNil(model.current)
        for state in ["missed", "ended", "declined", "dropped"] {
            model.observe(try callEvent("$r-\(state)", at: launchMillis + 4_000), in: direct())
            XCTAssertNotNil(model.current, "ringing again after \(state)")
            model.observe(try callEvent("$e-\(state)", at: launchMillis + 4_900, state: state), in: direct())
            XCTAssertNil(model.current, "\(state) takes the banner down")
        }
    }

    func testTheBannerGoesAfterThirtySecondsOfRinging() async throws {
        let (model, _, scheduler) = makeModel()
        // It rang 10 seconds ago: 20 seconds are left.
        model.observe(try callEvent("$1", at: launchMillis - 5_000), in: direct())
        XCTAssertNotNil(model.current)
        await scheduler.advance(by: 19)
        XCTAssertNotNil(model.current, "still ringing at 29 seconds")
        await scheduler.advance(by: 1.5)
        XCTAssertNil(model.current, "gone by 30")

        // A dismissed banner's timer does not take a newer one down.
        model.observe(try callEvent("$2", at: launchMillis + 4_900), in: direct())
        model.dismiss()
        model.observe(try callEvent("$3", at: launchMillis + 5_000, room: "!b"), in: direct("Bo"))
        await scheduler.advance(by: 29)
        XCTAssertEqual(model.current?.id, "$3")
    }

    // MARK: - From the coordinator

    /// A coordinator on a stand-in engine, with the banner it feeds. `chat` is the row it reads for "!a".
    private struct Rig {
        let server: TestEngineServer
        let script: NotificationScript
        let app: AppModel
        let calls: IncomingCallModel
        let coordinator: NotificationCoordinator
        let preferences: InboxPreferences
        let defaults: TestDefaults
    }

    private var rigs: [TestDefaults] = []

    private func rig(chat: InboxRow = inboxRow("!a", name: "Ana Example"), looking: Bool = false) async throws -> Rig {
        let script = NotificationScript()
        let server = try TestEngineServer(handler: script.handle)
        servers.append(server)
        let launcher = FakeLauncher { _, process in process.printReady(socket: server.path) }
        let supervisor = EngineSupervisor(
            enginePath: "/Applications/Vitruvian Courier.app/Contents/Helpers/vitruvian-courier-engine",
            dataDir: URL(fileURLWithPath: "/tmp/vitruvian-courier-test-data"), environment: [:], launcher: launcher,
            credentials: InMemoryCredentialStore(), clientName: "Vitruvian Courier/test", timing: FakeTime().timing())
        let clock = FakeClock(millis: launchMillis + 5_000)
        let app = AppModel(supervisor: supervisor, clock: { clock.date })
        let defaults = TestDefaults()
        rigs.append(defaults)
        let preferences = InboxPreferences(defaults: defaults.defaults)
        let calls = IncomingCallModel(launchedAt: Date(timeIntervalSince1970: Double(launchMillis) / 1000),
                                      clock: { clock.date }, scheduler: ManualNotificationScheduler())
        let coordinator = NotificationCoordinator(
            appModel: app, delivery: FakeDelivery(), row: { _ in chat },
            isLooking: { looking }, restoreDraft: { _, _, _ in }, showWindow: {},
            preferences: preferences, window: 0.02, clock: { clock.date },
            defaults: defaults.defaults, incomingCalls: calls)
        app.start()
        try await waitUntil { app.client != nil }
        script.rooms = [inboxRowJSON("!a", name: chat.name)]
        return Rig(server: server, script: script, app: app, calls: calls, coordinator: coordinator,
                   preferences: preferences, defaults: defaults)
    }

    override func tearDown() async throws {
        for server in servers { server.stop() }
        servers = []
        for store in rigs { store.remove() }
        rigs = []
    }

    private func ring(_ r: Rig, _ id: String, at ts: Int64, state: String = "ringing") throws {
        r.script.events["!a"] = [try callJSON(id, at: ts, state: state)]
        r.server.notify(["kind": "event", "room_id": "!a", "event_id": id])
    }

    /// Lets the coordinator read what was notified (the chat has been read, and it has dealt with it).
    private func settled(_ r: Rig, reads: Int) async throws {
        try await waitUntil { r.server.receivedMethods().filter { $0 == "room.events" }.count >= reads }
        try await waitUntil { r.coordinator.isQuietForTesting }
    }

    func testTheCoordinatorShowsALiveRingAndIgnoresBackfill() async throws {
        let r = try await rig()
        // A notice from before the app started, seen for the first time now: history, no banner.
        try ring(r, "$old", at: launchMillis - 120_000)
        try await settled(r, reads: 1)
        XCTAssertNil(r.calls.current)

        // A call that rings now.
        try ring(r, "$live", at: launchMillis + 5_000) // the app connected at +5 s: anything earlier is not live
        try await waitUntil { r.calls.current?.id == "$live" }
        XCTAssertEqual(r.calls.current?.title, "Ana Example is calling on WhatsApp")

        // The notice that it was missed takes it down.
        try ring(r, "$missed", at: launchMillis + 5_000, state: "missed")
        try await waitUntil { r.calls.current == nil }
        await r.app.stop()
    }

    /// The banner follows what NotificationPolicy decides for the same event: whatever keeps a message from notifying
    /// keeps a call from making a banner.
    func testTheBannerFollowsTheNotificationSettings() async throws {
        // Each case: how the settings or the chat are set, and so whether a ring in that chat shows a banner.
        struct Case {
            let name: String
            var row = inboxRow("!a", name: "Ana Example")
            var looking = false
            var configure: (NotificationPreferences) -> Void = { _ in }
            var shows = false
        }
        var mutedByLabel = inboxRow("!a", name: "Ana Example")
        mutedByLabel.mutedBy = .label
        var lowPriority = inboxRow("!a", name: "Ana Example")
        lowPriority.lowPriority = true
        var group = inboxRow("!a", name: "Book club", direct: false)
        group.network = "whatsapp"
        let cases: [Case] = [
            Case(name: "defaults", shows: true),
            Case(name: "chat muted", row: inboxRow("!a", name: "Ana Example", muted: true)),
            Case(name: "muted by a label", row: mutedByLabel),
            Case(name: "low priority", row: lowPriority),
            Case(name: "message notifications off", configure: { $0.messageNotificationsEnabled = false }),
            Case(name: "group notifications off leave a direct call alone", configure: { $0.groupNotificationsEnabled = false },
                 shows: true),
            Case(name: "group notifications off", row: group, configure: { $0.groupNotificationsEnabled = false }),
            Case(name: "account switched off", configure: {
                $0.accountOverrides = ["whatsapp": AccountNotificationOverride(enabled: false)]
            }),
            Case(name: "the chat in front, looked at", looking: true),
            Case(name: "the chat in front, looked at, with notify in focus on", looking: true,
                 configure: { $0.notifyWhenInFocus = true }, shows: true),
        ]
        for c in cases {
            var open = c.row
            open.roomID = "!a"
            let r = try await rig(chat: open, looking: c.looking)
            c.configure(r.coordinator.notificationPreferences)
            if c.looking { r.app.selectedRoomID = "!a" }
            try ring(r, "$live", at: launchMillis + 5_000) // the app connected at +5 s: anything earlier is not live
            try await settled(r, reads: 1)
            XCTAssertEqual(r.calls.current != nil, c.shows, c.name)
            await r.app.stop()
        }
    }

    private func callJSON(_ id: String, at ts: Int64, state: String) throws -> [String: Any] {
        [
            "event_id": id, "room_id": "!a", "sender": "@ana:courier.local", "sender_name": "Ana Example",
            "sender_avatar_path": "", "mine": false, "type": "m.room.message",
            "content": [
                "msgtype": "m.notice", "body": "x", "com.beeper.action_message": ["type": "call"],
                "fi.courier.call": ["state": state, "media": "voice"],
            ] as [String: Any],
            "ts": ts, "seq": 1, "status": "sent", "status_reason": "", "media_path": "", "bookmarked": false,
            "poll": NSNull(), "thread": NSNull(), "expires_at": 0, "delivered": false, "read_by": [[String: Any]](),
        ]
    }
}
