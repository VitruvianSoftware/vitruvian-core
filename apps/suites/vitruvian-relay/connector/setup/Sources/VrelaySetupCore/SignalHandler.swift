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

import Dispatch
import Foundation

/// Runs a handler on the main queue when the process gets a signal, instead of
/// the signal's default action. For SIGTERM (`kill`, `launchctl`, logging out)
/// the default ends the process at once, and an ask still waiting on a dialog
/// would stay with `vrelay` for up to 10 minutes; handled, it is taken back first.
@MainActor
public final class SignalHandler {
    public let signalNumber: Int32
    private var source: (any DispatchSourceSignal)?
    /// Counts `start`s, so a registration that lands after a later `start`
    /// or a `stop` changes nothing.
    private var generation = 0

    public init(signal signalNumber: Int32 = SIGTERM) {
        self.signalNumber = signalNumber
    }

    /// Whether the handler is installed.
    public var isHandling: Bool { source != nil }

    /// Whether the signal reaches the handler now: the source is registered
    /// with the kernel and the default action is off. Until then the signal
    /// keeps its default action.
    public private(set) var isCatching = false

    /// Calls `handler` on the main queue each time the signal arrives. The
    /// default action is turned off only once the source is registered (on
    /// the main queue, soon after this returns): the kernel drops a signal
    /// that is ignored when it is sent, so turning it off first would lose
    /// one sent in between. A signal sent before then has its default action
    /// (for SIGTERM, the process ends), as before `start`. The source records
    /// signals whether or not they are ignored. A second `start` replaces the
    /// handler.
    public func start(_ handler: @escaping @MainActor @Sendable () -> Void) {
        stop()
        generation += 1
        let started = generation
        let signalNumber = signalNumber
        let source = DispatchSource.makeSignalSource(signal: signalNumber, queue: .main)
        source.setEventHandler { MainActor.assumeIsolated { handler() } }
        source.setRegistrationHandler { [weak self] in
            MainActor.assumeIsolated {
                guard let self, self.generation == started, self.source != nil else { return }
                signal(signalNumber, SIG_IGN)
                self.isCatching = true
            }
        }
        source.resume()
        self.source = source
    }

    /// Stops handling the signal and gives it back its default action.
    public func stop() {
        guard let source else { return }
        generation += 1
        source.cancel()
        self.source = nil
        isCatching = false
        signal(signalNumber, SIG_DFL)
    }
}
