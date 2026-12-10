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
/// left exactly as it is. Email addresses are recognised first and said
/// as a person says them ("greg at example dot com"), never as a package.
///
/// A few marks between words are said too (`sayPhrases`): menu paths and
/// arrows, keyboard shortcuts, "~30", "and/or" and counts like "19/19".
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
        s = sayPhrases(s)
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

    // Found on 2026-12-09 (flagged clips 832, 866 and 734): the AI voice met
    // each of the marks below, lost its place, and babbled until its part's
    // length limit, so the words after it were never said. Said in words,
    // the same replies read through.

    /// Marks between words: menu paths and arrows, keyboard shortcuts, a
    /// leading "...", "~30", "and/or" and counts ("19/19").
    static func sayPhrases(_ text: String) -> String {
        var s = text
        // "if ...Signed.pdf is locked": the name, without the dots. A
        // trailing "..." ("Export as PDF...") and "wait...what" stay.
        s = s.replacingOccurrences(of: "(?<![^\\s(\\[{\"'“‘])(?:\\.{3}|…)(?=[A-Za-z0-9])", with: "", options: .regularExpression)
        // "takes ~30 seconds": about 30.
        s = s.replacingOccurrences(of: "(?<![^\\s(\\[{\"'“‘])~(?=\\d)", with: "about ", options: .regularExpression)
        s = s.replacingOccurrences(of: "\\b([Aa]nd)/or\\b", with: "$1 or", options: .regularExpression)
        // "Atrium -> Settings -> Extensions", "File > Print > Save as PDF":
        // one step, then the next. Only between spaces, and ">" only from a
        // capitalised word to another ("count > 5" and "x->y" stay).
        s = s.replacingOccurrences(of: "\\s+(?:->|→)\\s+", with: ", then ", options: .regularExpression)
        s = s.replacingOccurrences(of: "\\b([A-Z][A-Za-z0-9]*) [>›] (?=[A-Z])", with: "$1, then ", options: .regularExpression)
        // "Shift + Cmd + A" is "Shift Command A"; "Cmd" alone is "Command".
        s = map(s, "(?<![\\w+])(?:(?:Cmd|Command|Shift|Opt|Option|Alt|Ctrl|Control|Fn|⌘|⇧|⌥|⌃)\\s*\\+\\s*)+"
                + "(?:[A-Za-z0-9]|F\\d{1,2}|Esc|Escape|Return|Enter|Space|Tab|Delete)(?![\\w+])") { chord in
            chord.split(separator: "+").map { key in
                let key = key.trimmingCharacters(in: .whitespaces)
                return keyNames[key] ?? key
            }.joined(separator: " ")
        }
        s = s.replacingOccurrences(of: "\\bCmd\\b", with: "Command", options: .regularExpression)
        s = s.replacingOccurrences(of: "\\bCtrl\\b", with: "Control", options: .regularExpression)
        return sayCounts(sayFigures(s))
    }

    // Found on 2026-12-09 (clip 939): number-dense prose came out wrong
    // without any babble. "#6277" was heard as "six two seven six", a
    // different PR; "-34" as "19 is 34"; "51.4s" as "514 seconds"; "94s/107s"
    // lost the 107. Each form below was picked by replaying it on the real
    // model against the alternatives (PR body of the change that added it).

    /// PR and issue numbers, signed figures and seconds, in words.
    static func sayFigures(_ text: String) -> String {
        var s = text
        // "#6277" is "number six two seven seven", digit by digit in words:
        // the one form that said every number in a list of eight right in
        // every replay ("number 6277", "PR 6277" and "sixty-two seventy-seven"
        // each lost or changed some). After "PR" or "issue" that word stands
        // for "number": "PR #6182" is "PR six one eight two". Not inside a
        // word or an HTML entity ("C#7", "&#39;"), and not a colour ("color
        // #333", "#333;", "#000": no issue number starts with 0, and none
        // here has six digits, "#123456"). A bare "#333" may be either; it is
        // said as a number.
        s = map(s, "(?i)(?:\\b(?:PRs?|pull requests?|issues?|tickets?)\\s+)?(?<![\\w&#/])"
                + "(?<!(?:colou?r|background|fill|stroke|border|hex)[:=]?\\s?)#(?!0|[0-9]{3};)[0-9]{1,5}(?!\\w)") { match in
            guard let hash = match.lastIndex(of: "#") else { return match }
            let lead = match[..<hash].trimmingCharacters(in: .whitespaces)
            let digits = match[match.index(after: hash)...].compactMap { $0.wholeNumberValue.map { digitNames[$0] } }
            return (lead.isEmpty ? "number" : lead) + " " + digits.joined(separator: " ")
        }
        // "-34 Go lines" is "minus 34", "+162 lines" "plus 162", "-36%" "minus
        // 36%": a sign starting a figure that ends the sentence or clause or
        // is followed by a word or "%". A command's option ("tail -20
        // app.log", "kill -9 1234", "head -5 notes"), ranges ("5-10"), dates
        // ("2026-12-09") and time zones ("UTC-08:00") stay.
        s = saySigns(s)
        // "94s/107s" is "94 and 107 seconds".
        s = s.replacingOccurrences(of: "(?<![\\w.])(\\d+(?:\\.\\d+)?)s ?/ ?(\\d+(?:\\.\\d+)?)s\\b", with: "$1 and $2 seconds", options: .regularExpression)
        // "51.4s" and "107s" are seconds, "120ms" milliseconds. A whole ten
        // ("the 90s", "1990s", "40s") may be a decade or an age and stays.
        s = s.replacingOccurrences(of: "(?<![\\w.])(\\d+(?:\\.\\d+)?)ms\\b", with: "$1 milliseconds", options: .regularExpression)
        // "iPhone 15s" is a phone.
        s = s.replacingOccurrences(of: "(?<![\\w.])(?<!iPhone )(?<!iPad )(\\d+\\.\\d+|\\d*[1-9])s\\b", with: "$1 seconds", options: .regularExpression)
        return s
    }

    /// Commands whose options are a dash and a number ("tail -20").
    private static let numericOptionCommands: Set<String> = [
        "tail", "head", "kill", "pkill", "killall", "nice", "renice", "ulimit", "ls", "log", "grep", "xargs", "sleep",
    ]

    /// The signs `sayFigures` says: "-34 lines" is "minus 34 lines".
    private static func saySigns(_ text: String) -> String {
        guard text.contains("-") || text.contains("+"),
              let regex = try? NSRegularExpression(pattern: "(?<![\\w.+\\-/])([-+])(?=[0-9]+(?:\\.[0-9]+)?"
                  + "(?:%|[),;:!?]|\\.(?![0-9A-Za-z])|$|\\s+[A-Za-z][A-Za-z']*(?![\\w\\-/]|\\.\\w)))") else { return text }
        var result = text
        for match in regex.matches(in: text, range: NSRange(text.startIndex..., in: text)).reversed() {
            guard let sign = Range(match.range(at: 1), in: text) else { continue }
            let before = text[..<sign.lowerBound]
            let previous = before.dropLast(before.last == " " ? 1 : 0).split(separator: " ").last.map(String.init) ?? ""
            guard before.last != " " || !numericOptionCommands.contains(previous),
                  let range = Range(match.range(at: 1), in: result) else { continue }
            result.replaceSubrange(range, with: text[sign] == "-" ? "minus " : "plus ")
        }
        return result
    }

    private static let digitNames = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"]

    /// How long `text` was as written, for the speech length cap: what
    /// `sayFigures` makes of "#6277" ("number six two seven seven", "PR six
    /// two seven seven") counts as the characters it was. Only digit words
    /// after "number" or "PR" count so; other words count as they are.
    public static func writtenLength(_ text: String) -> Int {
        let digit = "(?:zero|one|two|three|four|five|six|seven|eight|nine)"
        guard let regex = try? NSRegularExpression(
            pattern: "(?i)\\b(?:(number)|PRs?|pull requests?|issues?|tickets?) (\(digit)(?: \(digit))*)\\b") else { return text.count }
        var length = text.count
        for match in regex.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
            guard let spelled = Range(match.range(at: 2), in: text) else { continue }
            let run = text[spelled]
            // "number six two" was "#62": the word and the spaces go, a
            // "#" comes back. After "PR" only the "#" comes back.
            let digits = run.split(separator: " ").count
            var saved = run.count - digits - 1
            if let word = Range(match.range(at: 1), in: text) { saved += text[word].count + 1 }
            length -= saved
        }
        return length
    }

    private static let keyNames: [String: String] = [
        "Cmd": "Command", "⌘": "Command", "Opt": "Option", "⌥": "Option",
        "Ctrl": "Control", "⌃": "Control", "⇧": "Shift",
    ]

    /// "19/19 post-merge checks" is "19 of 19". A pair of equal numbers is
    /// always a count; otherwise only out of five or more and followed by a
    /// plural or a result ("12/40 tests passed"). Dates ("12/04/2026"),
    /// fractions ("1/2 cup", "3/4 done") and "10/2" stay.
    private static func sayCounts(_ text: String) -> String {
        guard text.contains("/"),
              let regex = try? NSRegularExpression(pattern: "(?<![\\w/.#-])(\\d{1,4})/(\\d{1,4})(?![\\w/]|\\.\\d)") else { return text }
        var result = text
        for match in regex.matches(in: text, range: NSRange(text.startIndex..., in: text)).reversed() {
            guard let whole = Range(match.range, in: text), let a = Range(match.range(at: 1), in: text),
                  let b = Range(match.range(at: 2), in: text), let x = Int(text[a]), let y = Int(text[b]) else { continue }
            let after = String(text[whole.upperBound...].prefix(60))
            let counted = x == y || (x < y && y >= 5
                && matches(after, "^\\s+(?:[A-Za-z-]+\\s+)?(?:[a-z-]*[a-z]s|passed|passing|green|failed|done|complete)\\b"))
            guard counted, let range = Range(match.range, in: result) else { continue }
            result.replaceSubrange(range, with: "\(text[a]) of \(text[b])")
        }
        return result
    }

    /// One word, without its brackets and punctuation.
    static func say(_ word: String) -> String {
        // An absolute path is checked first: scratchpad paths run past the
        // length below, and those are the ones the voice stumbles on most.
        if let last = absolutePathLastPart(word) { return say(last) }
        // No name is this long; a long run of symbols is left alone, and no
        // pattern below is ever tried on it.
        guard word.count <= 200 else { return word }
        // "greg@constellationgrc.com" as a person says it: "greg at
        // constellationgrc dot com". Read as written it garbled, and no
        // pattern below ever sees an address.
        if matches(word, email) {
            return word.replacingOccurrences(of: "@", with: " at ")
                .replacingOccurrences(of: ".", with: " dot ")
                .replacingOccurrences(of: "_", with: " underscore ")
        }
        // "~/Downloads": "your Downloads folder". Deeper paths keep the rules below.
        if let folder = captures(word, "^~/([A-Za-z][A-Za-z0-9_-]*)/?$")?.first {
            return "your \(folder) folder"
        }
        // "Abrial_HRS1_Background_Check_UNSIGNED.pdf": the name with spaces.
        // Three or more parts and only the extension's dot, so
        // "claude_desktop_config.before-restore.json" keeps its shape.
        if let parts = captures(word, "^([A-Za-z0-9]+(?:_[A-Za-z0-9]+){2,})(\\.[a-z][a-z0-9]{0,15})$") {
            return parts[0].replacingOccurrences(of: "_", with: " ") + parts[1]
        }
        // "--help" is "help"; a bare "--" is a dash and stays.
        if let flag = captures(word, "^--([A-Za-z][A-Za-z0-9-]*)$")?.first { return words(flag) }
        // "SHA-256" is "SHA 256"; "COVID-19" stays.
        if let parts = captures(word, "^(SHA|AES|RSA|UTF)-(\\d+)$") { return parts[0] + " " + parts[1] }
        // A bundle ID ("dev.vitruvian.remote", "com.apple.Safari") as words.
        // A file ("dev.config.json") and a two-part name ("tools.json") stay.
        if matches(word, "^(?:com|dev|org|io|net|app|ai|co|me)\\.[A-Za-z0-9-]+(?:\\.[A-Za-z0-9-]+)+$"),
           let last = word.split(separator: ".").last, !fileExtensions.contains(String(last)) {
            return word.split(separator: ".").map { words(String($0)) }.joined(separator: " ")
        }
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
        // "VitruvianSoftware/vitruvian-pagerduty-mcp" (a GitHub repository)
        // and "packages/mcp-server" (a folder and a package): the name after
        // the slash said as words, the slash kept. Read as written, the voice
        // lost its place on the name ("PagerDuty MikMick Mick Mick", clip 898;
        // "ERMX Spee Server", clip 939). Only a lowercase code-shaped name
        // after the one slash: "TCP/IP", "read/write", "bun/deno" and
        // "react-router/remix" stay.
        if let parts = captures(word, "^([A-Za-z0-9][A-Za-z0-9.-]*)/([a-z0-9]+(?:[-_][a-z0-9]+)+)$"),
           parts[1].contains(where: \.isLetter) {
            return parts[0] + "/" + words(parts[1])
        }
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
    /// last folder when they end in "/". A folder may hold a space only
    /// before a capitalised word (see `startsFolderWord`). A space after a word with an
    /// extension ends the path, so the words after a file name stay out of
    /// it; a folder like "Node.js Notes" is then cut at "Node.js", which
    /// still reads well. One pass from left to right; each
    /// path start is followed at most `pathLimit` characters, so the work
    /// grows with the text, not its square.
    static func shortenMacPaths(_ text: String) -> String {
        var steps = 0
        return shortenMacPaths(text, steps: &steps)
    }

    /// The same, counting in `steps` each byte the scan looks at, so a test
    /// can hold the work to a fixed multiple of the text, whatever the load.
    static func shortenMacPaths(_ text: String, steps: inout Int) -> String {
        guard text.contains("/") else { return text }
        // Bytes, not characters: every mark the scan looks for is ASCII (or
        // a curly quote's three bytes), and a cut never splits a letter.
        let b = Array(text.utf8)
        var out: [UInt8] = []
        out.reserveCapacity(b.count)
        var i = 0
        while i < b.count {
            if let (end, last) = macPath(b, at: i, steps: &steps) {
                out += last
                i = end
            } else {
                out.append(b[i])
                i += 1
            }
        }
        return String(decoding: out, as: UTF8.self)
    }

    /// How far one path start is followed. Longer paths without spaces are
    /// still said by their file name, word by word (`absolutePathLastPart`).
    static let pathLimit = 2048
    /// In bytes: 80 letters of four bytes each ("日" takes three, "é" two).
    private static let folderLimit = 320
    /// No real path is this deep; a text full of path starts must not have
    /// each one followed the whole `pathLimit`.
    private static let folderCountLimit = 32
    private static let openingBytes: Set<UInt8> = Set("([{\"'<".utf8)
    private static let closingBytes: Set<UInt8> = Set(")]}\"',.;:!?>".utf8)
    private static let slash = UInt8(ascii: "/")
    private static let space = UInt8(ascii: " ")

    private static func isSpace(_ x: UInt8) -> Bool { x == 0x20 || (0x09...0x0D).contains(x) }

    /// The length of the closing mark at `k` (")", ",", "”", "’"), or 0.
    private static func closingAt(_ b: [UInt8], _ k: Int) -> Int {
        if closingBytes.contains(b[k]) { return 1 }
        return k + 2 < b.count && b[k] == 0xE2 && b[k + 1] == 0x80 && (b[k + 2] == 0x9D || b[k + 2] == 0x99) ? 3 : 0
    }

    /// The length of the closing mark ending just before `end`, or 0.
    private static func closingBefore(_ b: [UInt8], _ end: Int, after low: Int) -> Int {
        if end - 1 >= low, closingBytes.contains(b[end - 1]) { return 1 }
        return end - 3 >= low && b[end - 3] == 0xE2 && b[end - 2] == 0x80 && (b[end - 1] == 0x9D || b[end - 1] == 0x99) ? 3 : 0
    }

    /// Whether the word at `k`, after a space, may go on a folder name: it
    /// starts with a capital, a digit or a bracket ("Application Support",
    /// "My Dir (old)"), or a letter without case. A lowercase word is prose
    /// ("…/Dev and then the spec/plan.md"), so the path ends before it and
    /// no word is ever taken into one.
    private static func startsFolderWord(_ b: [UInt8], _ k: Int) -> Bool {
        guard k < b.count else { return false }
        let x = b[k]
        if x >= 0x80 {
            // Not ASCII: a capital ("É") or a letter without case ("日").
            let rest = String(decoding: b[k..<min(b.count, k + 4)], as: UTF8.self)
            guard let letter = rest.unicodeScalars.first, letter != "\u{FFFD}" else { return false }
            return !CharacterSet.lowercaseLetters.contains(letter)
        }
        return (0x41...0x5A).contains(x) || (0x30...0x39).contains(x) || x == UInt8(ascii: "(") || x == UInt8(ascii: "[")
    }

    /// Whether the mark before a space at `end` ends what came before it: a
    /// full stop, comma or closing bracket or double quote. Not an
    /// apostrophe: "Parents’ Files" is one folder, unless the path opened
    /// with a single quote (`quoted`), which the apostrophe then closes.
    private static func endsSentence(_ b: [UInt8], _ end: Int, after low: Int, quoted: Bool) -> Bool {
        let length = closingBefore(b, end, after: low)
        if length == 0 { return false }
        if quoted { return true }
        if length == 3 { return b[end - 1] == 0x9D }
        return b[end - 1] != UInt8(ascii: "'")
    }

    /// Whether a path may start at `start`: the text starts, or a space,
    /// bracket or quote ("(", "“") comes before it.
    private static func opensAt(_ b: [UInt8], _ start: Int) -> Bool {
        if start == 0 || isSpace(b[start - 1]) || openingBytes.contains(b[start - 1]) { return true }
        return start >= 3 && b[start - 3] == 0xE2 && b[start - 2] == 0x80 && (b[start - 1] == 0x9C || b[start - 1] == 0x98)
    }

    /// Whether `b[from..<to]` ends in a file extension (".json"): the scan
    /// asks at every space.
    private static func endsInExtension(_ b: [UInt8], from: Int, to: Int) -> Bool {
        // Closing marks after the name ("a.json’") are not part of it.
        var to = to
        while to > from {
            let length = closingBefore(b, to, after: from)
            if length == 0 { break }
            to -= length
        }
        var k = to - 1
        while k >= from, to - k <= 16, b[k] < 0x80, Character(Unicode.Scalar(b[k])).isLetter || Character(Unicode.Scalar(b[k])).isNumber { k -= 1 }
        return k >= from && k < to - 1 && b[k] == UInt8(ascii: ".") && Character(Unicode.Scalar(b[k + 1])).isLetter
    }

    /// Whether a path ends at `i`: the text ends, a space follows, or
    /// punctuation does and then the text ends or a space follows.
    private static func pathEnds(_ b: [UInt8], at i: Int) -> Bool {
        var k = i
        while k < b.count {
            let length = closingAt(b, k)
            if length == 0 { break }
            k += length
        }
        return k == b.count || isSpace(b[k])
    }

    /// The Mac disk path starting at `start`: where it ends and what to say.
    private static func macPath(_ b: [UInt8], at start: Int, steps: inout Int) -> (Int, [UInt8])? {
        let n = b.count
        let home = b[start] == UInt8(ascii: "~")
        guard b[start] == slash || home, opensAt(b, start) else { return nil }
        var i: Int
        var folders: Int
        if home {
            guard start + 1 < n, b[start + 1] == slash else { return nil }
            i = start + 2
            folders = 0
        } else {
            var j = start + 1
            while j < n, j - start <= 13, (0x41...0x5A).contains(b[j]) || (0x61...0x7A).contains(b[j]) { j += 1 }
            guard j < n, b[j] == slash else { return nil }
            let root = String(decoding: b[(start + 1)..<j], as: UTF8.self)
            guard macRoots.contains(root) || root == "private" else { return nil }
            i = j + 1
            folders = 1
        }
        // A path opened by a single quote is closed by one: there an
        // apostrophe and a space end it ("'/Users/me/My Dir' and …").
        let quoted = start > 0 && (b[start - 1] == UInt8(ascii: "'") || (start >= 3 && b[start - 1] == 0x98 && b[start - 2] == 0x80))
        var lastFolder: ArraySlice<UInt8> = []
        while i < n, i - start <= pathLimit {
            // One folder (or the file name): up to the next "/", unless a
            // space comes first after a file name, a comma or a full stop.
            var j = i
            var spaces = 0
            var found = false
            while j < n, j - i <= folderLimit {
                steps += 1
                let x = b[j]
                if x == slash { found = true; break }
                if x == 0x0A || x == 0x0D || x == 0x09 || x == UInt8(ascii: "`") { break }
                if x == space {
                    if spaces == 5 || j == i || endsSentence(b, j, after: i, quoted: quoted)
                        || endsInExtension(b, from: i, to: j) || !startsFolderWord(b, j + 1) { break }
                    spaces += 1
                }
                j += 1
            }
            if found {
                let name = b[i..<j]
                guard let first = name.first, let final = name.last, first != space, final != space else { return nil }
                folders += 1
                guard folders <= folderCountLimit else { return nil }
                lastFolder = name
                i = j + 1
                // Ending in "/": the last folder, three deep (two after "~").
                // A dot after the slash may start a folder (".config/").
                if pathEnds(b, at: i) {
                    return folders - 1 >= (home ? 1 : 2) ? (i, Array(lastFolder)) : nil
                }
                continue
            }
            // The file name: no spaces in it, the punctuation after it kept.
            var end = i
            while end < n, !isSpace(b[end]), b[end] != slash { end += 1; steps += 1 }
            while end > i {
                let length = closingBefore(b, end, after: i)
                if length == 0 { break }
                end -= length
            }
            let file = String(decoding: b[i..<end], as: UTF8.self)
            guard folders >= (home ? 1 : 2), !file.contains("`"),
                  matches(file, "^[^\\s]+\\.[A-Za-z][A-Za-z0-9]{0,15}$") || matches(file, dotFile) else { return nil }
            return (end, Array(b[i..<end]))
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

    private static let fileExtensions: Set<String> = [
        "json", "yaml", "yml", "md", "txt", "js", "ts", "swift", "py", "plist", "sh", "toml", "lock", "log", "zip", "pdf",
    ]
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
