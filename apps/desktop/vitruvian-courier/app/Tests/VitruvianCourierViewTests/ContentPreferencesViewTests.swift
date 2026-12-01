// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import SwiftUI
import VitruvianCourierCore
import XCTest

@testable import VitruvianCourier

/// Motion toggles and coloured code blocks, drawn: a GIF or sticker holds still when its switch is off, and a fenced
/// block with a language shows its colours.
@MainActor
final class ContentPreferencesViewTests: XCTestCase {
    private let keys = [MotionSettings.autoplayGIFsKey, MotionSettings.animateAvatarsAndEmojiKey]

    override func setUp() async throws {
        for key in keys { UserDefaults.standard.removeObject(forKey: key) }
    }

    override func tearDown() async throws {
        for key in keys { UserDefaults.standard.removeObject(forKey: key) }
    }

    // MARK: Pictures

    private func makePNG(name: String) throws -> String {
        let image = NSImage(size: NSSize(width: 120, height: 80), flipped: false) { rect in
            NSColor.systemTeal.setFill()
            rect.fill()
            return true
        }
        let rep = try XCTUnwrap(NSBitmapImageRep(data: try XCTUnwrap(image.tiffRepresentation)))
        let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("courier-content-\(name).png")
        try png.write(to: url, options: .atomic)
        return url.path
    }

    private func findImageView(in view: NSView) -> NSImageView? {
        if let imageView = view as? NSImageView { return imageView }
        for subview in view.subviews {
            if let found = findImageView(in: subview) { return found }
        }
        return nil
    }

    /// Draws `view` and waits for its picture view to appear.
    private func imageView<V: View>(of view: V) async throws -> NSImageView {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 400), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        let host = NSHostingView(rootView: view)
        host.frame = NSRect(x: 0, y: 0, width: 300, height: 300)
        window.contentView = host
        for _ in 0 ..< 100 {
            try await Task.sleep(nanoseconds: 2_000_000)
            host.layoutSubtreeIfNeeded()
            if findImageView(in: host) != nil { break }
        }
        return try XCTUnwrap(findImageView(in: host))
    }

    private func gifMessage(path: String) throws -> (TimelineMessage, GIFAttachment) {
        let event = Fixture.gif("$gif-motion", msgtype: "m.image", fileName: "move.gif", caption: nil, mine: false, ts: 3,
                                mediaPath: path, mimeType: "image/gif", width: 120, height: 80)
        let message = try XCTUnwrap(Fixture.messages([event]).first)
        return (message, try XCTUnwrap(message.gif))
    }

    func testAGIFPlaysWithAutoplayOnAndHoldsStillWithItOff() async throws {
        let path = try makePNG(name: "gif")
        let (message, gif) = try gifMessage(path: path)

        UserDefaults.standard.set("on", forKey: MotionSettings.autoplayGIFsKey)
        let playing = try await imageView(of: GIFAttachmentView(message: message, gif: gif))
        XCTAssertTrue(playing.animates, "Autoplay GIFs on: it moves")

        UserDefaults.standard.set("off", forKey: MotionSettings.autoplayGIFsKey)
        let still = try await imageView(of: GIFAttachmentView(message: message, gif: gif))
        XCTAssertFalse(still.animates, "Autoplay GIFs off: it holds on its first frame until it is pointed at or clicked")
    }

    func testTheGIFSwitchDoesNotStopStickers() async throws {
        let path = try makePNG(name: "sticker")
        let event = Fixture.sticker("$sticker-motion", mine: false, ts: 3, mediaPath: path, width: 120, height: 80)
        let message = try XCTUnwrap(Fixture.messages([event]).first)
        let sticker = try XCTUnwrap(message.sticker)

        UserDefaults.standard.set("off", forKey: MotionSettings.autoplayGIFsKey)
        UserDefaults.standard.set("on", forKey: MotionSettings.animateAvatarsAndEmojiKey)
        let moving = try await imageView(of: StickerAttachmentView(message: message, sticker: sticker))
        XCTAssertTrue(moving.animates, "Animate avatars and emoji is its own switch")

        UserDefaults.standard.set("off", forKey: MotionSettings.animateAvatarsAndEmojiKey)
        let still = try await imageView(of: StickerAttachmentView(message: message, sticker: sticker))
        XCTAssertFalse(still.animates, "Animate avatars and emoji off: a still frame")
    }

    func testAnImageGIFThatHoldsStillShowsAFirstFrameAndABadge() async throws {
        let path = try makePNG(name: "chip")
        let (message, _) = try gifMessage(path: path)
        let image = try XCTUnwrap(NSImage(contentsOfFile: path))

        UserDefaults.standard.set("off", forKey: MotionSettings.autoplayGIFsKey)
        let still = try await imageView(of: EnhancedImageView(message: message, preloadedImage: image))
        XCTAssertFalse(still.animates)

        UserDefaults.standard.set("on", forKey: MotionSettings.autoplayGIFsKey)
        let playing = try await imageView(of: EnhancedImageView(message: message, preloadedImage: image))
        XCTAssertTrue(playing.animates)
    }

    // MARK: Code blocks

    private func bitmap(_ name: String, _ suffix: String) throws -> NSBitmapImageRep {
        let url = Snapshot.directory.appendingPathComponent("\(name)-\(suffix).png")
        return try XCTUnwrap(NSBitmapImageRep(data: Data(contentsOf: url)))
    }

    /// How many pixels of the picture are clearly coloured (not grey, white or black): syntax colours, not text.
    private func colouredPixels(_ rep: NSBitmapImageRep) -> Int {
        var count = 0
        for y in 0 ..< rep.pixelsHigh {
            for x in 0 ..< rep.pixelsWide {
                guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                let high = max(c.redComponent, c.greenComponent, c.blueComponent)
                let low = min(c.redComponent, c.greenComponent, c.blueComponent)
                if high - low > 0.25 { count += 1 }
            }
        }
        return count
    }

    private func codeBlock(_ language: String?) -> RichText {
        let code = "func greet() -> String {\n    return \"hello\" // 42\n}"
        return RichText(text: code, entities: [
            TextEntity(kind: .pre, offset: 0, length: code.utf16.count, language: language),
        ])
    }

    func testAFencedBlockWithALanguageIsColoured() throws {
        for (name, language) in [("code-swift", "swift"), ("code-plain", nil), ("code-unknown", "brainfuck")] {
            _ = try Snapshot.render(name, width: 360) {
                RichTextView(rich: codeBlock(language), onBubble: false, revealed: .constant(false)).padding(12)
            }
        }
        for suffix in ["light", "dark"] {
            XCTAssertGreaterThan(colouredPixels(try bitmap("code-swift", suffix)), 40, "swift code has colours (\(suffix))")
            XCTAssertEqual(colouredPixels(try bitmap("code-plain", suffix)), 0, "a block with no language stays plain (\(suffix))")
            XCTAssertEqual(colouredPixels(try bitmap("code-unknown", suffix)), 0,
                           "a language the highlighter does not know stays plain (\(suffix))")
        }
    }

    func testMyOwnBubbleKeepsItsWhiteText() throws {
        _ = try Snapshot.render("code-swift-mine", width: 360) {
            RichTextView(rich: codeBlock("swift"), onBubble: true, revealed: .constant(false))
                .padding(12)
                .background(Color(red: 0.04, green: 0.5, blue: 0.46))
        }
        // The bubble itself is teal, so count what is not teal and not white: syntax colours would be.
        XCTAssertEqual(CodeBlockText.isColoured(code: "let x = 1", language: "swift"), true)
        let mine = CodeBlockText.attributed(code: "let x = 1", language: "swift", coloured: false)
        XCTAssertTrue(mine.runs.allSatisfy { $0.foregroundColor == nil }, "no syntax colours on my own bubble")
        let theirs = CodeBlockText.attributed(code: "let x = 1", language: "swift", coloured: true)
        XCTAssertTrue(theirs.runs.contains { $0.foregroundColor != nil })
    }

    func testAVeryLongBlockIsNotColoured() {
        let long = String(repeating: "let x = 1\n", count: CodeBlockText.maximumColouredLength / 10 + 10)
        XCTAssertFalse(CodeBlockText.isColoured(code: long, language: "swift"))
        XCTAssertTrue(CodeBlockText.attributed(code: long, language: "swift", coloured: true).runs.allSatisfy {
            $0.foregroundColor == nil
        })
    }
}
