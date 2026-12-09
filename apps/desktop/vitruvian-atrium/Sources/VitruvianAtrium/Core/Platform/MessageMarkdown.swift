// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Foundation

/// One paragraph-level piece of a message a tool wrote in Markdown, as a
/// bubble draws it: its kind, its words with their inline marks (bold,
/// italic, strikethrough, code and links the app may open), and how many
/// quotes it sits in. Plain values, so the tests check what a bubble shows
/// without drawing it.
package struct MessageMarkdownBlock: Equatable, Sendable {
    package enum Kind: Equatable, Sendable {
        case paragraph
        /// `#` to `######`.
        case heading(level: Int)
        /// An item of a list: the marker drawn before it (`•`, `3.`, `☐`,
        /// `☑`) and how deep the list is, from 1.
        case bullet(marker: String, depth: Int)
        /// A fenced or indented code block, drawn monospaced.
        case code
        /// `---`.
        case rule
    }

    package let kind: Kind
    package let text: AttributedString
    /// The quotes (`>`) around it; 0 outside any.
    package let quoteDepth: Int

    package init(kind: Kind, text: AttributedString, quoteDepth: Int = 0) {
        self.kind = kind
        self.text = text
        self.quoteDepth = quoteDepth
    }

    /// Whether any of its words is a link.
    package var hasLink: Bool { text.runs.contains { $0.link != nil } }
}

/// A message bubble's Markdown, read with Foundation's own parser (the one
/// the scratchpad's preview uses, so the app carries no second one). Links
/// are kept only for the schemes the app may open; every other link, and
/// every picture, is left as its words.
package enum MessageMarkdown {
    /// The blocks `source` reads as, or nil when it is to be drawn as
    /// written: empty, plain words with nothing to format, or Markdown the
    /// parser could not read. A single line break is kept as one, as chat
    /// messages mean it, rather than joined into a space.
    package static func blocks(_ source: String, linkSchemes: Set<String>) -> [MessageMarkdownBlock]? {
        guard !source.isEmpty else { return nil }
        let prepared = keepingLineBreaks(source)
        let read = ScratchpadSupport.markdownPreview(prepared)
        let blocks = read.map { block in
            MessageMarkdownBlock(kind: kind(block.kind), text: safe(block.text, linkSchemes: linkSchemes),
                                 quoteDepth: quoteDepth(block))
        }
        guard !blocks.isEmpty else { return nil }
        // One paragraph with no marks is the words as written, or the
        // parser's fallback when it could not read them: drawn verbatim.
        if blocks.count == 1, let only = blocks.first, only.kind == .paragraph, only.quoteDepth == 0,
           !marked(only.text) {
            let words = String(only.text.characters)
            if words == source || words == prepared { return nil }
        }
        return blocks
    }

    /// Whether `url` is one a message's link may open: a scheme of
    /// `linkSchemes`, and for a web address a host.
    package static func allows(_ url: URL, linkSchemes: Set<String>) -> Bool {
        guard let scheme = url.scheme?.lowercased(), linkSchemes.contains(scheme) else { return false }
        if scheme == "http" || scheme == "https" {
            return !(url.host ?? "").isEmpty
        }
        return true
    }

    /// `text` with every link the app may not open, and every picture,
    /// left as its words.
    package static func safe(_ text: AttributedString, linkSchemes: Set<String>) -> AttributedString {
        var text = text
        let refused = text.runs.compactMap { run -> Range<AttributedString.Index>? in
            guard let url = run.link, !allows(url, linkSchemes: linkSchemes) else { return nil }
            return run.range
        }
        for range in refused { text[range].link = nil }
        let pictures = text.runs.compactMap { $0.imageURL != nil ? $0.range : nil }
        for range in pictures { text[range].imageURL = nil }
        return text
    }

    /// Whether any of `text` is bold, italic, struck, code or a link.
    private static func marked(_ text: AttributedString) -> Bool {
        text.runs.contains { $0.inlinePresentationIntent != nil || $0.link != nil }
    }

    private static func kind(_ kind: ScratchpadMarkdownBlock.Kind) -> MessageMarkdownBlock.Kind {
        switch kind {
        case .paragraph, .quote: return .paragraph
        case .heading(let level): return .heading(level: level)
        case .unorderedListItem(let depth): return .bullet(marker: "•", depth: depth)
        case .taskListItem(let depth, let checked, _): return .bullet(marker: checked ? "☑" : "☐", depth: depth)
        case .orderedListItem(let ordinal, let depth): return .bullet(marker: "\(ordinal).", depth: depth)
        case .code: return .code
        case .thematicBreak: return .rule
        }
    }

    private static func quoteDepth(_ block: ScratchpadMarkdownBlock) -> Int {
        if case .quote(let depth) = block.kind { return depth }
        return block.quoteDepth
    }

    /// `source` with each line break inside a paragraph made a hard break
    /// (two trailing spaces), so it stays a line break. A break that ends
    /// a block is not touched by this, and neither is a fenced code block.
    package static func keepingLineBreaks(_ source: String) -> String {
        let lines = source.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        guard lines.count > 1 else { return source }
        var fence: String?
        var kept: [String] = []
        for (index, line) in lines.enumerated() {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if let open = fence {
                if trimmed.hasPrefix(open) { fence = nil }
                kept.append(line)
                continue
            }
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                fence = String(trimmed.prefix(3))
                kept.append(line)
                continue
            }
            let next = index + 1 < lines.count ? lines[index + 1] : ""
            let breaks = !trimmed.isEmpty && !next.trimmingCharacters(in: .whitespaces).isEmpty
                && !line.hasSuffix("  ") && !line.hasSuffix("\\")
            kept.append(breaks ? line + "  " : line)
        }
        return kept.joined(separator: "\n")
    }
}
