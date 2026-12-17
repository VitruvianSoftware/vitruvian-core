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

/// `LocalStatusSource` reads every status through `PermissionChecks` alone, so
/// opening the permissions step can never make macOS ask.
final class LocalStatusSourceTests: XCTestCase {
    private var suiteName = ""
    private var defaults: UserDefaults!

    override func setUp() {
        super.setUp()
        suiteName = "MacPermissionsTests.\(UUID().uuidString)"
        defaults = ScratchDefaults.suite(named: suiteName)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suiteName)
        defaults = nil
        super.tearDown()
    }

    private let alpha = AutomationTarget(bundleID: "com.example.alpha", name: "Alpha")
    private let beta = AutomationTarget(bundleID: "com.example.beta", name: "Beta")
    private let gamma = AutomationTarget(bundleID: "com.example.gamma", name: "Gamma")

    /// A source whose Info.plist declares every usage key, so no read adds a
    /// "missing key" note.
    private func source(_ checks: FakeChecks, info: [String: Any] = infoWithEveryUsageKey()) -> LocalStatusSource {
        LocalStatusSource(checks: checks, defaults: defaults, infoDictionary: info)
    }

    private func automationStatus(
        _ checks: FakeChecks, targets: [AutomationTarget]
    ) async -> RequirementStatus {
        let source = self.source(checks)
        return await source.status(for: PermissionRequirement(.automation, reason: "r", automationTargets: targets))
    }

    func testLocalNetworkNeverAskedDoesNotProbe() async {
        let checks = FakeChecks()
        checks.localNetworkResult = .granted
        let source = self.source(checks)

        let status = await source.status(
            for: PermissionRequirement(.localNetwork, reason: "r", bonjourServiceType: "_googlecast._tcp"))

        XCTAssertEqual(status, RequirementStatus(overall: .notDetermined))
        XCTAssertFalse(checks.calls.contains { $0.hasPrefix("localNetworkProbe") }, "\(checks.calls)")
    }

    func testLocalNetworkAskedProbesWithDeclaredType() async {
        LocalStatusSource.markLocalNetworkAsked(in: defaults)
        XCTAssertTrue(defaults.bool(forKey: "MacPermissions.localNetworkAsked"))
        let checks = FakeChecks()
        checks.localNetworkResult = .denied
        let source = self.source(checks)

        let status = await source.status(
            for: PermissionRequirement(.localNetwork, reason: "r", bonjourServiceType: "_googlecast._tcp"))

        XCTAssertEqual(status, RequirementStatus(overall: .denied))
        XCTAssertEqual(checks.calls, ["localNetworkProbe(_googlecast._tcp)"])
    }

    func testBonjourTypeFallbacks() {
        let declared = PermissionRequirement(.localNetwork, reason: "r", bonjourServiceType: "_googlecast._tcp")
        let undeclared = PermissionRequirement(.localNetwork, reason: "r")
        let info: [String: Any] = ["NSBonjourServices": ["_airplay._tcp", "_raop._tcp"]]

        XCTAssertEqual(resolvedBonjourServiceType(requirement: declared, infoDictionary: info), "_googlecast._tcp")
        XCTAssertEqual(resolvedBonjourServiceType(requirement: declared, infoDictionary: nil), "_googlecast._tcp")
        XCTAssertEqual(resolvedBonjourServiceType(requirement: undeclared, infoDictionary: info), "_airplay._tcp")
        // No type anywhere: there is nothing macOS would let the app browse for.
        XCTAssertNil(resolvedBonjourServiceType(requirement: undeclared, infoDictionary: [:]))
        XCTAssertNil(resolvedBonjourServiceType(
            requirement: undeclared, infoDictionary: ["NSBonjourServices": [String]()]))
        XCTAssertNil(resolvedBonjourServiceType(requirement: undeclared, infoDictionary: nil))
    }

    func testLocalNetworkWithoutServiceTypeCantBeChecked() async {
        // The Info.plist declares no Bonjour services, so only the requirement could name one.
        let checks = FakeChecks()
        checks.localNetworkResult = .denied
        let source = self.source(checks)
        let requirement = PermissionRequirement(.localNetwork, reason: "r")
        let cantCheck = RequirementStatus(overall: .unknown, targets: [:], note: "Can't check from here")

        let neverAsked = await source.status(for: requirement)
        LocalStatusSource.markLocalNetworkAsked(in: defaults)
        let asked = await source.status(for: requirement)

        XCTAssertEqual(neverAsked, cantCheck)
        XCTAssertEqual(asked, cantCheck)
        XCTAssertEqual(checks.calls, [])
    }

    /// The Bonjour type to browse for comes from the same Info.plist as the usage keys.
    func testLocalNetworkBrowsesForTheTypeTheInfoPlistDeclares() async {
        LocalStatusSource.markLocalNetworkAsked(in: defaults)
        let checks = FakeChecks()
        checks.localNetworkResult = .granted
        var info = infoWithEveryUsageKey()
        info["NSBonjourServices"] = ["_airplay._tcp"]

        let status = await source(checks, info: info).status(for: PermissionRequirement(.localNetwork, reason: "r"))

        XCTAssertEqual(status, RequirementStatus(overall: .granted))
        XCTAssertEqual(checks.calls, ["localNetworkProbe(_airplay._tcp)"])
    }

    /// Without its usage string macOS kills the app when it asks, so the row
    /// names the missing key for the app's developer.
    func testAMissingUsageKeyIsNamedInTheNote() async {
        let checks = FakeChecks()
        checks.cameraResult = .notDetermined
        checks.accessibilityResult = .granted
        let camera = PermissionRequirement(.camera, reason: "r")

        let missing = await source(checks, info: [:]).status(for: camera)
        let declared = await source(checks, info: ["NSCameraUsageDescription": "To see you."]).status(for: camera)
        let empty = await source(checks, info: ["NSCameraUsageDescription": ""]).status(for: camera)
        let accessibility = PermissionRequirement(.accessibility, reason: "r")
        let noKeyNeeded = await source(checks, info: [:]).status(for: accessibility)

        let note = "This app's Info.plist is missing NSCameraUsageDescription"
        XCTAssertEqual(missing, RequirementStatus(overall: .notDetermined, note: note))
        XCTAssertEqual(declared, RequirementStatus(overall: .notDetermined))
        XCTAssertEqual(empty, RequirementStatus(overall: .notDetermined, note: note), "an empty string is missing too")
        XCTAssertEqual(noKeyNeeded, RequirementStatus(overall: .granted))
    }

    func testByDefaultTheKeysComeFromThisAppsInfoPlist() async {
        // The test runner's Info.plist declares no usage strings.
        XCTAssertNil(Bundle.main.object(forInfoDictionaryKey: "NSMicrophoneUsageDescription"))
        let source = LocalStatusSource(checks: FakeChecks(), defaults: defaults)

        let status = await source.status(for: PermissionRequirement(.microphone, reason: "r"))

        XCTAssertEqual(status.note, "This app's Info.plist is missing NSMicrophoneUsageDescription")
    }

    func testAMissingKeyNoteComesBeforeTheRowsOwnNote() async {
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]

        let status = await source(checks, info: [:]).status(
            for: PermissionRequirement(.automation, reason: "r", automationTargets: [alpha]))

        XCTAssertEqual(
            status.note, "This app's Info.plist is missing NSAppleEventsUsageDescription\nOpen Alpha to check")
    }

    func testAutomationHidesUninstalledAndUnknownWhenNotRunning() async {
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID, beta.bundleID]
        checks.running = [alpha.bundleID]
        checks.automationResults = [alpha.bundleID: .granted, beta.bundleID: .granted, gamma.bundleID: .granted]

        let status = await automationStatus(checks, targets: [alpha, beta, gamma])

        XCTAssertEqual(status.targets, [alpha.bundleID: .granted, beta.bundleID: .unknown])
        XCTAssertEqual(status.overall, .unknown)
        XCTAssertEqual(status.note, "Open Beta to check")
        // A target that isn't running is never sent an Apple Event check.
        XCTAssertFalse(checks.calls.contains("automation(\(beta.bundleID))"), "\(checks.calls)")
        XCTAssertFalse(checks.calls.contains("automation(\(gamma.bundleID))"), "\(checks.calls)")
    }

    func testAutomationNoteNamesEveryAppToOpen() async {
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID, beta.bundleID, gamma.bundleID]

        let status = await automationStatus(checks, targets: [alpha, beta, gamma])

        XCTAssertEqual(status.overall, .unknown)
        XCTAssertEqual(status.note, "Open Alpha, Beta and Gamma to check")
    }

    func testAutomationNoneInstalled() async {
        let checks = FakeChecks()

        let status = await automationStatus(checks, targets: [alpha, beta])

        XCTAssertEqual(status, RequirementStatus(overall: .unknown, targets: [:], note: "None of these apps are installed"))
    }

    func testAutomationOverallPrecedence() async {
        let cases: [([PermissionStatus], PermissionStatus)] = [
            ([.granted, .denied, .notDetermined], .denied),
            ([.granted, .notDetermined], .notDetermined),
            ([.granted, .granted], .granted),
        ]
        let all = [alpha, beta, gamma]
        for (results, expected) in cases {
            let checks = FakeChecks()
            let targets = Array(all.prefix(results.count))
            for (target, result) in zip(targets, results) {
                checks.installed.insert(target.bundleID)
                checks.running.insert(target.bundleID)
                checks.automationResults[target.bundleID] = result
            }

            let status = await automationStatus(checks, targets: targets)

            XCTAssertEqual(status.overall, expected, "\(results)")
            XCTAssertNil(status.note, "\(results)")
        }
    }

    func testFoldersUseTCCService() async {
        let checks = FakeChecks()
        checks.tccResults = ["kTCCServiceSystemPolicyDownloadsFolder": .denied]
        let source = self.source(checks)

        let status = await source.status(for: PermissionRequirement(.downloadsFolder, reason: "r"))

        XCTAssertEqual(status, RequirementStatus(overall: .denied))
        XCTAssertEqual(
            checks.calls,
            ["tcc(kTCCServiceSystemPolicyDownloadsFolder)", "tcc(kTCCServiceSystemPolicyAllFiles)"])
    }

    func testNotificationGuard() throws {
        let scratch = FileManager.default.temporaryDirectory
            .appendingPathComponent("MacPermissionsTests-\(UUID().uuidString)")
        let app = scratch.appendingPathComponent("Example.app")
        let appex = scratch.appendingPathComponent("Example.appex")
        let plain = scratch.appendingPathComponent("tool")
        for folder in [app, appex, plain] {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        }
        defer { try? FileManager.default.removeItem(at: scratch) }
        let id = "com.example.app"

        XCTAssertTrue(LivePermissionChecks.canAskNotificationCenter(bundleID: id, bundlePath: app.path))
        XCTAssertTrue(LivePermissionChecks.canAskNotificationCenter(bundleID: id, bundlePath: appex.path))
        XCTAssertFalse(LivePermissionChecks.canAskNotificationCenter(bundleID: nil, bundlePath: app.path))
        XCTAssertFalse(LivePermissionChecks.canAskNotificationCenter(bundleID: "", bundlePath: app.path))
        // A command-line tool with an embedded Info.plist has an ID, and its
        // "bundle" is the existing folder it sits in: still not safe.
        XCTAssertFalse(LivePermissionChecks.canAskNotificationCenter(bundleID: id, bundlePath: plain.path))
        XCTAssertFalse(LivePermissionChecks.canAskNotificationCenter(bundleID: id, bundlePath: NSTemporaryDirectory()))
        // A moved or deleted app.
        XCTAssertFalse(LivePermissionChecks.canAskNotificationCenter(
            bundleID: id, bundlePath: scratch.appendingPathComponent("Gone.app").path))
    }

    func testStatusPathNeverAsks() async {
        // Flag set, so the Local Network path probes too: every branch runs.
        LocalStatusSource.markLocalNetworkAsked(in: defaults)
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]
        checks.running = [alpha.bundleID]
        let source = self.source(checks)

        for permission in MacPermission.allCases {
            let requirement = PermissionRequirement(
                permission, reason: "r", automationTargets: [alpha], bonjourServiceType: "_http._tcp")
            let before = checks.calls.count
            _ = await source.status(for: requirement)
            XCTAssertGreaterThan(checks.calls.count, before, "\(permission) read nothing through PermissionChecks")
        }

        // The source cannot ask: it holds nothing that can. SourceScanTests
        // checks the code itself.
        let askers = Mirror(reflecting: source).children.filter { $0.value is any PermissionAsker }
        XCTAssertTrue(askers.isEmpty, "LocalStatusSource holds a PermissionAsker: \(askers.map(\.label))")
    }

    // MARK: Remembered Automation answers

    private let now = Date(timeIntervalSinceReferenceDate: 800_000_000)
    private let day: TimeInterval = 86_400

    /// A source whose clock reads `now`.
    private func source(_ checks: FakeChecks, at now: Date) -> LocalStatusSource {
        LocalStatusSource(checks: checks, defaults: defaults, infoDictionary: infoWithEveryUsageKey(), now: { now })
    }

    /// A target that isn't running shows the last answer recorded for it,
    /// with how old that answer is. All allowed: the row is green, no button.
    func testARecordedAnswerShowsForATargetThatIsNotRunning() async {
        LocalStatusSource.recordAutomationAnswer(.granted, for: alpha.bundleID, at: now - 2 * day, in: defaults)
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]
        let requirement = PermissionRequirement(.automation, reason: "r", automationTargets: [alpha])

        let status = await source(checks, at: now).status(for: requirement)

        XCTAssertEqual(
            status,
            RequirementStatus(
                overall: .granted, targets: [alpha.bundleID: .granted], note: "Alpha: allowed as of 2 days ago"))
        XCTAssertNil(RowAction(requirement: requirement, status: status), "everything is on: no button")
        XCTAssertFalse(checks.calls.contains("automation(\(alpha.bundleID))"), "\(checks.calls)")
    }

    func testWithoutARecordATargetThatIsNotRunningStaysUnknown() async {
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]
        let requirement = PermissionRequirement(.automation, reason: "r", automationTargets: [alpha])

        let status = await source(checks, at: now).status(for: requirement)

        XCTAssertEqual(
            status,
            RequirementStatus(overall: .unknown, targets: [alpha.bundleID: .unknown], note: "Open Alpha to check"))
        XCTAssertEqual(RowAction(requirement: requirement, status: status), .allow)
    }

    /// Recorded answers count toward the row's status like checked ones, and
    /// each gets its own line under any "Open … to check".
    func testRecordedAnswersCountTowardTheRowsStatus() async {
        LocalStatusSource.recordAutomationAnswer(.denied, for: alpha.bundleID, at: now - 3_600, in: defaults)
        LocalStatusSource.recordAutomationAnswer(.notDetermined, for: gamma.bundleID, at: now - 30, in: defaults)
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID, beta.bundleID, gamma.bundleID]
        let requirement = PermissionRequirement(.automation, reason: "r", automationTargets: [alpha, beta, gamma])

        let status = await source(checks, at: now).status(for: requirement)

        XCTAssertEqual(
            status,
            RequirementStatus(
                overall: .denied,
                targets: [alpha.bundleID: .denied, beta.bundleID: .unknown, gamma.bundleID: .notDetermined],
                note: "Open Beta to check\nAlpha: off as of 1 hour ago\nGamma: not asked yet as of a moment ago"))
        XCTAssertEqual(RowAction(requirement: requirement, status: status), .openSettings)
    }

    /// Each check of a running target records its answer, with the time.
    /// "Can't check" is no answer, so it keeps the record.
    func testARunningTargetsCheckUpdatesTheRecord() async {
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]
        checks.running = [alpha.bundleID]
        let requirement = PermissionRequirement(.automation, reason: "r", automationTargets: [alpha])

        checks.automationResults = [alpha.bundleID: .granted]
        let first = await source(checks, at: now).status(for: requirement)
        XCTAssertEqual(first, RequirementStatus(overall: .granted, targets: [alpha.bundleID: .granted]))
        XCTAssertEqual(
            LocalStatusSource.lastAutomationAnswer(for: alpha.bundleID, in: defaults),
            LocalStatusSource.AutomationAnswer(status: .granted, date: now))

        checks.automationResults = [alpha.bundleID: .denied]
        _ = await source(checks, at: now + 60).status(for: requirement)
        XCTAssertEqual(
            LocalStatusSource.lastAutomationAnswer(for: alpha.bundleID, in: defaults),
            LocalStatusSource.AutomationAnswer(status: .denied, date: now + 60))

        checks.automationResults = [:]
        _ = await source(checks, at: now + 120).status(for: requirement)
        XCTAssertEqual(
            LocalStatusSource.lastAutomationAnswer(for: alpha.bundleID, in: defaults),
            LocalStatusSource.AutomationAnswer(status: .denied, date: now + 60))
    }

    /// A running target whose check can't answer (an Apple Events error)
    /// falls back to its recorded answer, like a closed one, and keeps it.
    func testARunningTargetThatCantBeCheckedFallsBackToItsRecord() async {
        LocalStatusSource.recordAutomationAnswer(.granted, for: alpha.bundleID, at: now - 3_600, in: defaults)
        let checks = FakeChecks()
        checks.installed = [alpha.bundleID]
        checks.running = [alpha.bundleID]
        let requirement = PermissionRequirement(.automation, reason: "r", automationTargets: [alpha])

        let status = await source(checks, at: now).status(for: requirement)

        XCTAssertEqual(
            status,
            RequirementStatus(
                overall: .granted, targets: [alpha.bundleID: .granted], note: "Alpha: allowed as of 1 hour ago"))
        XCTAssertTrue(checks.calls.contains("automation(\(alpha.bundleID))"), "the running target was checked first")
        XCTAssertEqual(
            LocalStatusSource.lastAutomationAnswer(for: alpha.bundleID, in: defaults),
            LocalStatusSource.AutomationAnswer(status: .granted, date: now - 3_600))
    }

    func testRecordsAreKeptPerTargetUnderThePrefix() {
        LocalStatusSource.recordAutomationAnswer(.granted, for: alpha.bundleID, at: now, in: defaults)
        LocalStatusSource.recordAutomationAnswer(.unknown, for: beta.bundleID, at: now, in: defaults)

        XCTAssertEqual(LocalStatusSource.automationAnswerKeyPrefix, "MacPermissions.automation.")
        XCTAssertNotNil(defaults.object(forKey: "MacPermissions.automation.com.example.alpha"))
        XCTAssertNil(defaults.object(forKey: "MacPermissions.automation.com.example.beta"), "unknown isn't recorded")
        XCTAssertNil(LocalStatusSource.lastAutomationAnswer(for: beta.bundleID, in: defaults))
        // Something else under the key reads as no record.
        defaults.set("granted", forKey: "MacPermissions.automation.com.example.gamma")
        XCTAssertNil(LocalStatusSource.lastAutomationAnswer(for: gamma.bundleID, in: defaults))
    }

    func testTimeAgoWording() {
        let cases: [(TimeInterval, String)] = [
            (-30, "a moment ago"), (0, "a moment ago"), (59, "a moment ago"),
            (60, "1 minute ago"), (119, "1 minute ago"), (120, "2 minutes ago"), (3_599, "59 minutes ago"),
            (3_600, "1 hour ago"), (7_200, "2 hours ago"), (day - 1, "23 hours ago"),
            (day, "1 day ago"), (2 * day, "2 days ago"), (45 * day, "45 days ago"),
        ]
        for (age, words) in cases {
            XCTAssertEqual(timeAgo(now - age, now: now), words, "\(age) s")
        }
    }

    func testFoldersReportGrantedWhenFullDiskAccessIsGranted() async {
        let folders: [(MacPermission, String)] = [
            (.desktopFolder, "kTCCServiceSystemPolicyDesktopFolder"),
            (.documentsFolder, "kTCCServiceSystemPolicyDocumentsFolder"),
            (.downloadsFolder, "kTCCServiceSystemPolicyDownloadsFolder"),
        ]
        for (permission, service) in folders {
            for direct in [PermissionStatus.notDetermined, .denied, .unknown] {
                let checks = FakeChecks()
                checks.tccResults = [
                    service: direct,
                    "kTCCServiceSystemPolicyAllFiles": .granted,
                ]
                let status = await self.source(checks).status(for: PermissionRequirement(permission, reason: "r"))
                XCTAssertEqual(status.overall, .granted, "\(permission) with direct \(direct)")
            }
        }
    }

    func testFolderGrantedDirectlySkipsFullDiskAccessCheck() async {
        let checks = FakeChecks()
        checks.tccResults = [
            "kTCCServiceSystemPolicyDownloadsFolder": .granted,
            "kTCCServiceSystemPolicyAllFiles": .denied,
        ]

        let status = await self.source(checks).status(for: PermissionRequirement(.downloadsFolder, reason: "r"))

        XCTAssertEqual(status.overall, .granted)
        XCTAssertEqual(checks.calls, ["tcc(kTCCServiceSystemPolicyDownloadsFolder)"])
    }

    func testNonFolderDoesNotFallBackToFullDiskAccess() async {
        let checks = FakeChecks()
        checks.cameraResult = .notDetermined
        checks.tccResults = ["kTCCServiceSystemPolicyAllFiles": .granted]

        let status = await self.source(checks).status(for: PermissionRequirement(.camera, reason: "r"))

        XCTAssertEqual(status.overall, .notDetermined)
    }
}
