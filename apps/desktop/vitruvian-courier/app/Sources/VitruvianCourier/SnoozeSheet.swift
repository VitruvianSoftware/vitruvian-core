// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import VitruvianCourierCore
import SwiftUI

/// Snooze…: take the chats out of the inbox, quietly, until a time: a preset (an hour, this evening, tomorrow morning,
/// next week) or a time typed in words. They come back at the top, unread, with a notification.
struct SnoozeSheet: View {
    let request: ReminderRequest
    let inbox: InboxModel
    /// The moment the sheet opened, for its suggestions; tests and snapshots give their own.
    var now = Date()
    /// The time when something is confirmed: "in 2 hours" is two hours from then, not from when the sheet opened.
    var clock: () -> Date = { Date() }
    /// What a chosen time does; by default snoozes the chats. Tests give their own.
    var onSnooze: ((Date) -> Void)?
    /// Words in the field to begin with (tests).
    var initialTyped = ""
    @Environment(\.dismiss) private var dismiss
    @State private var typed = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(String(localized: "Snooze"))
                .font(.headline)
            Text(String(localized: "The chat leaves your inbox and stays quiet until then."))
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(presets.enumerated()), id: \.offset) { _, preset in
                    Button { snooze(until: preset.date) } label: {
                        HStack {
                            Text(preset.title)
                            Spacer(minLength: 12)
                            Text(preset.date.formatted(.dateTime.weekday(.abbreviated).hour().minute()))
                                .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, 8)
                        .padding(.vertical, 5)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .background(RoundedRectangle(cornerRadius: 8).fill(Color.primary.opacity(0.04)))
            TimePhraseField(text: $typed, now: clock, onSubmit: { snooze(until: $0) })
            HStack {
                Spacer()
                Button(String(localized: "Cancel"), role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(String(localized: "Snooze")) {
                    if let due = Self.typedTime(typed, at: clock()) { snooze(until: due) }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(!canSnooze)
            }
        }
        .padding(20)
        .frame(width: 340)
        .onAppear { if typed.isEmpty { typed = initialTyped } }
    }

    private var presets: [(title: String, date: Date)] {
        SnoozePresets.presets(now: now, calendar: .current)
    }

    /// Only a time that was understood: the presets are buttons of their own.
    private var canSnooze: Bool {
        Self.typedTime(typed, at: clock()) != nil
    }

    /// The time the words mean at the moment of asking (so "in 2 hours" is two hours from the press of the button), or
    /// nil when there are none or they aren't a time to snooze to.
    static func typedTime(_ words: String, at now: Date) -> Date? {
        if case let .typed(due) = TimePhrase.choice(of: words, now: now) { return due }
        return nil
    }

    private func snooze(until due: Date) {
        if let onSnooze {
            onSnooze(due)
        } else {
            Task { await inbox.snooze(until: due, ids: request.ids) }
        }
        dismiss()
    }
}
