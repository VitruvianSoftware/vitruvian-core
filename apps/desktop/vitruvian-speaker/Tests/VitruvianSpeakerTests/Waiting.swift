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
import Testing
import VitruvianSpeakerTestSupport

/// The running test's name for its wait budget (`WaitBudget`).
/// From a detached task, which does not inherit `Test.current`, this is
/// "outside a test", a budget shared by every such wait (none today).
private var currentTest: String { Test.current.map { "\($0.id)" } ?? "outside a test" }

/// What is left of the running test's one hang guard, shared by all its
/// waits (`WaitBudget`). For a wait this file does not cover, such as a
/// production call's own timeout.
func waitLeft() -> Duration { WaitBudget.shared.remaining(for: currentTest) }

/// `waitLeft()` in seconds, for a timeout given as a `TimeInterval`.
func waitLeftSeconds() -> TimeInterval {
    let left = waitLeft().components
    return TimeInterval(left.seconds) + TimeInterval(left.attoseconds) / 1e18
}

/// Waits until `condition` holds, however long a busy machine takes: a
/// check that it happens at all, not of how fast. It ends the moment the
/// condition holds. Only something that never happens uses up the test's
/// budget (`WaitBudget`, 240 s for all its waits together); the test then
/// fails at the waiting line instead of hanging. `within` is for this
/// helper's own test.
func until(
    _ condition: () -> Bool, within: Duration? = nil,
    sourceLocation: SourceLocation = #_sourceLocation
) async {
    let bound = within ?? waitLeft()
    let held = await Waiting.poll(bound: bound, at: "\(sourceLocation.fileID):\(sourceLocation.line)", condition)
    if !held { Issue.record("waited \(bound) and it never happened", sourceLocation: sourceLocation) }
}

/// `until` for a test that checks every 20 ms on the main actor: a slow CI
/// Mac finishes later than a laptop, and a fixed sleep read the result
/// before it existed (a 5 s limit gave up mid-restore on the 3-core CI Mac,
/// and with the suite run 60 times at once even 30 s did, #5749).
@MainActor
func eventually(_ done: () -> Bool, sourceLocation: SourceLocation = #_sourceLocation) async throws {
    let bound = waitLeft()
    let held = await Waiting.poll(
        bound: bound, every: .milliseconds(20), at: "\(sourceLocation.fileID):\(sourceLocation.line)", done)
    try Task.checkCancellation()
    if !held { Issue.record("waited \(bound) and it never happened", sourceLocation: sourceLocation) }
}

@Suite struct WaitingTests {
    /// A wait that never ends fails at its own line, not somewhere else
    /// and not by the target timing out.
    @Test func aWaitThatNeverEndsFailsAtItsLine() async {
        let line = #line + 2
        await withKnownIssue {
            await until({ false }, within: .milliseconds(50))
        } matching: { issue in
            issue.sourceLocation?.line == line && issue.sourceLocation?.fileID.hasSuffix("Waiting.swift") == true
        }
    }

    @Test func aWaitEndsWhenItsEventHappens() async {
        var checks = 0
        await until { checks += 1; return checks == 3 }
        #expect(checks == 3)
    }

    /// Every wait in one test draws on one budget, so waits that never end
    /// stop together within it; another test has a budget of its own.
    @Test func waitsInATestShareOneBudget() {
        let clock = FakeClock()
        let budget = WaitBudget(total: .seconds(240), now: { clock.now })
        #expect(budget.remaining(for: "a") == .seconds(240))
        clock.advance(.seconds(200))
        #expect(budget.remaining(for: "a") == .seconds(40), "a second wait gets only what is left")
        #expect(budget.remaining(for: "b") == .seconds(240), "another test starts its own")
        clock.advance(.seconds(100))
        #expect(budget.remaining(for: "a") == .zero, "after one gave up, the next fails at once")
        budget.start("a")
        #expect(budget.remaining(for: "a") == .seconds(240), "a runner that marks a test's start resets it")
    }

    /// However much a test has left, no wait goes past the process's own
    /// deadline: the test target's timeout is for the whole process.
    @Test func noWaitOutlastsTheProcessDeadline() {
        let clock = FakeClock()
        let budget = WaitBudget(total: .seconds(240), processDeadline: clock.now + .seconds(290), now: { clock.now })
        clock.advance(.seconds(200))
        #expect(budget.remaining(for: "late") == .seconds(90), "a test that starts late gets only what the process has left")
        clock.advance(.seconds(100))
        #expect(budget.remaining(for: "later") == .zero)
    }

    /// This process started before any test ran, and not long ago.
    @Test func theProcessStartIsBeforeNow() {
        let started = WaitBudget.processStarted()
        #expect(ContinuousClock.now - started > .milliseconds(1), "the real start, not the fallback (now)")
        #expect(ContinuousClock.now - started < .seconds(3600))
    }
}

private final class FakeClock: @unchecked Sendable {
    private let lock = NSLock()
    private var at = ContinuousClock.now
    var now: ContinuousClock.Instant { lock.withLock { at } }
    func advance(_ by: Duration) { lock.withLock { at += by } }
}
