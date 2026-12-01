// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import VitruvianCourierCore
import SwiftUI

/// The field for a time typed in words, in Remind Me, Send Later and Snooze: "tomorrow at 9", "monday morning", "in 2
/// hours". The line under it says what was understood ("Mon, Dec 1 at 9:00 AM"), or "Couldn’t understand that". Return
/// with a time that was understood confirms it (`onSubmit`); the sheet's own button does the same.
struct TimePhraseField: View {
    @Binding var text: String
    /// The time now, which the preview is read against.
    var now: () -> Date = { Date() }
    var onSubmit: (Date) -> Void = { _ in }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            TextField(TimePhrase.placeholder, text: $text)
                .textFieldStyle(.roundedBorder)
                .onSubmit {
                    if case let .typed(date) = TimePhrase.choice(of: text, now: now()) { onSubmit(date) }
                }
                .accessibilityIdentifier("timePhrase.field")
            TimePhrasePreview(status: TimePhrase.status(of: text, now: now()))
        }
    }
}

/// The line under the field: the time it means, or why there is none.
struct TimePhrasePreview: View {
    let status: TimePhrase.Status

    var body: some View {
        switch status {
        case .empty:
            EmptyView()
        case let .ready(_, text):
            Label(text, systemImage: "clock")
                .font(.callout)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("timePhrase.preview")
        case let .invalid(message):
            Text(message)
                .font(.callout)
                .foregroundStyle(.red)
                .accessibilityIdentifier("timePhrase.problem")
        }
    }
}
