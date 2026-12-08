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

@testable import ColabGPU
import Foundation
import XCTest

final class ColabCLITests: XCTestCase {
    func testAcceleratorCLIFlagsAndHighMemorySupport() {
        XCTAssertEqual(ColabAccelerator.cpu.cliArguments(), [])
        XCTAssertEqual(ColabAccelerator.cpu.cliArguments(highMem: true), ["--high-mem"])
        XCTAssertEqual(ColabAccelerator.t4.cliArguments(), ["--gpu", "T4"])
        XCTAssertEqual(ColabAccelerator.t4.cliArguments(highMem: true), ["--gpu", "T4", "--high-mem"])
        XCTAssertEqual(ColabAccelerator.a100.cliArguments(highMem: true), ["--gpu", "A100", "--high-mem"])
        XCTAssertEqual(ColabAccelerator.l4.cliArguments(highMem: true), ["--gpu", "L4"])
        XCTAssertEqual(ColabAccelerator.g4.cliArguments(highMem: true), ["--gpu", "G4"])
        XCTAssertEqual(ColabAccelerator.h100.cliArguments(highMem: true), ["--gpu", "H100"])
        XCTAssertEqual(ColabAccelerator.v5e1.cliArguments(highMem: true), ["--tpu", "v5e1"])
        XCTAssertEqual(ColabAccelerator.v6e1.cliArguments(highMem: true), ["--tpu", "v6e1"])

        XCTAssertEqual(ColabAccelerator(cliString: "t4"), .t4)
        XCTAssertEqual(ColabAccelerator(cliString: "NONE"), .cpu)
        XCTAssertEqual(ColabAccelerator(cliString: "V6E1"), .v6e1)
        XCTAssertNil(ColabAccelerator(cliString: "b200"))
        XCTAssertEqual(ColabAccelerator.a100.displayLabel, "NVIDIA A100 GPU")
    }

    func testCLIDiscoveryPriorityOrder() throws {
        let runner = MockColabRunner { _, _ in
            ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }

        // 1. VITRUVIAN_COLAB_BIN wins over PATH and fallback paths
        let cliEnv = ColabCLI(
            runner: runner,
            environment: [
                "VITRUVIAN_COLAB_BIN": "/custom/bin/colab",
                "PATH": "/usr/bin:/bin",
            ],
            homeDirectoryPath: "/Users/tester",
            isExecutableFile: { path in
                path == "/custom/bin/colab" || path == "/opt/homebrew/bin/colab"
            }
        )
        XCTAssertEqual(try cliEnv.resolveExecutablePath(), "/custom/bin/colab")

        // 2. PATH wins over fallback ~/.local/bin and /opt/homebrew/bin
        let cliPath = ColabCLI(
            runner: runner,
            environment: ["PATH": "/custom/path/bin:/usr/bin"],
            homeDirectoryPath: "/Users/tester",
            isExecutableFile: { path in
                path == "/custom/path/bin/colab" || path == "/opt/homebrew/bin/colab"
            }
        )
        XCTAssertEqual(try cliPath.resolveExecutablePath(), "/custom/path/bin/colab")

        // 3. ~/.local/bin/colab wins over /opt/homebrew/bin/colab
        let cliLocalBin = ColabCLI(
            runner: runner,
            environment: ["PATH": "/usr/bin"],
            homeDirectoryPath: "/Users/tester",
            isExecutableFile: { path in
                path == "/Users/tester/.local/bin/colab" || path == "/opt/homebrew/bin/colab"
            }
        )
        XCTAssertEqual(try cliLocalBin.resolveExecutablePath(), "/Users/tester/.local/bin/colab")

        // 4. /opt/homebrew/bin/colab fallback
        let cliHomebrew = ColabCLI(
            runner: runner,
            environment: ["PATH": "/usr/bin"],
            homeDirectoryPath: "/Users/tester",
            isExecutableFile: { path in
                path == "/opt/homebrew/bin/colab"
            }
        )
        XCTAssertEqual(try cliHomebrew.resolveExecutablePath(), "/opt/homebrew/bin/colab")
    }

    func testMissingCLIMessageMentionsDevtoolInstall() {
        let runner = MockColabRunner { _, _ in
            ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }
        let cli = ColabCLI(
            runner: runner,
            environment: ["PATH": "/usr/bin"],
            homeDirectoryPath: "/Users/tester",
            isExecutableFile: { _ in false }
        )

        XCTAssertThrowsError(try cli.resolveExecutablePath()) { error in
            guard case ColabError.cliNotInstalled(let searched) = error else {
                return XCTFail("Expected cliNotInstalled, got \(error)")
            }
            XCTAssertFalse(searched.isEmpty)
            let message = error.localizedDescription
            XCTAssertTrue(
                message.contains("bazel run //tools/devtool -- install colab"),
                "Expected devtool install guidance in: \(message)"
            )
        }
    }

    func testVersionAndUsageParsingAndAvailabilityStatus() async throws {
        let runner = MockColabRunner { invocation, _ in
            switch invocation.arguments.first {
            case "version":
                return ColabCommandResult(exitCode: 0, stdout: "Version: 0.8.1\n", stderr: "")
            case "usage":
                return ColabCommandResult(
                    exitCode: 0,
                    stdout: """
                    Current balance: 99.50 compute units
                    Usage rate: 1.96/hr
                    Active assignments: 2
                    """,
                    stderr: ""
                )
            default:
                return ColabCommandResult(exitCode: 1, stdout: "", stderr: "unexpected")
            }
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )

        let status = try await cli.status()
        XCTAssertEqual(status.executablePath, "/opt/homebrew/bin/colab")
        XCTAssertEqual(status.version, "0.8.1")
        XCTAssertTrue(status.isAuthenticated)
        XCTAssertEqual(
            status.usage,
            ColabUsageInfo(currentBalance: 99.50, usageRateHourly: 1.96, activeAssignments: 2)
        )
        XCTAssertEqual(runner.invocations.map(\.arguments), [["version"], ["usage"]])
    }

    func testStatusReportsUnauthenticatedWhenUsageFailsAuth() async throws {
        let runner = MockColabRunner { invocation, _ in
            switch invocation.arguments.first {
            case "version":
                return ColabCommandResult(exitCode: 0, stdout: "Version: 0.8.1\n", stderr: "")
            case "usage":
                return ColabCommandResult(
                    exitCode: 1,
                    stdout: "",
                    stderr: "Warning: failed to fetch compute-unit info: OAuth credentials missing (HTTP 401)"
                )
            default:
                return ColabCommandResult(exitCode: 1, stdout: "", stderr: "")
            }
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )

        let status = try await cli.status()
        XCTAssertEqual(status.version, "0.8.1")
        XCTAssertFalse(status.isAuthenticated)
        XCTAssertNil(status.usage)
    }

    func testInvalidUsageOutputThrowsInvalidOutput() async {
        let runner = MockColabRunner { _, _ in
            ColabCommandResult(exitCode: 0, stdout: "Current balance: unknown\n", stderr: "")
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )

        do {
            _ = try await cli.usage()
            XCTFail("Expected invalidOutput")
        } catch let error as ColabError {
            guard case .invalidOutput(let command, _) = error else {
                return XCTFail("Expected invalidOutput, got \(error)")
            }
            XCTAssertEqual(command, "colab usage")
        } catch {
            XCTFail("Unexpected error: \(error)")
        }
    }

    func testSessionsAndSessionStatusParsing() async throws {
        let runner = MockColabRunner { invocation, _ in
            switch invocation.arguments.first {
            case "sessions":
                return ColabCommandResult(
                    exitCode: 0,
                    stdout: """
                    [scribe] m-s-abc123 | Hardware: T4 | Shape: Standard | Variant: GPU
                    [?] m-s-orphan | Hardware: CPU | Shape: High-RAM | Variant: DEFAULT
                    """,
                    stderr: ""
                )
            case "status":
                return ColabCommandResult(
                    exitCode: 0,
                    stdout: """
                    [scribe] m-s-abc123 | Hardware: T4 | Shape: Standard | Variant: GPU | Status: IDLE
                      Last Execution: script.py at 2026-12-08 13:00:00
                    """,
                    stderr: ""
                )
            default:
                return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
            }
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )

        let sessions = try await cli.sessions()
        XCTAssertEqual(sessions.count, 2)
        XCTAssertEqual(sessions[0].name, "scribe")
        XCTAssertEqual(sessions[0].endpoint, "m-s-abc123")
        XCTAssertEqual(sessions[0].hardware, "T4")
        XCTAssertEqual(sessions[0].machineShape, "Standard")
        XCTAssertEqual(sessions[0].variant, "GPU")
        XCTAssertNil(sessions[0].status)
        XCTAssertEqual(sessions[1].name, "?")

        let statuses = try await cli.sessionStatus(session: "scribe")
        XCTAssertEqual(statuses.count, 1)
        XCTAssertEqual(statuses[0].status, "IDLE")
    }

    func testExecAndRunArgumentConstruction() async throws {
        let runner = MockColabRunner { _, _ in
            ColabCommandResult(exitCode: 0, stdout: "ok\n", stderr: "")
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            configPath: "/tmp/sessions.json",
            authProvider: .adc,
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )

        _ = try await cli.exec(
            session: "s1",
            code: "print('hi')",
            environment: ["B": "2", "A": "1"],
            idleTimeoutSeconds: 0
        )
        _ = try await cli.run(
            script: "/tmp/job.py",
            scriptArguments: ["--flag", "val"],
            session: "r1",
            accelerator: .l4,
            keep: true,
            environment: ["FOO": "bar"],
            idleTimeoutSeconds: 120
        )

        XCTAssertEqual(
            runner.invocations[0].arguments,
            [
                "--config", "/tmp/sessions.json",
                "--auth", "adc",
                "exec", "-s", "s1", "--timeout", "0", "--env", "A=1", "--env", "B=2",
            ]
        )
        XCTAssertEqual(runner.invocations[0].stdinText, "print('hi')")
        XCTAssertEqual(
            runner.invocations[1].arguments,
            [
                "--config", "/tmp/sessions.json",
                "--auth", "adc",
                "run", "-s", "r1", "--gpu", "L4", "--keep", "--timeout", "120", "--env", "FOO=bar",
                "/tmp/job.py", "--flag", "val",
            ]
        )
    }

    func testProcessColabRunnerDrainsLargeStdoutWithoutDeadlock() async throws {
        let runner = ProcessColabRunner()
        let result = try await runner.run(
            executable: "/usr/bin/python3",
            arguments: ["-c", "print('A' * 150000)"],
            timeout: 10
        )
        XCTAssertEqual(result.exitCode, 0)
        XCTAssertEqual(result.stdout.trimmingCharacters(in: .whitespacesAndNewlines).count, 150_000)
    }

    func testProcessColabRunnerCancellationTerminatesProcess() async {
        let runner = ProcessColabRunner()
        let task = Task {
            try await runner.run(
                executable: "/bin/sleep",
                arguments: ["30"],
                timeout: 30
            )
        }

        try? await Task.sleep(nanoseconds: 100_000_000)
        task.cancel()

        do {
            _ = try await task.value
            XCTFail("Expected cancellation error")
        } catch let error as ColabError {
            XCTAssertEqual(error, .cancelled)
        } catch is CancellationError {
            // Acceptable if cancelled before process launch.
        } catch {
            XCTFail("Unexpected error: \(error)")
        }
    }
}
