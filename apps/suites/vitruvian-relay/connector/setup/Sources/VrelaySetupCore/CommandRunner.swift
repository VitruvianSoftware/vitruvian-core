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
    /// what it wrote), and SIGKILL if it is still there a grace period later.
    /// Cancelling the calling task stops the command the same way.
    /// Throws if the program can't be started.
    func run(_ executable: URL, arguments: [String], timeLimit: TimeInterval) async throws -> CommandOutput
}

/// Runs the program for real.
///
/// The program starts in its own process group and the signals go to the
/// whole group, so a program that started children of its own can't outlive a
/// stop. Reading its output ends when the program itself ends, even if a
/// child still holds the pipe open.
public struct ProcessRunner: CommandRunning {
    /// Seconds between SIGTERM and SIGKILL.
    public let killGrace: TimeInterval
    private let sendSignal: @Sendable (_ processGroup: pid_t, _ signal: Int32) -> Void

    public init(killGrace: TimeInterval = 5) {
        self.init(killGrace: killGrace, sendSignal: { kill(-$0, $1) })
    }

    /// Tests pass `sendSignal` to see which signals are sent, and when.
    init(killGrace: TimeInterval, sendSignal: @escaping @Sendable (_ processGroup: pid_t, _ signal: Int32) -> Void) {
        self.killGrace = killGrace
        self.sendSignal = sendSignal
    }

    public func run(_ executable: URL, arguments: [String], timeLimit: TimeInterval) async throws -> CommandOutput {
        let job = Job(
            executable: executable, arguments: arguments, timeLimit: timeLimit, killGrace: killGrace,
            sendSignal: sendSignal)
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                // The reads and the waits block, so keep them off Swift's cooperative threads.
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
    /// process id holds `lock`, so a signal never goes to a process that has
    /// been waited for (whose id could already belong to another).
    private final class Job: @unchecked Sendable {
        private let executable: URL
        private let arguments: [String]
        private let timeLimit: TimeInterval
        private let killGrace: TimeInterval
        private let sendSignal: @Sendable (pid_t, Int32) -> Void
        private let lock = NSLock()
        private var pid: pid_t = 0
        private var stopRequested = false
        private var reaped = false
        private var waitStatus: Int32 = 0

        init(
            executable: URL, arguments: [String], timeLimit: TimeInterval, killGrace: TimeInterval,
            sendSignal: @escaping @Sendable (pid_t, Int32) -> Void
        ) {
            self.executable = executable
            self.arguments = arguments
            self.timeLimit = timeLimit
            self.killGrace = killGrace
            self.sendSignal = sendSignal
        }

        func runToEnd() throws -> CommandOutput {
            let readFD = try start()
            defer { close(readFD) }
            // A stop that came before the program existed takes effect now.
            if lock.withLock({ stopRequested }) { stop() }
            let clock = DispatchWorkItem { [self] in stop() }
            DispatchQueue.global().asyncAfter(deadline: .now() + timeLimit, execute: clock)
            let data = readUntilItEnds(readFD)
            clock.cancel()
            return CommandOutput(status: exitCode(), standardOutput: data)
        }

        /// Starts the program, its standard output on the returned descriptor.
        private func start() throws -> Int32 {
            var fds: [Int32] = [0, 0]
            guard pipe(&fds) == 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
            let (readFD, writeFD) = (fds[0], fds[1])
            var actions: posix_spawn_file_actions_t?
            var attributes: posix_spawnattr_t?
            posix_spawn_file_actions_init(&actions)
            posix_spawnattr_init(&attributes)
            defer {
                posix_spawn_file_actions_destroy(&actions)
                posix_spawnattr_destroy(&attributes)
                close(writeFD)
            }
            posix_spawn_file_actions_addopen(&actions, 0, "/dev/null", O_RDONLY, 0)
            posix_spawn_file_actions_adddup2(&actions, writeFD, 1)
            posix_spawn_file_actions_addopen(&actions, 2, "/dev/null", O_WRONLY, 0)
            // Its own process group (so `kill(-pid)` reaches its children),
            // and no descriptor of ours but the three above.
            // Its signals as a fresh program has them: ours may be blocked or ignored, and
            // SIGTERM has to work on it.
            var noSignals = sigset_t()
            var allSignals = sigset_t()
            sigemptyset(&noSignals)
            sigfillset(&allSignals)
            posix_spawnattr_setsigmask(&attributes, &noSignals)
            posix_spawnattr_setsigdefault(&attributes, &allSignals)
            posix_spawnattr_setflags(
                &attributes,
                Int16(POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETSIGDEF))
            posix_spawnattr_setpgroup(&attributes, 0)

            let argv: [UnsafeMutablePointer<CChar>?] = ([executable.path] + arguments).map { strdup($0) } + [nil]
            let envp: [UnsafeMutablePointer<CChar>?] =
                ProcessInfo.processInfo.environment.map { strdup("\($0.key)=\($0.value)") } + [nil]
            defer {
                argv.forEach { free($0) }
                envp.forEach { free($0) }
            }
            let result = lock.withLock { () -> Int32 in
                var child: pid_t = 0
                let result = posix_spawn(&child, executable.path, &actions, &attributes, argv, envp)
                if result == 0 { pid = child }
                return result
            }
            guard result == 0 else {
                close(readFD)
                throw POSIXError(POSIXErrorCode(rawValue: result) ?? .EIO)
            }
            return readFD
        }

        /// Reads until the program has ended and what it wrote is drained.
        /// Not until the pipe closes: a child of the program can hold it open.
        private func readUntilItEnds(_ fd: Int32) -> Data {
            var data = Data()
            var buffer = [UInt8](repeating: 0, count: 4096)
            var eof = false
            func readSome(waiting milliseconds: Int32) {
                var poller = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
                guard poll(&poller, 1, milliseconds) > 0 else { return }
                let count = read(fd, &buffer, buffer.count)
                if count > 0 {
                    data.append(buffer, count: count)
                } else if count == 0 || errno != EINTR {
                    eof = true
                }
            }
            while true {
                // A closed pipe polls as readable at once, so wait on the clock instead.
                if eof { Thread.sleep(forTimeInterval: 0.02) } else { readSome(waiting: 50) }
                if hasEnded() {
                    while !eof {
                        let before = data.count
                        readSome(waiting: 0)
                        if data.count == before { break }
                    }
                    return data
                }
            }
        }

        /// Whether the program has ended, noting how.
        private func hasEnded() -> Bool {
            lock.withLock {
                if reaped { return true }
                var status: Int32 = 0
                guard waitpid(pid, &status, WNOHANG) == pid else { return false }
                reaped = true
                waitStatus = status
                return true
            }
        }

        private func exitCode() -> Int32 {
            let status = lock.withLock { waitStatus }
            let signal = status & 0x7f
            return signal == 0 ? (status >> 8) & 0xff : 128 + signal
        }

        /// SIGTERM to the program's group now, SIGKILL after the grace period
        /// if it still hasn't ended.
        func stop() {
            let sent = lock.withLock { () -> Bool in
                stopRequested = true
                guard pid != 0, !reaped else { return false }
                sendSignal(pid, SIGTERM)
                return true
            }
            guard sent else { return }
            DispatchQueue.global().asyncAfter(deadline: .now() + killGrace) { [self] in
                lock.withLock {
                    if !reaped { sendSignal(pid, SIGKILL) }
                }
            }
        }
    }
}
