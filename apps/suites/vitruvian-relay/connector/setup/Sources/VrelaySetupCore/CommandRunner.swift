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

/// What a finished command left behind.
public struct CommandOutput: Equatable, Sendable {
    /// The exit code. A command a signal ended reads as 128 plus the signal,
    /// as a shell reports it: 143 for SIGTERM, 130 for SIGINT.
    public let status: Int32
    public let standardOutput: Data

    public init(status: Int32, standardOutput: Data = Data()) {
        self.status = status
        self.standardOutput = standardOutput
    }
}

/// Runs a program and waits for it. A seam so tests never start a process.
public protocol CommandRunning: Sendable {
    /// Runs `executable` and returns once it ends. A command still running
    /// after `timeLimit` seconds is sent SIGTERM (so `vrelay` can take back
    /// what it wrote), and SIGKILL if it is still there `killGrace` seconds
    /// later. Cancelling the calling task stops the command the same way.
    /// Throws if the program can't be started.
    func run(_ executable: URL, arguments: [String], timeLimit: TimeInterval) async throws -> CommandOutput
}

/// Runs the program for real.
public struct ProcessRunner: CommandRunning {
    /// Seconds between SIGTERM and SIGKILL.
    public let killGrace: TimeInterval

    public init(killGrace: TimeInterval = 5) {
        self.killGrace = killGrace
    }

    public func run(_ executable: URL, arguments: [String], timeLimit: TimeInterval) async throws -> CommandOutput {
        let job = Job(executable: executable, arguments: arguments, timeLimit: timeLimit, killGrace: killGrace)
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                // The reads and the wait block, so keep them off Swift's cooperative threads.
                DispatchQueue.global(qos: .userInitiated).async {
                    do {
                        continuation.resume(returning: try job.runToEnd())
                    } catch {
                        continuation.resume(throwing: error)
                    }
                }
            }
        } onCancel: {
            job.stop()
        }
    }

    /// One command's process and the clock on it. Everything that touches the
    /// process holds `lock`, so `stop()` can come from any thread at any time.
    private final class Job: @unchecked Sendable {
        private let process = Process()
        private let output = Pipe()
        private let timeLimit: TimeInterval
        private let killGrace: TimeInterval
        private let lock = NSLock()
        private var started = false
        private var stopRequested = false
        private var finished = false

        init(executable: URL, arguments: [String], timeLimit: TimeInterval, killGrace: TimeInterval) {
            process.executableURL = executable
            process.arguments = arguments
            process.standardOutput = output
            process.standardError = FileHandle.nullDevice
            process.standardInput = FileHandle.nullDevice
            self.timeLimit = timeLimit
            self.killGrace = killGrace
        }

        func runToEnd() throws -> CommandOutput {
            try lock.withLock {
                try process.run()
                started = true
            }
            // A cancel that came before the process existed ends it now.
            if lock.withLock({ stopRequested }) { stop() }
            let clock = DispatchWorkItem { [self] in stop() }
            DispatchQueue.global().asyncAfter(deadline: .now() + timeLimit, execute: clock)
            // The pipe closes when the process (and anything it started) ends.
            let data = (try? output.fileHandleForReading.readToEnd()) ?? Data()
            process.waitUntilExit()
            clock.cancel()
            lock.withLock { finished = true }
            let status: Int32 =
                process.terminationReason == .uncaughtSignal
                ? 128 + process.terminationStatus : process.terminationStatus
            return CommandOutput(status: status, standardOutput: data)
        }

        /// SIGTERM now, SIGKILL after the grace period if it is still running.
        func stop() {
            let pid: Int32? = lock.withLock {
                stopRequested = true
                guard started, !finished, process.isRunning else { return nil }
                return process.processIdentifier
            }
            guard let pid else { return }
            kill(pid, SIGTERM)
            DispatchQueue.global().asyncAfter(deadline: .now() + killGrace) { [self] in
                let alive = lock.withLock { !finished && process.isRunning }
                if alive { kill(pid, SIGKILL) }
            }
        }
    }
}
