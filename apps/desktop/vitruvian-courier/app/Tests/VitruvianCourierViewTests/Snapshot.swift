// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import SwiftUI
import XCTest

/// Draws a view to a PNG, light or dark, through AppKit (MacTestSupport's AppearanceSnapshot), so that controls AppKit
/// draws (pickers, toggles, text fields, the composer's text view) come out as they do in the app. The PNGs go to the
/// test's undeclared outputs, for a person to look at.
@MainActor
enum Snapshot {
    /// Where the PNGs go: Bazel's undeclared outputs for this test, or (outside Bazel) a folder under the temporary
    /// directory.
    static var directory: URL { AppearanceSnapshot.outputDirectory(fallback: "VitruvianCourierViewTests") }

    /// Renders `view` at `width` (its height is what it needs, unless `height` is given) as `name`-light.png and
    /// `name`-dark.png, and returns their sizes in points. (In points, not the PNGs' pixels: those follow the screen,
    /// two per point on a Retina display and one on CI's Macs, and the callers compare points.)
    @discardableResult
    static func render<V: View>(_ name: String, width: CGFloat, height: CGFloat? = nil,
                                prepare: (NSView) -> Void = { _ in },
                                @ViewBuilder _ view: () -> V) throws -> [NSSize] {
        try AppearanceSnapshot.render(name, width: width, height: height, into: directory, prepare: prepare, view)
            .map(\.points)
    }
}

extension NSView {
    /// The first view of type `T` in this view's tree, depth first.
    func first<T: NSView>(_ type: T.Type) -> T? {
        if let found = self as? T { return found }
        for child in subviews {
            if let found = child.first(type) { return found }
        }
        return nil
    }

    /// Every view in this view's tree that `test` accepts, depth first.
    func descendants(where test: (NSView) -> Bool) -> [NSView] {
        (test(self) ? [self] : []) + subviews.flatMap { $0.descendants(where: test) }
    }

    func firstDescendant(where test: (NSView) -> Bool) -> NSView? {
        descendants(where: test).first
    }
}
