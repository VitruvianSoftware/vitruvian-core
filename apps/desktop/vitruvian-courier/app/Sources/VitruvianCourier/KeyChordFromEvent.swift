// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore

extension KeyChord {
    /// The chord a key-down event is: the key by name (arrows, Return, Tab, Space, Esc, function keys, else its
    /// character) with the modifiers held. Nil for an event with no key (a modifier alone).
    init?(event: NSEvent) {
        guard event.type == .keyDown else { return nil }
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let name: String
        switch event.keyCode {
        case 36, 76: name = "enter"
        case 48: name = "tab"
        case 49: name = "space"
        case 51, 117: name = "backspace"
        case 53: name = "escape"
        case 123: name = "left"
        case 124: name = "right"
        case 125: name = "down"
        case 126: name = "up"
        default:
            if let function = KeyChord.functionKeyName(
                forKeyCode: event.keyCode, charactersIgnoringModifiers: event.charactersIgnoringModifiers) {
                name = function
            } else {
                guard let characters = event.charactersIgnoringModifiers?.lowercased(), !characters.isEmpty else {
                    return nil
                }
                name = characters
            }
        }
        self.init(key: name, command: flags.contains(.command), shift: flags.contains(.shift),
                  option: flags.contains(.option), control: flags.contains(.control))
    }
}
