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

import XCTest

@testable import MacPermissions

/// The Automation ask's two small decisions: when a copy it launched is ready
/// to be asked about, and whether to quit it afterwards.
final class AutomationAskTests: XCTestCase {
    private func shouldQuit(active: Bool = false, hidden: Bool, regular: Bool, inSnapshot: Bool = false) -> Bool {
        LivePermissionAsker.shouldQuit(
            isActive: active, isHidden: hidden, isRegularApp: regular, wasInSnapshot: inSnapshot)
    }

    func testQuitsOnlyAnUntouchedCopyItLaunched() {
        // A regular app it launched, still hidden in the background.
        XCTAssertTrue(shouldQuit(hidden: true, regular: true))
        // A background app (System Events reads accessory and not hidden) has
        // no window to bring forward, so not hidden doesn't mean picked up.
        XCTAssertTrue(shouldQuit(hidden: false, regular: false))
        // Running before the ask: the person's own copy.
        XCTAssertFalse(shouldQuit(hidden: true, regular: true, inSnapshot: true))
        XCTAssertFalse(shouldQuit(hidden: false, regular: false, inSnapshot: true))
        // A regular app brought forward during the wait or while the dialog was up.
        XCTAssertFalse(shouldQuit(hidden: false, regular: true))
        XCTAssertFalse(shouldQuit(active: true, hidden: true, regular: true))
        XCTAssertFalse(shouldQuit(active: true, hidden: false, regular: true))
        // A background app the person is using (its menu or window is in front).
        XCTAssertFalse(shouldQuit(active: true, hidden: false, regular: false))
    }

    func testReadyToAsk() {
        XCTAssertTrue(LivePermissionAsker.isReadyToAsk(
            isFinishedLaunching: true, isRegularApp: true, runningFor: .zero))
        XCTAssertFalse(LivePermissionAsker.isReadyToAsk(
            isFinishedLaunching: false, isRegularApp: true, runningFor: .seconds(3)))
        // Background apps never report finished launching: half a second running will do.
        XCTAssertFalse(LivePermissionAsker.isReadyToAsk(
            isFinishedLaunching: false, isRegularApp: false, runningFor: .milliseconds(200)))
        XCTAssertTrue(LivePermissionAsker.isReadyToAsk(
            isFinishedLaunching: false, isRegularApp: false, runningFor: .milliseconds(500)))
    }
}
