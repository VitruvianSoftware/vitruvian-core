// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import AppKit
import Foundation
import XCTest
import notify

@testable import MacPermissions

/// A source whose reads wait while the gate is shut, and count as they start.
/// Answers granted.
private final class GateSource: PermissionStatusSource, @unchecked Sendable {
    private let lock = NSLock()
    private var log: [String] = []
    private var shut = false
    private var waiting: [CheckedContinuation<Void, Never>] = []

    /// The row IDs read, in the order the reads started.
    var calls: [String] { lock.withLock { log } }
    var waitingCount: Int { lock.withLock { waiting.count } }

    func shutGate() { lock.withLock { shut = true } }

    func openGate() {
        let released = lock.withLock { () -> [CheckedContinuation<Void, Never>] in
            shut = false
            defer { waiting = [] }
            return waiting
        }
        for continuation in released { continuation.resume() }
    }

    func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        let wait = lock.withLock { () -> Bool in
            log.append(requirement.id)
            return shut
        }
        if wait {
            await withCheckedContinuation { continuation in
                let open = lock.withLock { () -> Bool in
                    guard shut else { return true }
                    waiting.append(continuation)
                    return false
                }
                if open { continuation.resume() }
            }
        }
        return RequirementStatus(overall: .granted)
    }

    func responsiblePath() async -> String? { nil }
}

/// A child launch that waits while the gate is shut, counts launches, and
/// prints `output` (nil: the child failed).
private final class GatedLaunch: @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    private var shut = false
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private let output: Data?

    init(_ output: String?) { self.output = output.map { Data($0.utf8) } }

    var launches: Int { lock.withLock { count } }
    var waitingCount: Int { lock.withLock { waiting.count } }

    func shutGate() { lock.withLock { shut = true } }

    func openGate() {
        let released = lock.withLock { () -> [CheckedContinuation<Void, Never>] in
            shut = false
            defer { waiting = [] }
            return waiting
        }
        for continuation in released { continuation.resume() }
    }

    func launch(_ arguments: [String]) async -> Data? {
        let wait = lock.withLock { () -> Bool in
            count += 1
            return shut
        }
        if wait {
            await withCheckedContinuation { continuation in
                let open = lock.withLock { () -> Bool in
                    guard shut else { return true }
                    waiting.append(continuation)
                    return false
                }
                if open { continuation.resume() }
            }
        }
        return output
    }
}

/// The center reads its rows again by itself: when macOS says a permission
/// changed, when the app comes to the front, and every second while a view
/// is live. Triggers never stack reads of a row.
@MainActor
final class RefreshTriggerTests: XCTestCase {
    private let camera = PermissionRequirement(.camera, reason: "r")
    private let microphone = PermissionRequirement(.microphone, reason: "r")

    /// A center listening for a Darwin notification of its own, so posting it
    /// reaches only this test, not every app on the Mac listening for the real one.
    private func center(
        _ requirements: [PermissionRequirement], local: any PermissionStatusSource, pollInterval: TimeInterval = 60
    ) -> (PermissionCenter, String) {
        let name = "dev.vitruviansoftware.macpermissions.tests.\(UUID().uuidString)"
        let center = PermissionCenter(
            requirements: requirements, local: local, helper: nil, asker: FakeAsker(), pollInterval: pollInterval,
            defaults: .standard, accessChangedNotification: name)
        return (center, name)
    }

    // MARK: Each trigger reads once

    func testThePermissionsChangedNotificationIsTheTCCOne() {
        XCTAssertEqual(PermissionCenter.accessChangedNotification, "com.apple.tcc.access.changed")
    }

    func testAPermissionsChangedNotificationReadsTheRowsOnce() async throws {
        let source = FakeSource(["camera": RequirementStatus(overall: .granted)])
        let (center, name) = center([camera], local: source)
        XCTAssertEqual(source.calls, [])

        XCTAssertEqual(notify_post(name), UInt32(NOTIFY_STATUS_OK))

        try await waitUntil { center.statuses["camera"] != nil }
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        let settled = try await settledCount { source.calls.count }
        XCTAssertEqual(settled, 1)
    }

    func testBecomingActiveReadsTheRowsOnce() async throws {
        let source = FakeSource(["camera": RequirementStatus(overall: .granted)])
        let (center, _) = center([camera], local: source)

        NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: nil)

        try await waitUntil { center.statuses["camera"] != nil }
        let settled = try await settledCount { source.calls.count }
        XCTAssertEqual(settled, 1)
    }

    func testEachTriggerReadsEveryIdleRowOnce() async throws {
        for trigger in [PermissionCenter.RefreshTrigger.accessChanged, .becameActive, .tick] {
            let source = FakeSource()
            let (center, _) = center([camera, microphone], local: source)
            center.trigger(trigger)
            let settled = try await settledCount { source.calls.count }
            XCTAssertEqual(settled, 2, "\(trigger)")
            XCTAssertEqual(Set(source.calls), ["camera", "microphone"], "\(trigger)")
        }
    }

    // MARK: Coalescing

    /// Changes and activations that come while a row is read don't start a
    /// second read alongside it. They mark it, and it is read once more when
    /// the first read ends: once, however many came.
    func testChangesDuringAReadAddOneRereadNotOneEach() async throws {
        let source = GateSource()
        source.shutGate()
        let (center, _) = center([camera], local: source)

        center.trigger(.accessChanged)
        try await waitUntil { source.waitingCount == 1 }
        XCTAssertEqual(source.waitingCount, 1)
        for _ in 0..<5 {
            center.trigger(.accessChanged)
            center.trigger(.becameActive)
        }
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(source.calls, ["camera"], "nothing stacks on the read under way")

        source.openGate()
        let settled = try await settledCount { source.calls.count }
        XCTAssertEqual(settled, 2, "one read, then one more for everything that came meanwhile")
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
    }

    /// A tick during a read is dropped: the next tick comes soon, so it marks nothing.
    func testTicksDuringAReadAddNothing() async throws {
        let source = GateSource()
        source.shutGate()
        let (center, _) = center([camera], local: source)

        center.trigger(.tick)
        try await waitUntil { source.waitingCount == 1 }
        for _ in 0..<5 { center.trigger(.tick) }
        source.openGate()

        let settled = try await settledCount { source.calls.count }
        XCTAssertEqual(settled, 1)
    }

    /// A trigger right behind another sees the rows as being read, even
    /// before the first one's read has started.
    func testBackToBackTriggersStartOneRead() async throws {
        let source = FakeSource()
        let (center, _) = center([camera], local: source)

        for _ in 0..<10 { center.trigger(.tick) }

        let settled = try await settledCount { source.calls.count }
        XCTAssertEqual(settled, 1)
    }

    /// With fresh reads on, a read of the plain rows starts a child. A burst
    /// of triggers while one runs costs one more child, not one each.
    func testABurstOfTriggersCostsAtMostOneMoreChild() async throws {
        let launch = GatedLaunch(#"{"camera":"granted","microphone":"denied"}"#)
        launch.shutGate()
        let source = LocalStatusSource(
            checks: FakeChecks(), defaults: .standard, infoDictionary: infoWithEveryUsageKey(),
            childReader: ChildProcessReader(launch: { await launch.launch($0) }), now: { Date() })
        let (center, _) = center([camera, microphone], local: source)

        center.trigger(.accessChanged)
        try await waitUntil { launch.waitingCount == 1 }
        XCTAssertEqual(launch.launches, 1)
        for _ in 0..<10 {
            center.trigger(.accessChanged)
            center.trigger(.becameActive)
            center.trigger(.tick)
        }
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(launch.launches, 1, "no second child while one runs")

        launch.openGate()
        let settled = try await settledCount { launch.launches }
        XCTAssertEqual(settled, 2)
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        XCTAssertEqual(center.statuses["microphone"]?.overall, .denied)
    }

    /// Ticks never run two child reads at once, so their failures can't
    /// overlap; and failures inside one time limit count once. A broken
    /// child polled every second inside that window leaves child reads on.
    func testFailingChildReadsInsideOneTimeLimitDoNotTurnChildReadsOff() async throws {
        let launch = GatedLaunch(nil)
        let start = ContinuousClock.now
        let breaker = ChildReadBreaker(now: { start }, log: { _ in })
        let source = LocalStatusSource(
            checks: FakeChecks(), defaults: .standard, infoDictionary: infoWithEveryUsageKey(),
            childReader: ChildProcessReader(breaker: breaker, launch: { await launch.launch($0) }), now: { Date() })
        let (center, _) = center([camera], local: source)

        for expected in 1...5 {
            center.trigger(.tick)
            let settled = try await settledCount { launch.launches }
            XCTAssertEqual(settled, expected, "one child per tick, one at a time")
        }
        XCTAssertFalse(breaker.isTripped)
    }

    // MARK: The tick

    func testTheTickIsOneSecondByDefault() {
        let center = PermissionCenter(requirements: [camera], local: FakeSource(), asker: FakeAsker())
        XCTAssertEqual(center.pollInterval, 1)
    }

    func testTheTickRunsOnlyWhileLiveUpdatesAreOn() async throws {
        let source = FakeSource()
        let (center, _) = center([camera], local: source, pollInterval: 0.05)

        try await Task.sleep(for: .milliseconds(300))
        XCTAssertFalse(center.isPolling)
        XCTAssertEqual(source.calls, [], "no ticks before live updates")

        let token = UUID()
        center.beginLiveUpdates(token)
        XCTAssertTrue(center.isPolling)
        try await waitUntil { source.calls.count >= 3 }
        XCTAssertGreaterThanOrEqual(source.calls.count, 3)

        center.endLiveUpdates(token)
        XCTAssertFalse(center.isPolling)
        let settled = try await settledCount { source.calls.count }
        XCTAssertNotNil(settled, "no ticks after live updates end")
    }
}
