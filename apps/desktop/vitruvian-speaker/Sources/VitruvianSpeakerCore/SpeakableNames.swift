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
        // Once rewritten, a word must stay as it is if rewritten again (the
        // Stop hook cleans twice), so rewrite until nothing changes; a word
        // only ever splits into simpler words, so this ends in a pass or two.
        var current = text
        for _ in 0..<4 {
            let next = once(current)
            if next == current { break }
            current = next
        }
        return current
    }

    private static func once(_ text: String) -> String {
        var s = text
        // "version v1.48.5" must not say "version version".
        // Not inside an address or a list ("v1.2@example.com", "v1.2/v1.3").
        s = s.replacingOccurrences(of: "(?i)\\b(version)(\\s+\\(?)v(\\d+(?:\\.\\d+)+)(?![\\w@/]|\\.\\w)", with: "$1$2$3", options: .regularExpression)
        // "live & set up": the voice drops a bare ampersand.
        s = s.replacingOccurrences(of: " & ", with: " and ")
        // "GHCR / GitHub" is read as "divide"; between words it is a list.
        // Between numbers it may really be division, so that stays.
        s = s.replacingOccurrences(of: "(?<=[A-Za-z]) / (?=[A-Za-z])", with: ", ", options: .regularExpression)
        // A Mac disk path with a space in a folder ("…/Application Support/…")
        // is not one word, so it is said by its last part here, first.
        s = shortenMacPaths(s)
        return map(s, "\\S+") { word in
            // No name is this long; a long run of symbols is left alone
            // before any work is done on it. An absolute path may be (deep
            // scratch folders), and only the path rule is tried on it.
            guard word.utf8.count <= 400 else {
                guard word.utf8.count <= 4096 else { return word }
                let (lead, core, trail) = peel(word)
                return absolutePathLastPart(core).map { lead + say($0) + trail } ?? word
            }
            // An emoji code (":tada:") is left as written. A colon after a tag
            // ends a phrase ("gemma4:26b: fast"), so the code must start the word.
            if matches(word, "^[(\\[{\"']*:[A-Za-z0-9_+-]+:") { return word }
            let (lead, core, trail) = peel(word)
            guard !core.isEmpty else { return word }
            return lead + say(core) + trail
        }
    }

    /// One word, without its brackets and punctuation.
    static func say(_ word: String) -> String {
        // An absolute path is checked first: scratchpad paths run past the
        // length below, and those are the ones the voice stumbles on most.
        if let last = absolutePathLastPart(word) { return say(last) }
        // No name is this long; a long run of symbols is left alone, and no
        // pattern below is ever tried on it.
        guard word.count <= 200 else { return word }
        if matches(word, email) { return word }
        // "@vitruviansoftware/opencode-vitruvian-orchestrator" is the package
        // "opencode-…". Only a package-shaped name: "@platform/infra" may be a
        // team handle and "@types/node" is left as written.
        // With a version, the scope makes it surely a package, so any dotted
        // version is read ("@types/node@22.1" is "node version 22.1").
        if let parts = captures(word, "^@[a-z0-9][a-z0-9._-]*/([a-z0-9][a-z0-9._-]*)@v?(\\d+(?:\\.\\d+)+)$") {
            return words(parts[0]) + " version " + parts[1]
        }
        if let name = captures(word, "^@[a-z0-9][a-z0-9._-]*/([a-z0-9]+(?:[-.][a-z0-9]+)+)$")?.first {
            return say(name)
        }
        // "name@1.27.0": a version.
        // "lunch@12" is a time and "root@10.0.0.1" an IP address, not versions:
        // a version has a dot and at most three parts.
        // A package name starts with a letter ("3@1.50" is a price), and the
        // version has exactly three parts: two may be a price or a time
        // ("lunch@12.30", "stand-up@9.30"), four an IP address.
        if let parts = captures(word, "^([a-z][a-z0-9._-]*)@v?(\\d+\\.\\d+\\.\\d+)$") {
            return words(parts[0]) + " version " + parts[1]
        }
        // "v1.48.5" on its own: a version.
        if let number = captures(word, "^v(\\d+(?:\\.\\d+)+)$")?.first { return "version " + number }
        // "gemma4:e4b-it-q4_K_M" and "postgres:16": a model or image tag.
        // A lowercase name with a digit and a tag with a digit ("gemma4:26b"),
        // or a name without digits and a number ("postgres:16", "Ports:8080").
        // "Note:see", "p1:urgent", "s3:GetObject", ":tada:" and times
        // ("UTC-08:00", "noon-2:30pm", "2:30p.m.", "9:00-5pm") are left alone.
        if !matches(word, "\\d:\\d{2}(?:[AaPp]\\.?[Mm]\\.?)?(?![0-9A-Za-z])"),
           let parts = captures(word, "^([A-Za-z][A-Za-z0-9.-]*):([A-Za-z0-9][A-Za-z0-9._-]*)$"),
           (parts[0] == parts[0].lowercased() && parts[0].contains(where: \.isNumber) && parts[1].contains(where: \.isNumber))
            || (parts[1].allSatisfy(\.isNumber) && !parts[0].contains(where: \.isNumber)) {
            return words(parts[0]) + " " + split(parts[1])
        }
        // A file path is said by its last part, only when it is unmistakably
        // one: lowercase folders (the first may be a web address) with a dot
        // folder among them or three or more with a dashed one, and a file
        // name with a lowercase extension, or a dot file, at the end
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
            // A dot folder beside a plain one (a list of extensions,
            // ".jpg/.png/.webp", has only dot parts), or three or more folders
            // with a dashed one: two dashed words and a name
            // ("react-router/remix/next.js") is a list.
            let marked = (folders.contains { $0.hasPrefix(".") } && folders.contains { !$0.hasPrefix(".") })
                || (folders.count >= 3 && folders.contains { $0.contains("-") || $0.contains("_") })
            if plain, marked, matches(last, fileName) || matches(last, dotFile) { return say(last) }
            return word
        }
        return words(word)
    }

    /// Top folders only a Mac disk has. A path starting at one, or at "~",
    /// is a file path even when it ends in a folder.
    private static let macRoots: Set<String> = ["Applications", "Library", "System", "Users", "Volumes"]
    /// Top folders a web route can share ("/home/settings", "/tmp/admin"):
    /// a path starting at one is a file path only when it ends in a file name.
    private static let unixRoots: Set<String> = ["etc", "home", "opt", "private", "tmp", "usr", "var"]

    /// Mac disk paths in `text`, spaced, accented and bracketed folders
    /// included ("~/Library/Mobile Documents/com~apple~CloudDocs/plan.md",
    /// "/Users/me/My Dir (old)/a.json"), said by their file name, or by their
    /// last folder when they end in "/". One pass from left to right; each
    /// path start is followed at most `pathLimit` characters, so the work
    /// grows with the text, not its square.
    static func shortenMacPaths(_ text: String) -> String {
        guard text.contains("/") else { return text }
        let chars = Array(text)
        var out = ""
        out.reserveCapacity(text.utf8.count)
        var i = 0
        while i < chars.count {
            if let (end, last) = macPath(chars, at: i) {
                out += last
                i = end
            } else {
                out.append(chars[i])
                i += 1
            }
        }
        return out
    }

    /// How far one path start is followed. Longer paths without spaces are
    /// still said by their file name, word by word (`absolutePathLastPart`).
    static let pathLimit = 1024
    private static let folderLimit = 80
    private static let opening: Set<Character> = ["(", "[", "{", "\"", "'", "“", "‘", "<"]
    private static let closing: Set<Character> = [")", "]", "}", "\"", "'", "”", "’", ",", ".", ";", ":", "!", "?", ">"]

    /// Whether `c[from..<to]` ends in a file extension (".json"), without
    /// building a string: the scanner asks at every space.
    private static func endsInExtension(_ c: [Character], from: Int, to: Int) -> Bool {
        var k = to - 1
        while k >= from, to - k <= 16, c[k].isASCII, c[k].isLetter || c[k].isNumber { k -= 1 }
        return k >= from && k < to - 1 && c[k] == "." && c[k + 1].isLetter
    }

    /// The Mac disk path starting at `start`: where it ends and what to say.
    private static func macPath(_ c: [Character], at start: Int) -> (Int, String)? {
        let n = c.count
        guard c[start] == "/" || c[start] == "~",
              start == 0 || c[start - 1].isWhitespace || opening.contains(c[start - 1]) else { return nil }
        var i: Int
        var folders: Int
        let home = c[start] == "~"
        if home {
            guard start + 1 < n, c[start + 1] == "/" else { return nil }
            i = start + 2
            folders = 0
        } else {
            var j = start + 1
            while j < n, j - start <= 13, c[j].isLetter { j += 1 }
            guard j < n, c[j] == "/", macRoots.contains(String(c[(start + 1)..<j])) || String(c[(start + 1)..<j]) == "private"
            else { return nil }
            i = j + 1
            folders = 1
        }
        var lastFolder = ""
        while i < n, i - start <= pathLimit {
            // One folder (or the file name): up to the next "/", unless a
            // space comes first after a file name, a comma or a full stop.
            var j = i
            var spaces = 0
            var slash = false
            while j < n, j - i <= folderLimit {
                let ch = c[j]
                if ch == "/" { slash = true; break }
                if ch == "\n" || ch == "\t" || ch == "`" { break }
                if ch == " " {
                    if spaces == 5 || j == i || closing.contains(c[j - 1]) || endsInExtension(c, from: i, to: j) { break }
                    spaces += 1
                }
                j += 1
            }
            let name = String(c[i..<j])
            if slash {
                guard !name.isEmpty, !name.hasPrefix(" "), !name.hasSuffix(" ") else { return nil }
                folders += 1
                lastFolder = name
                i = j + 1
                // Ending in "/": the last folder, three deep (two after "~").
                if i == n || c[i].isWhitespace || closing.contains(c[i]) {
                    return folders - 1 >= (home ? 1 : 2) ? (i, lastFolder) : nil
                }
                continue
            }
            // The file name: no spaces in it, the punctuation after it kept.
            var end = i
            while end < n, !c[end].isWhitespace, c[end] != "/" { end += 1 }
            while end > i, closing.contains(c[end - 1]) { end -= 1 }
            let file = String(c[i..<end])
            guard folders >= (home ? 1 : 2), !file.contains("`"),
                  matches(file, "^[^\\s]+\\.[A-Za-z][A-Za-z0-9]{0,15}$") || matches(file, dotFile) else { return nil }
            return (end, file)
        }
        return nil
    }

    /// The last part of an absolute path ("/private/tmp/…/notes.json",
    /// "~/.claude/settings.json", "/Users/me/Workspace/my-project/"), or nil
    /// for anything else. Read whole, the AI voice stuttered through one for
    /// 40 seconds (2026-12-07). Capitals and ID folders are fine. It must
    /// start at "~/" or a disk folder and have two or more folders before a
    /// file name (one after "~"). Ending in a folder, it must start at "~/"
    /// or a Mac disk folder (`macRoots`) and go three deep. Routes
    /// ("/api/users/export.csv", "/home/settings/billing"), "/plan",
    /// "/tmp/x.json", "/usr/bin/true" and "~/Downloads" stay.
    static func absolutePathLastPart(_ word: String) -> String? {
        guard word.hasPrefix("/") || word.hasPrefix("~/"),
              matches(word, "^[A-Za-z0-9._~@+:/-]+$") else { return nil }
        var parts = word.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        let home = parts.removeFirst() == "~"
        let endsInFolder = parts.last == ""
        if endsInFolder { parts.removeLast() }
        guard let last = parts.popLast(), let top = parts.first,
              !last.isEmpty, parts.allSatisfy({ matches($0, "^[A-Za-z0-9._@+-]+$") }) else { return nil }
        let mac = home || macRoots.contains(top)
        if !endsInFolder, matches(last, fileName) || matches(last, dotFile) {
            guard mac || unixRoots.contains(top) else { return nil }
            return parts.count >= (home ? 1 : 2) ? last : nil
        }
        // Without a closing slash the last part may be a command
        // ("/usr/bin/true"), so it must go one deeper.
        let deep = (home ? 2 : 3) - (endsInFolder ? 1 : 0)
        guard mac || (top == "private" && ["tmp", "var"].contains(parts.dropFirst().first)),
              matches(last, "^[A-Za-z0-9._@+-]+$"), parts.count >= deep else { return nil }
        return last
    }

    /// "vitruvian-slack-mcp" and "web_search" as separate words, and a
    /// lowercase "mcp" spelled out. Only lowercase code-shaped names: an
    /// underscore ("web_search", "q4_K_M"), or three or more dashed
    /// parts. Dashed English of three or more parts may be said with spaces
    /// ("well thought out"), which sounds the same; with a connecting word
    /// ("up-to-date", "state-of-the-art") it stays. "well-known", "Mon-Fri-Sat",
    /// "Q1-Q2-Q3", "COVID-19" and dates stay as written.
    static func words(_ word: String) -> String {
        let english: Set<Substring> = ["to", "of", "the", "and", "a", "in", "on", "by", "for", "or", "at"]
        if matches(word, "^(?=.*[a-z])[A-Za-z0-9]+(?:_[A-Za-z0-9]+)+$")
            || (matches(word, "^(?=.*[a-z])[a-z0-9]+(?:-[a-z0-9]+){2,}$") && !word.split(separator: "-").contains(where: english.contains)) {
            return word.split(whereSeparator: { $0 == "-" || $0 == "_" }).map { acronym(String($0)) }.joined(separator: " ")
        }
        // Dashed words that stay joined still spell their acronyms
        // ("mcp-server", "built-in-mcp").
        if matches(word, "^[a-z0-9]+(?:-[a-z0-9]+)+$") {
            return word.split(separator: "-").map { acronym(String($0)) }.joined(separator: "-")
        }
        return acronym(word)
    }

    /// A model tag's parts as words: "e4b-it-q4_K_M" is "e4b it q4 K M".
    private static func split(_ tag: String) -> String {
        tag.split(whereSeparator: { $0 == "-" || $0 == "_" }).map { say(String($0)) }.joined(separator: " ")
    }

    /// Lowercase acronyms are read as words ("mcp" as "MixP"); capitals are
    /// spelled out.
    private static func acronym(_ word: String) -> String {
        ["mcp", "cli", "sdk", "api"].contains(word) ? word.uppercased() : word
    }

    private static let email = "^[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\\.[A-Za-z0-9-]+)*\\.[A-Za-z]{2,}$"
    private static let fileName = "^[A-Za-z0-9_-]+(?:\\.[A-Za-z0-9_-]+)*\\.[a-z][a-z0-9]{0,15}$"
    private static let dotFile = "^\\.[a-z0-9][a-z0-9._-]*$"

    /// Splits off the brackets, quotes and punctuation around a word.
    private static func peel(_ word: String) -> (String, String, String) {
        let opening: Set<Character> = ["(", "[", "{", "\"", "'", "“", "‘"]
        let closing: Set<Character> = [")", "]", "}", "\"", "'", "”", "’", ",", ".", ";", ":", "!", "?"]
        var core = Substring(word)
        var lead = "", trail = ""
        while let c = core.first, opening.contains(c) { lead.append(c); core = core.dropFirst() }
        var trailing: [Character] = []
        while let c = core.last, closing.contains(c) { trailing.append(c); core = core.dropLast() }
        trail = String(trailing.reversed())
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
