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
import FreefallClient
import PilotToolCore
import SwiftUI
import XCTest

final class LivingCompanionRenderTests: XCTestCase {
    @MainActor
    func testAllTenSilhouettesRenderDistinctNonEmptyImagesWithPointerPip() throws {
        var digests: Set<Data> = []
        for silhouette in CompanionSilhouette.allCases {
            let traits = LivingTraits(silhouette: silhouette, eyes: .kawaii, mouth: .smile, headgear: .none, flair: .sparkles)
            let view = LivingCompanionView(
                traits: traits,
                palette: .cosmicPurple,
                state: .idle,
                size: 42,
                showPointerPip: true,
                reduceMotion: true
            )
            let img = try XCTUnwrap(CompanionPreviewRenderer.renderCGImage(view, size: CGSize(width: 42, height: 42), scale: 2.0))
            XCTAssertEqual(img.width, 84)
            XCTAssertEqual(img.height, 84)

            let pixels = try XCTUnwrap(rgbaPixels(img))
            let opaqueCount = countOpaquePixels(pixels)
            XCTAssertGreaterThan(opaqueCount, 600, "Silhouette \(silhouette) rendered too few pixels")

            // Verify directional pointer pip is present around (3...9, 3...9) pt -> (6...18, 6...18) px at 2x.
            let pipPixels = countOpaquePixels(pixels, width: img.width, rect: CGRect(x: 5, y: 5, width: 15, height: 15))
            XCTAssertGreaterThan(pipPixels, 10, "Pointer pip missing near (3, 3) for \(silhouette)")

            let png = try XCTUnwrap(CompanionImageCutout.encodePNG(img))
            digests.insert(png)
        }
        XCTAssertEqual(digests.count, CompanionSilhouette.allCases.count, "Every silhouette should produce a distinct render")
    }

    @MainActor
    func testAllBuddyStatesRenderDistinctExpressionsAndSafetyCues() throws {
        let traits = LivingTraits(silhouette: .owl, eyes: .starry, mouth: .beak, headgear: .none, flair: .wings)
        var rendered: [BuddyState: (CGImage, [UInt8])] = [:]

        for state in BuddyState.allCases {
            let view = LivingCompanionView(
                traits: traits,
                palette: .cosmicPurple,
                state: state,
                micLevel: state == .listening ? 0.75 : 0,
                time: 1.2,
                breath: 0.4,
                burst: state == .done ? 0.2 : nil,
                gazeOffset: state == .working ? CGSize(width: -1.8, height: -1.0) : .zero,
                size: 64,
                showPointerPip: true,
                reduceMotion: false
            )
            let img = try XCTUnwrap(CompanionPreviewRenderer.renderCGImage(view, size: CGSize(width: 64, height: 64), scale: 2.0))
            let pixels = try XCTUnwrap(rgbaPixels(img))
            rendered[state] = (img, pixels)
        }

        // Waiting / paused must include unmistakable amber pixels (safety halo + pause badge) even on a purple companion!
        let waitingAmber = countMatchingPixels(try XCTUnwrap(rendered[.waiting]).1) { r, g, b, a in
            a > 160 && r > 200 && g > 130 && g < 220 && b < 90
        }
        XCTAssertGreaterThan(waitingAmber, 80, "Waiting state must show unmistakable amber safety halo & pause badge")

        // Error must include unmistakable crimson pixels (error halo + '!' badge).
        let errorCrimson = countMatchingPixels(try XCTUnwrap(rendered[.error]).1) { r, g, b, a in
            a > 160 && r > 190 && g < 110 && b < 130
        }
        XCTAssertGreaterThan(errorCrimson, 80, "Error state must show unmistakable crimson error halo & alert badge")

        // Done must include emerald landed celebration pixels.
        let doneEmerald = countMatchingPixels(try XCTUnwrap(rendered[.done]).1) { r, g, b, a in
            a > 140 && g > 145 && r < 110 && b > 80 && b < 180
        }
        XCTAssertGreaterThan(doneEmerald, 60, "Done state must show emerald celebration burst")

        // Confirm key states differ visually from idle.
        let idlePNG = try XCTUnwrap(CompanionImageCutout.encodePNG(try XCTUnwrap(rendered[.idle]).0))
        for state in [BuddyState.listening, .thinking, .working, .waiting, .done, .error] {
            let png = try XCTUnwrap(CompanionImageCutout.encodePNG(try XCTUnwrap(rendered[state]).0))
            XCTAssertNotEqual(png, idlePNG, "State \(state) should render visually distinct from idle")
        }
    }

    func testBlinkCurveHonorsReduceMotion() {
        XCTAssertEqual(LivingCompanionView.blinkAmount(at: 3.80, reduceMotion: true), 0)
        XCTAssertEqual(LivingCompanionView.blinkAmount(at: 1.0, reduceMotion: false), 0)
        XCTAssertGreaterThan(LivingCompanionView.blinkAmount(at: 3.80, reduceMotion: false), 0.9)
    }

    @MainActor
    func testImageCompanionViewAndPreviewRendererProduceCompactAtriumPreviews() throws {
        // Synthesize a 256x256 transparent sprite.
        let spriteView = LivingCompanionView(
            traits: LivingTraits(silhouette: .fox, eyes: .catSlit, mouth: .cat, headgear: .wizardHat, flair: .sparkles),
            palette: .emberFox,
            state: .idle,
            size: 128,
            showPointerPip: false,
            reduceMotion: true
        )
        let spriteCG = try XCTUnwrap(CompanionPreviewRenderer.renderCGImage(spriteView, size: CGSize(width: 128, height: 128), scale: 2.0))

        // Render ImageCompanionView across key states.
        for state in [BuddyState.idle, .waiting, .error, .done] {
            let v = ImageCompanionView(
                image: spriteCG,
                palette: .emberFox,
                state: state,
                time: 0.8,
                burst: state == .done ? 0.2 : nil,
                size: 42,
                showPointerPip: true,
                reduceMotion: true
            )
            let rendered = try XCTUnwrap(CompanionPreviewRenderer.renderCGImage(v, size: CGSize(width: 42, height: 42), scale: 2.0))
            let pixels = try XCTUnwrap(rgbaPixels(rendered))
            XCTAssertGreaterThan(countOpaquePixels(pixels), 400)
        }

        // Verify CompanionPreviewRenderer produces valid <40 KB data URIs for .default, .living, and .image.
        let livingProfile = CompanionDesigner.designOffline(prompt: "cosmic purple owl named Luna with golden wings")
        let imageProfile = CompanionProfile(
            mode: .image,
            prompt: "painted fox",
            name: "Fennec",
            palette: .emberFox,
            trailStyle: .embers,
            imageFilename: "avatar.png",
            engineUsed: "gemini"
        )

        for (profile, img) in [
            (CompanionProfile.default, nil as CGImage?),
            (livingProfile, nil as CGImage?),
            (imageProfile, spriteCG as CGImage?),
        ] {
            let uri = try XCTUnwrap(CompanionPreviewRenderer.renderPreviewDataURI(profile: profile, avatarImage: img))
            XCTAssertTrue(uri.hasPrefix("data:image/png;base64,"))
            XCTAssertLessThan(uri.utf8.count, CompanionImageCutout.maxPreviewDataURIBytes)
        }
    }

    @MainActor
    func testAllFiveTrailStylesRenderDistinctVisibleTrails() throws {
        let samplePoints: [CompanionTrailPoint] = (0..<10).map { i in
            let t = Double(i) / 9.0
            return CompanionTrailPoint(
                point: CGPoint(x: 16 + t * 140, y: 40 - sin(t * .pi) * 20),
                size: CGFloat(3.5 + t * 5.0),
                alpha: 0.25 + t * 0.7
            )
        }

        var pngs: Set<Data> = []
        for style in CompanionTrailStyle.allCases {
            let view = Canvas { ctx, _ in
                CompanionTrailRenderer.draw(
                    in: &ctx,
                    points: samplePoints,
                    origin: .zero,
                    style: style,
                    palette: .cyberCyan,
                    time: 1.5
                )
            }
            let cg = try XCTUnwrap(CompanionPreviewRenderer.renderCGImage(view, size: CGSize(width: 180, height: 64), scale: 2.0))
            let pixels = try XCTUnwrap(rgbaPixels(cg))
            XCTAssertGreaterThan(countOpaquePixels(pixels), 120, "Trail style \(style) rendered empty")
            pngs.insert(try XCTUnwrap(CompanionImageCutout.encodePNG(cg)))
        }
        XCTAssertEqual(pngs.count, CompanionTrailStyle.allCases.count, "All 5 trail styles should render distinctly")
    }

    @MainActor
    func testOverlayBinderRegistersAndResetsFreefallHooks() {
        defer { CompanionOverlayBinder.apply(.default) }

        CompanionOverlayBinder.apply(.default)
        XCTAssertFalse(CompanionRendererRegistry.isCustomized)

        let luna = CompanionDesigner.designOffline(prompt: "cosmic purple owl named Luna with golden wings")
        CompanionOverlayBinder.apply(luna)
        XCTAssertTrue(CompanionRendererRegistry.isCustomized)
        XCTAssertEqual(Brand.name, "Luna")
        XCTAssertNotNil(CompanionRendererRegistry.theme?(.idle)?.renderTrail)
        XCTAssertNil(CompanionRendererRegistry.theme?(.waiting)?.glowColor, "Waiting state must defer to Freefall's amber safety glow")
        XCTAssertNil(CompanionRendererRegistry.theme?(.error)?.glowColor, "Error state must defer to Freefall's crimson error glow")

        CompanionOverlayBinder.apply(.default)
        XCTAssertFalse(CompanionRendererRegistry.isCustomized)
        XCTAssertEqual(Brand.name, "Pilot Under Test")
    }

    @MainActor
    func testDefaultPreviewIgnoresActiveCustomCompanionInRegistry() throws {
        defer { CompanionOverlayBinder.apply(.default) }

        // Render baseline .default with nothing registered.
        CompanionOverlayBinder.apply(.default)
        let baselinePNG = try XCTUnwrap(CompanionPreviewRenderer.renderPNG(profile: .default, size: 64, scale: 2.0))

        // Register a purple cosmic owl companion in CompanionRendererRegistry.
        let luna = CompanionDesigner.designOffline(prompt: "cosmic purple owl named Luna with golden wings")
        CompanionOverlayBinder.apply(luna)
        XCTAssertTrue(CompanionRendererRegistry.isCustomized)

        // Rendering .default while Luna is active must still render the exact orange droplet, not Luna!
        let duringCustomPNG = try XCTUnwrap(CompanionPreviewRenderer.renderPNG(profile: .default, size: 64, scale: 2.0))
        XCTAssertEqual(duringCustomPNG, baselinePNG, ".default preview must not inherit active custom companion from registry")

        let img = try XCTUnwrap(CompanionImageCutout.decodeImage(from: duringCustomPNG))
        let pixels = try XCTUnwrap(rgbaPixels(img))
        let orangePixels = countMatchingPixels(pixels) { r, g, b, a in
            a > 180 && r > 200 && g > 60 && g < 180 && b < 110
        }
        let purplePixels = countMatchingPixels(pixels) { r, g, b, a in
            a > 180 && b > 180 && Int(b) > Int(r) + 40 && g < 160
        }
        XCTAssertGreaterThan(orangePixels, 400, ".default preview should render upstream orange droplet")
        XCTAssertEqual(purplePixels, 0, ".default preview must not contain purple pixels from active custom companion")
    }

    @MainActor
    func testRenderShowcaseGridPNG() throws {
        let showcase = LivingCompanionShowcaseView()
        let canvasSize = CGSize(width: 1120, height: 736)
        let cg = try XCTUnwrap(CompanionPreviewRenderer.renderCGImage(showcase, size: canvasSize, scale: 2.0))
        let png = try XCTUnwrap(CompanionImageCutout.encodePNG(cg))

        XCTAssertEqual(cg.width, 2240)
        XCTAssertEqual(cg.height, 1472)
        XCTAssertGreaterThan(png.count, 40_000, "Showcase grid PNG should contain rich visual detail")

        // Export into Bazel undeclared outputs (hermetic!) and optional explicit path if provided.
        let env = ProcessInfo.processInfo.environment
        if let outDir = env["TEST_UNDECLARED_OUTPUTS_DIR"], !outDir.isEmpty {
            let outURL = URL(fileURLWithPath: outDir).appendingPathComponent("living-companion-showcase.png")
            try png.write(to: outURL)
        }
        if let explicitPath = env["COMPANION_SHOWCASE_OUT"], !explicitPath.isEmpty {
            let url = URL(fileURLWithPath: explicitPath)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try png.write(to: url)
        }
    }

    // MARK: - Pixel Inspection Helpers

    private func rgbaPixels(_ image: CGImage) -> [UInt8]? {
        let w = image.width
        let h = image.height
        guard w > 0, h > 0, let cs = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        var bytes = [UInt8](repeating: 0, count: w * h * 4)
        let ok = bytes.withUnsafeMutableBytes { ptr -> Bool in
            guard let base = ptr.baseAddress,
                  let ctx = CGContext(
                      data: base,
                      width: w,
                      height: h,
                      bitsPerComponent: 8,
                      bytesPerRow: w * 4,
                      space: cs,
                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
                  )
            else { return false }
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        return ok ? bytes : nil
    }

    private func countOpaquePixels(_ pixels: [UInt8]) -> Int {
        var count = 0
        for i in stride(from: 3, to: pixels.count, by: 4) where pixels[i] > 24 {
            count += 1
        }
        return count
    }

    private func countOpaquePixels(_ pixels: [UInt8], width: Int, rect: CGRect) -> Int {
        var count = 0
        let minX = max(0, Int(rect.minX))
        let maxX = min(width - 1, Int(rect.maxX))
        let height = pixels.count / (width * 4)
        let minY = max(0, Int(rect.minY))
        let maxY = min(height - 1, Int(rect.maxY))
        for y in minY...maxY {
            for x in minX...maxX where pixels[(y * width + x) * 4 + 3] > 24 {
                count += 1
            }
        }
        return count
    }

    private func countMatchingPixels(_ pixels: [UInt8], predicate: (UInt8, UInt8, UInt8, UInt8) -> Bool) -> Int {
        var count = 0
        for i in stride(from: 0, to: pixels.count, by: 4) {
            if predicate(pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]) {
                count += 1
            }
        }
        return count
    }
}

// MARK: - Visual Proof Showcase Poster

private struct ShowcaseSpecimen: Identifiable {
    let id: String
    let title: String
    let subtitle: String
    let traits: LivingTraits
    let palette: CompanionPalette
    let trail: CompanionTrailStyle
}

private struct LivingCompanionShowcaseView: View {
    private let heroes: [ShowcaseSpecimen] = [
        ShowcaseSpecimen(
            id: "luna",
            title: "Luna",
            subtitle: "Cosmic Owl • Wings • Starry",
            traits: LivingTraits(silhouette: .owl, eyes: .starry, mouth: .beak, headgear: .halo, flair: .wings),
            palette: .cosmicPurple,
            trail: .sparkles
        ),
        ShowcaseSpecimen(
            id: "mochi",
            title: "Mochi",
            subtitle: "Mint Plush • Crown • Blush",
            traits: LivingTraits(silhouette: .plush, eyes: .kawaii, mouth: .smile, headgear: .crown, flair: .blush),
            palette: .mintPlush,
            trail: .dots
        ),
        ShowcaseSpecimen(
            id: "byte",
            title: "Byte",
            subtitle: "Cyber Robot • Antenna • Rings",
            traits: LivingTraits(silhouette: .robot, eyes: .visor, mouth: .visor, headgear: .antenna, flair: .cyberRings),
            palette: .cyberCyan,
            trail: .neon
        ),
        ShowcaseSpecimen(
            id: "ember",
            title: "Ember",
            subtitle: "Kitsune Fox • Scarf • CatSlit",
            traits: LivingTraits(silhouette: .fox, eyes: .catSlit, mouth: .cat, headgear: .leaf, flair: .scarf),
            palette: .emberFox,
            trail: .embers
        ),
        ShowcaseSpecimen(
            id: "pip",
            title: "Pip",
            subtitle: "Chibi Dragon • Horns • Flame",
            traits: LivingTraits(silhouette: .dragon, eyes: .catSlit, mouth: .smile, headgear: .horns, flair: .flame),
            palette: .crimsonDragon,
            trail: .embers
        ),
        ShowcaseSpecimen(
            id: "wisp",
            title: "Wisp",
            subtitle: "Wizard Ghost • Hat • Sparkles",
            traits: LivingTraits(silhouette: .ghost, eyes: .kawaii, mouth: .none, headgear: .wizardHat, flair: .sparkles),
            palette: .moonstoneMist,
            trail: .bubbles
        ),
    ]

    private let allSilhouettes: [(CompanionSilhouette, CompanionPalette, LivingTraits)] = [
        (.plush, .mintPlush, LivingTraits(silhouette: .plush, eyes: .kawaii, mouth: .smile, headgear: .bow, flair: .blush)),
        (.orb, .oceanBlue, LivingTraits(silhouette: .orb, eyes: .starry, mouth: .none, headgear: .halo, flair: .sparkles)),
        (.drop, .pilotDefault, LivingTraits(silhouette: .drop, eyes: .kawaii, mouth: .smile, headgear: .leaf, flair: .blush)),
        (.cat, .sakuraPink, LivingTraits(silhouette: .cat, eyes: .catSlit, mouth: .cat, headgear: .headphones, flair: .blush)),
        (.fox, .emberFox, LivingTraits(silhouette: .fox, eyes: .catSlit, mouth: .cat, headgear: .none, flair: .scarf)),
        (.owl, .cosmicPurple, LivingTraits(silhouette: .owl, eyes: .round, mouth: .beak, headgear: .none, flair: .wings)),
        (.robot, .cyberCyan, LivingTraits(silhouette: .robot, eyes: .visor, mouth: .visor, headgear: .antenna, flair: .cyberRings)),
        (.ghost, .moonstoneMist, LivingTraits(silhouette: .ghost, eyes: .kawaii, mouth: .none, headgear: .wizardHat, flair: .sparkles)),
        (.dragon, .crimsonDragon, LivingTraits(silhouette: .dragon, eyes: .catSlit, mouth: .smile, headgear: .horns, flair: .flame)),
        (.star, .solarGold, LivingTraits(silhouette: .star, eyes: .starry, mouth: .smile, headgear: .crown, flair: .sparkles)),
    ]

    var body: some View {
        ZStack {
            LinearGradient(
                colors: [Color(red: 0.06, green: 0.07, blue: 0.12), Color(red: 0.10, green: 0.11, blue: 0.18)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )

            VStack(alignment: .leading, spacing: 20) {
                // Header
                HStack(alignment: .firstTextBaseline) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Vitruvian Pilot: Living Character Engine")
                            .font(.system(size: 26, weight: .bold, design: .rounded))
                            .foregroundStyle(.white)
                        Text("60 Hz pure SwiftUI + Core Graphics vector silhouettes, headgear, flair, gaze tracking, and safety states")
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(Color.white.opacity(0.68))
                    }
                    Spacer()
                    Text("10 Silhouettes • 10 Headgear • 9 Flair • 8 States • 5 Trails")
                        .font(.system(size: 11, weight: .semibold, design: .monospaced))
                        .foregroundStyle(Color(red: 0.77, green: 0.71, blue: 1.0))
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(Capsule().fill(Color.white.opacity(0.08)))
                }

                // Section 1: 6 Hero Companions (Dark + Light surface comparison)
                VStack(alignment: .leading, spacing: 10) {
                    Text("FEATURED COMPANIONS (DARK & LIGHT WALLPAPER LEGIBILITY)")
                        .font(.system(size: 11, weight: .bold, design: .monospaced))
                        .foregroundStyle(Color.white.opacity(0.55))

                    HStack(spacing: 14) {
                        ForEach(heroes) { hero in
                            VStack(spacing: 10) {
                                HStack(spacing: 10) {
                                    // Dark surface cell
                                    ZStack {
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                                            .fill(Color(red: 0.08, green: 0.09, blue: 0.15))
                                        LivingCompanionView(
                                            traits: hero.traits,
                                            palette: hero.palette,
                                            state: .idle,
                                            time: 1.2,
                                            breath: 0.5,
                                            gazeOffset: CGSize(width: -1.0, height: -0.5),
                                            size: 64,
                                            showPointerPip: true,
                                            reduceMotion: false
                                        )
                                    }
                                    .frame(width: 72, height: 72)

                                    // Light surface cell
                                    ZStack {
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                                            .fill(Color(red: 0.95, green: 0.96, blue: 0.98))
                                        LivingCompanionView(
                                            traits: hero.traits,
                                            palette: hero.palette,
                                            state: .idle,
                                            time: 1.2,
                                            breath: 0.5,
                                            gazeOffset: CGSize(width: 1.0, height: 0.0),
                                            size: 64,
                                            showPointerPip: true,
                                            reduceMotion: false
                                        )
                                    }
                                    .frame(width: 72, height: 72)
                                }

                                VStack(spacing: 2) {
                                    Text(hero.title)
                                        .font(.system(size: 14, weight: .bold, design: .rounded))
                                        .foregroundStyle(.white)
                                    Text(hero.subtitle)
                                        .font(.system(size: 10, weight: .medium))
                                        .foregroundStyle(Color.white.opacity(0.65))
                                        .lineLimit(1)
                                }
                            }
                            .padding(10)
                            .background(
                                RoundedRectangle(cornerRadius: 16, style: .continuous)
                                    .fill(Color.white.opacity(0.05))
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                                            .stroke(Color.white.opacity(0.10), lineWidth: 1)
                                    )
                            )
                        }
                    }
                }

                // Section 2: All 10 Silhouettes Strip
                VStack(alignment: .leading, spacing: 10) {
                    Text("ALL 10 SCULPTED SILHOUETTES (WITH HEADGEAR & FLAIR)")
                        .font(.system(size: 11, weight: .bold, design: .monospaced))
                        .foregroundStyle(Color.white.opacity(0.55))

                    HStack(spacing: 10) {
                        ForEach(allSilhouettes, id: \.0.rawValue) { silhouette, palette, traits in
                            VStack(spacing: 6) {
                                LivingCompanionView(
                                    traits: traits,
                                    palette: palette,
                                    state: .idle,
                                    time: 0.6,
                                    breath: 0.35,
                                    size: 74,
                                    showPointerPip: false,
                                    reduceMotion: false
                                )
                                Text(silhouette.rawValue)
                                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                    .foregroundStyle(Color.white.opacity(0.85))
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 10)
                            .background(
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .fill(Color.white.opacity(0.045))
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                                            .stroke(Color.white.opacity(0.09), lineWidth: 1)
                                    )
                            )
                        }
                    }
                }

                // Section 3: All 8 BuddyState Expressions + Safety Cues
                VStack(alignment: .leading, spacing: 10) {
                    Text("ALL 8 BUDDY STATES (EXPRESSIONS, MIC RINGS, THINKING ORBIT, AMBER SAFETY HALO, CRIMSON ERROR)")
                        .font(.system(size: 11, weight: .bold, design: .monospaced))
                        .foregroundStyle(Color.white.opacity(0.55))

                    HStack(spacing: 12) {
                        ForEach(BuddyState.allCases, id: \.rawValue) { st in
                            VStack(spacing: 6) {
                                LivingCompanionView(
                                    traits: LivingTraits(silhouette: .owl, eyes: .starry, mouth: .beak, headgear: .none, flair: .wings),
                                    palette: .cosmicPurple,
                                    state: st,
                                    micLevel: st == .listening ? 0.85 : 0,
                                    time: 1.4,
                                    breath: 0.5,
                                    burst: st == .done ? 0.2 : nil,
                                    gazeOffset: st == .working ? CGSize(width: -1.8, height: -1.2) : .zero,
                                    size: 76,
                                    showPointerPip: true,
                                    reduceMotion: false
                                )
                                Text(st.rawValue)
                                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                    .foregroundStyle(stateLabelColor(st))
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 10)
                            .background(
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .fill(Color.white.opacity(0.05))
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                                            .stroke(stateBorderColor(st), lineWidth: 1.2)
                                    )
                            )
                        }
                    }
                }

                // Section 4: All 5 Particle Trail Styles
                VStack(alignment: .leading, spacing: 10) {
                    Text("ALL 5 CUSTOM FLIGHT PARTICLE TRAILS")
                        .font(.system(size: 11, weight: .bold, design: .monospaced))
                        .foregroundStyle(Color.white.opacity(0.55))

                    HStack(spacing: 12) {
                        ForEach(trailShowcaseItems, id: \.0.rawValue) { style, palette in
                            VStack(spacing: 6) {
                                Canvas { ctx, sz in
                                    let points = Self.showcaseTrailPoints(in: sz)
                                    CompanionTrailRenderer.draw(in: &ctx, points: points, origin: .zero, style: style, palette: palette, time: 1.2)
                                }
                                .frame(height: 52)

                                Text(style.rawValue)
                                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                    .foregroundStyle(Color.white.opacity(0.8))
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 8)
                            .padding(.horizontal, 6)
                            .background(
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .fill(Color.white.opacity(0.045))
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                                            .stroke(Color.white.opacity(0.09), lineWidth: 1)
                                    )
                            )
                        }
                    }
                }
            }
            .padding(28)
        }
    }

    private static func showcaseTrailPoints(in sz: CGSize) -> [CompanionTrailPoint] {
        (0..<11).map { i in
            let t = Double(i) / 10.0
            let x = 16.0 + t * Double(sz.width - 32.0)
            let y = Double(sz.height) * 0.62 - sin(t * .pi) * 16.0
            return CompanionTrailPoint(
                point: CGPoint(x: x, y: y),
                size: CGFloat(3.0 + t * 5.2),
                alpha: 0.22 + t * 0.78
            )
        }
    }

    private var trailShowcaseItems: [(CompanionTrailStyle, CompanionPalette)] {
        [
            (.dots, .mintPlush),
            (.sparkles, .cosmicPurple),
            (.bubbles, .oceanBlue),
            (.embers, .emberFox),
            (.neon, .cyberCyan),
        ]
    }

    private func stateLabelColor(_ state: BuddyState) -> Color {
        switch state {
        case .waiting, .paused: return Color(red: 1.0, green: 0.75, blue: 0.22)
        case .error: return Color(red: 1.0, green: 0.40, blue: 0.50)
        case .done: return Color(red: 0.28, green: 0.84, blue: 0.58)
        default: return Color.white.opacity(0.88)
        }
    }

    private func stateBorderColor(_ state: BuddyState) -> Color {
        switch state {
        case .waiting, .paused: return Color(red: 1.0, green: 0.72, blue: 0.15).opacity(0.55)
        case .error: return Color(red: 0.95, green: 0.28, blue: 0.42).opacity(0.55)
        case .done: return Color(red: 0.22, green: 0.80, blue: 0.54).opacity(0.45)
        default: return Color.white.opacity(0.10)
        }
    }
}
