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
/// nil; one that ran too long is killed. Two of those in a row trip
/// `breaker`, which ends child reads for the rest of the process's life: a
/// missing `runIfRequested()` then costs two stray launches, not one every
/// refresh, while one slow start doesn't turn child reads off.
/// Inside a probe child it never launches, so a child can't start another.
struct ChildProcessReader: Sendable {
    /// Long enough for the first launch of a large app just installed or
    /// updated, while macOS scans it. The rows keep their last status meanwhile.
    static let defaultTimeLimit: Duration = .seconds(5)

    /// Starts the child with `arguments` and returns what it printed, or nil
    /// if it couldn't start or didn't exit 0. Cancelled when the time runs
    /// out or the caller is cancelled; its late answer, if any, is dropped.
    typealias Launch = @Sendable (_ arguments: [String]) async -> Data?

    private let launch: Launch
    private let timeLimit: Duration
    private let breaker: ChildReadBreaker
    private let insideProbe: Bool

    /// Runs `executableURL` with this process's environment plus
    /// `MACPERMISSIONS_PROBE=1`, reading its standard output and discarding
    /// its standard error. `insideProbe` is whether this process is itself a
    /// probe child.
    init(
        executableURL: URL, timeLimit: Duration = ChildProcessReader.defaultTimeLimit,
        breaker: ChildReadBreaker = .shared, insideProbe: Bool = PermissionProbe.isProbeChild()
    ) {
        self.init(timeLimit: timeLimit, breaker: breaker, insideProbe: insideProbe) { arguments in
            await ProbeChild(executableURL: executableURL, arguments: arguments).output()
        }
    }

    /// Tests pass `launch` in place of starting a process. The breaker is
    /// their own, so one test's failure doesn't turn child reads off for the rest.
    init(
        timeLimit: Duration = ChildProcessReader.defaultTimeLimit, breaker: ChildReadBreaker = ChildReadBreaker(),
        insideProbe: Bool = false, launch: @escaping Launch
    ) {
        self.launch = launch
        self.timeLimit = timeLimit
        self.breaker = breaker
        self.insideProbe = insideProbe
    }

    /// Each permission's status as the child read it, or nil if there was no
    /// usable answer. A permission the child left out is missing.
    func read(_ permissions: [MacPermission]) async -> [MacPermission: PermissionStatus]? {
        guard !insideProbe, let started = breaker.readStarted() else { return nil }
        let arguments = [PermissionProbe.argument] + permissions.map(\.rawValue)
        switch await launchWithinLimit(arguments) {
        case .cancelled:
            // The caller gave up; that says nothing about the child.
            breaker.readEnded(started, .cancelled)
            return nil
        case .timedOut:
            breaker.readEnded(started, .failed("the child took longer than \(timeLimit)"))
            return nil
        case .output(let output):
            guard let output else {
                breaker.readEnded(
                    started, .failed("the child couldn't start, didn't exit cleanly, or printed more than 64 KiB"))
                return nil
            }
            guard let statuses = Self.parse(output) else {
                breaker.readEnded(started, .failed("the child exited without printing the probe's answer"))
                return nil
            }
            breaker.readEnded(started, .answered)
            return statuses
        }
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

    /// How one launch ended.
    private enum Outcome: Sendable {
        /// The launch returned, with what the child printed or nil.
        case output(Data?)
        case timedOut
        /// The caller was cancelled first.
        case cancelled
    }

    /// The launch, the time limit and the caller's cancellation racing: the
    /// first to finish sets the outcome, resumes the caller and cancels both
    /// tasks (the finished one is done anyway).
    private struct Race {
        var outcome: Outcome?
        var caller: CheckedContinuation<Outcome, Never>?
        var launching: Task<Void, Never>?
        var timer: Task<Void, Never>?
    }

    private static func finish(_ race: OSAllocatedUnfairLock<Race>, with outcome: Outcome) {
        let (caller, launching, timer) = race.withLock { state in
            guard state.outcome == nil else {
                return (CheckedContinuation<Outcome, Never>?.none, Task<Void, Never>?.none, Task<Void, Never>?.none)
            }
            state.outcome = outcome
            defer { state.caller = nil }
            return (state.caller, state.launching, state.timer)
        }
        launching?.cancel()
        timer?.cancel()
        caller?.resume(returning: outcome)
    }

    /// Unstructured tasks, not a task group: a group waits for every child, so
    /// a launch that ignores cancellation would hold it past the limit. Both
    /// run off the caller's actor.
    private func launchWithinLimit(_ arguments: [String]) async -> Outcome {
        let launch = launch
        let timeLimit = timeLimit
        let race = OSAllocatedUnfairLock(initialState: Race())
        return await withTaskCancellationHandler {
            await withCheckedContinuation { caller in
                // Cancelled before getting here: answer at once, start nothing.
                let earlier = race.withLock { state in
                    if state.outcome == nil { state.caller = caller }
                    return state.outcome
                }
                if let earlier {
                    caller.resume(returning: earlier)
                    return
                }
                let launching = Task { Self.finish(race, with: .output(await launch(arguments))) }
                let timer = Task {
                    do { try await Task.sleep(for: timeLimit) } catch { return }
                    Self.finish(race, with: .timedOut)
                }
                let alreadyFinished = race.withLock { state in
                    state.launching = launching
                    state.timer = timer
                    return state.outcome != nil
                }
                // One side finished before the tasks were stored, so `finish`
                // had nothing to cancel. Cancel both now.
                if alreadyFinished {
                    launching.cancel()
                    timer.cancel()
                }
            }
        } onCancel: {
            Self.finish(race, with: .cancelled)
        }
    }
}

/// Turns child reads off for the rest of the process's life once
/// `failuresToTrip` child reads in a row fail the way a missing
/// `PermissionProbe.runIfRequested()` makes them fail (the child boots as the
/// whole app and never answers), and logs that once. A good read starts the
/// count again, so one slow start, such as the first launch after an install
/// or update while macOS scans the app, doesn't turn them off.
///
/// A failure counts only if its read started at least `window` (the time
/// limit) after the start of the read behind the last counted failure. So
/// reads that overlap a counted one, such as an Allow click re-reading its row
/// while a refresh's read runs, or a second center polling at another time,
/// never count twice; and failures that keep coming for more than one time
/// limit still turn child reads off, whoever started them.
final class ChildReadBreaker: Sendable {
    /// The one every live reader in the process shares.
    static let shared = ChildReadBreaker()

    /// Failed child reads in a row that turn child reads off.
    static let failuresToTrip = 2

    private static let logger = Logger(
        subsystem: Bundle.main.bundleIdentifier ?? "MacPermissions", category: "MacPermissions")

    /// How one child read ended.
    enum ReadEnd: Sendable {
        /// The child printed the probe's answer.
        case answered
        /// It failed: why, for the log.
        case failed(String)
        /// The caller gave up first; it counts neither way.
        case cancelled
    }

    /// One child read, from `readStarted` to its `readEnded`.
    struct Read: Sendable {
        let started: ContinuousClock.Instant
    }

    private struct State {
        var failuresInARow = 0
        var tripped = false
        /// When the read behind the last counted failure started.
        var lastCountedStart: ContinuousClock.Instant?
    }

    private let state = OSAllocatedUnfairLock(initialState: State())
    private let window: Duration
    private let now: @Sendable () -> ContinuousClock.Instant
    private let log: @Sendable (String) -> Void

    /// Tests pass `now` to move time without waiting, and `log` to see the message.
    init(
        window: Duration = ChildProcessReader.defaultTimeLimit,
        now: @escaping @Sendable () -> ContinuousClock.Instant = { ContinuousClock.now },
        log: @escaping @Sendable (String) -> Void = { ChildReadBreaker.logger.error("\($0, privacy: .public)") }
    ) {
        self.window = window
        self.now = now
        self.log = log
    }

    var isTripped: Bool { state.withLock { $0.tripped } }

    /// A child read is about to start. Nil once child reads are off: start
    /// nothing. Hand what it returns to `readEnded`.
    func readStarted() -> Read? {
        let started = now()
        return state.withLock { $0.tripped ? nil : Read(started: started) }
    }

    /// A child read ended. A good one starts everything again; a cancelled
    /// one counts neither way. A failure counts if its read started at least
    /// `window` after the last counted one's; the one that makes
    /// `failuresToTrip` in a row turns child reads off and logs why.
    func readEnded(_ read: Read, _ end: ReadEnd) {
        let window = window
        let message = state.withLock { state -> String? in
            switch end {
            case .cancelled:
                return nil
            case .answered:
                state.failuresInARow = 0
                state.lastCountedStart = nil
                return nil
            case .failed(let reason):
                guard !state.tripped else { return nil }
                if let last = state.lastCountedStart, read.started < last + window { return nil }
                state.lastCountedStart = read.started
                state.failuresInARow += 1
                guard state.failuresInARow >= Self.failuresToTrip else { return nil }
                state.tripped = true
                return Self.message(lastReason: reason)
            }
        }
        if let message { log(message) }
    }

    private static func message(lastReason reason: String) -> String {
        "MacPermissions: \(failuresToTrip) status reads in a row in a child process failed (the last: \(reason)), "
            + "so statuses are read in this process from now on and may not update until the app restarts. "
            + "Likely cause: PermissionProbe.runIfRequested() isn't called first in main."
    }
}

/// One run of a probe child. Nothing waits on a blocked call: the output is
/// read without blocking as it arrives, and once the child exits whatever is
/// left is read and the pipe closed, even if a process the child started
/// still holds it open. Cancelling kills the child outright: a probe holds
/// nothing to clean up. So does printing more than `outputLimit`.
final class ProbeChild: @unchecked Sendable {
    /// The most of a child's output kept. A probe prints well under 1 KiB;
    /// a child past this is killed and gives nil.
    static let outputLimit = 64 * 1_024

    private let process = Process()
    private let standardOutput = Pipe()
    /// Guards `started`, `exited` and `stopped`, so the kill never races the
    /// start or the exit: it only hits a child known to be running.
    private let lock = NSLock()
    private var started = false
    private var exited = false
    private var stopped = false
    /// Runs every reading step one at a time; it alone touches the fields below.
    private let queue = DispatchQueue(label: "MacPermissions.ProbeChild")
    private var output = Data()
    private var overflowed = false
    private var source: (any DispatchSourceRead)?
    private var caller: CheckedContinuation<Data?, Never>?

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

    /// What the child printed if it exited 0, else nil.
    func output() async -> Data? {
        await withTaskCancellationHandler {
            await withCheckedContinuation { caller in
                queue.async { self.start(caller) }
            }
        } onCancel: {
            stop()
        }
    }

    private func start(_ caller: CheckedContinuation<Data?, Never>) {
        self.caller = caller
        process.terminationHandler = { [self] _ in
            lock.withLock { exited = true }
            queue.async { self.finish() }
        }
        let launched = lock.withLock { () -> Bool in
            guard !stopped else { return false }
            do {
                try process.run()
                started = true
                return true
            } catch {
                return false
            }
        }
        let handle = standardOutput.fileHandleForReading
        guard launched else {
            process.terminationHandler = nil
            try? handle.close()
            resume(nil)
            return
        }
        let descriptor = handle.fileDescriptor
        _ = fcntl(descriptor, F_SETFL, fcntl(descriptor, F_GETFL) | O_NONBLOCK)
        let source = DispatchSource.makeReadSource(fileDescriptor: descriptor, queue: queue)
        source.setEventHandler { [self] in readAvailable() }
        source.setCancelHandler { try? handle.close() }
        self.source = source
        source.resume()
    }

    /// Reads what is there without waiting. Stops reading at end of file, on
    /// an error, or past `outputLimit` (and then kills the child).
    private func readAvailable() {
        guard let source else { return }
        let descriptor = Int32(source.handle)
        var buffer = [UInt8](repeating: 0, count: 4_096)
        while true {
            let (count, error) = buffer.withUnsafeMutableBytes { bytes in
                let count = Darwin.read(descriptor, bytes.baseAddress, bytes.count)
                return (count, errno)
            }
            if count > 0 {
                guard output.count + count <= Self.outputLimit else {
                    overflowed = true
                    stopReading()
                    lock.withLock { killIfRunning() }
                    return
                }
                output.append(contentsOf: buffer[..<count])
            } else if count < 0, error == EINTR {
                continue
            } else {
                if count == 0 || error != EAGAIN { stopReading() }
                return
            }
        }
    }

    private func stopReading() {
        source?.cancel()
        source = nil
    }

    /// The child has exited: everything it wrote is in the pipe, so read
    /// that and close it, whoever else still holds it open.
    private func finish() {
        // The handler holds this object; let it go.
        process.terminationHandler = nil
        readAvailable()
        stopReading()
        let succeeded = !overflowed && process.terminationReason == .exit && process.terminationStatus == 0
        resume(succeeded ? output : nil)
    }

    private func resume(_ result: Data?) {
        caller?.resume(returning: result)
        caller = nil
    }

    private func stop() {
        lock.withLock {
            stopped = true
            killIfRunning()
        }
    }

    /// Kills the child only while it is known to be running. Call with `lock` held.
    private func killIfRunning() {
        let pid = process.processIdentifier
        if started, !exited, pid > 0 { kill(pid, SIGKILL) }
    }
}
