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
import os

/// Reads statuses from a helper process's report.
///
/// `status(for:)` and `responsiblePath()` each fetch a report; `statuses(for:)`
/// answers several requirements and the path from one fetch, which is what
/// `PermissionCenter` uses once per refresh. A fetch that hasn't answered
/// within `timeLimit` is given up on, so a stuck helper can't freeze the rows.
public struct HelperStatusSource: PermissionStatusSource {
    public static let defaultTimeLimit: Duration = .seconds(2)

    private let fetch: @Sendable () async throws -> HelperPermissionReport
    private let timeLimit: Duration
    private let sleep: @Sendable (Duration) async throws -> Void
    private let beforeStoringTasks: (@Sendable () -> Void)?

    /// `fetch` asks the helper for its report and throws if it can't be
    /// reached. One that takes longer than `timeLimit` reads as not responding;
    /// it is cancelled, and its late answer, if any, is dropped.
    public init(
        timeLimit: Duration = HelperStatusSource.defaultTimeLimit,
        fetch: @escaping @Sendable () async throws -> HelperPermissionReport
    ) {
        self.init(timeLimit: timeLimit, sleep: { try await Task.sleep(for: $0) }, fetch: fetch)
    }

    /// Tests pass `sleep` to see the timer cancelled, and `beforeStoringTasks`
    /// to hold set-up between starting the fetch and the timer and storing
    /// them, which is where a near-zero time limit can already have run out.
    init(
        timeLimit: Duration,
        sleep: @escaping @Sendable (Duration) async throws -> Void,
        beforeStoringTasks: (@Sendable () -> Void)? = nil,
        fetch: @escaping @Sendable () async throws -> HelperPermissionReport
    ) {
        self.fetch = fetch
        self.timeLimit = timeLimit
        self.sleep = sleep
        self.beforeStoringTasks = beforeStoringTasks
    }

    public func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        await statuses(for: [requirement]).statuses[requirement.id] ?? RequirementStatus(overall: .unknown)
    }

    public func responsiblePath() async -> String? {
        guard case .report(let report) = await fetchWithinLimit() else { return nil }
        return report.responsiblePath
    }

    public func statuses(for requirements: [PermissionRequirement]) async -> StatusReport {
        let outcome = await fetchWithinLimit()
        var statuses: [String: RequirementStatus] = [:]
        for requirement in requirements {
            switch outcome {
            case .report(let report):
                statuses[requirement.id] = RequirementStatus(overall: report.status(for: requirement.permission))
            case .failed:
                statuses[requirement.id] = RequirementStatus(overall: .unknown, note: "The helper isn't running")
            case .timedOut:
                statuses[requirement.id] = RequirementStatus(overall: .unknown, note: "The helper isn't responding")
            }
        }
        guard case .report(let report) = outcome else { return StatusReport(statuses: statuses) }
        return StatusReport(statuses: statuses, responsiblePath: report.responsiblePath)
    }

    private enum Outcome: Equatable, Sendable {
        case report(HelperPermissionReport)
        case failed
        case timedOut
    }

    /// The fetch and the time limit racing: whichever finishes first resumes
    /// the caller and cancels the other.
    private struct Race {
        var caller: CheckedContinuation<Outcome, Never>?
        var fetching: Task<Void, Never>?
        var timer: Task<Void, Never>?
    }

    /// Unstructured tasks, not a task group: a group waits for every child, so
    /// a fetch that ignores cancellation would hold it past the limit.
    private func fetchWithinLimit() async -> Outcome {
        let fetch = fetch
        let timeLimit = timeLimit
        let sleep = sleep
        let beforeStoringTasks = beforeStoringTasks
        return await withCheckedContinuation { caller in
            let race = OSAllocatedUnfairLock(initialState: Race(caller: caller))
            @Sendable func finish(_ outcome: Outcome) {
                let (caller, loser) = race.withLock { state in
                    defer { state.caller = nil }
                    return (state.caller, outcome == .timedOut ? state.fetching : state.timer)
                }
                guard let caller else { return }
                loser?.cancel()
                caller.resume(returning: outcome)
            }
            let fetching = Task {
                do {
                    finish(.report(try await fetch()))
                } catch {
                    finish(.failed)
                }
            }
            let timer = Task {
                do { try await sleep(timeLimit) } catch { return }
                finish(.timedOut)
            }
            beforeStoringTasks?()
            let alreadyFinished = race.withLock { state in
                state.fetching = fetching
                state.timer = timer
                return state.caller == nil
            }
            // One side finished before the tasks were stored, so `finish`
            // had nothing to cancel: the fetch that answered fast, or a timer
            // with a near-zero limit. Cancel both; the finished one is done anyway.
            if alreadyFinished {
                fetching.cancel()
                timer.cancel()
            }
        }
    }
}
