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

import AppKit
@testable import VrelaySetupCore
import XCTest

/// The setup app starts System Events in the background, so vrelay can read
/// the AppleScript permission instead of answering "Can't check".
final class SystemEventsStarterTests: XCTestCase {
    /// What the injected launcher was asked to do.
    private final class Launches: @unchecked Sendable {
        private let lock = NSLock()
        private var _bundleIDs: [String] = []
        private var _checked: [String] = []
        var bundleIDs: [String] { lock.withLock { _bundleIDs } }
        var checked: [String] { lock.withLock { _checked } }
        func launch(_ id: String) { lock.withLock { _bundleIDs.append(id) } }
        func check(_ id: String) { lock.withLock { _checked.append(id) } }
    }

    func testItStartsSystemEventsWhenItIsNotRunning() {
        let launches = Launches()
        let started = expectation(description: "told once it started")
        let starter = SystemEventsStarter(
            isRunning: { launches.check($0); return false },
            launchHidden: { id, done in
                launches.launch(id)
                done(true)
            })
        let launched = starter.startIfNeeded { ok in
            XCTAssertTrue(ok)
            started.fulfill()
        }
        XCTAssertTrue(launched)
        XCTAssertEqual(launches.checked, ["com.apple.systemevents"])
        XCTAssertEqual(launches.bundleIDs, ["com.apple.systemevents"])
        wait(for: [started], timeout: 1)
    }

    func testItLeavesARunningSystemEventsAlone() {
        let launches = Launches()
        let starter = SystemEventsStarter(
            isRunning: { _ in true },
            launchHidden: { id, done in
                launches.launch(id)
                done(true)
            })
        let launched = starter.startIfNeeded { _ in XCTFail("nothing was launched") }
        XCTAssertFalse(launched)
        XCTAssertEqual(launches.bundleIDs, [], "already running: not launched again")
    }

    /// A launch that fails says so, and nothing else happens.
    func testAFailedLaunchIsReported() {
        let reported = expectation(description: "told it failed")
        SystemEventsStarter(isRunning: { _ in false }, launchHidden: { _, done in done(false) })
            .startIfNeeded { ok in
                XCTAssertFalse(ok)
                reported.fulfill()
            }
        wait(for: [reported], timeout: 1)
    }

    /// The real launch starts it hidden and doesn't bring it forward, as
    /// vrelay's own `open -g -j -b com.apple.systemevents` does.
    func testTheRealLaunchIsHiddenAndStaysInTheBackground() {
        let configuration = SystemEventsStarter.openConfiguration()
        XCTAssertFalse(configuration.activates, "not brought forward")
        XCTAssertTrue(configuration.hides, "hidden")
        XCTAssertFalse(configuration.addsToRecentItems)
        XCTAssertEqual(SystemEventsStarter.bundleID, "com.apple.systemevents")
    }
}
