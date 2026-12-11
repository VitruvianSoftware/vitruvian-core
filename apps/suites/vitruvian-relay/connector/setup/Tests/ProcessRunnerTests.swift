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
import VrelaySetupCore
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
        let task = Task { try await ProcessRunner().run(self.sh, arguments: ["-c", "exec sleep 30"], timeLimit: 60) }
        try await Task.sleep(for: .milliseconds(300))
        task.cancel()
        let output = try await task.value
        XCTAssertEqual(output.status, 143)
        XCTAssertLessThan(Date().timeIntervalSince(started), 10)
    }

    func testACommandThatEndsOnItsOwnIsNotKilledLater() async throws {
        let output = try await ProcessRunner(killGrace: 0.1).run(sh, arguments: ["-c", "exit 0"], timeLimit: 0.2)
        XCTAssertEqual(output.status, 0)
        try await Task.sleep(for: .milliseconds(500))
    }
}
