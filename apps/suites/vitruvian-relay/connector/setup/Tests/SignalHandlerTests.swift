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

import AppKit
import Darwin
import VrelaySetupCore
import XCTest

/// SIGTERM takes back an ask in flight, then quits. The tests use SIGUSR2,
/// so a slip can't end the test process.
@MainActor
final class SignalHandlerTests: XCTestCase {
    private final class Log {
        var calls: [String] = []
    }

    private func waitUntil(_ condition: () -> Bool) async {
        for _ in 0..<300 where !condition() { try? await Task.sleep(for: .milliseconds(10)) }
    }

    func testTheHandlerRunsOnTheMainQueueInsteadOfTheDefaultAction() async {
        let handler = SignalHandler(signal: SIGUSR2)
        var runs = 0
        handler.start {
            dispatchPrecondition(condition: .onQueue(.main))
            runs += 1
        }
        XCTAssertTrue(handler.isHandling)
        kill(getpid(), SIGUSR2)
        await waitUntil { runs == 1 }
        XCTAssertEqual(runs, 1)
        handler.stop()
        XCTAssertFalse(handler.isHandling)
    }

    func testTheRealHandlerIsForSIGTERM() {
        XCTAssertEqual(SignalHandler().signalNumber, SIGTERM)
    }

    /// The signal stops the ask first, so `vrelay` withdraws its request, then quits.
    func testTheSignalStopsTheAskThenQuits() async {
        let log = Log()
        let environment = SetupLifecycle.Environment(
            terminate: { log.calls.append("terminate") }, disableAutomaticTermination: { _ in },
            enableAutomaticTermination: { _ in }, disableSuddenTermination: {}, enableSuddenTermination: {},
            notifications: NotificationCenter())
        let lifecycle = SetupLifecycle(environment: environment) { log.calls.append("stopAsking") }
        let handler = SignalHandler(signal: SIGUSR2)
        lifecycle.quitOnSignal(handler)
        defer { handler.stop() }
        kill(getpid(), SIGUSR2)
        await waitUntil { log.calls.count == 2 }
        XCTAssertEqual(log.calls, ["stopAsking", "terminate"])
    }
}
