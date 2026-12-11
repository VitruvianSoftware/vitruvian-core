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

    public init(signal signalNumber: Int32 = SIGTERM) {
        self.signalNumber = signalNumber
    }

    /// Whether the handler is installed.
    public var isHandling: Bool { source != nil }

    /// Calls `handler` on the main queue each time the signal arrives. The
    /// default action is turned off first, so it can't end the process before
    /// the handler runs. A second `start` replaces the handler.
    public func start(_ handler: @escaping @MainActor @Sendable () -> Void) {
        stop()
        signal(signalNumber, SIG_IGN)
        let source = DispatchSource.makeSignalSource(signal: signalNumber, queue: .main)
        source.setEventHandler { MainActor.assumeIsolated { handler() } }
        source.resume()
        self.source = source
    }

    /// Stops handling the signal and gives it back its default action.
    public func stop() {
        guard let source else { return }
        source.cancel()
        self.source = nil
        signal(signalNumber, SIG_DFL)
    }
}
