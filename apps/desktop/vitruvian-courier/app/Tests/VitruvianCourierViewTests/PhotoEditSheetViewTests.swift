// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import SwiftUI
import VitruvianCourierCore
import XCTest

@testable import VitruvianCourier

/// "Edit with AI…": the sheet in each of its states, light and dark, and the viewer's button. Draws them to PNGs for a
/// person to read (see the BUILD note on VitruvianCourierViewTests), and reads each state's words and buttons back
/// through the accessibility tree, so a state that draws the wrong thing fails.
@MainActor
final class PhotoEditSheetViewTests: XCTestCase {
    private var tempDirs: [URL] = []
    private var suites: [String] = []
    private var previousEnhancedUI: NSNumber = false

    override func setUp() async throws {
        _ = NSApplication.shared
        // SwiftUI builds its accessibility tree only for an assistive client: the tests read the views through it.
        let attribute = "AXEnhancedUserInterface"
        let getter = NSSelectorFromString("accessibilityAttributeValue:")
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        previousEnhancedUI = NSApp.perform(getter, with: attribute)?.takeUnretainedValue() as? NSNumber ?? false
        NSApp.perform(setter, with: true, with: attribute)
    }

    override func tearDown() async throws {
        let attribute = "AXEnhancedUserInterface"
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        NSApp.perform(setter, with: previousEnhancedUI, with: attribute)
        for dir in tempDirs { try? FileManager.default.removeItem(at: dir) }
        tempDirs = []
        for name in suites { ScratchDefaults.suite(named: name)?.removePersistentDomain(forName: name) }
        suites = []
    }

    private func png(_ width: Int, _ height: Int, red: CGFloat) -> Data {
        let image = NSImage(size: NSSize(width: width, height: height), flipped: false) { rect in
            NSColor(calibratedRed: red, green: 0.5, blue: 0.7, alpha: 1).setFill()
            rect.fill()
            NSColor.white.setFill()
            NSBezierPath(ovalIn: rect.insetBy(dx: rect.width * 0.3, dy: rect.height * 0.3)).fill()
            return true
        }
        let rep = NSBitmapImageRep(data: image.tiffRepresentation!)!
        return rep.representation(using: .png, properties: [:])!
    }

    private func makeModel(
        resolution: PhotoEditingResolution, consented: Bool = true,
        result: ImageEditResult? = nil
    ) throws -> PhotoEditModel {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("photo-edit-view-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        tempDirs.append(dir)
        let photo = dir.appendingPathComponent("beach.png")
        try png(800, 600, red: 0.2).write(to: photo)
        let name = "courier.photoEditSheet.\(UUID().uuidString)"
        suites.append(name)
        let consent = PhotoEditConsentStore(defaults: ScratchDefaults.suite(named: name)!)
        if consented { consent.recordConsent(to: .googleAIStudio) }
        let edited = EditedImage(data: png(800, 600, red: 0.8), mimeType: "image/png")
        let backend = PhotoEditBackend(
            isOffered: { true }, resolve: { resolution },
            makeEditor: { kind in StubEditor(provider: kind, result: result ?? .success(edited)) },
            consent: consent
        )
        return PhotoEditModel(
            source: PhotoEditSource(path: photo.path, fileName: "beach.png", mimeType: "image/png", roomID: "!a"),
            backend: backend, draftIntoMessage: { _, _ in true },
            scratchDirectory: dir.appendingPathComponent("drafts")
        )
    }

    private struct StubEditor: AIImageEditor {
        let provider: AIProviderKind
        let result: ImageEditResult
        func edit(image _: Data, mimeType _: String, instruction _: String) async -> ImageEditResult { result }
    }

    private func settle(_ model: PhotoEditModel) async throws {
        for _ in 0 ..< 500 {
            if case .working = model.phase {
                try await Task.sleep(nanoseconds: 10_000_000)
            } else {
                return
            }
        }
        XCTFail("the edit never finished")
    }

    /// Hosts `view` in a window of its own and lets it lay out, for reading it back.
    private func host<V: View>(_ view: V, size: NSSize) -> (NSWindow, NSHostingView<V>) {
        let hosting = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        window.contentView = hosting
        hosting.frame = NSRect(origin: .zero, size: size)
        for _ in 0 ..< 20 {
            RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.004))
            hosting.layoutSubtreeIfNeeded()
        }
        window.displayIfNeeded()
        return (window, hosting)
    }

    /// Every label, title, value and help string in `root`'s accessibility tree.
    private func strings(in root: NSView) -> [String] {
        let attrSelector = NSSelectorFromString("accessibilityAttributeValue:")
        func children(of element: AnyObject) -> [AnyObject] {
            var list: [AnyObject] = (element.accessibilityChildren?() ?? []).map { $0 as AnyObject }
            if element.responds(to: attrSelector),
               let unmanaged = element.perform(attrSelector, with: NSAccessibility.Attribute.children.rawValue as NSString),
               let raw = unmanaged.takeUnretainedValue() as? [AnyObject] {
                for item in raw where !list.contains(where: { $0 === item }) { list.append(item) }
            }
            return list
        }
        func walk(_ element: AnyObject) -> [AnyObject] { [element] + children(of: element).flatMap(walk) }
        func text(_ object: AnyObject?) -> String? {
            if let attributed = object as? NSAttributedString { return attributed.string.isEmpty ? nil : attributed.string }
            if let string = object as? String { return string.isEmpty ? nil : string }
            return nil
        }
        var found: [String] = []
        for node in walk(root) + root.descendants(where: { _ in true }) {
            for name in ["accessibilityLabel", "accessibilityTitle", "accessibilityValue", "accessibilityHelp"] {
                let selector = NSSelectorFromString(name)
                if node.responds(to: selector), let value = text(node.perform(selector)?.takeUnretainedValue()) {
                    found.append(value)
                }
            }
            for attribute: NSAccessibility.Attribute in [.value, .title, .description, .help]
            where node.responds(to: attrSelector) {
                if let value = text(node.perform(attrSelector, with: attribute.rawValue as NSString)?.takeUnretainedValue()) {
                    found.append(value)
                }
            }
        }
        return found
    }

    /// Draws the sheet to PNGs for a person, then reads it back: each of `shows` is on it, none of `hides` is.
    private func draw(_ name: String, _ model: PhotoEditModel, shows: [String], hides: [String] = [],
                      file: StaticString = #filePath, line: UInt = #line) throws {
        let sizes = try Snapshot.render(name, width: 640) {
            PhotoEditSheet(model: model, onClose: {})
        }
        XCTAssertEqual(sizes.count, 2, file: file, line: line)
        let (window, hosted) = host(PhotoEditSheet(model: model, onClose: {}), size: NSSize(width: 640, height: 900))
        defer { window.contentView = nil }
        let found = strings(in: hosted)
        for words in shows {
            XCTAssertTrue(found.contains { $0.contains(words) }, "\(name) should show “\(words)”: \(found)",
                          file: file, line: line)
        }
        for words in hides {
            XCTAssertFalse(found.contains { $0.contains(words) }, "\(name) should not show “\(words)”",
                           file: file, line: line)
        }
    }

    func testSheetDrawsInEachState() async throws {
        // Ready: the photo and the instruction field, and Edit to start.
        let ready = try makeModel(resolution: .service(.googleAIStudio, source: .savedKey))
        try draw("photo-edit-ready", ready, shows: ["What to change", "Cancel"],
                 hides: ["Open AI Settings", "Continue", "Add to Message"])

        // No service can edit photos: the words, Open AI Settings and the key page link.
        let unavailable = try makeModel(resolution: .noService)
        XCTAssertEqual(unavailable.phase, .unavailable(.noService))
        let noServiceWords = try XCTUnwrap(PhotoEditingResolution.noService.unavailableMessage)
        try draw("photo-edit-unavailable", unavailable, shows: [noServiceWords, "Open AI Settings"],
                 hides: ["Add to Message", "Continue"])

        // The first photo to a service: the question.
        let asking = try makeModel(resolution: .service(.googleAIStudio, source: .savedKey), consented: false)
        asking.instruction = "brighten it"
        asking.submit()
        XCTAssertEqual(asking.phase, .confirming(.googleAIStudio))
        try draw("photo-edit-consent", asking, shows: [PhotoEditConsentStore.question(for: .googleAIStudio), "Continue"],
                 hides: ["Add to Message"])

        // A result next to the original.
        let done = try makeModel(resolution: .service(.googleAIStudio, source: .savedKey))
        done.instruction = "brighten it"
        done.submit()
        try await settle(done)
        XCTAssertNotNil(done.outcome)
        try draw("photo-edit-result", done, shows: ["Original", "Edited", "Add to Message", "Save to Mac…"],
                 hides: ["Continue", "Open AI Settings"])

        // An error in plain words.
        let failed = try makeModel(resolution: .service(.googleAIStudio, source: .savedKey), result: .failure(.needsPaidAccess))
        failed.instruction = "brighten it"
        failed.submit()
        try await settle(failed)
        XCTAssertEqual(failed.phase, .failed(.needsPaidAccess, .googleAIStudio))
        try draw("photo-edit-error", failed,
                 shows: [ImageEditFailure.needsPaidAccess.message(service: .googleAIStudio), "Try Again"],
                 hides: ["Add to Message"])
    }

    func testViewerShowsEditWithAIOnlyWhenOffered() throws {
        let model = AttachmentCarouselModel()
        let item = CarouselItem(eventID: "$p1", roomID: "!a", mediaPath: "/tmp/p1.jpg", fileName: "p1.jpg", mimeType: "image/jpeg")
        model.open(items: [item], selectedEventID: "$p1")

        var asked: [String] = []
        for offered in [false, true] {
            func overlay() -> AttachmentCarouselOverlay {
                AttachmentCarouselOverlay(
                    model: model,
                    canEditWithAI: { candidate in
                        asked.append(candidate.eventID)
                        return offered
                    },
                    onEditWithAI: { _ in }
                )
            }
            let sizes = try Snapshot.render("photo-viewer-edit-\(offered ? "on" : "off")", width: 1100, height: 520) {
                overlay()
            }
            XCTAssertEqual(sizes.count, 2)
            let (window, hosted) = host(overlay(), size: NSSize(width: 1100, height: 520))
            defer { window.contentView = nil }
            let found = strings(in: hosted)
            XCTAssertTrue(found.contains { $0.contains("Quick Look") }, "the bar itself is drawn: \(found)")
            XCTAssertEqual(found.contains { $0.contains("Edit with AI…") }, offered,
                           offered ? "offered: the button shows" : "not offered: no button")
        }
        XCTAssertTrue(asked.contains("$p1"), "the bar asks per item whether to show the button")
    }
}
