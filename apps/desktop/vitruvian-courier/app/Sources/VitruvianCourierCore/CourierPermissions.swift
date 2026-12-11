// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import MacPermissions

/// The macOS permissions Courier uses, with the reason shown for each in the first-run step and in
/// Settings ▸ Permissions. Only Notifications is required; every other row is something a feature asks for later
/// when it is first used, listed here so a person can switch it on ahead of time.
public enum CourierPermissions {
    /// Whether the first-run step may open now: the engine has answered, there is an account, no sign-in sheet is open
    /// (it must never cover a sheet that needs an answer), and the app is not locked.
    public static func shouldOfferStep(accountsLoaded: Bool, accountCount: Int, loginIsClosed: Bool, isLocked: Bool) -> Bool {
        accountsLoaded && accountCount > 0 && loginIsClosed && !isLocked
    }

    /// The permissions center for Courier's windows: `requirements()`, with plain statuses read in a short-lived child
    /// so a permission switched on in System Settings shows without a relaunch. Needs `PermissionProbe.runIfRequested()`
    /// first in `main` (see `CourierLauncher`).
    @MainActor
    public static func makeCenter() -> PermissionCenter {
        PermissionCenter(requirements: requirements(), local: LocalStatusSource(freshReads: .thisApp))
    }

    public static func requirements() -> [PermissionRequirement] {
        [
            PermissionRequirement(
                .notifications,
                reason: String(localized: "Tells you about new messages, even when Vitruvian Courier is in the background.")),
            PermissionRequirement(
                .contacts,
                reason: String(localized: "Shows names and photos from your contacts in chats, and lets you send a contact card."),
                isOptional: true),
            PermissionRequirement(
                .calendars,
                reason: String(localized: "Shows your schedule in the calendar pane and adds events from dates in your messages."),
                isOptional: true),
            PermissionRequirement(
                .microphone,
                reason: String(localized: "Records voice notes and lets you talk to type."),
                isOptional: true),
            PermissionRequirement(
                .speechRecognition,
                reason: String(localized: "Turns your speech into text on this Mac for Talk to Type and voice-note transcripts."),
                isOptional: true),
            PermissionRequirement(
                .downloadsFolder,
                reason: String(localized: "Saves the attachments you download to your Downloads folder."),
                isOptional: true),
        ]
    }
}
