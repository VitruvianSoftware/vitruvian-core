// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Contacts
import XCTest

@testable import VitruvianCourierCore

/// Sending a contact (a .vcf file) and drawing one that arrives: what is a vCard, what it says, and the file a contact
/// becomes. Reading and writing a vCard needs no Contacts permission, so none of this touches the person's address book.
/// A flag a background read can set and a test read.
final class LockedFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var flag = false
    func set() { lock.withLock { flag = true } }
    var value: Bool { lock.withLock { flag } }
}

final class ContactCardTests: XCTestCase {
    private let vcf = """
        BEGIN:VCARD
        VERSION:3.0
        N:Example;Ana;;;
        FN:Ana Example
        ORG:Example Co
        TEL;TYPE=CELL:+1 555-010-0101
        TEL;TYPE=WORK:+1 555-010-0199
        EMAIL;TYPE=INTERNET:ana@example.com
        END:VCARD
        """

    private func temporaryDirectory() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("courier-contact-test-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: url) }
        return url
    }

    func testAFileIsAVCardByItsTypeOrItsName() {
        XCTAssertTrue(ContactCard.isVCard(fileName: "Ana.vcf", mimeType: "application/octet-stream"))
        XCTAssertTrue(ContactCard.isVCard(fileName: "contact", mimeType: "text/vcard"))
        XCTAssertTrue(ContactCard.isVCard(fileName: "contact", mimeType: "text/x-vcard; charset=utf-8"))
        XCTAssertFalse(ContactCard.isVCard(fileName: "notes.txt", mimeType: "text/plain"))
        XCTAssertFalse(ContactCard.isVCard(fileName: "photo.png", mimeType: "image/png"))
    }

    func testAVCardReadsAsANameNumbersAndEmail() throws {
        let card = try XCTUnwrap(ContactCard.parse(Data(vcf.utf8)))
        XCTAssertEqual(card.name, "Ana Example")
        XCTAssertEqual(card.organization, "Example Co")
        XCTAssertEqual(card.phones, ["+1 555-010-0101", "+1 555-010-0199"])
        XCTAssertEqual(card.emails, ["ana@example.com"])
        XCTAssertNil(ContactCard.parse(Data("not a vcard".utf8)))
        XCTAssertNil(ContactCard.parse(Data()))
    }

    func testAContactBecomesAVCardFileThatReadsBack() throws {
        let contact = CNMutableContact()
        contact.givenName = "Ana"
        contact.familyName = "Example"
        contact.phoneNumbers = [CNLabeledValue(label: CNLabelPhoneNumberMobile,
                                               value: CNPhoneNumber(stringValue: "+15550100101"))]
        contact.emailAddresses = [CNLabeledValue(label: CNLabelWork, value: "ana@example.com" as NSString)]

        let url = try ContactCard.writeVCard(for: contact, under: try temporaryDirectory())
        XCTAssertEqual(url.lastPathComponent, "Ana Example.vcf")
        XCTAssertEqual(url.pathExtension, "vcf")
        let card = try XCTUnwrap(ContactCard.read(atPath: url.path))
        XCTAssertEqual(card.name, "Ana Example")
        XCTAssertEqual(card.phones, ["+15550100101"])
        XCTAssertEqual(card.emails, ["ana@example.com"])
        // A vCard the picker handed back with every key needs no second look in the address book (and so no permission).
        XCTAssertTrue(contact.areKeysAvailable(ContactCard.requiredKeys))
    }

    func testTheFileNameHoldsNothingAFileNameCannot() {
        XCTAssertEqual(ContactCard.fileName(forName: "Ana/Example: the \u{0}boss"), "Ana Example  the  boss.vcf")
        XCTAssertEqual(ContactCard.fileName(forName: "  "), "Contact.vcf")
        XCTAssertEqual(ContactCard.fileName(forName: String(repeating: "x", count: 200)).count, 84)
    }

    func testTheCacheReadsOffTheMainThreadAndOnlyForVCards() async throws {
        let directory = try temporaryDirectory()
        let file = directory.appendingPathComponent("Ana.vcf")
        try Data(vcf.utf8).write(to: file)
        let cache = ContactCardCache()
        XCTAssertNil(cache.cached(path: file.path), "asking never reads the disk: nothing is known until it is loaded")

        // The load tells the timeline (a file fact for this path) when the card is ready.
        let told = expectation(description: "the row is told the card is ready")
        let observer = NotificationCenter.default.addObserver(
            forName: ImagePixelSizeReader.didLearnSizeNotification, object: nil, queue: nil
        ) { note in
            if note.userInfo?[ImagePixelSizeReader.pathUserInfoKey] as? String == file.path { told.fulfill() }
        }
        defer { NotificationCenter.default.removeObserver(observer) }
        let loaded = await cache.load(fileName: "Ana.vcf", mimeType: "text/vcard", path: file.path)
        XCTAssertEqual(loaded?.name, "Ana Example")
        await fulfillment(of: [told], timeout: 5)
        try FileManager.default.removeItem(at: file)
        XCTAssertEqual(cache.cached(path: file.path)?.name, "Ana Example", "read once, then remembered")

        let none = await cache.load(fileName: "Ana.png", mimeType: "image/png", path: file.path)
        XCTAssertNil(none, "not a vCard by name or type")
        let missing = await cache.load(fileName: "Bo.vcf", mimeType: "text/vcard",
                                       path: directory.appendingPathComponent("Bo.vcf").path)
        XCTAssertNil(missing, "a file that hasn't arrived")
        let empty = await cache.load(fileName: "Ana.vcf", mimeType: "text/vcard", path: "")
        XCTAssertNil(empty)
    }

    @MainActor
    func testTheLoadRunsOffTheMainThread() async throws {
        let directory = try temporaryDirectory()
        let file = directory.appendingPathComponent("Ana.vcf")
        try Data(vcf.utf8).write(to: file)
        let onMain = LockedFlag()
        let cache = ContactCardCache(read: { path in
            if Thread.isMainThread { onMain.set() }
            return ContactCard.read(atPath: path)
        })
        // Called from the main actor, as a view's task is: the disk read still isn't done there.
        let card = await cache.load(fileName: "Ana.vcf", mimeType: "text/vcard", path: file.path)
        XCTAssertEqual(card?.name, "Ana Example")
        XCTAssertFalse(onMain.value, "the vCard was read on the main thread")
    }

    // MARK: - Picked contacts and their keys

    func testAContactWithAllItsKeysIsUsedAsIsAndNeverReadAgain() async {
        let contact = CNMutableContact()
        contact.givenName = "Ana"
        XCTAssertTrue(ContactCard.hasRequiredKeys(contact), "a contact made in memory has every key")
        var fetched = 0
        let completed = await ContactCard.complete(contact, fetch: { _ in fetched += 1; return nil })
        XCTAssertEqual(completed?.givenName, "Ana")
        XCTAssertEqual(fetched, 0, "keys present: no second read, so no Contacts permission")
    }

    func testAContactMissingKeysIsReadAgainOnlyThen() async {
        let picked = CNMutableContact()
        picked.givenName = "Ana"
        let full = CNMutableContact()
        full.givenName = "Ana Full"
        var fetched: [CNContact] = []
        let completed = await ContactCard.complete(picked, hasKeys: { _ in false }, fetch: { contact in
            fetched.append(contact)
            return full
        })
        XCTAssertEqual(fetched.count, 1, "keys missing: read again, once")
        XCTAssertEqual(completed?.givenName, "Ana Full")
        // The person says no (or it is gone): nothing is sent.
        let refused = await ContactCard.complete(picked, hasKeys: { _ in false }, fetch: { _ in nil })
        XCTAssertNil(refused)
        // The check is the vCard's own list of keys, not a guess.
        XCTAssertEqual(ContactCard.requiredKeys.count, 1)
    }

    // MARK: - Where the file goes, and its end

    func testTheVCardIsWrittenWhereTheComposerCleansUp() throws {
        let contact = CNMutableContact()
        contact.givenName = "Ana"
        let url = try ContactCard.writeVCard(for: contact)
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        XCTAssertTrue(PhotoEditScratch.isInside(url), "in the scratch folder the composer and the launch sweep clean")
        XCTAssertFalse(url.deletingLastPathComponent().lastPathComponent.hasPrefix("courier-contact-"),
                       "a folder per card, named by nothing a person chose")
    }

    @MainActor
    func testTheVCardGoesWhenItIsTakenOutOfTheDraft() throws {
        let root = try temporaryDirectory()
        let composer = ComposerModel(sender: FakeSender())
        composer.open("!room")
        composer.scratchRoot = root
        let contact = CNMutableContact()
        contact.givenName = "Ana"
        let url = try ContactCard.writeVCard(for: contact, under: root)
        composer.attach([url])
        XCTAssertEqual(composer.attachments.count, 1)
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path), "kept while it waits in the draft")
        composer.removeAttachment(try XCTUnwrap(composer.attachments.first).id)
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path), "taken out: the file goes")
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.deletingLastPathComponent().path), "and its folder")
    }

    func testTheLaunchSweepRemovesAStaleVCardFolder() throws {
        let root = try temporaryDirectory()
        let contact = CNMutableContact()
        contact.givenName = "Ana"
        let url = try ContactCard.writeVCard(for: contact, under: root)
        let later = Date().addingTimeInterval(PhotoEditScratch.maxAge + 60)
        XCTAssertEqual(PhotoEditScratch.sweep(directory: root, now: later), 1)
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
    }

    @MainActor
    func testTheComposerOffersSendContactWhereItOffersFiles() {
        let composer = ComposerModel(sender: FakeSender())
        composer.open("!room")
        composer.network = "whatsapp"
        composer.features = ChatFeatures(reply: true, source: .stored,
                                         fileFeatures: FileKindFeatures(supported: true, mimeTypes: ["*/*"]))
        XCTAssertTrue(composer.toolRowItems().contains { $0.kind == .contact && $0.isEnabled })
        XCTAssertEqual(composer.toolRowItems().map(\.kind).suffix(2), [.contact, .ai], "just before AI")
        composer.features = ChatFeatures(reply: true, source: .stored,
                                         fileFeatures: FileKindFeatures(supported: false))
        XCTAssertFalse(composer.toolRowItems().contains { $0.kind == .contact }, "a chat that takes no files takes no contact")
    }

    /// Message ▸ Send Contact… asks `canSendContact`, the same gate as the composer's tool.
    @MainActor
    func testSendContactIsOnlyOfferedWhereTheChatTakesFiles() {
        let composer = ComposerModel(sender: FakeSender())
        XCTAssertFalse(composer.canSendContact, "no chat open")
        composer.open("!room")
        composer.network = "whatsapp"
        composer.features = ChatFeatures(reply: true, source: .stored,
                                         fileFeatures: FileKindFeatures(supported: true, mimeTypes: ["*/*"]))
        XCTAssertTrue(composer.canSendContact)
        composer.features = ChatFeatures(reply: true, source: .stored, fileFeatures: FileKindFeatures(supported: false))
        XCTAssertFalse(composer.canSendContact, "the chat can't take files, so it can't take a contact card")
        XCTAssertFalse(composer.toolRowItems().contains { $0.kind == .contact }, "the tool and the menu agree")
    }

    // MARK: - Reading a vCard that arrives defensively

    func testMalformedVCardsReadAsNothingAndDoNotCrash() {
        let broken = [
            "BEGIN:VCARD", "BEGIN:VCARD\nEND:VCARD", "BEGIN:VCARD\nVERSION:3.0\nFN:Ana", "END:VCARD\nBEGIN:VCARD",
            "BEGIN:VCARD\nVERSION:9.9\nFN:Ana\nEND:VCARD\n\u{0}\u{0}", String(repeating: "BEGIN:VCARD\n", count: 500),
            "BEGIN:VCARD\nVERSION:3.0\nPHOTO;ENCODING=b:!!!notbase64!!!\nEND:VCARD",
        ]
        for text in broken { _ = ContactCard.parse(Data(text.utf8)) }
        XCTAssertNil(ContactCard.parse(Data([0xFF, 0xFE, 0x00, 0x42, 0x80])), "bytes that are no text at all")
    }

    func testAFileWithSeveralContactsShowsTheFirstAndAPhotoDoesNotMatter() throws {
        let photo = Data(repeating: 0x41, count: 4096).base64EncodedString()
        let two = """
            BEGIN:VCARD
            VERSION:3.0
            FN:Ana Example
            PHOTO;ENCODING=b;TYPE=JPEG:\(photo)
            TEL:+15550100101
            END:VCARD
            BEGIN:VCARD
            VERSION:3.0
            FN:Bo Other
            END:VCARD
            """
        let card = try XCTUnwrap(ContactCard.parse(Data(two.utf8)))
        XCTAssertEqual(card.name, "Ana Example")
        XCTAssertEqual(card.phones.count, 1)
    }

    func testAFileOverTheSizeLimitOrEmptyIsNeverRead() throws {
        let directory = try temporaryDirectory()
        let big = directory.appendingPathComponent("Big.vcf")
        try Data(vcf.utf8).write(to: big)
        let handle = try FileHandle(forWritingTo: big)
        try handle.truncate(atOffset: UInt64(ContactCard.maxFileBytes + 1)) // sparse: no real 5 MB written
        try handle.close()
        XCTAssertNil(ContactCard.read(atPath: big.path), "a file over the limit is not read")
        let empty = directory.appendingPathComponent("Empty.vcf")
        try Data().write(to: empty)
        XCTAssertNil(ContactCard.read(atPath: empty.path))
        XCTAssertNil(ContactCard.read(atPath: directory.path), "a folder is not a card")
    }

    func testANameWithVCardSyntaxInItIsEscapedWhenWritten() throws {
        let contact = CNMutableContact()
        contact.givenName = "Ana;Evil,\\n"
        contact.familyName = "END:VCARD\nTEL:+19999999999"
        contact.emailAddresses = [CNLabeledValue(label: CNLabelWork, value: "ana@example.com" as NSString)]
        let data = try ContactCard.vCardData(for: contact)
        let text = String(decoding: data, as: UTF8.self)
        // Judged by lines: the name's own words may appear inside a field, but only as that field's escaped text.
        let lines = text.components(separatedBy: .newlines)
        XCTAssertEqual(lines.filter { $0 == "BEGIN:VCARD" }.count, 1, "one card")
        XCTAssertEqual(lines.filter { $0 == "END:VCARD" }.count, 1, "the name can't end the card early")
        XCTAssertFalse(lines.contains { $0.hasPrefix("TEL") }, "the name can't add a line of its own")
        let back = try XCTUnwrap(ContactCard.parse(data))
        XCTAssertTrue(back.phones.isEmpty, "a name never becomes a phone number")
        XCTAssertEqual(back.emails, ["ana@example.com"])
    }

    // MARK: - Hardening: who can read the file, and what is read

    private func mode(_ url: URL) throws -> Int {
        try XCTUnwrap(FileManager.default.attributesOfItem(atPath: url.path)[.posixPermissions] as? NSNumber).intValue
    }

    func testTheVCardAndItsFoldersAreForThisUserOnly() throws {
        let base = try temporaryDirectory()
        let root = base.appendingPathComponent("not-yet-made") // made by the write, not by the test
        let contact = CNMutableContact()
        contact.givenName = "Ana"
        let url = try ContactCard.writeVCard(for: contact, under: root)
        XCTAssertEqual(try mode(url), 0o600, "the card: read and write for this user only")
        XCTAssertEqual(try mode(url.deletingLastPathComponent()), 0o700, "its folder")
        XCTAssertEqual(try mode(root), 0o700, "and the folder made for it")
        // A second card goes in the existing root, and is as private.
        let second = try ContactCard.writeVCard(for: contact, under: root)
        XCTAssertEqual(try mode(second), 0o600)
        XCTAssertEqual(try mode(second.deletingLastPathComponent()), 0o700)
    }

    func testASymlinkIsNeverFollowedAndOnlyARegularFileIsRead() throws {
        let directory = try temporaryDirectory()
        let real = directory.appendingPathComponent("Ana.vcf")
        try Data(vcf.utf8).write(to: real)
        XCTAssertEqual(ContactCard.read(atPath: real.path)?.name, "Ana Example", "the file itself reads")

        let link = directory.appendingPathComponent("Link.vcf")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: real)
        XCTAssertNil(ContactCard.read(atPath: link.path), "a symlink to a card is not followed")
        let dangling = directory.appendingPathComponent("Dangling.vcf")
        try FileManager.default.createSymbolicLink(atPath: dangling.path, withDestinationPath: "/nonexistent/x.vcf")
        XCTAssertNil(ContactCard.read(atPath: dangling.path))

        // A pipe is no card, and opening it must not hang waiting for a writer.
        let pipe = directory.appendingPathComponent("Pipe.vcf")
        XCTAssertEqual(mkfifo(pipe.path, 0o600), 0)
        let finished = expectation(description: "a pipe is refused, not waited on")
        DispatchQueue.global().async {
            XCTAssertNil(ContactCard.read(atPath: pipe.path))
            finished.fulfill()
        }
        wait(for: [finished], timeout: 5)
    }

    func testTheSizeLimitIsEnforcedOnTheOpenedFile() throws {
        let directory = try temporaryDirectory()
        let exact = directory.appendingPathComponent("Exact.vcf")
        // A card followed by blank lines up to exactly the limit still reads; one byte more does not.
        var data = Data("BEGIN:VCARD\nVERSION:3.0\nFN:Ana Example\nEND:VCARD\n".utf8)
        data.append(contentsOf: [UInt8](repeating: 0x0A, count: ContactCard.maxFileBytes - data.count))
        try data.write(to: exact)
        XCTAssertEqual(try XCTUnwrap(FileManager.default.attributesOfItem(atPath: exact.path)[.size] as? NSNumber).intValue,
                       ContactCard.maxFileBytes)
        XCTAssertNotNil(ContactCard.read(atPath: exact.path), "exactly the limit reads")
        let over = directory.appendingPathComponent("Over.vcf")
        try (data + Data([0x0A])).write(to: over)
        XCTAssertNil(ContactCard.read(atPath: over.path), "one byte over is refused")
    }

    // MARK: - What the draft says it shares

    func testTheShareLineSaysWhatTheFileHolds() throws {
        let photo = TestImages.jpeg(width: 8, height: 8).base64EncodedString()
        let full = """
            BEGIN:VCARD
            VERSION:3.0
            FN:Ana Example
            TEL:+15550100101
            TEL:+15550100102
            EMAIL:ana@example.com
            ADR:;;1 Main St;Town;;12345;USA
            BDAY:1990-04-05
            PHOTO;ENCODING=b;TYPE=JPEG:\(photo)
            END:VCARD
            """
        let card = try XCTUnwrap(ContactCard.parse(Data(full.utf8)))
        XCTAssertEqual(card.shareLine, "Shares Ana Example: 2 phone numbers, 1 email, 1 address, birthday, photo")

        let some = try XCTUnwrap(ContactCard.parse(Data(vcf.utf8)))
        XCTAssertEqual(some.shareLine, "Shares Ana Example: 2 phone numbers, 1 email", "no photo is not claimed")

        let bare = try XCTUnwrap(ContactCard.parse(Data("BEGIN:VCARD\nVERSION:3.0\nFN:Bo\nEND:VCARD".utf8)))
        XCTAssertEqual(bare.shareLine, "Shares Bo: name only")
    }
}
