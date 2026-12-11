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
import MacTestSupport
import XCTest

@testable import MacPermissions

/// A source whose first read waits until the test releases it, then answers
/// `denied`. Later reads answer `granted` straight away.
private final class GatedSource: PermissionStatusSource, @unchecked Sendable {
    private let lock = NSLock()
    private var reads = 0
    private var gate: CheckedContinuation<Void, Never>?

    var firstReadIsWaiting: Bool { lock.withLock { gate != nil } }

    func release() {
        let continuation = lock.withLock { () -> CheckedContinuation<Void, Never>? in
            defer { gate = nil }
            return gate
        }
        continuation?.resume()
    }

    func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        let isFirst = lock.withLock { () -> Bool in
            reads += 1
            return reads == 1
        }
        guard isFirst else { return RequirementStatus(overall: .granted) }
        await withCheckedContinuation { continuation in
            lock.withLock { gate = continuation }
        }
        return RequirementStatus(overall: .denied)
    }

    func responsiblePath() async -> String? { nil }
}

/// An asker whose first ask waits until the test releases it. Later asks
/// return at once. Counts every ask.
private final class GatedAsker: PermissionAsker, @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    private var gate: CheckedContinuation<Void, Never>?

    var askCount: Int { lock.withLock { count } }
    var firstAskIsWaiting: Bool { lock.withLock { gate != nil } }

    func release() {
        let continuation = lock.withLock { () -> CheckedContinuation<Void, Never>? in
            defer { gate = nil }
            return gate
        }
        continuation?.resume()
    }

    func ask(_ requirement: PermissionRequirement) async {
        let isFirst = lock.withLock { () -> Bool in
            count += 1
            return count == 1
        }
        guard isFirst else { return }
        await withCheckedContinuation { continuation in
            lock.withLock { gate = continuation }
        }
    }

    func openSettings(_ permission: MacPermission) {}
}

/// An asker whose first `ask` or `askHelper` waits on a continuation until the
/// test calls `release`, which makes `askHelper` return the given answer. It
/// records what it was asked, so a test can wait on `isWaiting` and not on time.
private final class GatedHelperAsker: PermissionAsker, @unchecked Sendable {
    private let lock = NSLock()
    private var gate: CheckedContinuation<Bool, Never>?
    private var askedIDs: [String] = []
    private var askedHelperIDs: [String] = []
    private var openedPermissions: [MacPermission] = []

    var isWaiting: Bool { lock.withLock { gate != nil } }
    var asked: [String] { lock.withLock { askedIDs } }
    var askedHelper: [String] { lock.withLock { askedHelperIDs } }
    var opened: [MacPermission] { lock.withLock { openedPermissions } }

    func release(_ answer: Bool) {
        let continuation = lock.withLock { () -> CheckedContinuation<Bool, Never>? in
            defer { gate = nil }
            return gate
        }
        continuation?.resume(returning: answer)
    }

    /// Only the first ask waits; a later one (a bug, in these tests) returns at once.
    private func waitIfFirst() async -> Bool {
        let isFirst = lock.withLock { gate == nil && askedIDs.count + askedHelperIDs.count == 1 }
        guard isFirst else { return false }
        return await withCheckedContinuation { continuation in lock.withLock { gate = continuation } }
    }

    func ask(_ requirement: PermissionRequirement) async {
        lock.withLock { askedIDs.append(requirement.id) }
        _ = await waitIfFirst()
    }

    func askHelper(_ requirement: PermissionRequirement) async -> Bool {
        lock.withLock { askedHelperIDs.append(requirement.id) }
        return await waitIfFirst()
    }

    func openSettings(_ permission: MacPermission) {
        lock.withLock { openedPermissions.append(permission) }
    }
}

/// Answers each row from `answers`, which a test may change between reads.
/// Rows in `slow` wait `delay` first, like the Local Network browse when no
/// device answers.
private final class SlowSource: PermissionStatusSource, @unchecked Sendable {
    private let lock = NSLock()
    private var answers: [String: RequirementStatus]
    private let slow: Set<String>
    private let delay: Duration

    init(_ answers: [String: RequirementStatus], slow: Set<String>, delay: Duration) {
        self.answers = answers
        self.slow = slow
        self.delay = delay
    }

    func set(_ id: String, _ status: RequirementStatus) {
        lock.withLock { answers[id] = status }
    }

    func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        if slow.contains(requirement.id) { try? await Task.sleep(for: delay) }
        return lock.withLock { answers[requirement.id] } ?? RequirementStatus(overall: .unknown)
    }

    func responsiblePath() async -> String? { nil }
}

/// Counts reads: each `statuses(for:)` call is one batch (one child process
/// with fresh reads on), each `status(for:)` one single read. Answers granted,
/// except that a batch leaves out the rows in `omitted`. A single read of a
/// row in `slow` waits 2 seconds first, like the Local Network browse. Says
/// it reads plain rows together when `together` is set.
private final class BatchCountingSource: PermissionStatusSource, @unchecked Sendable {
    private let lock = NSLock()
    private var batchLog: [[String]] = []
    private var singleLog: [String] = []
    private let omitted: Set<String>
    private let slow: Set<String>
    let readsPlainRowsTogether: Bool

    init(together: Bool, omitting omitted: Set<String> = [], slow: Set<String> = []) {
        self.readsPlainRowsTogether = together
        self.omitted = omitted
        self.slow = slow
    }

    /// The row IDs of each batch, in order.
    var batches: [[String]] { lock.withLock { batchLog } }
    /// The row IDs read one at a time, in the order they started.
    var singles: [String] { lock.withLock { singleLog } }

    func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        lock.withLock { singleLog.append(requirement.id) }
        if slow.contains(requirement.id) { try? await Task.sleep(for: .seconds(2)) }
        return RequirementStatus(overall: .granted)
    }

    func statuses(for requirements: [PermissionRequirement]) async -> StatusReport {
        lock.withLock { batchLog.append(requirements.map(\.id)) }
        let answered = requirements.filter { !omitted.contains($0.id) }
        let granted = answered.map { ($0.id, RequirementStatus(overall: .granted)) }
        return StatusReport(statuses: Dictionary(granted, uniquingKeysWith: { first, _ in first }))
    }

    func responsiblePath() async -> String? { nil }
}

@MainActor
final class PermissionCenterTests: XCTestCase {
    private let camera = PermissionRequirement(.camera, reason: "r")
    private let microphone = PermissionRequirement(.microphone, reason: "r", isOptional: true)
    private let accessibility = PermissionRequirement(
        .accessibility, reason: "r", origin: .helper(appURL: nil))

    private func granted() -> RequirementStatus { RequirementStatus(overall: .granted) }
    private func denied() -> RequirementStatus { RequirementStatus(overall: .denied) }

    func testRefreshFillsEveryStatusAndStampsTheTime() async {
        let local = FakeSource(["camera": granted(), "microphone": denied()], responsiblePath: "/Apps/Me.app")
        let center = PermissionCenter(
            requirements: [camera, microphone], local: local, asker: FakeAsker(), pollInterval: 60)
        XCTAssertNil(center.lastRefreshed)
        await center.refresh()
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        XCTAssertEqual(center.statuses["microphone"]?.overall, .denied)
        XCTAssertEqual(center.responsiblePath, "/Apps/Me.app")
        XCTAssertNotNil(center.lastRefreshed)
    }

    func testHelperRowsReadFromTheHelperAndLocalRowsFromLocal() async {
        let local = FakeSource(["camera": granted()])
        let helper = FakeSource(["accessibility": denied()])
        let center = PermissionCenter(
            requirements: [camera, accessibility], local: local, helper: helper,
            asker: FakeAsker(), pollInterval: 60)
        await center.refresh()
        XCTAssertEqual(local.calls, ["camera"])
        XCTAssertEqual(helper.calls, ["accessibility"])
        XCTAssertEqual(center.statuses["accessibility"]?.overall, .denied)
    }

    func testHelperRowWithNoHelperReadsUnknown() async {
        let center = PermissionCenter(
            requirements: [accessibility], local: FakeSource(), helper: nil,
            asker: FakeAsker(), pollInterval: 60)
        await center.refresh()
        XCTAssertEqual(center.statuses["accessibility"]?.overall, .unknown)
    }

    func testRequestAsksThenRefreshes() async {
        let local = FakeSource(["camera": granted()])
        let asker = FakeAsker()
        let center = PermissionCenter(requirements: [camera], local: local, asker: asker, pollInterval: 60)
        await center.request("camera")
        XCTAssertEqual(asker.asked, ["camera"])
        XCTAssertEqual(local.calls, ["camera"])
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
    }

    func testRequestOnAHelperRowOnlyOpensSettings() async {
        let asker = FakeAsker()
        let center = PermissionCenter(
            requirements: [accessibility], local: FakeSource(), helper: FakeSource(),
            asker: asker, pollInterval: 60)
        await center.request("accessibility")
        XCTAssertEqual(asker.asked, [])
        XCTAssertEqual(asker.opened, [.accessibility])
    }

    // MARK: Helper rows that can ask

    private func askingHelperRow(_ permission: MacPermission, canAsk: Bool = true) -> PermissionRequirement {
        PermissionRequirement(permission, reason: "r", origin: .helper(appURL: nil), helperCanAsk: canAsk)
    }

    private func notAsked() -> RequirementStatus { RequirementStatus(overall: .notDetermined) }

    func testHelperRowThatCanAskCallsAskHelperWhenNotDetermined() async {
        let row = askingHelperRow(.desktopFolder)
        let asker = FakeAsker()
        let helper = FakeSource([row.id: notAsked()])
        let center = PermissionCenter(
            requirements: [row], local: FakeSource(), helper: helper, asker: asker, pollInterval: 60)
        await center.refresh()
        XCTAssertEqual(helper.calls, [row.id])
        // The helper's answer once asked: look at the center from inside the ask.
        nonisolated(unsafe) var askingDuring: Set<String> = []
        asker.answerHelper(true) { await MainActor.run { askingDuring = center.asking } }
        await center.request(row.id)
        XCTAssertEqual(asker.askedHelper, [row.id], "the helper is asked once")
        XCTAssertEqual(askingDuring, [row.id], "the row shows it is asking while the helper works")
        XCTAssertEqual(asker.opened, [], "the helper took the ask: Settings stays closed")
        XCTAssertEqual(asker.asked, [], "this process never asks for a helper's permission")
        XCTAssertEqual(helper.calls, [row.id, row.id], "the row is read again after the ask")
        XCTAssertEqual(center.asking, [], "done asking once the ask and its refresh finish")
    }

    func testHelperRowThatCanAskOpensSettingsWhenAskHelperReturnsFalse() async {
        let row = askingHelperRow(.desktopFolder)
        let asker = FakeAsker()
        let center = PermissionCenter(
            requirements: [row], local: FakeSource(), helper: FakeSource([row.id: notAsked()]),
            asker: asker, pollInterval: 60)
        await center.refresh()
        await center.request(row.id)
        XCTAssertEqual(asker.askedHelper, [row.id])
        XCTAssertEqual(asker.opened, [.desktopFolder])
        XCTAssertEqual(center.asking, [])
    }

    func testHelperRowThatCanAskOpensSettingsWhenDenied() async {
        let row = askingHelperRow(.desktopFolder)
        let asker = FakeAsker()
        asker.answerHelper(true)
        let center = PermissionCenter(
            requirements: [row], local: FakeSource(),
            helper: FakeSource([row.id: RequirementStatus(overall: .denied)]), asker: asker, pollInterval: 60)
        await center.refresh()
        await center.request(row.id)
        XCTAssertEqual(asker.askedHelper, [], "macOS never asks again after a No")
        XCTAssertEqual(asker.opened, [.desktopFolder])
    }

    func testHelperRowThatCanAskOpensSettingsBeforeItsFirstRead() async {
        let row = askingHelperRow(.desktopFolder)
        let asker = FakeAsker()
        asker.answerHelper(true)
        let center = PermissionCenter(
            requirements: [row], local: FakeSource(), helper: FakeSource(), asker: asker, pollInterval: 60)
        await center.request(row.id)
        XCTAssertEqual(asker.askedHelper, [])
        XCTAssertEqual(asker.opened, [.desktopFolder])
    }

    func testHelperRowWithoutTheFlagStillOnlyOpensSettings() async {
        let row = askingHelperRow(.desktopFolder, canAsk: false)
        let asker = FakeAsker()
        asker.answerHelper(true)
        let center = PermissionCenter(
            requirements: [row], local: FakeSource(), helper: FakeSource([row.id: notAsked()]),
            asker: asker, pollInterval: 60)
        await center.refresh()
        await center.request(row.id)
        XCTAssertEqual(asker.askedHelper, [])
        XCTAssertEqual(asker.opened, [.desktopFolder])
        XCTAssertEqual(asker.asked, [])
    }

    /// Asks go one at a time: while a helper ask is open, a click on another
    /// helper row or on a local row does nothing, and the center says something
    /// is asking. The test waits on the asker itself, with no sleeps.
    func testRequestsWhileAHelperAskIsOpenDoNothing() async throws {
        let first = askingHelperRow(.desktopFolder)
        let second = askingHelperRow(.documentsFolder)
        let asker = GatedHelperAsker()
        let center = PermissionCenter(
            requirements: [first, second, camera], local: FakeSource(["camera": notAsked()]),
            helper: FakeSource([first.id: notAsked(), second.id: notAsked()]), asker: asker, pollInterval: 60)
        await center.refresh()
        XCTAssertFalse(center.isAnyAsking)

        let firstClick = Task { await center.request(first.id) }
        try await waitUntil { asker.isWaiting }
        XCTAssertTrue(asker.isWaiting, "the helper ask never started")
        XCTAssertTrue(center.isAnyAsking)
        XCTAssertEqual(center.asking, [first.id])

        await center.request(second.id)
        await center.request("camera")
        XCTAssertEqual(asker.askedHelper, [first.id], "the second helper row was not asked")
        XCTAssertEqual(asker.asked, [], "the local row was not asked")
        XCTAssertEqual(asker.opened, [])
        XCTAssertEqual(center.asking, [first.id])

        asker.release(true)
        await firstClick.value
        XCTAssertFalse(center.isAnyAsking)

        // And once it is done, the other rows can ask again.
        await center.request("camera")
        XCTAssertEqual(asker.asked, ["camera"])
    }

    /// Same the other way round: while this app's own ask is open, a helper
    /// row's ask does nothing.
    func testAHelperRequestWhileALocalAskIsOpenDoesNothing() async throws {
        let row = askingHelperRow(.desktopFolder)
        let asker = GatedHelperAsker()
        let center = PermissionCenter(
            requirements: [camera, row], local: FakeSource(["camera": granted()]),
            helper: FakeSource([row.id: notAsked()]), asker: asker, pollInterval: 60)
        await center.refresh()
        let click = Task { await center.request("camera") }
        try await waitUntil { asker.isWaiting }
        XCTAssertTrue(asker.isWaiting, "the local ask never started")
        await center.request(row.id)
        XCTAssertEqual(asker.askedHelper, [])
        XCTAssertEqual(asker.opened, [])
        asker.release(false)
        await click.value
        XCTAssertFalse(center.isAnyAsking)
    }

    /// The global gate, both directions: while one kind of ask is open, the
    /// other kind's Allow button is off and its `request` does nothing.
    func testAllowIsOffAndRequestIsIgnoredAcrossLocalAndHelperRows() async throws {
        let helperRow = askingHelperRow(.desktopFolder)
        for helperFirst in [false, true] {
            let asker = GatedHelperAsker()
            let center = PermissionCenter(
                requirements: [camera, helperRow], local: FakeSource(["camera": notAsked()]),
                helper: FakeSource([helperRow.id: notAsked()]), asker: asker, pollInterval: 60)
            await center.refresh()
            let (openID, otherID) = helperFirst ? (helperRow.id, "camera") : ("camera", helperRow.id)
            let other = helperFirst ? camera : helperRow

            // Before any ask: the other row offers Allow, and it is on.
            let status = center.statuses[otherID]
            let action = try XCTUnwrap(RowAction(requirement: other, status: status))
            XCTAssertEqual(action, .allow)
            XCTAssertFalse(
                PermissionRow.isDisabled(action: action, isAsking: false, isAnyAsking: center.isAnyAsking))

            let click = Task { await center.request(openID) }
            try await waitUntil { asker.isWaiting }
            XCTAssertTrue(asker.isWaiting, "the first ask never started (helperFirst: \(helperFirst))")

            XCTAssertTrue(
                PermissionRow.isDisabled(
                    action: action, isAsking: center.asking.contains(otherID), isAnyAsking: center.isAnyAsking),
                "the other row's Allow is off (helperFirst: \(helperFirst))")
            await center.request(otherID)
            XCTAssertEqual(asker.asked + asker.askedHelper, [openID], "helperFirst: \(helperFirst)")
            XCTAssertEqual(asker.opened, [], "helperFirst: \(helperFirst)")
            XCTAssertEqual(center.asking, [openID], "helperFirst: \(helperFirst)")

            asker.release(true)
            await click.value
            XCTAssertFalse(center.isAnyAsking)
        }
    }

    /// A cancelled ask gets no answer from the person, so it is not a "No":
    /// Settings stays closed.
    func testACancelledHelperAskDoesNotOpenSettings() async throws {
        let row = askingHelperRow(.desktopFolder)
        let asker = GatedHelperAsker()
        let center = PermissionCenter(
            requirements: [row], local: FakeSource(), helper: FakeSource([row.id: notAsked()]),
            asker: asker, pollInterval: 60)
        await center.refresh()
        let click = Task { await center.request(row.id) }
        try await waitUntil { asker.isWaiting }
        XCTAssertTrue(asker.isWaiting, "the helper ask never started")
        click.cancel()
        asker.release(false)
        await click.value
        XCTAssertEqual(asker.opened, [], "cancelled: nobody said No")
        XCTAssertFalse(center.isAnyAsking)
    }

    func testRequestForAnUnknownIDDoesNothing() async {
        let asker = FakeAsker()
        let center = PermissionCenter(requirements: [camera], local: FakeSource(), asker: asker, pollInterval: 60)
        await center.request("nope")
        XCTAssertEqual(asker.asked, [])
        XCTAssertEqual(asker.opened, [])
    }

    func testOpenSettingsRoutesToTheAsker() {
        let asker = FakeAsker()
        let center = PermissionCenter(requirements: [camera], local: FakeSource(), asker: asker, pollInterval: 60)
        center.openSettings("camera")
        XCTAssertEqual(asker.opened, [.camera])
    }

    func testRequiredAndOptionalKeepInputOrder() {
        let other = PermissionRequirement(.photos, reason: "r")
        let center = PermissionCenter(
            requirements: [camera, microphone, other], local: FakeSource(), asker: FakeAsker(), pollInterval: 60)
        XCTAssertEqual(center.requiredRequirements.map(\.id), ["camera", "photos"])
        XCTAssertEqual(center.optionalRequirements.map(\.id), ["microphone"])
    }

    func testLiveUpdatesPollWhileBegunAndStopAfterEnd() async throws {
        let local = FakeSource(["camera": granted()])
        let center = PermissionCenter(requirements: [camera], local: local, asker: FakeAsker(), pollInterval: 0.05)
        let token = UUID()
        center.beginLiveUpdates(token)
        try await waitUntil { local.calls.count >= 2 }
        XCTAssertGreaterThanOrEqual(local.calls.count, 2)

        center.endLiveUpdates(token)
        // Any refresh already under way may finish; then the count holds still.
        let settled = try await settledCount { local.calls.count }
        XCTAssertNotNil(settled, "ending the last token stops the polling")
    }

    func testPollingContinuesUntilTheLastTokenEnds() async throws {
        let local = FakeSource(["camera": granted()])
        let center = PermissionCenter(requirements: [camera], local: local, asker: FakeAsker(), pollInterval: 0.05)
        let first = UUID(), second = UUID()
        defer { center.endLiveUpdates(second) }
        center.beginLiveUpdates(first)
        center.beginLiveUpdates(second)
        center.endLiveUpdates(first)
        let before = local.calls.count
        try await waitUntil { local.calls.count >= before + 2 }
        XCTAssertGreaterThanOrEqual(local.calls.count, before + 2)
    }

    func testAnOlderRefreshFinishingLateDoesNotOverwriteANewerOne() async throws {
        let source = GatedSource()
        let center = PermissionCenter(requirements: [camera], local: source, asker: FakeAsker(), pollInterval: 60)
        // The old refresh starts first and stalls on its read.
        let old = Task { await center.refresh() }
        try await waitUntil { source.firstReadIsWaiting }
        guard source.firstReadIsWaiting else {
            source.release()
            await old.value
            XCTFail("The first read never started")
            return
        }

        // A newer one starts and finishes with the fresh answer.
        await center.refresh()
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        let stamp = center.lastRefreshed

        // The old one now finishes with its stale answer, which must be dropped.
        source.release()
        await old.value
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        XCTAssertEqual(center.lastRefreshed, stamp)
    }

    func testBecomingActiveRefreshes() async throws {
        let local = FakeSource(["camera": granted()])
        let center = PermissionCenter(requirements: [camera], local: local, asker: FakeAsker(), pollInterval: 60)
        XCTAssertEqual(local.calls.count, 0)
        NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        try await waitUntil { center.statuses["camera"] != nil }
        XCTAssertGreaterThanOrEqual(local.calls.count, 1)
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
    }

    // MARK: Asking

    /// The Automation ask can take many seconds. A second click meanwhile must
    /// not start a second ask, and the row says it is asking.
    func testASecondClickWhileAskingDoesNotAskAgain() async throws {
        let asker = GatedAsker()
        let center = PermissionCenter(
            requirements: [camera], local: FakeSource(["camera": granted()]), asker: asker, pollInterval: 60)
        let first = Task { await center.request("camera") }
        try await waitUntil { asker.firstAskIsWaiting }
        XCTAssertTrue(asker.firstAskIsWaiting, "the first ask never started")
        XCTAssertEqual(center.asking, ["camera"], "the row shows it is asking")

        await center.request("camera")
        XCTAssertEqual(asker.askCount, 1, "the second click must not start a second ask")

        asker.release()
        await first.value
        XCTAssertEqual(center.asking, [], "done asking once the ask and its refresh finish")
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
    }

    // MARK: Helper

    private func helperRow(_ permission: MacPermission) -> PermissionRequirement {
        PermissionRequirement(permission, reason: "r", origin: .helper(appURL: nil))
    }

    /// A helper that never answers must not hold up the other rows, or itself
    /// for longer than its time limit.
    func testAHelperThatNeverAnswersTimesOutAndLocalRowsStillPublish() async throws {
        let stuck = StuckFetch()
        defer { stuck.releaseAll() }
        let helper = HelperStatusSource(timeLimit: .milliseconds(200)) { try await stuck.fetch() }
        let center = PermissionCenter(
            requirements: [camera, accessibility], local: FakeSource(["camera": granted()]), helper: helper,
            asker: FakeAsker(), pollInterval: 60)
        let start = ContinuousClock.now
        let refresh = Task { await center.refresh() }
        try await waitUntil({ center.statuses["accessibility"] != nil }, deadline: .seconds(5))
        let elapsed = ContinuousClock.now - start
        let seen = center.statuses
        stuck.releaseAll()
        await refresh.value

        XCTAssertLessThan(elapsed, .seconds(1), "the helper's time limit ends the wait")
        XCTAssertEqual(seen["camera"]?.overall, .granted, "local rows publish")
        XCTAssertEqual(
            seen["accessibility"],
            RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't responding"))
    }

    /// Every helper row in one refresh comes from one report, and so does the
    /// helper's responsible path.
    func testHelperRowsAndItsPathComeFromOneFetchPerRefresh() async {
        let fetches = CallCounter()
        let report = HelperPermissionReport(
            services: [
                .init(service: "screen_recording", status: "granted"),
                .init(service: "accessibility", status: "denied"),
                .init(service: "full_disk_access", status: "not_determined"),
            ],
            responsiblePath: "/Applications/Example Agent.app/Contents/MacOS/agent")
        let helper = HelperStatusSource {
            fetches.increment()
            return report
        }
        let center = PermissionCenter(
            requirements: [camera, helperRow(.screenRecording), helperRow(.accessibility), helperRow(.fullDiskAccess)],
            local: FakeSource(
                ["camera": granted()], responsiblePath: "/Applications/Example.app/Contents/MacOS/Example"),
            helper: helper, asker: FakeAsker(), pollInterval: 60)

        await center.refresh()
        XCTAssertEqual(fetches.count, 1, "three helper rows and the path: one fetch")
        XCTAssertEqual(center.statuses["screen_recording"]?.overall, .granted)
        XCTAssertEqual(center.statuses["accessibility"]?.overall, .denied)
        XCTAssertEqual(center.statuses["full_disk_access"]?.overall, .notDetermined)
        XCTAssertEqual(center.helperResponsiblePath, "/Applications/Example Agent.app/Contents/MacOS/agent")
        XCTAssertEqual(center.responsiblePath, "/Applications/Example.app/Contents/MacOS/Example")

        await center.refresh()
        XCTAssertEqual(fetches.count, 2, "one fetch per refresh")
    }

    func testNoHelperRowsMeansNoHelperFetch() async {
        let fetches = CallCounter()
        let helper = HelperStatusSource {
            fetches.increment()
            return HelperPermissionReport(services: [], responsiblePath: "/Agent.app/Contents/MacOS/agent")
        }
        let center = PermissionCenter(
            requirements: [camera], local: FakeSource(["camera": granted()]), helper: helper,
            asker: FakeAsker(), pollInterval: 60)
        await center.refresh()
        XCTAssertEqual(fetches.count, 0)
        XCTAssertNil(center.helperResponsiblePath)
    }

    // MARK: Slow rows

    private let localNetwork = PermissionRequirement(.localNetwork, reason: "r", bonjourServiceType: "_example._tcp")

    /// The Local Network browse takes 2 seconds when no device answers. The
    /// other rows must not wait for it.
    func testAFastRowPublishesWithoutWaitingForASlowOne() async throws {
        let source = SlowSource(
            ["camera": granted(), "local_network": denied()], slow: ["local_network"], delay: .seconds(2))
        let center = PermissionCenter(
            requirements: [camera, localNetwork], local: source, asker: FakeAsker(), pollInterval: 60)
        let start = ContinuousClock.now
        let refresh = Task { await center.refresh() }
        try await waitUntil({ center.statuses["camera"] != nil }, deadline: .seconds(3))
        let elapsed = ContinuousClock.now - start
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        XCTAssertLessThan(elapsed, .milliseconds(500), "Camera published without waiting for the browse")
        await refresh.value
        XCTAssertEqual(center.statuses["local_network"]?.overall, .denied)
    }

    /// While the slow read is still running, polling keeps reading the other
    /// rows, so a permission switched on in System Settings turns green at
    /// the next tick, not after the browse.
    func testWhileASlowRowIsBeingReadPollingStillPicksUpOtherChanges() async throws {
        let source = SlowSource(
            ["camera": denied(), "local_network": denied()], slow: ["local_network"], delay: .seconds(2))
        let center = PermissionCenter(
            requirements: [camera, localNetwork], local: source, asker: FakeAsker(), pollInterval: 0.1)
        let token = UUID()
        center.beginLiveUpdates(token)
        defer { center.endLiveUpdates(token) }
        try await waitUntil({ center.statuses["camera"] != nil }, deadline: .seconds(3))
        XCTAssertEqual(center.statuses["camera"]?.overall, .denied)

        source.set("camera", granted())
        let changed = ContinuousClock.now
        try await waitUntil({ center.statuses["camera"]?.overall == .granted }, deadline: .seconds(5))
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        XCTAssertLessThan(ContinuousClock.now - changed, .milliseconds(500), "picked up at the next tick")
    }

    /// After an ask only the asked row is read again, so its spinner ends
    /// when its own answer lands, not when a slow other row (the Local
    /// Network browse) finishes.
    func testAnAskRereadsOnlyItsOwnRow() async throws {
        let source = SlowSource(
            ["camera": granted(), "local_network": denied()], slow: ["local_network"], delay: .seconds(2))
        let center = PermissionCenter(
            requirements: [camera, localNetwork], local: source, asker: FakeAsker(), pollInterval: 60)

        let start = ContinuousClock.now
        await center.request("camera")
        let elapsed = ContinuousClock.now - start

        XCTAssertLessThan(elapsed, .milliseconds(500), "the ask waited for the slow row")
        XCTAssertEqual(center.asking, [])
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        XCTAssertNil(center.statuses["local_network"], "an ask reads only its own row")
    }

    // MARK: One read for the plain rows

    private let contacts = PermissionRequirement(.contacts, reason: "r")
    private let automation = PermissionRequirement(
        .automation, reason: "r", automationTargets: [AutomationTarget(bundleID: "com.example.music", name: "Music")])

    /// With fresh reads on, every plain row comes from one child per refresh;
    /// Automation, which has no plain check, is read on its own.
    func testTheLocalPlainRowsAreReadInOneBatch() async {
        let source = BatchCountingSource(together: true)
        let center = PermissionCenter(
            requirements: [camera, microphone, automation, contacts], local: source, asker: FakeAsker(),
            pollInterval: 60)

        await center.refresh()

        XCTAssertEqual(source.batches, [["camera", "microphone", "contacts"]])
        XCTAssertEqual(source.singles, ["automation"])
        for id in ["camera", "microphone", "contacts", "automation"] {
            XCTAssertEqual(center.statuses[id]?.overall, .granted, id)
        }
    }

    /// A source that doesn't read plain rows together gets one read per row,
    /// so a fast row still doesn't wait for a slow one.
    func testPlainRowsAreReadOneByOneUnlessTheSourceReadsThemTogether() async {
        let source = BatchCountingSource(together: false)
        let center = PermissionCenter(
            requirements: [camera, microphone, automation, contacts], local: source, asker: FakeAsker(),
            pollInterval: 60)

        await center.refresh()

        XCTAssertEqual(source.batches, [])
        XCTAssertEqual(Set(source.singles), ["camera", "microphone", "contacts", "automation"])
        XCTAssertEqual(source.singles.count, 4)
        for id in ["camera", "microphone", "contacts", "automation"] {
            XCTAssertEqual(center.statuses[id]?.overall, .granted, id)
        }

        await center.request("camera")
        XCTAssertEqual(source.batches, [], "an ask reads its row on its own too")
    }

    /// The plain rows count as read once their batch lands, not when the
    /// refresh ends, so while a slow row is still being read the next tick
    /// reads them again, even a row the batch didn't answer.
    func testPollingRereadsThePlainRowsAfterEachBatch() async throws {
        let localNetwork = PermissionRequirement(.localNetwork, reason: "r", bonjourServiceType: "_example._tcp")
        let source = BatchCountingSource(together: true, omitting: ["contacts"], slow: ["local_network"])
        let center = PermissionCenter(
            requirements: [camera, contacts, localNetwork], local: source, asker: FakeAsker(), pollInterval: 0.05)
        let token = UUID()
        center.beginLiveUpdates(token)
        defer { center.endLiveUpdates(token) }

        let start = ContinuousClock.now
        try await waitUntil { source.batches.count >= 3 }

        XCTAssertLessThan(ContinuousClock.now - start, .seconds(1), "re-read while the slow row is still being read")
        XCTAssertGreaterThanOrEqual(source.batches.count, 3)
        XCTAssertTrue(source.batches.allSatisfy { $0 == ["camera", "contacts"] }, "\(source.batches)")
        XCTAssertEqual(source.singles, ["local_network"], "the slow row isn't read again while in flight")
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
        XCTAssertNil(center.statuses["contacts"], "a row the batch left out keeps what it showed")
    }

    /// After an ask the one plain row is read through the same batch route.
    func testAnAskRereadsAPlainRowAsABatchOfOne() async {
        let source = BatchCountingSource(together: true)
        let center = PermissionCenter(
            requirements: [camera, contacts], local: source, asker: FakeAsker(), pollInterval: 60)

        await center.request("camera")

        XCTAssertEqual(source.batches, [["camera"]])
        XCTAssertEqual(source.singles, [])
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
    }

    // MARK: Remembered Automation answers

    /// An Automation target that isn't running can't be checked. Right after
    /// the person allows it (the ask launched it hidden and quit it), the row
    /// shows the answer the ask recorded instead of "Can't check".
    func testAnAutomationTargetAllowedWhileClosedTurnsGreenAfterTheAsk() async throws {
        let suite = "PermissionCenterTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(ScratchDefaults.suite(named: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let music = AutomationTarget(bundleID: "com.example.music", name: "Music")
        let automation = PermissionRequirement(.automation, reason: "r", automationTargets: [music])
        let checks = FakeChecks()
        checks.installed = [music.bundleID]
        let local = LocalStatusSource(
            checks: checks, defaults: defaults, infoDictionary: infoWithEveryUsageKey(), now: { Date() })
        let asker = LivePermissionAsker(
            checks: checks, defaults: defaults, infoDictionary: infoWithEveryUsageKey(), openURL: { _ in },
            askAppleEvents: { _ in .granted })
        let center = PermissionCenter(requirements: [automation], local: local, asker: asker, pollInterval: 60)

        await center.refresh()
        XCTAssertEqual(center.statuses["automation"]?.overall, .unknown)

        await center.request("automation")
        XCTAssertEqual(
            center.statuses["automation"],
            RequirementStatus(
                overall: .granted, targets: [music.bundleID: .granted], note: "Music: allowed as of a moment ago"))
    }

    // MARK: Set-up

    func testDuplicateIDsAreFound() {
        let cameraAgain = PermissionRequirement(.camera, reason: "other")
        let photosAsMicrophone = PermissionRequirement(.photos, reason: "r", id: "microphone")
        let secondCamera = PermissionRequirement(.camera, reason: "r", id: "camera-2")
        XCTAssertEqual(
            PermissionCenter.duplicateIDs(in: [camera, cameraAgain, microphone, photosAsMicrophone]),
            ["camera", "microphone"])
        XCTAssertEqual(PermissionCenter.duplicateIDs(in: [camera, secondCamera]), [])
        XCTAssertEqual(PermissionCenter.duplicateIDs(in: [camera, camera, camera]), ["camera"])
        XCTAssertEqual(PermissionCenter.duplicateIDs(in: []), [])
    }

    /// The Local Network asked flag is written by the asker and read by the
    /// status source, so both must use the same store.
    func testOneDefaultsStoreBacksTheDefaultSourceAndAsker() throws {
        let suite = "PermissionCenterTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(ScratchDefaults.suite(named: suite))
        defer { defaults.removePersistentDomain(forName: suite) }

        let center = PermissionCenter(requirements: [camera], defaults: defaults)
        let local = try XCTUnwrap(center.local as? LocalStatusSource)
        let asker = try XCTUnwrap(center.asker as? LivePermissionAsker)
        XCTAssertTrue(local.defaults === defaults)
        XCTAssertTrue(asker.defaults === defaults)

        // A caller's own source and asker are used as given.
        let source = FakeSource()
        let fakeAsker = FakeAsker()
        let custom = PermissionCenter(requirements: [camera], local: source, asker: fakeAsker, defaults: defaults)
        XCTAssertTrue((custom.local as AnyObject) === source)
        XCTAssertTrue((custom.asker as AnyObject) === fakeAsker)
    }
}
