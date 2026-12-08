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

/// Captured output and exit code from a completed CLI command invocation.
public struct ColabCommandResult: Equatable, Sendable {
    public let exitCode: Int32
    public let stdout: String
    public let stderr: String

    public init(exitCode: Int32, stdout: String, stderr: String) {
        self.exitCode = exitCode
        self.stdout = stdout
        self.stderr = stderr
    }
}

/// Handle to a spawned long-running subprocess (such as `ssh -N` for a Colab tunnel).
public protocol ColabLongRunningProcess: Sendable {
    var isRunning: Bool { get }
    var processIdentifier: Int32? { get }
    var recentStderr: String { get }

    func terminate()
    func waitForExit() async -> Int32
}

/// Abstraction over subprocess execution so `ColabCLI`, `ColabEphemeralJob`,
/// and `ColabSSHTunnel` can be tested deterministically without invoking real `colab`.
public protocol ColabCommandRunning: Sendable {
    func run(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?,
        stdinData: Data?,
        timeout: TimeInterval?,
        onOutputLine: (@Sendable (String) -> Void)?
    ) async throws -> ColabCommandResult

    func spawnLongRunning(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?
    ) throws -> any ColabLongRunningProcess
}

public extension ColabCommandRunning {
    func run(
        executable: String,
        arguments: [String],
        environment: [String: String] = [:],
        workingDirectory: URL? = nil,
        stdinData: Data? = nil,
        timeout: TimeInterval? = nil,
        onOutputLine: (@Sendable (String) -> Void)? = nil
    ) async throws -> ColabCommandResult {
        try await run(
            executable: executable,
            arguments: arguments,
            environment: environment,
            workingDirectory: workingDirectory,
            stdinData: stdinData,
            timeout: timeout,
            onOutputLine: onOutputLine
        )
    }

    func spawnLongRunning(
        executable: String,
        arguments: [String],
        environment: [String: String] = [:],
        workingDirectory: URL? = nil
    ) throws -> any ColabLongRunningProcess {
        try spawnLongRunning(
            executable: executable,
            arguments: arguments,
            environment: environment,
            workingDirectory: workingDirectory
        )
    }
}

/// Production `ColabCommandRunning` implementation backed by `Foundation.Process`.
/// Drains stdout/stderr pipes asynchronously via `readabilityHandler` to prevent
/// 64 KB pipe buffer deadlocks and supports clean Task cancellation and timeouts.
public final class ProcessColabRunner: ColabCommandRunning, @unchecked Sendable {
    public init() {}

    public func run(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?,
        stdinData: Data?,
        timeout: TimeInterval?,
        onOutputLine: (@Sendable (String) -> Void)?
    ) async throws -> ColabCommandResult {
        try Task.checkCancellation()

        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        if let workingDirectory {
            process.currentDirectoryURL = workingDirectory
        }
        if !environment.isEmpty {
            var merged = ProcessInfo.processInfo.environment
            for (key, value) in environment {
                merged[key] = value
            }
            process.environment = merged
        }

        let stdoutPipe = Pipe()
        let stderrPipe = Pipe()
        process.standardOutput = stdoutPipe
        process.standardError = stderrPipe

        let stdinPipe: Pipe?
        if stdinData != nil {
            let pipe = Pipe()
            process.standardInput = pipe
            stdinPipe = pipe
        } else {
            process.standardInput = FileHandle.nullDevice
            stdinPipe = nil
        }

        let state = ProcessExecutionState(onOutputLine: onOutputLine)
        let stdoutHandle = stdoutPipe.fileHandleForReading
        let stderrHandle = stderrPipe.fileHandleForReading

        stdoutHandle.readabilityHandler = { handle in
            let chunk = handle.availableData
            if chunk.isEmpty {
                handle.readabilityHandler = nil
                state.markStdoutEOF()
            } else {
                state.appendStdout(chunk)
            }
        }

        stderrHandle.readabilityHandler = { handle in
            let chunk = handle.availableData
            if chunk.isEmpty {
                handle.readabilityHandler = nil
                state.markStderrEOF()
            } else {
                state.appendStderr(chunk)
            }
        }

        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                state.installContinuation(continuation, operation: ([executable] + arguments).joined(separator: " "))

                process.terminationHandler = { terminated in
                    state.markTerminated(status: terminated.terminationStatus)
                    // Fallback in case a grandchild process inherited stdout/stderr and keeps the pipe open.
                    DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + .milliseconds(150)) {
                        stdoutHandle.readabilityHandler = nil
                        stderrHandle.readabilityHandler = nil
                        state.forceFinishAfterTermination()
                    }
                }

                if let timeout, timeout > 0 {
                    let timer = DispatchSource.makeTimerSource(queue: DispatchQueue.global(qos: .utility))
                    timer.schedule(deadline: .now() + timeout)
                    timer.setEventHandler {
                        state.timeoutIfNeeded(timeout: timeout, terminate: {
                            Self.terminateGracefully(process)
                        })
                    }
                    state.installTimer(timer)
                    timer.resume()
                }

                do {
                    try process.run()
                } catch {
                    stdoutHandle.readabilityHandler = nil
                    stderrHandle.readabilityHandler = nil
                    state.failLaunch(error)
                    return
                }

                if let stdinData, let stdinPipe {
                    DispatchQueue.global(qos: .utility).async {
                        let writer = stdinPipe.fileHandleForWriting
                        if !stdinData.isEmpty {
                            try? writer.write(contentsOf: stdinData)
                        }
                        try? writer.close()
                    }
                }
            }
        } onCancel: {
            state.cancelIfNeeded {
                Self.terminateGracefully(process)
            }
        }
    }

    public func spawnLongRunning(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?
    ) throws -> any ColabLongRunningProcess {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        if let workingDirectory {
            process.currentDirectoryURL = workingDirectory
        }
        if !environment.isEmpty {
            var merged = ProcessInfo.processInfo.environment
            for (key, value) in environment {
                merged[key] = value
            }
            process.environment = merged
        }
        process.standardInput = FileHandle.nullDevice

        let stdoutPipe = Pipe()
        let stderrPipe = Pipe()
        process.standardOutput = stdoutPipe
        process.standardError = stderrPipe

        let handle = ProcessLongRunningHandle(
            process: process,
            stdoutHandle: stdoutPipe.fileHandleForReading,
            stderrHandle: stderrPipe.fileHandleForReading
        )
        try handle.start()
        return handle
    }

    fileprivate static func terminateGracefully(_ process: Process) {
        guard process.isRunning else { return }
        let pid = process.processIdentifier
        process.terminate()
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + .milliseconds(400)) {
            if process.isRunning && pid > 0 {
                kill(pid, SIGKILL)
            }
        }
    }
}

private final class ProcessExecutionState: @unchecked Sendable {
    private let lock = NSLock()
    private let onOutputLine: (@Sendable (String) -> Void)?
    private var continuation: CheckedContinuation<ColabCommandResult, Error>?
    private var operationDescription: String = ""
    private var timer: DispatchSourceTimer?

    private var stdoutData = Data()
    private var stderrData = Data()
    private var pendingLineBuffer = Data()
    private var stdoutEOF = false
    private var stderrEOF = false
    private var didTerminate = false
    private var exitStatus: Int32 = 0
    private var didFinish = false
    private var terminalError: Error?

    init(onOutputLine: (@Sendable (String) -> Void)?) {
        self.onOutputLine = onOutputLine
    }

    func installContinuation(_ continuation: CheckedContinuation<ColabCommandResult, Error>, operation: String) {
        lock.lock()
        self.continuation = continuation
        self.operationDescription = operation
        lock.unlock()
    }

    func installTimer(_ timer: DispatchSourceTimer) {
        lock.lock()
        self.timer = timer
        lock.unlock()
    }

    func appendStdout(_ data: Data) {
        var emittedLines: [String] = []
        lock.lock()
        stdoutData.append(data)
        if onOutputLine != nil {
            pendingLineBuffer.append(data)
            emittedLines = drainCompleteLinesLocked()
        }
        lock.unlock()

        if let onOutputLine {
            for line in emittedLines {
                onOutputLine(line)
            }
        }
    }

    func appendStderr(_ data: Data) {
        var emittedLines: [String] = []
        lock.lock()
        stderrData.append(data)
        if onOutputLine != nil {
            pendingLineBuffer.append(data)
            emittedLines = drainCompleteLinesLocked()
        }
        lock.unlock()

        if let onOutputLine {
            for line in emittedLines {
                onOutputLine(line)
            }
        }
    }

    func markStdoutEOF() {
        lock.lock()
        stdoutEOF = true
        let completion = tryCompleteLocked()
        lock.unlock()
        completion?()
    }

    func markStderrEOF() {
        lock.lock()
        stderrEOF = true
        let completion = tryCompleteLocked()
        lock.unlock()
        completion?()
    }

    func markTerminated(status: Int32) {
        lock.lock()
        didTerminate = true
        exitStatus = status
        let completion = tryCompleteLocked()
        lock.unlock()
        completion?()
    }

    func forceFinishAfterTermination() {
        lock.lock()
        stdoutEOF = true
        stderrEOF = true
        let completion = tryCompleteLocked()
        lock.unlock()
        completion?()
    }

    func failLaunch(_ error: Error) {
        lock.lock()
        guard !didFinish else {
            lock.unlock()
            return
        }
        didFinish = true
        timer?.cancel()
        timer = nil
        let cont = continuation
        continuation = nil
        lock.unlock()
        cont?.resume(throwing: error)
    }

    func cancelIfNeeded(terminate: () -> Void) {
        lock.lock()
        guard !didFinish else {
            lock.unlock()
            return
        }
        didFinish = true
        terminalError = ColabError.cancelled
        timer?.cancel()
        timer = nil
        let cont = continuation
        continuation = nil
        lock.unlock()

        terminate()
        cont?.resume(throwing: ColabError.cancelled)
    }

    func timeoutIfNeeded(timeout: TimeInterval, terminate: () -> Void) {
        lock.lock()
        guard !didFinish else {
            lock.unlock()
            return
        }
        didFinish = true
        let err = ColabError.timedOut(operation: operationDescription, seconds: timeout)
        terminalError = err
        timer?.cancel()
        timer = nil
        let cont = continuation
        continuation = nil
        lock.unlock()

        terminate()
        cont?.resume(throwing: err)
    }

    private func drainCompleteLinesLocked() -> [String] {
        var lines: [String] = []
        while let newlineIndex = pendingLineBuffer.firstIndex(of: 0x0A) {
            let lineData = pendingLineBuffer[pendingLineBuffer.startIndex..<newlineIndex]
            pendingLineBuffer.removeSubrange(pendingLineBuffer.startIndex...newlineIndex)
            let line = String(decoding: lineData, as: UTF8.self).trimmingCharacters(in: CharacterSet(charactersIn: "\r"))
            lines.append(line)
        }
        return lines
    }

    private func tryCompleteLocked() -> (() -> Void)? {
        guard !didFinish, didTerminate, stdoutEOF, stderrEOF else {
            return nil
        }
        didFinish = true
        timer?.cancel()
        timer = nil

        var trailingLine: String?
        if onOutputLine != nil, !pendingLineBuffer.isEmpty {
            trailingLine = String(decoding: pendingLineBuffer, as: UTF8.self)
                .trimmingCharacters(in: CharacterSet(charactersIn: "\r"))
            pendingLineBuffer.removeAll()
        }

        let cont = continuation
        continuation = nil
        let status = exitStatus
        let out = String(decoding: stdoutData, as: UTF8.self)
        let err = String(decoding: stderrData, as: UTF8.self)
        let callback = onOutputLine
        let overrideError = terminalError

        return {
            if let trailingLine, !trailingLine.isEmpty, let callback {
                callback(trailingLine)
            }
            if let overrideError {
                cont?.resume(throwing: overrideError)
            } else {
                cont?.resume(returning: ColabCommandResult(exitCode: status, stdout: out, stderr: err))
            }
        }
    }
}

private final class ProcessLongRunningHandle: ColabLongRunningProcess, @unchecked Sendable {
    private let process: Process
    private let stdoutHandle: FileHandle
    private let stderrHandle: FileHandle
    private let lock = NSLock()
    private var stderrBuffer = Data()
    private var exitWaiters: [CheckedContinuation<Int32, Never>] = []
    private var terminatedStatus: Int32?

    init(process: Process, stdoutHandle: FileHandle, stderrHandle: FileHandle) {
        self.process = process
        self.stdoutHandle = stdoutHandle
        self.stderrHandle = stderrHandle
    }

    func start() throws {
        // Drain stdout continuously so verbose subcommands never block on a full pipe.
        stdoutHandle.readabilityHandler = { handle in
            let chunk = handle.availableData
            if chunk.isEmpty {
                handle.readabilityHandler = nil
            }
        }

        stderrHandle.readabilityHandler = { [weak self] handle in
            let chunk = handle.availableData
            if chunk.isEmpty {
                handle.readabilityHandler = nil
            } else {
                self?.appendStderr(chunk)
            }
        }

        process.terminationHandler = { [weak self] proc in
            self?.stdoutHandle.readabilityHandler = nil
            self?.stderrHandle.readabilityHandler = nil
            self?.finish(status: proc.terminationStatus)
        }

        try process.run()
    }

    var isRunning: Bool {
        process.isRunning
    }

    var processIdentifier: Int32? {
        let pid = process.processIdentifier
        return pid > 0 ? pid : nil
    }

    var recentStderr: String {
        lock.lock()
        let str = String(decoding: stderrBuffer, as: UTF8.self)
        lock.unlock()
        return str
    }

    func terminate() {
        ProcessColabRunner.terminateGracefully(process)
    }

    func waitForExit() async -> Int32 {
        await withCheckedContinuation { continuation in
            lock.lock()
            if let status = terminatedStatus {
                lock.unlock()
                continuation.resume(returning: status)
                return
            }
            exitWaiters.append(continuation)
            lock.unlock()
        }
    }

    private func appendStderr(_ chunk: Data) {
        lock.lock()
        stderrBuffer.append(chunk)
        // Cap retained stderr buffer at 64 KB to keep memory bounded on long sessions.
        let maxBytes = 65_536
        if stderrBuffer.count > maxBytes {
            stderrBuffer.removeFirst(stderrBuffer.count - maxBytes)
        }
        lock.unlock()
    }

    private func finish(status: Int32) {
        lock.lock()
        terminatedStatus = status
        let waiters = exitWaiters
        exitWaiters.removeAll()
        lock.unlock()

        for waiter in waiters {
            waiter.resume(returning: status)
        }
    }
}
