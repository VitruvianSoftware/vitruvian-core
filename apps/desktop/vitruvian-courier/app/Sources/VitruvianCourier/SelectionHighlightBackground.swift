// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import SwiftUI
import VitruvianCourierCore

/// What sits behind a selected message's row: the accent tint in a rounded rectangle and, on the row's leading edge,
/// a `SelectionHighlight.barWidth` accent bar. The tint is stronger in dark appearance (`SelectionHighlight`). Nothing
/// is drawn while `isOn` is false, so a row that is not selected costs nothing.
struct SelectionHighlightBackground: View {
    let isOn: Bool
    let accent: Color
    @Environment(\.colorScheme) private var colorScheme

    /// The accent, moved toward white or black when it would hardly show against the tint (`SelectionHighlight.barHex`).
    private var barColor: Color {
        guard let rgb = NSColor(accent).usingColorSpace(.sRGB) else { return accent }
        let hex = String(format: "#%02X%02X%02X", Int((rgb.redComponent * 255).rounded()),
                         Int((rgb.greenComponent * 255).rounded()), Int((rgb.blueComponent * 255).rounded()))
        return Color(hex: SelectionHighlight.barHex(accent: hex, isDark: colorScheme == .dark)) ?? accent
    }

    var body: some View {
        if isOn {
            ZStack(alignment: .leading) {
                RoundedRectangle(cornerRadius: SelectionHighlight.cornerRadius, style: .continuous)
                    .fill(accent.opacity(SelectionHighlight.fillOpacity(isDark: colorScheme == .dark)))
                Capsule()
                    .fill(barColor)
                    .frame(width: SelectionHighlight.barWidth)
                    .padding(.vertical, 3)
            }
            .accessibilityHidden(true)
        }
    }
}
