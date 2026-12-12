// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import MacPermissions

/// The macOS permissions Courier uses, with the reason shown for each in the first-run step and in
/// Settings ▸ Permissions. Only Notifications is required; every other row is something a feature asks for later
/// when it is first used, listed here so a person can switch it on ahead of time. The iMessage rows (Automation for
/// Messages, Full Disk Access) are for the iMessage network only.
public enum CourierPermissions {
    /// Whether the first-run step may open now: the engine has answered, at least one network is
    /// linked (the engine lists every network it offers, linked or not, so a bare count would be true on a fresh
    /// install), no sign-in sheet is open
    /// (it must never cover a sheet that needs an answer), and the app is not locked.
    public static func shouldOfferStep(accountsLoaded: Bool, hasLinkedAccount: Bool, loginIsClosed: Bool, isLocked: Bool) -> Bool {
        accountsLoaded && hasLinkedAccount && loginIsClosed && !isLocked
    }

    /// Whether any of the engine's networks is linked, by the same rule as the Add a Network picker.
    public static func hasLinkedAccount(in accounts: [Account]) -> Bool {
        accounts.contains(where: LoginFlowModel.isLinked)
    }

    /// Where Courier's status reads happen: in a short-lived child, so a permission switched on in System Settings
    /// shows without a relaunch.
    @MainActor
    public static func makeLocalSource() -> LocalStatusSource {
        LocalStatusSource(freshReads: .thisApp)
    }

    /// The permissions center for Courier's windows: `requirements()`, with plain statuses read in a short-lived child
    /// so a permission switched on in System Settings shows without a relaunch. Needs `PermissionProbe.runIfRequested()`
    /// first in `main` (see `CourierLauncher`).
    @MainActor
    public static func makeCenter() -> PermissionCenter {
        PermissionCenter(requirements: requirements(), local: makeLocalSource())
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
            PermissionRequirement(
                .automation,
                reason: String(localized: "Sends your iMessages through the Messages app. Only needed if you link iMessage."),
                isOptional: true,
                automationTargets: [AutomationTarget(bundleID: "com.apple.MobileSMS", name: "Messages")]),
            PermissionRequirement(
                .fullDiskAccess,
                reason: String(localized: "Lets Courier read your iMessage history on this Mac. Only needed if you link iMessage."),
                isOptional: true),
        ]
    }
}
