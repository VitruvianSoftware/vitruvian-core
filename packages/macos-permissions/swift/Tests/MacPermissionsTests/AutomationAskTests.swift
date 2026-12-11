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

/// The Automation ask quits only a copy of the target app it launched itself
/// and the person never picked up.
final class AutomationAskTests: XCTestCase {
    func testQuitsOnlyAnUntouchedCopyItLaunched() {
        XCTAssertTrue(LivePermissionAsker.shouldQuit(isActive: false, isHidden: true, wasInSnapshot: false))
        // Running before the ask: the person's own copy.
        XCTAssertFalse(LivePermissionAsker.shouldQuit(isActive: false, isHidden: true, wasInSnapshot: true))
        // Brought forward during the wait or while the dialog was up.
        XCTAssertFalse(LivePermissionAsker.shouldQuit(isActive: true, isHidden: true, wasInSnapshot: false))
        XCTAssertFalse(LivePermissionAsker.shouldQuit(isActive: false, isHidden: false, wasInSnapshot: false))
        XCTAssertFalse(LivePermissionAsker.shouldQuit(isActive: true, isHidden: false, wasInSnapshot: false))
    }
}
