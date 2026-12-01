// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import Contacts
import ContactsUI
import VitruvianCourierCore

/// Send Contact…: the system's Contacts picker, which runs in its own process (so choosing needs no permission), and
/// the vCard (.vcf) of the contact chosen, attached to the message as any file is. The person reads it and sends it.
/// The picked contact is checked for the keys a vCard needs (`ContactCard.hasRequiredKeys`); Contacts permission is asked
/// for only if it lacks them and has to be read again (`ContactCard.complete`).
@MainActor
final class ContactCardPicker: NSObject, CNContactPickerDelegate {
    private static var current: ContactCardPicker?

    private let composer: ComposerModel
    private let picker = CNContactPicker()

    private init(composer: ComposerModel) {
        self.composer = composer
        super.init()
        picker.delegate = self
    }

    /// Opens the picker over the window's composer. Does nothing while Vitruvian Courier is locked or no chat is open.
    static func run(into composer: ComposerModel) {
        guard composer.canSendContact, AppLockGate.shared.canPerform(.send, lifecycle: composer.lifecycle),
              let window = NSApp.keyWindow ?? NSApp.mainWindow, let view = window.contentView else { return }
        let owner = ContactCardPicker(composer: composer)
        current = owner
        // Just above the message box, in the middle of the window.
        let anchor = NSRect(x: view.bounds.midX, y: view.bounds.minY + 72, width: 1, height: 1)
        owner.picker.showRelative(to: anchor, of: view, preferredEdge: .maxY)
    }

    nonisolated func contactPicker(_ picker: CNContactPicker, didSelect contact: CNContact) {
        Task { @MainActor in
            await self.attach(contact)
            Self.current = nil
        }
    }

    nonisolated func contactPickerDidClose(_ picker: CNContactPicker) {
        Task { @MainActor in
            // The selection callback may still be on its way: let it finish before this owner is let go.
            try? await Task.sleep(for: .seconds(1))
            if Self.current === self { Self.current = nil }
        }
    }

    private func attach(_ chosen: CNContact) async {
        guard let contact = await ContactCard.complete(chosen),
              let url = try? ContactCard.writeVCard(for: contact) else { return }
        composer.attach([url])
    }
}
