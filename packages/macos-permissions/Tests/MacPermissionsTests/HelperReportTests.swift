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

import Foundation
import XCTest

@testable import MacPermissions

/// The helper's JSON report and the source that reads it.
final class HelperReportTests: XCTestCase {
    private func decode(_ json: String) throws -> HelperPermissionReport {
        try JSONDecoder().decode(HelperPermissionReport.self, from: Data(json.utf8))
    }

    func testDecodesReport() throws {
        let report = try decode("""
        {"services":[{"service":"screen_recording","status":"granted"},\
        {"service":"accessibility","status":"denied"}],\
        "responsible_path":"/A.app/Contents/MacOS/a"}
        """)
        XCTAssertEqual(report.status(for: .screenRecording), .granted)
        XCTAssertEqual(report.status(for: .accessibility), .denied)
        XCTAssertEqual(report.status(for: .camera), .unknown)
        XCTAssertEqual(report.responsiblePath, "/A.app/Contents/MacOS/a")
    }

    func testUnknownServiceSkippedAndUnknownStatusIsUnknown() throws {
        let report = try decode("""
        {"services":[{"service":"teleport","status":"granted"},\
        {"service":"camera","status":"maybe"}]}
        """)
        XCTAssertEqual(report.status(for: .camera), .unknown)
        XCTAssertNil(report.responsiblePath)
    }

    func testEmptyObjectDecodesAsNoServices() throws {
        let report = try decode("{}")
        for permission in MacPermission.allCases {
            XCTAssertEqual(report.status(for: permission), .unknown)
        }
    }

    func testHelperDownReadsUnknownWithNote() async {
        let source = HelperStatusSource(fetch: { throw URLError(.cannotConnectToHost) })
        let requirement = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: nil))
        let status = await source.status(for: requirement)
        XCTAssertEqual(status, RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't running"))
        let path = await source.responsiblePath()
        XCTAssertNil(path)
    }

    func testReportReadsThroughTheSource() async {
        let report = HelperPermissionReport(
            services: [.init(service: "camera", status: "granted")],
            responsiblePath: "/B.app/Contents/MacOS/b")
        let source = HelperStatusSource(fetch: { report })
        let requirement = PermissionRequirement(.camera, reason: "r", origin: .helper(appURL: nil))
        let status = await source.status(for: requirement)
        XCTAssertEqual(status, RequirementStatus(overall: .granted))
        let path = await source.responsiblePath()
        XCTAssertEqual(path, "/B.app/Contents/MacOS/b")
    }

    /// A helper that never answers reads "not responding" once the time limit
    /// is up, instead of holding the caller forever.
    func testAHelperThatNeverAnswersReadsNotRespondingAfterTheLimit() async {
        let stuck = StuckFetch()
        defer { stuck.releaseAll() }
        let source = HelperStatusSource(timeLimit: .milliseconds(150)) { try await stuck.fetch() }
        let requirement = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: nil))

        let start = ContinuousClock.now
        let status = await source.status(for: requirement)
        let path = await source.responsiblePath()
        let elapsed = ContinuousClock.now - start

        XCTAssertEqual(status, RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't responding"))
        XCTAssertNil(path)
        XCTAssertLessThan(elapsed, .seconds(1), "two reads, each cut off at 150 ms")
    }

    func testTheDefaultTimeLimitIsTwoSeconds() {
        XCTAssertEqual(HelperStatusSource.defaultTimeLimit, .seconds(2))
    }

    /// Several rows and the path, read together, take one fetch.
    func testReadingSeveralRequirementsTakesOneFetch() async {
        let fetches = CallCounter()
        let report = HelperPermissionReport(
            services: [.init(service: "camera", status: "granted"), .init(service: "accessibility", status: "denied")],
            responsiblePath: "/B.app/Contents/MacOS/b")
        let source = HelperStatusSource {
            fetches.increment()
            return report
        }
        let rows = [
            PermissionRequirement(.camera, reason: "r", origin: .helper(appURL: nil)),
            PermissionRequirement(.accessibility, reason: "r", origin: .helper(appURL: nil)),
            PermissionRequirement(.microphone, reason: "r", origin: .helper(appURL: nil)),
        ]
        let read = await source.statuses(for: rows)
        XCTAssertEqual(fetches.count, 1)
        XCTAssertEqual(
            read,
            StatusReport(
                statuses: [
                    "camera": RequirementStatus(overall: .granted),
                    "accessibility": RequirementStatus(overall: .denied),
                    "microphone": RequirementStatus(overall: .unknown),
                ],
                responsiblePath: "/B.app/Contents/MacOS/b"))
    }

    func testReadingSeveralFromADownHelper() async {
        let source = HelperStatusSource(fetch: { throw URLError(.cannotConnectToHost) })
        let rows = [PermissionRequirement(.camera, reason: "r", origin: .helper(appURL: nil))]
        let read = await source.statuses(for: rows)
        XCTAssertEqual(
            read,
            StatusReport(statuses: ["camera": RequirementStatus(overall: .unknown, note: "The helper isn't running")]))
    }

    // MARK: The time limit cancels whichever side loses

    private let screenRecordingRow = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: nil))
    private let notResponding = RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't responding")

    /// A fetch still running at the time limit is cancelled, not left to run.
    @MainActor
    func testAFetchPastTheLimitIsCancelled() async throws {
        let fetch = CancellationWatch()
        let source = HelperStatusSource(timeLimit: .milliseconds(150)) {
            try await fetch.wait(.seconds(5))
            return HelperPermissionReport(services: [], responsiblePath: nil)
        }

        let start = ContinuousClock.now
        let read = await source.statuses(for: [screenRecordingRow])
        try await waitUntil { fetch.cancelled != nil }

        XCTAssertEqual(read.statuses["screen_recording"], notResponding)
        let cancelled = try XCTUnwrap(fetch.cancelled, "the fetch was left running past the limit")
        XCTAssertGreaterThanOrEqual(cancelled - start, .milliseconds(150), "cancelled before the limit")
        XCTAssertLessThan(cancelled - start, .seconds(1), "cancelled at the limit")
    }

    /// A fetch that answers in time cancels the timer, which would otherwise
    /// sit out the whole limit. The fetch takes 50 ms, so set-up has stored
    /// the timer by then and the fetch's own finish is what cancels it.
    @MainActor
    func testAFetchThatAnswersInTimeCancelsTheTimer() async throws {
        let timer = CancellationWatch()
        let report = HelperPermissionReport(services: [.init(service: "screen_recording", status: "granted")])
        let source = HelperStatusSource(timeLimit: .seconds(5), sleep: { try await timer.wait($0) }) {
            try await Task.sleep(for: .milliseconds(50))
            return report
        }

        let start = ContinuousClock.now
        let read = await source.statuses(for: [screenRecordingRow])
        try await waitUntil { timer.cancelled != nil }

        XCTAssertEqual(read.statuses["screen_recording"], RequirementStatus(overall: .granted))
        let cancelled = try XCTUnwrap(timer.cancelled, "the timer was left running after the answer")
        XCTAssertLessThan(cancelled - start, .seconds(1))
    }

    /// With a time limit near zero the timer can run out before set-up has
    /// stored the fetch, so the timer has nothing to cancel yet. Set-up
    /// cancels it then. The pause before storing makes that order certain.
    @MainActor
    func testANearZeroLimitThatRunsOutDuringSetUpStillCancelsTheFetch() async throws {
        let fetch = CancellationWatch()
        let source = HelperStatusSource(
            timeLimit: .zero, sleep: { try await Task.sleep(for: $0) },
            beforeStoringTasks: { Thread.sleep(forTimeInterval: 0.2) }
        ) {
            try await fetch.wait(.seconds(5))
            return HelperPermissionReport(services: [], responsiblePath: nil)
        }

        let read = await source.statuses(for: [screenRecordingRow])
        try await waitUntil { fetch.cancelled != nil }

        XCTAssertEqual(read.statuses["screen_recording"], notResponding)
        XCTAssertNotNil(fetch.cancelled, "the fetch was left running")
    }

    func testPreflightOfBogusServiceIsNotGranted() {
        XCTAssertNotEqual(TCCPreflight.status(service: "kTCCServiceBogusForTest"), .granted)
    }

    func testFoldersReportGrantedWhenHelperHasFullDiskAccess() {
        let report = HelperPermissionReport(services: [
            .init(service: "full_disk_access", status: "granted"),
            .init(service: "downloads_folder", status: "not_determined"),
            .init(service: "desktop_folder", status: "denied"),
            .init(service: "camera", status: "not_determined"),
        ])
        XCTAssertEqual(report.status(for: .downloadsFolder), .granted)
        XCTAssertEqual(report.status(for: .desktopFolder), .granted)
        XCTAssertEqual(report.status(for: .documentsFolder), .granted)
        XCTAssertEqual(report.status(for: .camera), .notDetermined)

        let ungranted = HelperPermissionReport(services: [
            .init(service: "full_disk_access", status: "not_determined"),
            .init(service: "downloads_folder", status: "not_determined"),
            .init(service: "desktop_folder", status: "denied"),
        ])
        XCTAssertEqual(ungranted.status(for: .downloadsFolder), .notDetermined)
        XCTAssertEqual(ungranted.status(for: .desktopFolder), .denied)
    }
}
