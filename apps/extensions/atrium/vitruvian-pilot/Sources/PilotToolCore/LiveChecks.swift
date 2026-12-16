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
import CoreGraphics
import Foundation
import FreefallClient
import FreefallCore

/// Runs the checks with upstream's own Swift client: `ScreenCapturer` for
/// the screen and `OverlayController` for the companion overlay. Needs the
/// main thread running an `NSApplication` (see `main.swift`).
public final class LiveChecks: PilotChecks {
    /// How long the screen check waits for the first frame.
    public var frameTimeout: TimeInterval = 5
    /// How long the overlay stays up.
    public var overlaySeconds: TimeInterval = 3

    public init() {}

    public func readiness() -> Readiness {
        Readiness(screenRecording: ScreenCapturer.hasPermission, accessibility: AXPermission.trusted)
    }

    public func checkScreen(_ done: @escaping @Sendable (CheckResult) -> Void) {
        let once = Once(done)
        let timeout = frameTimeout
        var options = CaptureOptions()
        options.maxFPS = 2
        let capturer = ScreenCapturer(options: options, clock: SessionClock()) { frame in
            once.call(.passed("\(frame.width)×\(frame.height) JPEG, \(max(1, frame.jpeg.count / 1024)) KB"))
        }
        capturer.onError = { message in once.call(.failed(message)) }
        // The first result stops capture at once rather than after the wait.
        once.after = { capturer.stop() }
        Task {
            do {
                try await capturer.start()
            } catch {
                once.call(.failed(error.localizedDescription))
                return
            }
            try? await Task.sleep(nanoseconds: UInt64(timeout * 1_000_000_000))
            once.call(.failed("no frame within \(Int(timeout)) seconds"))
        }
    }

    public func checkOverlay(_ done: @escaping @Sendable (CheckResult) -> Void) {
        let seconds = overlaySeconds
        DispatchQueue.main.async {
            guard NSScreen.main != nil else {
                done(.failed("no screen to draw on"))
                return
            }
            let overlay = OverlayController()
            overlay.show()
            let model = overlay.model
            model.followPointer = false
            let bounds = CGDisplayBounds(CGMainDisplayID())
            // No label or speech bubble: upstream announces both to VoiceOver
            // under its own name (see UPSTREAM.md, Branding).
            model.fly(to: CGPoint(x: bounds.midX, y: bounds.midY))
            // The proof: halfway through, the window server lists the overlay's
            // windows on screen, owned by this process. Not at once: a window
            // ordered front reaches the window server's list only after the
            // run loop has drawn it.
            var onScreen = 0
            DispatchQueue.main.asyncAfter(deadline: .now() + seconds / 2) {
                onScreen = Self.onScreenWindowCount(overlay.windowNumbers)
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + seconds) {
                let panels = overlay.windowNumbers.count
                overlay.hide()
                if onScreen > 0 {
                    done(.passed("on screen on \(onScreen) of \(panels) display\(panels == 1 ? "" : "s") for \(Int(seconds)) seconds"))
                } else {
                    done(.failed("the window server listed none of the overlay's \(panels) window(s) on screen"))
                }
            }
        }
    }

    /// How many of `numbers` the window server lists as on screen and owned
    /// by this process.
    static func onScreenWindowCount(_ numbers: [Int]) -> Int {
        guard let info = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] else {
            return 0
        }
        let own = ProcessInfo.processInfo.processIdentifier
        let wanted = Set(numbers)
        return info.filter { window in
            guard let number = window[kCGWindowNumber as String] as? Int,
                  let pid = window[kCGWindowOwnerPID as String] as? Int32 else { return false }
            return pid == own && wanted.contains(number)
        }.count
    }
}

/// Calls its function once, from whichever thread gets there first.
final class Once: @unchecked Sendable {
    private let lock = NSLock()
    private var function: ((CheckResult) -> Void)?
    /// Runs after the one call, outside the lock.
    var after: (() -> Void)?

    init(_ function: @escaping @Sendable (CheckResult) -> Void) {
        self.function = function
    }

    func call(_ result: CheckResult) {
        lock.lock()
        let f = function
        function = nil
        let then = after
        lock.unlock()
        guard let f else { return }
        f(result)
        then?()
    }
}
