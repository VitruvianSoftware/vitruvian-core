// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// A snooze wakes by itself: the background look, with no one calling `wakeDueSnoozes`, and a snooze that came due
/// while Vitruvian Courier was closed is woken as soon as the next one opens.
@MainActor
final class InboxSnoozeTickerTests: XCTestCase {
    private var harnesses: [InboxHarness] = []

    override func tearDown() async throws {
        for harness in harnesses {
            await harness.app.stop()
            harness.cleanUp()
        }
        harnesses = []
    }

    private final class Clock: @unchecked Sendable {
        private let lock = NSLock()
        private var value = Date(timeIntervalSince1970: 1_800_000_000)
        var now: Date {
            get { lock.lock(); defer { lock.unlock() }; return value }
            set { lock.lock(); defer { lock.unlock() }; value = newValue }
        }
    }

    private func start(rooms: [[String: Any]]) async throws -> InboxHarness {
        let harness = try await startInbox(rooms: rooms, autoRelease: true)
        harnesses.append(harness)
        return harness
    }

    private func abc() -> [[String: Any]] {
        [room("!a", ts: 300), room("!b", ts: 200), room("!c", ts: 100)]
    }

    /// The background look wakes a chat when its time comes (the Mac asleep through it is the same: the next look
    /// sees the time has passed), without anything else asking.
    func testTheBackgroundLookWakesASnoozeWhenItsTimeComes() async throws {
        let h = try await start(rooms: abc())
        let clock = Clock()
        h.inbox.snoozeNow = { clock.now }
        h.inbox.snoozeSleep = { _ in try? await Task.sleep(nanoseconds: 20_000_000) }
        var told: [String] = []
        h.inbox.onSnoozeEnded = { told.append($0.roomID) }
        await h.inbox.snooze(until: clock.now.addingTimeInterval(7200), ids: ["!b"])
        try await Task.sleep(nanoseconds: 150_000_000)
        XCTAssertTrue(told.isEmpty, "two hours have not passed")
        XCTAssertTrue(h.preferences.snooze.isSnoozed("!b"))

        // The Mac sleeps through the time: when it wakes, the clock is hours past it.
        clock.now = clock.now.addingTimeInterval(5 * 3600)
        try await waitUntil { told == ["!b"] }
        XCTAssertFalse(h.preferences.snooze.isSnoozed("!b"))
        XCTAssertEqual(h.preferences.snooze.returned.keys.sorted(), ["!b"])
    }

    /// A snooze kept from the last run, whose time passed while Vitruvian Courier was closed, wakes at launch.
    func testASnoozeThatCameDueWhileClosedWakesAtLaunch() async throws {
        let h = try await start(rooms: abc())
        // What a previous run saved: !c, due an hour ago.
        let saved = SnoozeStore(defaults: h.store.defaults)
        let row = try XCTUnwrap(h.inbox.rows.first { $0.roomID == "!c" })
        saved.snooze([row], until: Date().addingTimeInterval(-3600), now: Date().addingTimeInterval(-7200))
        // The next run: a new preferences object reads it back, and a new inbox model starts with it.
        let preferences = InboxPreferences(defaults: h.store.defaults)
        XCTAssertTrue(preferences.snooze.isSnoozed("!c"), "it survived the restart")
        let relaunched = InboxModel(appModel: h.app, preferences: preferences, window: 0.1, retryDelay: 2)
        var told: [String] = []
        relaunched.onSnoozeEnded = { told.append($0.roomID) }
        try await waitUntil { told == ["!c"] }
        XCTAssertFalse(preferences.snooze.isSnoozed("!c"))
        XCTAssertEqual(h.server.receivedParams("room.setMarkedUnread").last as NSDictionary?,
                       ["room_ids": ["!c"], "on": true] as NSDictionary)
    }
}
