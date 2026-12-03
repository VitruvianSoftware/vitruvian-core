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

/// One hang guard per test, shared by every wait in it, and one for the
/// whole test process.
///
/// A test's first wait starts its budget (or the runner marks its start,
/// `start`); every later wait in the same test gets only what is left. On
/// top of that, no wait goes on past `processLimit` after this process
/// started: a test target has a 300 s timeout for the whole process, and a
/// wait that gives up first fails at its own line instead of Bazel killing
/// the run with no line at all. A wait after one that gave up gets nothing
/// left and fails at once.
///
/// It is a hang guard: each wait ends the moment its event happens. The
/// budget does count the time successful waits take, so a test whose waits
/// together took over 240 s would fail; the slowest seen, with 60 copies of
/// a suite running at once, was under 60 s (#5749, #5760).
///
/// Keyed by the test's name, so a wait must know which test it is in: one
/// made from a detached task, which does not inherit Swift Testing's
/// `Test.current`, falls back to a budget shared by all such waits.
public final class WaitBudget: @unchecked Sendable {
    public static let total: Duration = .seconds(240)
    /// Under the 300 s timeout of each test target, with time to report.
    public static let processLimit: Duration = .seconds(290)
    public static let shared = WaitBudget(processDeadline: processStarted() + processLimit)

    private let lock = NSLock()
    private let limit: Duration
    private let processDeadline: ContinuousClock.Instant?
    private let now: @Sendable () -> ContinuousClock.Instant
    private var deadlines: [String: ContinuousClock.Instant] = [:]

    public init(
        total: Duration = WaitBudget.total, processDeadline: ContinuousClock.Instant? = nil,
        now: @escaping @Sendable () -> ContinuousClock.Instant = { .now }
    ) {
        limit = total
        self.processDeadline = processDeadline
        self.now = now
    }

    /// Starts `test`'s budget afresh. For a runner that says when a test
    /// starts (XCTest); without it the budget starts at the first wait.
    public func start(_ test: String) {
        let at = now()
        lock.withLock { deadlines[test] = at + limit }
    }

    /// What is left of `test`'s budget, starting it if this is its first
    /// wait, and never past the process's own deadline.
    public func remaining(for test: String) -> Duration {
        let at = now()
        var deadline = lock.withLock {
            if let known = deadlines[test] { return known }
            deadlines[test] = at + limit
            return at + limit
        }
        if let processDeadline { deadline = min(deadline, processDeadline) }
        return max(.zero, deadline - at)
    }

    /// When this process started, on the continuous clock. If the system
    /// will not say, now: the process deadline then counts from the first
    /// wait, which still sits under the target timeout for any wait made in
    /// its first 10 s.
    public static func processStarted() -> ContinuousClock.Instant {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        guard sysctl(&mib, u_int(mib.count), &info, &size, nil, 0) == 0 else { return .now }
        let started = info.kp_proc.p_un.__p_starttime
        let age = Date().timeIntervalSince1970 - (TimeInterval(started.tv_sec) + TimeInterval(started.tv_usec) / 1e6)
        return .now - .seconds(max(0, age))
    }
}

public enum Waiting {
    /// Checks `condition` every `every` until it holds or `bound` has passed,
    /// and says whether it held. Every minute it goes on it prints
    /// `still waiting at <where>`, so a slow run's log names the line.
    /// The condition is always checked at least once, even with no time left.
    public static func poll(
        isolation: isolated (any Actor)? = #isolation,
        bound: Duration, every: Duration = .milliseconds(10), at location: String,
        _ condition: () -> Bool
    ) async -> Bool {
        let start = ContinuousClock.now
        var said = start
        while !condition() {
            guard ContinuousClock.now - start < bound else { return false }
            try? await Task.sleep(for: every)
            if ContinuousClock.now - said >= .seconds(60) {
                said = .now
                print("still waiting at \(location)")
            }
        }
        return true
    }
}
