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
        defaults = UserDefaults(suiteName: suiteName)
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
}
