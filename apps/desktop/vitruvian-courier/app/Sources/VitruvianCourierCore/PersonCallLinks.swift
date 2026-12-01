// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// How to ring a person from their card: the addresses that open the phone (`tel://`) and FaceTime
/// (`facetime://`, `facetime-audio://`), from what the chat knows of them. A phone number is needed for a phone call;
/// FaceTime takes a phone number or an email. With neither there is nothing to offer and the Call button is left out.
public struct PersonCallLinks: Equatable, Sendable {
    /// Who is being called, for the menu's "Call Ana".
    public let name: String
    /// Their phone number in international form (`+15550100101`), when one is known.
    public let phone: String?
    /// Their email address, when one is known and no phone number is.
    public let email: String?

    /// - Parameter identifiers: the person's identifiers as the engine gives them (`Member.identifiers`: `tel:+1…`,
    ///   `mailto:…`, handles). Only a phone number (with its country code) and an email address count here.
    public init(name: String, identifiers: [String]) {
        self.name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        phone = identifiers.lazy.compactMap { ContactsBridge.normalizePhone($0) }.first
        email = identifiers.lazy.compactMap { ContactsBridge.normalizeEmail($0) }.first
    }

    /// FaceTime's handle: the phone number when there is one (FaceTime tries the number first), else the email.
    private var faceTimeHandle: String? { phone ?? email }

    /// Whether there is anything to call: the Call button is shown only then.
    public var canCall: Bool { phone != nil || faceTimeHandle != nil }

    /// A phone call (`tel://`), which the Mac makes through a nearby iPhone or FaceTime. Needs a phone number.
    public var callURL: URL? { phone.flatMap { URL(string: "tel://\($0)") } }

    /// A FaceTime video call. Takes a phone number or an email.
    public var faceTimeURL: URL? { faceTimeHandle.flatMap { URL(string: "facetime://\($0)") } }

    /// A FaceTime audio call. Takes a phone number or an email.
    public var faceTimeAudioURL: URL? { faceTimeHandle.flatMap { URL(string: "facetime-audio://\($0)") } }

    /// The menu's first item: "Call Ana", or "Call" when there is no name.
    public var callTitle: String {
        name.isEmpty ? String(localized: "Call") : String(localized: "Call \(name)")
    }
}
