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
import Network
import os

/// Tells whether Local Network access is on. macOS has no API that reads it,
/// so this browses for a Bonjour service: allowed reaches `.ready`, denied
/// waits with `PolicyDenied`.
///
/// A browse makes macOS ask if this app was never asked. Run it only once the
/// app has asked before (`LocalStatusSource` checks the flag) or from a click.
enum LocalNetworkProbe {
    static func run(serviceType: String, timeout: TimeInterval = 2) async -> PermissionStatus {
        let browser = NWBrowser(for: .bonjour(type: serviceType, domain: "local."), using: NWParameters())
        let queue = DispatchQueue(label: "MacPermissions.LocalNetworkProbe")
        let finished = OSAllocatedUnfairLock(initialState: false)
        return await withCheckedContinuation { continuation in
            // Whichever comes first, a decisive state or the timeout, stops
            // the browser and answers; later calls do nothing.
            let finish: @Sendable (PermissionStatus) -> Void = { status in
                let isFirst = finished.withLock { done in
                    defer { done = true }
                    return !done
                }
                guard isFirst else { return }
                browser.stateUpdateHandler = nil
                browser.cancel()
                continuation.resume(returning: status)
            }
            browser.stateUpdateHandler = { state in
                if let status = Self.status(for: state) { finish(status) }
            }
            browser.start(queue: queue)
            queue.asyncAfter(deadline: .now() + timeout) { finish(.unknown) }
        }
    }

    /// The answer a browser state gives, or nil to keep waiting.
    static func status(for state: NWBrowser.State) -> PermissionStatus? {
        switch state {
        case .setup:
            return nil
        case .ready:
            return .granted
        case .waiting(.dns(let code)) where code == DNSServiceErrorType(kDNSServiceErr_PolicyDenied):
            return .denied
        case .waiting, .failed, .cancelled:
            return .unknown
        @unknown default:
            return .unknown
        }
    }
}
