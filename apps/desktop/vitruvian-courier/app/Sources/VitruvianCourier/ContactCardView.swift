// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import SwiftUI
import VitruvianCourierCore

/// A contact that was sent as a vCard (.vcf), drawn as a card in the chat: its name, its phone numbers and email
/// addresses, and "Add to Contacts", which hands the file to the Contacts app (it asks before it adds anything).
struct ContactCardView: View {
    let card: ContactCard
    /// The vCard on disk, which Add to Contacts opens.
    let fileURL: URL
    var onBubble = false
    var open: (URL) -> Void = ContactCardView.openInContacts

    /// The most lines of phone numbers and emails the card lists; the rest are in the file.
    static let maxListed = 3

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: "person.crop.circle.fill")
                    .font(.system(size: 34))
                    .foregroundStyle(onBubble ? Color.white.opacity(0.85) : Color.secondary)
                VStack(alignment: .leading, spacing: 2) {
                    Text(card.name.isEmpty ? String(localized: "Contact") : card.name)
                        .font(.callout.weight(.semibold))
                        .foregroundStyle(onBubble ? Color.white : Color.primary)
                        .lineLimit(2)
                    if !card.organization.isEmpty {
                        line(card.organization)
                    }
                    ForEach(Array(card.phones.prefix(Self.maxListed).enumerated()), id: \.offset) { _, phone in
                        line(phone)
                    }
                    ForEach(Array(card.emails.prefix(Self.maxListed).enumerated()), id: \.offset) { _, email in
                        line(email)
                    }
                }
            }
            Button {
                open(fileURL)
            } label: {
                Label(String(localized: "Add to Contacts"), systemImage: "person.crop.circle.badge.plus")
                    .font(.caption.weight(.medium))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityIdentifier("contactCard.add")
        }
        .padding(10)
        .frame(minWidth: 220, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(String(localized: "Contact card: \(card.name)"))
    }

    private func line(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.caption)
            .foregroundStyle(onBubble ? Color.white.opacity(0.85) : Color.secondary)
            .lineLimit(1)
            .truncationMode(.middle)
            .textSelection(.enabled)
    }

    /// Opens the vCard in the Contacts app, which shows it and asks to add it.
    static func openInContacts(_ url: URL) {
        if let contacts = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.AddressBook") {
            NSWorkspace.shared.open([url], withApplicationAt: contacts, configuration: NSWorkspace.OpenConfiguration())
        } else {
            NSWorkspace.shared.open(url)
        }
    }
}
