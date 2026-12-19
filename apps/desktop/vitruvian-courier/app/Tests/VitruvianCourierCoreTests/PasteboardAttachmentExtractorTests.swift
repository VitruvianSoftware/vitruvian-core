// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore
import UniformTypeIdentifiers
import XCTest

@MainActor
final class PasteboardAttachmentExtractorTests: XCTestCase {
    private var tempDir: URL!

    override func setUpWithError() throws {
        try super.setUpWithError()
        tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("PasteboardAttachmentExtractorTests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        if let tempDir {
            try? FileManager.default.removeItem(at: tempDir)
        }
        try super.tearDownWithError()
    }

    private func makeTestImage(width: Int = 8, height: Int = 8) -> NSImage {
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: width,
            pixelsHigh: height,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        )!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        NSColor.systemBlue.setFill()
        NSRect(x: 0, y: 0, width: width, height: height).fill()
        NSGraphicsContext.restoreGraphicsState()

        let image = NSImage(size: NSSize(width: width, height: height))
        image.addRepresentation(rep)
        return image
    }

    func testExtractsPNGClipboardImageAndAttachesToComposer() throws {
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }

        let image = makeTestImage()
        let tiffData = try XCTUnwrap(image.tiffRepresentation)
        let rep = try XCTUnwrap(NSBitmapImageRep(data: tiffData))
        let pngData = try XCTUnwrap(rep.representation(using: .png, properties: [:]))

        pasteboard.clearContents()
        pasteboard.setData(pngData, forType: .png)

        XCTAssertTrue(PasteboardAttachmentExtractor.hasFilesOrImage(on: pasteboard))

        let fixedDate = Date(timeIntervalSince1970: 1_762_320_000)
        let urls = PasteboardAttachmentExtractor.extractFiles(
            from: pasteboard,
            tempDirectory: tempDir,
            now: fixedDate
        )
        XCTAssertEqual(urls.count, 1)
        let url = try XCTUnwrap(urls.first)
        XCTAssertEqual(url.pathExtension, "png")
        XCTAssertTrue(url.lastPathComponent.hasPrefix("Pasted Image "))
        XCTAssertEqual(try Data(contentsOf: url), pngData)

        let composer = ComposerModel()
        composer.open("!room:test")
        composer.attach(urls)
        XCTAssertEqual(composer.attachments.count, 1)
        XCTAssertEqual(composer.attachments.first?.url, url)
    }

    func testExtractsNSImageTIFFFromPasteboardAsPNG() throws {
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }

        let image = makeTestImage(width: 12, height: 12)
        pasteboard.clearContents()
        pasteboard.writeObjects([image])

        XCTAssertTrue(PasteboardAttachmentExtractor.hasFilesOrImage(on: pasteboard))

        let urls = PasteboardAttachmentExtractor.extractFiles(
            from: pasteboard,
            tempDirectory: tempDir
        )
        XCTAssertEqual(urls.count, 1)
        let url = try XCTUnwrap(urls.first)
        XCTAssertEqual(url.pathExtension, "png")
        XCTAssertNotNil(NSImage(contentsOf: url))
    }

    func testMultiplePastesAtSameTimestampCreateDistinctAttachmentURLs() throws {
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }

        let image = makeTestImage()
        pasteboard.clearContents()
        pasteboard.writeObjects([image])

        let sameInstant = Date(timeIntervalSince1970: 1_762_320_000)
        let first = PasteboardAttachmentExtractor.extractFiles(
            from: pasteboard,
            tempDirectory: tempDir,
            now: sameInstant
        )
        let second = PasteboardAttachmentExtractor.extractFiles(
            from: pasteboard,
            tempDirectory: tempDir,
            now: sameInstant
        )
        XCTAssertEqual(first.count, 1)
        XCTAssertEqual(second.count, 1)
        XCTAssertNotEqual(first.first, second.first)
        XCTAssertEqual(first.first?.lastPathComponent, second.first?.lastPathComponent)

        let composer = ComposerModel()
        composer.open("!room:test")
        composer.attach(first)
        composer.attach(second)
        XCTAssertEqual(composer.attachments.count, 2)
    }

    func testPrefersFileURLsOverPasteboardIconPreview() throws {
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }

        let existingFile = tempDir.appendingPathComponent("report.pdf")
        try Data("pdf-bytes".utf8).write(to: existingFile)

        let image = makeTestImage()
        pasteboard.clearContents()
        pasteboard.writeObjects([existingFile as NSURL, image])

        let urls = PasteboardAttachmentExtractor.extractFiles(
            from: pasteboard,
            tempDirectory: tempDir
        )
        XCTAssertEqual(urls, [existingFile])
    }

    func testIgnoresRichTextOrSpreadsheetCopyWithTIFFPreview() throws {
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }

        let image = makeTestImage()
        let tiffData = try XCTUnwrap(image.tiffRepresentation)
        let rtfData = Data("{\\rtf1\\ansi hello}".utf8)

        pasteboard.clearContents()
        pasteboard.declareTypes([.rtf, .string, .tiff], owner: nil)
        pasteboard.setData(rtfData, forType: .rtf)
        pasteboard.setString("hello from spreadsheet", forType: .string)
        pasteboard.setData(tiffData, forType: .tiff)

        XCTAssertFalse(PasteboardAttachmentExtractor.hasFilesOrImage(on: pasteboard))
        XCTAssertTrue(
            PasteboardAttachmentExtractor.extractFiles(
                from: pasteboard,
                tempDirectory: tempDir
            ).isEmpty
        )
    }

    func testWriteImageDataSniffsMagicBytesAndPrunesStaleTempDirectories() throws {
        let image = makeTestImage(width: 10, height: 10)
        let tiffData = try XCTUnwrap(image.tiffRepresentation)

        let oldDate = Date(timeIntervalSince1970: 1_700_000_000)
        let oldURL = try XCTUnwrap(
            PasteboardAttachmentExtractor.writeImageData(
                tiffData,
                preferredExtension: "png",
                tempDirectory: tempDir,
                now: oldDate
            )
        )
        XCTAssertEqual(oldURL.pathExtension, "png")
        try FileManager.default.setAttributes(
            [.modificationDate: oldDate, .creationDate: oldDate],
            ofItemAtPath: oldURL.deletingLastPathComponent().path
        )

        let recentDate = oldDate.addingTimeInterval(48 * 3600)
        let recentURL = try XCTUnwrap(
            PasteboardAttachmentExtractor.writeImageData(
                tiffData,
                preferredExtension: "tiff",
                tempDirectory: tempDir,
                now: recentDate
            )
        )
        XCTAssertEqual(recentURL.pathExtension, "png")
        XCTAssertTrue(FileManager.default.fileExists(atPath: recentURL.path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: oldURL.deletingLastPathComponent().path))
    }

    /// The formatters are cached by preference, locale and time zone: a second zone gets a formatter of its own, not
    /// the first zone's from the cache, and a flushed cache (the locale changed) still formats right.
    func testTimeFormatCacheKeepsEachTimeZoneApartAndSurvivesAFlush() throws {
        let sampleDate = Date(timeIntervalSince1970: 1_762_320_000) // 05:20 UTC, 14:20 in Tokyo
        let locale = Locale(identifier: "en_US")
        let utc = try XCTUnwrap(TimeZone(identifier: "UTC"))
        let tokyo = try XCTUnwrap(TimeZone(identifier: "Asia/Tokyo"))

        XCTAssertEqual(TimeFormatPreference.twentyFourHour.formatTime(sampleDate, locale: locale, timeZone: utc), "05:20")
        XCTAssertEqual(TimeFormatPreference.twentyFourHour.formatTime(sampleDate, locale: locale, timeZone: tokyo), "14:20")
        XCTAssertEqual(TimeFormatPreference.twentyFourHour.formatTime(sampleDate, locale: locale, timeZone: utc), "05:20")
        let utcDateTime = TimeFormatPreference.system.formatDateTime(sampleDate, locale: locale, timeZone: utc)
        let tokyoDateTime = TimeFormatPreference.system.formatDateTime(sampleDate, locale: locale, timeZone: tokyo)
        XCTAssertNotEqual(utcDateTime, tokyoDateTime, "each zone has its own date-and-time formatter")

        NotificationCenter.default.post(name: NSLocale.currentLocaleDidChangeNotification, object: nil)
        XCTAssertEqual(TimeFormatPreference.twentyFourHour.formatTime(sampleDate, locale: locale, timeZone: tokyo), "14:20")
    }

    /// Layouts are cached by the whole RichText: the same words with other formatting must not get the first one's
    /// cached blocks.
    func testRichTextLayoutCacheKeepsTheSameWordsWithOtherFormattingApart() {
        let text = "Hello world\nSecond line"
        let bold = RichText(text: text, entities: [TextEntity(kind: .bold, offset: 0, length: 5)])
        let italic = RichText(text: text, entities: [TextEntity(kind: .italic, offset: 0, length: 5)])
        let plain = RichText(text: text)

        let boldBlocks = RichTextLayout.blocks(of: bold)
        XCTAssertEqual(boldBlocks.count, 1)
        XCTAssertEqual(boldBlocks.first?.lines.first?.first?.bold, true)
        XCTAssertEqual(RichTextLayout.blocks(of: bold), boldBlocks, "read again, from the cache")

        let italicRuns = RichTextLayout.blocks(of: italic).flatMap(\.lines).flatMap { $0 }
        XCTAssertTrue(italicRuns.contains { $0.italic })
        XCTAssertFalse(italicRuns.contains { $0.bold }, "not the bold layout from the cache")
        let plainRuns = RichTextLayout.blocks(of: plain).flatMap(\.lines).flatMap { $0 }
        XCTAssertFalse(plainRuns.contains { $0.bold || $0.italic })
    }
}
