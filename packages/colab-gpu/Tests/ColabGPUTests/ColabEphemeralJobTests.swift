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

private final class LockedBox<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Value

    init(_ value: Value) {
        self.value = value
    }

    func withLock<R>(_ body: (inout Value) -> R) -> R {
        lock.lock()
        defer { lock.unlock() }
        return body(&value)
    }
}

final class ColabEphemeralJobTests: XCTestCase {
    func testEphemeralJobHappyPathExecutesAndStopsSession() async throws {
        let streamedLines = LockedBox<[String]>([])
        let phases = LockedBox<[ColabJobPhase]>([])

        let runner = MockColabRunner { invocation, onOutputLine in
            let sub = invocation.arguments.first ?? ""
            if sub == "exec" {
                onOutputLine?("progress 50%")
                onOutputLine?("progress 100%")
                return ColabCommandResult(exitCode: 0, stdout: "progress 50%\nprogress 100%\n", stderr: "")
            }
            return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let job = ColabEphemeralJob(cli: cli)

        let result = try await job.run(
            ColabEphemeralJobConfig(
                sessionNamePrefix: "scribe",
                accelerator: .t4,
                highMem: true,
                uploads: [ColabFileTransfer(localPath: "/tmp/in.wav", remotePath: "in.wav")],
                pipPackages: ["faster-whisper"],
                scriptPath: "/tmp/transcribe.py",
                environment: ["MODEL": "large-v3"],
                downloads: [ColabFileTransfer(localPath: "/tmp/out.json", remotePath: "out.json")]
            ),
            onPhase: { phase in
                phases.withLock { $0.append(phase) }
            },
            onOutputLine: { line in
                streamedLines.withLock { $0.append(line) }
            }
        )

        XCTAssertTrue(result.sessionName.hasPrefix("scribe-"))
        XCTAssertEqual(result.accelerator, .t4)
        XCTAssertEqual(result.downloadedFiles, ["/tmp/out.json"])
        XCTAssertEqual(streamedLines.withLock { $0 }, ["progress 50%", "progress 100%"])
        XCTAssertEqual(
            phases.withLock { $0 },
            [.provisioning, .uploading, .installing, .executing, .downloading, .stopping, .completed]
        )

        let commands = runner.invocations.map(\.arguments)
        XCTAssertEqual(commands.count, 6)
        XCTAssertEqual(commands[0], ["new", "-s", result.sessionName, "--gpu", "T4", "--high-mem"])
        XCTAssertEqual(commands[1], ["upload", "-s", result.sessionName, "/tmp/in.wav", "in.wav"])
        XCTAssertEqual(commands[2], ["install", "-s", result.sessionName, "faster-whisper"])
        XCTAssertEqual(commands[3], ["exec", "-s", result.sessionName, "-f", "/tmp/transcribe.py", "--timeout", "0", "--env", "MODEL=large-v3"])
        XCTAssertEqual(commands[4], ["download", "-s", result.sessionName, "out.json", "/tmp/out.json"])
        XCTAssertEqual(commands[5], ["stop", "-s", result.sessionName])
    }

    func testEphemeralJobExactInvocationSequenceIncludesStop() async throws {
        let runner = MockColabRunner { _, _ in
            ColabCommandResult(exitCode: 0, stdout: "done\n", stderr: "")
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let job = ColabEphemeralJob(cli: cli)

        let result = try await job.run(
            ColabEphemeralJobConfig(
                sessionNamePrefix: "batch",
                accelerator: .l4,
                uploads: [ColabFileTransfer(localPath: "/tmp/a.wav", remotePath: "a.wav")],
                scriptPath: "/tmp/run.py",
                downloads: [ColabFileTransfer(localPath: "/tmp/b.json", remotePath: "b.json")]
            )
        )

        let subcommands = runner.invocations.map { $0.arguments.first ?? "" }
        XCTAssertEqual(subcommands, ["new", "upload", "exec", "download", "stop"])
        XCTAssertEqual(runner.invocations.last?.arguments, ["stop", "-s", result.sessionName])
    }

    func testEphemeralJobAlwaysStopsOnExecFailure() async {
        let runner = MockColabRunner { invocation, _ in
            if invocation.arguments.first == "exec" {
                return ColabCommandResult(exitCode: 1, stdout: "", stderr: "RuntimeError: CUDA OOM")
            }
            return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let job = ColabEphemeralJob(cli: cli)

        do {
            _ = try await job.run(
                ColabEphemeralJobConfig(
                    sessionNamePrefix: "failtest",
                    accelerator: .t4,
                    uploads: [ColabFileTransfer(localPath: "/tmp/a.wav", remotePath: "a.wav")],
                    scriptPath: "/tmp/fail.py",
                    downloads: [ColabFileTransfer(localPath: "/tmp/b.json", remotePath: "b.json")]
                )
            )
            XCTFail("Expected exec failure")
        } catch let error as ColabError {
            guard case .commandFailed(_, let code, let stderr) = error else {
                return XCTFail("Expected commandFailed, got \(error)")
            }
            XCTAssertEqual(code, 1)
            XCTAssertTrue(stderr.contains("CUDA OOM"))
        } catch {
            XCTFail("Unexpected error: \(error)")
        }

        let subcommands = runner.invocations.map { $0.arguments.first ?? "" }
        XCTAssertEqual(subcommands, ["new", "upload", "exec", "stop"])
    }

    func testEphemeralJobAlwaysStopsOnTaskCancellation() async {
        let execStarted = expectation(description: "exec started")

        let runner = MockColabRunner { invocation, _ in
            if invocation.arguments.first == "exec" {
                execStarted.fulfill()
                while !Task.isCancelled {
                    try await Task.sleep(nanoseconds: 20_000_000)
                }
                throw ColabError.cancelled
            }
            return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let job = ColabEphemeralJob(cli: cli)

        let task = Task {
            try await job.run(
                ColabEphemeralJobConfig(
                    sessionNamePrefix: "canceltest",
                    accelerator: .t4,
                    inlinePython: "import time; time.sleep(60)"
                )
            )
        }

        await fulfillment(of: [execStarted], timeout: 5)
        task.cancel()

        do {
            _ = try await task.value
            XCTFail("Expected cancellation error")
        } catch let error as ColabError {
            XCTAssertEqual(error, .cancelled)
        } catch is CancellationError {
            // Also acceptable
        } catch {
            XCTFail("Unexpected error: \(error)")
        }

        let subcommands = runner.invocations.map { $0.arguments.first ?? "" }
        XCTAssertEqual(subcommands, ["new", "exec", "stop"])
        XCTAssertEqual(runner.invocations.last?.arguments.first, "stop")
        let createdSession = runner.invocations[0].arguments[2]
        XCTAssertEqual(runner.invocations.last?.arguments, ["stop", "-s", createdSession])
    }
}
