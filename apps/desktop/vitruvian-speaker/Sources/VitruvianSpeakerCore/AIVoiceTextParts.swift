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

// A long announcement is spoken as several shorter requests, not one. On a
// long technical text Qwen3-TTS loses its place: clip 734 (2026-12-08, about
// 1,350 characters) garbled names, skipped two whole sentences, and after the
// end of the text ran on for about 80 s of babble until its length limit
// stopped it. Sent a sentence or a few at a time, a lost place is confined to
// one short part, and each part's own length limit is tight.

public enum AIVoiceTextParts {
    /// How long a part made of several sentences may be, in characters:
    /// about 45 words, 15 to 20 s of speech. A text no longer than this is
    /// sent whole, exactly as before.
    public static let maximumCharacters = 300

    /// How long one sentence may be and still be sent whole, as a part of
    /// its own. A part that starts in the middle of a sentence is what the
    /// model reads worst: on the real model, clip 734's 342-character
    /// sentence broken in two left "send-file and install finder service in
    /// --help" unintelligible in 5 of 10 runs, where the whole text never
    /// did; kept whole, the phrase was clear in 5 of 5. The ceiling is set by the run-on cap: what a run-on can add is
    /// a part's allowance less the speech it should take, about 0.45 of its
    /// estimate plus 6 s. At 500 characters, in Narrator Velvet, that is
    /// about 27 s of ordinary prose and 47 s of the densest digit-heavy
    /// text, against 64 s for clip 734 sent whole.
    public static let sentenceCeiling = 500

    /// A sentence over the ceiling is broken at a comma, semicolon or colon
    /// that leaves at least this many characters on both sides when there
    /// is one, so no piece is a stub.
    public static let minimumBreak = 120

    /// Words a period after which does not end a sentence.
    static let abbreviations: Set<String> = [
        "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "etc", "approx", "incl",
        "cf", "fig", "vol", "dept", "inc", "ltd", "e.g", "i.e", "a.k.a",
    ]

    /// When the listen-back check runs (`AIVoiceListenBack`), a part plays
    /// only once all of it has been made and checked, so the first part is
    /// waited for before anything is heard: it is kept to the opening
    /// sentences up to this many characters (about 7 s of speech, made and
    /// checked in about 2 s on the dev Mac). A longer first sentence is
    /// still one part: a part that starts mid-sentence is read worst.
    public static let firstCheckedCharacters = 120
    /// The second part may be up to this long, so that while the short first
    /// part plays, the second is made and checked in time, even made twice.
    public static let secondCheckedCharacters = 200

    /// What to send for `text`: the parts `split` makes, or `text` itself,
    /// untouched, when it makes one part or none.
    public static func parts(of text: String) -> [String] {
        let parts = split(text)
        return parts.count > 1 ? parts : [text]
    }

    /// The parts to send when each is checked before it plays: as `parts`,
    /// but the first part only the opening sentences up to
    /// `firstCheckedCharacters` and the second up to
    /// `secondCheckedCharacters`, so the wait before the first audio is
    /// short. A text of one sentence is sent whole, as before.
    public static func checkedParts(of text: String) -> [String] {
        let parts = split(text) { index in
            switch index {
            case 0: return firstCheckedCharacters
            case 1: return secondCheckedCharacters
            default: return maximumCharacters
            }
        }
        return parts.count > 1 ? parts : [text]
    }

    /// `text` as parts, each copied from it (only the space between parts
    /// is dropped): whole sentences, grouped up to `maximumCharacters`; a
    /// sentence longer than that alone, up to `sentenceCeiling`; and only a
    /// sentence longer than that broken, at clause breaks (`breakLong`). A
    /// single word longer than the ceiling is kept whole. Empty or blank
    /// text has no parts.
    ///
    /// `limit` gives the most characters a part of several sentences may
    /// have, by the part's index: `maximumCharacters` for every part unless
    /// told otherwise (`checkedParts`).
    public static func split(_ text: String, limit: (Int) -> Int = { _ in maximumCharacters }) -> [String] {
        let chars = Array(text)
        var spans: [Range<Int>] = []
        for sentence in sentences(chars) { spans += breakLong(sentence, chars) }
        var parts: [String] = []
        var current: Range<Int>?
        for span in spans {
            if let run = current, span.upperBound - run.lowerBound <= limit(parts.count) {
                current = run.lowerBound..<span.upperBound
            } else {
                if let run = current { parts.append(String(chars[run])) }
                current = span
            }
        }
        if let run = current { parts.append(String(chars[run])) }
        return parts
    }

    /// The sentences in `chars`, without the space around them. A sentence
    /// ends at a line break, or at `.`, `!`, `?` or `…` (with any closing
    /// quotes or brackets) followed by a space, unless the period is part of
    /// an abbreviation ("e.g.", "Dr.", "U.S.") or the next word starts in
    /// lower case. A period inside a word ("0.1.77", "dev.vitruvian.remote")
    /// is not followed by a space, so never ends one.
    static func sentences(_ chars: [Character]) -> [Range<Int>] {
        var result: [Range<Int>] = []
        var start = skipSpace(chars, from: 0)
        var i = start
        func close(_ end: Int) {
            var end = end
            while end > start, chars[end - 1].isWhitespace { end -= 1 }
            if end > start { result.append(start..<end) }
        }
        while i < chars.count {
            let c = chars[i]
            if c.isNewline {
                close(i)
                start = skipSpace(chars, from: i)
                i = start
                continue
            }
            guard ".!?…".contains(c) else {
                i += 1
                continue
            }
            var end = i + 1
            while end < chars.count, ".!?…\"'”’)]}".contains(chars[end]) { end += 1 }
            guard end < chars.count, chars[end].isWhitespace else {
                i = end
                continue
            }
            let next = skipSpace(chars, from: end)
            if c == ".", !periodEndsSentence(chars, at: i, next: next) {
                i = end
                continue
            }
            close(end)
            start = next
            i = next
        }
        close(chars.count)
        return result
    }

    static func periodEndsSentence(_ chars: [Character], at period: Int, next: Int) -> Bool {
        if next < chars.count, chars[next].isLowercase { return false }
        var from = period
        while from > 0, !chars[from - 1].isWhitespace { from -= 1 }
        var word = String(chars[from..<period])
        while let first = word.first, "\"'“‘([{".contains(first) { word.removeFirst() }
        guard !word.isEmpty else { return true }
        if abbreviations.contains(word.lowercased()) { return false }
        // Initials and dotted letters: "J.", "U.S.", "e.g." spelled otherwise.
        let runs = word.split(separator: ".", omittingEmptySubsequences: false)
        if runs.allSatisfy({ $0.count == 1 && $0.first!.isLetter }) { return false }
        return true
    }

    /// `span` whole when it is no longer than `sentenceCeiling`; else as
    /// pieces no longer than that, as near equal in length as the breaks
    /// allow. It is broken only at a comma, semicolon or colon when there is
    /// one in reach: one with `minimumBreak` characters on both sides if
    /// there is such, nearest an equal share. Only a stretch with no clause
    /// break in reach is broken at the space nearest an equal share.
    static func breakLong(_ span: Range<Int>, _ chars: [Character]) -> [Range<Int>] {
        var pieces: [Range<Int>] = []
        var start = span.lowerBound
        while span.upperBound - start > sentenceCeiling {
            let remaining = span.upperBound - start
            let count = (remaining + sentenceCeiling - 1) / sentenceCeiling
            let target = start + remaining / count
            let limit = start + sentenceCeiling
            func nearer(_ i: Int, than best: Int?) -> Bool { best.map { abs($0 - target) > abs(i - target) } ?? true }
            var roomy: Int?
            var clause: Int?
            var space: Int?
            for i in (start + 1)...limit where chars[i].isWhitespace {
                if nearer(i, than: space) { space = i }
                guard ",;:".contains(chars[i - 1]) else { continue }
                if nearer(i, than: clause) { clause = i }
                if i - start >= minimumBreak, span.upperBound - i >= minimumBreak, nearer(i, than: roomy) { roomy = i }
            }
            // One word longer than the ceiling: keep it whole.
            guard let at = roomy ?? clause ?? space ?? (limit..<span.upperBound).first(where: { chars[$0].isWhitespace })
            else { break }
            var end = at
            while end > start, chars[end - 1].isWhitespace { end -= 1 }
            pieces.append(start..<end)
            start = skipSpace(chars, from: at)
        }
        if start < span.upperBound { pieces.append(start..<span.upperBound) }
        return pieces
    }

    static func skipSpace(_ chars: [Character], from: Int) -> Int {
        var i = from
        while i < chars.count, chars[i].isWhitespace { i += 1 }
        return i
    }
}
