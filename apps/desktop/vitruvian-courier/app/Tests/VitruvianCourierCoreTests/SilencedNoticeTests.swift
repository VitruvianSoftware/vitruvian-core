// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// "<Name> has notifications silenced", above the composer of a one-to-one chat: asked of the engine (room.silenced)
/// only for networks that can say, shown while it is true, and gone with the chat or when the silence ends.
@MainActor
final class SilencedNoticeTests: XCTestCase {
    private var harnesses: [ConversationHarness] = []
    private let now = Date(timeIntervalSince1970: 1_760_600_600)

    override func tearDown() async throws {
        for harness in harnesses { await harness.stop() }
        harnesses = []
    }

    private func start(rows: [String: InboxRow], clock: TestClock? = nil) async throws -> ConversationHarness {
        var events: [String: [[String: Any]]] = [:]
        var features: [String: [String: Any]] = [:]
        for id in rows.keys {
            events[id] = [textEvent(id: "$\(id)1", room: id, at: 1)]
            features[id] = featuresJSON()
        }
        let h = try await startConversation(events, features: features, rows: rows, now: { clock?.date ?? self.now })
        harnesses.append(h)
        return h
    }

    private func silenced(until: Date?) -> TestEngineServer.Reply {
        .result(["known": true, "silenced": true, "until_ms": until.map { Int64($0.timeIntervalSince1970 * 1000) } ?? 0])
    }

    func testASilencedPersonOnSlackShowsTheNotice() async throws {
        let h = try await start(rows: ["!s": chatRow("!s", name: "Ana Example", network: "slack")])
        h.script.overrides["room.silenced"] = silenced(until: now.addingTimeInterval(3600))
        try await h.open("!s")
        try await waitUntil { h.conversation.silencedNotice != nil }
        XCTAssertEqual(h.conversation.silencedNotice?.text, "Ana Example has notifications silenced")
        XCTAssertEqual(dicts(h.server.receivedParams("room.silenced")), dicts([["room_id": "!s"]]))
    }

    func testNetworksThatCannotSayAreNeverAsked() async throws {
        let h = try await start(rows: [
            "!w": chatRow("!w", name: "Ann", network: "whatsapp"),
            "!g": chatRow("!g", name: "Team", network: "slack", direct: false),
        ])
        h.script.overrides["room.silenced"] = silenced(until: nil)
        try await h.open("!w")
        try await h.open("!g")
        XCTAssertEqual(h.count("room.silenced"), 0, "WhatsApp has no such state, and a group has no one other person")
        XCTAssertNil(h.conversation.silencedNotice)
    }

    func testNotSilencedAndUnknownShowNothing() async throws {
        let h = try await start(rows: ["!s": chatRow("!s", name: "Ana", network: "slack")])
        h.script.overrides["room.silenced"] = .result(["known": true, "silenced": false, "until_ms": 0])
        try await h.open("!s")
        try await waitUntil { h.count("room.silenced") >= 1 }
        XCTAssertNil(h.conversation.silencedNotice)
        h.script.overrides["room.silenced"] = .result(["known": false, "silenced": true, "until_ms": 0])
        comeToFront(h)
        try await waitUntil { h.count("room.silenced") >= 2 }
        XCTAssertNil(h.conversation.silencedNotice, "unknown is never shown, whatever silenced says")
    }

    func testTheNoticeGoesWithTheChatAndWhenTheSilenceEnds() async throws {
        let clock = TestClock(1_760_600_600)
        let h = try await start(rows: ["!s": chatRow("!s", name: "Ana", network: "slack"),
                                       "!w": chatRow("!w", name: "Ann", network: "whatsapp")], clock: clock)
        h.script.overrides["room.silenced"] = silenced(until: clock.date.addingTimeInterval(600))
        try await h.open("!s")
        try await waitUntil { h.conversation.silencedNotice != nil }

        // The silence ends: the notice is no longer true, with no new answer needed.
        clock.advance(601)
        XCTAssertNil(h.conversation.silencedNotice)

        // It was true again, and the person moves to another chat: it stays behind.
        h.script.overrides["room.silenced"] = silenced(until: clock.date.addingTimeInterval(600))
        comeToFront(h)
        try await waitUntil { h.conversation.silencedNotice != nil }
        try await h.open("!w")
        XCTAssertNil(h.conversation.silencedNotice)
    }

    /// The window leaves the front and comes back.
    private func comeToFront(_ h: ConversationHarness) {
        h.conversation.setWindowKey(false)
        h.conversation.setWindowKey(true)
    }

    /// A busy chat is a room change on every message: none of them asks about the other person (the engine keeps its
    /// answer five minutes, but the app doesn't lean on that to keep from asking at all).
    func testRoomChangesDoNotAskAgain() async throws {
        let h = try await start(rows: ["!s": chatRow("!s", name: "Ana", network: "slack")])
        h.script.overrides["room.silenced"] = silenced(until: now.addingTimeInterval(3600))
        try await h.open("!s")
        try await waitUntil { h.conversation.silencedNotice != nil }
        let asked = h.count("room.silenced")
        XCTAssertEqual(asked, 1, "asked once, when the chat opened")
        let features = h.count("room.features")
        for _ in 0 ..< 5 { h.server.notify(["kind": "room", "room_id": "!s"]) }
        try await waitUntil { h.count("room.features") > features }
        XCTAssertEqual(h.count("room.silenced"), asked, "a message in the chat is no reason to ask")

        // Coming back to the window is: that is when the person looks at the chat again.
        comeToFront(h)
        try await waitUntil { h.count("room.silenced") == asked + 1 }
    }

    func testTheNoticeSaysTheyWhenTheNameIsUnknown() {
        XCTAssertEqual(SilencedNotice(name: " ").text, "They have notifications silenced")
        XCTAssertEqual(SilencedNotice(name: "Ana").text, "Ana has notifications silenced")
    }
}
