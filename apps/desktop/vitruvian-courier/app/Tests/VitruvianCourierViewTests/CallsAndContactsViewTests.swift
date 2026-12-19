// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import SwiftUI
import VitruvianCourierCore
import XCTest

@testable import VitruvianCourier

/// The incoming-call banner, the Call menu of a person's card, and the contact card in a chat: drawn for real, and
/// their buttons pressed through the accessibility tree.
@MainActor
final class CallsAndContactsViewTests: XCTestCase {
    private var previousEnhancedUserInterface: Any?
    private static let enhancedUserInterface = "AXEnhancedUserInterface"

    /// SwiftUI builds its accessibility tree (the real controls) only when asked to.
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

    // MARK: - Helpers

    private func hosted<V: View>(_ view: V, size: NSSize = NSSize(width: 560, height: 160)) -> (NSWindow, NSHostingView<V>) {
        let host = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: NSRect(origin: NSPoint(x: -10_000, y: -10_000), size: size),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        host.frame = NSRect(origin: .zero, size: size)
        window.makeKeyAndOrderFront(nil)
        pump(host)
        return (window, host)
    }

    /// Lets the run loop handle what drawing `view` left waiting, and returns as soon as nothing is left to do.
    private func pump(_ view: NSView) {
        AppearanceSnapshot.settle(view)
    }

    /// Lets the run loop and the main actor's tasks (a view's `.task`, a background read coming back) run until
    /// `condition` holds, looking every 10 ms. False if it still doesn't after `timeout`.
    private func waitUntil(_ view: NSView, timeout: TimeInterval = 10,
                           _ condition: () -> Bool) async throws -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while true {
            AppearanceSnapshot.settle(view)
            if condition() { return true }
            if Date() >= deadline { return false }
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    /// Whether any element in the tree carries this accessibility label (pressable or not).
    private func labelled(_ label: String, in root: NSView) -> Bool {
        nodes(in: root).contains { node in
            let text: String? = node.accessibilityLabel?() ?? nil
            return text == label
        }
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

    /// The control with this title or label: a button's title, or its accessibility label.
    private func control(_ title: String, in root: NSView) -> AnyObject? {
        nodes(in: root).first { node in
            let label: String? = node.accessibilityLabel?() ?? nil
            let text: String? = node.accessibilityTitle?() ?? nil
            return (label == title || text == title) && node.accessibilityPerformPress != nil
        }
    }

    private func identified(_ id: String, in root: NSView) -> AnyObject? {
        nodes(in: root).first { ($0.accessibilityIdentifier?() ?? "") == id }
    }

    private func ringing(network: String = "whatsapp") -> IncomingCallModel {
        let model = IncomingCallModel(launchedAt: Date(timeIntervalSince1970: 1000),
                                      clock: { Date(timeIntervalSince1970: 1010) },
                                      scheduler: ManualNotificationScheduler())
        var row = InboxRow(roomID: "!a", network: network, name: "Ana Example", avatarPath: "", isDirect: true,
                           lastTS: 0, preview: "", previewKind: .text, previewMine: false, unread: 0, muted: false)
        row.network = network
        let event = Fixture.callNote("$call", mine: false, ts: 0, body: "Incoming call", state: "ringing", media: "voice")
        var copy = event
        copy.roomID = "!a"
        copy.ts = 1_009_000
        model.observe(copy, in: row)
        return model
    }

    // MARK: - The incoming-call banner

    func testTheBannerNamesTheCallerAndOpensTheNetworksApp() throws {
        let calls = ringing()
        var opened: [URL] = []
        var chats: [String] = []
        let (window, host) = hosted(IncomingCallBanner(calls: calls, openChat: { chats.append($0) },
                                                      openApp: { opened.append($0); return true }))
        defer { window.contentView = nil }
        try Snapshot.render("incoming-call-banner", width: 560) {
            IncomingCallBanner(calls: self.ringing(), openChat: { _ in }, openApp: { _ in true })
        }
        let answer = try XCTUnwrap(control("Open WhatsApp to answer", in: host), "the answer button is there")
        XCTAssertTrue(answer.accessibilityPerformPress?() ?? false)
        XCTAssertEqual(opened.map(\.absoluteString), ["whatsapp://"])
        XCTAssertTrue(chats.isEmpty, "the app opened, so the chat stays where it is")
        XCTAssertNil(calls.current, "answering takes the banner down")
    }

    func testTheBannerOpensTheChatWhenTheAppIsMissingOrUnknown() throws {
        // The network's app isn't installed: the chat.
        let missing = ringing()
        var chats: [String] = []
        var (window, host) = hosted(IncomingCallBanner(calls: missing, openChat: { chats.append($0) }, openApp: { _ in false },
                                                      openWeb: { _ in false }))
        XCTAssertTrue(try XCTUnwrap(control("Open WhatsApp to answer", in: host)).accessibilityPerformPress?() ?? false)
        XCTAssertEqual(chats, ["!a"])
        window.contentView = nil

        // A network with no known app: the button says so and opens the chat.
        let unknown = ringing(network: "slack")
        (window, host) = hosted(IncomingCallBanner(calls: unknown, openChat: { chats.append($0) }, openApp: { _ in true },
                                                   openWeb: { _ in false }))
        XCTAssertTrue(try XCTUnwrap(control("Open chat", in: host)).accessibilityPerformPress?() ?? false)
        XCTAssertEqual(chats, ["!a", "!a"])
        window.contentView = nil
    }

    func testWithTheAppMissingTheNetworksWebsiteIsTriedBeforeTheChat() throws {
        var web: [URL] = []
        var chats: [String] = []
        for (network, site) in [("whatsapp", "https://web.whatsapp.com"), ("telegram", "https://web.telegram.org"),
                                ("facebook", "https://www.messenger.com")] {
            web = []
            let (window, host) = hosted(IncomingCallBanner(
                calls: ringing(network: network), openChat: { chats.append($0) }, openApp: { _ in false },
                openWeb: { web.append($0); return true }))
            let title = "Open \(CallAnswerApp.of(network: network)!.name) to answer"
            XCTAssertTrue(try XCTUnwrap(control(title, in: host), network).accessibilityPerformPress?() ?? false)
            XCTAssertEqual(web.map(\.absoluteString), [site], network)
            window.contentView = nil
        }
        XCTAssertTrue(chats.isEmpty, "the website opened, so the chat stays where it is")

        // Signal has no website: the chat, as for a network with no app at all.
        let (window, host) = hosted(IncomingCallBanner(
            calls: ringing(network: "signal"), openChat: { chats.append($0) }, openApp: { _ in false },
            openWeb: { _ in XCTFail("Signal has no website"); return true }))
        defer { window.contentView = nil }
        XCTAssertTrue(try XCTUnwrap(control("Open Signal to answer", in: host)).accessibilityPerformPress?() ?? false)
        XCTAssertEqual(chats, ["!a"])
    }

    /// One banner state serves every window; only the key window draws it, and Dismiss there ends it for all.
    func testOnlyTheKeyWindowShowsTheBannerAndDismissEndsItForAll() throws {
        let calls = ringing()
        let (otherWindow, other) = hosted(IncomingCallOverlay(calls: calls, isKeyWindow: false, openChat: { _ in }))
        let (keyWindow, key) = hosted(IncomingCallOverlay(calls: calls, isKeyWindow: true, openChat: { _ in }))
        defer { otherWindow.contentView = nil; keyWindow.contentView = nil }
        XCTAssertNil(control("Dismiss", in: other), "a window that isn't key shows no banner")
        XCTAssertTrue(try XCTUnwrap(control("Dismiss", in: key)).accessibilityPerformPress?() ?? false)
        XCTAssertNil(calls.current, "one state: dismissed once, gone everywhere")
        pump(key)
        pump(other)
        XCTAssertNil(control("Dismiss", in: key))
        XCTAssertNil(control("Dismiss", in: other))
    }

    // MARK: - Calling from a person's card

    func testTheCallMenuIsThereOnlyWhenSomeoneCanBeCalled() {
        let known = PersonCallLinks(name: "Ana", identifiers: ["tel:+15550100101"])
        var (window, host) = hosted(PersonCallMenu(links: known), size: NSSize(width: 200, height: 60))
        XCTAssertNotNil(identified("person.callMenu", in: host), "a phone number is known")
        window.contentView = nil

        let unknown = PersonCallLinks(name: "Ana", identifiers: ["telegram:ana"])
        (window, host) = hosted(PersonCallMenu(links: unknown), size: NSSize(width: 200, height: 60))
        XCTAssertNil(identified("person.callMenu", in: host), "a username can't be called")
        window.contentView = nil
    }

    // MARK: - A contact card in the chat

    private func vcardFile() throws -> URL {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("courier-card-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appendingPathComponent("Ana Example.vcf")
        try Data("BEGIN:VCARD\nVERSION:3.0\nFN:Ana Example\nTEL:+1 555-010-0101\nEND:VCARD\n".utf8).write(to: file)
        return file
    }

    private func fileMessage(path: String, name: String, mime: String) throws -> TimelineMessage {
        let event = Event(
            eventID: "$file", roomID: Fixture.room, sender: Fixture.ann, senderName: "Ann Example", mine: false,
            type: "m.room.message",
            content: .object(["msgtype": .string("m.file"), "body": .string(name),
                              "info": .object(["mimetype": .string(mime), "size": .int(80)])]),
            ts: Fixture.millis(1), seq: 1, status: .sent, mediaPath: path)
        return try XCTUnwrap(Fixture.messages([event]).first)
    }

    func testAVCardFileDrawsAsAContactCardWithAddToContacts() async throws {
        let file = try vcardFile()
        let message = try fileMessage(path: file.path, name: "Ana Example.vcf", mime: "text/vcard")
        XCTAssertEqual(message.kind, .file)
        // The card is read in the background; the row draws it once it is ready (the view asks for it when it appears).
        ContactCardCache.shared.removeAllForTesting()
        let (earlyWindow, early) = hosted(FileMessageContent(message: message, preferences: nil),
                                          size: NSSize(width: 320, height: 160))
        // The test lets go of the main actor between turns of the run loop, as the app does: the view's task and the
        // cache's notification are main-actor work.
        _ = try await waitUntil(early) { early.fittingSize.height > 60 }
        let redrawn = early.fittingSize
        earlyWindow.contentView = nil
        let (window, host) = hosted(FileMessageContent(message: message, preferences: nil),
                                    size: NSSize(width: 320, height: 160))
        defer { window.contentView = nil }
        // The row that asked for the card is the size of the card once it was ready, not the file chip it began as.
        XCTAssertEqual(redrawn.height, host.fittingSize.height, accuracy: 1, "the row drew the card when it was ready")
        try Snapshot.render("contact-card", width: 320) {
            ContactCardView(card: ContactCard(name: "Ana Example", organization: "Example Co",
                                              phones: ["+1 555-010-0101"], emails: ["ana@example.com"]),
                            fileURL: file)
        }
        let add = try XCTUnwrap(identified("contactCard.add", in: host), "a vCard shows Add to Contacts")
        XCTAssertTrue(add.accessibilityPerformPress != nil)
    }

    func testAnyOtherFileStaysAFileChip() async throws {
        // The file holds a real contact card, but neither its name nor its type says vCard: it must stay a file. (Plain
        // text such as "hello" could never read as a card, so it would not show whether anything is gated.)
        let card = try vcardFile()
        let file = card.deletingLastPathComponent().appendingPathComponent("notes.txt")
        try FileManager.default.copyItem(at: card, to: file)
        ContactCardCache.shared.removeAllForTesting()
        // The row's own background read, done here first so it has certainly finished: it must not read the file.
        let read = await ContactCardCache.shared.load(fileName: "notes.txt", mimeType: "text/plain", path: file.path)
        XCTAssertNil(read, "only a file named or typed as a vCard is read as a contact card")
        let message = try fileMessage(path: file.path, name: "notes.txt", mime: "text/plain")
        let (window, host) = hosted(FileMessageContent(message: message, preferences: nil),
                                    size: NSSize(width: 320, height: 160))
        defer { window.contentView = nil }
        XCTAssertNil(identified("contactCard.add", in: host), "no contact card for a file that isn't a vCard")
        XCTAssertTrue(labelled("notes.txt", in: host), "the file chip is drawn instead")
    }

    func testAddToContactsHandsTheFileOver() throws {
        let file = try vcardFile()
        var opened: [URL] = []
        let (window, host) = hosted(
            ContactCardView(card: ContactCard(name: "Ana Example"), fileURL: file, open: { opened.append($0) }),
            size: NSSize(width: 320, height: 160))
        defer { window.contentView = nil }
        let add = try XCTUnwrap(identified("contactCard.add", in: host))
        XCTAssertTrue(add.accessibilityPerformPress?() ?? false)
        XCTAssertEqual(opened, [file])
    }

    // MARK: - The draft says what it shares

    func testTheDraftChipOfAContactSaysWhatWillBeShared() async throws {
        let file = try vcardFile()
        ContactCardCache.shared.removeAllForTesting()
        let attachment = ComposerAttachment(url: file, size: 80)
        let (window, host) = hosted(PendingAttachmentChip(attachment: attachment, remove: {}),
                                    size: NSSize(width: 360, height: 90))
        defer { window.contentView = nil }
        var line: String?
        _ = try await waitUntil(host) {
            if let node = identified("composer.contactSummary", in: host) {
                // SwiftUI's text may be offered as its label, value, title or description: whichever holds the words.
                line = ["accessibilityLabel", "accessibilityValue", "accessibilityTitle"].lazy.compactMap { key in
                    (node as? NSObject)?.value(forKey: key) as? String
                }.first { !$0.isEmpty }
            }
            return line != nil
        }
        XCTAssertEqual(line, "Shares Ana Example: 1 phone number")
    }

    func testTheDraftChipOfAnyOtherFileSaysNothingExtra() async throws {
        // A file that holds a real contact card but isn't named as one: its chip must not read it. A real vCard's chip,
        // drawn after it, is the control: once that line shows, the first chip's read (had it started one, first) has
        // had its turn too, so the check below is not just "too early to tell".
        let card = try vcardFile()
        let notes = card.deletingLastPathComponent().appendingPathComponent("notes.txt")
        try FileManager.default.copyItem(at: card, to: notes)
        ContactCardCache.shared.removeAllForTesting()
        let (notesWindow, notesHost) = hosted(
            PendingAttachmentChip(attachment: ComposerAttachment(url: notes, size: 80), remove: {}),
            size: NSSize(width: 360, height: 90))
        let (cardWindow, cardHost) = hosted(
            PendingAttachmentChip(attachment: ComposerAttachment(url: card, size: 80), remove: {}),
            size: NSSize(width: 360, height: 90))
        defer { notesWindow.contentView = nil; cardWindow.contentView = nil }
        let cardRead = try await waitUntil(cardHost) { identified("composer.contactSummary", in: cardHost) != nil }
        XCTAssertTrue(cardRead, "the control: the real vCard's chip says what it shares")
        pump(notesHost)
        XCTAssertNil(identified("composer.contactSummary", in: notesHost), "a file not named as a vCard isn't read as one")
    }
}
