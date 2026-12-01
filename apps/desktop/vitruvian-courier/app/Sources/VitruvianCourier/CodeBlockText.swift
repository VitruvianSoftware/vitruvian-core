// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import SwiftUI
import SyntaxHighlight

/// A fenced code block's text as the bubble draws it: coloured by its language (the shared `SyntaxHighlight`
/// package, the same colours Vitruvian Code's chat uses), or as plain text when it names none, names one the
/// highlighter does not know, or is too long to colour on every redraw.
enum CodeBlockText {
    /// A block longer than this (in UTF-16 units) stays plain: colouring runs a regular expression over the whole
    /// block, and a pasted file is not a snippet worth that on every redraw.
    static let maximumColouredLength = 20_000

    /// `code`, coloured when it has a `language` the highlighter knows and `coloured` allows it. `coloured` is false
    /// on my own bubble: its saturated fill is why message text is white there, and the highlighter's colours are
    /// chosen for a window's light or dark background, not for it.
    static func attributed(code: String, language: String?, coloured: Bool) -> AttributedString {
        guard coloured, let language, !language.isEmpty, code.utf16.count <= maximumColouredLength else {
            return AttributedString(code)
        }
        let key = Key(code: code, language: language)
        if let cached = cache.object(forKey: key) { return cached.text }
        let text = SyntaxHighlighter.highlight(code: code, language: language)
        cache.setObject(Box(text), forKey: key)
        return text
    }

    /// Whether `code` in `language` gets any colour at all: it names a language the highlighter reads and has a
    /// token in it.
    static func isColoured(code: String, language: String?) -> Bool {
        guard let language, !language.isEmpty, code.utf16.count <= maximumColouredLength else { return false }
        return !SyntaxHighlighter.tokens(code: code, language: language).isEmpty
    }

    private final class Key: NSObject {
        let code: String
        let language: String
        init(code: String, language: String) {
            self.code = code
            self.language = language
        }
        override var hash: Int {
            var hasher = Hasher()
            hasher.combine(code)
            hasher.combine(language)
            return hasher.finalize()
        }
        override func isEqual(_ object: Any?) -> Bool {
            guard let other = object as? Key else { return false }
            return code == other.code && language == other.language
        }
    }

    private final class Box {
        let text: AttributedString
        init(_ text: AttributedString) { self.text = text }
    }

    nonisolated(unsafe) private static let cache: NSCache<Key, Box> = {
        let cache = NSCache<Key, Box>()
        cache.countLimit = 300
        return cache
    }()
}
