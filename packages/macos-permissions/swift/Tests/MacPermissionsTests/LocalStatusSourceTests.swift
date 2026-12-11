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
import MacPermissions
import XCTest

/// `LocalStatusSource` reads every status through `PermissionChecks` alone, so
/// opening the permissions step can never make macOS ask.
final class LocalStatusSourceTests: XCTestCase {
    private var suiteName = ""
    private var defaults: UserDefaults!

    override func setUp() {
        super.setUp()
        suiteName = "MacPermissionsTests.\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: suiteName)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suiteName)
        defaults = nil
        super.tearDown()
    }

    private let alpha = AutomationTarget(bundleID: "com.example.alpha", name: "Alpha")
    private let beta = AutomationTarget(bundleID: "com.example.beta", name: "Beta")
    private let gamma = AutomationTarget(bundleID: "com.example.gamma", name: "Gamma")

    private func automationStatus(
        _ checks: FakeChecks, targets: [AutomationTarget]
    ) async -> RequirementStatus {
        let source = LocalStatusSource(checks: checks, defaults: defaults)
        return await source.status(for: PermissionRequirement(.automation, reason: "r", automationTargets: targets))
    }

    func testLocalNetworkNeverAskedDoesNotProbe() async {
        let checks = FakeChecks()
        checks.localNetworkResult = .granted
        let source = LocalStatusSource(checks: checks, defaults: defaults)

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
        let source = LocalStatusSource(checks: checks, defaults: defaults)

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
        // The test runner declares no Bonjour services, so only the requirement could name one.
        XCTAssertNil(Bundle.main.object(forInfoDictionaryKey: "NSBonjourServices"))
        let checks = FakeChecks()
        checks.localNetworkResult = .denied
        let source = LocalStatusSource(checks: checks, defaults: defaults)
        let requirement = PermissionRequirement(.localNetwork, reason: "r")
        let cantCheck = RequirementStatus(overall: .unknown, targets: [:], note: "Can't check from here")

        let neverAsked = await source.status(for: requirement)
        LocalStatusSource.markLocalNetworkAsked(in: defaults)
        let asked = await source.status(for: requirement)

        XCTAssertEqual(neverAsked, cantCheck)
        XCTAssertEqual(asked, cantCheck)
        XCTAssertEqual(checks.calls, [])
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
        let source = LocalStatusSource(checks: checks, defaults: defaults)

        let status = await source.status(for: PermissionRequirement(.downloadsFolder, reason: "r"))

        XCTAssertEqual(status, RequirementStatus(overall: .denied))
        XCTAssertEqual(checks.calls, ["tcc(kTCCServiceSystemPolicyDownloadsFolder)"])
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
        let source = LocalStatusSource(checks: checks, defaults: defaults)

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
}
