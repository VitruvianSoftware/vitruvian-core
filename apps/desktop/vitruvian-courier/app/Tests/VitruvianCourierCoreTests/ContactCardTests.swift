// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Contacts
import XCTest

@testable import VitruvianCourierCore

/// Sending a contact (a .vcf file) and drawing one that arrives: what is a vCard, what it says, and the file a contact
/// becomes. Reading and writing a vCard needs no Contacts permission, so none of this touches the person's address book.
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

    func testTheCacheKeepsACardAndOnlyReadsVCards() throws {
        let directory = try temporaryDirectory()
        let file = directory.appendingPathComponent("Ana.vcf")
        try Data(vcf.utf8).write(to: file)
        let cache = ContactCardCache()
        XCTAssertEqual(cache.card(fileName: "Ana.vcf", mimeType: "text/vcard", path: file.path)?.name, "Ana Example")
        try FileManager.default.removeItem(at: file)
        XCTAssertEqual(cache.card(fileName: "Ana.vcf", mimeType: "text/vcard", path: file.path)?.name, "Ana Example",
                       "read once, then remembered")
        XCTAssertNil(cache.card(fileName: "Ana.png", mimeType: "image/png", path: file.path), "not a vCard by name or type")
        XCTAssertNil(cache.card(fileName: "Ana.vcf", mimeType: "text/vcard", path: ""), "a file that hasn't arrived")
        XCTAssertNil(cache.card(fileName: "Bo.vcf", mimeType: "text/vcard", path: directory.appendingPathComponent("Bo.vcf").path))
    }

    func testAContactWithAllItsKeysIsUsedAsIs() async {
        let contact = CNMutableContact()
        contact.givenName = "Ana"
        let completed = await ContactCard.complete(contact)
        XCTAssertEqual(completed?.givenName, "Ana")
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
}
