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

import Darwin
import Foundation
import os

/// Reads plain statuses in a short-lived child: an executable whose `main`
/// calls `PermissionProbe.runIfRequested()`, started with
/// `PermissionProbe.argument` and the permissions' wire names.
///
/// A child that fails to start, exits other than 0, prints something that
/// isn't the probe's JSON, or hasn't finished within the time limit gives
/// nil; one that ran too long is killed.
struct ChildProcessReader: Sendable {
    static let defaultTimeLimit: Duration = .seconds(2)

    /// Starts the child with `arguments` and returns what it printed, or nil
    /// if it couldn't start or didn't exit 0. When the time runs out it is
    /// cancelled and its late answer, if any, is dropped.
    typealias Launch = @Sendable (_ arguments: [String]) async -> Data?

    private let launch: Launch
    private let timeLimit: Duration

    /// Runs `executableURL` with this process's environment plus
    /// `MACPERMISSIONS_PROBE=1`, reading its standard output and discarding
    /// its standard error.
    init(executableURL: URL, timeLimit: Duration = ChildProcessReader.defaultTimeLimit) {
        self.init(timeLimit: timeLimit) { arguments in
            await ProbeChild(executableURL: executableURL, arguments: arguments).output()
        }
    }

    /// Tests pass `launch` in place of starting a process.
    init(timeLimit: Duration = ChildProcessReader.defaultTimeLimit, launch: @escaping Launch) {
        self.launch = launch
        self.timeLimit = timeLimit
    }

    /// Each permission's status as the child read it, or nil if the child
    /// gave no usable answer. A permission the child left out is missing.
    func read(_ permissions: [MacPermission]) async -> [MacPermission: PermissionStatus]? {
        let arguments = [PermissionProbe.argument] + permissions.map(\.rawValue)
        guard let output = await launchWithinLimit(arguments) else { return nil }
        return Self.parse(output)
    }

    /// The probe's JSON object, wire name to wire name. Names this package
    /// doesn't know are skipped; anything but such an object is nil.
    static func parse(_ output: Data) -> [MacPermission: PermissionStatus]? {
        guard let object = try? JSONDecoder().decode([String: String].self, from: output) else { return nil }
        var statuses: [MacPermission: PermissionStatus] = [:]
        for (key, value) in object {
            guard let permission = MacPermission(rawValue: key), let status = PermissionStatus(rawValue: value)
            else { continue }
            statuses[permission] = status
        }
        return statuses
    }

    /// The launch and the time limit racing: whichever finishes first resumes
    /// the caller and cancels the other.
    private struct Race {
        var caller: CheckedContinuation<Data?, Never>?
        var launching: Task<Void, Never>?
        var timer: Task<Void, Never>?
    }

    /// Unstructured tasks, not a task group: a group waits for every child, so
    /// a launch that ignores cancellation would hold it past the limit. Both
    /// run off the caller's actor.
    private func launchWithinLimit(_ arguments: [String]) async -> Data? {
        let launch = launch
        let timeLimit = timeLimit
        return await withCheckedContinuation { caller in
            let race = OSAllocatedUnfairLock(initialState: Race(caller: caller))
            @Sendable func finish(_ output: Data?, timedOut: Bool) {
                let (caller, loser) = race.withLock { state in
                    defer { state.caller = nil }
                    return (state.caller, timedOut ? state.launching : state.timer)
                }
                guard let caller else { return }
                loser?.cancel()
                caller.resume(returning: output)
            }
            let launching = Task { finish(await launch(arguments), timedOut: false) }
            let timer = Task {
                do { try await Task.sleep(for: timeLimit) } catch { return }
                finish(nil, timedOut: true)
            }
            let alreadyFinished = race.withLock { state in
                state.launching = launching
                state.timer = timer
                return state.caller == nil
            }
            // One side finished before the tasks were stored, so `finish` had
            // nothing to cancel. Cancel both; the finished one is done anyway.
            if alreadyFinished {
                launching.cancel()
                timer.cancel()
            }
        }
    }
}

/// One run of a probe child. The blocking wait runs on a dispatch queue, not
/// on Swift's small shared pool. Cancelling kills the child outright: a probe
/// holds nothing to clean up.
private final class ProbeChild: @unchecked Sendable {
    private let process = Process()
    private let standardOutput = Pipe()
    /// Guards `stopped` and the start, so a stop that comes first means no start.
    private let lock = NSLock()
    private var stopped = false

    init(executableURL: URL, arguments: [String]) {
        process.executableURL = executableURL
        process.arguments = arguments
        var environment = ProcessInfo.processInfo.environment
        environment[PermissionProbe.environmentVariable] = "1"
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = standardOutput
        process.standardError = FileHandle.nullDevice
    }

    func output() async -> Data? {
        await withTaskCancellationHandler {
            await withCheckedContinuation { (continuation: CheckedContinuation<Data?, Never>) in
                guard start() else {
                    continuation.resume(returning: nil)
                    return
                }
                DispatchQueue.global(qos: .userInitiated).async {
                    continuation.resume(returning: self.waitForOutput())
                }
            }
        } onCancel: {
            stop()
        }
    }

    private func start() -> Bool {
        lock.withLock {
            guard !stopped else { return false }
            do {
                try process.run()
                return true
            } catch {
                return false
            }
        }
    }

    /// Reads until the child closes its output (when it exits, or is killed),
    /// then waits for it to exit.
    private func waitForOutput() -> Data? {
        let data: Data?
        do {
            data = try standardOutput.fileHandleForReading.readToEnd() ?? Data()
        } catch {
            data = nil
        }
        process.waitUntilExit()
        guard process.terminationReason == .exit, process.terminationStatus == 0 else { return nil }
        return data
    }

    private func stop() {
        lock.withLock {
            stopped = true
            if process.isRunning { kill(process.processIdentifier, SIGKILL) }
        }
    }
}
