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
/// so this browses for a Bonjour service and watches what comes back.
///
/// A browse makes macOS ask if this app was never asked. Run it only once the
/// app has asked before (`LocalStatusSource` checks the flag) or from a click.
enum LocalNetworkProbe {
    static func run(serviceType: String, timeout: TimeInterval = 2) async -> PermissionStatus {
        let browser = NWBrowser(for: .bonjour(type: serviceType, domain: "local."), using: NWParameters())
        let queue = DispatchQueue(label: "MacPermissions.LocalNetworkProbe")
        let decision = OSAllocatedUnfairLock(initialState: Decision())
        return await withCheckedContinuation { continuation in
            // `Decision` answers once; that one answer stops the browser and
            // resumes. Every handler runs on `queue`, and the lock keeps it so.
            let handle: @Sendable (Event) -> Void = { event in
                guard let answer = decision.withLock({ $0.handle(event) }) else { return }
                browser.stateUpdateHandler = nil
                browser.browseResultsChangedHandler = nil
                browser.cancel()
                continuation.resume(returning: answer)
            }
            browser.stateUpdateHandler = { state in
                if let event = Event(state) { handle(event) }
            }
            browser.browseResultsChangedHandler = { results, _ in
                if !results.isEmpty { handle(.result) }
            }
            browser.start(queue: queue)
            queue.asyncAfter(deadline: .now() + timeout) { handle(.timeout) }
        }
    }

    /// What the browser reports, reduced to what matters for the answer.
    enum Event: Equatable {
        /// The browser started. Not proof on its own: a denied browser can
        /// report ready before the denial arrives.
        case ready
        /// macOS refused the browse (`kDNSServiceErr_PolicyDenied`, -65570).
        case policyDenied
        /// A service was found, so the local network is reachable.
        case result
        /// Waiting for some other reason, such as no network. Undoes `ready`.
        case waiting
        /// Failed for another reason, or cancelled. Nothing more will come.
        case stopped
        /// The time ran out.
        case timeout

        /// Nil for states that say nothing yet (`.setup`).
        init?(_ state: NWBrowser.State) {
            switch state {
            case .setup:
                return nil
            case .ready:
                self = .ready
            case .waiting(.dns(let code)) where code == DNSServiceErrorType(kDNSServiceErr_PolicyDenied),
                .failed(.dns(let code)) where code == DNSServiceErrorType(kDNSServiceErr_PolicyDenied):
                self = .policyDenied
            case .waiting:
                self = .waiting
            case .failed, .cancelled:
                self = .stopped
            @unknown default:
                self = .stopped
            }
        }
    }

    /// Turns events into one answer. Denied as soon as macOS refuses; granted
    /// once a service is found, or at the timeout if the browser is ready
    /// (ready seen, not waiting since) and was never refused; unknown otherwise.
    struct Decision {
        private var sawReady = false
        private var answered = false

        /// The answer the first time `event` settles it; nil before and after.
        mutating func handle(_ event: Event) -> PermissionStatus? {
            guard !answered else { return nil }
            let answer: PermissionStatus?
            switch event {
            case .ready:
                sawReady = true
                answer = nil
            case .waiting:
                // No longer ready (network gone, a type the app didn't declare):
                // only a fresh ready counts toward granted.
                sawReady = false
                answer = nil
            case .policyDenied:
                answer = .denied
            case .result:
                answer = .granted
            case .stopped:
                answer = .unknown
            case .timeout:
                answer = sawReady ? .granted : .unknown
            }
            answered = answer != nil
            return answer
        }
    }
}
