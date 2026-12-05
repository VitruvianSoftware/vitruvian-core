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

/// Agents' replies name things the way code does: packages with pinned
/// versions, scoped npm packages, file paths, model tags, dashed and
/// underscored identifiers. Read as written, the AI voice mangles them
/// ("vitruvian-slack-mcp@1.27.0" came out as "Vitruvian Slack MixP at one
/// twenty seven. zero"), and the Mac and home speakers stumble too.
///
/// Each word (whatever is between spaces, without the brackets and
/// punctuation around it) is rewritten only when the whole word has one of a
/// few strict code shapes; anything else, which is almost all writing, is
/// left exactly as it is. Email addresses are recognised first and never
/// touched.
public enum SpeakableNames {
    public static func rewrite(_ text: String) -> String {
        var s = text
        // "live & set up": the voice drops a bare ampersand.
        s = s.replacingOccurrences(of: " & ", with: " and ")
        // "GHCR / GitHub" is read as "divide"; between words it is a list.
        // Between numbers it may really be division, so that stays.
        s = s.replacingOccurrences(of: "(?<=[A-Za-z]) / (?=[A-Za-z])", with: ", ", options: .regularExpression)
        return map(s, "\\S+") { word in
            let (lead, core, trail) = peel(word)
            guard !core.isEmpty else { return word }
            return lead + say(core) + trail
        }
    }

    /// One word, without its brackets and punctuation.
    static func say(_ word: String) -> String {
        // No name is this long; a long run of symbols is left alone, and no
        // pattern below is ever tried on it.
        guard word.count <= 200 else { return word }
        if matches(word, email) { return word }
        // "@vitruviansoftware/opencode-vitruvian-orchestrator" is the package
        // "opencode-…". Only a package-shaped name: "@platform/infra" may be a
        // team handle and "@types/node" is left as written.
        if let name = captures(word, "^@[a-z0-9][a-z0-9._-]*/([a-z0-9]+(?:[-.][a-z0-9]+)+(?:@v?\\d+(?:\\.\\d+)+)?)$")?.first
            ?? captures(word, "^@[a-z0-9][a-z0-9._-]*/([a-z0-9][a-z0-9._-]*@v?\\d+(?:\\.\\d+)+)$")?.first {
            return say(name)
        }
        // "name@1.27.0": a version.
        // "lunch@12" is a time and "root@10.0.0.1" an IP address, not versions:
        // a version has a dot and at most three parts.
        if let parts = captures(word, "^([a-z0-9][a-z0-9._-]*)@v?(\\d+(?:\\.\\d+)+)$"),
           !matches(parts[1], "^\\d+\\.\\d+\\.\\d+\\.\\d+$") {
            return words(parts[0]) + " version " + parts[1]
        }
        // "v1.48.5" on its own: a version.
        if let number = captures(word, "^v(\\d+(?:\\.\\d+)+)$")?.first { return "version " + number }
        // "gemma4:e4b-it-q4_K_M" and "postgres:16": a model or image tag.
        // A lowercase name with a digit and a tag with a digit ("gemma4:26b"),
        // or a name without digits and a number ("postgres:16", "Ports:8080").
        // "Note:see", "p1:urgent", "s3:GetObject", ":tada:" and times
        // ("UTC-08:00") are left alone.
        if let parts = captures(word, "^([A-Za-z][A-Za-z0-9.-]*):([A-Za-z0-9][A-Za-z0-9._-]*)$"),
           (parts[0] == parts[0].lowercased() && parts[0].contains(where: \.isNumber) && parts[1].contains(where: \.isNumber))
            || (parts[1].allSatisfy(\.isNumber) && !parts[0].contains(where: \.isNumber)) {
            return parts[0] + " " + split(parts[1])
        }
        // A file path is said by its last part, only when it is unmistakably
        // one: two or more slashes, lowercase folders (the first may be a web
        // address), one of them dashed, underscored or a dot folder, and a
        // file name with a lowercase extension at the end
        // ("…/.claude-plugin/marketplace.json", "apps/desktop/vitruvian-speaker/README.md").
        // Everything else with a slash is left as written: "/plan", routes
        // ("/v1/speaker"), lists ("bun/deno/node.js", "in/ft/sq.ft."), pairs
        // (".jpg/.png") and short paths ("docs/setup.md") read well enough.
        if word.contains("/"), matches(word, "^[A-Za-z0-9._~@+:/-]+$") {
            let parts = word.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
            let folders = Array(parts.dropLast())
            let last = parts.last ?? ""
            let plain = folders.count >= 2 && folders.enumerated().allSatisfy { index, folder in
                matches(folder, "^\\.?[a-z0-9_-]+$")
                    || (index == 0 && matches(folder, "^[a-z0-9-]+(?:\\.[a-z0-9-]+)+$"))
            }
            let marked = folders.contains { $0.hasPrefix(".") || $0.contains("-") || $0.contains("_") }
            if plain, marked, matches(last, fileName) { return say(last) }
            return word
        }
        return words(word)
    }

    /// "vitruvian-slack-mcp" and "web_search" as separate words, and a
    /// lowercase "mcp" spelled out. Only lowercase code-shaped names: an
    /// underscore (\"web_search\", \"q4_K_M\"), or three or more dashed
    /// parts. "well-known", "Mon-Fri-Sat",
    /// "Q1-Q2-Q3", "COVID-19" and dates stay as written.
    static func words(_ word: String) -> String {
        if matches(word, "^(?=.*[a-z])[A-Za-z0-9]+(?:_[A-Za-z0-9]+)+$") || matches(word, "^(?=.*[a-z])[a-z0-9]+(?:-[a-z0-9]+){2,}$") {
            return word.split(whereSeparator: { $0 == "-" || $0 == "_" }).map { acronym(String($0)) }.joined(separator: " ")
        }
        // Two dashed parts stay joined, but "mcp-server" still says "MCP".
        if matches(word, "^[a-z0-9]+-[a-z0-9]+$") {
            return word.split(separator: "-").map { acronym(String($0)) }.joined(separator: "-")
        }
        return acronym(word)
    }

    /// A model tag's parts as words: "e4b-it-q4_K_M" is "e4b it q4 K M".
    private static func split(_ tag: String) -> String {
        tag.split(whereSeparator: { $0 == "-" || $0 == "_" }).map { acronym(String($0)) }.joined(separator: " ")
    }

    /// Lowercase acronyms are read as words ("mcp" as "MixP"); capitals are
    /// spelled out.
    private static func acronym(_ word: String) -> String {
        ["mcp", "cli", "sdk", "api"].contains(word) ? word.uppercased() : word
    }

    private static let email = "^[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\\.[A-Za-z0-9-]+)*\\.[A-Za-z]{2,}$"
    private static let fileName = "^[A-Za-z0-9_-]+(?:\\.[A-Za-z0-9_-]+)*\\.[a-z][a-z0-9]{0,5}$"

    /// Splits off the brackets, quotes and punctuation around a word.
    private static func peel(_ word: String) -> (String, String, String) {
        let opening: Set<Character> = ["(", "[", "{", "\"", "'", "“", "‘"]
        let closing: Set<Character> = [")", "]", "}", "\"", "'", "”", "’", ",", ".", ";", ":", "!", "?"]
        var core = Substring(word)
        var lead = "", trail = ""
        while let c = core.first, opening.contains(c) { lead.append(c); core = core.dropFirst() }
        while let c = core.last, closing.contains(c) { trail.insert(c, at: trail.startIndex); core = core.dropLast() }
        return (lead, String(core), trail)
    }

    private static func matches(_ s: String, _ pattern: String) -> Bool {
        s.range(of: pattern, options: .regularExpression) != nil
    }

    private static func captures(_ s: String, _ pattern: String) -> [String]? {
        guard let regex = try? NSRegularExpression(pattern: pattern),
              let match = regex.firstMatch(in: s, range: NSRange(s.startIndex..., in: s)) else { return nil }
        return (1..<match.numberOfRanges).map { i in
            Range(match.range(at: i), in: s).map { String(s[$0]) } ?? ""
        }
    }

    private static func map(_ s: String, _ pattern: String, _ transform: (String) -> String) -> String {
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return s }
        var result = s
        for match in regex.matches(in: s, range: NSRange(s.startIndex..., in: s)).reversed() {
            guard let range = Range(match.range, in: result) else { continue }
            result.replaceSubrange(range, with: transform(String(result[range])))
        }
        return result
    }
}
