// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore
import SwiftUI

/// Above the composer while several messages are selected (Shift+↑ / Shift+↓, or a Shift-click): how many, and Copy,
/// Forward and Delete for all of them. Esc, or Cancel, ends the selection. Copy, Forward and Delete are off for
/// what none of the selected messages offers (a deleted message, say).
struct MessageSelectionBar: View {
    /// The messages selected, oldest first.
    let ids: [String]
    /// Where they are: the chat, or the thread pane.
    var source: MessageSource = .chat
    let actions: MessageActionsModel
    /// Esc's use: the selection ends.
    let cancel: () -> Void

    static func countTitle(_ count: Int) -> String {
        String(localized: "\(count) messages selected")
    }

    /// What a button's help says when only some of the selected messages can take its action.
    static func partial(_ eligible: Int, of total: Int, _ help: String) -> String {
        eligible < total ? String(localized: "\(help) (\(eligible) of \(total) can)") : help
    }

    var body: some View {
        let copyable = actions.selectedMessageIDs(offering: .copy, from: source).count
        let forwardable = actions.selectedMessageIDs(offering: .forward, from: source).count
        let deletable = actions.selectedMessageIDs(offering: .deleteForMe, from: source).count
        HStack(spacing: 10) {
            Text(Self.countTitle(ids.count))
                .font(.headline)
                .accessibilityIdentifier("messageSelection.count")
            Spacer(minLength: 8)
            Button(String(localized: "Copy")) { actions.copySelectedMessages(from: source) }
                .help(Self.partial(copyable, of: ids.count, String(localized: "Copy the selected messages (⌘C)")))
                .disabled(copyable == 0)
                .accessibilityIdentifier("messageSelection.copy")
            Button(String(localized: "Forward")) { actions.forwardSelectedMessages(from: source) }
                .help(Self.partial(forwardable, of: ids.count, String(localized: "Forward the selected messages")))
                .disabled(forwardable == 0)
                .accessibilityIdentifier("messageSelection.forward")
            Button(String(localized: "Delete"), role: .destructive) { actions.requestDeleteSelectedMessages(from: source) }
                .help(Self.partial(deletable, of: ids.count, String(localized: "Delete the selected messages from this Mac")))
                .disabled(deletable == 0)
                .accessibilityIdentifier("messageSelection.delete")
            Button(String(localized: "Cancel"), action: cancel)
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
