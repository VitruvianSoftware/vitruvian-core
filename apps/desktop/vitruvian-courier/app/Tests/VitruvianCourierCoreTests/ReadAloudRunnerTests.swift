// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Exercises `FoundationVitruvianSpeakerCommandRunner` against real system binaries without invoking speech output.
final class ReadAloudRunnerTests: XCTestCase {
    private let runner = FoundationVitruvianSpeakerCommandRunner()

    func testPrintfExitZeroAndStdout() async throws {
        let result = try await runner.run(
            executableURL: URL(fileURLWithPath: "/usr/bin/printf"),
            arguments: ["%s", "hi"],
            timeout: 10
        )
        XCTAssertEqual(result.exitCode, 0)
        XCTAssertFalse(result.timedOut)
        XCTAssertEqual(String(data: result.stdout, encoding: .utf8), "hi")
    }

    func testArgumentsArePassedWithoutAShell() async throws {
        let literal = "-x ; $(echo pwned) `id` 'q\"\nend"
        let result = try await runner.run(
            executableURL: URL(fileURLWithPath: "/usr/bin/printf"),
            arguments: ["%s", literal],
            timeout: 10
        )
        XCTAssertEqual(result.exitCode, 0)
        XCTAssertFalse(result.timedOut)
        XCTAssertEqual(String(data: result.stdout, encoding: .utf8), literal)
    }

    func testLargeOutputDoesNotDeadlock() async throws {
        let started = Date()
        let result = try await runner.run(
            executableURL: URL(fileURLWithPath: "/usr/bin/head"),
            arguments: ["-c", "2000000", "/dev/zero"],
            timeout: 20
        )
        let elapsed = Date().timeIntervalSince(started)
        XCTAssertEqual(result.exitCode, 0)
        XCTAssertEqual(result.stdout.count, 2_000_000)
        XCTAssertFalse(result.timedOut)
        XCTAssertLessThan(elapsed, 20)
    }

    /// The runner as the app makes it, but with a short SIGTERM-to-SIGKILL grace, so the kill path costs a fraction of
    /// a second instead of the app's 2 s (and as much again waiting on a left-behind child's pipes).
    private let quickKillRunner = FoundationVitruvianSpeakerCommandRunner(killGrace: 0.2)

    func testTimeoutKillsSleepingProcess() async throws {
        let started = Date()
        let result = try await quickKillRunner.run(
            executableURL: URL(fileURLWithPath: "/bin/sleep"),
            arguments: ["30"],
            timeout: 0.05 // the runner's shortest timeout
        )
        let elapsed = Date().timeIntervalSince(started)
        XCTAssertTrue(result.timedOut)
        XCTAssertEqual(result.exitCode, SIGTERM, "stopped by the timeout's SIGTERM")
        XCTAssertLessThan(elapsed, 10)
    }

    func testTimeoutKillsProcessIgnoringSIGTERM() async throws {
        let started = Date()
        let result = try await quickKillRunner.run(
            executableURL: URL(fileURLWithPath: "/bin/sh"),
            arguments: ["-c", "trap '' TERM; sleep 30"],
            timeout: 0.5 // long enough for the shell to set its trap before the SIGTERM comes
        )
        let elapsed = Date().timeIntervalSince(started)
        XCTAssertTrue(result.timedOut)
        XCTAssertEqual(result.exitCode, SIGKILL, "SIGTERM was ignored, so it took the SIGKILL after the grace")
        XCTAssertLessThan(elapsed, 10)
    }

    func testMissingExecutableThrows() async {
        do {
            _ = try await runner.run(
                executableURL: URL(fileURLWithPath: "/nonexistent/VitruvianSpeaker"),
                arguments: [],
                timeout: 1
            )
            XCTFail("Expected missing executable to throw")
        } catch {
            // Expected launch failure for missing binary.
        }
    }
}
