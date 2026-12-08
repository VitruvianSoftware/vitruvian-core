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

private final class CounterBox: @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0

    func increment() -> Int {
        lock.lock()
        defer { lock.unlock() }
        count += 1
        return count
    }

    var value: Int {
        lock.lock()
        defer { lock.unlock() }
        return count
    }
}

final class ColabSSHTunnelTests: XCTestCase {
    func testSSHTunnelStartupHealthPollMetadata0600AndTeardown() async throws {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("colab-gpu-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let sessionFileURL = tempDir.appendingPathComponent("tunnel-session.json")
        let mockSSH = MockLongRunningProcess(pid: 9876)
        let healthChecks = CounterBox()

        let runner = MockColabRunner(
            runHandler: { _, _ in
                ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
            },
            spawnHandler: { _, _ in
                mockSSH
            }
        )

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )

        let tunnel = ColabSSHTunnel(
            cli: cli,
            healthCheck: { url in
                XCTAssertEqual(url.absoluteString, "http://127.0.0.1:18123/health")
                return healthChecks.increment() >= 2
            }
        )

        let session = try await tunnel.start(
            ColabSSHTunnelConfig(
                sessionNamePrefix: "speaker-tts",
                accelerator: .t4,
                localPort: 18123,
                remotePort: 8000,
                healthTimeout: 5,
                healthPollInterval: 0.02,
                bootstrapInlinePython: "print('bootstrapped')",
                sessionFileURL: sessionFileURL
            )
        )

        XCTAssertEqual(healthChecks.value, 2)
        XCTAssertTrue(session.isTunnelRunning)
        XCTAssertTrue(session.info.sessionName.hasPrefix("speaker-tts-"))
        XCTAssertEqual(session.info.localPort, 18123)
        XCTAssertEqual(session.info.remotePort, 8000)
        XCTAssertEqual(session.info.sshPID, 9876)
        XCTAssertEqual(session.info.healthURLString, "http://127.0.0.1:18123/health")

        // Verify spawned SSH command enforces loopback-only forwarding & official ProxyCommand.
        XCTAssertEqual(runner.spawnedProcesses.count, 1)
        let sshSpawn = runner.spawnedProcesses[0]
        XCTAssertEqual(sshSpawn.executable, "/usr/bin/ssh")
        XCTAssertTrue(sshSpawn.arguments.contains("-N"))
        XCTAssertTrue(sshSpawn.arguments.contains("ExitOnForwardFailure=yes"))
        XCTAssertTrue(sshSpawn.arguments.contains("ServerAliveInterval=30"))
        XCTAssertTrue(
            sshSpawn.arguments.contains("ProxyCommand=/opt/homebrew/bin/colab ssh -s \(session.info.sessionName) --proxy-mode")
        )
        XCTAssertTrue(sshSpawn.arguments.contains("127.0.0.1:18123:127.0.0.1:8000"))
        XCTAssertEqual(sshSpawn.arguments.last, "root@colab-runtime")

        // Verify 0600 permissions and JSON roundtrip.
        let attrs = try FileManager.default.attributesOfItem(atPath: sessionFileURL.path)
        let perms = (attrs[.posixPermissions] as? NSNumber)?.intValue
        XCTAssertEqual(perms, 0o600)

        let loaded = try ColabSSHTunnel.loadSessionInfo(from: sessionFileURL)
        XCTAssertEqual(loaded?.sessionName, session.info.sessionName)
        XCTAssertEqual(loaded?.localPort, 18123)
        XCTAssertEqual(loaded?.remotePort, 8000)
        XCTAssertEqual(loaded?.sshPID, 9876)

        // Verify teardown kills SSH process, runs `colab stop`, and removes the file.
        await session.stop()
        XCTAssertTrue(mockSSH.didTerminate)
        XCTAssertFalse(FileManager.default.fileExists(atPath: sessionFileURL.path))
        XCTAssertEqual(runner.invocations.last?.arguments, ["stop", "-s", session.info.sessionName])
    }

    func testStopPersistedSessionSendsSignalCallsStopAndRemovesFile() async throws {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("colab-gpu-stop-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let sessionFileURL = tempDir.appendingPathComponent("tunnel.json")
        let info = ColabTunnelSessionInfo(
            sessionName: "speaker-tts-abc123",
            accelerator: .l4,
            localPort: 18456,
            remotePort: 8000,
            sshPID: 55555,
            healthURLString: "http://127.0.0.1:18456/health"
        )
        try ColabSSHTunnel.saveSessionInfo(info, to: sessionFileURL)

        let runner = MockColabRunner { _, _ in
            ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }
        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )

        let signaledPID = CounterBox()
        let stopped = try await ColabSSHTunnel.stopPersistedSession(
            at: sessionFileURL,
            cli: cli,
            signalProcess: { pid, sig in
                XCTAssertEqual(pid, 55555)
                XCTAssertEqual(sig, SIGTERM)
                _ = signaledPID.increment()
                return 0
            }
        )

        XCTAssertEqual(stopped?.sessionName, "speaker-tts-abc123")
        XCTAssertEqual(signaledPID.value, 1)
        XCTAssertEqual(runner.invocations.map(\.arguments), [["stop", "-s", "speaker-tts-abc123"]])
        XCTAssertFalse(FileManager.default.fileExists(atPath: sessionFileURL.path))
    }

    func testTunnelCleansUpSessionWhenSSHExitsEarly() async {
        let mockSSH = MockLongRunningProcess(
            pid: 4321,
            isInitiallyRunning: false,
            stderrText: "Server rejected pubkey: unsupported key type"
        )
        let runner = MockColabRunner(
            runHandler: { _, _ in
                ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
            },
            spawnHandler: { _, _ in mockSSH }
        )
        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let tunnel = ColabSSHTunnel(cli: cli, healthCheck: { _ in false })

        do {
            _ = try await tunnel.start(
                ColabSSHTunnelConfig(
                    sessionNamePrefix: "early-exit",
                    accelerator: .t4,
                    localPort: 18999,
                    remotePort: 8000,
                    healthTimeout: 2,
                    healthPollInterval: 0.01
                )
            )
            XCTFail("Expected tunnelFailed")
        } catch let error as ColabError {
            guard case .tunnelFailed(let detail) = error else {
                return XCTFail("Expected tunnelFailed, got \(error)")
            }
            XCTAssertTrue(detail.contains("unsupported key type"))
        } catch {
            XCTFail("Unexpected error: \(error)")
        }

        XCTAssertEqual(runner.invocations.map { $0.arguments.first ?? "" }, ["new", "stop"])
    }
}
