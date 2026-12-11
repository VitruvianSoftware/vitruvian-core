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

    /// The signal's disposition, read without changing it: 0 is SIG_DFL, 1 SIG_IGN.
    private func disposition(_ signalNumber: Int32) -> Int {
        var action = sigaction()
        sigaction(signalNumber, nil, &action)
        return unsafeBitCast(action.__sigaction_u.__sa_handler, to: Int.self)
    }

    /// The default action stays until the source is registered: a signal
    /// ignored when it is sent is dropped by the kernel, so ignoring it first
    /// would lose one sent in the gap. Once the main queue has run, it is
    /// ignored and the source catches it.
    func testTheDefaultActionStaysUntilTheSourceIsRegistered() async {
        XCTAssertEqual(disposition(SIGUSR2), 0, "SIG_DFL to begin with")
        let handler = SignalHandler(signal: SIGUSR2)
        var runs = 0
        handler.start { runs += 1 }
        XCTAssertEqual(disposition(SIGUSR2), 0, "still SIG_DFL right after start returns")
        XCTAssertFalse(handler.isCatching)
        await waitUntil { handler.isCatching }
        XCTAssertTrue(handler.isCatching)
        XCTAssertEqual(disposition(SIGUSR2), 1, "SIG_IGN once registered")
        guard handler.isCatching else { return XCTFail("never registered: raising would end the test process") }
        kill(getpid(), SIGUSR2)
        await waitUntil { runs == 1 }
        XCTAssertEqual(runs, 1, "the source caught it")
        handler.stop()
        XCTAssertEqual(disposition(SIGUSR2), 0, "stop gives the default back")
        XCTAssertFalse(handler.isCatching)
    }

    /// Stopped and started again, it is the same: default until registered.
    func testARestartKeepsTheDefaultUntilTheNewSourceIsRegistered() async {
        let handler = SignalHandler(signal: SIGUSR2)
        var first = 0
        var second = 0
        handler.start { first += 1 }
        await waitUntil { handler.isCatching }
        handler.stop()
        handler.start { second += 1 }
        XCTAssertEqual(disposition(SIGUSR2), 0)
        await waitUntil { handler.isCatching }
        XCTAssertEqual(disposition(SIGUSR2), 1)
        guard handler.isCatching else { return XCTFail("never registered: raising would end the test process") }
        kill(getpid(), SIGUSR2)
        await waitUntil { second == 1 }
        XCTAssertEqual(first, 0, "the stopped handler hears nothing")
        XCTAssertEqual(second, 1)
        handler.stop()
    }

    func testTheHandlerRunsOnTheMainQueueInsteadOfTheDefaultAction() async {
        let handler = SignalHandler(signal: SIGUSR2)
        var runs = 0
        handler.start {
            dispatchPrecondition(condition: .onQueue(.main))
            runs += 1
        }
        XCTAssertTrue(handler.isHandling)
        await waitUntil { handler.isCatching }
        guard handler.isCatching else { return XCTFail("never registered: raising would end the test process") }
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
        await waitUntil { handler.isCatching }
        guard handler.isCatching else { return XCTFail("never registered: raising would end the test process") }
        kill(getpid(), SIGUSR2)
        await waitUntil { log.calls.count == 2 }
        XCTAssertEqual(log.calls, ["stopAsking", "terminate"])
    }
}
