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
import MacTestSupport
import XCTest

final class OnboardingRuleTests: XCTestCase {
    private var defaults: UserDefaults!
    private var suite: String!

    override func setUp() {
        super.setUp()
        suite = "MacPermissionsTests.\(UUID())"
        defaults = ScratchDefaults.suite(named: suite)!
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suite)
        super.tearDown()
    }

    private let camera = PermissionRequirement(.camera, reason: "r")
    private let microphone = PermissionRequirement(.microphone, reason: "r")

    func testFreshInstallShowsTheStep() {
        XCTAssertTrue(PermissionsOnboarding.shouldShow([camera], defaults: defaults))
    }

    func testAfterMarkingShownItDoesNotShowAgain() {
        PermissionsOnboarding.markShown([camera], defaults: defaults)
        XCTAssertFalse(PermissionsOnboarding.shouldShow([camera], defaults: defaults))
    }

    func testANewPermissionShowsTheStepOnce() {
        PermissionsOnboarding.markShown([camera], defaults: defaults)
        XCTAssertTrue(PermissionsOnboarding.shouldShow([camera, microphone], defaults: defaults))
        PermissionsOnboarding.markShown([camera, microphone], defaults: defaults)
        XCTAssertFalse(PermissionsOnboarding.shouldShow([camera, microphone], defaults: defaults))
    }

    func testFewerPermissionsDoNotShowTheStep() {
        PermissionsOnboarding.markShown([camera, microphone], defaults: defaults)
        XCTAssertFalse(PermissionsOnboarding.shouldShow([camera], defaults: defaults))
    }

    func testNoRequirementsNeverShowsTheStep() {
        XCTAssertFalse(PermissionsOnboarding.shouldShow([], defaults: defaults))
    }

    func testMarkingShownKeepsEarlierIDsAndStoresAStringArray() {
        PermissionsOnboarding.markShown([camera], defaults: defaults)
        PermissionsOnboarding.markShown([microphone], defaults: defaults)
        let stored = defaults.stringArray(forKey: PermissionsOnboarding.defaultsKey) ?? []
        XCTAssertEqual(Set(stored), ["camera", "microphone"])
        XCTAssertEqual(PermissionsOnboarding.defaultsKey, "MacPermissions.onboardedPermissions")
    }
}
