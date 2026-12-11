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
import VrelaySetupCore
import XCTest

/// Every time the window is shown, not only at launch, System Events is
/// started if it isn't running: it may have quit since the app opened.
@MainActor
final class SetupPresenterTests: XCTestCase {
    private final class Log: @unchecked Sendable {
        private let lock = NSLock()
        private var _calls: [String] = []
        var calls: [String] { lock.withLock { _calls } }
        func append(_ call: String) { lock.withLock { _calls.append(call) } }
    }

    func testEachPresentStartsSystemEventsIfNeededThenShowsTheWindow() async {
        let log = Log()
        let starter = SystemEventsStarter(
            isRunning: { _ in log.append("check"); return false },
            launchHidden: { _, done in
                log.append("launch")
                done(true)
            })
        let presenter = SetupPresenter(starter: starter, refresh: { log.append("refresh") }) { log.append("show") }
        presenter.present()
        presenter.present()
        XCTAssertEqual(log.calls.filter { $0 == "launch" }.count, 2, "launched on reopen too")
        XCTAssertEqual(log.calls.filter { $0 == "show" }.count, 2)
        for _ in 0..<100 where log.calls.filter({ $0 == "refresh" }).count < 2 {
            try? await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(log.calls.filter { $0 == "refresh" }.count, 2, "the rows are read again after each launch")
    }

    func testARunningSystemEventsIsLeftAloneAndTheWindowStillShows() {
        let log = Log()
        let starter = SystemEventsStarter(
            isRunning: { _ in true }, launchHidden: { _, _ in log.append("launch") })
        SetupPresenter(starter: starter, refresh: { log.append("refresh") }) { log.append("show") }.present()
        XCTAssertEqual(log.calls, ["show"])
    }
}
