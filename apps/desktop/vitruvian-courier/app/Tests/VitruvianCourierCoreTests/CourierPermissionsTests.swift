// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import MacPermissions
import XCTest

@testable import VitruvianCourierCore

final class CourierPermissionsTests: XCTestCase {
    func testRequirements() {
        let requirements = CourierPermissions.requirements()
        XCTAssertEqual(
            requirements.map(\.permission),
            [.notifications, .contacts, .calendars, .microphone, .speechRecognition, .downloadsFolder])
        XCTAssertEqual(requirements.map(\.isOptional), [false, true, true, true, true, true])
        for requirement in requirements {
            XCTAssertFalse(requirement.reason.isEmpty, "\(requirement.permission) needs a reason")
            XCTAssertLessThanOrEqual(requirement.reason.count, 120, "\(requirement.permission)'s reason is too long")
        }
        let microphone = requirements.first { $0.permission == .microphone }
        XCTAssertTrue(microphone?.reason.contains("voice notes") == true)
        let downloads = requirements.first { $0.permission == .downloadsFolder }
        XCTAssertTrue(downloads?.reason.contains("attachments") == true)
    }

    @MainActor
    func testMakeCenterHoldsTheSameRequirements() {
        let center = CourierPermissions.makeCenter()
        XCTAssertEqual(center.requirements.map(\.id), CourierPermissions.requirements().map(\.id))
        XCTAssertEqual(center.requirements.map(\.permission), CourierPermissions.requirements().map(\.permission))
        XCTAssertEqual(center.requirements.map(\.isOptional), CourierPermissions.requirements().map(\.isOptional))
    }

    func testFirstRunStepIsOfferedOnlyWhenEverythingIsReady() {
        func offer(_ loaded: Bool = true, _ count: Int = 1, _ closed: Bool = true, _ locked: Bool = false) -> Bool {
            CourierPermissions.shouldOfferStep(
                accountsLoaded: loaded, accountCount: count, loginIsClosed: closed, isLocked: locked)
        }
        XCTAssertTrue(offer())
        XCTAssertFalse(offer(false), "engine has not answered yet")
        XCTAssertFalse(offer(true, 0), "no account yet")
        XCTAssertFalse(offer(true, 1, false), "a sign-in sheet is open")
        XCTAssertFalse(offer(true, 1, true, true), "app is locked")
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
