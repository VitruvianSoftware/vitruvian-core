// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore
import SwiftUI

/// Above the composer while several messages are selected (Shift+↑ / Shift+↓, or a Shift-click): how many, and Copy,
/// Forward and Delete for all of them. Esc, or Cancel, ends the selection. Copy, Forward and Delete are off for
/// what none of the selected messages offers (a deleted message, say).
struct MessageSelectionBar: View {
    @ObservedObject var conversation: ConversationModel
    let actions: MessageActionsModel

    static func countTitle(_ count: Int) -> String {
        String(localized: "\(count) messages selected")
    }

    var body: some View {
        let ids = conversation.selectedMessageIDs
        HStack(spacing: 10) {
            Text(Self.countTitle(ids.count))
                .font(.headline)
                .accessibilityIdentifier("messageSelection.count")
            Spacer(minLength: 8)
            Button(String(localized: "Copy")) { actions.copySelectedMessages() }
                .help(String(localized: "Copy the selected messages (⌘C)"))
                .disabled(actions.selectedMessageIDs(offering: .copy).isEmpty)
                .accessibilityIdentifier("messageSelection.copy")
            Button(String(localized: "Forward")) { actions.forwardSelectedMessages() }
                .help(String(localized: "Forward the selected messages"))
                .disabled(actions.selectedMessageIDs(offering: .forward).isEmpty)
                .accessibilityIdentifier("messageSelection.forward")
            Button(String(localized: "Delete"), role: .destructive) { actions.requestDeleteSelectedMessages() }
                .help(String(localized: "Delete the selected messages from this Mac"))
                .disabled(actions.selectedMessageIDs(offering: .deleteForMe).isEmpty)
                .accessibilityIdentifier("messageSelection.delete")
            Button(String(localized: "Cancel")) { _ = conversation.deselectMessage() }
                .buttonStyle(.borderless)
                .help(String(localized: "Stop selecting (Esc)"))
                .accessibilityIdentifier("messageSelection.cancel")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
        .accessibilityElement(children: .contain)
    }
}
