// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Contacts
import Foundation

/// A contact sent or received as a vCard (`.vcf`) file: what the contact card in the chat shows, and how a contact
/// picked in the Contacts picker becomes the file that is sent. Reading a vCard needs no Contacts permission.
public struct ContactCard: Equatable, Sendable {
    public var name: String
    public var organization: String
    public var phones: [String]
    public var emails: [String]

    public init(name: String, organization: String = "", phones: [String] = [], emails: [String] = []) {
        self.name = name
        self.organization = organization
        self.phones = phones
        self.emails = emails
    }

    /// Whether a file is a vCard: by its type, or its extension when the network gave no useful type.
    public static func isVCard(fileName: String, mimeType: String) -> Bool {
        let mime = mimeType.split(separator: ";").first.map { $0.trimmingCharacters(in: .whitespaces).lowercased() } ?? ""
        if ["text/vcard", "text/x-vcard", "text/directory", "text/x-vcalendar-vcard"].contains(mime) { return true }
        let ext = (fileName as NSString).pathExtension.lowercased()
        return ext == "vcf" || ext == "vcard"
    }

    /// The first contact of a vCard's data. Nil for data that isn't a vCard or holds no contact.
    public static func parse(_ data: Data) -> ContactCard? {
        guard let contact = (try? CNContactVCardSerialization.contacts(with: data))?.first else { return nil }
        let name = CNContactFormatter.string(from: contact, style: .fullName)?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let org = contact.organizationName.trimmingCharacters(in: .whitespacesAndNewlines)
        let card = ContactCard(
            name: name.isEmpty ? org : name,
            organization: name.isEmpty ? "" : org,
            phones: contact.phoneNumbers.map { $0.value.stringValue },
            emails: contact.emailAddresses.map { $0.value as String })
        return card.name.isEmpty && card.phones.isEmpty && card.emails.isEmpty ? nil : card
    }

    /// The vCard at `path`, when it is a small file that reads as one (a contact card is a few kilobytes: anything
    /// big is not read).
    public static func read(atPath path: String) -> ContactCard? {
        guard !path.isEmpty,
              let size = (try? FileManager.default.attributesOfItem(atPath: path)[.size] as? NSNumber)?.intValue,
              size > 0, size <= maxFileBytes,
              let data = FileManager.default.contents(atPath: path) else { return nil }
        return parse(data)
    }

    /// The most a contact card file is read from, in bytes. A photo inside a vCard can be big; this is generous.
    public static let maxFileBytes = 5_000_000

    // MARK: - Sending a contact

    /// The keys a contact must have fetched for it to be written as a vCard.
    public static var requiredKeys: [CNKeyDescriptor] { [CNContactVCardSerialization.descriptorForRequiredKeys()] }

    /// The vCard of a contact, as the file's bytes. Throws when the contact lacks a key the vCard needs.
    public static func vCardData(for contact: CNContact) throws -> Data {
        try CNContactVCardSerialization.data(with: [contact])
    }

    /// The contact with every key a vCard needs. The picker hands back what the person chose, which usually has them; when
    /// it doesn't, the contact is read again from Contacts, which asks for permission then (and only then: choosing a
    /// contact in the picker needs none). Nil when it can't be had (the person said no, or it is gone).
    public static func complete(_ contact: CNContact, store: CNContactStore = CNContactStore()) async -> CNContact? {
        if contact.areKeysAvailable(requiredKeys) { return contact }
        guard (try? await store.requestAccess(for: .contacts)) == true else { return nil }
        return try? store.unifiedContact(withIdentifier: contact.identifier, keysToFetch: requiredKeys)
    }

    /// The file's name for a contact: "Ana Example.vcf", with nothing in it a file name can't hold.
    public static func fileName(for contact: CNContact) -> String {
        let shown = CNContactFormatter.string(from: contact, style: .fullName) ?? contact.organizationName
        return fileName(forName: shown)
    }

    static func fileName(forName name: String) -> String {
        let blocked = CharacterSet(charactersIn: "/\\:\0").union(.controlCharacters)
        let cleaned = name.components(separatedBy: blocked).joined(separator: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let base = cleaned.isEmpty ? String(localized: "Contact") : String(cleaned.prefix(80))
        return base + ".vcf"
    }

    /// Writes the contact as a .vcf file in a folder of its own under `directory` (so two contacts of one name don't
    /// clash) and returns it: the file the composer attaches and sends as any other.
    public static func writeVCard(for contact: CNContact, under directory: URL = FileManager.default.temporaryDirectory) throws -> URL {
        let data = try vCardData(for: contact)
        let folder = directory.appendingPathComponent("courier-contact-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appendingPathComponent(fileName(for: contact))
        try data.write(to: url, options: .atomic)
        return url
    }
}

/// What `ContactCard.read` found at a path, kept so a row that draws again doesn't read the file again.
public final class ContactCardCache: @unchecked Sendable {
    public static let shared = ContactCardCache()

    private final class Box {
        let card: ContactCard
        init(_ card: ContactCard) { self.card = card }
    }

    private let cache = NSCache<NSString, Box>()

    public init(limit: Int = 200) {
        cache.countLimit = limit
    }

    /// The card of a vCard message: nil unless the file is a vCard by its name or type, is on disk, and reads as one.
    public func card(fileName: String, mimeType: String, path: String) -> ContactCard? {
        guard ContactCard.isVCard(fileName: fileName, mimeType: mimeType), !path.isEmpty else { return nil }
        if let hit = cache.object(forKey: path as NSString) { return hit.card }
        // Only a card is kept: a file that isn't one yet (still arriving) is looked at again.
        guard let card = ContactCard.read(atPath: path) else { return nil }
        cache.setObject(Box(card), forKey: path as NSString)
        return card
    }
}
