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

import CoreGraphics

/// A screen's full frame and the part windows may use (no menu bar or Dock),
/// both in Cocoa coordinates.
struct ScreenGeometry: Sendable, Equatable {
    var frame: CGRect
    var visibleFrame: CGRect
}

/// Where the panel goes beside a target window. Everything in Cocoa coordinates.
enum DockGeometry {
    /// The space between the panel and the target (`GuideConstants.dockGap`).
    static let gap = GuideConstants.dockGap

    /// The panel's frame beside `target`, top edges aligned. The preferred side
    /// if the panel fits there, else the other side if it fits there, else the
    /// side with more room. Then clamped into `visible`, so it may overlap the
    /// target. A panel wider or taller than `visible` keeps its left and top edges in.
    static func frame(panel: CGSize, target: CGRect, visible: CGRect, preferRight: Bool) -> CGRect {
        let needed = panel.width + gap
        let rightRoom = visible.maxX - target.maxX
        let leftRoom = target.minX - visible.minX
        let fitsRight = needed <= rightRoom
        let fitsLeft = needed <= leftRoom
        let right: Bool
        if preferRight {
            right = fitsRight || (!fitsLeft && rightRoom >= leftRoom)
        } else {
            right = !fitsLeft && (fitsRight || rightRoom > leftRoom)
        }
        let x = right ? target.maxX + gap : target.minX - gap - panel.width
        let y = target.maxY - panel.height
        return clamp(CGRect(x: x, y: y, width: panel.width, height: panel.height), into: visible)
    }

    /// `frame` moved (not resized) to lie inside `visible`. A frame wider or
    /// taller than `visible` keeps its left and top edges in.
    static func clamp(_ frame: CGRect, into visible: CGRect) -> CGRect {
        CGRect(
            x: max(visible.minX, min(frame.minX, visible.maxX - frame.width)),
            y: min(visible.maxY - frame.height, max(frame.minY, visible.minY)),
            width: frame.width, height: frame.height)
    }

    /// The screen that overlaps `target` most. The first screen (the primary
    /// one) when none does; nil only when there are no screens.
    static func screen(for target: CGRect, in screens: [ScreenGeometry]) -> ScreenGeometry? {
        func overlap(_ screen: ScreenGeometry) -> CGFloat {
            let shared = screen.frame.intersection(target)
            return shared.isNull ? 0 : shared.width * shared.height
        }
        guard let best = screens.max(by: { overlap($0) < overlap($1) }), overlap(best) > 0 else { return screens.first }
        return best
    }

    /// Whether a re-dock keeps the panel on the right: it does unless the
    /// panel's centre is left of the target's.
    static func isRight(panel: CGRect, of target: CGRect) -> Bool {
        panel.midX >= target.midX
    }
}
