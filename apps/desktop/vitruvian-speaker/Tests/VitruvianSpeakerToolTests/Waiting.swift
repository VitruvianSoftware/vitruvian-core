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
import VitruvianSpeakerTestSupport
import XCTest

/// Marks each test's start, so its wait budget (`WaitBudget`) is its own.
/// Installed at the first `waitBound` read, so until then (the first test
/// to wait) the budget starts at the first wait; `WaitBudget`'s process
/// deadline holds either way.
private final class TestStarts: NSObject, XCTestObservation, @unchecked Sendable {
    static let shared = TestStarts()
    private let lock = NSLock()
    private var name = "before the first test"
    private static let installed: Void = XCTestObservationCenter.shared.addTestObserver(TestStarts.shared)

    static func install() { _ = installed }
    var current: String { lock.withLock { name } }

    func testCaseWillStart(_ testCase: XCTestCase) {
        lock.withLock { name = testCase.name }
        WaitBudget.shared.start(testCase.name)
    }
}

/// What is left of the running test's one hang guard, shared by every wait
/// in it (`WaitBudget`, 240 s for them all), as an XCTest timeout. A hang
/// guard, never a limit the passing path races: each wait ends the moment
/// its event happens. Together a test's waits give up within 240 s, under
/// the target's 300 s timeout (size "medium" in BUILD), so a wait that
/// never ends fails at its own line instead of Bazel killing the run.
var waitBound: TimeInterval {
    TestStarts.install()
    let left = WaitBudget.shared.remaining(for: TestStarts.shared.current).components
    return TimeInterval(left.seconds) + TimeInterval(left.attoseconds) / 1e18
}

/// Waits until `condition` holds, checking every 10 ms, on the test's
/// budget (`waitBound`). Fails the test at the caller's line if it never
/// does. `within` and `fail` are for this helper's own test.
func until(
    isolation: isolated (any Actor)? = #isolation,
    _ condition: () -> Bool, within: TimeInterval? = nil,
    fail: (String, StaticString, UInt) -> Void = { XCTFail($0, file: $1, line: $2) },
    file: StaticString = #filePath, line: UInt = #line
) async {
    let bound = within ?? waitBound
    let held = await Waiting.poll(bound: .seconds(bound), at: "\(file):\(line)", condition)
    if !held { fail("waited \(bound) s and it never happened", file, line) }
}

final class WaitingTests: XCTestCase {
    /// Installed before this class's tests start, so the observer sees them.
    override class func setUp() {
        super.setUp()
        TestStarts.install()
    }

    /// A wait that never ends fails, once, at its own line. (Recorded here,
    /// not through XCTExpectFailure, which only covers failures on the
    /// thread that set it: the wait resumes on another.)
    func testAWaitThatNeverEndsFailsAtItsLine() async {
        var failures: [(message: String, file: String, line: UInt)] = []
        let line = #line + 1
        await until({ false }, within: 0.05, fail: { failures.append(($0, "\($1)", $2)) })
        XCTAssertEqual(failures.count, 1)
        XCTAssertEqual(failures.first?.line, UInt(line))
        XCTAssertEqual(failures.first?.file, #filePath)
        XCTAssertEqual(failures.first?.message.hasPrefix("waited 0.05 s"), true)
    }

    /// The running test's budget is its own and never more than the whole.
    func testTheBudgetIsTheRunningTests() {
        XCTAssertLessThanOrEqual(waitBound, 240)
        XCTAssertGreaterThan(waitBound, 0)
        XCTAssertEqual(TestStarts.shared.current, name, "the observer saw this test start")
    }
}
