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
import Foundation

/// The ghost drag's flight, worked out with no windows: where it lands, how
/// it arcs, and the overlay that covers it. Everything in Cocoa coordinates
/// (y up), so "higher" is a larger y.
enum GhostPath {
    /// Where the ghost lands on `target`, the drop target. Before macOS 27.3,
    /// the list area's horizontal centre, at the higher of its centre and
    /// 130 pt below its top. From 27.3, the Open panel's centre.
    static func endPoint(target: CGRect, osVersion: OperatingSystemVersion) -> CGPoint {
        guard !GuideConstants.usesOpenPanel(osVersion) else { return CGPoint(x: target.midX, y: target.midY) }
        return CGPoint(x: target.midX, y: max(target.midY, target.maxY - GuideConstants.ghostEndBelowListTop))
    }

    /// The quadratic curve's control point: halfway across, and above the
    /// higher end by a quarter of the straight-line distance, but no higher
    /// than `visibleTop` (the top of the screen's visible frame) less half the
    /// icon and a 16 pt margin.
    static func control(
        start: CGPoint, end: CGPoint, visibleTop: CGFloat, iconWidth: CGFloat = GuideConstants.ghostIconSize
    ) -> CGPoint {
        let distance = hypot(end.x - start.x, end.y - start.y)
        let lifted = max(start.y, end.y) + distance * GuideConstants.ghostArcLift
        let ceiling = visibleTop - iconWidth / 2 - GuideConstants.ghostTopMargin
        return CGPoint(x: (start.x + end.x) / 2, y: min(lifted, ceiling))
    }

    /// The point `progress` (0 at the start, 1 at the end) along the quadratic curve.
    static func point(at progress: CGFloat, start: CGPoint, control: CGPoint, end: CGPoint) -> CGPoint {
        let rest = 1 - progress
        let a = rest * rest
        let b = 2 * rest * progress
        let c = progress * progress
        return CGPoint(
            x: a * start.x + b * control.x + c * end.x, y: a * start.y + b * control.y + c * end.y)
    }

    /// A square `side` wide centred on `point`.
    static func square(around point: CGPoint, side: CGFloat = GuideConstants.ghostSquareSide) -> CGRect {
        CGRect(x: point.x - side / 2, y: point.y - side / 2, width: side, height: side)
    }

    /// The overlay's frame: the union of squares around the start, control and
    /// end points, grown out to whole pixels at `backingScale`. The curve lies
    /// inside the triangle of those points, so the union holds all of it.
    static func overlayFrame(
        start: CGPoint, control: CGPoint, end: CGPoint, backingScale: CGFloat,
        side: CGFloat = GuideConstants.ghostSquareSide
    ) -> CGRect {
        let union = square(around: start, side: side)
            .union(square(around: control, side: side))
            .union(square(around: end, side: side))
        return pixelAligned(union, backingScale: backingScale)
    }

    /// `rect` grown out to the nearest whole pixels at `backingScale`.
    static func pixelAligned(_ rect: CGRect, backingScale: CGFloat) -> CGRect {
        let scale = max(backingScale, 1)
        let minX = (rect.minX * scale).rounded(.down) / scale
        let minY = (rect.minY * scale).rounded(.down) / scale
        let maxX = (rect.maxX * scale).rounded(.up) / scale
        let maxY = (rect.maxY * scale).rounded(.up) / scale
        return CGRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY)
    }

    /// The screen the flight is on: the one that overlaps the squares around
    /// its two ends most. The first screen when none does; nil when there are none.
    static func screen(start: CGPoint, end: CGPoint, in screens: [ScreenGeometry]) -> ScreenGeometry? {
        DockGeometry.screen(for: square(around: start).union(square(around: end)), in: screens)
    }
}

/// One flight of the ghost: its curve and the overlay window's frame.
struct GhostFlight: Sendable, Equatable {
    let start: CGPoint
    let control: CGPoint
    let end: CGPoint
    /// The overlay window's frame, in Cocoa screen coordinates.
    let frame: CGRect

    /// The flight from `start` to `end`, kept under the top of `screen`'s
    /// visible frame (no limit without a screen), with the overlay on whole
    /// pixels at `backingScale`.
    init(start: CGPoint, end: CGPoint, screen: ScreenGeometry?, backingScale: CGFloat) {
        self.start = start
        self.end = end
        control = GhostPath.control(
            start: start, end: end, visibleTop: screen?.visibleFrame.maxY ?? .greatestFiniteMagnitude)
        frame = GhostPath.overlayFrame(start: start, control: control, end: end, backingScale: backingScale)
    }

    /// The point `progress` along the curve, on screen.
    func point(at progress: CGFloat) -> CGPoint {
        GhostPath.point(at: progress, start: start, control: control, end: end)
    }

    /// The point `progress` along the curve in the overlay's SwiftUI
    /// coordinates: from its top-left corner, y down.
    func localPoint(at progress: CGFloat) -> CGPoint {
        let point = point(at: progress)
        return CGPoint(x: point.x - frame.minX, y: frame.maxY - point.y)
    }
}
