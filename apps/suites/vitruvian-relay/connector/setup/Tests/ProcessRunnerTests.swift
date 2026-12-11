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
@testable import VrelaySetupCore
import XCTest

/// The real runner, against programs every Mac has.
final class ProcessRunnerTests: XCTestCase {
    private let sh = URL(fileURLWithPath: "/bin/sh")

    func testReturnsStandardOutputAndExitCode() async throws {
        let output = try await ProcessRunner().run(sh, arguments: ["-c", "printf hello; exit 3"], timeLimit: 10)
        XCTAssertEqual(output.status, 3)
        XCTAssertEqual(String(decoding: output.standardOutput, as: UTF8.self), "hello")
    }

    func testAProgramThatCannotBeStartedThrows() async {
        do {
            _ = try await ProcessRunner().run(URL(fileURLWithPath: "/nonexistent/vrelay"), arguments: [], timeLimit: 10)
            XCTFail("expected an error")
        } catch {}
    }

    func testPastTheTimeLimitItIsSentSIGTERM() async throws {
        let started = Date()
        let output = try await ProcessRunner().run(sh, arguments: ["-c", "exec sleep 30"], timeLimit: 0.3)
        XCTAssertEqual(output.status, 143)
        XCTAssertLessThan(Date().timeIntervalSince(started), 10)
    }

    func testAProgramThatIgnoresSIGTERMIsKilledAfterTheGrace() async throws {
        let started = Date()
        // An ignored signal stays ignored across exec, so sleep ignores SIGTERM too.
        let output = try await ProcessRunner(killGrace: 0.3).run(
            sh, arguments: ["-c", "trap '' TERM; exec sleep 30"], timeLimit: 0.3)
        XCTAssertEqual(output.status, 137)
        XCTAssertLessThan(Date().timeIntervalSince(started), 10)
    }

    func testCancellingTheTaskStopsTheProgram() async throws {
        let started = Date()
        let sh = sh
        let task = Task { try await ProcessRunner().run(sh, arguments: ["-c", "exec sleep 30"], timeLimit: 60) }
        try await Task.sleep(for: .milliseconds(300))
        task.cancel()
        let output = try await task.value
        XCTAssertEqual(output.status, 143)
        XCTAssertLessThan(Date().timeIntervalSince(started), 10)
    }

    func testACommandThatEndsOnItsOwnIsNotSignalledLater() async throws {
        let signals = SignalLog()
        let runner = ProcessRunner(killGrace: 0.1, sendSignal: signals.send)
        let output = try await runner.run(sh, arguments: ["-c", "exit 0"], timeLimit: 0.2)
        XCTAssertEqual(output.status, 0)
        // Well past the limit and the grace: a clock left running would have fired by now.
        try await Task.sleep(for: .milliseconds(600))
        XCTAssertEqual(signals.sent, [])
    }

    func testPastTheLimitTheGroupGetsSIGTERMThenSIGKILLIfItStaysUp() async throws {
        let signals = SignalLog()
        let runner = ProcessRunner(killGrace: 0.3, sendSignal: signals.send)
        _ = try await runner.run(sh, arguments: ["-c", "trap '' TERM; exec sleep 30"], timeLimit: 0.3)
        XCTAssertEqual(signals.sent, [SIGTERM, SIGKILL])
        XCTAssertTrue(signals.groups.allSatisfy { $0 > 1 })
    }

    func testReadingEndsWhenTheProgramDoesEvenIfAChildHoldsThePipe() async throws {
        let started = Date()
        // The background sleep inherits the output pipe and outlives the shell.
        let output = try await ProcessRunner().run(sh, arguments: ["-c", "sleep 4 & echo hi"], timeLimit: 30)
        XCTAssertEqual(output.status, 0)
        XCTAssertEqual(String(decoding: output.standardOutput, as: UTF8.self), "hi\n")
        XCTAssertLessThan(Date().timeIntervalSince(started), 3)
    }

    func testAStopReachesTheProgramsChildren() async throws {
        let output = try await ProcessRunner().run(sh, arguments: ["-c", "sleep 30 & echo $!; wait"], timeLimit: 0.5)
        XCTAssertEqual(output.status, 143)
        let text = String(decoding: output.standardOutput, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        let child = try XCTUnwrap(pid_t(text), "no child pid in \(text)")
        var gone = false
        for _ in 0..<100 where !gone {
            gone = kill(child, 0) != 0 && errno == ESRCH
            if !gone { try await Task.sleep(for: .milliseconds(20)) }
        }
        XCTAssertTrue(gone, "the child outlived the stop")
        if !gone { kill(child, SIGKILL) }
    }

    func testTheProgramGetsNoStandardInputAndNoStrayDescriptors() async throws {
        // A descriptor of ours that is not close-on-exec: the program must still not see it.
        let stray = open("/dev/null", O_RDONLY)
        XCTAssertGreaterThan(stray, 2)
        defer { close(stray) }
        // The program opens fd 7 itself, so seeing "7" proves the probe can see an open descriptor,
        // and any other number is one it inherited (this covers both ends of our output pipe too).
        let script = """
            cat
            exec 7</dev/null
            i=3
            while [ $i -lt 256 ]; do
              if [ -e /dev/fd/$i ]; then echo $i; fi
              i=$((i + 1))
            done
            """
        let output = try await ProcessRunner().run(sh, arguments: ["-c", script], timeLimit: 10)
        XCTAssertEqual(String(decoding: output.standardOutput, as: UTF8.self), "7\n", "stray fd \(stray)")
    }

    // MARK: Odd answers from the system

    func testAWaitThatFailsWithECHILDCountsAsEndedWithAnUnknownStatus() async throws {
        let seen = PidLog()
        // The system says the program isn't ours to wait for, while it is in fact still running.
        let runner = ProcessRunner(
            killGrace: 0.1, sendSignal: { _, _ in },
            waitNoHang: { pid, _ in
                seen.record(pid)
                errno = ECHILD
                return -1
            })
        let started = Date()
        let output = try await runner.run(sh, arguments: ["-c", "exec sleep 30"], timeLimit: 30)
        defer {
            if let pid = seen.pid {
                kill(-pid, SIGKILL)
                var status: Int32 = 0
                waitpid(pid, &status, 0)
            }
        }
        XCTAssertEqual(output.status, CommandOutput.unknownStatus)
        XCTAssertLessThan(Date().timeIntervalSince(started), 5, "it kept waiting for a program it can no longer wait for")
    }

    func testAnInterruptedWaitIsTriedAgain() async throws {
        let calls = PidLog()
        let runner = ProcessRunner(
            killGrace: 0.1, sendSignal: { kill(-$0, $1) },
            waitNoHang: { pid, status in
                // Interrupted the first few times; then the real answer.
                if calls.record(pid) <= 3 {
                    errno = EINTR
                    return -1
                }
                return waitpid(pid, status, WNOHANG)
            })
        let output = try await runner.run(sh, arguments: ["-c", "exit 7"], timeLimit: 10)
        XCTAssertEqual(output.status, 7)
    }

    // MARK: A start that fails part way

    func testAStepOfTheSetupThatFailsFailsTheStartCleanlyForEveryStep() async throws {
        // Count the steps with one good run, then fail each in turn.
        let counter = StepCounter(failing: nil)
        _ = try await ProcessRunner(killGrace: 0.1, sendSignal: { kill(-$0, $1) }, setupResult: counter.pass)
            .run(sh, arguments: ["-c", "exit 0"], timeLimit: 10)
        let steps = counter.count
        XCTAssertGreaterThan(steps, 8)

        let before = openDescriptorCount()
        for failing in 1...steps {
            let counter = StepCounter(failing: failing)
            let runner = ProcessRunner(killGrace: 0.1, sendSignal: { kill(-$0, $1) }, setupResult: counter.pass)
            do {
                _ = try await runner.run(sh, arguments: ["-c", "exit 0"], timeLimit: 10)
                XCTFail("step \(failing) of \(steps) failing did not fail the start")
            } catch let error as POSIXError {
                XCTAssertEqual(error.code, .EINVAL, "step \(failing)")
            }
        }
        XCTAssertEqual(openDescriptorCount(), before, "a failed start left a descriptor open")
    }

    func testAProgramThatCannotBeStartedLeavesNoDescriptorOpen() async {
        let before = openDescriptorCount()
        for _ in 0..<20 {
            _ = try? await ProcessRunner().run(URL(fileURLWithPath: "/nonexistent/vrelay"), arguments: [], timeLimit: 10)
        }
        XCTAssertEqual(openDescriptorCount(), before)
    }

    private func openDescriptorCount() -> Int {
        (0..<1024).filter { fcntl(Int32($0), F_GETFD) != -1 }.count
    }
}

/// The program ids a runner asked about.
final class PidLog: @unchecked Sendable {
    private let lock = NSLock()
    private var all: [pid_t] = []

    /// Notes one call, and returns how many there have been.
    @discardableResult
    func record(_ pid: pid_t) -> Int {
        lock.withLock {
            all.append(pid)
            return all.count
        }
    }

    var pid: pid_t? { lock.withLock { all.first } }
}

/// Counts the runner's set-up steps and fails the one numbered `failing` (from 1) with EINVAL.
final class StepCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var seen = 0
    private let failing: Int?

    init(failing: Int?) {
        self.failing = failing
    }

    var count: Int { lock.withLock { seen } }

    @Sendable func pass(_ result: Int32) -> Int32 {
        lock.withLock {
            seen += 1
            return seen == failing ? EINVAL : result
        }
    }
}

/// Records the signals the runner sends, and passes them on so the program still stops.
final class SignalLog: @unchecked Sendable {
    private let lock = NSLock()
    private var log: [(group: pid_t, signal: Int32)] = []

    var sent: [Int32] { lock.withLock { log.map(\.signal) } }
    var groups: [pid_t] { lock.withLock { log.map(\.group) } }

    @Sendable func send(group: pid_t, signal: Int32) {
        lock.withLock { log.append((group, signal)) }
        kill(-group, signal)
    }
}
