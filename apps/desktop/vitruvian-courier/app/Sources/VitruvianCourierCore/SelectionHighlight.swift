// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// How a selected message shows in the timeline (keyboard-selected, or one of several selected together): the row
/// gets an accent-tinted rounded background and a thin accent bar on its leading edge. The tint alone is easy to
/// miss over a wallpaper; the bar is what tells at a glance.
public enum SelectionHighlight {
    /// The tint's strength over the chat background in light and in dark appearance. Dark needs more: the same
    /// accent over near-black reads weaker.
    public static let lightFillOpacity = 0.14
    public static let darkFillOpacity = 0.22

    /// The accent bar on the row's leading edge, in points.
    public static let barWidth: Double = 2

    /// The corner radius of the tinted background, in points.
    public static let cornerRadius: Double = 8

    public static func fillOpacity(isDark: Bool) -> Double {
        isDark ? darkFillOpacity : lightFillOpacity
    }

    /// The chat's plain background in each appearance, which the bar's contrast is judged against.
    public static func referenceBackground(isDark: Bool) -> String { isDark ? "#1C1C1E" : "#FFFFFF" }

    /// The least contrast the bar keeps against the tinted row: the 3:1 WCAG asks of a part of a control that has to
    /// be seen.
    public static let minimumBarContrast = 3.0

    /// The accent for the bar: `accent` itself unless it would be hard to see against the tinted row (a dark slate
    /// accent in dark appearance, a pale one in light), in which case it is moved toward white (dark) or black
    /// (light) until it is clear.
    public static func barHex(accent: String, isDark: Bool) -> String {
        let background = referenceBackground(isDark: isDark)
        guard let tint = tinted(accent: accent, over: background, isDark: isDark),
              var colour = HexColorMetrics.rgb(accent) else { return accent }
        let target = isDark ? 1.0 : 0.0
        var hex = accent
        for _ in 0 ..< 20 where HexColorMetrics.contrast(hex, tint) < minimumBarContrast {
            colour = (colour.r + (target - colour.r) * 0.1, colour.g + (target - colour.g) * 0.1,
                      colour.b + (target - colour.b) * 0.1)
            hex = String(format: "#%02X%02X%02X", Int((colour.r * 255).rounded()), Int((colour.g * 255).rounded()),
                         Int((colour.b * 255).rounded()))
        }
        return hex
    }

    /// The colour (`#RRGGBB`) the tint comes out as over `background`: what a reader sees under the text.
    public static func tinted(accent: String, over background: String, isDark: Bool) -> String? {
        guard let top = HexColorMetrics.rgb(accent), let bottom = HexColorMetrics.rgb(background) else { return nil }
        let alpha = fillOpacity(isDark: isDark)
        func channel(_ over: Double, _ under: Double) -> Int {
            Int(((over * alpha + under * (1 - alpha)) * 255).rounded())
        }
        return String(format: "#%02X%02X%02X", channel(top.r, bottom.r), channel(top.g, bottom.g), channel(top.b, bottom.b))
    }
}
