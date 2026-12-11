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

/// A `CommandRunning` that records what it was asked and answers from a script.
final class FakeRunner: CommandRunning, @unchecked Sendable {
    struct Call: Equatable {
        let executable: URL
        let arguments: [String]
        let timeLimit: TimeInterval
    }

    private let lock = NSLock()
    private var recorded: [Call] = []
    private let answer: @Sendable () throws -> CommandOutput

    init(_ answer: @escaping @Sendable () throws -> CommandOutput) {
        self.answer = answer
    }

    convenience init(status: Int32, output: String = "") {
        self.init { CommandOutput(status: status, standardOutput: Data(output.utf8)) }
    }

    var calls: [Call] { lock.withLock { recorded } }

    func run(_ executable: URL, arguments: [String], timeLimit: TimeInterval) async throws -> CommandOutput {
        lock.withLock { recorded.append(Call(executable: executable, arguments: arguments, timeLimit: timeLimit)) }
        return try answer()
    }
}

struct CannotStart: Error {}

/// A `CommandRunning` that never ends by itself, like `vrelay --ask` waiting on
/// a dialog: it returns only when its task is cancelled, as the real runner
/// does once it has sent SIGTERM.
final class WaitingRunner: CommandRunning, @unchecked Sendable {
    private let lock = NSLock()
    private var started = 0
    private var cancelled = 0
    private var waiter: CheckedContinuation<Void, Never>?
    private let exitStatus: Int32
    private let endDelay: TimeInterval

    /// `endDelay` is how long it takes to end once cancelled: `vrelay` notices
    /// SIGTERM up to a second after it is sent.
    init(exitStatus: Int32 = 143, endDelay: TimeInterval = 0) {
        self.exitStatus = exitStatus
        self.endDelay = endDelay
    }

    var startedCount: Int { lock.withLock { started } }
    var cancelledCount: Int { lock.withLock { cancelled } }

    func run(_ executable: URL, arguments: [String], timeLimit: TimeInterval) async throws -> CommandOutput {
        lock.withLock { started += 1 }
        await withTaskCancellationHandler {
            await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                lock.lock()
                if cancelled > 0 {
                    lock.unlock()
                    continuation.resume()
                } else {
                    waiter = continuation
                    lock.unlock()
                }
            }
        } onCancel: {
            lock.lock()
            cancelled += 1
            let waiting = waiter
            waiter = nil
            lock.unlock()
            waiting?.resume()
        }
        if endDelay > 0 {
            let delay = endDelay
            await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                DispatchQueue.global().asyncAfter(deadline: .now() + delay) { continuation.resume() }
            }
        }
        return CommandOutput(status: exitStatus)
    }
}

/// The setup app as it sits inside the installed relay app.
let fakeSetupApp = URL(
    fileURLWithPath: "/Applications/Vitruvian Desktop Relay.app/Contents/Helpers/Vitruvian Desktop Relay Setup.app",
    isDirectory: true)
