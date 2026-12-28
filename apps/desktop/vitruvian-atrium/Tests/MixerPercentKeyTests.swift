// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import Foundation
import SwiftUI
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianAtriumServices
import VitruvianAtriumUI

/// Which Escape presses cancel the level typed into a mixer row, as the
/// field's monitor asks, plus fractional microphone percentage editing. No
/// field is shown, no monitor is installed and no key is posted.
enum MixerPercentKeyTests {
    static func run(_ suite: TestSuite) {
        MainActor.assumeIsolated {
            runOnMain(suite)
        }
    }

    @MainActor
    private static func runOnMain(_ suite: TestSuite) {
        func cancels(keyCode: UInt16 = 53, isActive: Bool = true, inFieldWindow: Bool = true,
                     composing: Bool = false) -> Bool {
            MixerPercentEscape.cancelsLevel(keyCode: keyCode, isActive: isActive,
                                            inFieldWindow: inFieldWindow, composing: { composing })
        }
        suite.expect(!cancels(inFieldWindow: false),
                     "Esc in another app window such as Settings stays there and keeps the level being typed")
        suite.expect(!cancels(composing: true), "a composing input method keeps Esc in the mixer level field")
        suite.expect(cancels(), "Esc cancels the level being typed once composition ends")
        suite.expect(!cancels(keyCode: 36), "only Esc cancels the level being typed")
        suite.expect(!cancels(isActive: false), "a level field that is not being edited ignores Esc")
        var asked = false
        _ = MixerPercentEscape.cancelsLevel(keyCode: 53, isActive: true, inFieldWindow: false,
                                            composing: { asked = true; return false })
        suite.expect(!asked, "Esc outside the field's window never asks the input method")

        for returnPressed in [false, true] {
            for replacement in [nil, "0", "0.75"] as [String?] {
                var draft = MixerPercentDraft()
                var writes: [Double] = []
                draft.beginEditing(inputVolume: Double(Float(0.0025)), currentPercent: 0, decimalSeparator: ".")
                suite.expect(MixerRoutingSupport.volumeFraction(fromPercentageText: draft.text, maximumPercent: 100) == 0.0025,
                             "the microphone editor opens with its fractional percentage")
                let field = NSTextField()
                field.stringValue = replacement ?? draft.text
                var editing = true
                let delegate = MixerPercentFieldCoordinator(
                    text: Binding(get: { draft.text }, set: { draft.text = $0 }),
                    isActive: false,
                    onSubmit: {
                        guard draft.commit(maximumPercent: 100, onCommit: { writes.append($0) }) else { return false }
                        editing = false
                        return true
                    },
                    onCancel: { editing = false })
                delegate.isActive = true
                delegate.didFocus = true
                if returnPressed {
                    _ = delegate.control(field, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertNewline(_:)))
                }
                delegate.controlTextDidEndEditing(Notification(name: NSControl.textDidEndEditingNotification, object: field))
                let expected = replacement.flatMap { Double($0) }.map { [$0 / 100] } ?? []
                suite.expect(writes == expected && !editing,
                             "Return or losing focus writes only the explicitly entered microphone volume")
            }
        }
    }
}
