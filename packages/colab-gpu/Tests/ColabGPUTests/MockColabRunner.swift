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

import ColabGPU
import Foundation

struct RecordedInvocation: Equatable, Sendable {
    let executable: String
    let arguments: [String]
    let stdinText: String?
}

final class MockLongRunningProcess: ColabLongRunningProcess, @unchecked Sendable {
    private let lock = NSLock()
    private var running: Bool
    private var terminated = false
    private let pidValue: Int32?
    private let stderrText: String
    private var exitWaiters: [CheckedContinuation<Int32, Never>] = []

    init(pid: Int32? = 4242, isInitiallyRunning: Bool = true, stderrText: String = "") {
        self.pidValue = pid
        self.running = isInitiallyRunning
        self.stderrText = stderrText
    }

    var isRunning: Bool {
        lock.lock()
        let val = running
        lock.unlock()
        return val
    }

    var didTerminate: Bool {
        lock.lock()
        let val = terminated
        lock.unlock()
        return val
    }

    var processIdentifier: Int32? {
        pidValue
    }

    var recentStderr: String {
        stderrText
    }

    func terminate() {
        lock.lock()
        terminated = true
        running = false
        let waiters = exitWaiters
        exitWaiters.removeAll()
        lock.unlock()
        for waiter in waiters {
            waiter.resume(returning: 0)
        }
    }

    func waitForExit() async -> Int32 {
        await withCheckedContinuation { continuation in
            lock.lock()
            if !running {
                lock.unlock()
                continuation.resume(returning: 0)
                return
            }
            exitWaiters.append(continuation)
            lock.unlock()
        }
    }
}

final class MockColabRunner: ColabCommandRunning, @unchecked Sendable {
    typealias RunHandler = @Sendable (RecordedInvocation, (@Sendable (String) -> Void)?) async throws -> ColabCommandResult
    typealias SpawnHandler = @Sendable (String, [String]) throws -> any ColabLongRunningProcess

    private let lock = NSLock()
    private var recordedRuns: [RecordedInvocation] = []
    private var recordedSpawns: [RecordedInvocation] = []
    private let runHandler: RunHandler
    private let spawnHandler: SpawnHandler?

    init(
        runHandler: @escaping RunHandler,
        spawnHandler: SpawnHandler? = nil
    ) {
        self.runHandler = runHandler
        self.spawnHandler = spawnHandler
    }

    var invocations: [RecordedInvocation] {
        lock.lock()
        let copy = recordedRuns
        lock.unlock()
        return copy
    }

    var spawnedProcesses: [RecordedInvocation] {
        lock.lock()
        let copy = recordedSpawns
        lock.unlock()
        return copy
    }

    private func recordRun(_ invocation: RecordedInvocation) {
        lock.lock()
        recordedRuns.append(invocation)
        lock.unlock()
    }

    func run(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?,
        stdinData: Data?,
        timeout: TimeInterval?,
        onOutputLine: (@Sendable (String) -> Void)?
    ) async throws -> ColabCommandResult {
        let invocation = RecordedInvocation(
            executable: executable,
            arguments: arguments,
            stdinText: stdinData.map { String(decoding: $0, as: UTF8.self) }
        )
        recordRun(invocation)
        return try await runHandler(invocation, onOutputLine)
    }

    func spawnLongRunning(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?
    ) throws -> any ColabLongRunningProcess {
        let invocation = RecordedInvocation(
            executable: executable,
            arguments: arguments,
            stdinText: nil
        )
        lock.lock()
        recordedSpawns.append(invocation)
        lock.unlock()

        if let spawnHandler {
            return try spawnHandler(executable, arguments)
        }
        return MockLongRunningProcess()
    }
}
