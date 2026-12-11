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
import MacTestSupport
import XCTest

@testable import MacPermissions

/// The real asker's guard: without its usage string macOS kills the app the
/// moment it asks, so the asker opens Settings instead. Checked through the
/// Local Network ask, whose asking call goes through the injected checks, so
/// nothing real is asked even if the guard were missing.
final class PermissionAskerTests: XCTestCase {
    private var suiteName = ""
    private var defaults: UserDefaults!

    override func setUp() {
        super.setUp()
        suiteName = "PermissionAskerTests.\(UUID().uuidString)"
        defaults = ScratchDefaults.suite(named: suiteName)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suiteName)
        defaults = nil
        super.tearDown()
    }

    private let localNetwork = PermissionRequirement(.localNetwork, reason: "r", bonjourServiceType: "_example._tcp")

    func testAMissingUsageKeyOpensSettingsInsteadOfAsking() async {
        let checks = FakeChecks()
        let opened = URLRecorder()
        let asker = LivePermissionAsker(
            checks: checks, defaults: defaults, infoDictionary: [:], openURL: { opened.open($0) })

        await asker.ask(localNetwork)

        XCTAssertEqual(checks.calls, [], "the browse that asks never ran")
        XCTAssertFalse(defaults.bool(forKey: LocalStatusSource.localNetworkAskedKey))
        XCTAssertEqual(opened.urls, [MacPermission.localNetwork.settingsURL])
    }

    func testWithTheUsageKeyTheAskRuns() async {
        let checks = FakeChecks()
        let opened = URLRecorder()
        let asker = LivePermissionAsker(
            checks: checks, defaults: defaults, infoDictionary: ["NSLocalNetworkUsageDescription": "To find speakers."],
            openURL: { opened.open($0) })

        await asker.ask(localNetwork)

        XCTAssertEqual(checks.calls, ["localNetworkProbe(_example._tcp)"])
        XCTAssertTrue(defaults.bool(forKey: LocalStatusSource.localNetworkAskedKey))
        XCTAssertEqual(opened.urls, [])
    }

    func testOpenSettingsOpensThePane() {
        let opened = URLRecorder()
        let asker = LivePermissionAsker(
            checks: FakeChecks(), defaults: defaults, infoDictionary: [:], openURL: { opened.open($0) })
        asker.openSettings(.camera)
        XCTAssertEqual(opened.urls, [MacPermission.camera.settingsURL])
    }

    // MARK: Automation answers

    // Bundle IDs no app has, so the ask launches and quits nothing.
    private let alpha = AutomationTarget(bundleID: "com.example.alpha", name: "Alpha")
    private let beta = AutomationTarget(bundleID: "com.example.beta", name: "Beta")

    /// An asker whose Apple Events ask answers from `answers` and logs the
    /// bundle IDs it was asked about, so no dialog shows.
    private func automationAsker(
        _ checks: FakeChecks, answers: [String: PermissionStatus], log: StringLog
    ) -> LivePermissionAsker {
        LivePermissionAsker(
            checks: checks, defaults: defaults, infoDictionary: infoWithEveryUsageKey(), openURL: { _ in },
            askAppleEvents: { bundleID in
                log.append(bundleID)
                return answers[bundleID] ?? .unknown
            })
    }

    /// The ask records each target's answer, so the row can show it once the
    /// target (launched hidden for the ask) has quit again.
    func testTheAutomationAskRecordsItsAnswer() async {
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID, beta.bundleID]
        let log = StringLog()
        let asker = automationAsker(checks, answers: [alpha.bundleID: .granted, beta.bundleID: .denied], log: log)

        let before = Date()
        await asker.ask(PermissionRequirement(.automation, reason: "r", automationTargets: [alpha, beta]))

        XCTAssertEqual(log.all, [alpha.bundleID, beta.bundleID])
        let alphaAnswer = LocalStatusSource.lastAutomationAnswer(for: alpha.bundleID, in: defaults)
        XCTAssertEqual(alphaAnswer?.status, .granted)
        XCTAssertGreaterThanOrEqual(alphaAnswer?.date ?? .distantPast, before)
        XCTAssertEqual(LocalStatusSource.lastAutomationAnswer(for: beta.bundleID, in: defaults)?.status, .denied)
    }

    /// A target last known to be allowed isn't launched and asked again.
    func testTheAutomationAskSkipsTargetsLastKnownToBeAllowed() async {
        LocalStatusSource.recordAutomationAnswer(.granted, for: alpha.bundleID, in: defaults)
        LocalStatusSource.recordAutomationAnswer(.notDetermined, for: beta.bundleID, in: defaults)
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID, beta.bundleID]
        let log = StringLog()
        let asker = automationAsker(checks, answers: [beta.bundleID: .granted], log: log)

        await asker.ask(PermissionRequirement(.automation, reason: "r", automationTargets: [alpha, beta]))

        XCTAssertEqual(log.all, [beta.bundleID], "Alpha was allowed last time, so only Beta is asked")
        XCTAssertEqual(LocalStatusSource.lastAutomationAnswer(for: beta.bundleID, in: defaults)?.status, .granted)
    }

    /// A running target's live answer beats its record: one switched off since
    /// is asked again (macOS then answers without a dialog).
    func testALiveAnswerBeatsTheRecord() async {
        LocalStatusSource.recordAutomationAnswer(.granted, for: alpha.bundleID, in: defaults)
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]
        checks.automationResults = [alpha.bundleID: .denied]
        let log = StringLog()
        let asker = automationAsker(checks, answers: [alpha.bundleID: .denied], log: log)

        await asker.ask(PermissionRequirement(.automation, reason: "r", automationTargets: [alpha]))

        XCTAssertEqual(log.all, [alpha.bundleID])
        XCTAssertEqual(LocalStatusSource.lastAutomationAnswer(for: alpha.bundleID, in: defaults)?.status, .denied)
    }
}
