// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import VitruvianAtriumCore
import VitruvianAtriumServices

enum ScreenshotCanvasModelTests {
    /// The editor model the window drives, at one pixel per point.
    private static func makeHost(_ image: CGImage) -> ScreenshotEditorModel {
        ScreenshotEditorModel(image: image, scale: 1)
    }

    private static func leavingExpansion(_ suite: TestSuite) {
        let host = makeHost(ScreenshotCanvasSupportTests.image(width: 40, height: 40))
        host.tool = .expandCanvas
        host.beginDrag(at: CGPoint(x: 40, y: 20))
        host.continueDrag(to: CGPoint(x: 60, y: 20))
        suite.expect(host.expansionDraft != nil, "dragging the right grip drafts a wider canvas")
        host.leaveCanvasExpansion()
        suite.expect(host.tool == .expandCanvas && host.expansionDraft == nil,
                     "escape during an expansion drag drops the drag and keeps the tool")
        host.leaveCanvasExpansion()
        suite.expect(host.tool == .select && host.imageSize == CGSize(width: 40, height: 40),
                     "escape in expand canvas at rest leaves the tool like crop, without changing the canvas")
    }

    /// A tap with a drawing tool leaves both directions of history as they
    /// were; a drawn shape records one step, taken before the drag.
    private static func drawingHistory(_ suite: TestSuite) {
        let host = makeHost(ScreenshotCanvasSupportTests.image(width: 200, height: 200))
        host.tool = .rect
        host.beginDrag(at: CGPoint(x: 10, y: 10))
        host.continueDrag(to: CGPoint(x: 40, y: 40))
        host.endDrag(at: CGPoint(x: 40, y: 40), isTap: false)
        host.beginDrag(at: CGPoint(x: 60, y: 60))
        host.continueDrag(to: CGPoint(x: 95, y: 110))
        host.endDrag(at: CGPoint(x: 95, y: 110), isTap: false)
        host.undo()
        suite.expect(host.annotations.count == 1 && host.canUndo && host.canRedo,
                     "one undo step per drawn shape")
        let drawn = host.annotations.map(\.id)
        host.tool = .rect
        host.beginDrag(at: CGPoint(x: 150, y: 150))
        host.endDrag(at: CGPoint(x: 150, y: 150), isTap: true)
        suite.expect(host.annotations.map(\.id) == drawn && host.canUndo && host.canRedo,
                     "a tap without a drawing drops the draft and preserves undo and redo")
        host.tool = .rect
        host.beginDrag(at: CGPoint(x: 60, y: 60))
        let draft = host.annotations.last?.id
        suite.expect(draft != nil && !drawn.contains(draft!) && host.selectedID == nil,
                     "pressing to draw leaves the new shape unselected")
        host.continueDrag(to: CGPoint(x: 95, y: 110))
        host.endDrag(at: CGPoint(x: 95, y: 110), isTap: false)
        suite.expect(host.selectedID == draft && host.canUndo && !host.canRedo,
                     "releasing selects the new shape and starts a new history branch")
        host.undo()
        suite.expect(host.annotations.map(\.id) == drawn,
                     "undo returns to the annotations from before the drag")
        let before = host.baseImage
        host.cropDraft = CGRect(x: 0, y: 0, width: 200, height: 200).insetBy(dx: -4, dy: -3)
        host.applyCrop()
        suite.expect(host.baseImage === before, "a crop that clamps to the full canvas keeps its buffer")
    }

    /// A crop owns its pixels instead of pointing into the frame it came from,
    /// with the same size, colour space and pixels.
    private static func cropOwnsItsPixels(_ suite: TestSuite) {
        let parent = ScreenshotImageLayerTests.solid(
            NSColor(deviceRed: 0.2, green: 0.5, blue: 0.8, alpha: 1), width: 1200, height: 800)
        let rect = CGRect(x: 100, y: 60, width: 800, height: 600)
        func buffer(_ image: CGImage) -> Int {
            (image.dataProvider?.data as Data?)?.count ?? 0
        }
        guard let window = parent.cropping(to: rect),
              let independent = ScreenshotSupport.independentImage(window)
        else {
            suite.expect(false, "a crop is copied into pixels of its own")
            return
        }
        suite.expect(independent.width == 800 && independent.height == 600,
                     "the copy keeps the crop's size")
        if let space = independent.colorSpace, let source = parent.colorSpace {
            suite.expect(CFEqual(space, source), "the copy keeps the crop's colour space")
        } else {
            suite.expect(false, "both the crop and its parent carry a colour space")
        }
        suite.expect(buffer(window) > buffer(independent) && buffer(independent) == 800 * 600 * 4,
                     "the crop holds its own buffer instead of the parent's: \(buffer(window)) then \(buffer(independent)) bytes")
        suite.expect(independent.bytesPerRow == 800 * 4,
                     "the copy stops reading rows of the parent")
        let bounds = CGRect(x: 0, y: 0, width: 800, height: 600)
        suite.expect(ScreenshotImageLayerTests.bytes(independent, in: bounds)
                     == ScreenshotImageLayerTests.bytes(window, in: bounds),
                     "the copy keeps every pixel")
    }

    /// A caption typed but not yet submitted is a pending change: the close
    /// prompt guards it, Undo can drop it, and submitting it records one edit.
    private static func closingWithInlineText(_ suite: TestSuite) {
        let model = makeHost(ScreenshotCanvasSupportTests.image(width: 240, height: 100))
        model.markExported()
        model.tool = .text
        func tapText() {
            let point = CGPoint(x: 20, y: 20)
            model.beginDrag(at: point)
            model.endDrag(at: point, isTap: true)
        }

        tapText()
        guard let emptyID = model.editingTextID else {
            suite.expect(false, "the text tool opens an inline draft")
            return
        }
        for blank in ["", " \t\n"] {
            model.editingText = blank
            suite.expect(!model.hasPendingTextChanges && !model.isDirty,
                         "an empty or whitespace-only first caption closes without a discard prompt")
            suite.expect(!model.canUndo && !model.canRedo, "a blank first caption has no history action")
        }
        model.commitText(emptyID)
        suite.expect(model.annotations.isEmpty && !model.canUndo && !model.isDirty,
                     "submitting the empty caption leaves the capture and its history clean")

        tapText()
        guard let id = model.editingTextID else {
            suite.expect(false, "the text tool can start a new caption after an empty one")
            return
        }
        model.editingText = "First"
        suite.expect(model.hasPendingTextChanges && model.editingTextID == id && model.editingText == "First"
                     && model.annotations.first?.text == "" && !model.isDirty,
                     "an unsubmitted first caption asks before closing and stays open for further typing")
        model.editingText += " caption "
        suite.expect(model.canUndo && !model.canRedo, "Undo is available before the first caption is submitted")
        model.commitText(id)
        suite.expect(model.annotations.map(\.text) == ["First caption"] && model.canUndo
                     && !model.hasPendingTextChanges,
                     "submitting keeps the continued caption as one edit")
        model.undo()
        suite.expect(model.annotations.isEmpty && !model.canUndo && !model.isDirty,
                     "undoing the caption returns to the original clean capture")
        tapText()
        guard let secondID = model.editingTextID else {
            suite.expect(false, "another caption can be started after undo")
            return
        }
        model.editingText = "Replacement"
        suite.expect(model.canUndo && !model.canRedo, "a pending replacement can be undone and would discard redo")
        model.editingText = "  "
        suite.expect(!model.canUndo && model.canRedo, "clearing the replacement preserves redo")
        model.commitText(secondID)
        model.redo()
        suite.expect(model.annotations.map(\.text) == ["First caption"] && model.isDirty,
                     "redo restores the completed caption and ordinary unsaved changes still prompt")

        model.markExported()
        tapText()
        suite.expect(model.editingTextID == id && model.editingText == "First caption"
                     && !model.hasPendingTextChanges && !model.isDirty,
                     "reopening an exported caption loads its text and closes without a discard prompt")
        model.editingText = ""
        suite.expect(model.hasPendingTextChanges && model.annotations.first?.text == "First caption",
                     "clearing an exported caption is a pending change the close prompt guards")
    }

    static func run(_ suite: TestSuite) {
        drawingHistory(suite)
        closingWithInlineText(suite)
        cropOwnsItsPixels(suite)
        counterSizeAfterExpansion(suite)
        samplesAfterExpansion(suite)
        pasteOnWholePixels(suite)
        spotlightAfterExpansion(suite)
        spotlightPastTheEdge(suite)
        leavingExpansion(suite)
        let base = ScreenshotCanvasSupportTests.image(width: 40, height: 40)
        let host = makeHost(base)
        let pasted = ScreenshotCanvasSupportTests.image(width: 20, height: 10)
        suite.expect(host.pasteImage(pasted), "valid paste succeeds")
        let id = host.selectedID
        let center = CGPoint(x: 20, y: 20)
        suite.expect(host.hitTest(center) == id, "image is selectable as a whole object")
        suite.expect(host.hitTest(center, includeShapeInteriors: false) == nil,
                     "image interiors remain available for new text and stickers")
        suite.expect(host.annotations.count == 1 && host.annotations[0].id == id,
                     "paste appends and selects a single object")
        suite.expect(host.commitCanvasExpansion(to: CGRect(x: -10, y: -20, width: 50, height: 60)),
                     "expansion commits")
        suite.expect(host.annotations[0].rect.origin == CGPoint(x: 20, y: 35),
                     "image shifts with the old content")
        host.undo()
        suite.expect(host.baseImage === base && host.annotations[0].id == id, "undo expansion preserves paste")
        host.undo()
        suite.expect(host.annotations.isEmpty && !host.canUndo,
                     "undo paste removes only the pasted object, and paste and expansion were one history entry each")
        host.redo()
        host.redo()
        suite.expect(host.baseImage.width == 50 && host.annotations[0].id == id, "redo restores both edits")
        let current = host.baseImage
        suite.expect(!host.commitCanvasExpansion(to: CGRect(x: 0, y: 0, width: 1, height: 1)),
                     "an invalid expansion is rejected")
        let unchanged = host.baseImage === current
        host.undo()
        suite.expect(unchanged && host.baseImage === base,
                     "failure leaves image and history unchanged")
    }

    /// Older blur areas keep their block size through a new canvas, and with
    /// it a sample of their own that must not change while the user draws.
    private static func samplesAfterExpansion(_ suite: TestSuite) {
        let base = ScreenshotImageLayerTests.solid(
            NSColor(deviceRed: 0.45, green: 0.5, blue: 0.55, alpha: 1), width: 40, height: 40)
        let host = makeHost(base)
        host.annotations = [ScreenshotSupport.Annotation(tool: .pixelate,
            rect: CGRect(x: 5, y: 5, width: 30, height: 30))]
        suite.expect(host.commitCanvasExpansion(to: CGRect(x: -20, y: -20, width: 80, height: 80)),
                     "a canvas with a blur area expands")
        suite.expect(host.annotations[0].renderReferenceSize == CGSize(width: 40, height: 40),
                     "a blur area keeps the size of the canvas it was drawn on")
        let area = host.annotations[0]
        let cache = ScreenshotRenderer.ImageLayerCache()
        let original = ScreenshotRenderer.BlurSources(image: host.baseImage, imageLayerCache: cache)
        func sample() -> CGImage? {
            cache.sources(for: area, images: [], original: original)?.mosaics[area.blurLevel]
        }
        guard let first = ScreenshotImageLayerTests.renderLayers(host.baseImage, host.annotations, cache: cache)
        else {
            suite.expect(false, "an expanded blur area renders")
            return
        }
        let firstSample = sample()
        host.annotations.append(ScreenshotSupport.Annotation(tool: .arrow,
            points: [CGPoint(x: 62, y: 66), CGPoint(x: 76, y: 74)]))
        guard let second = ScreenshotImageLayerTests.renderLayers(host.baseImage, host.annotations, cache: cache)
        else { return }
        suite.expect(firstSample != nil && sample() === firstSample
                     && ScreenshotImageLayerTests.bytes(first, in: area.rect)
                        == ScreenshotImageLayerTests.bytes(second, in: area.rect),
                     "after an expansion, a mark added elsewhere keeps an older blur area's sample and noise")
    }

    /// A spotlight moves with the content like any mark and dims the whole
    /// new canvas outside its regions, where transparent margins stay
    /// transparent. Pasted images below its topmost region dim, those above
    /// stay bright, and a blur area over an image keeps its sample however
    /// the regions change.
    private static func spotlightAfterExpansion(_ suite: TestSuite) {
        let base = ScreenshotImageLayerTests.solid(
            NSColor(deviceRed: 0.8, green: 0.8, blue: 0.8, alpha: 1), width: 40, height: 40)
        let below = ScreenshotImageLayerTests.layer(NSColor(deviceRed: 0, green: 0, blue: 1, alpha: 1),
                                                    CGRect(x: 25, y: 25, width: 10, height: 10))
        let spot = ScreenshotSupport.Annotation(tool: .spotlight, rect: CGRect(x: 5, y: 5, width: 10, height: 10))
        let above = ScreenshotImageLayerTests.layer(NSColor(deviceRed: 0, green: 1, blue: 0, alpha: 1),
                                                    CGRect(x: 25, y: 5, width: 10, height: 10))
        for fill in [ScreenshotCanvasSupport.Fill.transparent, .white] {
            let host = makeHost(base)
            host.expansionFill = fill
            host.annotations = [below, spot, above]
            guard host.commitCanvasExpansion(to: CGRect(x: -20, y: 0, width: 60, height: 40)),
                  let result = ScreenshotImageLayerTests.render(
                    host.baseImage, host.annotations,
                    sources: ScreenshotRenderer.BlurSources(image: host.baseImage))
            else {
                suite.expect(false, "\(fill): a canvas with a spotlight expands and exports")
                continue
            }
            func pixel(_ x: Int, _ y: Int) -> [UInt8] { ScreenshotCanvasSupportTests.pixel(result, x: x, y: y) }
            let margin = pixel(5, 20)
            suite.expect(host.annotations[1].rect == CGRect(x: 25, y: 5, width: 10, height: 10)
                         && host.annotations[1].renderReferenceSize == nil,
                         "\(fill): a spotlight region moves with the content")
            suite.expect((200...208).contains(pixel(30, 10)[0])
                         && (95...110).contains(pixel(30, 30)[0])
                         && (fill == .transparent
                             ? margin[3] == 0
                             : margin[3] == 255 && (120...135).contains(margin[0])),
                         "\(fill): the dim covers the expanded canvas outside the region and keeps clear margins clear: \(margin)")
            suite.expect((120...135).contains(pixel(50, 30)[2]) && pixel(50, 10)[1] >= 250,
                         "\(fill): an image below the spotlight dims and one above stays bright")
        }
        let area = ScreenshotSupport.Annotation(tool: .pixelate, rect: CGRect(x: 22, y: 22, width: 16, height: 16))
        let cache = ScreenshotRenderer.ImageLayerCache()
        let sources = ScreenshotRenderer.BlurSources(image: base, imageLayerCache: cache)
        let images = ScreenshotRenderer.ImageLayerCache.images(
            below: area, among: [below], textRuns: nil, imageSize: CGSize(width: 40, height: 40))
        var marks = [below, area, spot]
        // The area lies outside every region in both renders, so it dims
        // alike, and only a rebuilt sample, with new noise, changes its pixels.
        let first = ScreenshotImageLayerTests.render(base, marks, sources: sources)
        let rebuilt = ScreenshotImageLayerTests.render(
            base, marks, sources: ScreenshotRenderer.BlurSources(
                image: base, imageLayerCache: ScreenshotRenderer.ImageLayerCache()))
        marks[2].rect = CGRect(x: 2, y: 2, width: 6, height: 6)
        marks.append(ScreenshotSupport.Annotation(tool: .spotlight, rect: CGRect(x: 20, y: 0, width: 8, height: 8)))
        let second = ScreenshotImageLayerTests.render(base, marks, sources: sources)
        guard let first, let rebuilt, let second else {
            suite.expect(false, "a blur area over an image renders beside spotlight regions")
            return
        }
        let firstBytes = ScreenshotImageLayerTests.bytes(first, in: area.rect)
        suite.expect(!images.isEmpty && firstBytes != ScreenshotImageLayerTests.bytes(rebuilt, in: area.rect),
                     "a blur area over an image gets new noise with a new sample")
        suite.expect(firstBytes == ScreenshotImageLayerTests.bytes(second, in: area.rect),
                     "drawing or moving spotlight regions keeps the sample of a blur area over an image")
    }

    /// Only the part of a spotlight region on the image lights anything, so
    /// an expansion keeps just that part: what lay past the old edge must
    /// not light the new margin, and a region that lit nothing must not
    /// start dimming the canvas.
    private static func spotlightPastTheEdge(_ suite: TestSuite) {
        let base = ScreenshotImageLayerTests.solid(
            NSColor(deviceRed: 0.8, green: 0.8, blue: 0.8, alpha: 1), width: 40, height: 40)
        let grow = CGRect(x: 0, y: 0, width: 60, height: 40)
        let overshooting = makeHost(base)
        overshooting.annotations = [ScreenshotSupport.Annotation(
            tool: .spotlight, rect: CGRect(x: 30, y: 5, width: 16, height: 10))]
        if overshooting.commitCanvasExpansion(to: grow),
           let result = ScreenshotImageLayerTests.render(
            overshooting.baseImage, overshooting.annotations,
            sources: ScreenshotRenderer.BlurSources(image: overshooting.baseImage)) {
            let beside = ScreenshotCanvasSupportTests.pixel(result, x: 43, y: 10)
            let margin = ScreenshotCanvasSupportTests.pixel(result, x: 50, y: 30)
            suite.expect(overshooting.annotations.map(\.rect) == [CGRect(x: 30, y: 5, width: 10, height: 10)]
                         && (200...208).contains(ScreenshotCanvasSupportTests.pixel(result, x: 35, y: 10)[0])
                         && (120...135).contains(beside[0]) && (120...135).contains(margin[0]),
                         "a spotlight region past the old edge lights only the content it covered: \(beside) \(margin)")
        } else {
            suite.expect(false, "a canvas with a region past its edge expands and exports")
        }
        let outside = makeHost(base)
        outside.annotations = [ScreenshotSupport.Annotation(
            tool: .spotlight, rect: CGRect(x: 45, y: 5, width: 10, height: 10))]
        if outside.commitCanvasExpansion(to: grow),
           let result = ScreenshotImageLayerTests.render(
            outside.baseImage, outside.annotations,
            sources: ScreenshotRenderer.BlurSources(image: outside.baseImage)) {
            let content = ScreenshotCanvasSupportTests.pixel(result, x: 20, y: 20)
            let margin = ScreenshotCanvasSupportTests.pixel(result, x: 50, y: 30)
            suite.expect(outside.annotations.isEmpty && (200...208).contains(content[0]) && margin[0] >= 250,
                         "a spotlight region off the image still dims nothing after an expansion toward it: \(content) \(margin)")
        } else {
            suite.expect(false, "a canvas with a region off its image expands and exports")
        }
    }

    /// A layer off the pixel grid is resampled with every export, so an odd
    /// size difference or a fractional drag would blur a pasted screenshot.
    private static func pasteOnWholePixels(_ suite: TestSuite) {
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 31, pixelsHigh: 20,
                                      bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                                      isPlanar: false, colorSpaceName: .deviceRGB,
                                      bytesPerRow: 0, bitsPerPixel: 0)!
        for y in 0..<20 {
            for x in 0..<31 {
                let level: CGFloat = x % 2 == 0 ? 0 : 1
                bitmap.setColor(NSColor(deviceRed: level, green: level, blue: level, alpha: 1), atX: x, y: y)
            }
        }
        let stripes = bitmap.cgImage!
        let source = ScreenshotImageLayerTests.bytes(stripes, in: CGRect(x: 0, y: 0, width: 31, height: 20))
        let host = makeHost(ScreenshotImageLayerTests.solid(
            NSColor(deviceRed: 0.45, green: 0.5, blue: 0.55, alpha: 1), width: 40, height: 40))
        func exported() -> [UInt8] {
            guard let rect = host.annotations.first?.rect,
                  let image = ScreenshotImageLayerTests.render(host.baseImage, host.annotations, sources: .none)
            else { return [] }
            return ScreenshotImageLayerTests.bytes(image, in: rect)
        }
        suite.expect(host.pasteImage(stripes), "a paste narrower than the canvas by an odd width succeeds")
        let pasted = host.annotations.first?.rect ?? .zero
        suite.expect(pasted == CGRect(x: 4, y: 10, width: 31, height: 20) && exported() == source,
                     "a paste centered on an odd size difference sits on whole pixels and exports pixel for pixel: \(pasted)")
        host.tool = .select
        host.beginDrag(at: CGPoint(x: 19.5, y: 20))
        host.continueDrag(to: CGPoint(x: 21.8, y: 23.7))
        let moved = host.annotations.first?.rect ?? .zero
        suite.expect(moved == CGRect(x: pasted.minX + 2, y: pasted.minY + 4, width: 31, height: 20)
                     && exported() == source,
                     "a pasted image dragged by a fractional distance stays on whole pixels: \(moved)")
    }

    private static func counterSizeAfterExpansion(_ suite: TestSuite) {
        let context = CGContext(data: nil, width: 800, height: 800,
                                bitsPerComponent: 8, bytesPerRow: 0,
                                space: CGColorSpaceCreateDeviceRGB(),
                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.setFillColor(CGColor(gray: 1, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: 800, height: 800))
        let host = makeHost(context.makeImage()!)
        host.annotations = [ScreenshotSupport.Annotation(tool: .counter,
            rect: CGRect(x: 100, y: 100, width: 0, height: 0), number: 1)]
        suite.expect(host.commitCanvasExpansion(to: CGRect(x: 0, y: 0, width: 1600, height: 1600)),
                     "large canvas expansion commits without resizing existing counters")
        guard let image = ScreenshotImageLayerTests.renderLayers(host.baseImage, host.annotations,
            cache: ScreenshotRenderer.ImageLayerCache()) else {
            suite.expect(false, "expanded counter exports")
            return
        }
        let inside = ScreenshotCanvasSupportTests.pixel(image, x: 112, y: 100)
        let outside = ScreenshotCanvasSupportTests.pixel(image, x: 125, y: 100)
        suite.expect(inside[0] > inside[1] && outside == [255, 255, 255, 255],
                     "rendered counter keeps its original diameter after expansion")
        host.undo()
        suite.expect(host.annotations[0].renderReferenceSize == nil,
                     "undo restores the counter's original rendering state")
    }
}
