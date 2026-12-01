// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import SwiftUI
import SyntaxHighlight

/// A fenced code block's text as the bubble draws it: coloured by its language (the shared `SyntaxHighlight`
/// package, the same colours Vitruvian Code's chat uses), or as plain text when it names none, names one the
/// highlighter does not know, or is too long to colour on every redraw.
enum CodeBlockText {
    /// A block longer than this (in UTF-16 units) stays plain: the highlighter's own cap, past which its regular
    /// expressions are never run (a block with a string that never closes costs seconds at 20,000 characters).
    static let maximumColouredLength = SyntaxHighlighter.maximumLength

    /// `code`, coloured when it has a `language` the highlighter knows and `coloured` allows it. Runs the
    /// highlighter on the calling thread and keeps the result, so a view calls `colouredInBackground` instead.
    /// `coloured` is false on my own bubble: its saturated fill is why message text is white there, and the
    /// highlighter's colours are chosen for a window's light or dark background, not for it.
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

    /// The colours already worked out for this block, if they have been; nil otherwise (draw it plain meanwhile).
    static func cached(code: String, language: String?) -> AttributedString? {
        guard let language, !language.isEmpty, code.utf16.count <= maximumColouredLength else { return nil }
        return cache.object(forKey: Key(code: code, language: language))?.text
    }

    /// Whether this block is worth colouring at all (a language, and short enough).
    static func isWorthColouring(code: String, language: String?) -> Bool {
        guard let language, !language.isEmpty else { return false }
        return code.utf16.count <= maximumColouredLength
    }

    /// The block coloured, worked out off the main thread (and kept by text and language, so a block seen again costs
    /// nothing). The view draws it plain until this arrives.
    static func colouredInBackground(code: String, language: String?) async -> AttributedString {
        if let known = cached(code: code, language: language) { return known }
        return await Task.detached(priority: .utility) {
            attributed(code: code, language: language, coloured: true)
        }.value
    }

    /// Whether `code` in `language` gets any colour at all: it names a language the highlighter reads and has a
    /// token in it.
    static func isColoured(code: String, language: String?) -> Bool {
        guard isWorthColouring(code: code, language: language) else { return false }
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

/// A fenced block's text: plain at first, coloured when the colours arrive (worked out off the main thread).
struct ColouredCodeText: View {
    let code: String
    let language: String?
    let coloured: Bool

    /// The colours for `key`, once they arrive.
    @State private var arrived: (key: String, text: AttributedString)?

    private var key: String { "\(language ?? "")\n\(code)" }

    var body: some View {
        Text(shown)
            .task(id: key) {
                guard coloured, CodeBlockText.isWorthColouring(code: code, language: language) else { return }
                let text = await CodeBlockText.colouredInBackground(code: code, language: language)
                if !Task.isCancelled { arrived = (key, text) }
            }
    }

    private var shown: AttributedString {
        guard coloured else { return AttributedString(code) }
        if let arrived, arrived.key == key { return arrived.text }
        return CodeBlockText.cached(code: code, language: language) ?? AttributedString(code)
    }
}
