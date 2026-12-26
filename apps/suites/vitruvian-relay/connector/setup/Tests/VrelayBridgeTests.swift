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
import VrelaySetupCore
import XCTest

final class VrelayBridgeTests: XCTestCase {
    func testPathsFromTheSetupAppInsideTheRelayApp() {
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: FakeRunner(status: 0))
        XCTAssertEqual(bridge.vrelayURL.path, "/Applications/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay")
        XCTAssertEqual(bridge.appURL.path, "/Applications/Vitruvian Desktop Relay.app")
        XCTAssertEqual(bridge.appURL.pathExtension, "app")
    }

    /// Run outside the relay app (from a build folder), there is no `vrelay`
    /// beside it: one log line says so. Inside the app there is none.
    func testAMissingVrelayGetsOneClearLogLine() throws {
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: FakeRunner(status: 0))
        var checked: [String] = []
        let note = try XCTUnwrap(bridge.missingVrelayNote { checked.append($0); return false })
        XCTAssertEqual(checked, [bridge.vrelayURL.path])
        XCTAssertTrue(note.contains(bridge.vrelayURL.path), note)
        XCTAssertTrue(note.contains("Contents/Helpers"), note)
        XCTAssertFalse(note.contains("\n"), "one line")
        XCTAssertNil(bridge.missingVrelayNote { _ in true }, "present: nothing to log")
    }

    func testPathsStillHoldWithATrailingSlash() {
        let bridge = VrelayBridge(
            setupAppURL: URL(fileURLWithPath: fakeSetupApp.path + "/", isDirectory: true), runner: FakeRunner(status: 0))
        XCTAssertEqual(bridge.vrelayURL.path, "/Applications/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay")
        XCTAssertEqual(bridge.appURL.path, "/Applications/Vitruvian Desktop Relay.app")
    }

    // What `vrelay permissions --report` prints.
    let goodReport =
        #"{"services":[{"service":"desktop_folder","status":"granted"},{"service":"accessibility","status":"not_determined"},{"service":"screen_recording","status":"denied"}],"responsible_path":"/Applications/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay"}"#

    func testReportIsDecodedFromVrelaysOutput() async throws {
        let runner = FakeRunner(status: 0, output: goodReport + "\n")
        let report = try await VrelayBridge(setupAppURL: fakeSetupApp, runner: runner).report()
        XCTAssertEqual(report.status(for: .desktopFolder), .granted)
        XCTAssertEqual(report.status(for: .accessibility), .notDetermined)
        XCTAssertEqual(report.status(for: .screenRecording), .denied)
        XCTAssertEqual(report.status(for: .fullDiskAccess), .unknown)
        XCTAssertEqual(report.responsiblePath, "/Applications/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay")
        XCTAssertEqual(
            runner.calls,
            [
                FakeRunner.Call(
                    executable: URL(fileURLWithPath: "/Applications/Vitruvian Desktop Relay.app/Contents/MacOS/vrelay"),
                    arguments: ["permissions", "--report"], timeLimit: VrelayBridge.reportTimeLimit)
            ])
    }

    func testBadJSONIsNotAReport() async {
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: FakeRunner(status: 0, output: "not json"))
        do {
            _ = try await bridge.report()
            XCTFail("expected an error")
        } catch {
            XCTAssertEqual(error as? VrelayBridgeError, .badReport)
        }
    }

    func testAnAgentThatIsNotRunningIsAnError() async {
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: FakeRunner(status: 1, output: goodReport))
        do {
            _ = try await bridge.report()
            XCTFail("expected an error")
        } catch {
            XCTAssertEqual(error as? VrelayBridgeError, .failed(status: 1))
        }
    }

    func testVrelayThatCannotBeStartedIsAnError() async {
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: FakeRunner { throw CannotStart() })
        do {
            _ = try await bridge.report()
            XCTFail("expected an error")
        } catch {
            XCTAssertTrue(error is CannotStart)
        }
    }

    func testTheReportFeedsThePackagesStatusSource() async {
        let runner = FakeRunner(status: 0, output: goodReport)
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: runner)
        let source = HelperStatusSource { try await bridge.report() }
        let rows = VrelayRequirements.all(appURL: bridge.appURL)
        let report = await source.statuses(for: rows)
        XCTAssertEqual(report.statuses["vrelay.desktop"]?.overall, .granted)
        XCTAssertEqual(report.statuses["vrelay.accessibility"]?.overall, .notDetermined)
        XCTAssertEqual(report.statuses["vrelay.screen_recording"]?.overall, .denied)
        XCTAssertEqual(report.statuses["vrelay.full_disk_access"]?.overall, .unknown)
    }

    func testVrelayThatCannotBeStartedReadsAsTheHelperNotRunning() async {
        // What an ask that can't start relies on: the status read fails the same way.
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: FakeRunner { throw CannotStart() })
        let source = HelperStatusSource { try await bridge.report() }
        let report = await source.statuses(for: VrelayRequirements.all(appURL: bridge.appURL))
        XCTAssertEqual(report.statuses.count, 7)
        for (id, status) in report.statuses {
            XCTAssertEqual(status.overall, .unknown, id)
            XCTAssertEqual(status.note, "The helper isn't running", id)
        }
    }

    func testTheReportLimitIsThePackagesOwn() {
        XCTAssertEqual(VrelayBridge.reportTimeLimit, 2)
    }

    func testAgentNotRunningReadsAsTheHelperNotRunning() async {
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: FakeRunner(status: 1))
        let source = HelperStatusSource { try await bridge.report() }
        let report = await source.statuses(for: VrelayRequirements.all(appURL: bridge.appURL))
        for (id, status) in report.statuses {
            XCTAssertEqual(status.overall, .unknown, id)
            XCTAssertEqual(status.note, "The helper isn't running", id)
        }
    }

    func testAskRunsPermissionsAskWithTheLongLimit() async {
        let runner = FakeRunner(status: 0)
        let status = await VrelayBridge(setupAppURL: fakeSetupApp, runner: runner).ask(key: "documents_folder")
        XCTAssertEqual(status, 0)
        XCTAssertEqual(runner.calls.map(\.arguments), [["permissions", "--ask", "documents_folder"]])
        // --ask waits up to 600 s itself; this limit is the hard stop above that.
        XCTAssertEqual(runner.calls.first?.timeLimit, 630)
    }

    func testAskWithoutVrelayIsNil() async {
        let bridge = VrelayBridge(setupAppURL: fakeSetupApp, runner: FakeRunner { throw CannotStart() })
        let status = await bridge.ask(key: "desktop")
        XCTAssertNil(status)
    }
}
