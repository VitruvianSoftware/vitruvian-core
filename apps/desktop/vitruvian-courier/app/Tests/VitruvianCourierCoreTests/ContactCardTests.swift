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
}
