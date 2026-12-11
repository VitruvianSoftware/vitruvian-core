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
import MacPermissions
import XCTest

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
        let deadline = Date().addingTimeInterval(2)
        while local.calls.count < 2, Date() < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertGreaterThanOrEqual(local.calls.count, 2)

        center.endLiveUpdates(token)
        // Let any refresh already under way finish, then the count must hold still.
        try await Task.sleep(for: .milliseconds(100))
        let settled = local.calls.count
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(local.calls.count, settled)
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
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertGreaterThan(local.calls.count, before)
    }

    func testAnOlderRefreshFinishingLateDoesNotOverwriteANewerOne() async throws {
        let source = GatedSource()
        let center = PermissionCenter(requirements: [camera], local: source, asker: FakeAsker(), pollInterval: 60)
        // The old refresh starts first and stalls on its read.
        let old = Task { await center.refresh() }
        let deadline = Date().addingTimeInterval(2)
        while !source.firstReadIsWaiting, Date() < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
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
        let deadline = Date().addingTimeInterval(2)
        while local.calls.isEmpty, Date() < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertGreaterThanOrEqual(local.calls.count, 1)
        XCTAssertEqual(center.statuses["camera"]?.overall, .granted)
    }
}
