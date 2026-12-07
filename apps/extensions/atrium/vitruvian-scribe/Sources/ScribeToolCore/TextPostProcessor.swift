// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import Foundation

/// Cleans raw ASR transcripts: trims whitespace, removes standalone speech filler words
/// (`um`, `uh`, `uhm`, `hmm`, etc.), and fixes orphaned punctuation/spacing.
public enum TextPostProcessor {
    /// Standalone filler words removed when `removeFillerWords` is enabled.
    /// Mirrors Handy's `audio_toolkit/text.rs` filler list.
    private static let fillerPattern = #"(?i)(?:^|(?<=[\s,.;:!?()\-—]))(?:uh+|um+|uhm+|umm+|ah+|eh+|ehh+|hmm+|hm+|mmm+|mm+|mh+)(?:[,;:]?)(?=$|[\s,.;:!?()\-—])"#

    private static let fillerRegex = try! NSRegularExpression(pattern: fillerPattern)
    private static let multiSpaceRegex = try! NSRegularExpression(pattern: #"[ \t]{2,}"#)
    private static let spaceBeforePunctRegex = try! NSRegularExpression(pattern: #"\s+([,.;:!?])"#)
    private static let dupCommaRegex = try! NSRegularExpression(pattern: #",\s*,+"#)
    private static let leadingPunctRegex = try! NSRegularExpression(pattern: #"^[\s,;:]+(?=\S)"#)

    /// Cleans `rawText` according to user preferences.
    public static func clean(_ rawText: String, removeFillerWords: Bool) -> String {
        var text = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return "" }

        if removeFillerWords {
            let hadLeadingUppercase = text.first?.isUppercase ?? false
            text = replacing(fillerRegex, in: text, with: "")
            text = replacing(dupCommaRegex, in: text, with: ",")
            text = replacing(spaceBeforePunctRegex, in: text, with: "$1")
            text = replacing(multiSpaceRegex, in: text, with: " ")
            text = replacing(leadingPunctRegex, in: text, with: "")
            text = text.trimmingCharacters(in: .whitespacesAndNewlines)

            // If we stripped a leading capitalized filler ("Um, hello" -> "hello"), restore sentence capitalization.
            if hadLeadingUppercase, let first = text.first, first.isLowercase {
                text = first.uppercased() + text.dropFirst()
            }
        } else {
            text = replacing(multiSpaceRegex, in: text, with: " ")
            text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        }

        return text
    }

    private static func replacing(_ regex: NSRegularExpression, in text: String, with template: String) -> String {
        let range = NSRange(text.startIndex..<text.endIndex, in: text)
        return regex.stringByReplacingMatches(in: text, options: [], range: range, withTemplate: template)
    }
}
