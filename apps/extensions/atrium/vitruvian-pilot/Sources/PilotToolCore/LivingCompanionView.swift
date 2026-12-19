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
import SwiftUI

/// Native 60 Hz Living Character Engine renderer in pure SwiftUI + Core Graphics.
/// Renders at 42x42 pt by default (scalable cleanly to any size for Companion Studio previews),
/// preserving Freefall's `(3, 3)` click hotspot via a crisp directional pointer pip.
public struct LivingCompanionView: View {
    public static let defaultCanvasSize: CGFloat = 42

    public let traits: LivingTraits
    public let palette: CompanionPalette
    public let state: BuddyState
    public var micLevel: Double = 0
    public var time: Double = 0
    public var breath: Double = 0
    public var burst: Double? = nil
    /// Gaze offset in points toward the pointer or flight target (automatically clamped to +/-2.5 pt X, +/-1.8 pt Y).
    public var gazeOffset: CGSize = .zero
    public var size: CGFloat = LivingCompanionView.defaultCanvasSize
    public var showPointerPip: Bool = true
    public var reduceMotion: Bool = Theme.Motion.reduce
    public var increaseContrast: Bool = Theme.Accessibility.increaseContrast

    public init(
        traits: LivingTraits,
        palette: CompanionPalette,
        state: BuddyState = .idle,
        micLevel: Double = 0,
        time: Double = 0,
        breath: Double = 0,
        burst: Double? = nil,
        gazeOffset: CGSize = .zero,
        size: CGFloat = LivingCompanionView.defaultCanvasSize,
        showPointerPip: Bool = true,
        reduceMotion: Bool = Theme.Motion.reduce,
        increaseContrast: Bool = Theme.Accessibility.increaseContrast
    ) {
        self.traits = traits
        self.palette = palette
        self.state = state
        self.micLevel = micLevel
        self.time = time
        self.breath = breath
        self.burst = burst
        self.gazeOffset = gazeOffset
        self.size = size
        self.showPointerPip = showPointerPip
        self.reduceMotion = reduceMotion
        self.increaseContrast = increaseContrast
    }

    public init(
        profile: CompanionProfile,
        state: BuddyState = .idle,
        micLevel: Double = 0,
        time: Double = 0,
        breath: Double = 0,
        burst: Double? = nil,
        gazeOffset: CGSize = .zero,
        size: CGFloat = LivingCompanionView.defaultCanvasSize,
        showPointerPip: Bool = true,
        reduceMotion: Bool = Theme.Motion.reduce,
        increaseContrast: Bool = Theme.Accessibility.increaseContrast
    ) {
        self.init(
            traits: profile.living ?? .default,
            palette: profile.palette,
            state: state,
            micLevel: micLevel,
            time: time,
            breath: breath,
            burst: burst,
            gazeOffset: gazeOffset,
            size: size,
            showPointerPip: showPointerPip,
            reduceMotion: reduceMotion,
            increaseContrast: increaseContrast
        )
    }

    public init(
        profile: CompanionProfile,
        context: CompanionRenderContext,
        size: CGFloat = LivingCompanionView.defaultCanvasSize,
        showPointerPip: Bool = true
    ) {
        self.init(
            traits: profile.living ?? .default,
            palette: profile.palette,
            state: context.state,
            micLevel: context.micLevel,
            time: context.time,
            breath: context.breath,
            burst: context.burst,
            gazeOffset: Self.gazeOffset(fromPointerDelta: context.pointerDelta),
            size: size,
            showPointerPip: showPointerPip,
            reduceMotion: context.reduceMotion,
            increaseContrast: context.increaseContrast
        )
    }

    /// Maps a screen-space pointer/target delta vector into a smooth eye gaze offset (`+/-2.4` X, `+/-1.7` Y).
    public static func gazeOffset(fromPointerDelta delta: CGSize) -> CGSize {
        let dist = hypot(delta.width, delta.height)
        guard dist > 1.0 else { return .zero }
        let strength = min(1.0, dist / 140.0)
        return CGSize(
            width: (delta.width / dist) * strength * 2.4,
            height: (delta.height / dist) * strength * 1.7
        )
    }

    public var body: some View {
        Canvas(opaque: false, colorMode: .nonLinear, rendersAsynchronously: false) { ctx, canvasSize in
            let s = min(canvasSize.width, canvasSize.height)
            let u = s / 42.0
            let renderer = LivingCharacterPainter(
                traits: traits,
                palette: palette,
                state: state,
                micLevel: micLevel,
                time: time,
                breath: reduceMotion ? 0 : breath,
                burst: burst,
                gazeOffset: gazeOffset,
                u: u,
                showPointerPip: showPointerPip,
                reduceMotion: reduceMotion,
                increaseContrast: increaseContrast
            )
            renderer.draw(in: &ctx)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }

    /// Computes periodic blink closure (`0` open ... `1` closed) from `time`.
    public static func blinkAmount(at time: Double, reduceMotion: Bool) -> Double {
        guard !reduceMotion else { return 0 }
        let period = 4.1
        let phase = time.truncatingRemainder(dividingBy: period)
        let normalized = phase < 0 ? phase + period : phase
        let blinkStart = 3.72
        let blinkDuration = 0.16
        guard normalized >= blinkStart, normalized <= blinkStart + blinkDuration else { return 0 }
        let t = (normalized - blinkStart) / blinkDuration
        return sin(t * .pi)
    }
}

/// Renders a custom 256x256 RGBA raster companion sprite at 42x42 pt (scalable) with
/// Pilot's `(3, 3)` directional pointer pip and all 8 living state animations & safety cues.
public struct ImageCompanionView: View {
    public let image: CGImage
    public let palette: CompanionPalette
    public let state: BuddyState
    public var micLevel: Double = 0
    public var time: Double = 0
    public var breath: Double = 0
    public var burst: Double? = nil
    public var size: CGFloat = LivingCompanionView.defaultCanvasSize
    public var showPointerPip: Bool = true
    public var reduceMotion: Bool = Theme.Motion.reduce
    public var increaseContrast: Bool = Theme.Accessibility.increaseContrast

    public init(
        image: CGImage,
        palette: CompanionPalette,
        state: BuddyState = .idle,
        micLevel: Double = 0,
        time: Double = 0,
        breath: Double = 0,
        burst: Double? = nil,
        size: CGFloat = LivingCompanionView.defaultCanvasSize,
        showPointerPip: Bool = true,
        reduceMotion: Bool = Theme.Motion.reduce,
        increaseContrast: Bool = Theme.Accessibility.increaseContrast
    ) {
        self.image = image
        self.palette = palette
        self.state = state
        self.micLevel = micLevel
        self.time = time
        self.breath = breath
        self.burst = burst
        self.size = size
        self.showPointerPip = showPointerPip
        self.reduceMotion = reduceMotion
        self.increaseContrast = increaseContrast
    }

    public init(
        nsImage: NSImage,
        palette: CompanionPalette,
        state: BuddyState = .idle,
        micLevel: Double = 0,
        time: Double = 0,
        breath: Double = 0,
        burst: Double? = nil,
        size: CGFloat = LivingCompanionView.defaultCanvasSize,
        showPointerPip: Bool = true,
        reduceMotion: Bool = Theme.Motion.reduce,
        increaseContrast: Bool = Theme.Accessibility.increaseContrast
    ) {
        let cg = nsImage.cgImage(forProposedRect: nil, context: nil, hints: nil) ?? Self.fallbackImage
        self.init(
            image: cg,
            palette: palette,
            state: state,
            micLevel: micLevel,
            time: time,
            breath: breath,
            burst: burst,
            size: size,
            showPointerPip: showPointerPip,
            reduceMotion: reduceMotion,
            increaseContrast: increaseContrast
        )
    }

    public init(
        image: CGImage,
        palette: CompanionPalette,
        context: CompanionRenderContext,
        size: CGFloat = LivingCompanionView.defaultCanvasSize,
        showPointerPip: Bool = true
    ) {
        self.init(
            image: image,
            palette: palette,
            state: context.state,
            micLevel: context.micLevel,
            time: context.time,
            breath: context.breath,
            burst: context.burst,
            size: size,
            showPointerPip: showPointerPip,
            reduceMotion: context.reduceMotion,
            increaseContrast: context.increaseContrast
        )
    }

    private static let fallbackImage: CGImage = {
        let cs = CGColorSpace(name: CGColorSpace.sRGB)!
        let ctx = CGContext(
            data: nil, width: 2, height: 2, bitsPerComponent: 8, bytesPerRow: 8, space: cs,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        )!
        return ctx.makeImage()!
    }()

    public var body: some View {
        let u = size / 42.0
        let shadowScale = CompanionScale.shadow(u)
        let activeBreath = reduceMotion ? 0 : breath
        let center = CGPoint(x: (showPointerPip ? 22.8 : 21.0) * u, y: (showPointerPip ? 23.0 : 21.0) * u)
        let spriteSpan = (showPointerPip ? 29.0 : 34.0) * u

        ZStack {
            // Back ambient glow, listening rings, done burst, safety halos.
            Canvas(opaque: false, colorMode: .nonLinear, rendersAsynchronously: false) { ctx, _ in
                CompanionStateEffects.drawBackAura(
                    in: &ctx, center: center, radius: 13.5 * u, u: u,
                    palette: palette, state: state, micLevel: micLevel,
                    time: time, burst: burst, reduceMotion: reduceMotion
                )
            }

            // Raster sprite with gentle 60 Hz breathing & subtle rim shadow.
            Image(decorative: image, scale: 2.0, orientation: .up)
                .interpolation(.high)
                .resizable()
                .scaledToFit()
                .frame(width: spriteSpan, height: spriteSpan)
                .shadow(
                    color: CompanionStateEffects.glowColor(for: state, palette: palette).opacity(increaseContrast ? 0.85 : 0.45),
                    radius: (increaseContrast ? 2.5 : 3.5) * shadowScale,
                    y: 1.5 * shadowScale
                )
                .scaleEffect(1 + 0.032 * activeBreath)
                .offset(y: -1.1 * activeBreath * u)
                .position(center)

            // Front overlays: thinking orbiting sparkles, safety badges, pointer pip.
            Canvas(opaque: false, colorMode: .nonLinear, rendersAsynchronously: false) { ctx, _ in
                CompanionStateEffects.drawFrontEffects(
                    in: &ctx, center: center, radius: 13.5 * u, u: u,
                    palette: palette, state: state, time: time,
                    burst: burst, reduceMotion: reduceMotion, increaseContrast: increaseContrast
                )
                if showPointerPip {
                    CompanionStateEffects.drawPointerPip(
                        in: &ctx, u: u, palette: palette, state: state, increaseContrast: increaseContrast
                    )
                }
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// Lightweight public trail sample used by `CompanionTrailRenderer` and visual tests.
public struct CompanionTrailPoint: Equatable, Sendable {
    public var point: CGPoint
    public var size: CGFloat
    public var alpha: Double

    public init(point: CGPoint, size: CGFloat, alpha: Double) {
        self.point = point
        self.size = size
        self.alpha = alpha
    }
}

/// Renders custom 60 Hz flight particle trails in a SwiftUI `GraphicsContext` for both Living and Image companions.
public enum CompanionTrailRenderer {
    public static func draw(
        in context: inout GraphicsContext,
        dots: [BuddyModel.TrailDot],
        origin: CGPoint = .zero,
        style: CompanionTrailStyle,
        palette: CompanionPalette,
        time: Double = 0
    ) {
        let points = dots.map { CompanionTrailPoint(point: $0.point, size: $0.size, alpha: $0.alpha) }
        draw(in: &context, points: points, origin: origin, style: style, palette: palette, time: time)
    }

    public static func draw(
        in context: inout GraphicsContext,
        points dots: [CompanionTrailPoint],
        origin: CGPoint = .zero,
        style: CompanionTrailStyle,
        palette: CompanionPalette,
        time: Double = 0
    ) {
        guard !dots.isEmpty else { return }
        let trailColor = palette.trailColor
        let accentColor = palette.accentColor
        let highlightColor = palette.highlightColor
        let localPoints = dots.map { CGPoint(x: $0.point.x - origin.x, y: $0.point.y - origin.y) }

        switch style {
        case .dots:
            for (i, dot) in dots.enumerated() {
                let p = localPoints[i]
                let r = max(1.2, dot.size / 2)
                let outer = Path(ellipseIn: CGRect(x: p.x - r * 1.25, y: p.y - r * 1.25, width: r * 2.5, height: r * 2.5))
                context.fill(outer, with: .color(trailColor.opacity(dot.alpha * 0.35)))
                let core = Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2))
                context.fill(core, with: .color(trailColor.opacity(dot.alpha)))
                let glint = Path(ellipseIn: CGRect(x: p.x - r * 0.45, y: p.y - r * 0.45, width: r * 0.9, height: r * 0.9))
                context.fill(glint, with: .color(highlightColor.opacity(dot.alpha * 0.7)))
            }

        case .sparkles:
            for (i, dot) in dots.enumerated() {
                let p = localPoints[i]
                let radius = max(2.2, dot.size * 0.82)
                let rotation = time * 2.2 + Double(i) * 0.65
                let star = CompanionGeometry.fourPointStar(center: p, outerRadius: radius, innerRadius: radius * 0.30, rotation: rotation)
                let tint = i.isMultiple(of: 2) ? accentColor : trailColor
                context.fill(star, with: .color(tint.opacity(dot.alpha)))
                let inner = CompanionGeometry.fourPointStar(center: p, outerRadius: radius * 0.55, innerRadius: radius * 0.18, rotation: rotation)
                context.fill(inner, with: .color(Color.white.opacity(dot.alpha * 0.85)))
            }

        case .bubbles:
            for (i, dot) in dots.enumerated() {
                let p = localPoints[i]
                let r = max(2.0, dot.size * 0.68)
                let rect = CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2)
                let circle = Path(ellipseIn: rect)
                context.fill(circle, with: .color(trailColor.opacity(dot.alpha * 0.24)))
                context.stroke(circle, with: .color(highlightColor.opacity(dot.alpha * 0.85)), lineWidth: max(0.8, r * 0.22))
                let sheen = Path(ellipseIn: CGRect(x: p.x - r * 0.52, y: p.y - r * 0.55, width: r * 0.42, height: r * 0.30))
                context.fill(sheen, with: .color(Color.white.opacity(dot.alpha * 0.9)))
            }

        case .embers:
            for (i, dot) in dots.enumerated() {
                let driftY = -CGFloat(1.0 - dot.alpha) * 4.0
                let wobbleX = CGFloat(sin(time * 8.0 + Double(i) * 1.3)) * 1.4
                let p = CGPoint(x: localPoints[i].x + wobbleX, y: localPoints[i].y + driftY)
                let r = max(1.6, dot.size * 0.65)
                var spark = Path()
                spark.move(to: CGPoint(x: p.x, y: p.y - r * 1.4))
                spark.addQuadCurve(to: CGPoint(x: p.x, y: p.y + r), control: CGPoint(x: p.x + r * 1.2, y: p.y + r * 0.2))
                spark.addQuadCurve(to: CGPoint(x: p.x, y: p.y - r * 1.4), control: CGPoint(x: p.x - r * 1.2, y: p.y + r * 0.2))
                spark.closeSubpath()
                context.fill(spark, with: .color(trailColor.opacity(dot.alpha * 0.85)))
                let core = Path(ellipseIn: CGRect(x: p.x - r * 0.45, y: p.y - r * 0.25, width: r * 0.9, height: r * 0.9))
                context.fill(core, with: .color(accentColor.opacity(dot.alpha)))
            }

        case .neon:
            if localPoints.count >= 2 {
                for i in 0..<(localPoints.count - 1) {
                    let a = localPoints[i]
                    let b = localPoints[i + 1]
                    let alpha = (dots[i].alpha + dots[i + 1].alpha) * 0.5
                    let width = max(1.5, (dots[i].size + dots[i + 1].size) * 0.36)
                    var seg = Path()
                    seg.move(to: a)
                    seg.addLine(to: b)
                    context.stroke(
                        seg,
                        with: .color(trailColor.opacity(alpha * 0.35)),
                        style: StrokeStyle(lineWidth: width * 2.4, lineCap: .round, lineJoin: .round)
                    )
                    context.stroke(
                        seg,
                        with: .color(trailColor.opacity(alpha * 0.9)),
                        style: StrokeStyle(lineWidth: width * 1.15, lineCap: .round, lineJoin: .round)
                    )
                    context.stroke(
                        seg,
                        with: .color(Color.white.opacity(alpha * 0.92)),
                        style: StrokeStyle(lineWidth: max(0.8, width * 0.45), lineCap: .round, lineJoin: .round)
                    )
                }
            } else if let first = localPoints.first, let d = dots.first {
                let r = max(2.0, d.size * 0.5)
                context.fill(Path(ellipseIn: CGRect(x: first.x - r, y: first.y - r, width: r * 2, height: r * 2)),
                             with: .color(trailColor.opacity(d.alpha)))
            }
        }
    }
}

/// Connects a `CompanionProfile` to `FreefallClient`'s `Brand` and `CompanionRendererRegistry`.
public enum CompanionOverlayBinder {
    /// Applies `profile` (and optional decoded `avatarImage` for `.image` mode) at `size` to Freefall's live overlay and brand name.
    /// Passing `.default` restores upstream Freefall's unmodified 28 pt orange droplet and default brand name.
    public static func apply(
        _ profile: CompanionProfile,
        avatarImage: CGImage? = nil,
        size: CompanionSize = .medium
    ) {
        let clean = profile.sanitized()
        guard clean.mode != .default else {
            Brand.setOverride(nil)
            CompanionRendererRegistry.reset()
            return
        }

        Brand.setOverride(clean.effectiveBrandName)
        let palette = clean.palette
        let trailStyle = clean.trailStyle
        let bodyPoints = size.points

        let bodyRenderer: CompanionRendererRegistry.BodyRenderer = { ctx in
            if clean.mode == .image, let avatarImage {
                return AnyView(ImageCompanionView(image: avatarImage, palette: palette, context: ctx, size: bodyPoints))
            }
            return AnyView(LivingCompanionView(profile: clean, context: ctx, size: bodyPoints))
        }

        let themeProvider: CompanionRendererRegistry.ThemeProvider = { state in
            let glow: Color?
            switch state {
            case .waiting, .paused, .error:
                // Let Freefall preserve its unconditional semantic amber/crimson glow.
                glow = nil
            case .done:
                glow = Theme.Palette.landed
            default:
                glow = palette.primaryColor
            }
            return CompanionOverlayTheme(
                glowColor: glow,
                trailColor: palette.trailColor,
                rippleColor: palette.accentColor,
                renderTrail: { ctx, dots, origin in
                    CompanionTrailRenderer.draw(
                        in: &ctx,
                        dots: dots,
                        origin: origin,
                        style: trailStyle,
                        palette: palette
                    )
                },
                bodySize: bodyPoints
            )
        }

        CompanionRendererRegistry.register(body: bodyRenderer, theme: themeProvider)
    }
}

/// Off-screen SwiftUI/Core Graphics preview renderer for Atrium `ImageBlock` previews (<40 KB) and visual tests.
@MainActor
public enum CompanionPreviewRenderer {
    /// Renders any SwiftUI view into a `CGImage` off-screen without requiring a visible window.
    public static func renderCGImage<V: View>(_ view: V, size: CGSize, scale: CGFloat = 2.0) -> CGImage? {
        let renderer = ImageRenderer(content: view.frame(width: size.width, height: size.height))
        renderer.scale = scale
        renderer.proposedSize = ProposedViewSize(size)
        return renderer.cgImage
    }

    /// Renders a `CompanionProfile` (`.default`, `.living`, or `.image`) to PNG data.
    public static func renderPNG(
        profile: CompanionProfile,
        avatarImage: CGImage? = nil,
        state: BuddyState = .idle,
        size: CGFloat = 128,
        scale: CGFloat = 2.0,
        showPointerPip: Bool = false
    ) -> Data? {
        guard let cg = renderCGImage(
            previewView(profile: profile, avatarImage: avatarImage, state: state, size: size, showPointerPip: showPointerPip),
            size: CGSize(width: size, height: size),
            scale: scale
        ) else { return nil }
        return CompanionImageCutout.encodePNG(cg)
    }

    /// Renders a compact `< 40 KB` `data:image/png;base64,...` preview URI ready for Atrium's `ImageBlock`.
    public static func renderPreviewDataURI(
        profile: CompanionProfile,
        avatarImage: CGImage? = nil,
        state: BuddyState = .idle,
        showPointerPip: Bool = false
    ) -> String? {
        guard let cg = renderCGImage(
            previewView(profile: profile, avatarImage: avatarImage, state: state, size: 128, showPointerPip: showPointerPip),
            size: CGSize(width: 128, height: 128),
            scale: 1.0
        ) else { return nil }
        return try? CompanionImageCutout.makeCompactPreview(from: cg, initialSize: 128).1
    }

    @ViewBuilder
    private static func previewView(
        profile: CompanionProfile,
        avatarImage: CGImage?,
        state: BuddyState,
        size: CGFloat,
        showPointerPip: Bool
    ) -> some View {
        switch profile.mode {
        case .default:
            let dropSize = size * 0.72
            DefaultDropPreviewView(state: state)
                .scaleEffect(dropSize / 28.0)
                .frame(width: size, height: size)
        case .living:
            LivingCompanionView(
                profile: profile,
                state: state,
                size: size,
                showPointerPip: showPointerPip,
                reduceMotion: true
            )
        case .image:
            if let avatarImage {
                ImageCompanionView(
                    image: avatarImage,
                    palette: profile.palette,
                    state: state,
                    size: size,
                    showPointerPip: showPointerPip,
                    reduceMotion: true
                )
            } else {
                LivingCompanionView(
                    profile: profile,
                    state: state,
                    size: size,
                    showPointerPip: showPointerPip,
                    reduceMotion: true
                )
            }
        }
    }
}

/// Renders upstream Freefall's unmodified orange droplet directly, completely independent of
/// `CompanionRendererRegistry`, so `.default` previews never inherit an active custom companion.
private struct DefaultDropPreviewView: View {
    let state: BuddyState

    private var glowColor: Color {
        switch state {
        case .waiting, .paused: return Theme.Palette.hold.opacity(0.45)
        case .error: return Theme.Palette.cutaway.opacity(0.4)
        case .working: return Theme.Palette.canopy.opacity(0.55)
        default: return Theme.Palette.canopy.opacity(0.40)
        }
    }

    var body: some View {
        ZStack {
            DropShape().fill(Theme.Gradient.body(for: state))
            Ellipse()
                .fill(.white.opacity(0.35))
                .frame(width: 9, height: 6)
                .rotationEffect(.degrees(-45))
                .position(x: 12.5, y: 12.5)
            if Theme.Accessibility.increaseContrast {
                DropShape().stroke(Theme.Palette.ink.opacity(0.6), lineWidth: 2.6)
            }
            DropShape().stroke(.white.opacity(0.95), lineWidth: 1.6)
            Group {
                switch state {
                case .paused, .waiting:
                    HStack(spacing: 2.2) {
                        RoundedRectangle(cornerRadius: 0.8).frame(width: 2.2, height: 7)
                        RoundedRectangle(cornerRadius: 0.8).frame(width: 2.2, height: 7)
                    }
                case .error:
                    Text("!").font(.system(size: 10, weight: .heavy))
                case .done:
                    Image(systemName: "checkmark").font(.system(size: 7.5, weight: .heavy))
                default:
                    EmptyView()
                }
            }
            .foregroundStyle(.white)
            .position(x: 16, y: 16)
        }
        .frame(width: 28, height: 28)
        .compositingGroup()
        .shadow(color: glowColor, radius: 6, y: 4)
        .accessibilityHidden(true)
    }
}

// MARK: - Core Graphics Living Character Painter

private struct LivingCharacterPainter {
    let traits: LivingTraits
    let palette: CompanionPalette
    let state: BuddyState
    let micLevel: Double
    let time: Double
    let breath: Double
    let burst: Double?
    let gazeOffset: CGSize
    let u: CGFloat
    let showPointerPip: Bool
    let reduceMotion: Bool
    let increaseContrast: Bool

    private var bodyCenter: CGPoint {
        let baseX: CGFloat = showPointerPip ? 22.6 : 21.0
        let baseY: CGFloat = showPointerPip ? 23.4 : 22.0
        let bobY = CGFloat(-1.05 * breath)
        return CGPoint(x: baseX * u, y: (baseY + bobY) * u)
    }

    private var primaryColor: Color { palette.primaryColor }
    private var highlightColor: Color { palette.highlightColor }
    private var shadowColor: Color { palette.shadowColor }
    private var accentColor: Color { palette.accentColor }
    private var trailColor: Color { palette.trailColor }

    private var clampedGaze: CGSize {
        let gx = min(2.5, max(-2.5, gazeOffset.width))
        let gy = min(1.8, max(-1.8, gazeOffset.height))
        return CGSize(width: gx * u, height: gy * u)
    }

    func draw(in ctx: inout GraphicsContext) {
        let c = bodyCenter

        // 1. Ambient aura, listening rings, done burst, waiting/error safety halos.
        CompanionStateEffects.drawBackAura(
            in: &ctx, center: c, radius: 13.0 * u, u: u,
            palette: palette, state: state, micLevel: micLevel,
            time: time, burst: burst, reduceMotion: reduceMotion
        )

        // Apply subtle breathing squash-stretch and working eager lean to the character layers.
        var bodyCtx = ctx
        let scaleX = 1.0 + 0.025 * breath
        let scaleY = 1.0 + 0.038 * breath
        let workingLean: Double = (state == .working && !reduceMotion) ? -4.5 : 0.0

        bodyCtx.translateBy(x: c.x, y: c.y)
        if workingLean != 0 {
            bodyCtx.rotate(by: .degrees(workingLean))
        }
        bodyCtx.scaleBy(x: scaleX, y: scaleY)
        bodyCtx.translateBy(x: -c.x, y: -c.y)

        // 2. Back flair layers (wings, cape, flame, back half of cyberRings).
        drawBackFlair(in: &bodyCtx, center: c)

        // 3. Back silhouette appendages (curled tails, owl talons, robot ear knobs).
        drawBackAppendages(in: &bodyCtx, center: c)

        // 4. Sculpted body with 3D radial gradient, anatomy details, rim bounce light, thinking shimmer, specular gloss, crisp outline.
        let silhouettePath = makeSilhouettePath(center: c)
        drawBodyShading(in: &bodyCtx, path: silhouettePath, center: c)

        // 5. Face (blush, expressive eyes with catchlights/blinking/gaze, mouth, glasses).
        let faceCenter = faceAnchor(relativeTo: c)
        if traits.flair == .blush {
            drawBlush(in: &bodyCtx, faceCenter: faceCenter)
        }
        drawEyes(in: &bodyCtx, faceCenter: faceCenter)
        drawMouth(in: &bodyCtx, faceCenter: faceCenter)
        if traits.flair == .glasses {
            drawGlasses(in: &bodyCtx, faceCenter: faceCenter)
        }

        // 6. Front flair (scarf, front cyberRing arc, floating sparkles).
        drawFrontFlair(in: &bodyCtx, center: c)

        // 7. Layered headgear anchored precisely to this silhouette's crown.
        let crown = headgearAnchor(relativeTo: c)
        drawHeadgear(in: &bodyCtx, crown: crown, center: c)

        // 8. Front state overlays (thinking orbiting sparkles, waiting/paused amber pause badge, error crimson '!' badge).
        CompanionStateEffects.drawFrontEffects(
            in: &ctx, center: c, radius: 13.0 * u, u: u,
            palette: palette, state: state, time: time,
            burst: burst, reduceMotion: reduceMotion, increaseContrast: increaseContrast
        )

        // 9. Crisp directional pointer pip anchored strictly at (3, 3).
        if showPointerPip {
            CompanionStateEffects.drawPointerPip(
                in: &ctx, u: u, palette: palette, state: state, increaseContrast: increaseContrast
            )
        }
    }

    // MARK: - Anchor Points per Silhouette

    private func faceAnchor(relativeTo c: CGPoint) -> CGPoint {
        switch traits.silhouette {
        case .plush: return CGPoint(x: c.x, y: c.y - 0.5 * u)
        case .orb: return CGPoint(x: c.x, y: c.y + 0.1 * u)
        case .drop: return CGPoint(x: c.x + 0.5 * u, y: c.y + 1.4 * u)
        case .cat: return CGPoint(x: c.x, y: c.y + 1.1 * u)
        case .fox: return CGPoint(x: c.x, y: c.y + 1.1 * u)
        case .owl: return CGPoint(x: c.x, y: c.y - 0.4 * u)
        case .robot: return CGPoint(x: c.x, y: c.y - 0.5 * u)
        case .ghost: return CGPoint(x: c.x, y: c.y - 1.3 * u)
        case .dragon: return CGPoint(x: c.x, y: c.y - 0.3 * u)
        case .star: return CGPoint(x: c.x, y: c.y + 0.5 * u)
        }
    }

    private func headgearAnchor(relativeTo c: CGPoint) -> CGPoint {
        switch traits.silhouette {
        case .plush: return CGPoint(x: c.x, y: c.y - 10.6 * u)
        case .orb: return CGPoint(x: c.x, y: c.y - 11.1 * u)
        case .drop: return CGPoint(x: c.x + 0.6 * u, y: c.y - 9.8 * u)
        case .cat: return CGPoint(x: c.x, y: c.y - 9.4 * u)
        case .fox: return CGPoint(x: c.x, y: c.y - 9.1 * u)
        case .owl: return CGPoint(x: c.x, y: c.y - 10.2 * u)
        case .robot: return CGPoint(x: c.x, y: c.y - 10.6 * u)
        case .ghost: return CGPoint(x: c.x, y: c.y - 11.2 * u)
        case .dragon: return CGPoint(x: c.x, y: c.y - 10.1 * u)
        case .star: return CGPoint(x: c.x, y: c.y - 11.4 * u)
        }
    }

    // MARK: - 10 Sculpted Silhouettes

    private func p(_ c: CGPoint, _ dx: CGFloat, _ dy: CGFloat) -> CGPoint {
        CGPoint(x: c.x + dx * u, y: c.y + dy * u)
    }

    private func makeSilhouettePath(center c: CGPoint) -> Path {
        var path = Path()
        switch traits.silhouette {
        case .plush:
            // Rotund pear-squircle mascot inspired by Meta Muse's Jolly.
            path.move(to: p(c, 0, -10.8))
            path.addCurve(to: p(c, 11.6, 1.5), control1: p(c, 7.6, -10.8), control2: p(c, 11.8, -5.2))
            path.addCurve(to: p(c, 0, 11.0), control1: p(c, 11.4, 8.2), control2: p(c, 6.8, 11.0))
            path.addCurve(to: p(c, -11.6, 1.5), control1: p(c, -6.8, 11.0), control2: p(c, -11.4, 8.2))
            path.addCurve(to: p(c, 0, -10.8), control1: p(c, -11.8, -5.2), control2: p(c, -7.6, -10.8))
            path.closeSubpath()

        case .orb:
            let r = 11.1 * u
            path.addEllipse(in: CGRect(x: c.x - r, y: c.y - r, width: r * 2, height: r * 2))

        case .drop:
            // Lush sculpted droplet pointing gently toward the top-left pointer pip.
            path.move(to: p(c, -9.2, -10.8))
            path.addCurve(to: p(c, 11.2, 0.2), control1: p(c, 1.2, -10.6), control2: p(c, 10.6, -6.6))
            path.addCurve(to: p(c, 0.5, 11.2), control1: p(c, 11.8, 7.2), control2: p(c, 7.0, 11.2))
            path.addCurve(to: p(c, -10.6, 1.2), control1: p(c, -6.2, 11.2), control2: p(c, -10.6, 7.2))
            path.addCurve(to: p(c, -9.2, -10.8), control1: p(c, -10.6, -3.5), control2: p(c, -10.4, -7.4))
            path.closeSubpath()

        case .cat:
            // Plump round chibi neko with perky pointed ears integrated smoothly into the skull.
            path.move(to: p(c, -4.5, -9.0))
            path.addQuadCurve(to: p(c, 4.5, -9.0), control: p(c, 0, -10.2))
            // Right ear
            path.addCurve(to: p(c, 9.2, -13.4), control1: p(c, 6.2, -11.2), control2: p(c, 7.8, -13.2))
            path.addCurve(to: p(c, 10.8, -4.4), control1: p(c, 10.9, -13.6), control2: p(c, 11.4, -8.5))
            // Right cheek & body
            path.addCurve(to: p(c, 11.4, 2.4), control1: p(c, 11.8, -2.0), control2: p(c, 12.0, 0.4))
            path.addCurve(to: p(c, 0, 11.0), control1: p(c, 10.8, 8.2), control2: p(c, 6.4, 11.0))
            // Left body & cheek
            path.addCurve(to: p(c, -11.4, 2.4), control1: p(c, -6.4, 11.0), control2: p(c, -10.8, 8.2))
            path.addCurve(to: p(c, -10.8, -4.4), control1: p(c, -12.0, 0.4), control2: p(c, -11.8, -2.0))
            // Left ear
            path.addCurve(to: p(c, -9.2, -13.4), control1: p(c, -11.4, -8.5), control2: p(c, -10.9, -13.6))
            path.addCurve(to: p(c, -4.5, -9.0), control1: p(c, -7.8, -13.2), control2: p(c, -6.2, -11.2))
            path.closeSubpath()

        case .fox:
            // Alert tall fox ears + fluffy swept cheek tufts + tapered chin.
            path.move(to: p(c, -4.0, -8.6))
            path.addQuadCurve(to: p(c, 4.0, -8.6), control: p(c, 0, -9.6))
            // Tall right fox ear
            path.addCurve(to: p(c, 9.8, -14.5), control1: p(c, 5.8, -11.8), control2: p(c, 8.2, -14.4))
            path.addCurve(to: p(c, 10.5, -4.2), control1: p(c, 11.4, -14.6), control2: p(c, 11.5, -8.4))
            // Right cheek fluff tuft
            path.addCurve(to: p(c, 12.6, 2.2), control1: p(c, 11.8, -1.6), control2: p(c, 13.0, 0.4))
            path.addCurve(to: p(c, 9.8, 5.8), control1: p(c, 12.3, 4.2), control2: p(c, 11.0, 4.8))
            // Chin
            path.addCurve(to: p(c, 0, 10.8), control1: p(c, 7.6, 9.2), control2: p(c, 3.8, 10.8))
            path.addCurve(to: p(c, -9.8, 5.8), control1: p(c, -3.8, 10.8), control2: p(c, -7.6, 9.2))
            // Left cheek fluff tuft
            path.addCurve(to: p(c, -12.6, 2.2), control1: p(c, -11.0, 4.8), control2: p(c, -12.3, 4.2))
            path.addCurve(to: p(c, -10.5, -4.2), control1: p(c, -13.0, 0.4), control2: p(c, -11.8, -1.6))
            // Tall left fox ear
            path.addCurve(to: p(c, -9.8, -14.5), control1: p(c, -11.5, -8.4), control2: p(c, -11.4, -14.6))
            path.addCurve(to: p(c, -4.0, -8.6), control1: p(c, -8.2, -14.4), control2: p(c, -5.8, -11.8))
            path.closeSubpath()

        case .owl:
            // Plump owl oval with signature angled feathery ear tufts.
            path.move(to: p(c, -4.6, -9.8))
            path.addQuadCurve(to: p(c, 4.6, -9.8), control: p(c, 0, -10.8))
            // Right ear tuft
            path.addQuadCurve(to: p(c, 9.8, -12.4), control: p(c, 7.6, -11.8))
            path.addQuadCurve(to: p(c, 10.0, -6.4), control: p(c, 10.8, -9.4))
            // Plump feathered torso
            path.addCurve(to: p(c, 11.2, 2.2), control1: p(c, 11.5, -3.5), control2: p(c, 11.8, -0.5))
            path.addCurve(to: p(c, 0, 11.2), control1: p(c, 10.4, 8.6), control2: p(c, 6.2, 11.2))
            path.addCurve(to: p(c, -11.2, 2.2), control1: p(c, -6.2, 11.2), control2: p(c, -10.4, 8.6))
            path.addCurve(to: p(c, -10.0, -6.4), control1: p(c, -11.8, -0.5), control2: p(c, -11.5, -3.5))
            // Left ear tuft
            path.addQuadCurve(to: p(c, -9.8, -12.4), control: p(c, -10.8, -9.4))
            path.addQuadCurve(to: p(c, -4.6, -9.8), control: p(c, -7.6, -11.8))
            path.closeSubpath()

        case .robot:
            let rect = CGRect(x: c.x - 11.2 * u, y: c.y - 10.4 * u, width: 22.4 * u, height: 20.8 * u)
            path.addRoundedRect(in: rect, cornerSize: CGSize(width: 6.4 * u, height: 6.4 * u), style: .continuous)

        case .ghost:
            // Smooth domed floating chibi spirit with 3-wave scalloped hem that gently undulates.
            let w1 = reduceMotion ? 0 : CGFloat(sin(time * 3.6)) * 0.9
            let w2 = reduceMotion ? 0 : CGFloat(sin(time * 3.6 + 1.9)) * 0.9
            let w3 = reduceMotion ? 0 : CGFloat(sin(time * 3.6 + 3.8)) * 0.9
            path.move(to: p(c, 0, -11.2))
            path.addCurve(to: p(c, 10.8, -0.8), control1: p(c, 6.6, -11.2), control2: p(c, 10.8, -6.8))
            path.addCurve(to: p(c, 10.6, 9.6 + w3), control1: p(c, 10.8, 3.6), control2: p(c, 11.4, 7.4))
            // Three scalloped floating waves along bottom
            path.addQuadCurve(to: p(c, 5.2, 10.2 + w2), control: p(c, 8.0, 12.2 + w3))
            path.addQuadCurve(to: p(c, 0, 10.8 + w1), control: p(c, 2.6, 8.2 + w2))
            path.addQuadCurve(to: p(c, -5.2, 10.2 + w2), control: p(c, -2.6, 8.2 + w2))
            path.addQuadCurve(to: p(c, -10.6, 9.6 + w3), control: p(c, -8.0, 12.2 + w3))
            path.addCurve(to: p(c, -10.8, -0.8), control1: p(c, -11.4, 7.4), control2: p(c, -10.8, 3.6))
            path.addCurve(to: p(c, 0, -11.2), control1: p(c, -10.8, -6.8), control2: p(c, -6.6, -11.2))
            path.closeSubpath()

        case .dragon:
            // Cute rounded chibi dragon silhouette with swept cheek fins.
            path.move(to: p(c, 0, -10.2))
            path.addCurve(to: p(c, 9.5, -5.6), control1: p(c, 5.2, -10.2), control2: p(c, 8.4, -8.4))
            // Right cheek fin
            path.addQuadCurve(to: p(c, 13.0, -5.4), control: p(c, 11.6, -6.6))
            path.addQuadCurve(to: p(c, 10.8, -1.6), control: p(c, 12.2, -3.2))
            // Snout / cheeks / belly
            path.addCurve(to: p(c, 11.2, 3.6), control1: p(c, 11.6, 0.2), control2: p(c, 11.8, 1.8))
            path.addCurve(to: p(c, 0, 11.0), control1: p(c, 10.4, 8.8), control2: p(c, 6.2, 11.0))
            path.addCurve(to: p(c, -11.2, 3.6), control1: p(c, -6.2, 11.0), control2: p(c, -10.4, 8.8))
            path.addCurve(to: p(c, -10.8, -1.6), control1: p(c, -11.8, 1.8), control2: p(c, -11.6, 0.2))
            // Left cheek fin
            path.addQuadCurve(to: p(c, -13.0, -5.4), control: p(c, -12.2, -3.2))
            path.addQuadCurve(to: p(c, -9.5, -5.6), control: p(c, -11.6, -6.6))
            path.addCurve(to: p(c, 0, -10.2), control1: p(c, -8.4, -8.4), control2: p(c, -5.2, -10.2))
            path.closeSubpath()

        case .star:
            // Puffy 5-point chibi Luma star with softly curved points and clear star silhouette.
            path = CompanionGeometry.puffyFivePointStar(center: c, outerRadius: 13.4 * u, innerRadius: 6.7 * u)
        }
        return path
    }

    // MARK: - Back Appendages (Tails, Robot Bolts, Owl Talons)

    private func drawBackAppendages(in ctx: inout GraphicsContext, center c: CGPoint) {
        let sway = reduceMotion ? 0 : CGFloat(sin(time * 2.8)) * 1.2
        switch traits.silhouette {
        case .cat:
            // Curled cat tail peeking on lower-right.
            var tail = Path()
            tail.move(to: p(c, 8.2, 7.6))
            tail.addCurve(to: p(c, 14.2 + sway * 0.4, 0.8 + sway * 0.3),
                          control1: p(c, 13.5, 8.0),
                          control2: p(c, 15.8, 4.2))
            ctx.stroke(tail, with: .color(Color.white.opacity(0.9)), style: StrokeStyle(lineWidth: 4.0 * u, lineCap: .round))
            ctx.stroke(tail, with: .color(shadowColor), style: StrokeStyle(lineWidth: 2.8 * u, lineCap: .round))
            ctx.stroke(tail, with: .color(primaryColor), style: StrokeStyle(lineWidth: 2.1 * u, lineCap: .round))

        case .fox:
            // Fluffy curved fox tail with creamy highlight tip.
            var tail = Path()
            tail.move(to: p(c, 7.8, 7.8))
            tail.addCurve(to: p(c, 14.8 + sway * 0.45, -0.4 + sway * 0.3),
                          control1: p(c, 14.0, 8.6),
                          control2: p(c, 16.5, 4.4))
            ctx.stroke(tail, with: .color(Color.white.opacity(0.9)), style: StrokeStyle(lineWidth: 5.0 * u, lineCap: .round))
            ctx.stroke(tail, with: .color(primaryColor), style: StrokeStyle(lineWidth: 3.6 * u, lineCap: .round))
            let tip = Path(ellipseIn: CGRect(x: c.x + (13.0 + sway * 0.45) * u, y: c.y + (-2.4 + sway * 0.3) * u, width: 3.6 * u, height: 3.6 * u))
            ctx.fill(tip, with: .color(highlightColor.opacity(0.95)))

        case .dragon:
            // Curved baby dragon tail with spade tip.
            var tail = Path()
            tail.move(to: p(c, 8.2, 7.6))
            tail.addCurve(to: p(c, 14.4 + sway * 0.4, 1.4 + sway * 0.25),
                          control1: p(c, 13.4, 8.2),
                          control2: p(c, 15.4, 4.6))
            ctx.stroke(tail, with: .color(Color.white.opacity(0.88)), style: StrokeStyle(lineWidth: 3.6 * u, lineCap: .round))
            ctx.stroke(tail, with: .color(primaryColor), style: StrokeStyle(lineWidth: 2.3 * u, lineCap: .round))
            let tx = c.x + (14.6 + sway * 0.4) * u
            let ty = c.y + (1.0 + sway * 0.25) * u
            var spade = Path()
            spade.move(to: CGPoint(x: tx + 2.6 * u, y: ty - 2.0 * u))
            spade.addLine(to: CGPoint(x: tx + 1.6 * u, y: ty + 1.6 * u))
            spade.addLine(to: CGPoint(x: tx - 1.6 * u, y: ty + 0.8 * u))
            spade.addLine(to: CGPoint(x: tx - 0.8 * u, y: ty - 1.8 * u))
            spade.closeSubpath()
            ctx.fill(spade, with: .color(accentColor))

        case .robot:
            // Rounded side ear-bolts with glowing LED cores.
            for sign in [-1.0, 1.0] {
                let bx = c.x + CGFloat(sign) * 11.6 * u
                let bolt = Path(roundedRect: CGRect(x: bx - 1.8 * u, y: c.y - 3.6 * u, width: 3.6 * u, height: 6.4 * u),
                                cornerRadius: 1.4 * u)
                ctx.fill(bolt, with: .color(shadowColor))
                ctx.stroke(bolt, with: .color(Color.white.opacity(0.85)), lineWidth: 0.9 * u)
                let led = Path(ellipseIn: CGRect(x: bx - 0.9 * u, y: c.y - 1.3 * u, width: 1.8 * u, height: 1.8 * u))
                ctx.fill(led, with: .color(accentColor))
            }

        case .owl:
            // Cute tiny golden owl feet peeking underneath.
            for dx in [-3.4, 3.4] as [CGFloat] {
                let foot = Path(roundedRect: CGRect(x: c.x + (dx - 1.8) * u, y: c.y + 10.0 * u, width: 3.6 * u, height: 2.2 * u),
                                cornerRadius: 1.0 * u)
                ctx.fill(foot, with: .color(Color(red: 0.95, green: 0.68, blue: 0.16)))
                ctx.stroke(foot, with: .color(Color.white.opacity(0.8)), lineWidth: 0.6 * u)
            }

        default:
            break
        }
    }

    // MARK: - 3D Studio Body Shading & Anatomy Details

    private func drawBodyShading(in ctx: inout GraphicsContext, path: Path, center c: CGPoint) {
        let shadowScale = CompanionScale.shadow(u)
        let rimScale = CompanionScale.stroke(u)

        // Subtle grounded drop shadow beneath silhouette.
        ctx.drawLayer { shadowLayer in
            shadowLayer.addFilter(.shadow(color: shadowColor.opacity(0.38), radius: 2.6 * shadowScale, x: 0, y: 1.8 * shadowScale))
            shadowLayer.fill(path, with: .color(primaryColor))
        }

        // Rich off-center 3D radial gradient (top-left studio key light).
        let lightOrigin = CGPoint(x: c.x - 4.2 * u, y: c.y - 5.2 * u)
        let bodyGradient = Gradient(stops: [
            .init(color: highlightColor, location: 0.0),
            .init(color: primaryColor, location: 0.48),
            .init(color: shadowColor, location: 1.0),
        ])
        ctx.fill(
            path,
            with: .radialGradient(bodyGradient, center: lightOrigin, startRadius: 0.8 * u, endRadius: 18.5 * u)
        )

        // Clipped interior details: anatomy patches, bottom-right rim light, thinking shimmer, top-left specular gloss.
        ctx.drawLayer { inner in
            inner.clip(to: path)

            drawSilhouetteInteriorDetails(in: &inner, center: c)

            // Bottom-right rim bounce light for 3D depth.
            let rimCenter = CGPoint(x: c.x + 6.5 * u, y: c.y + 7.5 * u)
            let rimGrad = Gradient(colors: [accentColor.opacity(0.35), highlightColor.opacity(0.18), .clear])
            inner.fill(
                Path(ellipseIn: CGRect(x: c.x - 14 * u, y: c.y - 14 * u, width: 28 * u, height: 28 * u)),
                with: .radialGradient(rimGrad, center: rimCenter, startRadius: 1 * u, endRadius: 11 * u)
            )

            // Diagonal shimmer band while thinking.
            if state == .thinking {
                let phase = reduceMotion ? 0.5 : (time.truncatingRemainder(dividingBy: 1.15) / 1.15)
                let sweepX = c.x + CGFloat(-20 + 40 * phase) * u
                var shimmerCtx = inner
                shimmerCtx.translateBy(x: sweepX, y: c.y)
                shimmerCtx.rotate(by: .degrees(24))
                let bandRect = CGRect(x: -5.5 * u, y: -18 * u, width: 11 * u, height: 36 * u)
                let bandGrad = Gradient(colors: [.clear, Color.white.opacity(0.55), highlightColor.opacity(0.45), .clear])
                shimmerCtx.fill(
                    Path(bandRect),
                    with: .linearGradient(bandGrad, startPoint: CGPoint(x: bandRect.minX, y: 0), endPoint: CGPoint(x: bandRect.maxX, y: 0))
                )
            }

            // Crisp soft top-left studio specular gloss pill.
            var glossCtx = inner
            let glossPos = CGPoint(x: c.x - 4.4 * u, y: c.y - 6.0 * u)
            glossCtx.translateBy(x: glossPos.x, y: glossPos.y)
            glossCtx.rotate(by: .degrees(-32))
            let glossRect = CGRect(x: -4.2 * u, y: -2.1 * u, width: 8.4 * u, height: 4.2 * u)
            let glossGrad = Gradient(colors: [Color.white.opacity(0.48), Color.white.opacity(0.06)])
            glossCtx.fill(
                Path(ellipseIn: glossRect),
                with: .linearGradient(glossGrad, startPoint: CGPoint(x: 0, y: glossRect.minY), endPoint: CGPoint(x: 0, y: glossRect.maxY))
            )

            // Subtle inner dark vignette edge for tactile plushness.
            inner.stroke(path, with: .color(shadowColor.opacity(0.32)), lineWidth: 2.2 * rimScale)
        }

        // Crisp high-legibility sticker rim outline (honors Increase Contrast).
        if increaseContrast {
            ctx.stroke(path, with: .color(Theme.Palette.ink.opacity(0.85)), style: StrokeStyle(lineWidth: 2.6 * rimScale, lineJoin: .round))
        } else {
            ctx.stroke(path, with: .color(shadowColor.opacity(0.42)), style: StrokeStyle(lineWidth: 1.9 * rimScale, lineJoin: .round))
        }
        ctx.stroke(path, with: .color(Color.white.opacity(0.92)), style: StrokeStyle(lineWidth: 1.2 * rimScale, lineJoin: .round))
    }

    private func drawSilhouetteInteriorDetails(in ctx: inout GraphicsContext, center c: CGPoint) {
        switch traits.silhouette {
        case .plush:
            // Soft warm belly patch + adorable stubby paws.
            let belly = Path(ellipseIn: CGRect(x: c.x - 6.8 * u, y: c.y + 1.2 * u, width: 13.6 * u, height: 9.2 * u))
            ctx.fill(belly, with: .color(highlightColor.opacity(0.34)))
            let pawBounce = CGFloat(breath) * 0.6
            for sign in [-1.0, 1.0] {
                let paw = Path(ellipseIn: CGRect(
                    x: c.x + (CGFloat(sign) * 7.8 - 2.3) * u,
                    y: c.y + (3.2 - pawBounce) * u,
                    width: 4.6 * u,
                    height: 3.4 * u
                ))
                ctx.fill(paw, with: .color(highlightColor.opacity(0.30)))
            }

        case .orb:
            // Luminous inner equatorial aurora ribbon.
            var ring = Path()
            ring.addEllipse(in: CGRect(x: c.x - 10.5 * u, y: c.y - 2.4 * u, width: 21.0 * u, height: 5.4 * u))
            var rCtx = ctx
            rCtx.translateBy(x: c.x, y: c.y)
            rCtx.rotate(by: .degrees(-14))
            rCtx.translateBy(x: -c.x, y: -c.y)
            rCtx.stroke(ring, with: .color(highlightColor.opacity(0.42)), lineWidth: 1.4 * u)

        case .drop:
            // Liquid translucent highlight crescent along bottom-right curve.
            var crescent = Path()
            crescent.addArc(center: CGPoint(x: c.x + 0.5 * u, y: c.y + 1.2 * u),
                            radius: 7.4 * u, startAngle: .degrees(18), endAngle: .degrees(102), clockwise: false)
            ctx.stroke(crescent, with: .color(Color.white.opacity(0.34)), style: StrokeStyle(lineWidth: 1.8 * u, lineCap: .round))

        case .cat:
            // Soft inner ear triangles.
            for sign in [-1.0, 1.0] {
                let s = CGFloat(sign)
                var ear = Path()
                ear.move(to: p(c, s * 5.6, -8.5))
                ear.addLine(to: p(c, s * 8.9, -11.8))
                ear.addLine(to: p(c, s * 9.5, -5.8))
                ear.closeSubpath()
                ctx.fill(ear, with: .color(accentColor.opacity(0.45)))
                ctx.fill(ear, with: .color(Color.white.opacity(0.32)))
            }
            // Delicate cheek whiskers.
            for sign in [-1.0, 1.0] {
                let s = CGFloat(sign)
                for dy in [1.2, 3.0] as [CGFloat] {
                    var w = Path()
                    w.move(to: p(c, s * 6.4, dy))
                    w.addLine(to: p(c, s * 10.2, dy + (dy > 2 ? 0.8 : -0.4)))
                    ctx.stroke(w, with: .color(shadowColor.opacity(0.48)), style: StrokeStyle(lineWidth: 0.7 * u, lineCap: .round))
                }
            }

        case .fox:
            // Dark ear tips + creamy inner ears + iconic cream fox cheek/muzzle mask!
            for sign in [-1.0, 1.0] {
                let s = CGFloat(sign)
                var tip = Path()
                tip.move(to: p(c, s * 6.6, -11.5))
                tip.addLine(to: p(c, s * 10.2, -14.8))
                tip.addLine(to: p(c, s * 11.2, -9.8))
                tip.closeSubpath()
                ctx.fill(tip, with: .color(shadowColor.opacity(0.88)))

                var innerEar = Path()
                innerEar.move(to: p(c, s * 5.4, -8.0))
                innerEar.addLine(to: p(c, s * 8.8, -11.8))
                innerEar.addLine(to: p(c, s * 9.2, -5.4))
                innerEar.closeSubpath()
                ctx.fill(innerEar, with: .color(Color.white.opacity(0.55)))
            }
            // Creamy fox lower cheek mask curving up under the eyes.
            var mask = Path()
            mask.move(to: p(c, -12.6, 1.8))
            mask.addQuadCurve(to: p(c, -4.4, 2.2), control: p(c, -8.5, 0.2))
            mask.addQuadCurve(to: p(c, 0, 5.2), control: p(c, -2.0, 4.0))
            mask.addQuadCurve(to: p(c, 4.4, 2.2), control: p(c, 2.0, 4.0))
            mask.addQuadCurve(to: p(c, 12.6, 1.8), control: p(c, 8.5, 0.2))
            mask.addLine(to: p(c, 12.6, 12.0))
            mask.addLine(to: p(c, -12.6, 12.0))
            mask.closeSubpath()
            ctx.fill(mask, with: .color(Color.white.opacity(0.68)))
            ctx.fill(mask, with: .color(highlightColor.opacity(0.35)))

        case .owl:
            // Heart-shaped lighter owl facial disc behind both eyes.
            var disc = Path()
            disc.addEllipse(in: CGRect(x: c.x - 8.4 * u, y: c.y - 6.8 * u, width: 9.6 * u, height: 9.2 * u))
            disc.addEllipse(in: CGRect(x: c.x - 1.2 * u, y: c.y - 6.8 * u, width: 9.6 * u, height: 9.2 * u))
            ctx.fill(disc, with: .color(highlightColor.opacity(0.46)))
            ctx.fill(disc, with: .color(Color.white.opacity(0.18)))

            // Soft belly oval with delicate scalloped feather arcs.
            let belly = Path(ellipseIn: CGRect(x: c.x - 6.8 * u, y: c.y + 2.2 * u, width: 13.6 * u, height: 8.6 * u))
            ctx.fill(belly, with: .color(highlightColor.opacity(0.28)))
            for row in 0..<2 {
                let y = c.y + CGFloat(5.2 + Double(row) * 2.4) * u
                let count = row == 0 ? 3 : 2
                let startX = c.x - CGFloat(count - 1) * 1.9 * u
                for i in 0..<count {
                    let fx = startX + CGFloat(i) * 3.8 * u
                    var arc = Path()
                    arc.addArc(center: CGPoint(x: fx, y: y - 0.8 * u), radius: 1.5 * u,
                               startAngle: .degrees(20), endAngle: .degrees(160), clockwise: false)
                    ctx.stroke(arc, with: .color(shadowColor.opacity(0.38)), style: StrokeStyle(lineWidth: 0.8 * u, lineCap: .round))
                }
            }

        case .robot:
            // Subtle glossy chassis bevel line + forehead indicator pip.
            let bezel = Path(roundedRect: CGRect(x: c.x - 8.6 * u, y: c.y - 6.4 * u, width: 17.2 * u, height: 11.4 * u),
                             cornerRadius: 4.0 * u)
            if traits.eyes == .visor {
                ctx.fill(bezel, with: .color(Color(red: 0.06, green: 0.09, blue: 0.14)))
                ctx.stroke(bezel, with: .color(highlightColor.opacity(0.55)), lineWidth: 0.8 * u)
                // Glass screen reflection across visor
                var streak = Path()
                streak.move(to: CGPoint(x: c.x - 6.4 * u, y: c.y - 5.6 * u))
                streak.addLine(to: CGPoint(x: c.x - 2.2 * u, y: c.y - 5.6 * u))
                streak.addLine(to: CGPoint(x: c.x - 5.2 * u, y: c.y + 3.2 * u))
                streak.addLine(to: CGPoint(x: c.x - 7.8 * u, y: c.y + 3.2 * u))
                streak.closeSubpath()
                ctx.fill(streak, with: .color(Color.white.opacity(0.11)))
            } else {
                ctx.stroke(bezel, with: .color(Color.white.opacity(0.28)), lineWidth: 0.8 * u)
            }
            // Chest power pip.
            let pip = Path(ellipseIn: CGRect(x: c.x - 1.3 * u, y: c.y + 6.4 * u, width: 2.6 * u, height: 2.0 * u))
            ctx.fill(pip, with: .color(accentColor))

        case .ghost:
            // Soft misty bottom glow + tiny floating chibi arms.
            let mistGrad = Gradient(colors: [.clear, Color.white.opacity(0.32)])
            ctx.fill(
                Path(CGRect(x: c.x - 12 * u, y: c.y + 2 * u, width: 24 * u, height: 11 * u)),
                with: .linearGradient(mistGrad, startPoint: CGPoint(x: c.x, y: c.y + 2 * u), endPoint: CGPoint(x: c.x, y: c.y + 12 * u))
            )
            for sign in [-1.0, 1.0] {
                let s = CGFloat(sign)
                var arm = Path()
                arm.addArc(center: CGPoint(x: c.x + s * 6.4 * u, y: c.y + 2.4 * u),
                           radius: 2.3 * u,
                           startAngle: .degrees(sign < 0 ? -40 : 120),
                           endAngle: .degrees(sign < 0 ? 70 : 220),
                           clockwise: false)
                ctx.stroke(arm, with: .color(shadowColor.opacity(0.32)), style: StrokeStyle(lineWidth: 1.2 * u, lineCap: .round))
            }

        case .dragon:
            // Soft horizontal ribbed dragon belly plates.
            let belly = Path(ellipseIn: CGRect(x: c.x - 6.4 * u, y: c.y + 2.6 * u, width: 12.8 * u, height: 8.6 * u))
            ctx.fill(belly, with: .color(highlightColor.opacity(0.52)))
            for dy in [5.0, 7.2, 9.2] as [CGFloat] {
                var rib = Path()
                rib.move(to: p(c, -4.6, dy))
                rib.addQuadCurve(to: p(c, 4.6, dy), control: p(c, 0, dy + 0.9))
                ctx.stroke(rib, with: .color(shadowColor.opacity(0.35)), style: StrokeStyle(lineWidth: 0.75 * u, lineCap: .round))
            }

        case .star:
            // Radiant inner starlight core halo behind face.
            let coreGrad = Gradient(colors: [Color.white.opacity(0.42), accentColor.opacity(0.18), .clear])
            ctx.fill(
                Path(ellipseIn: CGRect(x: c.x - 8 * u, y: c.y - 8 * u, width: 16 * u, height: 16 * u)),
                with: .radialGradient(coreGrad, center: c, startRadius: 0.5 * u, endRadius: 8 * u)
            )
        }
    }

    // MARK: - Expressive Eyes (6 Styles + Blink + Gaze + All 8 BuddyStates)

    private func drawEyes(in ctx: inout GraphicsContext, faceCenter fc: CGPoint) {
        let g = clampedGaze
        // Subtle thinking side-glance when user hasn't supplied an explicit gaze vector.
        let thinkingLookX: CGFloat = (state == .thinking && abs(gazeOffset.width) < 0.2)
            ? CGFloat(sin(time * 1.9)) * 1.6 * u
            : 0
        let eyeCenterY = fc.y - 1.2 * u + g.height * 0.75
        let spacing: CGFloat = (traits.silhouette == .owl ? 4.3 : 3.9) * u
        let leftCenter = CGPoint(x: fc.x - spacing + g.width * 0.85 + thinkingLookX, y: eyeCenterY)
        let rightCenter = CGPoint(x: fc.x + spacing + g.width * 0.85 + thinkingLookX, y: eyeCenterY)

        // If visor style on non-robot silhouette, paint a sleek floating dark visor bar behind the LED eyes.
        if traits.eyes == .visor && traits.silhouette != .robot {
            let visorRect = CGRect(x: fc.x - 7.8 * u + g.width * 0.35, y: eyeCenterY - 3.3 * u, width: 15.6 * u, height: 6.6 * u)
            let visor = Path(roundedRect: visorRect, cornerRadius: 3.1 * u)
            ctx.fill(visor, with: .color(Color(red: 0.06, green: 0.09, blue: 0.14)))
            ctx.stroke(visor, with: .color(highlightColor.opacity(0.7)), lineWidth: 0.8 * u)
        }

        // State overrides that change eye shape across all styles:
        switch state {
        case .done:
            // Joyful happy curved '^ ^' eyes!
            let strokeCol = traits.eyes == .visor ? accentColor : Color(red: 0.10, green: 0.10, blue: 0.16)
            for ec in [leftCenter, rightCenter] {
                var arc = Path()
                arc.move(to: CGPoint(x: ec.x - 2.3 * u, y: ec.y + 0.8 * u))
                arc.addQuadCurve(to: CGPoint(x: ec.x + 2.3 * u, y: ec.y + 0.8 * u),
                                 control: CGPoint(x: ec.x, y: ec.y - 2.8 * u))
                ctx.stroke(arc, with: .color(strokeCol), style: StrokeStyle(lineWidth: 1.75 * u, lineCap: .round))
            }
            return

        case .error:
            // Expressive dizzy 'X' eyes!
            let strokeCol = traits.eyes == .visor ? Theme.Palette.cutaway : Color(red: 0.12, green: 0.08, blue: 0.14)
            for ec in [leftCenter, rightCenter] {
                let d = 1.9 * u
                var xPath = Path()
                xPath.move(to: CGPoint(x: ec.x - d, y: ec.y - d))
                xPath.addLine(to: CGPoint(x: ec.x + d, y: ec.y + d))
                xPath.move(to: CGPoint(x: ec.x + d, y: ec.y - d))
                xPath.addLine(to: CGPoint(x: ec.x - d, y: ec.y + d))
                ctx.stroke(xPath, with: .color(strokeCol), style: StrokeStyle(lineWidth: 1.65 * u, lineCap: .round))
            }
            return

        default:
            break
        }

        // Periodic smooth blink (disabled during listening/waiting or Reduce Motion).
        let blink: Double = (state == .idle || state == .working)
            ? LivingCompanionView.blinkAmount(at: time, reduceMotion: reduceMotion)
            : 0
        if blink > 0.82 {
            let lidColor = traits.eyes == .visor ? accentColor : Color(red: 0.10, green: 0.10, blue: 0.16)
            for ec in [leftCenter, rightCenter] {
                var lid = Path()
                lid.move(to: CGPoint(x: ec.x - 2.1 * u, y: ec.y + 0.3 * u))
                lid.addQuadCurve(to: CGPoint(x: ec.x + 2.1 * u, y: ec.y + 0.3 * u),
                                 control: CGPoint(x: ec.x, y: ec.y + 1.3 * u))
                ctx.stroke(lid, with: .color(lidColor), style: StrokeStyle(lineWidth: 1.45 * u, lineCap: .round))
            }
            return
        }

        let listeningScale: CGFloat = state == .listening ? 1.12 : 1.0
        let squintY: CGFloat = state == .thinking ? 0.68 : (state == .working ? 0.88 : 1.0)
        let openScaleY = max(0.16, CGFloat(1.0 - blink) * squintY * listeningScale)
        let darkInk = Color(red: 0.08, green: 0.09, blue: 0.15)

        for (index, ec) in [leftCenter, rightCenter].enumerated() {
            var eyeCtx = ctx
            eyeCtx.translateBy(x: ec.x, y: ec.y)
            eyeCtx.scaleBy(x: listeningScale, y: openScaleY)
            eyeCtx.translateBy(x: -ec.x, y: -ec.y)

            switch traits.eyes {
            case .kawaii:
                let rx = 2.25 * u, ry = 2.75 * u
                let rect = CGRect(x: ec.x - rx, y: ec.y - ry, width: rx * 2, height: ry * 2)
                eyeCtx.fill(Path(ellipseIn: rect), with: .color(darkInk))
                // Subtle luminous lower iris crescent
                let iris = Path(ellipseIn: CGRect(x: ec.x - rx * 0.65, y: ec.y + ry * 0.15, width: rx * 1.3, height: ry * 0.72))
                eyeCtx.fill(iris, with: .color(accentColor.opacity(0.55)))
                // Twin glossy catchlights
                let bigCatch = Path(ellipseIn: CGRect(x: ec.x - 1.35 * u, y: ec.y - 1.8 * u, width: 1.65 * u, height: 1.65 * u))
                eyeCtx.fill(bigCatch, with: .color(.white))
                let miniCatch = Path(ellipseIn: CGRect(x: ec.x + 0.35 * u, y: ec.y + 0.45 * u, width: 0.8 * u, height: 0.8 * u))
                eyeCtx.fill(miniCatch, with: .color(.white.opacity(0.88)))

            case .round:
                // Bright expressive round sclera + dark pupil + catchlight (iconic on owls!).
                let outerR = 2.75 * u
                let sclera = Path(ellipseIn: CGRect(x: ec.x - outerR, y: ec.y - outerR, width: outerR * 2, height: outerR * 2))
                eyeCtx.fill(sclera, with: .color(.white.opacity(0.96)))
                eyeCtx.stroke(sclera, with: .color(shadowColor.opacity(0.45)), lineWidth: 0.65 * u)
                let pupilR = 1.75 * u
                let pupilCenter = CGPoint(x: ec.x + g.width * 0.18, y: ec.y + g.height * 0.15)
                let pupil = Path(ellipseIn: CGRect(x: pupilCenter.x - pupilR, y: pupilCenter.y - pupilR, width: pupilR * 2, height: pupilR * 2))
                eyeCtx.fill(pupil, with: .color(darkInk))
                let catchlight = Path(ellipseIn: CGRect(x: pupilCenter.x - 1.0 * u, y: pupilCenter.y - 1.1 * u, width: 1.15 * u, height: 1.15 * u))
                eyeCtx.fill(catchlight, with: .color(.white))

            case .visor:
                // Glowing cyan/accent LED pill eyes inside dark visor faceplate.
                let ledColor = accentColor
                let glowRect = CGRect(x: ec.x - 2.4 * u, y: ec.y - 2.1 * u, width: 4.8 * u, height: 4.2 * u)
                eyeCtx.fill(Path(roundedRect: glowRect, cornerRadius: 1.9 * u), with: .color(ledColor.opacity(0.35)))
                let pillRect = CGRect(x: ec.x - 1.75 * u, y: ec.y - 1.45 * u, width: 3.5 * u, height: 2.9 * u)
                eyeCtx.fill(Path(roundedRect: pillRect, cornerRadius: 1.3 * u), with: .color(ledColor))
                let coreRect = CGRect(x: ec.x - 0.9 * u, y: ec.y - 0.75 * u, width: 1.8 * u, height: 1.5 * u)
                eyeCtx.fill(Path(roundedRect: coreRect, cornerRadius: 0.7 * u), with: .color(.white.opacity(0.9)))

            case .starry:
                // Deep cosmic dark eyes with glowing 4-point starlight catchlight inside!
                let rx = 2.45 * u, ry = 2.75 * u
                eyeCtx.fill(Path(ellipseIn: CGRect(x: ec.x - rx, y: ec.y - ry, width: rx * 2, height: ry * 2)), with: .color(darkInk))
                let starCenter = CGPoint(x: ec.x - 0.25 * u, y: ec.y - 0.35 * u)
                let star = CompanionGeometry.fourPointStar(center: starCenter, outerRadius: 1.75 * u, innerRadius: 0.52 * u, rotation: 0)
                eyeCtx.fill(star, with: .color(accentColor))
                let innerStar = CompanionGeometry.fourPointStar(center: starCenter, outerRadius: 1.05 * u, innerRadius: 0.32 * u, rotation: 0)
                eyeCtx.fill(innerStar, with: .color(.white))
                let dot = Path(ellipseIn: CGRect(x: ec.x + 0.65 * u, y: ec.y + 0.9 * u, width: 0.75 * u, height: 0.75 * u))
                eyeCtx.fill(dot, with: .color(.white.opacity(0.9)))

            case .catSlit:
                // Almond playful cat/fox/dragon eye with luminous iris and crisp vertical slit pupil.
                let rx = 2.55 * u, ry = 2.15 * u
                let iris = Path(ellipseIn: CGRect(x: ec.x - rx, y: ec.y - ry, width: rx * 2, height: ry * 2))
                eyeCtx.fill(iris, with: .color(accentColor))
                eyeCtx.stroke(iris, with: .color(darkInk), lineWidth: 0.8 * u)
                let slit = Path(ellipseIn: CGRect(x: ec.x - 0.75 * u, y: ec.y - 1.85 * u, width: 1.5 * u, height: 3.7 * u))
                eyeCtx.fill(slit, with: .color(darkInk))
                let catchlight = Path(ellipseIn: CGRect(x: ec.x - 1.15 * u, y: ec.y - 1.2 * u, width: 1.05 * u, height: 1.05 * u))
                eyeCtx.fill(catchlight, with: .color(.white))

            case .minimal:
                let rx = 1.45 * u, ry = 1.95 * u
                eyeCtx.fill(Path(ellipseIn: CGRect(x: ec.x - rx, y: ec.y - ry, width: rx * 2, height: ry * 2)), with: .color(darkInk))
                let glint = Path(ellipseIn: CGRect(x: ec.x - 0.65 * u, y: ec.y - 1.15 * u, width: 0.75 * u, height: 0.75 * u))
                eyeCtx.fill(glint, with: .color(.white.opacity(0.9)))
            }

            // Determined brow accents when working; gentle inquisitive lift when waiting/paused.
            if state == .working && traits.eyes != .visor {
                let isLeft = index == 0
                var brow = Path()
                brow.move(to: CGPoint(x: ec.x - 2.2 * u, y: ec.y - (isLeft ? 3.5 : 2.5) * u))
                brow.addLine(to: CGPoint(x: ec.x + 2.2 * u, y: ec.y - (isLeft ? 2.5 : 3.5) * u))
                ctx.stroke(brow, with: .color(darkInk.opacity(0.85)), style: StrokeStyle(lineWidth: 1.15 * u, lineCap: .round))
            } else if (state == .waiting || state == .paused) && traits.eyes != .visor {
                var brow = Path()
                brow.move(to: CGPoint(x: ec.x - 1.8 * u, y: ec.y - 3.6 * u))
                brow.addQuadCurve(to: CGPoint(x: ec.x + 1.8 * u, y: ec.y - 3.6 * u),
                                  control: CGPoint(x: ec.x, y: ec.y - 4.7 * u))
                ctx.stroke(brow, with: .color(darkInk.opacity(0.75)), style: StrokeStyle(lineWidth: 1.0 * u, lineCap: .round))
            }
        }
    }

    // MARK: - 5 Mouth Styles

    private func drawMouth(in ctx: inout GraphicsContext, faceCenter fc: CGPoint) {
        guard traits.mouth != .none else { return }
        let g = clampedGaze
        let mx = fc.x + g.width * 0.55
        let my = fc.y + 3.0 * u + g.height * 0.45
        let ink = Color(red: 0.12, green: 0.10, blue: 0.16)

        switch traits.mouth {
        case .none:
            break

        case .smile:
            var m = Path()
            switch state {
            case .done:
                // Open happy grin!
                m.move(to: CGPoint(x: mx - 2.6 * u, y: my - 0.5 * u))
                m.addQuadCurve(to: CGPoint(x: mx + 2.6 * u, y: my - 0.5 * u), control: CGPoint(x: mx, y: my + 3.0 * u))
                m.closeSubpath()
                ctx.fill(m, with: .color(ink.opacity(0.88)))
                let tongue = Path(ellipseIn: CGRect(x: mx - 1.2 * u, y: my + 0.2 * u, width: 2.4 * u, height: 1.1 * u))
                ctx.fill(tongue, with: .color(Color(red: 1.0, green: 0.46, blue: 0.62)))
            case .listening, .waiting, .paused:
                // Curious little 'o'
                let o = Path(ellipseIn: CGRect(x: mx - 1.1 * u, y: my - 0.7 * u, width: 2.2 * u, height: 2.0 * u))
                ctx.fill(o, with: .color(ink.opacity(0.82)))
            case .error:
                // Wavy grimace
                m.move(to: CGPoint(x: mx - 2.4 * u, y: my + 0.6 * u))
                m.addCurve(to: CGPoint(x: mx + 2.4 * u, y: my + 0.6 * u),
                           control1: CGPoint(x: mx - 0.8 * u, y: my - 1.0 * u),
                           control2: CGPoint(x: mx + 0.8 * u, y: my + 2.0 * u))
                ctx.stroke(m, with: .color(ink), style: StrokeStyle(lineWidth: 1.25 * u, lineCap: .round))
            default:
                m.move(to: CGPoint(x: mx - 2.3 * u, y: my - 0.3 * u))
                m.addQuadCurve(to: CGPoint(x: mx + 2.3 * u, y: my - 0.3 * u), control: CGPoint(x: mx, y: my + 2.0 * u))
                ctx.stroke(m, with: .color(ink), style: StrokeStyle(lineWidth: 1.3 * u, lineCap: .round))
            }

        case .cat:
            // Adorable ':3' double curve + tiny nose dot.
            let nose = Path(ellipseIn: CGRect(x: mx - 0.9 * u, y: my - 1.6 * u, width: 1.8 * u, height: 1.2 * u))
            ctx.fill(nose, with: .color(Color(red: 1.0, green: 0.50, blue: 0.64)))
            var w = Path()
            w.move(to: CGPoint(x: mx - 2.8 * u, y: my + 0.2 * u))
            w.addQuadCurve(to: CGPoint(x: mx, y: my + 0.1 * u), control: CGPoint(x: mx - 1.4 * u, y: my + 1.9 * u))
            w.addQuadCurve(to: CGPoint(x: mx + 2.8 * u, y: my + 0.2 * u), control: CGPoint(x: mx + 1.4 * u, y: my + 1.9 * u))
            ctx.stroke(w, with: .color(ink), style: StrokeStyle(lineWidth: 1.15 * u, lineCap: .round, lineJoin: .round))

        case .beak:
            // Plump golden-amber diamond beak.
            var beak = Path()
            beak.move(to: CGPoint(x: mx, y: my - 2.3 * u))
            beak.addQuadCurve(to: CGPoint(x: mx + 2.0 * u, y: my - 0.4 * u), control: CGPoint(x: mx + 1.4 * u, y: my - 1.7 * u))
            beak.addQuadCurve(to: CGPoint(x: mx, y: my + 2.1 * u), control: CGPoint(x: mx + 1.1 * u, y: my + 1.2 * u))
            beak.addQuadCurve(to: CGPoint(x: mx - 2.0 * u, y: my - 0.4 * u), control: CGPoint(x: mx - 1.1 * u, y: my + 1.2 * u))
            beak.addQuadCurve(to: CGPoint(x: mx, y: my - 2.3 * u), control: CGPoint(x: mx - 1.4 * u, y: my - 1.7 * u))
            beak.closeSubpath()
            let beakGrad = Gradient(colors: [Color(red: 1.0, green: 0.84, blue: 0.28), Color(red: 0.90, green: 0.56, blue: 0.08)])
            ctx.fill(beak, with: .linearGradient(beakGrad, startPoint: CGPoint(x: mx, y: my - 2.3 * u), endPoint: CGPoint(x: mx, y: my + 2.1 * u)))
            ctx.stroke(beak, with: .color(Color(red: 0.45, green: 0.25, blue: 0.04).opacity(0.6)), lineWidth: 0.65 * u)

        case .visor:
            // Sleek glowing LED mouth bar inside visor/robot face.
            let barY = fc.y + 2.4 * u + g.height * 0.4
            let ledColor = state == .error ? Theme.Palette.cutaway : accentColor
            if state == .listening {
                // Mini animated audio equalizer bars!
                for i in -2...2 {
                    let wave = 0.4 + 0.6 * abs(sin(time * 9.0 + Double(i) * 1.1))
                    let h = CGFloat(1.2 + micLevel * 2.2 * wave) * u
                    let bx = mx + CGFloat(i) * 1.5 * u
                    let bar = Path(roundedRect: CGRect(x: bx - 0.45 * u, y: barY - h / 2, width: 0.9 * u, height: h), cornerRadius: 0.4 * u)
                    ctx.fill(bar, with: .color(ledColor))
                }
            } else {
                var smile = Path()
                smile.move(to: CGPoint(x: mx - 2.4 * u, y: barY - 0.2 * u))
                smile.addQuadCurve(to: CGPoint(x: mx + 2.4 * u, y: barY - 0.2 * u),
                                   control: CGPoint(x: mx, y: barY + (state == .error ? -1.4 : 1.4) * u))
                ctx.stroke(smile, with: .color(ledColor), style: StrokeStyle(lineWidth: 1.2 * u, lineCap: .round))
            }
        }
    }

    // MARK: - 9 Flair Layers (Back & Front)

    private func drawBackFlair(in ctx: inout GraphicsContext, center c: CGPoint) {
        switch traits.flair {
        case .wings:
            let flap = reduceMotion ? 0 : sin(time * 4.2) * 8.0
            for sign in [-1.0, 1.0] {
                let s = CGFloat(sign)
                var wCtx = ctx
                let hinge = CGPoint(x: c.x + s * 9.2 * u, y: c.y + 0.5 * u)
                wCtx.translateBy(x: hinge.x, y: hinge.y)
                wCtx.rotate(by: .degrees(Double(sign) * flap))
                wCtx.translateBy(x: -hinge.x, y: -hinge.y)

                var wing = Path()
                wing.move(to: hinge)
                wing.addCurve(to: CGPoint(x: c.x + s * 17.6 * u, y: c.y - 6.8 * u),
                              control1: CGPoint(x: c.x + s * 13.0 * u, y: c.y - 6.0 * u),
                              control2: CGPoint(x: c.x + s * 16.5 * u, y: c.y - 8.2 * u))
                wing.addCurve(to: CGPoint(x: c.x + s * 15.8 * u, y: c.y + 1.2 * u),
                              control1: CGPoint(x: c.x + s * 18.4 * u, y: c.y - 3.0 * u),
                              control2: CGPoint(x: c.x + s * 17.6 * u, y: c.y - 0.4 * u))
                wing.addCurve(to: CGPoint(x: c.x + s * 9.0 * u, y: c.y + 4.4 * u),
                              control1: CGPoint(x: c.x + s * 14.2 * u, y: c.y + 3.6 * u),
                              control2: CGPoint(x: c.x + s * 11.4 * u, y: c.y + 4.6 * u))
                wing.closeSubpath()

                let wGrad = Gradient(colors: [highlightColor, accentColor])
                wCtx.fill(wing, with: .linearGradient(wGrad, startPoint: hinge, endPoint: CGPoint(x: c.x + s * 17.5 * u, y: c.y - 6.5 * u)))
                wCtx.stroke(wing, with: .color(Color.white.opacity(0.9)), lineWidth: 1.0 * u)
            }

        case .cape:
            let billow = reduceMotion ? 0 : CGFloat(sin(time * 3.8)) * 1.1
            var cape = Path()
            cape.move(to: p(c, -8.5, 1.5))
            cape.addCurve(to: p(c, -15.4 - billow * 0.4, 12.2),
                          control1: p(c, -12.6, 4.5), control2: p(c, -14.8, 8.6))
            cape.addQuadCurve(to: p(c, 15.4 + billow * 0.4, 12.2), control: p(c, 0, 14.2 + billow * 0.3))
            cape.addCurve(to: p(c, 8.5, 1.5),
                          control1: p(c, 14.8, 8.6), control2: p(c, 12.6, 4.5))
            cape.closeSubpath()
            let capeGrad = Gradient(colors: [accentColor, shadowColor])
            ctx.fill(cape, with: .linearGradient(capeGrad, startPoint: p(c, 0, 1.5), endPoint: p(c, 0, 13.5)))
            ctx.stroke(cape, with: .color(Color.white.opacity(0.8)), lineWidth: 0.9 * u)

        case .flame:
            let flicker = reduceMotion ? 0 : CGFloat(sin(time * 9.5)) * 1.1
            for i in 0..<5 {
                let angle = -Double.pi * 0.85 + Double(i) * (Double.pi * 0.425)
                let dist = 11.2 + (i % 2 == 0 ? 1.8 : 0.6)
                let fx = c.x + CGFloat(cos(angle) * dist) * u
                let fy = c.y + CGFloat(sin(angle) * dist) * u - (1.8 + flicker * (i % 2 == 0 ? 0.8 : -0.6)) * u
                var wisp = Path()
                wisp.move(to: CGPoint(x: fx, y: fy - 4.2 * u))
                wisp.addQuadCurve(to: CGPoint(x: fx, y: fy + 2.8 * u), control: CGPoint(x: fx + 3.2 * u, y: fy + 0.4 * u))
                wisp.addQuadCurve(to: CGPoint(x: fx, y: fy - 4.2 * u), control: CGPoint(x: fx - 3.2 * u, y: fy + 0.4 * u))
                wisp.closeSubpath()
                ctx.fill(wisp, with: .color(Color(red: 1.0, green: 0.42, blue: 0.12).opacity(0.85)))
                let core = Path(ellipseIn: CGRect(x: fx - 1.2 * u, y: fy - 1.2 * u, width: 2.4 * u, height: 2.8 * u))
                ctx.fill(core, with: .color(accentColor))
            }

        case .cyberRings:
            // Back half of tilted holographic ring behind the body.
            var rCtx = ctx
            rCtx.translateBy(x: c.x, y: c.y)
            rCtx.rotate(by: .degrees(-18))
            var backArc = Path()
            backArc.addArc(center: .zero, radius: 15.6 * u, startAngle: .degrees(185), endAngle: .degrees(355), clockwise: false)
            rCtx.scaleBy(x: 1.0, y: 0.36)
            rCtx.stroke(backArc, with: .color(accentColor.opacity(0.75)), style: StrokeStyle(lineWidth: 2.2 * u, lineCap: .round))

        default:
            break
        }
    }

    private func drawBlush(in ctx: inout GraphicsContext, faceCenter fc: CGPoint) {
        let g = clampedGaze
        for sign in [-1.0, 1.0] {
            let bx = fc.x + CGFloat(sign) * 6.0 * u + g.width * 0.45
            let by = fc.y + 1.8 * u + g.height * 0.45
            let blushGrad = Gradient(colors: [Color(red: 1.0, green: 0.48, blue: 0.68).opacity(0.65), .clear])
            let r = 2.6 * u
            ctx.fill(
                Path(ellipseIn: CGRect(x: bx - r, y: by - r * 0.7, width: r * 2, height: r * 1.4)),
                with: .radialGradient(blushGrad, center: CGPoint(x: bx, y: by), startRadius: 0.2 * u, endRadius: r)
            )
        }
    }

    private func drawGlasses(in ctx: inout GraphicsContext, faceCenter fc: CGPoint) {
        let g = clampedGaze
        let gy = fc.y - 1.2 * u + g.height * 0.75
        let spacing: CGFloat = 3.9 * u
        let leftC = CGPoint(x: fc.x - spacing + g.width * 0.85, y: gy)
        let rightC = CGPoint(x: fc.x + spacing + g.width * 0.85, y: gy)
        let r = 3.1 * u
        let frameColor = Color(red: 0.14, green: 0.16, blue: 0.24)

        for lc in [leftC, rightC] {
            let lens = Path(ellipseIn: CGRect(x: lc.x - r, y: lc.y - r, width: r * 2, height: r * 2))
            ctx.fill(lens, with: .color(Color.white.opacity(0.18)))
            ctx.stroke(lens, with: .color(frameColor), lineWidth: 1.05 * u)
        }
        var bridge = Path()
        bridge.move(to: CGPoint(x: leftC.x + r, y: gy))
        bridge.addQuadCurve(to: CGPoint(x: rightC.x - r, y: gy), control: CGPoint(x: (leftC.x + rightC.x) / 2, y: gy - 0.9 * u))
        ctx.stroke(bridge, with: .color(frameColor), lineWidth: 1.0 * u)
    }

    private func drawFrontFlair(in ctx: inout GraphicsContext, center c: CGPoint) {
        switch traits.flair {
        case .scarf:
            // Cozy striped scarf wrapped snugly below the chin with fluttering tail end.
            let sway = reduceMotion ? 0 : CGFloat(sin(time * 3.2)) * 0.7
            var wrap = Path()
            wrap.addRoundedRect(in: CGRect(x: c.x - 8.6 * u, y: c.y + 6.4 * u, width: 17.2 * u, height: 3.1 * u),
                                cornerSize: CGSize(width: 1.5 * u, height: 1.5 * u))
            ctx.fill(wrap, with: .color(accentColor))
            ctx.stroke(wrap, with: .color(Color.white.opacity(0.85)), lineWidth: 0.7 * u)
            // Fluttering tail on right
            var tail = Path()
            tail.move(to: p(c, 3.6, 9.0))
            tail.addLine(to: p(c, 7.2, 9.0))
            tail.addLine(to: p(c, 8.6 + sway, 13.4))
            tail.addLine(to: p(c, 4.6 + sway, 13.6))
            tail.closeSubpath()
            ctx.fill(tail, with: .color(accentColor))
            ctx.stroke(tail, with: .color(Color.white.opacity(0.8)), lineWidth: 0.7 * u)
            // Accent stripe on scarf
            var stripe = Path()
            stripe.move(to: p(c, -5.6, 7.95))
            stripe.addLine(to: p(c, 5.6, 7.95))
            ctx.stroke(stripe, with: .color(highlightColor.opacity(0.85)), lineWidth: 0.85 * u)

        case .cyberRings:
            // Front luminous arc of holographic ring + orbiting energy node!
            var rCtx = ctx
            rCtx.translateBy(x: c.x, y: c.y)
            rCtx.rotate(by: .degrees(-18))
            var frontArc = Path()
            frontArc.addArc(center: .zero, radius: 15.6 * u, startAngle: .degrees(5), endAngle: .degrees(175), clockwise: false)
            rCtx.scaleBy(x: 1.0, y: 0.36)
            rCtx.stroke(frontArc, with: .color(trailColor.opacity(0.45)), style: StrokeStyle(lineWidth: 4.0 * u, lineCap: .round))
            rCtx.stroke(frontArc, with: .color(accentColor), style: StrokeStyle(lineWidth: 1.7 * u, lineCap: .round))
            rCtx.stroke(frontArc, with: .color(.white.opacity(0.85)), style: StrokeStyle(lineWidth: 0.7 * u, lineCap: .round))

            // Orbiting energy node along front ellipse
            let angle = reduceMotion ? 0.6 : (time * 2.4).truncatingRemainder(dividingBy: .pi * 2)
            let nx = cos(angle) * 15.6 * u
            let ny = sin(angle) * 15.6 * u
            if sin(angle) > -0.15 {
                let node = Path(ellipseIn: CGRect(x: nx - 1.6 * u, y: ny - 4.4 * u, width: 3.2 * u, height: 8.8 * u))
                rCtx.fill(node, with: .color(.white))
            }

        case .sparkles:
            // Three twinkling 4-point sparkles floating gracefully around the companion.
            let spots: [(CGFloat, CGFloat, CGFloat, Double)] = [
                (-13.8, -8.2, 2.7, 0.0),
                (14.0, -7.2, 2.3, 1.4),
                (13.2, 7.6, 2.0, 2.8),
            ]
            for (dx, dy, r, phase) in spots {
                let pulse = reduceMotion ? 1.0 : (0.72 + 0.28 * sin(time * 3.4 + phase))
                let pt = p(c, dx, dy)
                let star = CompanionGeometry.fourPointStar(center: pt, outerRadius: r * CGFloat(pulse) * u, innerRadius: r * 0.30 * CGFloat(pulse) * u, rotation: 0)
                ctx.fill(star, with: .color(accentColor.opacity(0.95)))
                let core = CompanionGeometry.fourPointStar(center: pt, outerRadius: r * 0.55 * CGFloat(pulse) * u, innerRadius: r * 0.18 * CGFloat(pulse) * u, rotation: 0)
                ctx.fill(core, with: .color(.white))
            }

        default:
            break
        }
    }

    // MARK: - 10 Layered Headgear Accessories

    private func drawHeadgear(in ctx: inout GraphicsContext, crown: CGPoint, center c: CGPoint) {
        switch traits.headgear {
        case .none:
            break

        case .halo:
            let bob = reduceMotion ? 0 : CGFloat(sin(time * 2.6)) * 0.6 * u
            let rect = CGRect(x: crown.x - 6.5 * u, y: crown.y - 4.0 * u + bob, width: 13.0 * u, height: 3.1 * u)
            let halo = Path(ellipseIn: rect)
            ctx.stroke(halo, with: .color(Color(red: 1.0, green: 0.82, blue: 0.18).opacity(0.45)), lineWidth: 3.4 * u)
            ctx.stroke(halo, with: .color(Color(red: 1.0, green: 0.86, blue: 0.26)), lineWidth: 1.7 * u)
            ctx.stroke(halo, with: .color(.white.opacity(0.8)), lineWidth: 0.6 * u)

        case .crown:
            var path = Path()
            let baseY = crown.y + 0.8 * u
            path.move(to: CGPoint(x: crown.x - 5.8 * u, y: baseY))
            path.addLine(to: CGPoint(x: crown.x - 6.6 * u, y: baseY - 5.4 * u))
            path.addLine(to: CGPoint(x: crown.x - 2.6 * u, y: baseY - 2.8 * u))
            path.addLine(to: CGPoint(x: crown.x, y: baseY - 6.8 * u))
            path.addLine(to: CGPoint(x: crown.x + 2.6 * u, y: baseY - 2.8 * u))
            path.addLine(to: CGPoint(x: crown.x + 6.6 * u, y: baseY - 5.4 * u))
            path.addLine(to: CGPoint(x: crown.x + 5.8 * u, y: baseY))
            path.closeSubpath()
            let gold = Gradient(colors: [Color(red: 1.0, green: 0.92, blue: 0.45), Color(red: 0.96, green: 0.68, blue: 0.12)])
            ctx.fill(path, with: .linearGradient(gold, startPoint: CGPoint(x: crown.x, y: baseY - 6.8 * u), endPoint: CGPoint(x: crown.x, y: baseY)))
            ctx.stroke(path, with: .color(.white.opacity(0.9)), style: StrokeStyle(lineWidth: 0.85 * u, lineJoin: .round))
            // Center ruby/accent jewel
            let jewel = Path(ellipseIn: CGRect(x: crown.x - 1.1 * u, y: baseY - 2.6 * u, width: 2.2 * u, height: 2.2 * u))
            ctx.fill(jewel, with: .color(accentColor))

        case .wizardHat:
            let baseY = crown.y + 1.4 * u
            // Brim
            let brim = Path(ellipseIn: CGRect(x: crown.x - 9.4 * u, y: baseY - 2.0 * u, width: 18.8 * u, height: 4.0 * u))
            ctx.fill(brim, with: .color(shadowColor))
            ctx.stroke(brim, with: .color(.white.opacity(0.85)), lineWidth: 0.8 * u)
            // Crooked wizard cone
            var cone = Path()
            cone.move(to: CGPoint(x: crown.x - 5.8 * u, y: baseY - 0.5 * u))
            cone.addQuadCurve(to: CGPoint(x: crown.x + 4.4 * u, y: baseY - 8.8 * u), control: CGPoint(x: crown.x - 1.4 * u, y: baseY - 8.2 * u))
            cone.addQuadCurve(to: CGPoint(x: crown.x + 5.8 * u, y: baseY - 0.5 * u), control: CGPoint(x: crown.x + 3.0 * u, y: baseY - 4.4 * u))
            cone.closeSubpath()
            let hatGrad = Gradient(colors: [primaryColor, shadowColor])
            ctx.fill(cone, with: .linearGradient(hatGrad, startPoint: CGPoint(x: crown.x, y: baseY - 8.8 * u), endPoint: CGPoint(x: crown.x, y: baseY)))
            ctx.stroke(cone, with: .color(.white.opacity(0.85)), lineWidth: 0.8 * u)
            // Accent band + tiny star buckle
            var band = Path()
            band.move(to: CGPoint(x: crown.x - 5.2 * u, y: baseY - 1.3 * u))
            band.addQuadCurve(to: CGPoint(x: crown.x + 5.2 * u, y: baseY - 1.3 * u), control: CGPoint(x: crown.x, y: baseY - 0.1 * u))
            ctx.stroke(band, with: .color(accentColor), style: StrokeStyle(lineWidth: 1.6 * u, lineCap: .round))
            let buckle = CompanionGeometry.fourPointStar(center: CGPoint(x: crown.x, y: baseY - 3.9 * u), outerRadius: 1.65 * u, innerRadius: 0.55 * u, rotation: 0)
            ctx.fill(buckle, with: .color(accentColor))

        case .headphones:
            // Sleek over-ear studio band + cushioned accent earcups!
            var band = Path()
            band.addArc(center: CGPoint(x: c.x, y: c.y - 0.6 * u), radius: 12.2 * u,
                        startAngle: .degrees(192), endAngle: .degrees(348), clockwise: false)
            ctx.stroke(band, with: .color(.white.opacity(0.88)), style: StrokeStyle(lineWidth: 3.1 * u, lineCap: .round))
            ctx.stroke(band, with: .color(shadowColor), style: StrokeStyle(lineWidth: 2.0 * u, lineCap: .round))
            for sign in [-1.0, 1.0] {
                let s = CGFloat(sign)
                let cup = Path(roundedRect: CGRect(x: c.x + (s * 11.4 - 2.3) * u, y: c.y - 4.2 * u, width: 4.6 * u, height: 7.4 * u),
                               cornerRadius: 2.0 * u)
                ctx.fill(cup, with: .color(accentColor))
                ctx.stroke(cup, with: .color(.white.opacity(0.92)), lineWidth: 0.9 * u)
            }

        case .antenna:
            let sway = reduceMotion ? 0 : CGFloat(sin(time * 3.8)) * 1.1 * u
            var stem = Path()
            stem.move(to: CGPoint(x: crown.x, y: crown.y + 0.6 * u))
            stem.addQuadCurve(to: CGPoint(x: crown.x + sway, y: crown.y - 6.2 * u),
                              control: CGPoint(x: crown.x + sway * 0.4, y: crown.y - 3.4 * u))
            ctx.stroke(stem, with: .color(.white.opacity(0.85)), style: StrokeStyle(lineWidth: 2.2 * u, lineCap: .round))
            ctx.stroke(stem, with: .color(shadowColor), style: StrokeStyle(lineWidth: 1.2 * u, lineCap: .round))
            let orbCenter = CGPoint(x: crown.x + sway, y: crown.y - 6.8 * u)
            let glowBoost = (state == .listening || state == .thinking) ? 1.45 : 1.0
            let glowR = 3.2 * CGFloat(glowBoost) * u
            ctx.fill(Path(ellipseIn: CGRect(x: orbCenter.x - glowR, y: orbCenter.y - glowR, width: glowR * 2, height: glowR * 2)),
                     with: .color(accentColor.opacity(0.38)))
            let orb = Path(ellipseIn: CGRect(x: orbCenter.x - 2.0 * u, y: orbCenter.y - 2.0 * u, width: 4.0 * u, height: 4.0 * u))
            ctx.fill(orb, with: .color(accentColor))
            ctx.stroke(orb, with: .color(.white.opacity(0.9)), lineWidth: 0.75 * u)

        case .leaf:
            let sway = reduceMotion ? 0 : CGFloat(sin(time * 2.8)) * 0.8 * u
            var stem = Path()
            stem.move(to: CGPoint(x: crown.x, y: crown.y + 0.8 * u))
            stem.addQuadCurve(to: CGPoint(x: crown.x + sway * 0.3, y: crown.y - 3.6 * u),
                              control: CGPoint(x: crown.x - 0.6 * u, y: crown.y - 1.6 * u))
            ctx.stroke(stem, with: .color(Color(red: 0.06, green: 0.56, blue: 0.34)), style: StrokeStyle(lineWidth: 1.3 * u, lineCap: .round))

            // Right & left sprout leaves
            let leafOrigin = CGPoint(x: crown.x + sway * 0.3, y: crown.y - 3.2 * u)
            for (dx, dy) in [(5.2, -3.4), (-4.4, -2.6)] as [(CGFloat, CGFloat)] {
                var leaf = Path()
                leaf.move(to: leafOrigin)
                leaf.addQuadCurve(to: CGPoint(x: leafOrigin.x + dx * u + sway * 0.4, y: leafOrigin.y + dy * u),
                                  control: CGPoint(x: leafOrigin.x + dx * 0.45 * u, y: leafOrigin.y + (dy - 2.2) * u))
                leaf.addQuadCurve(to: leafOrigin,
                                  control: CGPoint(x: leafOrigin.x + dx * 0.65 * u, y: leafOrigin.y + (dy + 2.2) * u))
                leaf.closeSubpath()
                let grad = Gradient(colors: [Color(red: 0.34, green: 0.90, blue: 0.56), Color(red: 0.06, green: 0.62, blue: 0.36)])
                ctx.fill(leaf, with: .linearGradient(grad, startPoint: leafOrigin, endPoint: CGPoint(x: leafOrigin.x + dx * u, y: leafOrigin.y + dy * u)))
                ctx.stroke(leaf, with: .color(.white.opacity(0.85)), lineWidth: 0.7 * u)
            }

        case .horns:
            for sign in [-1.0, 1.0] {
                let s = CGFloat(sign)
                var horn = Path()
                horn.move(to: CGPoint(x: crown.x + s * 3.8 * u, y: crown.y + 1.4 * u))
                horn.addQuadCurve(to: CGPoint(x: crown.x + s * 8.4 * u, y: crown.y - 5.4 * u),
                                  control: CGPoint(x: crown.x + s * 4.5 * u, y: crown.y - 3.6 * u))
                horn.addQuadCurve(to: CGPoint(x: crown.x + s * 7.2 * u, y: crown.y + 2.2 * u),
                                  control: CGPoint(x: crown.x + s * 9.0 * u, y: crown.y - 1.2 * u))
                horn.closeSubpath()
                let grad = Gradient(colors: [Color(red: 1.0, green: 0.95, blue: 0.80), accentColor])
                ctx.fill(horn, with: .linearGradient(grad, startPoint: CGPoint(x: crown.x + s * 8 * u, y: crown.y - 5 * u), endPoint: CGPoint(x: crown.x + s * 5 * u, y: crown.y + 2 * u)))
                ctx.stroke(horn, with: .color(.white.opacity(0.85)), lineWidth: 0.75 * u)
            }

        case .beanie:
            let baseY = crown.y + 2.6 * u
            var cap = Path()
            cap.move(to: CGPoint(x: crown.x - 9.0 * u, y: baseY))
            cap.addCurve(to: CGPoint(x: crown.x + 9.0 * u, y: baseY),
                         control1: CGPoint(x: crown.x - 8.2 * u, y: baseY - 8.2 * u),
                         control2: CGPoint(x: crown.x + 8.2 * u, y: baseY - 8.2 * u))
            cap.closeSubpath()
            let capGrad = Gradient(colors: [accentColor, shadowColor])
            ctx.fill(cap, with: .linearGradient(capGrad, startPoint: CGPoint(x: crown.x, y: baseY - 6.8 * u), endPoint: CGPoint(x: crown.x, y: baseY)))
            ctx.stroke(cap, with: .color(.white.opacity(0.85)), lineWidth: 0.8 * u)
            // Ribbed cuff
            let cuff = Path(roundedRect: CGRect(x: crown.x - 9.5 * u, y: baseY - 2.0 * u, width: 19.0 * u, height: 3.1 * u),
                            cornerRadius: 1.4 * u)
            ctx.fill(cuff, with: .color(accentColor))
            ctx.stroke(cuff, with: .color(.white.opacity(0.88)), lineWidth: 0.75 * u)
            // Pom-pom
            let pom = Path(ellipseIn: CGRect(x: crown.x - 2.3 * u, y: baseY - 9.2 * u, width: 4.6 * u, height: 4.6 * u))
            ctx.fill(pom, with: .color(highlightColor))
            ctx.stroke(pom, with: .color(.white.opacity(0.9)), lineWidth: 0.75 * u)

        case .bow:
            let bx = crown.x + 4.4 * u
            let by = crown.y + 0.2 * u
            var bCtx = ctx
            bCtx.translateBy(x: bx, y: by)
            bCtx.rotate(by: .degrees(18))
            for sign in [-1.0, 1.0] {
                let s = CGFloat(sign)
                var loop = Path()
                loop.move(to: .zero)
                loop.addCurve(to: CGPoint(x: s * 5.0 * u, y: -2.4 * u),
                              control1: CGPoint(x: s * 2.2 * u, y: -3.4 * u),
                              control2: CGPoint(x: s * 4.8 * u, y: -3.6 * u))
                loop.addCurve(to: .zero,
                              control1: CGPoint(x: s * 5.2 * u, y: 1.8 * u),
                              control2: CGPoint(x: s * 2.2 * u, y: 2.4 * u))
                loop.closeSubpath()
                bCtx.fill(loop, with: .color(accentColor))
                bCtx.stroke(loop, with: .color(.white.opacity(0.9)), lineWidth: 0.75 * u)
            }
            let knot = Path(ellipseIn: CGRect(x: -1.4 * u, y: -1.4 * u, width: 2.8 * u, height: 2.8 * u))
            bCtx.fill(knot, with: .color(highlightColor))
            bCtx.stroke(knot, with: .color(.white.opacity(0.9)), lineWidth: 0.65 * u)
        }
    }
}

// MARK: - Responsive Size Scaling Helpers

private enum CompanionScale {
    /// Gently capped pointer pip scale so the `(3, 3)` click tip stays sleek and proportionate
    /// even when the companion body is Large (96 pt) or Extra Large (128 pt).
    static func pointerPip(_ u: CGFloat) -> CGFloat {
        min(u, 1.45)
    }

    /// Sublinear stroke scale for sticker rims, listening rings, and safety halos so outlines
    /// remain crisp across 42-128 pt without becoming overly thick.
    static func stroke(_ u: CGFloat) -> CGFloat {
        u <= 1.0 ? u : CGFloat(pow(Double(u), 0.65))
    }

    /// Sublinear scale for corner state badges (pause, alert, checkmark) so badges stay
    /// proportionate and crisp across 42-128 pt.
    static func badge(_ u: CGFloat) -> CGFloat {
        u <= 1.0 ? u : min(1.95, CGFloat(pow(Double(u), 0.62)))
    }

    /// Sublinear scale for orbiting thinking sparkles and done confetti stars.
    static func sparkle(_ u: CGFloat) -> CGFloat {
        u <= 1.0 ? u : CGFloat(pow(Double(u), 0.72))
    }

    /// Sublinear scale for soft drop shadows and outer glow radii so shadows don't clip
    /// at canvas edges on large sizes.
    static func shadow(_ u: CGFloat) -> CGFloat {
        u <= 1.0 ? u : min(1.9, CGFloat(pow(Double(u), 0.62)))
    }
}

// MARK: - Shared State Effects, Safety Halos & Pointer Pip

private enum CompanionStateEffects {
    static func glowColor(for state: BuddyState, palette: CompanionPalette) -> Color {
        switch state {
        case .waiting, .paused: return Theme.Palette.hold
        case .error: return Theme.Palette.cutaway
        case .done: return Theme.Palette.landed
        default: return palette.primaryColor
        }
    }

    static func drawBackAura(
        in ctx: inout GraphicsContext,
        center: CGPoint,
        radius: CGFloat,
        u: CGFloat,
        palette: CompanionPalette,
        state: BuddyState,
        micLevel: Double,
        time: Double,
        burst: Double?,
        reduceMotion: Bool
    ) {
        let ringScale = CompanionScale.stroke(u)
        let sparkScale = CompanionScale.sparkle(u)

        // Soft ambient glow behind companion.
        let auraColor = glowColor(for: state, palette: palette)
        let auraAlpha: Double = (state == .working || state == .waiting || state == .paused || state == .error) ? 0.38 : 0.24
        let glowR = radius * 1.45
        let auraGrad = Gradient(colors: [auraColor.opacity(auraAlpha), .clear])
        ctx.fill(
            Path(ellipseIn: CGRect(x: center.x - glowR, y: center.y - glowR, width: glowR * 2, height: glowR * 2)),
            with: .radialGradient(auraGrad, center: center, startRadius: radius * 0.4, endRadius: glowR)
        )

        // Listening: concentric mic-reactive rings.
        if state == .listening {
            let lv = min(1, max(0, micLevel))
            let r1 = radius * CGFloat(reduceMotion ? 1.15 : (1.02 + lv * 0.42))
            let ring1 = Path(ellipseIn: CGRect(x: center.x - r1, y: center.y - r1, width: r1 * 2, height: r1 * 2))
            ctx.stroke(ring1, with: .color(palette.primaryColor.opacity(0.75)), lineWidth: 1.6 * ringScale)
            if !reduceMotion {
                let r2 = radius * CGFloat(1.18 + lv * 0.56)
                let ring2 = Path(ellipseIn: CGRect(x: center.x - r2, y: center.y - r2, width: r2 * 2, height: r2 * 2))
                ctx.stroke(ring2, with: .color(palette.accentColor.opacity(0.40)), lineWidth: 1.1 * ringScale)
            }
        }

        // Waiting / Paused: unmistakable amber safety halo!
        if state == .waiting || state == .paused {
            let pulse = reduceMotion ? 1.0 : (1.0 + 0.05 * sin(time * 4.5))
            let r = radius * 1.24 * CGFloat(pulse)
            let halo = Path(ellipseIn: CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2))
            ctx.stroke(halo, with: .color(Theme.Palette.hold.opacity(0.32)), lineWidth: 4.0 * ringScale)
            ctx.stroke(halo, with: .color(Theme.Palette.hold), lineWidth: 2.0 * ringScale)
        }

        // Error: unmistakable crimson alert halo!
        if state == .error {
            let r = radius * 1.24
            let halo = Path(ellipseIn: CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2))
            ctx.stroke(halo, with: .color(Theme.Palette.cutaway.opacity(0.32)), lineWidth: 4.0 * ringScale)
            ctx.stroke(halo, with: .color(Theme.Palette.cutaway), lineWidth: 2.0 * ringScale)
        }

        // Done: expanding emerald celebration ring + sparkling confetti dots!
        if state == .done {
            let progress = burst.map { min(1.0, max(0.0, $0 / 0.65)) } ?? 0.35
            let ringR = radius * CGFloat(0.95 + 0.55 * progress)
            let alpha = max(0.25, 0.85 * (1.0 - progress * 0.65))
            let ring = Path(ellipseIn: CGRect(x: center.x - ringR, y: center.y - ringR, width: ringR * 2, height: ringR * 2))
            ctx.stroke(ring, with: .color(Theme.Palette.landed.opacity(alpha)), lineWidth: 2.0 * ringScale)

            let sparkR = radius * CGFloat(1.12 + 0.35 * progress)
            for i in 0..<6 {
                let angle = Double(i) * (.pi / 3.0) + 0.25
                let sx = center.x + CGFloat(cos(angle)) * sparkR
                let sy = center.y + CGFloat(sin(angle)) * sparkR
                let star = CompanionGeometry.fourPointStar(
                    center: CGPoint(x: sx, y: sy),
                    outerRadius: 2.1 * sparkScale,
                    innerRadius: 0.65 * sparkScale,
                    rotation: angle
                )
                let col = i.isMultiple(of: 2) ? Theme.Palette.landed : palette.accentColor
                ctx.fill(star, with: .color(col.opacity(alpha)))
            }
        }
    }

    static func drawFrontEffects(
        in ctx: inout GraphicsContext,
        center: CGPoint,
        radius: CGFloat,
        u: CGFloat,
        palette: CompanionPalette,
        state: BuddyState,
        time: Double,
        burst: Double?,
        reduceMotion: Bool,
        increaseContrast: Bool
    ) {
        let sparkScale = CompanionScale.sparkle(u)
        let badgeScale = CompanionScale.badge(u)
        let badgeCenter = CGPoint(
            x: center.x + 8.3 * u + 2.9 * badgeScale,
            y: center.y + 7.8 * u + 2.8 * badgeScale
        )

        // Thinking: 3 orbiting sparkles circling smoothly around the companion.
        if state == .thinking {
            let baseAngle = reduceMotion ? 0.4 : time * 2.8
            for i in 0..<3 {
                let a = baseAngle + Double(i) * (2.0 * .pi / 3.0)
                let ox = center.x + CGFloat(cos(a)) * radius * 1.24
                let oy = center.y + CGFloat(sin(a)) * radius * 1.18
                let starR = (i == 0 ? 2.4 : 1.8) * sparkScale
                let star = CompanionGeometry.fourPointStar(center: CGPoint(x: ox, y: oy), outerRadius: starR, innerRadius: starR * 0.32, rotation: a)
                ctx.fill(star, with: .color(palette.accentColor))
                let core = Path(ellipseIn: CGRect(x: ox - 0.7 * sparkScale, y: oy - 0.7 * sparkScale, width: 1.4 * sparkScale, height: 1.4 * sparkScale))
                ctx.fill(core, with: .color(.white))
            }
        }

        // Waiting / Paused: crisp amber pause glyph badge in bottom-right corner.
        if state == .waiting || state == .paused {
            let bc = badgeCenter
            let r = 5.4 * badgeScale
            let badge = Path(ellipseIn: CGRect(x: bc.x - r, y: bc.y - r, width: r * 2, height: r * 2))
            ctx.fill(badge, with: .color(Theme.Palette.hold))
            ctx.stroke(badge, with: .color(.white), lineWidth: (increaseContrast ? 1.8 : 1.3) * badgeScale)
            let barW = 1.55 * badgeScale
            let barH = 4.8 * badgeScale
            let leftBar = Path(roundedRect: CGRect(x: bc.x - 2.3 * badgeScale, y: bc.y - barH / 2, width: barW, height: barH), cornerRadius: 0.6 * badgeScale)
            let rightBar = Path(roundedRect: CGRect(x: bc.x + 0.75 * badgeScale, y: bc.y - barH / 2, width: barW, height: barH), cornerRadius: 0.6 * badgeScale)
            ctx.fill(leftBar, with: .color(.white))
            ctx.fill(rightBar, with: .color(.white))
        }

        // Error: crisp crimson '!' alert badge in bottom-right corner.
        if state == .error {
            let bc = badgeCenter
            let r = 5.4 * badgeScale
            let badge = Path(ellipseIn: CGRect(x: bc.x - r, y: bc.y - r, width: r * 2, height: r * 2))
            ctx.fill(badge, with: .color(Theme.Palette.cutaway))
            ctx.stroke(badge, with: .color(.white), lineWidth: (increaseContrast ? 1.8 : 1.3) * badgeScale)
            let stem = Path(roundedRect: CGRect(x: bc.x - 0.85 * badgeScale, y: bc.y - 2.8 * badgeScale, width: 1.7 * badgeScale, height: 3.5 * badgeScale), cornerRadius: 0.7 * badgeScale)
            let dot = Path(ellipseIn: CGRect(x: bc.x - 0.9 * badgeScale, y: bc.y + 1.3 * badgeScale, width: 1.8 * badgeScale, height: 1.8 * badgeScale))
            ctx.fill(stem, with: .color(.white))
            ctx.fill(dot, with: .color(.white))
        }

        // Done: small emerald checkmark badge when burst is active or resting in done state.
        if state == .done, (burst ?? 0) < 1.5 {
            let bc = badgeCenter
            let r = 5.0 * badgeScale
            let badge = Path(ellipseIn: CGRect(x: bc.x - r, y: bc.y - r, width: r * 2, height: r * 2))
            ctx.fill(badge, with: .color(Theme.Palette.landed))
            ctx.stroke(badge, with: .color(.white), lineWidth: 1.2 * badgeScale)
            var check = Path()
            check.move(to: CGPoint(x: bc.x - 2.2 * badgeScale, y: bc.y + 0.1 * badgeScale))
            check.addLine(to: CGPoint(x: bc.x - 0.5 * badgeScale, y: bc.y + 1.8 * badgeScale))
            check.addLine(to: CGPoint(x: bc.x + 2.4 * badgeScale, y: bc.y - 1.7 * badgeScale))
            ctx.stroke(check, with: .color(.white), style: StrokeStyle(lineWidth: 1.6 * badgeScale, lineCap: .round, lineJoin: .round))
        }
    }

    /// Crisp directional pointer pip with its exact sharp tip anchored at `(3, 3)`
    /// (matching `Theme.Buddy.tip` across all companion sizes) and a gently capped scale
    /// so Large and Extra Large companions keep a sleek, proportionate click tip.
    static func drawPointerPip(
        in ctx: inout GraphicsContext,
        u: CGFloat,
        palette: CompanionPalette,
        state: BuddyState,
        increaseContrast: Bool
    ) {
        let pipTop: Color
        let pipBottom: Color
        switch state {
        case .waiting, .paused:
            pipTop = Theme.Palette.hold
            pipBottom = Theme.Palette.holdDeep
        case .error:
            pipTop = Theme.Palette.cutaway
            pipBottom = Color(red: 0.62, green: 0.08, blue: 0.22)
        default:
            pipTop = palette.accentColor
            pipBottom = palette.primaryColor
        }

        let pipScale = CompanionScale.pointerPip(u)
        let tip = CGPoint(x: min(3.0, 3.0 * u), y: min(3.0, 3.0 * u))

        var pip = Path()
        pip.move(to: tip)
        pip.addLine(to: CGPoint(x: tip.x + 6.8 * pipScale, y: tip.y + 2.5 * pipScale))
        pip.addQuadCurve(
            to: CGPoint(x: tip.x + 4.1 * pipScale, y: tip.y + 4.1 * pipScale),
            control: CGPoint(x: tip.x + 4.9 * pipScale, y: tip.y + 3.2 * pipScale)
        )
        pip.addQuadCurve(
            to: CGPoint(x: tip.x + 2.5 * pipScale, y: tip.y + 6.8 * pipScale),
            control: CGPoint(x: tip.x + 3.2 * pipScale, y: tip.y + 4.9 * pipScale)
        )
        pip.closeSubpath()

        // Dark outer contrast hairline so the pointer tip reads crisply on bright white windows too.
        ctx.stroke(
            pip,
            with: .color(Color.black.opacity(increaseContrast ? 0.85 : 0.45)),
            style: StrokeStyle(lineWidth: (increaseContrast ? 2.4 : 1.8) * pipScale, lineJoin: .round)
        )
        ctx.stroke(pip, with: .color(.white.opacity(0.95)), style: StrokeStyle(lineWidth: 1.1 * pipScale, lineJoin: .round))
        let grad = Gradient(colors: [pipTop, pipBottom])
        ctx.fill(
            pip,
            with: .linearGradient(
                grad,
                startPoint: tip,
                endPoint: CGPoint(x: tip.x + 6.0 * pipScale, y: tip.y + 6.0 * pipScale)
            )
        )
    }
}

// MARK: - Geometric Path Helpers

private enum CompanionGeometry {
    static func fourPointStar(center: CGPoint, outerRadius: CGFloat, innerRadius: CGFloat, rotation: Double) -> Path {
        var path = Path()
        for i in 0..<8 {
            let angle = rotation + Double(i) * (.pi / 4.0)
            let r = i.isMultiple(of: 2) ? outerRadius : innerRadius
            let pt = CGPoint(x: center.x + CGFloat(cos(angle)) * r, y: center.y + CGFloat(sin(angle)) * r)
            if i == 0 {
                path.move(to: pt)
            } else {
                path.addLine(to: pt)
            }
        }
        path.closeSubpath()
        return path
    }

    static func puffyFivePointStar(center: CGPoint, outerRadius: CGFloat, innerRadius: CGFloat) -> Path {
        var vertices: [CGPoint] = []
        vertices.reserveCapacity(10)
        for i in 0..<10 {
            let angle = -.pi / 2.0 + Double(i) * (.pi / 5.0)
            let r = i.isMultiple(of: 2) ? outerRadius : innerRadius
            vertices.append(CGPoint(x: center.x + CGFloat(cos(angle)) * r, y: center.y + CGFloat(sin(angle)) * r))
        }
        var path = Path()
        for i in 0..<10 {
            let prev = vertices[(i + 9) % 10]
            let curr = vertices[i]
            let next = vertices[(i + 1) % 10]
            let mid1 = CGPoint(x: (prev.x + curr.x) / 2, y: (prev.y + curr.y) / 2)
            let mid2 = CGPoint(x: (curr.x + next.x) / 2, y: (curr.y + next.y) / 2)
            if i == 0 {
                path.move(to: mid1)
            }
            path.addQuadCurve(to: mid2, control: curr)
        }
        path.closeSubpath()
        return path
    }
}
