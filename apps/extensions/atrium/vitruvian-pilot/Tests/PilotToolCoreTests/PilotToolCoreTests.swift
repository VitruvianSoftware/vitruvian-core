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
import PilotToolCore
import VitruvianToolKit
import VitruvianToolProtocol
import XCTest

/// Stands in for the screen: answers with what a test sets, and holds the
/// callbacks so a test decides when a check ends.
final class FakeChecks: PilotChecks, @unchecked Sendable {
    var granted = Readiness(screenRecording: true, accessibility: true)
    var screenCalls = 0
    var overlayCalls = 0
    var pendingScreen: ((CheckResult) -> Void)?
    var pendingOverlay: ((CheckResult) -> Void)?

    func readiness() -> Readiness { granted }

    func checkScreen(_ done: @escaping @Sendable (CheckResult) -> Void) {
        screenCalls += 1
        pendingScreen = done
    }

    func checkOverlay(_ done: @escaping @Sendable (CheckResult) -> Void) {
        overlayCalls += 1
        pendingOverlay = done
    }
}

final class PilotToolCoreTests: XCTestCase {
    func testMissingPermissionsAreNamedInSettingsOrder() {
        XCTAssertEqual(Readiness(screenRecording: false, accessibility: false).missing,
                       ["Accessibility", "Screen Recording"])
        XCTAssertEqual(Readiness(screenRecording: true, accessibility: false).missing, ["Accessibility"])
        XCTAssertTrue(Readiness(screenRecording: true, accessibility: true).ready)
    }

    func testScreenCheckRunsOnceAtATimeAndLandsItsResult() {
        let fake = FakeChecks()
        let pilot = PilotTool(runner: fake)
        XCTAssertTrue(pilot.startScreen { _ in })
        XCTAssertEqual(pilot.checks.screen, .running)
        XCTAssertFalse(pilot.startScreen { _ in }, "a second start while one runs must be refused")
        XCTAssertEqual(fake.screenCalls, 1)
        pilot.finishScreen(.passed("1280×800 JPEG, 90 KB"))
        XCTAssertEqual(pilot.checks.screen, .passed("1280×800 JPEG, 90 KB"))
        XCTAssertTrue(pilot.startScreen { _ in })
        XCTAssertEqual(fake.screenCalls, 2)
    }

    func testScreenCheckFailsWithoutCapturingWhenAtriumLacksScreenRecording() {
        let fake = FakeChecks()
        fake.granted = Readiness(screenRecording: false, accessibility: true)
        let pilot = PilotTool(runner: fake)
        pilot.startScreen { _ in }
        XCTAssertEqual(fake.screenCalls, 0, "no capture may start without the permission")
        XCTAssertEqual(pilot.checks.screen, .failed("Vitruvian Atrium does not have Screen Recording"))
    }

    func testScreenCheckReadsPermissionsAgainFirst() {
        let fake = FakeChecks()
        fake.granted = Readiness(screenRecording: false, accessibility: true)
        let pilot = PilotTool(runner: fake)
        fake.granted = Readiness(screenRecording: true, accessibility: true)
        pilot.startScreen { _ in }
        XCTAssertEqual(fake.screenCalls, 1, "a permission granted after launch must be seen")
    }

    func testOverlayCheckRunsOnceAtATime() {
        let fake = FakeChecks()
        let pilot = PilotTool(runner: fake)
        XCTAssertTrue(pilot.startOverlay { _ in })
        XCTAssertFalse(pilot.startOverlay { _ in })
        XCTAssertEqual(fake.overlayCalls, 1)
        pilot.finishOverlay(.failed("the window server did not show the overlay"))
        XCTAssertEqual(pilot.checks.overlay, .failed("the window server did not show the overlay"))
    }

    func testStatusPutsRunningFirstThenPermissionsThenFailures() {
        let fake = FakeChecks()
        let pilot = PilotTool(runner: fake)
        XCTAssertEqual(pilot.islandStatus().state, .ok)

        pilot.finishOverlay(.failed("x"))
        XCTAssertEqual(pilot.islandStatus().state, .failure)

        fake.granted = Readiness(screenRecording: false, accessibility: false)
        pilot.refresh()
        let status = pilot.islandStatus()
        XCTAssertEqual(status.state, .attention)
        XCTAssertEqual(status.text, "Pilot needs Accessibility and Screen Recording for Vitruvian Atrium")

        pilot.startOverlay { _ in }
        XCTAssertEqual(pilot.islandStatus().state, .busy)
    }

    func testIslandLinksToSettingsOnlyForMissingPermissions() throws {
        let fake = FakeChecks()
        fake.granted = Readiness(screenRecording: false, accessibility: true)
        let pilot = PilotTool(runner: fake)
        let json = try String(decoding: JSONEncoder().encode(pilot.islandPage()), as: UTF8.self)
        XCTAssertTrue(json.contains("Privacy_ScreenCapture"))
        XCTAssertFalse(json.contains("Privacy_Accessibility"))
        XCTAssertTrue(json.contains("checkScreen"))
        XCTAssertTrue(json.contains("showOverlay"))
    }

    func testDryRunIsOnlyTheExactValueOne() {
        XCTAssertTrue(isDryRun([dryRunVariable: "1"]))
        XCTAssertFalse(isDryRun([dryRunVariable: "true"]))
        XCTAssertFalse(isDryRun([:]))
    }

    func testDryRunChecksNeverReportRunning() {
        let pilot = PilotTool(runner: DryRunChecks())
        let box = ResultBox()
        pilot.startScreen { box.value = $0 }
        XCTAssertEqual(box.value, .passed("dry run, nothing captured"))
    }

    func testVersionMatchesTheManifest() throws {
        let url = try XCTUnwrap(Self.manifestURL())
        let manifest = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
        XCTAssertEqual(manifest?["version"] as? String, ToolVersion.current)
        XCTAssertEqual(manifest?["id"] as? String, "dev.vitruvian.pilot")
    }

    /// The manifest from the test's runfiles.
    static func manifestURL() -> URL? {
        let env = ProcessInfo.processInfo.environment
        let roots = [env["TEST_SRCDIR"].map { "\($0)/_main" }, env["RUNFILES_DIR"].map { "\($0)/_main" },
                     FileManager.default.currentDirectoryPath].compactMap { $0 }
        return roots.map { URL(fileURLWithPath: $0).appendingPathComponent("apps/extensions/atrium/vitruvian-pilot/vitruvian-tool.json") }
            .first { FileManager.default.fileExists(atPath: $0.path) }
    }
}

final class ResultBox: @unchecked Sendable {
    var value: CheckResult?
}
