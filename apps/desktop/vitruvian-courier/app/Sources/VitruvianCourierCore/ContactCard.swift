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
    /// How many postal addresses the card holds.
    public var addressCount: Int
    /// The card has a birthday.
    public var hasBirthday: Bool
    /// The card has a picture.
    public var hasPhoto: Bool

    public init(name: String, organization: String = "", phones: [String] = [], emails: [String] = [],
                addressCount: Int = 0, hasBirthday: Bool = false, hasPhoto: Bool = false) {
        self.name = name
        self.organization = organization
        self.phones = phones
        self.emails = emails
        self.addressCount = addressCount
        self.hasBirthday = hasBirthday
        self.hasPhoto = hasPhoto
    }

    /// What sending this card shares, for the draft's chip: the name, then each kind of detail it holds ("2 phone
    /// numbers", "1 email", "photo"...). Only what the file really holds is listed, so the person sees what goes out.
    public var shareLine: String {
        var parts: [String] = []
        if !phones.isEmpty {
            parts.append(phones.count == 1 ? String(localized: "1 phone number")
                : String(localized: "\(phones.count) phone numbers"))
        }
        if !emails.isEmpty {
            parts.append(emails.count == 1 ? String(localized: "1 email") : String(localized: "\(emails.count) emails"))
        }
        if addressCount > 0 {
            parts.append(addressCount == 1 ? String(localized: "1 address") : String(localized: "\(addressCount) addresses"))
        }
        if hasBirthday { parts.append(String(localized: "birthday")) }
        if hasPhoto { parts.append(String(localized: "photo")) }
        let who = name.isEmpty ? String(localized: "Contact") : name
        if parts.isEmpty { return String(localized: "Shares \(who): name only") }
        return String(localized: "Shares \(who): \(parts.joined(separator: ", "))")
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
            emails: contact.emailAddresses.map { $0.value as String },
            addressCount: contact.postalAddresses.count,
            hasBirthday: contact.birthday != nil,
            hasPhoto: contact.imageData != nil)
        return card.name.isEmpty && card.phones.isEmpty && card.emails.isEmpty ? nil : card
    }

    /// The vCard at `path`, when it is a small regular file that reads as one (a contact card is a few kilobytes:
    /// anything big is not read). The file is opened once and everything is judged on that open file: a symlink is
    /// refused (`O_NOFOLLOW`), so is anything that isn't a regular file (a pipe or a device, which `O_NONBLOCK` keeps
    /// from holding the open), and the size limit is enforced on the handle and on what is read from it, so a file that
    /// is swapped or grows between a check and the read can't get past it.
    public static func read(atPath path: String) -> ContactCard? {
        guard !path.isEmpty else { return nil }
        let descriptor = open(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
        guard descriptor >= 0 else { return nil }
        let handle = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
        var info = stat()
        guard fstat(descriptor, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG,
              info.st_size > 0, info.st_size <= off_t(maxFileBytes) else { return nil }
        guard let data = try? handle.read(upToCount: maxFileBytes + 1), !data.isEmpty, data.count <= maxFileBytes
        else { return nil }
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

    /// Whether the contact has every key a vCard needs, as the picker usually hands it back. Reading a key that wasn't
    /// fetched raises, so this is asked before anything else is done with the contact.
    public static func hasRequiredKeys(_ contact: CNContact) -> Bool {
        contact.areKeysAvailable(requiredKeys)
    }

    /// Reads a contact again from Contacts with the keys a vCard needs. This is where Contacts permission is asked for,
    /// which is why it is only done when a picked contact lacks them. Nil when the person says no, or it is gone.
    public static func refetch(_ contact: CNContact, store: CNContactStore = CNContactStore()) async -> CNContact? {
        guard (try? await store.requestAccess(for: .contacts)) == true else { return nil }
        return try? store.unifiedContact(withIdentifier: contact.identifier, keysToFetch: requiredKeys)
    }

    /// The contact with every key a vCard needs: as it is when it has them (the picker's usual answer, and no permission
    /// is asked), else read again (`refetch`). Nil when it can't be had.
    public static func complete(
        _ contact: CNContact,
        hasKeys: (CNContact) -> Bool = ContactCard.hasRequiredKeys,
        fetch: (CNContact) async -> CNContact? = { await ContactCard.refetch($0) }
    ) async -> CNContact? {
        if hasKeys(contact) { return contact }
        return await fetch(contact)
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
    /// clash) and returns it: the file the composer attaches and sends as any other. The default folder is the one
    /// "Edit with AI…" keeps its photos in: the composer deletes a file there once it is sent or taken out of the draft,
    /// and the launch sweep removes what is left from a session that ended first.
    public static func writeVCard(for contact: CNContact, under directory: URL = PhotoEditScratch.defaultDirectory) throws -> URL {
        let data = try vCardData(for: contact)
        let fileManager = FileManager.default
        // A card holds a person's numbers and addresses: only this user may open the folders and the file. The
        // creation modes are set at creation, not changed after, so the file is never readable by others, even briefly.
        if !fileManager.fileExists(atPath: directory.path) {
            try fileManager.createDirectory(at: directory, withIntermediateDirectories: true,
                                            attributes: [.posixPermissions: 0o700])
        }
        let folder = directory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fileManager.createDirectory(at: folder, withIntermediateDirectories: false,
                                        attributes: [.posixPermissions: 0o700])
        let url = folder.appendingPathComponent(fileName(for: contact))
        guard fileManager.createFile(atPath: url.path, contents: data, attributes: [.posixPermissions: 0o600]) else {
            try? fileManager.removeItem(at: folder)
            throw CocoaError(.fileWriteUnknown)
        }
        return url
    }
}

/// What `ContactCard.read` found at a path, kept so a row that draws again doesn't read the file again. A card is read
/// off the main thread (`load`): the view asks `cached`, which never touches the disk, and is told by
/// `ImagePixelSizeReader.didLearnSizeNotification` (with the path, as for any file fact) when the card is ready, so the
/// row draws again and the timeline measures it.
public final class ContactCardCache: @unchecked Sendable {
    public static let shared = ContactCardCache()

    private final class Box {
        let card: ContactCard
        init(_ card: ContactCard) { self.card = card }
    }

    private let cache = NSCache<NSString, Box>()
    private let lock = NSLock()
    private var loading: Set<String> = []

    private let read: @Sendable (String) -> ContactCard?

    /// - Parameter read: reads the card at a path; it is always called off the main thread. Tests give one that notes it.
    public init(limit: Int = 200, read: @escaping @Sendable (String) -> ContactCard? = { ContactCard.read(atPath: $0) }) {
        cache.countLimit = limit
        self.read = read
    }

    /// Forgets every card (tests).
    public func removeAllForTesting() { cache.removeAllObjects() }

    /// The card already read for `path`; nil if none has been (nothing is read here).
    public func cached(path: String) -> ContactCard? {
        guard !path.isEmpty else { return nil }
        return cache.object(forKey: path as NSString)?.card
    }

    /// Reads the card of a vCard message in the background and keeps it: nil unless the file is a vCard by its name or
    /// type, is on disk, and reads as one. Posts `ImagePixelSizeReader.didLearnSizeNotification` for `path` when it
    /// found one that was not known. Only a card is kept: a file that isn't one yet (still arriving) is looked at again.
    @discardableResult
    public func load(fileName: String, mimeType: String, path: String) async -> ContactCard? {
        guard ContactCard.isVCard(fileName: fileName, mimeType: mimeType), !path.isEmpty else { return nil }
        if let hit = cached(path: path) { return hit }
        guard lock.withLock({ loading.insert(path).inserted }) else { return nil } // another view is reading it
        defer { lock.withLock { _ = loading.remove(path) } }
        let read = self.read
        let card = await Task.detached(priority: .utility) { read(path) }.value
        guard let card else { return nil }
        cache.setObject(Box(card), forKey: path as NSString)
        await MainActor.run {
            NotificationCenter.default.post(
                name: ImagePixelSizeReader.didLearnSizeNotification, object: nil,
                userInfo: [ImagePixelSizeReader.pathUserInfoKey: path])
        }
        return card
    }
}
