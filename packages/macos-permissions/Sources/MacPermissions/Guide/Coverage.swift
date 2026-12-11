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

/// How much of System Settings other windows hide. Everything in Quartz
/// coordinates (origin top left), as the window list gives them.
enum Coverage {
    /// System Settings' sidebar, left of the pane.
    static let sidebarWidth: CGFloat = 232
    /// Its toolbar, above the pane.
    static let toolbarHeight: CGFloat = 52
    /// Kept clear of the pane's edges.
    static let inset: CGFloat = 12
    /// Points per side of the sampling grid.
    static let gridSize = 12
    /// At this fraction or more, System Settings counts as hidden.
    static let hiddenThreshold = 0.6

    /// The pane area of a System Settings frame: no sidebar, no toolbar, inset.
    /// Empty when the frame is too small to have one.
    static func contentArea(of target: CGRect) -> CGRect {
        let pane = CGRect(
            x: target.minX + sidebarWidth, y: target.minY + toolbarHeight,
            width: target.width - sidebarWidth, height: target.height - toolbarHeight)
        guard pane.width > 2 * inset, pane.height > 2 * inset else { return .null }
        return pane.insetBy(dx: inset, dy: inset)
    }

    /// The share of a grid of points over `target`'s pane area (the centre of
    /// each cell) that lies in any of the `above` windows. 0 when it has no
    /// pane area.
    static func fraction(target: CGRect, above: [CGRect]) -> Double {
        let area = contentArea(of: target)
        guard !area.isNull, !above.isEmpty else { return 0 }
        let cell = CGSize(width: area.width / CGFloat(gridSize), height: area.height / CGFloat(gridSize))
        var hits = 0
        for column in 0..<gridSize {
            for row in 0..<gridSize {
                let point = CGPoint(
                    x: area.minX + (CGFloat(column) + 0.5) * cell.width,
                    y: area.minY + (CGFloat(row) + 0.5) * cell.height)
                if above.contains(where: { $0.contains(point) }) { hits += 1 }
            }
        }
        return Double(hits) / Double(gridSize * gridSize)
    }

    static func isHidden(_ fraction: Double) -> Bool { fraction >= hiddenThreshold }

    /// The frames of the windows in front of `target` in a front-to-back list,
    /// leaving out `ignoring`'s windows (System Settings' own, and ours) and
    /// windows too faint to hide anything. Empty if `target` isn't in the list.
    static func windowsAbove(_ target: WindowInfo, in windows: [WindowInfo], ignoring pids: Set<pid_t>) -> [CGRect] {
        guard let index = windows.firstIndex(where: { $0.number == target.number }) else { return [] }
        return windows[..<index]
            .filter { !pids.contains($0.pid) && $0.alpha > SettingsWindowLocator.minimumAlpha }
            .map(\.bounds)
    }
}
