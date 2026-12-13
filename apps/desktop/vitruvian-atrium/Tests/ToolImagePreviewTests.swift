// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import AppKit
import Foundation
import VitruvianAtriumCore
import VitruvianAtriumServices
import VitruvianAtriumUI
import VitruvianToolProtocol

/// The picture a tool's panel shows large, checked as the plain values the
/// lightbox draws from: its zoom, the name a picture is saved under, the
/// size read from its bytes, the copies written for Preview, its title,
/// its words and its place on the screen. No test opens a window.
enum ToolImagePreviewTests {
    static func run(_ suite: TestSuite) {
        zoom(suite)
        fileNames(suite)
        kindsAndSizes(suite)
        temporaryCopies(suite)
        titles(suite)
        words(suite)
        placeOnTheScreen(suite)
        theModelFollowsTheHost(suite)
    }

    /// A PNG of `width` by `height` pixels.
    static func png(_ width: Int, _ height: Int) -> Data {
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8,
                                      samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                      bytesPerRow: 0, bitsPerPixel: 0)
        return bitmap?.representation(using: .png, properties: [:]) ?? Data()
    }

    static func zoom(_ suite: TestSuite) {
        let large = CGSize(width: 2000, height: 1000)
        let viewport = CGSize(width: 500, height: 500)
        suite.expect(ImagePreviewZoom.fitScale(image: large, viewport: viewport) == 0.25
                         && ImagePreviewZoom.fitScale(image: CGSize(width: 100, height: 50), viewport: viewport) == 1
                         && ImagePreviewZoom.fitScale(image: .zero, viewport: viewport) == 1,
                     "fit makes a large picture as large as fits, and draws a small one at its own size")
        let fit = ImagePreviewZoom.fit
        suite.expect(fit.zoomedIn(image: large, viewport: viewport) == .scale(0.3125)
                         && fit.zoomedOut(image: large, viewport: viewport) == .scale(0.2),
                     "zooming steps by a quarter from the scale drawn")
        suite.expect(ImagePreviewZoom.scale(8).zoomedIn(image: large, viewport: viewport) == .scale(8)
                         && ImagePreviewZoom.scale(0.05).zoomedOut(image: large, viewport: viewport) == .scale(0.05)
                         && ImagePreviewZoom.scale(50).scale(image: large, viewport: viewport) == 8,
                     "zoom stops at 5% and at 800%")
        suite.expect(fit.toggled == .scale(1) && ImagePreviewZoom.scale(3).toggled == .fit
                         && ImagePreviewZoom.scale(1).toggled == .fit,
                     "a double click goes from fitted to the picture's own size, and back from any scale")
        let english = ImagePreviewStrings.of(.enUS)
        suite.expect(fit.toggleLabel(english) == "100%" && ImagePreviewZoom.scale(2).toggleLabel(english) == "Fit"
                         && ImagePreviewZoom.percent(0.3125) == "31%" && ImagePreviewZoom.percent(1) == "100%",
                     "the middle button says where it goes, and the scale reads as a percentage")
    }

    static func fileNames(_ suite: TestSuite) {
        func name(_ title: String?, _ ext: String = "png") -> String { ImagePreviewFile.sanitizedName(title, extension: ext) }
        suite.expect(name("cat.jpg") == "cat.jpg" && name("cat", "webp") == "cat.webp" && name("Cat.PNG") == "Cat.png",
                     "a title that names a picture keeps its extension; one without takes the picture's")
        suite.expect(name("../../etc/passwd") == "passwd.png" && name("/tmp/../a.gif") == "a.gif"
                         && name("..\\windows\\evil.png") == "evil.png" && name("dir:name.png") == "name.png",
                     "only a title's last part is kept, so a saved name never names a folder")
        suite.expect(name(nil) == "image.png" && name("") == "image.png" && name("   ") == "image.png"
                         && name("..") == "image.png" && name("/", "gif") == "image.gif",
                     "an empty title, or one that is only dots or slashes, is saved as image")
        suite.expect(name(".hidden.png") == "hidden.png" && name(".png") == "png.png" && name("a*b?c\"d<e>f|g\u{7}h\nI.png") == "abcdefghI.png",
                     "a saved name is never hidden, and has none of the characters a file name may not")
        suite.expect(name("report.pdf") == "report.pdf.png" && name("x", "exe") == "x.png",
                     "a title that ends in another kind keeps it as words, and only a picture's extension is added")
        let long = name(String(repeating: "a", count: 500))
        suite.expect(long.count == ImagePreviewFile.longestName && long.hasSuffix(".png"),
                     "a long title is cut to the longest a name may be, its extension kept")
    }

    static func kindsAndSizes(_ suite: TestSuite) {
        let picture = png(3, 2)
        suite.expect(ImagePreviewFile.kind(of: picture) == "png"
                         && ImagePreviewFile.kind(of: Data([0xFF, 0xD8, 0xFF, 0xE0])) == "jpg"
                         && ImagePreviewFile.kind(of: Data("GIF89a".utf8)) == "gif"
                         && ImagePreviewFile.kind(of: Data("RIFF\u{0}\u{0}\u{0}\u{0}WEBPVP8 ".utf8)) == "webp"
                         && ImagePreviewFile.kind(of: Data("<svg>".utf8)) == nil,
                     "a picture's kind is read from its first bytes")
        suite.expect(ImagePreviewFile.fileExtension(of: .bytes(picture), data: picture) == "png"
                         && ImagePreviewFile.fileExtension(of: .file(URL(fileURLWithPath: "/t/a.webp")), data: nil) == "webp"
                         && ImagePreviewFile.fileExtension(of: .file(URL(fileURLWithPath: "/t/a.txt")), data: nil) == "png",
                     "a picture is saved as its kind, else its file's, else a PNG")
        suite.expect(ImagePreviewFile.pixelSize(of: picture) == CGSize(width: 3, height: 2)
                         && ImagePreviewFile.pixelSize(of: Data("nope".utf8)) == nil,
                     "a picture's size in pixels is read from its bytes")
        suite.expect(ImagePreviewFile.dimensions(CGSize(width: 1280, height: 720)) == "1280 × 720 px",
                     "the size reads as width × height in pixels")
        ToolPanelTests.folder { root in
            let file = root.appendingPathComponent("a.png")
            try? picture.write(to: file)
            suite.expect(ImagePreviewFile.bytes(of: .file(file)) == picture && ImagePreviewFile.bytes(of: .bytes(picture)) == picture
                             && ImagePreviewFile.bytes(of: nil) == nil,
                         "a picture's bytes are its own, or its file's")
        }
    }

    static func temporaryCopies(_ suite: TestSuite) {
        ToolPanelTests.folder { root in
            let temporary = ImagePreviewTempFiles(root: root.appendingPathComponent("vitruvian-preview", isDirectory: true))
            let other = root.appendingPathComponent("vitruvian-preview/keep.txt")
            let written = try? temporary.write(png(1, 1), named: "../../escape.png")
            FileManager.default.createFile(atPath: other.path, contents: Data([1]))
            let mode = written.flatMap { try? FileManager.default.attributesOfItem(atPath: $0.path)[.posixPermissions] as? Int }
            let folderMode = written.flatMap {
                try? FileManager.default.attributesOfItem(atPath: $0.deletingLastPathComponent().path)[.posixPermissions] as? Int
            }
            suite.expect(written?.lastPathComponent == "escape.png"
                             && written?.deletingLastPathComponent().deletingLastPathComponent().standardizedFileURL
                             == temporary.root.standardizedFileURL,
                         "a copy for Preview is written under the preview's folder, by its sanitized name")
            suite.expect(mode == 0o600 && folderMode == 0o700, "a copy is readable by the person alone")
            temporary.removeAll()
            suite.expect(written.map { !FileManager.default.fileExists(atPath: $0.path) } == true
                             && FileManager.default.fileExists(atPath: other.path) && temporary.written.isEmpty,
                         "closing deletes every copy it wrote, and nothing else")
        }
    }

    static func titles(_ suite: TestSuite) {
        let key = ToolPanelHost.Key(tool: ToolPanelHostTests.id, panel: "deploys")
        let english = ImagePreviewStrings.of(.enUS)
        var preview = ToolPanelHost.ImagePreview(key: key, number: 1, image: nil, title: nil, caption: nil, alt: "A cat",
                                                 loading: true)
        suite.expect(ImagePreviewTitle.line(preview, language: "en", words: english) == "A cat",
                     "until the tool sends a title, the picture's alt text heads the preview")
        preview.title = try? JSONDecoder().decode(UIText.self, from: Data(#"{"en": "cat.png", "fr": "chat.png"}"#.utf8))
        suite.expect(ImagePreviewTitle.line(preview, language: "fr", words: english) == "chat.png",
                     "the tool's title heads it, in the person's language")
        preview.title = nil
        preview.alt = "  "
        suite.expect(ImagePreviewTitle.line(preview, language: "en", words: english) == "Image",
                     "a picture nobody named is headed by a plain word")
    }

    static func words(_ suite: TestSuite) {
        for language in AppLanguage.allCases {
            let words = ImagePreviewStrings.of(language)
            let all = [words.close, words.copy, words.copied, words.save, words.openInPreview, words.fit, words.zoomIn,
                       words.zoomOut, words.loading, words.untitled]
            suite.expect(all.allSatisfy { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
                             && words.save.hasSuffix("…") && !all.contains { $0.contains("'") },
                         "the preview has all its words in \(language.rawValue)")
        }
    }

    static func placeOnTheScreen(_ suite: TestSuite) {
        let large = ToolImagePreviewLook.frame(in: CGRect(x: 0, y: 25, width: 3000, height: 2000))
        suite.expect(large.size == ToolImagePreviewLook.largest && large.midX == 1500 && large.midY == 1025,
                     "on a large screen the preview is its largest, centred")
        let small = ToolImagePreviewLook.frame(in: CGRect(x: 100, y: 0, width: 1000, height: 700))
        suite.expect(small.width == 820 && small.height == 574 && small.midX == 600 && small.midY == 350,
                     "on a smaller one it takes most of the screen's room, centred")
        let tiny = ToolImagePreviewLook.frame(in: CGRect(x: 0, y: 0, width: 300, height: 200))
        suite.expect(tiny.size == ToolImagePreviewLook.smallest, "it is never smaller than its smallest")
        suite.expect(ToolImagePreviewPanel.level.rawValue > NSWindow.Level.statusBar.rawValue + 1,
                     "the preview floats above the island")
    }

    /// The lightbox reads each new picture once, starts each new preview
    /// fitted, and keeps the person's zoom while the tool's full size
    /// replaces the thumbnail.
    static func theModelFollowsTheHost(_ suite: TestSuite) {
        let key = ToolPanelHost.Key(tool: ToolPanelHostTests.id, panel: "deploys")
        let thumb = png(2, 1)
        let full = png(40, 20)
        let model = ToolImagePreviewModel()
        var preview = ToolPanelHost.ImagePreview(key: key, number: 1, image: .bytes(thumb), title: nil, caption: nil,
                                                 alt: nil, loading: true)
        model.show(preview)
        suite.expect(model.pixels == CGSize(width: 2, height: 1) && model.picture != nil && model.data == thumb,
                     "the thumbnail is drawn at once")
        model.zoom = .scale(2)
        preview.image = .bytes(full)
        preview.loading = false
        model.show(preview)
        suite.expect(model.pixels == CGSize(width: 40, height: 20) && model.data == full && model.zoom == .scale(2),
                     "the tool's full size replaces it, the zoom kept")
        model.show(.init(key: key, number: 2, image: .bytes(thumb), title: nil, caption: nil, alt: nil, loading: false))
        suite.expect(model.zoom == .fit && model.pixels == CGSize(width: 2, height: 1), "a new preview starts fitted")
        model.show(nil)
        suite.expect(model.preview == nil && model.picture == nil, "with no preview nothing is drawn")
    }
}
