// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import SwiftUI
import VitruvianCourierCore

/// The Call button of a person's card (the hover card, and Contact in a one-to-one chat's info): a menu with "Call
/// <name>" (the phone, through a nearby iPhone or FaceTime), "FaceTime" and "FaceTime Audio". Shown only when a phone
/// number or an email is known for them (`PersonCallLinks.canCall`); "Call" needs a phone number, FaceTime takes either.
struct PersonCallMenu: View {
    let links: PersonCallLinks
    /// Drawn as a bordered button that fills its row (the hover card's), or as a plain menu (a line in Chat Info).
    var bordered = false
    var open: (URL) -> Void = { _ = NSWorkspace.shared.open($0) }

    var body: some View {
        if links.canCall {
            if bordered {
                menu
                    .menuStyle(.button)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .frame(maxWidth: .infinity)
            } else {
                menu
                    .menuStyle(.borderlessButton)
                    .fixedSize()
            }
        }
    }

    private var menu: some View {
        Menu {
            if let url = links.callURL {
                Button { open(url) } label: { Label(links.callTitle, systemImage: "phone") }
            }
            if let url = links.faceTimeURL {
                Button { open(url) } label: { Label(String(localized: "FaceTime"), systemImage: "video") }
            }
            if let url = links.faceTimeAudioURL {
                Button { open(url) } label: { Label(String(localized: "FaceTime Audio"), systemImage: "phone.bubble") }
            }
        } label: {
            Label(String(localized: "Call"), systemImage: "phone")
        }
        .accessibilityIdentifier("person.callMenu")
        .help(String(localized: "Call or FaceTime this person"))
    }
}
