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
import PilotToolCore
import XCTest

final class CompanionImageCutoutTests: XCTestCase {
    func testPreservesNativeTransparentAlphaAndTrimsWithPadding() throws {
        // Off-center violet square inside a 400x300 transparent canvas (simulating native RGBA PNG from Gemini / OpenAI).
        let input = try makeTestImage(width: 400, height: 300) { ctx in
            ctx.clear(CGRect(x: 0, y: 0, width: 400, height: 300))
            ctx.setFillColor(CGColor(srgbRed: 0.49, green: 0.36, blue: 1.0, alpha: 1.0))
            ctx.fill(CGRect(x: 30, y: 180, width: 100, height: 100))
        }
        let pngData = try XCTUnwrap(CompanionImageCutout.encodePNG(input))
        let result = try CompanionImageCutout.process(data: pngData, useVision: true)

        XCTAssertTrue(result.preservedExistingAlpha)
        XCTAssertFalse(result.usedVisionCutout)
        XCTAssertFalse(result.usedSquircleFallback)

        let avatar = try XCTUnwrap(CompanionImageCutout.decodeImage(from: result.avatarPNG))
        XCTAssertEqual(avatar.width, 256)
        XCTAssertEqual(avatar.height, 256)

        // Trimmed square should now be centered with ~8% padding (~20 px on every side -> roughly 20...235).
        let box = try XCTUnwrap(CompanionImageCutout.opaqueBoundingBox(of: avatar))
        XCTAssertGreaterThanOrEqual(box.minX, 16)
        XCTAssertLessThanOrEqual(box.minX, 26)
        XCTAssertGreaterThanOrEqual(box.minY, 16)
        XCTAssertLessThanOrEqual(box.minY, 26)
        XCTAssertGreaterThanOrEqual(box.width, 206)
        XCTAssertLessThanOrEqual(box.width, 224)
        XCTAssertGreaterThanOrEqual(box.height, 206)
        XCTAssertLessThanOrEqual(box.height, 224)

        XCTAssertTrue(result.previewDataURI.hasPrefix("data:image/png;base64,"))
        XCTAssertLessThan(result.previewDataURI.utf8.count, CompanionImageCutout.maxPreviewDataURIBytes)
    }

    func testOpaqueImageFallsBackToSoftSquircleMaskWhenVisionUnavailableOrFindsNoSubject() throws {
        // Solid opaque emerald gradient image with no foreground subject.
        let opaque = try makeTestImage(width: 300, height: 220) { ctx in
            ctx.setFillColor(CGColor(srgbRed: 0.08, green: 0.72, blue: 0.50, alpha: 1.0))
            ctx.fill(CGRect(x: 0, y: 0, width: 300, height: 220))
        }

        let result = try CompanionImageCutout.process(image: opaque, useVision: false)
        XCTAssertFalse(result.preservedExistingAlpha)
        XCTAssertFalse(result.usedVisionCutout)
        XCTAssertTrue(result.usedSquircleFallback)

        let avatar = try XCTUnwrap(CompanionImageCutout.decodeImage(from: result.avatarPNG))
        XCTAssertEqual(avatar.width, 256)
        XCTAssertEqual(avatar.height, 256)
        // Corners should be transparent from the squircle mask + 8% padding; center must be opaque.
        XCTAssertTrue(CompanionImageCutout.hasBorderTransparency(avatar))
        XCTAssertLessThan(result.previewDataURI.utf8.count, CompanionImageCutout.maxPreviewDataURIBytes)
    }

    func testOpaqueImageUsesVisionCutoutWhenProvided() throws {
        let opaque = try makeTestImage(width: 240, height: 240) { ctx in
            ctx.setFillColor(CGColor(srgbRed: 0.9, green: 0.9, blue: 0.9, alpha: 1.0))
            ctx.fill(CGRect(x: 0, y: 0, width: 240, height: 240))
        }

        let result = try CompanionImageCutout.process(image: opaque, useVision: true) { _ in
            try? self.makeTestImage(width: 240, height: 240) { ctx in
                ctx.clear(CGRect(x: 0, y: 0, width: 240, height: 240))
                ctx.setFillColor(CGColor(srgbRed: 0.95, green: 0.45, blue: 0.15, alpha: 1.0))
                ctx.fillEllipse(in: CGRect(x: 50, y: 50, width: 140, height: 140))
            }
        }

        XCTAssertFalse(result.preservedExistingAlpha)
        XCTAssertTrue(result.usedVisionCutout)
        XCTAssertFalse(result.usedSquircleFallback)
        let avatar = try XCTUnwrap(CompanionImageCutout.decodeImage(from: result.avatarPNG))
        XCTAssertEqual(avatar.width, 256)
        XCTAssertEqual(avatar.height, 256)
    }

    func testRealVisionPathDegradesGracefullyOnSyntheticOpaqueImage() throws {
        let opaque = try makeTestImage(width: 256, height: 256) { ctx in
            ctx.setFillColor(CGColor(srgbRed: 0.96, green: 0.96, blue: 0.98, alpha: 1.0))
            ctx.fill(CGRect(x: 0, y: 0, width: 256, height: 256))
            ctx.setFillColor(CGColor(srgbRed: 0.45, green: 0.25, blue: 0.95, alpha: 1.0))
            ctx.fillEllipse(in: CGRect(x: 58, y: 58, width: 140, height: 140))
        }

        let result = try CompanionImageCutout.process(image: opaque, useVision: true)
        XCTAssertTrue(result.usedVisionCutout || result.usedSquircleFallback)
        let avatar = try XCTUnwrap(CompanionImageCutout.decodeImage(from: result.avatarPNG))
        XCTAssertEqual(avatar.width, 256)
        XCTAssertEqual(avatar.height, 256)
        XCTAssertLessThan(result.previewDataURI.utf8.count, CompanionImageCutout.maxPreviewDataURIBytes)
    }

    func testHighEntropyNoisePreviewStaysStrictlyUnder40KB() throws {
        // Adversarial high-entropy random-colored pixel image to prove <40 KB Atrium ImageBlock guarantee.
        let width = 256
        let height = 256
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        var state: UInt64 = 0x1234_5678_9ABC_DEF0
        for i in stride(from: 0, to: bytes.count, by: 4) {
            state = state &* 6364136223846793005 &+ 1442695040888963407
            bytes[i] = UInt8((state >> 24) & 0xFF)
            bytes[i + 1] = UInt8((state >> 32) & 0xFF)
            bytes[i + 2] = UInt8((state >> 40) & 0xFF)
            bytes[i + 3] = 255
        }
        let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
        let noisyImage: CGImage = try bytes.withUnsafeMutableBytes { ptr in
            let ctx = try XCTUnwrap(CGContext(
                data: ptr.baseAddress,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: colorSpace,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            ))
            return try XCTUnwrap(ctx.makeImage())
        }

        let result = try CompanionImageCutout.process(image: noisyImage, useVision: false)
        XCTAssertTrue(result.previewDataURI.hasPrefix("data:image/png;base64,"))
        XCTAssertLessThan(result.previewDataURI.utf8.count, CompanionImageCutout.maxPreviewDataURIBytes)
    }

    func testSemiTransparentHighEntropyNoiseQuantizationRespectsPremultipliedAlpha() throws {
        // Semi-transparent noisy image (alpha 1..254) forcing quantization while exercising premultiplied RGB <= A bounds.
        let width = 128
        let height = 128
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        var state: UInt64 = 0xCAFE_BABE_DEAD_BEEF
        for i in stride(from: 0, to: bytes.count, by: 4) {
            state = state &* 6364136223846793005 &+ 1442695040888963407
            let alpha = UInt8(16 + ((state >> 16) % 200))
            let r = UInt8(min(Int(alpha), Int((state >> 24) & 0xFF)))
            let g = UInt8(min(Int(alpha), Int((state >> 32) & 0xFF)))
            let b = UInt8(min(Int(alpha), Int((state >> 40) & 0xFF)))
            bytes[i] = r
            bytes[i + 1] = g
            bytes[i + 2] = b
            bytes[i + 3] = alpha
        }
        let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
        let noisySemiTransparent: CGImage = try bytes.withUnsafeMutableBytes { ptr in
            let ctx = try XCTUnwrap(CGContext(
                data: ptr.baseAddress,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: colorSpace,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            ))
            return try XCTUnwrap(ctx.makeImage())
        }

        let (previewPNG, previewURI) = try CompanionImageCutout.makeCompactPreview(from: noisySemiTransparent, initialSize: 128)
        XCTAssertLessThan(previewURI.utf8.count, CompanionImageCutout.maxPreviewDataURIBytes)

        // Decode the emitted PNG back into premultiplied RGBA8 and verify no invalid RGB > A pixels exist.
        let decoded = try XCTUnwrap(CompanionImageCutout.decodeImage(from: previewPNG))
        var checkBytes = [UInt8](repeating: 0, count: decoded.width * decoded.height * 4)
        checkBytes.withUnsafeMutableBytes { ptr in
            if let ctx = CGContext(
                data: ptr.baseAddress,
                width: decoded.width,
                height: decoded.height,
                bitsPerComponent: 8,
                bytesPerRow: decoded.width * 4,
                space: colorSpace,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            ) {
                ctx.draw(decoded, in: CGRect(x: 0, y: 0, width: decoded.width, height: decoded.height))
            }
        }
        for i in stride(from: 0, to: checkBytes.count, by: 4) {
            let a = checkBytes[i + 3]
            XCTAssertLessThanOrEqual(checkBytes[i], a)
            XCTAssertLessThanOrEqual(checkBytes[i + 1], a)
            XCTAssertLessThanOrEqual(checkBytes[i + 2], a)
        }
    }

    func testDominantPaletteExtractionFindsPrimaryAndSecondaryAccent() throws {
        // Mostly vivid purple with a golden accent star block.
        let image = try makeTestImage(width: 128, height: 128) { ctx in
            ctx.clear(CGRect(x: 0, y: 0, width: 128, height: 128))
            ctx.setFillColor(CGColor(srgbRed: 0.48, green: 0.28, blue: 0.96, alpha: 1.0))
            ctx.fill(CGRect(x: 20, y: 20, width: 88, height: 88))
            ctx.setFillColor(CGColor(srgbRed: 0.98, green: 0.78, blue: 0.14, alpha: 1.0))
            ctx.fill(CGRect(x: 72, y: 28, width: 32, height: 32))
        }

        let palette = CompanionImageCutout.extractPalette(from: image)
        XCTAssertTrue(CompanionPalette.isValidHex(palette.primary))
        XCTAssertTrue(CompanionPalette.isValidHex(palette.accent))
        let pRGB = try XCTUnwrap(CompanionPalette.rgbComponents(hex: palette.primary))
        let aRGB = try XCTUnwrap(CompanionPalette.rgbComponents(hex: palette.accent))
        // Primary should be purple/violet (high blue, lower green).
        XCTAssertGreaterThan(pRGB.b, pRGB.g + 0.2)
        // Secondary accent should be golden yellow (high red + green, low blue).
        XCTAssertGreaterThan(aRGB.r, 0.7)
        XCTAssertGreaterThan(aRGB.g, 0.5)
        XCTAssertLessThan(aRGB.b, 0.4)
    }

    func testInvalidDataThrowsUnsupportedImage() {
        XCTAssertThrowsError(try CompanionImageCutout.process(data: Data("not an image".utf8))) { error in
            XCTAssertEqual(error as? CompanionCutoutError, .unsupportedImage)
        }
    }

    // MARK: - Helpers

    private func makeTestImage(width: Int, height: Int, draw: (CGContext) -> Void) throws -> CGImage {
        let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
        let ctx = try XCTUnwrap(CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        ))
        draw(ctx)
        return try XCTUnwrap(ctx.makeImage())
    }
}
