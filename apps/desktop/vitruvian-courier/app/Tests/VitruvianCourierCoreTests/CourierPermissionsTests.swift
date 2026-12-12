// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import MacPermissions
import MacTestSupport
import XCTest

@testable import VitruvianCourierCore

final class CourierPermissionsTests: XCTestCase {
    func testRequirements() {
        let requirements = CourierPermissions.requirements()
        XCTAssertEqual(
            requirements.map(\.permission),
            [.notifications, .contacts, .calendars, .microphone, .speechRecognition, .downloadsFolder, .automation,
             .fullDiskAccess])
        XCTAssertEqual(requirements.map(\.isOptional), [false, true, true, true, true, true, true, true])
        for requirement in requirements {
            XCTAssertFalse(requirement.reason.isEmpty, "\(requirement.permission) needs a reason")
            XCTAssertLessThanOrEqual(requirement.reason.count, 120, "\(requirement.permission)'s reason is too long")
        }
        let microphone = requirements.first { $0.permission == .microphone }
        XCTAssertTrue(microphone?.reason.contains("voice notes") == true)
        let downloads = requirements.first { $0.permission == .downloadsFolder }
        XCTAssertTrue(downloads?.reason.contains("attachments") == true)
        let automation = requirements.first { $0.permission == .automation }
        XCTAssertEqual(automation?.automationTargets.map(\.bundleID), ["com.apple.MobileSMS"])
        XCTAssertTrue(automation?.reason.contains("iMessage") == true)
        let diskAccess = requirements.first { $0.permission == .fullDiskAccess }
        XCTAssertTrue(diskAccess?.reason.contains("iMessage") == true)
    }

    @MainActor
    func testMakeCenterHoldsTheSameRequirements() {
        let center = CourierPermissions.makeCenter()
        XCTAssertEqual(center.requirements.map(\.id), CourierPermissions.requirements().map(\.id))
        XCTAssertEqual(center.requirements.map(\.permission), CourierPermissions.requirements().map(\.permission))
        XCTAssertEqual(center.requirements.map(\.isOptional), CourierPermissions.requirements().map(\.isOptional))
    }

    @MainActor
    func testStatusReadsGoThroughTheChildProcess() {
        XCTAssertTrue(CourierPermissions.makeLocalSource().readsPlainRowsTogether,
                      "the center must read statuses fresh, in a child, or a grant won't show until relaunch")
    }

    func testFirstRunStepIsOfferedOnlyWhenEverythingIsReady() {
        func offer(_ loaded: Bool = true, _ linked: Bool = true, _ closed: Bool = true, _ locked: Bool = false) -> Bool {
            CourierPermissions.shouldOfferStep(
                accountsLoaded: loaded, hasLinkedAccount: linked, loginIsClosed: closed, isLocked: locked)
        }
        XCTAssertTrue(offer())
        XCTAssertFalse(offer(false), "engine has not answered yet")
        XCTAssertFalse(offer(true, false), "no network is linked yet")
        XCTAssertFalse(offer(true, true, false), "a sign-in sheet is open")
        XCTAssertFalse(offer(true, true, true, true), "app is locked")
    }

    /// A fresh install lists every network the engine offers, none of them linked: no offer. A working network is.
    func testLinkedAccountUsesThePickersDefinition() {
        func account(_ state: AccountState, logins: [Login] = []) -> Account {
            Account(network: "n", displayName: "N", flows: ["qr"], state: state, logins: logins)
        }
        let unlinked = [account(.running), account(.notStarted), account(.starting), account(.loggedOut),
                        account(.badCredentials)]
        XCTAssertFalse(CourierPermissions.hasLinkedAccount(in: []))
        XCTAssertFalse(CourierPermissions.hasLinkedAccount(in: unlinked), "networks listed, none linked")
        XCTAssertTrue(CourierPermissions.hasLinkedAccount(in: unlinked + [account(.connected)]))
        XCTAssertTrue(CourierPermissions.hasLinkedAccount(
            in: unlinked + [account(.loggedOut, logins: [Login(accountID: "1", state: .connected)])]),
            "one working login makes the network linked")
    }

    /// The Info.plist carries the usage text macOS shows for every permission the step lists; without it the
    /// request would crash or never show.
    func testInfoPlistCarriesUsageKeysForEveryListedPermission() throws {
        let plist = try XCTUnwrap(NSDictionary(contentsOfFile: Self.infoPlistPath()) as? [String: Any])
        XCTAssertEqual(missingUsageDescriptionKeys(for: CourierPermissions.requirements(), infoDictionary: plist), [])
    }

    /// Every usage string has the entitlement the hardened runtime needs, or macOS refuses its prompt silently.
    func testEntitlementsCoverEveryUsageString() throws {
        let plist = try XCTUnwrap(NSDictionary(contentsOfFile: Self.resourcePath("Info.plist")) as? [String: Any])
        let entitlements = try XCTUnwrap(
            NSDictionary(contentsOfFile: Self.resourcePath("VitruvianCourier.entitlements")) as? [String: Any])
        XCTAssertEqual(missingHardenedRuntimeEntitlements(infoDictionary: plist, entitlements: entitlements), [])
    }

    private static func infoPlistPath() -> String { resourcePath("Info.plist") }

    private static func resourcePath(_ name: String) -> String {
        // Bazel runs the test in its runfiles; SwiftPM from the source tree.
        let candidates: [URL] = [
            ProcessInfo.processInfo.environment["TEST_SRCDIR"].map {
                URL(fileURLWithPath: $0).appendingPathComponent("_main/apps/desktop/vitruvian-courier/app/Resources/\(name)")
            },
            URL(fileURLWithPath: #filePath)
                .deletingLastPathComponent()  // VitruvianCourierCoreTests
                .deletingLastPathComponent()  // Tests
                .deletingLastPathComponent()  // app
                .appendingPathComponent("Resources/\(name)"),
        ].compactMap { $0 }
        return (candidates.first { FileManager.default.fileExists(atPath: $0.path) } ?? candidates[0]).path
    }
}

final class LaunchNotificationAskTests: XCTestCase {
    func testDecision() {
        XCTAssertEqual(LaunchNotificationAsk.decide(stepPending: true), .whenTheStepCloses)
        XCTAssertEqual(LaunchNotificationAsk.decide(stepPending: false), .now)
    }

    func testDecisionFollowsTheOnboardingRecord() throws {
        let defaults = try XCTUnwrap(ScratchDefaults.suite(named: "LaunchNotificationAskTests-\(UUID().uuidString)"))
        let requirements = CourierPermissions.requirements()
        XCTAssertEqual(LaunchNotificationAsk.decide(requirements: requirements, defaults: defaults), .whenTheStepCloses)
        PermissionsOnboarding.markShown(requirements, defaults: defaults)
        XCTAssertEqual(LaunchNotificationAsk.decide(requirements: requirements, defaults: defaults), .now)
    }

    @MainActor
    func testStepPendingAsksNothingAtLaunchThenOnceWhenItCloses() {
        var asks = 0
        let asker = LaunchNotificationAsker(decision: .whenTheStepCloses) { asks += 1 }
        asker.launch()
        XCTAssertEqual(asks, 0, "no ask while the step is still to come")
        asker.stepClosed()
        XCTAssertEqual(asks, 1)
        asker.stepClosed()
        XCTAssertEqual(asks, 1, "asked once")
    }

    @MainActor
    func testAlreadyOnboardedAsksAtLaunchOnly() {
        var asks = 0
        let asker = LaunchNotificationAsker(decision: .now) { asks += 1 }
        asker.launch()
        XCTAssertEqual(asks, 1)
        asker.stepClosed()
        asker.launch()
        XCTAssertEqual(asks, 1)
    }
}
