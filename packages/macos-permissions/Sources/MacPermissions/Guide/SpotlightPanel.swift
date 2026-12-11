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

/// What the drop guide asks of the spotlight. `SpotlightPanel` in the app; a fake in tests.
@MainActor
protocol SpotlightPresenting: AnyObject {
    /// Dims every screen in `screens` except `hole` (Cocoa coordinates), and
    /// rings the hole. The first call fades it in; later calls move the hole.
    func show(hole: CGRect, cornerRadius: CGFloat, on screens: [ScreenGeometry])
    /// Takes it off every screen.
    func hide()
}

/// The spotlight's shapes, in one screen's panel coordinates. Pure, so tests check them.
enum SpotlightGeometry {
    /// `hole` (Cocoa screen coordinates) in the coordinates of the panel that covers `screen`.
    static func localHole(_ hole: CGRect, on screen: ScreenGeometry) -> CGRect {
        hole.offsetBy(dx: -screen.frame.minX, dy: -screen.frame.minY)
    }

    /// The dimmed area: the whole screen with the hole cut out (fill it even-odd).
    static func dimPath(screen: ScreenGeometry, hole: CGRect, cornerRadius: CGFloat) -> CGPath {
        let path = CGMutablePath()
        path.addRect(CGRect(origin: .zero, size: screen.frame.size))
        path.addPath(ringPath(screen: screen, hole: hole, cornerRadius: cornerRadius))
        return path
    }

    /// The hole's outline, where the ring is drawn.
    static func ringPath(screen: ScreenGeometry, hole: CGRect, cornerRadius: CGFloat) -> CGPath {
        let local = localHole(hole, on: screen)
        let radius = max(0, min(cornerRadius, local.width / 2, local.height / 2))
        return CGPath(roundedRect: local, cornerWidth: radius, cornerHeight: radius, transform: nil)
    }
}

/// While the person drags the app's icon, dims everything but the drop
/// target: one click-through panel per screen, 50 % black with a rounded hole
/// and a thin bright ring.
@MainActor
final class SpotlightPanel: SpotlightPresenting {
    /// One per screen while shown.
    private(set) var windows: [SpotlightWindow] = []
    private let orderFront: @MainActor (NSWindow) -> Void

    /// Tests pass an `orderFront` that keeps the panels off screen.
    init(orderFront: @escaping @MainActor (NSWindow) -> Void = { $0.orderFrontRegardless() }) {
        self.orderFront = orderFront
    }

    func show(hole: CGRect, cornerRadius: CGFloat, on screens: [ScreenGeometry]) {
        if windows.map(\.covered) != screens {
            hide()
            windows = screens.map(SpotlightWindow.init(screen:))
            for window in windows {
                window.setHole(hole, cornerRadius: cornerRadius)
                window.alphaValue = 0
                orderFront(window)
            }
            NSAnimationContext.runAnimationGroup { context in
                context.duration = GuideConstants.spotlightFadeIn
                for window in windows { window.animator().alphaValue = 1 }
            }
            return
        }
        for window in windows { window.setHole(hole, cornerRadius: cornerRadius) }
    }

    func hide() {
        for window in windows {
            window.orderOut(nil)
            window.close()
        }
        windows = []
    }
}

/// One screen's spotlight.
final class SpotlightWindow: NSPanel {
    /// The screen it covers. (`screen` is NSWindow's.)
    let covered: ScreenGeometry
    let dim = CAShapeLayer()
    let ring = CAShapeLayer()

    init(screen: ScreenGeometry) {
        self.covered = screen
        super.init(
            contentRect: screen.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        hidesOnDeactivate = false
        animationBehavior = .none
        isReleasedWhenClosed = false
        isRestorable = false
        level = GuideConstants.spotlightLevel
        collectionBehavior = [.canJoinAllSpaces, .transient, .ignoresCycle, .fullScreenAuxiliary]
        setAccessibilityElement(false)
        setFrame(screen.frame, display: false)

        let content = NSView(frame: CGRect(origin: .zero, size: covered.frame.size))
        content.wantsLayer = true
        dim.fillColor = NSColor.black.withAlphaComponent(GuideConstants.spotlightDim).cgColor
        dim.fillRule = .evenOdd
        ring.fillColor = nil
        ring.strokeColor = NSColor.white.cgColor
        ring.lineWidth = GuideConstants.ringWidth
        ring.opacity = GuideConstants.ringOpacity
        content.layer?.addSublayer(dim)
        content.layer?.addSublayer(ring)
        contentView = content
    }

    // A spotlight never takes focus.
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    func setHole(_ hole: CGRect, cornerRadius: CGFloat) {
        // The hole jumps with the target; an implicit animation would lag behind it.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        dim.frame = CGRect(origin: .zero, size: covered.frame.size)
        ring.frame = dim.frame
        dim.path = SpotlightGeometry.dimPath(screen: covered, hole: hole, cornerRadius: cornerRadius)
        ring.path = SpotlightGeometry.ringPath(screen: covered, hole: hole, cornerRadius: cornerRadius)
        CATransaction.commit()
    }
}
