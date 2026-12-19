// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import VitruvianCourierCore
import SwiftUI
import XCTest

@testable import VitruvianCourier

/// The Beeper-like bubble look: saturated outgoing vs neutral incoming, the time inside each bubble, the sender's name
/// inside the first incoming bubble of a group cluster, links in the bubble's text colour with a small arrow, and
/// large pictures (sized from the file when the message has no width/height). Look at bubble-beeper-*, image-large-*.
@MainActor
final class BubbleBeeperLookSnapshotTests: XCTestCase {
    private var previousEnhancedUserInterface: Any?
    private static let enhancedUserInterface = "AXEnhancedUserInterface"

    /// SwiftUI builds its accessibility tree (the texts drawn) only when asked to: the checks below read it.
    override func setUp() async throws {
        _ = NSApplication.shared
        let getter = NSSelectorFromString("accessibilityAttributeValue:")
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        previousEnhancedUserInterface = NSApp.perform(getter, with: Self.enhancedUserInterface)?
            .takeUnretainedValue() as? NSNumber ?? false
        NSApp.perform(setter, with: true, with: Self.enhancedUserInterface)
    }

    override func tearDown() async throws {
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        NSApp.perform(setter, with: previousEnhancedUserInterface ?? false, with: Self.enhancedUserInterface)
    }

    private func appearance() -> AppearancePreferences {
        let name = "test.courier.bubble.look.\(UUID().uuidString)"
        let prefs = AppearancePreferences(defaults: ScratchDefaults.suite(named: name)!)
        prefs.themePreset = .slate
        return prefs
    }

    private func timeline(_ events: [Event], direct: Bool, showTimes: Bool = true) -> some View {
        let ui = MessageUI()
        var actions = VitruvianCourier.MessageActions(now: { Fixture.now })
        actions.appearance = appearance()
        actions.showMessageTimestamps = showTimes
        return VStack(spacing: 0) {
            ForEach(Fixture.items(events, isDirect: direct)) { item in
                TimelineItemView(item: item, isSelected: false, showsSent: false, actions: actions, ui: ui)
            }
        }
        .padding(14)
    }

    private var events: [Event] {
        [
            Fixture.text("$b1", "Are we still on for the hike on Saturday? I can drive if you want, the trailhead is about forty minutes out of town.", mine: false, ts: 9),
            Fixture.text("$b2", "Hi!", mine: false, ts: 8),
            Fixture.text("$b3", "Yes, see you at eight. Route: https://example.com/trails/ridge-loop", mine: true, ts: 4),
            Fixture.text("$b4", "Great", mine: true, ts: 3),
            Fixture.text("$b5", "Bring water!", mine: false, ts: 2, sender: "@bo:courier.local", name: "Bo Example"),
        ]
    }

    // MARK: - Reading what was drawn

    /// `view` drawn at `width` (as tall as it needs) in a window of its own, laid out and settled. The caller lets go
    /// of the window (`contentView = nil`).
    private func drawn<V: View>(_ view: V, width: CGFloat) -> (NSWindow, NSView) {
        let host = NSHostingView(rootView: view.frame(width: width).fixedSize(horizontal: false, vertical: true))
        let size = NSSize(width: width, height: max(host.fittingSize.height, 1))
        let window = NSWindow(contentRect: NSRect(origin: NSPoint(x: -10_000, y: -10_000), size: size),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        host.frame = NSRect(origin: .zero, size: size)
        window.makeKeyAndOrderFront(nil)
        AppearanceSnapshot.settle(host)
        return (window, host)
    }

    private func nodes(in root: NSView) -> [AnyObject] {
        let attribute = NSSelectorFromString("accessibilityAttributeValue:")
        func children(of element: AnyObject) -> [AnyObject] {
            var list: [AnyObject] = (element.accessibilityChildren?() ?? []).map { $0 as AnyObject }
            if element.responds(to: attribute),
               let raw = element.perform(attribute, with: NSAccessibility.Attribute.children.rawValue as NSString)?
               .takeUnretainedValue() as? [AnyObject] {
                for item in raw where !list.contains(where: { $0 === item }) { list.append(item) }
            }
            return list
        }
        func walk(_ element: AnyObject) -> [AnyObject] { [element] + children(of: element).flatMap(walk) }
        return walk(root)
    }

    /// The words one element offers: its label, title and value (SwiftUI puts a text's words in one of them).
    private func words(of node: AnyObject) -> [String] {
        var found: [String] = []
        let label: String? = node.accessibilityLabel?() ?? nil
        let title: String? = node.accessibilityTitle?() ?? nil
        found += [label, title].compactMap { $0 }
        if let object = node as? NSObject, object.responds(to: NSSelectorFromString("accessibilityValue")) {
            switch object.value(forKey: "accessibilityValue") {
            case let text as String: found.append(text)
            case let text as NSAttributedString: found.append(text.string)
            default: break
            }
        }
        return found.filter { !$0.isEmpty }
    }

    /// Every word the drawn view offers, element by element.
    private func texts(in root: NSView) -> [String] { nodes(in: root).flatMap(words(of:)) }

    private func messages(_ events: [Event], direct: Bool) -> [TimelineMessage] {
        var found: [TimelineMessage] = []
        for case let .message(message) in Fixture.items(events, isDirect: direct) { found.append(message) }
        return found
    }

    /// The time each message shows in its bubble, as the bubble writes it.
    private func bubbleTimes(_ events: [Event], direct: Bool) -> [String] {
        let format = VitruvianCourier.MessageActions(now: { Fixture.now }).timeFormat
        return messages(events, direct: direct).filter(\.showsTime).map {
            format.formatTime(Date(timeIntervalSince1970: Double($0.ts) / 1000))
        }
    }

    // MARK: - The look

    /// In a group, the first incoming bubble of each sender's run carries their name, and every bubble its time.
    func testGroupLook() throws {
        try Snapshot.render("bubble-beeper-group", width: 620) { timeline(events, direct: false) }
        let (window, host) = drawn(timeline(events, direct: false), width: 620)
        defer { window.contentView = nil }
        let shown = texts(in: host)
        let senders = Set(messages(events, direct: false).filter { !$0.mine && $0.startsGroup }.map(\.senderName))
        XCTAssertTrue(senders.contains("Bo Example"), "the fixture has a second sender: \(senders)")
        for name in senders {
            XCTAssertTrue(shown.contains(name), "\(name) is named in their first bubble; drawn: \(shown)")
        }
        let times = bubbleTimes(events, direct: false)
        XCTAssertFalse(times.isEmpty)
        for time in times { XCTAssertTrue(shown.contains(time), "the time \(time) is in its bubble; drawn: \(shown)") }
    }

    /// A long sender name in a narrow window truncates inside its bubble; it doesn't push the bubble wider.
    func testLongSenderNameInANarrowBubbleTruncates() throws {
        let long = "Alexandrina Wolfeschlegelsteinhausenbergerdorff-Montgomery the Third"
        let events = [
            Fixture.text("$n1", "On my way.", mine: false, ts: 5, sender: "@alex:courier.local", name: long),
            Fixture.text("$n2", "See you there", mine: true, ts: 4),
            Fixture.text("$n3", "A reply that is long enough to wrap onto a second line in this narrow window.",
                         mine: false, ts: 2, sender: "@alex:courier.local", name: long),
        ]
        try Snapshot.render("bubble-long-sender-name-narrow", width: 260) { timeline(events, direct: false) }
        // The name as drawn: its frame, on screen, stays inside the 260 pt window (a name that pushed its bubble wider
        // would reach past the window's edge, since nothing clips a SwiftUI view to its parent's frame).
        let (window, host) = drawn(timeline(events, direct: false), width: 260)
        defer { window.contentView = nil }
        let names = nodes(in: host).filter { words(of: $0).contains(long) }
        XCTAssertFalse(names.isEmpty, "the sender's name is drawn")
        for node in names {
            let frame = try XCTUnwrap((node as? NSAccessibilityElementProtocol)?.accessibilityFrame())
            XCTAssertGreaterThan(frame.width, 0, "the name is not squeezed to nothing")
            XCTAssertGreaterThanOrEqual(frame.minX, window.frame.minX - 0.5, "the name starts inside the window")
            XCTAssertLessThanOrEqual(frame.maxX, window.frame.maxX + 0.5, "the name ends inside the window: it truncates")
        }
    }

    /// A link with an embed card (YouTube) is drawn as that one card, carrying the preview's title, not also as a
    /// link card for the same address; other links in the message keep theirs.
    func testAnEmbeddedLinkGetsOneCardNotTwo() throws {
        let youtube = "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        let article = "https://example.org/article"
        var event = Fixture.text("$yt", "\(youtube) and \(article)", mine: true, ts: 3)
        event.linkPreviews = [
            LinkPreviewItem(matchedURL: youtube, url: youtube, title: "Never Gonna Give You Up", siteName: "YouTube"),
            LinkPreviewItem(matchedURL: article, url: article, title: "An article", siteName: "example.org"),
        ]
        let items = Fixture.items([event], isDirect: false)
        var message: TimelineMessage?
        for case let .message(m) in items { message = m }
        let shown = try XCTUnwrap(message)
        XCTAssertNotNil(ExternalEmbedDescriptor.first(in: shown))
        XCTAssertEqual(ExternalEmbedDescriptor.cardPreviews(in: shown).map(\.title), ["An article"],
                       "the YouTube preview is not drawn as a second card")
        XCTAssertEqual(ExternalEmbedDescriptor.embedTitle(in: shown), "Never Gonna Give You Up")

        var plain = Fixture.text("$pl", article, mine: false, ts: 2)
        plain.linkPreviews = [LinkPreviewItem(matchedURL: article, url: article, title: "An article")]
        for case let .message(m) in Fixture.items([plain], isDirect: false) {
            XCTAssertEqual(ExternalEmbedDescriptor.cardPreviews(in: m).count, 1, "no embed: every preview is a card")
            XCTAssertNil(ExternalEmbedDescriptor.embedTitle(in: m))
        }
        _ = try Snapshot.render("bubble-embed-single-card", width: 420) { timeline([event], direct: false) }
    }

    /// A direct chat names no one in its bubbles, and with timestamps turned off no bubble shows its time.
    func testDirectLookNoTimestamps() throws {
        try Snapshot.render("bubble-beeper-direct-notimes", width: 620) {
            timeline(events, direct: true, showTimes: false)
        }
        let times = bubbleTimes(events, direct: true)
        XCTAssertFalse(times.isEmpty)
        // The control: with timestamps on, the same chat does show them, so their absence below means something.
        let (onWindow, on) = drawn(timeline(events, direct: true, showTimes: true), width: 620)
        let shownWithTimes = texts(in: on)
        onWindow.contentView = nil
        XCTAssertTrue(times.allSatisfy { shownWithTimes.contains($0) }, "timestamps on: every time shows; drawn: \(shownWithTimes)")

        let (window, host) = drawn(timeline(events, direct: true, showTimes: false), width: 620)
        defer { window.contentView = nil }
        let shown = texts(in: host)
        for time in times {
            XCTAssertFalse(shown.contains { $0.contains(time) }, "timestamps off: \(time) is not drawn; drawn: \(shown)")
        }
        XCTAssertFalse(shown.contains("Bo Example"), "a direct chat doesn't name the sender in the bubble")
        XCTAssertTrue(shown.contains { $0.contains("Bring water!") }, "the messages themselves are drawn")
    }

    /// A bridged picture with no width/height in its event is sized from the file, up to 400 pt, not a 240x180 box.
    func testImageWithoutDimensionsUsesFileSize() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("courier-img-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent("wide.png")
        let image = NSImage(size: NSSize(width: 1200, height: 600), flipped: false) { rect in
            NSGradient(colors: [.systemTeal, .systemIndigo])?.draw(in: rect, angle: 30)
            return true
        }
        let rep = NSBitmapImageRep(data: image.tiffRepresentation!)!
        try rep.representation(using: .png, properties: [:])!.write(to: url)

        let size = ImagePixelSizeReader.read(url.path)
        XCTAssertEqual(size?.width, 1200)
        XCTAssertEqual(size?.height, 600)

        var event = Fixture.mediaEvent("$img1", msgtype: "m.image", body: "wide.png", ts: 3)
        event.mediaPath = url.path
        let sized = EnhancedImageView.proportionalSize(width: 1200, height: 600)
        XCTAssertEqual(sized.width, 400)
        XCTAssertEqual(sized.height, 200)
        XCTAssertEqual(EnhancedImageView.longestSide, 400)

        let sizes = try Snapshot.render("image-large", width: 620) { timeline([event], direct: false) }
        XCTAssertEqual(sizes.count, 2)
    }
}
