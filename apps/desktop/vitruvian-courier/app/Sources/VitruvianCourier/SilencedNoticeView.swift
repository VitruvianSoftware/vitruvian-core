// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import SwiftUI
import VitruvianCourierCore

/// "<Name> has notifications silenced", above the composer of a one-to-one chat whose other person is in Do Not Disturb
/// (Slack). It goes by itself when their silence ends: it is drawn again each half minute, and the model leaves out a
/// notice whose time has passed.
struct SilencedNoticeView: View {
    @ObservedObject var conversation: ConversationModel

    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { _ in
            if let notice = conversation.silencedNotice {
                HStack(spacing: 6) {
                    Image(systemName: "moon.fill")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text(notice.text)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 6)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("chat.silencedNotice")
            }
        }
    }
}
