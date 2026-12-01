// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import SwiftUI
import VitruvianCourierCore

/// The banner at the top of the window for a call that is ringing: who is calling and on which network, a button that
/// opens the network's own app where the call can be answered (or the chat, when the network has no app to open), and
/// Dismiss. The model takes it down by itself after 30 seconds or when the call is over.
struct IncomingCallBanner: View {
    @ObservedObject var calls: IncomingCallModel
    /// Shows the chat, for a network with no app to send the person to.
    var openChat: (String) -> Void
    /// Opens the network's own app. Returns whether it opened (it may not be installed).
    var openApp: (URL) -> Bool = { url in
        guard NSWorkspace.shared.urlForApplication(toOpen: url) != nil else { return false }
        return NSWorkspace.shared.open(url)
    }
    /// Opens the network's website, where the call can be answered when the app isn't there.
    var openWeb: (URL) -> Bool = { NSWorkspace.shared.open($0) }

    var body: some View {
        ZStack {
            if let call = calls.current {
                card(call)
                    .id(call.id)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .animation(.easeOut(duration: 0.2), value: calls.current)
    }

    private func card(_ call: IncomingCall) -> some View {
        HStack(spacing: 12) {
            AvatarView(path: call.avatarPath, initials: call.initials, identity: call.identity, size: 36)
            VStack(alignment: .leading, spacing: 2) {
                Text(call.title)
                    .font(.callout.weight(.semibold))
                    .lineLimit(1)
                    .truncationMode(.tail)
                Text(call.media == .video ? String(localized: "Video call") : String(localized: "Ringing…"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            Button(call.answerTitle) { answer(call) }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
            Button(String(localized: "Dismiss")) { calls.dismiss() }
                .buttonStyle(.bordered)
                .controlSize(.small)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(maxWidth: 520)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(.quaternary))
        .shadow(color: .black.opacity(0.15), radius: 8, y: 3)
        .padding(.top, 10)
        .padding(.horizontal, 12)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(call.title)
    }

    private func answer(_ call: IncomingCall) {
        calls.dismiss()
        if let app = call.answerApp {
            if openApp(app.url) { return }
            if let web = app.webURL, openWeb(web) { return }
        }
        openChat(call.roomID)
    }
}

/// The banner as a window shows it: in the key window only. There is one banner state for a call (the model's), so a
/// second window never has a banner of its own to dismiss, and Dismiss anywhere ends it everywhere.
struct IncomingCallOverlay: View {
    @ObservedObject var calls: IncomingCallModel
    /// This window is the key window.
    let isKeyWindow: Bool
    var openChat: (String) -> Void

    var body: some View {
        if isKeyWindow {
            IncomingCallBanner(calls: calls, openChat: openChat)
        }
    }
}
