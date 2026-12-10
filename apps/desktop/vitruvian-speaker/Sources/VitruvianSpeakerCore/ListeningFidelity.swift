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

/// Did a rewrite "for listening" keep the reply's facts and add none?
///
/// A model that drops "PR 6281" or turns "failed" into "passed" is worse
/// than a voice that stumbles over the markdown, so the rewrite is spoken
/// only when this finds nothing wrong (`AnnouncementStylist`). It compares
/// what can be checked without understanding the text:
///
/// - **Numbers.** PR and issue numbers, versions, times, commit-like codes
///   and long numbers must come back exactly. A measurement ("51.4s",
///   "197 s", "2.53 GB") may come back rounded ("about 51 seconds"); a plain
///   count ("20 checks") may not. Numbers said in words count as numbers,
///   and so does a number read out in parts ("nine four nine" is 949,
///   "sixty-three twenty-one" is 6321). "19/20" may be said "19 of 20".
///   A number in the rewrite that no number in the reply explains is made up.
/// - **Names.** A name in the middle of a sentence (Greg, Nest Wifi Pro), a
///   code-shaped name (AnnouncementStylist, sw1, 111b1b28), a file named by a
///   path (by its last part, "the speakable names file" will do) and an
///   email address (by whose it is) must be said; a name the reply never
///   used must not appear.
/// - **Outcomes.** Each kind of outcome word in the reply (not, failed,
///   passed, merged, blocked) must still be there, and none the reply did not
///   use may appear: "the build failed" must not come back as "it passed".
///   One exception: a whole fraction of checks ("19/19 checks", "17 of 17
///   tests") may be said as "passed all 19 checks", unless the reply says
///   anything failed, gives a partial fraction, or says skipped, pending or
///   the like.
///
/// It is deliberately literal: a rewrite it cannot vouch for is read as
/// written, which is today's behaviour, never something worse.
public enum ListeningFidelity {
    public struct Report: Equatable, Sendable {
        /// Facts in the reply the rewrite did not say.
        public var dropped: [String] = []
        /// Facts in the rewrite the reply did not say.
        public var invented: [String] = []
        public var passes: Bool { dropped.isEmpty && invented.isEmpty }

        public init(dropped: [String] = [], invented: [String] = []) {
            self.dropped = dropped
            self.invented = invented
        }

        /// "dropped 2, invented 1", for the log: counts only, never the
        /// reply's words.
        public var summary: String { "dropped \(dropped.count), invented \(invented.count)" }
    }

    public static func check(original: String, rewrite: String) -> Report {
        let o = Facts(original)
        let r = Facts(rewrite)
        var report = Report()

        for n in o.numbers where !n.isOneAsAWord && !r.numbers.contains(where: { n.isSaid(by: $0) }) {
            report.dropped.append(n.text)
        }
        for n in r.numbers where !(o.numbers.contains(where: { $0.isSaid(by: n) }) || n.isOneAsAWord
                                   || (n.isWhole && o.digitRuns.contains(n.digits)) || n.isShorthandExpanded(from: o)) {
            report.invented.append(n.text)
        }
        for d in o.dates where !r.dates.contains(where: { d.matches($0) }) { report.dropped.append(d.text) }
        for d in r.dates where !o.dates.contains(where: { $0.matches(d) }) { report.invented.append(d.text) }

        for name in o.names where !name.isSaid(in: r) { report.dropped.append(name.text) }
        for name in r.names where !Name.styleWords.contains(Facts.squash(name.text)) && !name.isSaid(in: o) {
            report.invented.append(name.text)
        }

        for family in Outcome.allCases {
            let inOriginal = family.firstWord(in: o.lowered)
            let inRewrite = family.firstWord(in: r.lowered)
            if let word = inOriginal, inRewrite == nil { report.dropped.append(word) }
            if let word = inRewrite, inOriginal == nil, !(family == .passed && o.allChecksCounted) {
                report.invented.append(word)
            }
        }
        return report
    }

    // MARK: - Outcomes

    enum Outcome: CaseIterable {
        case negative, failed, passed, merged, blocked

        var pattern: String {
            switch self {
            case .negative: return "\\b(not|no|never|none|nothing|nobody|neither|nor|without|cannot|zero)\\b|n't\\b"
            case .failed: return "\\b(fail|fails|failed|failing|failure|failures|error|errors|broke|broken|crash|crashed|crashes|red)\\b"
            case .passed: return "\\b(pass|passes|passed|passing|green|succeeded|succeeds|success|successful|successfully)\\b"
            case .merged: return "\\b(merged|landed|shipped|released)\\b"
            case .blocked: return "\\b(blocked|stuck)\\b"
            }
        }

        func firstWord(in lowered: String) -> String? {
            guard let range = lowered.range(of: pattern, options: .regularExpression) else { return nil }
            return String(lowered[range])
        }
    }

    // MARK: - What one text says

    struct Facts {
        let lowered: String
        /// The text with every character but letters and digits removed,
        /// lowercased: where a name is looked for.
        let squashed: String
        /// Its words, lowercased, without a plural "s" or a possessive.
        let words: Set<String>
        /// Every run of digits anywhere in the text, inside names too.
        let digitRuns: Set<String>
        var numbers: [Number] = []
        var dates: [DateFact] = []
        var names: [Name] = []

        /// "19/19 post-merge checks", "17 of 17 tests": every check counted,
        /// so "passed all 19 checks" says what the reply did. Only when the
        /// reply says nothing that could mean some did not pass: no failed
        /// word, no partial fraction ("19/20") anywhere, and no word such
        /// as skipped, pending or aborted anywhere. Never "19/19 files".
        var allChecksCounted: Bool {
            guard Outcome.failed.firstWord(in: lowered) == nil else { return false }
            let fraction = "\\b(\\d+)\\s*(?:/|of|out of)\\s*(\\d+)\\b"
            let pairs = Facts.groups(lowered, fraction)
            guard !pairs.isEmpty, pairs.allSatisfy({ $0.count == 2 && $0[0] == $0[1] }) else { return false }
            let hedges = "skip|skips|skipped|skipping|pending|queued|running|ran|run|started|starting|cancel|cancels"
                + "|cancelled|canceled|timed|timeout|flaky|flake|scheduled|left|remaining|retried|retrying|aborted"
                + "|ignored|quarantined|excluded|incomplete|unfinished|progress|disabled|muted|partial|partially"
                + "|waiting|outstanding|unknown|missing|rerun|rerunning"
            guard lowered.range(of: "\\b(?:\(hedges))\\b", options: .regularExpression) == nil else { return false }
            let noun = "(?:checks?|tests?|jobs?|suites?|cases?|specs?)"
            let whole = "\\b(?!0+\\b)(\\d+)\\s*(?:/|of|out of)\\s*\\1\\b(?:\\s+[a-z-]+){0,2}?\\s+\(noun)\\b"
            return lowered.range(of: whole, options: .regularExpression) != nil
        }

        init(_ raw: String) {
            var text = Self.prepare(raw)
            lowered = text.lowercased()
            squashed = Self.squash(text)
            words = Set(Self.wordList(text))
            digitRuns = Set(Self.matches(text, "\\d+"))
            names += Self.takeEmails(&text)
            names += Self.takePaths(&text)
            dates += Self.takeDates(&text)
            names += Self.takeCodeNames(&text)
            numbers = Self.numbers(in: Self.digitsForWords(text))
            names += Self.capitalisedNames(in: Self.withoutTableHeaders(text))
        }

        /// A table's header row names its columns ("Measured Improvement"):
        /// labels a rewrite says in its own words, not facts.
        static func withoutTableHeaders(_ text: String) -> String {
            text.replacingOccurrences(
                of: "(?m)(?:^|(?<=\\s))\\|[^\\n]*?\\|\\s*(?=\\|(?:\\s*:?-{3,}:?\\s*\\|)+)", with: " | ",
                options: .regularExpression)
        }

        /// No code blocks, no link targets or bare links, no inline-code
        /// ticks or emphasis marks: what a listener could be told.
        static func prepare(_ raw: String) -> String {
            var s = raw.replacingOccurrences(of: "```[\\s\\S]*?```", with: " ", options: .regularExpression)
            s = s.replacingOccurrences(of: "\\[([^\\]]+)\\]\\([^)]+\\)", with: "$1", options: .regularExpression)
            s = s.replacingOccurrences(of: "https?://\\S+", with: " ", options: .regularExpression)
            s = s.replacingOccurrences(of: "[`*]", with: "", options: .regularExpression)
            s = s.replacingOccurrences(of: "’", with: "'")
            // "v1.48.5" is the version 1.48.5.
            s = s.replacingOccurrences(of: "(?<![A-Za-z0-9])[vV](?=\\d+\\.\\d)", with: "", options: .regularExpression)
            return s
        }

        static func squash(_ s: String) -> String {
            String(s.lowercased().unicodeScalars.filter { CharacterSet.alphanumerics.contains($0) && $0.isASCII }
                .map(Character.init))
        }

        static func wordList(_ s: String) -> [String] {
            matches(s.lowercased(), "[a-z0-9]+(?:'[a-z]+)?").map(Self.baseWord)
        }

        /// "requests" → "request", "greg's" → "greg".
        static func baseWord(_ w: String) -> String {
            var w = w
            if let apostrophe = w.firstIndex(of: "'") { w = String(w[..<apostrophe]) }
            if w.count > 3, w.hasSuffix("s"), !w.hasSuffix("ss") { w.removeLast() }
            return w
        }

        static func matches(_ s: String, _ pattern: String) -> [String] {
            guard let re = try? NSRegularExpression(pattern: pattern) else { return [] }
            return re.matches(in: s, range: NSRange(s.startIndex..., in: s)).compactMap {
                Range($0.range, in: s).map { String(s[$0]) }
            }
        }

        /// Each match's capture groups.
        static func groups(_ s: String, _ pattern: String) -> [[String]] {
            guard let re = try? NSRegularExpression(pattern: pattern) else { return [] }
            let ns = s as NSString
            return re.matches(in: s, range: NSRange(location: 0, length: ns.length)).map { m in
                (1..<m.numberOfRanges).compactMap { i in
                    m.range(at: i).location == NSNotFound ? nil : ns.substring(with: m.range(at: i))
                }
            }
        }

        /// Takes every match of `pattern` out of `text` (leaving a space) and
        /// hands each to `make`.
        static func take<T>(_ text: inout String, _ pattern: String, _ make: (String) -> T?) -> [T] {
            guard let re = try? NSRegularExpression(pattern: pattern) else { return [] }
            var out: [T] = []
            var result = ""
            var last = text.startIndex
            for m in re.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
                guard let r = Range(m.range, in: text) else { continue }
                guard let made = make(String(text[r])) else { continue }
                out.append(made)
                result += text[last..<r.lowerBound] + " "
                last = r.upperBound
            }
            result += text[last...]
            text = result
            return out
        }

        static func takeEmails(_ text: inout String) -> [Name] {
            take(&text, "[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\\.[A-Za-z0-9-]+)+") { email in
                let local = String(email.prefix(while: { $0 != "@" }))
                return Name(text: email, parts: Name.parts(of: local), isEmail: true)
            }
        }

        static let fileExtensions = "swift|md|json|jsonl|ts|tsx|js|mjs|go|py|rs|kt|kts|yaml|yml|toml|sh|txt|log|wav|pdf|lock|bazel|bzl|html|css|plist|xml|csv|zip|png|jpg|c|h|cc|cpp|rb|sql"

        /// A path, or a file name with a known extension: kept by its last
        /// part's name.
        static func takePaths(_ text: inout String) -> [Name] {
            let segment = "[A-Za-z0-9_.@~+-]"
            let pattern = "(?<![\\w@])(?:/{0,2}\(segment)+(?:/\(segment)+)+/?|\(segment)+\\.(?:\(fileExtensions)))(?![\\w/])"
            return take(&text, pattern) { token in
                let trimmed = token.trimmingCharacters(in: CharacterSet(charactersIn: "/."))
                let pieces = trimmed.split(separator: "/").map(String.init)
                // "and/or", "19/19", "Opus/Sonnet": a slash between words is a
                // list, unless a piece is a file name.
                let isFile = token.range(of: "\\.(\(fileExtensions))$", options: .regularExpression) != nil
                let longest = pieces.map { $0.filter(\.isLetter).count }.max() ?? 0
                guard isFile || (pieces.count >= 2 && longest >= 2 && token.contains(where: { $0 == "/" })
                                 && (token.hasPrefix("/") || pieces.count >= 3 || pieces.contains { $0.contains("-") || $0.contains("_") || $0.contains(".") })) else {
                    return nil
                }
                guard var last = pieces.last else { return nil }
                if let dot = last.range(of: "\\.(\(fileExtensions))$", options: .regularExpression) {
                    last = String(last[..<dot.lowerBound])
                }
                guard !last.isEmpty else { return nil }
                return Name(text: last, parts: Name.parts(of: last))
            }
        }

        static let months = ["january", "february", "march", "april", "may", "june", "july", "august",
                             "september", "october", "november", "december"]

        static func takeDates(_ text: inout String) -> [DateFact] {
            var dates = take(&text, "\\b(\\d{4})-(\\d{2})-(\\d{2})\\b") { iso -> DateFact? in
                let p = iso.split(separator: "-").compactMap { Int($0) }
                guard p.count == 3, (1...12).contains(p[1]), (1...31).contains(p[2]) else { return nil }
                return DateFact(text: iso, year: p[0], month: p[1], day: p[2])
            }
            // "December 9", "Dec 9th, 2026", "21 December", "the 21st of Dec".
            let month = "(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\\.?"
            let day = "\\d{1,2}(?:st|nd|rd|th)?"
            let pattern = "(?i)\\b(?:\(month)\\s+\(day)|\(day)\\s+(?:of\\s+)?\(month))(?:,?\\s+\\d{4})?\\b"
            dates += take(&text, pattern) { said in
                let parts = matches(said.lowercased(), "[a-z]+|\\d+").filter { $0 != "of" && !["st", "nd", "rd", "th"].contains($0) }
                guard let name = parts.first(where: { $0.first?.isLetter == true }),
                      let index = months.firstIndex(where: { $0.hasPrefix(String(name.prefix(3))) }),
                      name.count == 3 || name == "sept" || months[index].hasPrefix(name) else { return nil }
                let numbers = parts.compactMap { Int($0) }
                guard let day = numbers.first(where: { $0 <= 31 }) else { return nil }
                return DateFact(text: said, year: numbers.first(where: { $0 > 31 }), month: index + 1, day: day)
            }
            return dates
        }

        /// Words that are written the way code is: camelCase, letters and
        /// digits together, underscores, or dashes between parts that hold
        /// a digit (2026-GBL-48449). "3-hour" is a number and a word.
        static func takeCodeNames(_ text: inout String) -> [Name] {
            take(&text, "(?<![\\w@.-])[A-Za-z0-9][A-Za-z0-9_.@+-]*[A-Za-z0-9](?![\\w@-])") { token in
                guard isCodeShaped(token) else { return nil }
                return Name(text: token, parts: Name.parts(of: token))
            }
        }

        static func isCodeShaped(_ token: String) -> Bool {
            let letters = token.contains(where: \.isLetter)
            let digits = token.contains(where: \.isNumber)
            // A number with its unit or an ordinal stays a number.
            if token.range(of: "^\\d+(?:\\.\\d+)?(?:\(Number.unitPattern)|st|nd|rd|th)$", options: [.regularExpression, .caseInsensitive]) != nil {
                return false
            }
            if token.contains("_") && letters { return true }
            if token.contains("@") || (token.contains(".") && letters && digits) { return true }
            if token.contains("-") {
                let parts = token.split(separator: "-")
                // "3-hour", "5-minute", "3-pack": a number said with a word.
                if parts.count == 2, parts[0].allSatisfy(\.isNumber), parts[1].allSatisfy(\.isLetter) { return false }
                return letters && digits
            }
            if token.contains(".") { return false }
            if letters && digits { return true }
            // Inner capitals: AnnouncementStylist, iPhone. Not ALLCAPS or Title.
            let chars = Array(token)
            for i in 1..<max(chars.count, 1) where chars[i].isUppercase && chars[i - 1].isLowercase { return true }
            return false
        }

        /// Numbers said in words ("twenty-one", "three hundred", "six")
        /// written as digits, each marked so the words are what is reported.
        static func digitsForWords(_ text: String) -> String {
            // "and" joins only after a scale word ("three hundred and five");
            // "two and three" is two numbers.
            let scaleAnd = "(?<=(?:hundred|thousand|million)[\\s-]{1,3})and"
            // "two three-hour runs": "three" belongs to "three-hour", so it
            // does not join "two" (that would be 23).
            let ownWord = "(?!-(?!(?:\(NumberWords.wordPattern))\\b)[a-z])"
            let pattern = "(?i)\\b(?:\(NumberWords.wordPattern))(?:[\\s-]+(?:(?:\(NumberWords.wordPattern))\\b\(ownWord)|\(scaleAnd)(?=[\\s-]+(?:\(NumberWords.wordPattern)))))*\\b"
            guard let re = try? NSRegularExpression(pattern: pattern) else { return text }
            var result = ""
            var last = text.startIndex
            for m in re.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
                guard let r = Range(m.range, in: text), let value = NumberWords.value(of: String(text[r])) else { continue }
                result += text[last..<r.lowerBound]
                result += "\u{1}\(String(text[r]).replacingOccurrences(of: " ", with: "\u{2}"))\u{3}\(NumberWords.format(value))"
                last = r.upperBound
            }
            result += text[last...]
            return result
        }

        static func numbers(in text: String) -> [Number] {
            // An optional word form (\u{1}words\u{3}), a sign, the digits, a unit.
            let pattern = "(?:\u{1}([^\u{3}]*)\u{3})?([#$]?)(?<![A-Za-z0-9.])(\\d+(?:[.,:]\\d+)*)(?:\\s+(million|billion|thousand))?(%|\\s?(?:\(Number.unitPattern))\\b)?"
            guard let re = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) else { return [] }
            let ns = text as NSString
            var out: [Number] = []
            for m in re.matches(in: text, range: NSRange(location: 0, length: ns.length)) {
                func group(_ i: Int) -> String? {
                    let r = m.range(at: i)
                    return r.location == NSNotFound ? nil : ns.substring(with: r)
                }
                guard let digits = group(3) else { continue }
                let before = ns.substring(to: m.range.location).suffix(24).lowercased()
                let words = group(1).map { $0.replacingOccurrences(of: "\u{2}", with: " ") }
                if let n = Number(digits: digits, sign: group(2) ?? "", scale: group(4), unit: group(5),
                                  before: String(before), words: words) {
                    out.append(n)
                }
            }
            return out
        }

        static let commonCapitalised: Set<String> = [
            "i", "im", "ive", "ill", "id", "ok", "okay", "yes", "no", "note", "next", "problem", "fix", "done",
            "before", "after", "status", "the", "a", "an", "and", "or", "but", "so", "if", "then", "also",
            "am", "pm", "utc", "pst", "pt", "gb", "mb", "kb", "tb", "gbps", "mbps", "ms", "hz", "khz",
            "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
            "january", "february", "march", "april", "may", "june", "july", "august", "september", "october",
            "november", "december", "mac", "macos", "today", "tonight", "tomorrow", "yesterday",
        ]

        /// Capitalised words that do not start a sentence, a line or a table
        /// cell: names (Greg, Lake Office, Nest Wifi Pro) and acronyms (CI,
        /// VLAN).
        static func capitalisedNames(in text: String) -> [Name] {
            guard let re = try? NSRegularExpression(pattern: "[A-Za-z]+(?:'[A-Za-z]+)?") else { return [] }
            let ns = text as NSString
            var out: [Name] = []
            for m in re.matches(in: text, range: NSRange(location: 0, length: ns.length)) {
                let word = ns.substring(with: m.range)
                guard let first = word.first, first.isUppercase else { continue }
                let base = word.replacingOccurrences(of: "'s$", with: "", options: .regularExpression)
                // "CC'ing", "OK'd": a verb made of an abbreviation, not a name.
                guard !base.contains("'"), base.count >= 2, !commonCapitalised.contains(squash(base)) else { continue }
                // What comes before it, skipping spaces and opening marks.
                var i = m.range.location - 1
                var startsSentence = true
                while i >= 0 {
                    let c = Character(UnicodeScalar(ns.character(at: i)) ?? " ")
                    if c == " " || c == "\t" || c == "\"" || c == "(" || c == "'" || c == "-" || c == "\u{3}" { i -= 1; continue }
                    startsSentence = ".!?:;|\n•>#".contains(c) || c == "\u{1}"
                    break
                }
                if startsSentence { continue }
                out.append(Name(text: base, parts: [base]))
            }
            return out
        }
    }

    // MARK: - Numbers

    struct Number {
        static let unitPattern = "s|ms|sec|secs|seconds?|mins?|minutes?|h|hr|hrs|hours?|days?|weeks?|x|k|gb|mb|kb|tb|gib|mib|gbps|mbps|percent|bytes?|gigabytes?|megabytes?|kilobytes?|terabytes?|milliseconds?|times"

        /// As written, for a report.
        let text: String
        /// The digits alone (no "#", commas or "$").
        let digits: String
        let value: Double
        /// Must come back exactly: an identifier, version, time or long number.
        let exact: Bool
        /// A measurement that may come back rounded.
        let roundable: Bool
        let isWhole: Bool
        /// Said in words ("one", "twenty-one").
        let fromWords: Bool

        init?(digits raw: String, sign: String, scale: String?, unit: String?, before: String, words: String?) {
            let plain = raw.replacingOccurrences(of: ",", with: "")
            let dots = plain.filter { $0 == "." }.count
            let isTime = plain.contains(":")
            var value = Double(plain) ?? Double(plain.split(separator: ":").first ?? "") ?? 0
            switch scale?.lowercased() {
            case "thousand": value *= 1_000
            case "million": value *= 1_000_000
            case "billion": value *= 1_000_000_000
            default: break
            }
            guard dots <= 1 || !isTime else { return nil }
            self.digits = plain
            self.value = value
            self.fromWords = words != nil
            self.text = words ?? (sign == "#" ? plain : raw)
            self.isWhole = dots == 0 && !isTime && scale == nil
            let named = before.range(of: "(?:\\bprs?|\\bissues?|pull requests?|\\bruns?|\\bversion|\\bv|\\bport|\\bcase|\\bid)\\s*$",
                                     options: .regularExpression) != nil
            let longNumber = isWhole && plain.count >= 4 && !raw.contains(",")
            self.exact = sign == "#" || isTime || dots >= 2 || named || (longNumber && words == nil)
            let hasUnit = unit != nil || sign == "$" || scale != nil
            self.roundable = !exact && (dots == 1 || value >= 100 || hasUnit)
        }

        /// "192.168.86.26" in the rewrite for the reply's "192.168.86.1, .26":
        /// the same address, written out.
        func isShorthandExpanded(from facts: Facts) -> Bool {
            guard exact, let dot = digits.lastIndex(of: "."), digits.filter({ $0 == "." }).count >= 2 else { return false }
            let prefix = String(digits[...dot]), last = String(digits[digits.index(after: dot)...])
            return facts.digitRuns.contains(last) && facts.numbers.contains { $0.digits.hasPrefix(prefix) }
        }

        /// "one" as a word is as often "one of them" as a count.
        var isOneAsAWord: Bool { fromWords && value == 1 }

        /// True when `other`, a number in the rewrite, says this one.
        func isSaid(by other: Number) -> Bool {
            if exact { return other.digits == digits || (other.isWhole && isWhole && other.value == value) }
            if other.value == value { return true }
            guard roundable, value != 0 else { return false }
            return Self.roundings(of: value).contains { abs($0 - other.value) < 1e-9 }
        }

        /// Every way a listener might hear `v` rounded.
        static func roundings(of v: Double) -> [Double] {
            var out = [v.rounded(), v.rounded(.down), v.rounded(.up), (v * 10).rounded() / 10]
            for sig in 1...3 {
                let magnitude = pow(10, floor(log10(abs(v))) - Double(sig - 1))
                out.append((v / magnitude).rounded() * magnitude)
            }
            for step in [5.0, 10, 50, 100, 1000] where abs(v) >= step {
                out.append((v / step).rounded() * step)
            }
            return out
        }
    }

    struct DateFact {
        let text: String
        let year: Int?
        let month: Int
        let day: Int

        func matches(_ other: DateFact) -> Bool {
            guard month == other.month, day == other.day else { return false }
            if let a = year, let b = other.year { return a == b }
            return true
        }
    }

    // MARK: - Names

    struct Name {
        let text: String
        /// Its words: "AnnouncementStylist" → announcement, stylist.
        let parts: [String]
        var isEmail = false

        static func parts(of token: String) -> [String] {
            var spaced = token.replacingOccurrences(of: "([a-z])([A-Z])", with: "$1 $2", options: .regularExpression)
            spaced = spaced.replacingOccurrences(of: "[^A-Za-z0-9]+", with: " ", options: .regularExpression)
            return spaced.split(separator: " ").map { $0.lowercased() }.filter { !$0.isEmpty }
        }

        /// Words the style itself says ("PR 6277" for "#6277"): never made up.
        static let styleWords: Set<String> = ["pr", "prs", "issue", "issues"]

        static let aliases: [String: [String]] = [
            "pr": ["pullrequest"], "prs": ["pullrequest"], "ci": ["continuousintegration", "check"],
            "cmd": ["command"], "ctrl": ["control"], "opt": ["option"], "alt": ["option"], "esc": ["escape"],
            "command": ["cmd"], "control": ["ctrl"], "option": ["opt", "alt"],
        ]

        /// Is this name said somewhere in `facts`?
        func isSaid(in facts: Facts) -> Bool {
            let whole = Facts.squash(text)
            guard !whole.isEmpty else { return true }
            if whole.count <= 3 {
                let singular = whole.count == 3 && whole.hasSuffix("s") ? String(whole.dropLast()) : whole
                if facts.words.contains(whole) || facts.words.contains(singular) { return true }
            } else if facts.squashed.contains(whole) || facts.squashed.contains(Facts.baseWord(whole)) {
                return true
            }
            if let alias = Self.aliases[whole],
               alias.contains(where: { $0.count <= 3 ? facts.words.contains($0) : facts.squashed.contains($0) }) {
                return true
            }
            // A code name or path: at least half of its words.
            let wordy = parts.filter { $0.count >= 2 }
            guard wordy.count >= 2 || isEmail else { return false }
            let said = wordy.filter { facts.squashed.contains($0) }.count
            return isEmail ? said >= 1 : said * 2 >= wordy.count
        }
    }

    // MARK: - Numbers in words

    enum NumberWords {
        static let ones = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
                           "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen",
                           "eighteen", "nineteen"]
        static let tens = ["twenty": 20, "thirty": 30, "forty": 40, "fifty": 50, "sixty": 60, "seventy": 70,
                           "eighty": 80, "ninety": 90]
        static let scales = ["hundred": 100, "thousand": 1_000, "million": 1_000_000]
        static var wordPattern: String { (ones + Array(tens.keys) + Array(scales.keys)).joined(separator: "|") }

        /// "twenty-one" → 21, "three hundred and five" → 305, "nine four
        /// nine" → 949; nil for a lone scale word ("hundred").
        static func value(of phrase: String) -> Double? {
            let words = phrase.lowercased().split(whereSeparator: { $0 == " " || $0 == "-" }).map(String.init)
                .filter { $0 != "and" }
            if let read = readInParts(words) { return read }
            var total = 0.0, current = 0.0
            var sawNumber = false
            for w in words {
                if let i = ones.firstIndex(of: w) { current += Double(i); sawNumber = true }
                else if let t = tens[w] { current += Double(t); sawNumber = true }
                else if w == "hundred" { current = max(current, 1) * 100 }
                else if let s = scales[w] { total += max(current, 1) * Double(s); current = 0 }
            }
            return sawNumber ? total + current : nil
        }

        /// A number read out in parts, the way a PR number is said: "nine
        /// four nine" → 949, "sixty-three twenty-one" → 6321. Each part is
        /// under a hundred, and a new part starts where the words could not
        /// go on as one number (a digit after a digit, a tens word after
        /// anything). Nil for one part, or with a scale word ("hundred").
        static func readInParts(_ words: [String]) -> Double? {
            guard words.count >= 2, !words.contains(where: { scales[$0] != nil }) else { return nil }
            var parts: [Int] = []
            var openTens = false
            for w in words {
                if let i = ones.firstIndex(of: w) {
                    if openTens, (1...9).contains(i), let last = parts.last {
                        parts[parts.count - 1] = last + i
                    } else {
                        parts.append(i)
                    }
                    openTens = false
                } else if let t = tens[w] {
                    parts.append(t)
                    openTens = true
                } else {
                    return nil
                }
            }
            guard parts.count >= 2 else { return nil }
            return Double(parts.map(String.init).joined())
        }

        static func format(_ v: Double) -> String {
            v == v.rounded() ? String(Int(v)) : String(v)
        }
    }
}
