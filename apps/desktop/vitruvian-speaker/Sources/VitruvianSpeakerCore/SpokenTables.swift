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

/// A markdown table read aloud is useless and, for the AI voice, harmful.
/// Found on 2026-12-09 (flagged clip 940): an agent replied with a table of
/// eight rows by five columns of build figures. The voice read the pipes as
/// "the absolute value of" and `|---|` as "negative negative", then lost its
/// place and babbled for two minutes; the reply took 197 s and the sentence
/// after the table was never said.
///
/// So a table is said in one sentence: how many rows it has and what each
/// row is called, by the first column that holds names ("A table of 8 rows:
/// Cargo crate hub consolidation; Presubmit runner batching; …"). The cells
/// of figures are left out: by ear, 40 numbers in a row cannot be followed,
/// and the reply's text around the table still says what matters. A pipe or
/// a separator row is never left for any voice to read.
public enum SpokenTables {
    /// The most rows named; past this, the sentence says how many more.
    static let namedRows = 8

    /// `text` with each markdown table, still on its own lines, said in one
    /// sentence. Run before the lines are joined.
    public static func rewrite(_ text: String) -> String {
        guard text.contains("|") else { return text }
        let lines = text.components(separatedBy: "\n")
        var out: [String] = []
        var i = 0
        while i < lines.count {
            guard i + 1 < lines.count, lines[i].contains("|"), isSeparator(lines[i + 1]),
                  let header = cells(of: lines[i]), header.contains(where: { !$0.isEmpty }) else {
                out.append(lines[i])
                i += 1
                continue
            }
            var rows: [[String]] = []
            var j = i + 2
            while j < lines.count, lines[j].contains("|"), !isSeparator(lines[j]),
                  let row = cells(of: lines[j]) {
                rows.append(row)
                j += 1
            }
            out.append(sentence(rows))
            i = j
        }
        return out.joined(separator: "\n")
    }

    /// The same for a table already joined onto one line ("| a | b |
    /// |---|---| | 1 | 2 |"), then any pipe left over: a separator run is
    /// dropped and a pipe between words is a pause. Run after the lines are
    /// joined.
    public static func rewriteInline(_ text: String) -> String {
        guard text.contains("|") else { return text }
        var s = text
        // One table at a time, from the first separator row.
        var searchFrom = s.startIndex
        while let separator = s.range(of: inlineSeparator, options: .regularExpression, range: searchFrom..<s.endIndex) {
            let columns = separatorCells(String(s[separator]))
            // The header row just before it, its pipes at both ends. Without
            // them the header's first cell cannot be told from the prose
            // before it, so only the separator goes and the header's pipes
            // become pauses below.
            guard columns > 0,
                  let headerStart = s[..<separator.lowerBound].range(
                      of: "\\|(?:[^|]*\\|){\(columns)}\\s*$", options: .regularExpression)?.lowerBound
            else {
                s.replaceSubrange(separator, with: " ")
                searchFrom = s.startIndex
                continue
            }
            var rows: [[String]] = []
            var end = separator.upperBound
            let row = "^\\s*\\|(?:[^|]*\\|){\(columns)}"
            while let next = s[end...].range(of: row, options: .regularExpression), let cells = cells(of: String(s[next])) {
                rows.append(cells)
                end = next.upperBound
            }
            let said = sentence(rows)
            s.replaceSubrange(headerStart..<end, with: " " + said + " ")
            searchFrom = s.startIndex
        }
        // A pipe left over: between words it is a pause, at either end nothing.
        s = s.replacingOccurrences(of: "\\s*\\|+\\s*", with: ", ", options: .regularExpression)
        s = s.replacingOccurrences(of: "(^|[.!?:;,(]\\s*)(?:,\\s*)+", with: "$1", options: .regularExpression)
        s = s.replacingOccurrences(of: "(?:\\s*,)+\\s*($|[.!?:;,)])", with: "$1", options: .regularExpression)
        return s.replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression)
            .trimmingCharacters(in: .whitespaces)
    }

    /// A separator row run inside a line: two or more cells of dashes
    /// ("|---|:--:|"), or one ("|---|") with pipes on both sides.
    static let inlineSeparator = "\\|(?:\\s*:?-{3,}:?\\s*\\|)+"

    /// A whole line that is a table's separator row: cells of dashes with
    /// optional colons, at least one pipe.
    static func isSeparator(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.contains("|"), trimmed.contains("-") else { return false }
        return trimmed.range(of: "^\\|?\\s*:?-+:?\\s*(?:\\|\\s*:?-+:?\\s*)*\\|?$", options: .regularExpression) != nil
    }

    /// How many cells a separator row has.
    static func separatorCells(_ line: String) -> Int {
        line.components(separatedBy: "|").filter { $0.contains("-") }.count
    }

    /// The cells of one row, trimmed, without the empty ends a leading and
    /// a trailing pipe make. Nil for a row with no pipe.
    static func cells(of row: String) -> [String]? {
        var trimmed = row.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.contains("|") else { return nil }
        if trimmed.hasPrefix("|") { trimmed.removeFirst() }
        if trimmed.hasSuffix("|") { trimmed.removeLast() }
        return trimmed.components(separatedBy: "|").map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
    }

    /// The sentence for one table: its rows by name. The names come from
    /// the first column whose cells are not all figures ("#", "1", "2.5 s").
    static func sentence(_ rows: [[String]]) -> String {
        let rows = rows.filter { $0.contains { !$0.isEmpty } }
        guard !rows.isEmpty else { return "" }
        let columns = rows.map(\.count).max() ?? 0
        let column = (0..<columns).first { c in
            rows.contains { c < $0.count && !isFigure($0[c]) }
        } ?? 0
        let names = rows.compactMap { c -> String? in
            guard column < c.count else { return nil }
            let name = c[column].trimmingCharacters(in: CharacterSet(charactersIn: " .;:,"))
            return name.isEmpty ? nil : name
        }
        let count = rows.count == 1 ? "A table of 1 row" : "A table of \(rows.count) rows"
        guard !names.isEmpty else { return count + "." }
        let named = names.prefix(namedRows).joined(separator: "; ")
        let more = names.count > namedRows ? "; and \(names.count - namedRows) more" : ""
        return "\(count): \(named)\(more)."
    }

    /// A cell holding only a figure: digits with their marks, or nothing.
    private static func isFigure(_ cell: String) -> Bool {
        cell.range(of: "^[#~+\\-]?[0-9][0-9.,:%/]*\\s*[A-Za-z%]{0,3}$|^$", options: .regularExpression) != nil
    }
}
