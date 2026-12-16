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
import SwiftUI

/// Draws a SwiftUI view to PNGs, light and dark, through AppKit (an
/// NSHostingView in a window that is never shown), so that controls AppKit
/// draws (pickers, toggles, text fields, text views) come out as they do in
/// the app, which ImageRenderer can't do. The PNGs are for a person to look
/// at; the sizes are for the test to check.
@MainActor
public enum AppearanceSnapshot {
    /// One PNG it wrote.
    public struct Image: Equatable, Sendable {
        /// The file: `<name>-light.png` or `<name>-dark.png`.
        public let url: URL
        /// Its size in points, the same on every screen.
        public let points: NSSize
        /// Its size in pixels: two per point on a Retina display, one on
        /// CI's Macs.
        public let pixels: NSSize
    }

    /// The appearances it draws, in order, with the suffix of each file.
    private static let appearances: [(suffix: String, name: NSAppearance.Name)] = [
        ("light", .aqua), ("dark", .darkAqua),
    ]

    /// Bazel's undeclared outputs for this test, or (outside Bazel) the
    /// folder `fallback` under the temporary directory. Made if missing.
    public static func outputDirectory(fallback: String) -> URL {
        let environment = ProcessInfo.processInfo.environment
        let base = environment["TEST_UNDECLARED_OUTPUTS_DIR"].map { URL(fileURLWithPath: $0) }
            ?? FileManager.default.temporaryDirectory.appendingPathComponent(fallback)
        try? FileManager.default.createDirectory(at: base, withIntermediateDirectories: true)
        return base
    }

    /// Renders `view` at `width` (as tall as it needs, unless `height` is
    /// given) into `directory` as `name`-light.png and `name`-dark.png, and
    /// returns the two images in that order. `prepare` runs on the hosting
    /// view after the first layout, for what a test sets up in AppKit (a
    /// selection made in a text view).
    @discardableResult
    public static func render<V: View>(
        _ name: String, width: CGFloat, height: CGFloat? = nil, into directory: URL,
        prepare: (NSView) -> Void = { _ in }, @ViewBuilder _ view: () -> V
    ) throws -> [Image] {
        _ = NSApplication.shared
        var images: [Image] = []
        for (suffix, appearance) in appearances {
            let content = view()
                .frame(width: width, height: height)
                .fixedSize(horizontal: false, vertical: height == nil)
                .background(Color(nsColor: .windowBackgroundColor))
            let host = NSHostingView(rootView: content)
            host.appearance = NSAppearance(named: appearance)
            let size = NSSize(width: width, height: height ?? max(host.fittingSize.height, 1))
            let window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless],
                                  backing: .buffered, defer: false)
            window.appearance = NSAppearance(named: appearance)
            window.contentView = host
            host.frame = NSRect(origin: .zero, size: size)
            host.layoutSubtreeIfNeeded()
            // A second pass for AppKit controls that size themselves in the
            // first, and for what `prepare` did.
            window.displayIfNeeded()
            prepare(host)
            settle(host)
            window.displayIfNeeded()
            guard let bitmap = host.bitmapImageRepForCachingDisplay(in: host.bounds) else {
                throw SnapshotError.noBitmap(name)
            }
            host.cacheDisplay(in: host.bounds, to: bitmap)
            guard let png = bitmap.representation(using: .png, properties: [:]) else { throw SnapshotError.noBitmap(name) }
            let url = directory.appendingPathComponent("\(name)-\(suffix).png")
            try png.write(to: url)
            images.append(Image(url: url, points: bitmap.size,
                                pixels: NSSize(width: bitmap.pixelsWide, height: bitmap.pixelsHigh)))
            window.contentView = nil
        }
        return images
    }

    /// The longest `settle` runs the run loop for: what the 25 fixed passes
    /// of up to 4 ms each, which it replaces, could take.
    public static let settleBudget: TimeInterval = 0.1

    /// Lets the main run loop handle what laying `view` out left waiting
    /// (main-queue blocks and tasks, AppKit's and SwiftUI's deferred updates,
    /// a run-loop timer due before the budget runs out), laying `view` out
    /// again after each pass, and stops once two passes in a row find nothing
    /// to do. A view with nothing pending costs a couple of milliseconds
    /// instead of the whole budget. Returns true if the run loop went quiet,
    /// false if the budget ran out first.
    @discardableResult
    public static func settle(_ view: NSView, within budget: TimeInterval = settleBudget) -> Bool {
        let deadline = CFAbsoluteTimeGetCurrent() + budget
        // Each pass may sleep this long: long enough that the run loop goes
        // through "before waiting", where AppKit, SwiftUI and Core Animation
        // flush their updates (a zero-timeout pass skips it), but no longer.
        let pass: CFTimeInterval = 0.001
        var quietPasses = 0
        while CFAbsoluteTimeGetCurrent() < deadline {
            let handled = CFRunLoopRunInMode(.defaultMode, pass, true) == .handledSource
            view.layoutSubtreeIfNeeded()
            if handled || view.needsLayout {
                quietPasses = 0
                continue
            }
            // Nothing came in. A timer due before the deadline would have
            // fired under the fixed passes, so wait for it too.
            let now = CFAbsoluteTimeGetCurrent()
            let nextTimer = CFRunLoopGetNextTimerFireDate(CFRunLoopGetMain(), .defaultMode)
            if nextTimer > now, nextTimer < deadline {
                CFRunLoopRunInMode(.defaultMode, nextTimer - now + pass, true)
                view.layoutSubtreeIfNeeded()
                quietPasses = 0
                continue
            }
            quietPasses += 1
            if quietPasses >= 2 { return true }
        }
        return false
    }
}

/// AppKit gave no bitmap to draw the view called `name` into.
public enum SnapshotError: Error, Equatable {
    case noBitmap(String)
}
