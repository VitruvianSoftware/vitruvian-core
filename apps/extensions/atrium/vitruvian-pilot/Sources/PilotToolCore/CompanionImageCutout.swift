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
import CoreImage
import Foundation
import ImageIO
import UniformTypeIdentifiers
import Vision

public enum CompanionCutoutError: Error, Equatable, LocalizedError, Sendable {
    case unsupportedImage
    case emptyImage
    case encodingFailed

    public var errorDescription: String? {
        switch self {
        case .unsupportedImage: return "Could not decode image (expected PNG, JPEG, WebP, or HEIC)."
        case .emptyImage: return "Image has zero width or height."
        case .encodingFailed: return "Could not encode processed companion PNG."
        }
    }
}

/// Output of `CompanionImageCutout.process(...)`, ready to persist and display in Atrium.
public struct CompanionCutoutResult: Equatable, Sendable {
    /// Normalized 256x256 RGBA PNG bytes for `<ToolData>/companion/avatar.png`.
    public let avatarPNG: Data
    /// Compact RGBA PNG bytes for Atrium's inline `ImageBlock` preview.
    public let previewPNG: Data
    /// Base64 PNG data URI (`data:image/png;base64,...`), strictly under 40 KB.
    public let previewDataURI: String
    /// `true` when the input already had transparent borders and kept its native alpha channel.
    public let preservedExistingAlpha: Bool
    /// `true` when macOS Vision foreground segmentation removed the background.
    public let usedVisionCutout: Bool
    /// `true` when the soft squircle sticker mask fallback was applied.
    public let usedSquircleFallback: Bool
    /// Harmonious 5-color palette extracted from saturated foreground pixels.
    public let extractedPalette: CompanionPalette

    public init(
        avatarPNG: Data,
        previewPNG: Data,
        previewDataURI: String,
        preservedExistingAlpha: Bool,
        usedVisionCutout: Bool,
        usedSquircleFallback: Bool,
        extractedPalette: CompanionPalette
    ) {
        self.avatarPNG = avatarPNG
        self.previewPNG = previewPNG
        self.previewDataURI = previewDataURI
        self.preservedExistingAlpha = preservedExistingAlpha
        self.usedVisionCutout = usedVisionCutout
        self.usedSquircleFallback = usedSquircleFallback
        self.extractedPalette = extractedPalette
    }
}

/// Decodes PNG/JPEG/WebP/HEIC images, preserves native RGBA transparency or runs on-device
/// macOS 14+ Vision foreground segmentation (with soft squircle fallback), trims & pads
/// to a centered 256x256 RGBA PNG + compact <40 KB Atrium preview, and extracts a palette.
public enum CompanionImageCutout {
    public static let avatarPixelSize = 256
    public static let previewPixelSize = 128
    public static let paddingFraction: CGFloat = 0.08
    /// Hard byte ceiling for the complete `data:image/png;base64,...` Atrium `ImageBlock` string.
    public static let maxPreviewDataURIBytes = 40_000

    /// Processes raw PNG, JPEG, WebP, or HEIC image bytes.
    public static func process(
        data: Data,
        useVision: Bool = true,
        visionCutoutOverride: ((CGImage) -> CGImage?)? = nil
    ) throws -> CompanionCutoutResult {
        guard let image = decodeImage(from: data) else {
            throw CompanionCutoutError.unsupportedImage
        }
        return try process(image: image, useVision: useVision, visionCutoutOverride: visionCutoutOverride)
    }

    /// Processes an image file on disk.
    public static func process(
        url: URL,
        useVision: Bool = true,
        visionCutoutOverride: ((CGImage) -> CGImage?)? = nil
    ) throws -> CompanionCutoutResult {
        let data = try Data(contentsOf: url)
        return try process(data: data, useVision: useVision, visionCutoutOverride: visionCutoutOverride)
    }

    /// Processes a decoded `CGImage` through alpha detection, optional cutout, trim/pad, encoding, and palette extraction.
    public static func process(
        image: CGImage,
        useVision: Bool = true,
        visionCutoutOverride: ((CGImage) -> CGImage?)? = nil
    ) throws -> CompanionCutoutResult {
        guard image.width > 0, image.height > 0 else {
            throw CompanionCutoutError.emptyImage
        }

        let preservedAlpha = hasBorderTransparency(image)
        var usedVision = false
        var usedSquircle = false
        let foreground: CGImage

        if preservedAlpha {
            foreground = image
        } else {
            let cut: CGImage?
            if let override = visionCutoutOverride {
                cut = override(image)
            } else if useVision {
                cut = performVisionForegroundCutout(image)
            } else {
                cut = nil
            }

            if let cut, hasMeaningfulCutout(cut) {
                foreground = cut
                usedVision = true
            } else {
                foreground = applySoftSquircleMask(to: image) ?? image
                usedSquircle = true
            }
        }

        guard let normalized = trimAndNormalize(foreground, size: avatarPixelSize, paddingFraction: paddingFraction),
              let avatarPNG = encodePNG(normalized)
        else {
            throw CompanionCutoutError.encodingFailed
        }

        let (previewPNG, previewDataURI) = try makeCompactPreview(from: normalized)
        let palette = extractPalette(from: normalized)

        return CompanionCutoutResult(
            avatarPNG: avatarPNG,
            previewPNG: previewPNG,
            previewDataURI: previewDataURI,
            preservedExistingAlpha: preservedAlpha,
            usedVisionCutout: usedVision,
            usedSquircleFallback: usedSquircle,
            extractedPalette: palette
        )
    }

    // MARK: - Image Decoding & Encoding

    /// Decodes PNG, JPEG, WebP, or HEIC via ImageIO, applying EXIF orientation transforms.
    public static func decodeImage(from data: Data) -> CGImage? {
        guard !data.isEmpty,
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              CGImageSourceGetCount(source) > 0
        else { return nil }

        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let orientation = (properties?[kCGImagePropertyOrientation] as? NSNumber)?.intValue ?? 1
        let width = (properties?[kCGImagePropertyPixelWidth] as? NSNumber)?.intValue ?? 0
        let height = (properties?[kCGImagePropertyPixelHeight] as? NSNumber)?.intValue ?? 0
        let maxSide = max(width, height)

        // Apply EXIF orientation automatically when non-default or downscale gigantic images (> 2048 px).
        if orientation != 1 || maxSide > 2048 {
            let limit = maxSide > 0 ? min(maxSide, 2048) : 2048
            let opts: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: limit,
                kCGImageSourceShouldCacheImmediately: true,
            ]
            if let oriented = CGImageSourceCreateThumbnailAtIndex(source, 0, opts as CFDictionary) {
                return oriented
            }
        }

        return CGImageSourceCreateImageAtIndex(source, 0, nil)
    }

    /// Encodes a `CGImage` as PNG data.
    public static func encodePNG(_ image: CGImage) -> Data? {
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data as CFMutableData, UTType.png.identifier as CFString, 1, nil) else {
            return nil
        }
        CGImageDestinationAddImage(dest, image, nil)
        guard CGImageDestinationFinalize(dest) else { return nil }
        return data as Data
    }

    /// Encodes a `CGImage` into a compact `data:image/png;base64,...` preview guaranteed `< 40 KB`.
    public static func makeCompactPreview(from image: CGImage, initialSize: Int = previewPixelSize) throws -> (Data, String) {
        let candidateSizes = [initialSize, 112, 96, 80, 64, 48].filter { $0 <= initialSize }
        for side in candidateSizes {
            if let resized = renderSquare(image, size: side),
               let png = encodePNG(resized)
            {
                let uri = "data:image/png;base64,\(png.base64EncodedString())"
                if uri.utf8.count < maxPreviewDataURIBytes {
                    return (png, uri)
                }
            }
        }

        // Last resort for high-entropy photographic noise: lightly quantize channels at 96 / 64 px so PNG compresses tightly.
        for (side, levels) in [(96, 16), (64, 16), (64, 8), (48, 8)] {
            if let resized = renderSquare(image, size: side),
               let quantized = quantizeImage(resized, levels: levels),
               let png = encodePNG(quantized)
            {
                let uri = "data:image/png;base64,\(png.base64EncodedString())"
                if uri.utf8.count < maxPreviewDataURIBytes {
                    return (png, uri)
                }
            }
        }

        throw CompanionCutoutError.encodingFailed
    }

    // MARK: - Alpha & Vision Cutout

    /// Returns `true` when the image already has transparent margins (such as native RGBA PNGs
    /// from Gemini Nano Banana 3, OpenAI `gpt-image-1`, or user-supplied transparent artwork).
    public static func hasBorderTransparency(_ image: CGImage) -> Bool {
        switch image.alphaInfo {
        case .none, .noneSkipFirst, .noneSkipLast:
            return false
        default:
            break
        }

        let sampleSize = min(max(image.width, image.height), 128)
        let w = max(1, Int((CGFloat(image.width) / CGFloat(max(image.width, image.height)) * CGFloat(sampleSize)).rounded()))
        let h = max(1, Int((CGFloat(image.height) / CGFloat(max(image.width, image.height)) * CGFloat(sampleSize)).rounded()))
        guard let pixels = rgbaPixels(of: image, width: w, height: h) else { return false }

        let band = max(1, min(w, h) / 32)
        var borderTotal = 0
        var borderTransparent = 0
        var interiorOpaque = 0

        for y in 0..<h {
            for x in 0..<w {
                let alpha = pixels[(y * w + x) * 4 + 3]
                let isBorder = x < band || x >= w - band || y < band || y >= h - band
                if isBorder {
                    borderTotal += 1
                    if alpha < 240 { borderTransparent += 1 }
                } else if alpha > 24 {
                    interiorOpaque += 1
                }
            }
        }

        guard borderTotal > 0, interiorOpaque > 0 else { return false }
        let ratio = Double(borderTransparent) / Double(borderTotal)
        return ratio >= 0.20
    }

    /// Runs macOS 14.0+ on-device `VNGenerateForegroundInstanceMaskRequest` to isolate the subject.
    public static func performVisionForegroundCutout(_ image: CGImage) -> CGImage? {
        // Limit Vision input to <= 1024 px on its longest side for fast, low-memory cutout.
        let maxSide = max(image.width, image.height)
        let input: CGImage
        if maxSide > 1024 {
            let scale = 1024.0 / CGFloat(maxSide)
            let w = max(1, Int((CGFloat(image.width) * scale).rounded()))
            let h = max(1, Int((CGFloat(image.height) * scale).rounded()))
            input = renderImage(image, width: w, height: h) ?? image
        } else {
            input = image
        }

        let request = VNGenerateForegroundInstanceMaskRequest()
        let handler = VNImageRequestHandler(cgImage: input, options: [:])
        do {
            try handler.perform([request])
            guard let observation = request.results?.first,
                  !observation.allInstances.isEmpty
            else { return nil }
            let maskedBuffer = try observation.generateMaskedImage(
                ofInstances: observation.allInstances,
                from: handler,
                croppedToInstancesExtent: false
            )
            let ciImage = CIImage(cvPixelBuffer: maskedBuffer)
            let ciContext = CIContext(options: [.useSoftwareRenderer: false])
            return ciContext.createCGImage(ciImage, from: ciImage.extent)
        } catch {
            return nil
        }
    }

    /// Verifies a Vision cutout actually preserved a visible subject and removed some background.
    private static func hasMeaningfulCutout(_ image: CGImage) -> Bool {
        let w = min(image.width, 64)
        let h = min(image.height, 64)
        guard w > 0, h > 0, let pixels = rgbaPixels(of: image, width: w, height: h) else { return false }

        let total = w * h
        var opaqueCount = 0
        var transparentCount = 0
        for i in 0..<total {
            let a = pixels[i * 4 + 3]
            if a > 32 { opaqueCount += 1 }
            if a < 220 { transparentCount += 1 }
        }
        let fgRatio = Double(opaqueCount) / Double(total)
        let bgRatio = Double(transparentCount) / Double(total)
        return fgRatio >= 0.01 && bgRatio >= 0.02
    }

    /// Fallback when Vision finds no distinct subject: center-crops into a clean soft-masked squircle sticker.
    public static func applySoftSquircleMask(to image: CGImage) -> CGImage? {
        let side = min(max(min(image.width, image.height), 64), 512)
        guard let colorSpace = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(
                  data: nil,
                  width: side,
                  height: side,
                  bitsPerComponent: 8,
                  bytesPerRow: side * 4,
                  space: colorSpace,
                  bitmapInfo: rgbaBitmapInfo
              )
        else { return nil }

        let rect = CGRect(x: 0, y: 0, width: side, height: side)
        let insetRect = rect.insetBy(dx: CGFloat(side) * 0.03, dy: CGFloat(side) * 0.03)
        let radius = insetRect.width * 0.28
        let maskPath = CGPath(roundedRect: insetRect, cornerWidth: radius, cornerHeight: radius, transform: nil)

        ctx.clear(rect)
        ctx.saveGState()
        ctx.addPath(maskPath)
        ctx.clip()

        // Aspect-fill center crop of source image into square.
        let srcW = CGFloat(image.width)
        let srcH = CGFloat(image.height)
        let scale = max(CGFloat(side) / srcW, CGFloat(side) / srcH)
        let drawW = srcW * scale
        let drawH = srcH * scale
        let drawRect = CGRect(
            x: (CGFloat(side) - drawW) / 2,
            y: (CGFloat(side) - drawH) / 2,
            width: drawW,
            height: drawH
        )
        ctx.interpolationQuality = .high
        ctx.draw(image, in: drawRect)
        ctx.restoreGState()

        // Subtle crisp white inner sticker rim so fallback icons look intentionally crafted.
        ctx.saveGState()
        ctx.addPath(maskPath)
        ctx.setStrokeColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.72))
        ctx.setLineWidth(max(2, CGFloat(side) * 0.015))
        ctx.strokePath()
        ctx.restoreGState()

        return ctx.makeImage()
    }

    // MARK: - Trim, Center & Normalize

    /// Computes the tight non-transparent bounding box, crops, and renders centered inside `size x size`
    /// with `paddingFraction` breathing room on every edge.
    public static func trimAndNormalize(
        _ image: CGImage,
        size: Int = avatarPixelSize,
        paddingFraction: CGFloat = paddingFraction
    ) -> CGImage? {
        guard size > 0 else { return nil }
        let cropped = cropToOpaqueBounds(image) ?? image

        guard let colorSpace = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(
                  data: nil,
                  width: size,
                  height: size,
                  bitsPerComponent: 8,
                  bytesPerRow: size * 4,
                  space: colorSpace,
                  bitmapInfo: rgbaBitmapInfo
              )
        else { return nil }

        let canvas = CGRect(x: 0, y: 0, width: size, height: size)
        ctx.clear(canvas)

        let clampedPadding = min(max(paddingFraction, 0), 0.35)
        let innerSpan = CGFloat(size) * (1.0 - 2.0 * clampedPadding)
        let srcW = CGFloat(cropped.width)
        let srcH = CGFloat(cropped.height)
        let scale = min(innerSpan / max(1, srcW), innerSpan / max(1, srcH))
        let drawW = srcW * scale
        let drawH = srcH * scale
        let drawRect = CGRect(
            x: (CGFloat(size) - drawW) / 2.0,
            y: (CGFloat(size) - drawH) / 2.0,
            width: drawW,
            height: drawH
        )

        ctx.interpolationQuality = .high
        ctx.draw(cropped, in: drawRect)
        return ctx.makeImage()
    }

    /// Finds the tight bounding rect of pixels with `alpha > 10` in top-left image coordinates.
    public static func opaqueBoundingBox(of image: CGImage) -> CGRect? {
        let w = image.width
        let h = image.height
        guard w > 0, h > 0, let pixels = rgbaPixels(of: image, width: w, height: h) else { return nil }

        var minX = w
        var minY = h
        var maxX = -1
        var maxY = -1

        for y in 0..<h {
            let rowOffset = y * w * 4
            for x in 0..<w {
                if pixels[rowOffset + x * 4 + 3] > 10 {
                    if x < minX { minX = x }
                    if x > maxX { maxX = x }
                    if y < minY { minY = y }
                    if y > maxY { maxY = y }
                }
            }
        }

        guard maxX >= minX, maxY >= minY else { return nil }
        return CGRect(x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1)
    }

    private static func cropToOpaqueBounds(_ image: CGImage) -> CGImage? {
        guard let box = opaqueBoundingBox(of: image) else { return image }
        // Already tight.
        if Int(box.width) == image.width && Int(box.height) == image.height {
            return image
        }
        return image.cropping(to: box) ?? image
    }

    // MARK: - Dominant Palette Extraction

    /// Extracts a harmonious 5-color `CompanionPalette` from saturated foreground pixels.
    public static func extractPalette(from image: CGImage) -> CompanionPalette {
        let side = 48
        guard let pixels = rgbaPixels(of: image, width: side, height: side) else {
            return .pilotDefault
        }

        struct Bucket {
            var weight: Double = 0
            var rSum: Double = 0
            var gSum: Double = 0
            var bSum: Double = 0
        }

        let bucketCount = 24
        var buckets = Array(repeating: Bucket(), count: bucketCount)
        var neutralWeight = 0.0
        var neutralR = 0.0
        var neutralG = 0.0
        var neutralB = 0.0

        for i in 0..<(side * side) {
            let a = Double(pixels[i * 4 + 3]) / 255.0
            guard a >= 0.45 else { continue }
            // Un-premultiply sRGB channels.
            let r = min(1.0, Double(pixels[i * 4]) / 255.0 / a)
            let g = min(1.0, Double(pixels[i * 4 + 1]) / 255.0 / a)
            let b = min(1.0, Double(pixels[i * 4 + 2]) / 255.0 / a)

            let (h, s, v) = CompanionPalette.rgbToHSB(r: r, g: g, b: b)
            if s < 0.16 || v < 0.12 {
                neutralWeight += a
                neutralR += r * a
                neutralG += g * a
                neutralB += b * a
                continue
            }

            // Favor vivid mid-to-bright jewel tones for companion glow & trail readability.
            let brightnessScore = max(0.15, 1.0 - abs(v - 0.62) * 1.1)
            let weight = a * (0.25 + s * s * 1.8) * brightnessScore
            let idx = min(bucketCount - 1, max(0, Int(h * Double(bucketCount))))
            buckets[idx].weight += weight
            buckets[idx].rSum += r * weight
            buckets[idx].gSum += g * weight
            buckets[idx].bSum += b * weight
        }

        var bestIdx = -1
        var bestWeight = 0.0
        for i in 0..<bucketCount where buckets[i].weight > bestWeight {
            bestWeight = buckets[i].weight
            bestIdx = i
        }

        guard bestIdx >= 0, bestWeight > 0.5 else {
            if neutralWeight > 0 {
                let avgV = (neutralR + neutralG + neutralB) / (3.0 * neutralWeight)
                return avgV < 0.45 ? .obsidianNoir : .moonstoneMist
            }
            return .pilotDefault
        }

        let top = buckets[bestIdx]
        let pR = top.rSum / top.weight
        let pG = top.gSum / top.weight
        let pB = top.bSum / top.weight
        let (ph, ps, pv) = CompanionPalette.rgbToHSB(r: pR, g: pG, b: pB)
        // Gently clamp primary into a luminous, legible range so glow/trails always pop.
        let refinedPrimary = CompanionPalette.hsbToRGB(h: ph, s: min(0.92, max(0.35, ps)), b: min(0.95, max(0.45, pv)))
        let primaryHex = CompanionPalette.hexString(r: refinedPrimary.r, g: refinedPrimary.g, b: refinedPrimary.b)

        // Look for a distinct secondary hue bucket (>= 45 degrees / 3 buckets away) for accent.
        var accentHex: String?
        var secondWeight = 0.0
        var secondIdx = -1
        for i in 0..<bucketCount {
            let dist = min(abs(i - bestIdx), bucketCount - abs(i - bestIdx))
            if dist >= 3, buckets[i].weight > secondWeight {
                secondWeight = buckets[i].weight
                secondIdx = i
            }
        }
        if secondIdx >= 0, secondWeight > bestWeight * 0.15 {
            let sec = buckets[secondIdx]
            let sR = sec.rSum / sec.weight
            let sG = sec.gSum / sec.weight
            let sB = sec.bSum / sec.weight
            let (sh, ss, sv) = CompanionPalette.rgbToHSB(r: sR, g: sG, b: sB)
            let refinedAccent = CompanionPalette.hsbToRGB(h: sh, s: min(0.95, max(0.55, ss)), b: min(0.98, max(0.68, sv)))
            accentHex = CompanionPalette.hexString(r: refinedAccent.r, g: refinedAccent.g, b: refinedAccent.b)
        }

        return CompanionPalette.derived(fromPrimaryHex: primaryHex, accentHex: accentHex)
    }

    // MARK: - Bitmap Helpers

    private static let rgbaBitmapInfo: UInt32 =
        CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue

    private static func rgbaPixels(of image: CGImage, width: Int, height: Int) -> [UInt8]? {
        guard width > 0, height > 0, let colorSpace = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let ok = bytes.withUnsafeMutableBytes { ptr -> Bool in
            guard let base = ptr.baseAddress,
                  let ctx = CGContext(
                      data: base,
                      width: width,
                      height: height,
                      bitsPerComponent: 8,
                      bytesPerRow: width * 4,
                      space: colorSpace,
                      bitmapInfo: rgbaBitmapInfo
                  )
            else { return false }
            ctx.interpolationQuality = .medium
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        return ok ? bytes : nil
    }

    private static func renderSquare(_ image: CGImage, size: Int) -> CGImage? {
        renderImage(image, width: size, height: size)
    }

    private static func renderImage(_ image: CGImage, width: Int, height: Int) -> CGImage? {
        guard width > 0, height > 0, let colorSpace = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(
                  data: nil,
                  width: width,
                  height: height,
                  bitsPerComponent: 8,
                  bytesPerRow: width * 4,
                  space: colorSpace,
                  bitmapInfo: rgbaBitmapInfo
              )
        else { return nil }
        ctx.clear(CGRect(x: 0, y: 0, width: width, height: height))
        ctx.interpolationQuality = .high
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        return ctx.makeImage()
    }

    private static func quantizeImage(_ image: CGImage, levels: Int) -> CGImage? {
        let w = image.width
        let h = image.height
        guard levels >= 2, var pixels = rgbaPixels(of: image, width: w, height: h),
              let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)
        else { return nil }

        let step = 255.0 / Double(levels - 1)
        for i in stride(from: 0, to: pixels.count, by: 4) {
            let alphaMax = min(255, Int(pixels[i + 3]))
            for channel in 0..<3 {
                let quantized = Int(((Double(pixels[i + channel]) / step).rounded() * step).rounded())
                pixels[i + channel] = UInt8(min(alphaMax, max(0, quantized)))
            }
        }

        return pixels.withUnsafeMutableBytes { ptr -> CGImage? in
            guard let base = ptr.baseAddress,
                  let ctx = CGContext(
                      data: base,
                      width: w,
                      height: h,
                      bitsPerComponent: 8,
                      bytesPerRow: w * 4,
                      space: colorSpace,
                      bitmapInfo: rgbaBitmapInfo
                  )
            else { return nil }
            return ctx.makeImage()
        }
    }
}
