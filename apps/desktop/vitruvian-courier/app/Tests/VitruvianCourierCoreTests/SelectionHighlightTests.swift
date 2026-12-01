// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// A selected message's row: an accent tint (14% light, 22% dark) and a 2-point accent bar, clear in every theme and
/// both appearances.
final class SelectionHighlightTests: XCTestCase {
    func testTheTintAndBarMatchTheDesign() {
        XCTAssertEqual(SelectionHighlight.lightFillOpacity, 0.14)
        XCTAssertEqual(SelectionHighlight.darkFillOpacity, 0.22)
        XCTAssertEqual(SelectionHighlight.fillOpacity(isDark: false), 0.14)
        XCTAssertEqual(SelectionHighlight.fillOpacity(isDark: true), 0.22)
        XCTAssertEqual(SelectionHighlight.barWidth, 2)
    }

    func testTintingBlendsTheAccentOverTheBackground() {
        XCTAssertEqual(SelectionHighlight.tinted(accent: "#000000", over: "#FFFFFF", isDark: false), "#DBDBDB")
        XCTAssertEqual(SelectionHighlight.tinted(accent: "#FFFFFF", over: "#000000", isDark: true), "#383838")
        XCTAssertNil(SelectionHighlight.tinted(accent: "nope", over: "#FFFFFF", isDark: false))
    }

    func testEveryThemeKeepsTextReadableAndTheSelectionVisibleInBothAppearances() {
        for preset in CourierThemePreset.allCases {
            for isDark in [false, true] {
                let mode = isDark ? "dark" : "light"
                let canvas = SelectionHighlight.referenceBackground(isDark: isDark)
                let text = isDark ? "#FFFFFF" : "#000000"
                let tint = SelectionHighlight.tinted(accent: preset.defaultAccentHex, over: canvas, isDark: isDark)!
                XCTAssertGreaterThanOrEqual(HexColorMetrics.contrast(text, tint), 7,
                                            "\(preset) \(mode): text on the tint")
                XCTAssertGreaterThanOrEqual(HexColorMetrics.contrast(tint, canvas), 1.1,
                                            "\(preset) \(mode): the tint is told from the chat's background")
                let bar = SelectionHighlight.barHex(accent: preset.defaultAccentHex, isDark: isDark)
                XCTAssertGreaterThanOrEqual(HexColorMetrics.contrast(bar, tint), SelectionHighlight.minimumBarContrast,
                                            "\(preset) \(mode): the bar \(bar) on the tint \(tint)")
            }
        }
    }

    func testABarThatWouldBeDimIsMovedTowardWhiteInDarkAndBlackInLight() {
        // Slate's accent over dark: 1.9:1 as it is.
        let slate = CourierThemePreset.slate.defaultAccentHex
        let darkBar = SelectionHighlight.barHex(accent: slate, isDark: true)
        XCTAssertNotEqual(darkBar, slate)
        XCTAssertGreaterThan(HexColorMetrics.luminance(darkBar), HexColorMetrics.luminance(slate))
        // A pale accent over light.
        let pale = "#FDE68A"
        let lightBar = SelectionHighlight.barHex(accent: pale, isDark: false)
        XCTAssertLessThan(HexColorMetrics.luminance(lightBar), HexColorMetrics.luminance(pale))
        // One that already shows is left alone.
        XCTAssertEqual(SelectionHighlight.barHex(accent: "#0D9488", isDark: true), "#0D9488")
    }
}
