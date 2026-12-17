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

/// The last step before any voice speaks: machine strings an agent's reply
/// kept as written, said in a form a voice reads right. Found on 2026-12-14
/// (flagged clips 1530 and 1582): the AI voice met a 64-character key
/// fingerprint and read hex for 13 s until its length limit, every time;
/// "REMOTE_SIGNING_KEYSTORE_PASSWORD" looped "Remote Remote Lee Lee" and
/// stalled; "apps/embedded/tinkerglass" became "Leah God's" after a 6 s gap;
/// "2026-12-14T20:39:20Z" came out "2026 12 1 1". "Written for listening"
/// does not help: its instructions keep codes, IDs and versions exactly as
/// written, and its fact check (`ListeningFidelity`) needs them, so this runs
/// after that check, on the text as cleaned for speech, for every style.
///
/// Each form was picked by replaying the alternatives on the AI voice
/// (Qwen3-TTS, a scratch server) and transcribing what it said:
///
/// - **Hex codes.** 13 characters or more (a full commit, a fingerprint, a
///   digest): "a 64-character code starting D 5 F C and ending 6 6 7 4",
///   said right in 6 of 6 replays; as written, 0 of 3 finished. A short
///   commit hash (7 to 12): every character, in capitals ("B 4 6 1 E 9 A 6"),
///   6 of 6; as written "ccec4240" was "CCC 4240" in 3 of 3, and a lowercase
///   "a" alone was dropped or heard as "0". A code must have two digits and
///   a letter, in one case: "facade", "face2face" and "11301992" stay.
/// - **UUIDs**, joined or already split by `SpeakableNames`: "an ID
///   starting … and ending …".
/// - **ISO timestamps**: "December 14, 2026 at 20:39 UTC", the seconds left
///   out. A bare date ("2026-12-14") stays.
/// - **Constant names** (SCREAMING_SNAKE_CASE) as words, lowercase but for
///   acronyms: "remote signing keystore password", "AWS access key ID".
/// - **Release tags**: "tinkerglass-v0.3.3" is "tinkerglass version 0.3.3".
/// - **Paths in a repository** by their last part ("tinkerglass",
///   "upstream-sync.md", a Bazel target's "vitruvian-speaker publish"), only
///   when unmistakably a path: a known top folder, a "//" label, a dot folder
///   beside a plain one, or a file with a code or document extension under
///   lowercase folders. A git ref keeps its remote ("origin main"). Lists
///   ("dev/test", "red/green/blue", "bun/deno/node.js") stay.
///
/// - **Comparisons with a value** (found 2026-12-15, flagged clips 1679 and
///   1697): ">= version 0.28 / >= 0.7" set off babble that ran to the part's
///   length limit in both takes, and in 2 of 3 replays of the part and 3 of
///   3 of the phrase alone. "at least version 0.28 or at least 0.7": 5 of 5
///   replays of the part and 6 of 6 of the phrase right. `>=` and `≥` are
///   "at least", `<=` and `≤` "at most", `>` "greater than" and `<` "less
///   than", only before a number ("File > Export" stays); the voice said
///   `<` and `>` right, but the listen-back check, which drops symbols,
///   failed every replay of them. `!=` is "is not" and `==` "equals",
///   between two words: as written they came out "dictru" and
///   "statistic true equaled" (3 of 3 right in words).
/// - **A bare sign on a plain number, or right after a name** (found
///   2026-12-16): "<5%", ">90%", "<50 ms", "count<10", "x<=5", "p<0.05"
///   were left as written, and the voice skipped the sign in some takes,
///   saying the opposite ("Latency is now 50 milliseconds"). Now "less
///   than 5%", "count less than 10", "x at most 5"; a sign before a
///   negative number too ("x > -5", "x<=-5"). `sayTightComparisons` says
///   what is still left as written, and why.
/// - **A spaced slash between versions** is "or": "0.28 / 0.7" was "0.28
///   divided by 0.7" in 3 of 3 replays. Only after a version and before one
///   or a comparison; "8 / 10", "19/19" and "8 GB / 16 GB" stay.
/// - **A version with a plus**: "v0.28+'s" is "v0.28 or later's" (3 of 3;
///   as written, "v 0.28 plus s"). Only a dotted or "v" version: "Node 18+",
///   "C++" and "A+" stay.
/// - **An API route** ("/api/v1/preauthkey") by its last part, as a path
///   (3 of 3; as written it passed, with a stray "slash" or "dash").
///
/// File names were measured and left: "configmap-key-exporter.yaml" was read
/// well; "lib.rs" came out "liber" and "db.sqlite.pre-0.28.bak" garbled, but
/// saying the dots ("lib dot rs") fixed only the short one, and a rule for
/// every file name would change far more than it fixed.
///
/// camelCase is left alone: the voice read "cleanForSpeech" and
/// "MacTestSupport" as well as their words in every replay. Anything else,
/// which is almost all writing, is left exactly as it is; a missed hash is
/// better than a changed word.
public enum SayableStrings {
    public static func rewrite(_ text: String) -> String {
        guard !text.isEmpty else { return text }
        let s = sayComparisons(sayUUIDs(text))
        guard let regex = try? NSRegularExpression(pattern: "\\S+") else { return s }
        let ns = s as NSString
        // Gaps and words, in order, so a word can fix the article before it.
        var pieces: [String] = []
        var last = 0
        var previous: (index: Int, lead: String, core: String, trail: String)?
        for match in regex.matches(in: s, range: NSRange(location: 0, length: ns.length)) {
            pieces.append(ns.substring(with: NSRange(location: last, length: match.range.location - last)))
            let word = ns.substring(with: match.range)
            let (lead, core, trail) = peel(word)
            var said = core.isEmpty ? nil : say(core, after: previous?.trail.isEmpty == true ? previous!.core.lowercased() : "")
            // "a" or "an" before "an 18-character code": one article, the
            // one that fits the number.
            if let phrase = said, let before = previous, before.trail.isEmpty, lead.isEmpty,
               ["a", "an"].contains(before.core.lowercased()),
               let space = phrase.firstIndex(of: " "), ["a", "an"].contains(String(phrase[..<space])) {
                var article = String(phrase[..<space])
                if before.core.first?.isUppercase == true { article = article.prefix(1).uppercased() + article.dropFirst() }
                pieces[before.index] = before.lead + article + before.trail
                said = String(phrase[phrase.index(after: space)...])
            }
            pieces.append(said.map { lead + $0 + trail } ?? word)
            previous = (pieces.count - 1, lead, core, trail)
            last = match.range.location + match.range.length
        }
        pieces.append(ns.substring(from: last))
        return pieces.joined()
    }

    /// How long `text` was as written, for the speech length cap: a short
    /// hash said letter by letter ("B 4 6 1 E 9 A 6") counts as the
    /// characters it was, on top of `SpeakableNames.writtenLength`.
    public static func writtenLength(_ text: String) -> Int {
        var length = SpeakableNames.writtenLength(text)
        guard let regex = try? NSRegularExpression(pattern: "(?<![\\w])(?:[0-9A-F] ){6,11}[0-9A-F](?![\\w])") else { return length }
        for match in regex.matches(in: text, range: NSRange(location: 0, length: (text as NSString).length)) {
            length -= match.range.length / 2
        }
        return length
    }

    /// One word, without its brackets and punctuation; nil to leave it.
    static func say(_ word: String, after previous: String) -> String? {
        // No name is this long: a long run of symbols is left before any
        // pattern is tried on it.
        guard word.utf8.count <= 512 else { return nil }
        return timestamp(word) ?? hexCode(word, after: previous) ?? releaseTag(word) ?? constantName(word)
            ?? versionOrLater(word, after: previous) ?? apiRoute(word) ?? pathLastPart(word)
    }

    // MARK: Hex codes

    /// The words before a code that already say what it is: no "a … code".
    static let codeNouns: Set<String> = [
        "commit", "commits", "sha", "sha1", "sha256", "sha512", "md5", "hash", "digest", "fingerprint", "checksum",
        "id", "key", "token", "revision", "rev", "signature", "nonce", "tag",
    ]

    static func hexCode(_ word: String, after previous: String) -> String? {
        let count = word.count
        guard count >= 7 else { return nil }
        let lower = word.allSatisfy { ("0"..."9").contains($0) || ("a"..."f").contains($0) }
        let upper = word.allSatisfy { ("0"..."9").contains($0) || ("A"..."F").contains($0) }
        guard lower || upper, word.filter(\.isNumber).count >= 2, word.contains(where: \.isLetter) else { return nil }
        if count <= 12 { return spelled(Substring(word)) }
        let ends = "starting \(spelled(word.prefix(4))) and ending \(spelled(word.suffix(4)))"
        if codeNouns.contains(previous) { return ends }
        if previous == "the" { return "\(count)-character code \(ends)" }
        return "\(article(for: count)) \(count)-character code \(ends)"
    }

    /// "an 18", "an 80", "a 64".
    static func article(for number: Int) -> String {
        let digits = String(number)
        return digits.hasPrefix("8") || number == 11 || number == 18 ? "an" : "a"
    }

    /// "b461" as "B 4 6 1".
    static func spelled(_ s: Substring) -> String {
        s.uppercased().map(String.init).joined(separator: " ")
    }

    /// A UUID, with dashes or with the spaces `SpeakableNames` leaves
    /// between its parts: "an ID starting … and ending …", or after "the
    /// UUID" just "starting … and ending …". Not one inside a path or a file
    /// name ("…/<uuid>/…", "<uuid>.json"): that is the path's to say.
    static func sayUUIDs(_ text: String) -> String {
        let hex = "[0-9a-f]"
        let pattern = "(?:\\b(uuid|guid|id|a|an|the)( +))?"
            + "(?<![0-9A-Za-z_./-])(\(hex){8})([- ])\(hex){4}\\4\(hex){4}\\4\(hex){4}\\4\(hex){8}(\(hex){4})"
            + "(?![0-9A-Za-z_/-]|\\.\\w)"
        guard text.count >= 36, let regex = try? NSRegularExpression(pattern: pattern, options: .caseInsensitive) else { return text }
        let ns = text as NSString
        var result = text
        for match in regex.matches(in: text, range: NSRange(location: 0, length: ns.length)).reversed() {
            guard let range = Range(match.range, in: result) else { continue }
            let ends = "starting \(spelled(ns.substring(with: match.range(at: 3)).prefix(4))) "
                + "and ending \(spelled(Substring(ns.substring(with: match.range(at: 5)))))"
            var said = "an ID " + ends
            if match.range(at: 1).location != NSNotFound {
                let word = ns.substring(with: match.range(at: 1))
                let gap = ns.substring(with: match.range(at: 2))
                switch word.lowercased() {
                case "the": said = word + gap + "ID " + ends
                case "a", "an": said = (word.first!.isUppercase ? "An" : "an") + gap + "ID " + ends
                default: said = word + gap + ends
                }
            }
            result.replaceSubrange(range, with: said)
        }
        return result
    }

    // MARK: Comparisons

    /// What each comparison is said as.
    static let comparisons: [String: String] = [
        ">=": "at least", "≥": "at least", "<=": "at most", "≤": "at most", ">": "greater than", "<": "less than",
        "!=": "is not", "!==": "is not", "==": "equals", "===": "equals",
    ]

    /// A value a comparison is made with: a number or a version, or
    /// "version" and one, or a negative number ("-5", or "minus 5" as
    /// `SpeakableNames` says it first).
    private static let value = "(?:(?:version[ \\t]+|v)?[0-9]|(?:-|minus[ \\t]+)[0-9])"
    /// A number that may be a version: two numbers or more with dots, or
    /// "v" and a number.
    private static let version = "(?:v?[0-9]+(?:\\.[0-9]+)+|v[0-9]+)"
    /// One that must be: "v" and a number, or three numbers with dots
    /// ("9.5" may be a rating).
    private static let plainVersion = "(?:v[0-9]+(?:\\.[0-9]+)*|[0-9]+(?:\\.[0-9]+){2,})"

    /// Comparisons, and a spaced slash between versions, in words:
    /// ">= version 0.28 / >= 0.7" as "at least version 0.28 or at least 0.7".
    static func sayComparisons(_ text: String) -> String {
        // A quick look first, over the bytes: most text has none of these.
        // ("≥" and "≤" are E2 89 A5 and E2 89 A4.)
        guard text.utf8.contains(where: { $0 == 0x3C || $0 == 0x3E || $0 == 0x3D || $0 == 0x2F || $0 == 0xE2 }) else {
            return text
        }
        var s = text
        // A spaced slash before a comparison: "0.28 / >= 0.7".
        s = replace(s, "(?<![^\\s(])(\(version)|[0-9]+)[ \\t]+/[ \\t]+(?=(?:>=|<=|≥|≤|>|<)[ \\t]*\(value))") {
            $0[1] + " or "
        }
        // Between two versions, when they are plainly versions: "v1.2 /
        // v1.3", "1.2.3 / 1.2.4", or after "version" ("versions 0.28 /
        // 0.7"). "9.5 / 10.0" may be a rating, and stays.
        let next = "(?=(?:version[ \\t]+)?\(version)(?![0-9A-Za-z]))"
        s = replace(s, "(?<![^\\s(])(\(plainVersion))[ \\t]+/[ \\t]+\(next)") { $0[1] + " or " }
        s = replace(s, "(?i)(?<=\\bversions?[ \\t])(\(version))[ \\t]+/[ \\t]+\(next)") { $0[1] + " or " }
        // Between two values, spaced: "size <= 64", "status != 0".
        s = replace(s, "(?<=\\S)[ \\t]+(>=|<=|≥|≤|>|<)[ \\t]+(?=\(value))") { " " + comparisons[$0[1]]! + " " }
        s = replace(s, "(?<=\\S)[ \\t]+(!==|!=|===|==)[ \\t]+(?=[^\\s=!<>])") { " " + comparisons[$0[1]]! + " " }
        // On a value: ">=0.28", "<1.0". A bare "<" or ">" only on a version:
        // "<3" is a heart.
        s = replace(s, "(?<![^\\s(])(>=|<=|≥|≤)(?=\(value))") { comparisons[$0[1]]! + " " }
        s = replace(s, "(?<![^\\s(])(>|<)(?=\(version)(?![0-9A-Za-z]))") { comparisons[$0[1]]! + " " }
        return sayTightComparisons(s)
    }

    /// A plain number a sign is on: "5", "0.05", "1,200", "250ms", "5%".
    /// Not one that goes on into a word, an address, a path, a range, a
    /// time, a file name or a tag ("123abc@x", "5-10", "12:30", "1.txt",
    /// "3>"), or a list closed by a ">" on no number ("3, 4>": a template;
    /// "5, y>3" is two comparisons).
    private static let plainNumber = "(?:[0-9]+(?:[.,][0-9]+)*|\\.[0-9]+)"
        + "(?:%|ms|µs|us|ns|s|secs?|mins?|m|hrs?|h|d|[kKMGB]|[KMGT]i?B|kB|x|px|fps|rps|qps)?"
        + "(?![\\w@<>/\\\\-]|[.:]\\w|[ \\t]*(?:,[ \\t]*[\\w:.]+[ \\t]*)*>(?![ \\t]*(?:-|minus[ \\t]+)?\\.?[0-9]))"

    /// A bare "<" or ">" (after a space, a bracket, a quote or a colon), or
    /// any sign right after a name; then a minus, if any; on a plain number.
    private static let tightSign = try! NSRegularExpression(
        pattern: "(?:(?<![^\\s(\\[\"“'‘:])(<|>)|(?<=[A-Za-z_)\\]])(<=|>=|≤|≥|<|>))"
            + "((?:-|minus[ \\t]+)?)(?=\(plainNumber))")

    /// A unit after a space that makes "<3" a number, not a heart.
    private static let heartUnit = try! NSRegularExpression(
        pattern: "^[ \\t]*(?:%|percent|ms|milliseconds?|s|secs?|seconds?|mins?|minutes?|h|hrs?|hours?|days?|weeks?"
            + "|[KMGT]i?B|kB|x|times)(?!\\w)", options: .caseInsensitive)

    /// A bare "<" or ">" on a plain number ("<5%", ">90%", "<50 ms") and a
    /// sign right after a name ("count<10", "x<=5", "p<0.05"), found
    /// 2026-12-16: the voice said these in some takes and left them out in
    /// others, which said the opposite ("Latency is now 50 milliseconds" for
    /// "<50 ms"). In words, the voice always says them. Left as written:
    /// "<3" alone (a heart; "<3 seconds" and "<3%" are numbers); a sign
    /// after a number ("2>1", "10<20": a redirect as often as a comparison)
    /// or inside a run of signs ("<<", "->", "=>", "<-", "<=>", "~>"); a word
    /// with another sign or "@" (a tag, a template, an address, a version
    /// range: "<td>5</td>", "Array<3>", "requests>=2.28,<3"), which also
    /// keeps a second clean from saying what the first left; a "<" before a
    /// negative number ("x<-5" is R's arrow); and a ">" starting a line, a
    /// markdown quote. Code in inline backticks is said too: the cleaner
    /// has taken the backticks off by now, and "count<10" is a comparison
    /// wherever it is written.
    static func sayTightComparisons(_ text: String) -> String {
        guard text.utf8.contains(where: { $0 == 0x3C || $0 == 0x3E || $0 == 0xE2 }) else { return text }
        let ns = text as NSString
        let length = ns.length
        // How far a sign looks for the rest of its word: a longer word is
        // not prose, and is left. Bounded, so a long run is not quadratic.
        let window = 64
        // "<", ">", "=", "≤", "≥" and "@": a tag, a template, a version
        // range, an address.
        let marks: Set<unichar> = [0x3C, 0x3E, 0x3D, 0x2264, 0x2265, 0x40]
        var result = ""
        var at = 0
        for match in tightSign.matches(in: text, range: NSRange(location: 0, length: length)) {
            let bare = match.range(at: 1).location != NSNotFound
            let sign = ns.substring(with: match.range(at: bare ? 1 : 2))
            let negative = match.range(at: 3).length > 0
            let start = match.range.location, end = start + match.range.length
            var keep = negative && sign == "<"
            if !keep, bare, sign == ">" {
                // A ">" starting a line is a quote.
                var i = start - 1
                while i >= 0, ns.character(at: i) == 0x20 || ns.character(at: i) == 0x09 { i -= 1 }
                keep = i < 0 || ns.character(at: i) == 0x0A || ns.character(at: i) == 0x0D
            }
            if !keep, bare, sign == "<", !negative {
                // "<3" (or "<33") with no unit is a heart.
                var i = end
                while i < length, ns.character(at: i) == 0x33 { i += 1 }
                let digitsEnd = i
                // Not "<3.5", "<3,000", "<35" or "<3%"; "<3." ends a sentence.
                let next = digitsEnd < length ? ns.character(at: digitsEnd) : 0x20
                let digit: ClosedRange<unichar> = 0x30...0x39
                let nextDigit = digitsEnd + 1 < length && digit.contains(ns.character(at: digitsEnd + 1))
                let continues = digit.contains(next) || next == 0x25 || ((next == 0x2E || next == 0x2C) && nextDigit)
                if digitsEnd > end, !continues {
                    let attached = CharacterSet.letters.contains(UnicodeScalar(next) ?? " ")
                    let rest = NSRange(location: digitsEnd, length: min(24, length - digitsEnd))
                    keep = !attached && heartUnit.firstMatch(in: text, range: rest) == nil
                }
            }
            if !keep {
                // The rest of the word, both ways: no other sign, address or
                // overlong word.
                var i = start - 1, steps = 0
                while i >= 0, steps < window, !isSpace(ns.character(at: i)) {
                    if marks.contains(ns.character(at: i)) { keep = true }
                    i -= 1; steps += 1
                }
                var j = end, after = 0
                while j < length, after < window, !isSpace(ns.character(at: j)) {
                    if marks.contains(ns.character(at: j)) { keep = true }
                    j += 1; after += 1
                }
                if steps == window || after == window { keep = true }
            }
            guard !keep else { continue }
            result += ns.substring(with: NSRange(location: at, length: start - at))
            result += (bare ? "" : " ") + comparisons[sign]! + " " + ns.substring(with: match.range(at: 3))
            at = end
        }
        return result + ns.substring(from: at)
    }

    private static func isSpace(_ c: unichar) -> Bool { c == 0x20 || c == 0x09 || c == 0x0A || c == 0x0D }

    /// "1.2.3+'s" as "1.2.3 or later's", "v18+" as "v18 or later", and
    /// "v0.28+" as "version 0.28 or later", as `SpeakableNames` says a
    /// "v" version with dots, so that a second clean changes nothing. Only a
    /// plain version, or one after "version": "2.5+ hours" stays.
    static func versionOrLater(_ word: String, after previous: String) -> String? {
        let pattern = ["version", "versions"].contains(previous) ? version : plainVersion
        guard word.contains("+"), let p = captures(word, "^(\(pattern))\\+(['’]s)?$") else { return nil }
        let said = p[0].hasPrefix("v") && p[0].contains(".") ? "version " + p[0].dropFirst() : p[0]
        return said + " or later" + p[1]
    }

    /// An API route by its last part: "/api/v1/preauthkey" as "preauthkey".
    static func apiRoute(_ word: String) -> String? {
        guard word.hasPrefix("/api/"),
              let p = captures(word, "^/api(?:/[A-Za-z0-9._-]+)*/([A-Za-z0-9._-]+)/?$") else { return nil }
        return p[0]
    }

    // MARK: Timestamps

    private static let months = ["January", "February", "March", "April", "May", "June", "July", "August",
                                 "September", "October", "November", "December"]

    /// "2026-12-14T20:39:20Z" as "December 14, 2026 at 20:39 UTC".
    static func timestamp(_ word: String) -> String? {
        guard word.count >= 16, word.contains("T"),
              let p = captures(word, "^(\\d{4})-(\\d{2})-(\\d{2})T(\\d{2}):(\\d{2})(?::\\d{2}(?:\\.\\d+)?)?(Z|[+-]\\d{2}(?::?\\d{2})?)?$"),
              let month = Int(p[1]), (1...12).contains(month), let day = Int(p[2]), (1...31).contains(day),
              let hour = Int(p[3]), (0...23).contains(hour), let minute = Int(p[4]), (0...59).contains(minute) else { return nil }
        return "\(months[month - 1]) \(day), \(p[0]) at \(hour):\(p[4])" + zone(p[5])
    }

    /// "Z" and "+00:00" as " UTC", "+05:30" as " UTC plus 5:30", "-08:00"
    /// as " UTC minus 8"; nothing for none.
    private static func zone(_ z: String) -> String {
        guard !z.isEmpty else { return "" }
        guard z != "Z" else { return " UTC" }
        let digits = z.dropFirst().filter(\.isNumber)
        let hours = Int(digits.prefix(2)) ?? 0
        let minutes = digits.count >= 4 ? String(digits.suffix(2)) : "00"
        guard hours != 0 || minutes != "00" else { return " UTC" }
        let sign = z.first == "-" ? "minus" : "plus"
        return " UTC \(sign) \(hours)" + (minutes == "00" ? "" : ":\(minutes)")
    }

    // MARK: Names

    /// "tinkerglass-v0.3.3" as "tinkerglass version 0.3.3".
    static func releaseTag(_ word: String) -> String? {
        guard word.contains("-v"),
              let p = captures(word, "^([a-z][a-z0-9]*(?:-[a-z0-9]+)*)-v(\\d+(?:\\.\\d+)+)$") else { return nil }
        return p[0].replacingOccurrences(of: "-", with: " ") + " version " + p[1]
    }

    /// Parts of a constant name kept in capitals: the voice spells them.
    static let acronyms: Set<String> = [
        "API", "AWS", "CLI", "CPU", "CSV", "DNS", "GCP", "GPU", "HDMI", "HTML", "HTTP", "HTTPS", "IAM", "JSON", "JWT",
        "KMS", "LAN", "LLM", "MCP", "NFC", "NTP", "PDF", "RAM", "SDK", "SMS", "SQL", "SSD", "SSH", "SSL", "TCP", "TLS",
        "TTS", "UDP", "URL", "USB", "UTC", "UTF", "VPC", "VPN", "XML", "YAML",
    ]

    /// Two-letter English words, said as words; other two-letter parts
    /// ("HF", "ID", "CI") are taken for acronyms.
    static let shortWords: Set<String> = [
        "AN", "AS", "AT", "BE", "BY", "DO", "GO", "IF", "IN", "IS", "IT", "ME", "MY", "NO", "OF", "ON", "OR", "SO",
        "TO", "UP", "US", "WE",
    ]

    /// "REMOTE_SIGNING_KEYSTORE_PASSWORD" as "remote signing keystore
    /// password", "USB C", "do not track". A name of capitals and
    /// underscores with a part of three letters or more; "A_B", "USB" and
    /// "HF_HOME=1" stay.
    static func constantName(_ word: String) -> String? {
        guard word.contains("_"), matches(word, "^[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+$") else { return nil }
        let parts = word.split(separator: "_").map(String.init)
        guard parts.contains(where: { $0.filter(\.isLetter).count >= 3 }) else { return nil }
        return parts.map { part in
            let keep = part.count == 1 || part.contains(where: \.isNumber) || acronyms.contains(part)
                || (part.count == 2 && !shortWords.contains(part))
            return keep ? part : part.lowercased()
        }.joined(separator: " ")
    }

    // MARK: Paths

    /// Top folders of a repository: a path starting at one is a path.
    static let roots: Set<String> = [
        "apps", "packages", "tools", "docs", "src", "Sources", "Tests", "infrastructure", "gitops", "scripts",
        "testdata", "cmd", "internal", "pkg", ".github", ".claude", ".gemini", ".agents",
    ]

    /// Branches a ref names without a dash or a digit.
    static let branchNames: Set<String> = ["main", "master", "develop", "trunk", "HEAD"]

    /// Extensions that make a last part a file: code, documents, config.
    /// Not "js": "bun/deno/node.js" is a list.
    static let fileExtensions: Set<String> = [
        "md", "json", "yaml", "yml", "swift", "go", "ts", "tsx", "py", "rs", "kt", "kts", "java", "sh", "toml", "bzl",
        "bazel", "txt", "html", "css", "plist", "lock", "log", "xml", "gradle", "proto", "sql", "c", "cc", "cpp", "h",
        "hpp", "rb", "csv",
    ]

    /// A repository path or Bazel label by its last part ("tinkerglass",
    /// "vitruvian-speaker publish"), a git ref by its remote and branch
    /// ("origin main"); nil for anything else with a slash.
    static func pathLastPart(_ word: String) -> String? {
        guard word.contains("/"), !word.contains("://") else { return nil }
        var w = Substring(word)
        let label = w.hasPrefix("//")
        if label { w = w.dropFirst(2) } else if w.hasPrefix("./") { w = w.dropFirst(2) }
        if w.hasSuffix("/") { w = w.dropLast() }
        guard !w.hasPrefix("/") else { return nil }
        let parts = w.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        guard parts.count >= 2, let last = parts.last,
              parts.dropLast().allSatisfy({ matches($0, "^\\.?[A-Za-z0-9][A-Za-z0-9._-]*$") }),
              matches(last, "^\\.?[A-Za-z0-9][A-Za-z0-9._-]*(?::[A-Za-z0-9._-]+)?$") else { return nil }
        // A git ref, when its branch looks like one: "upstream/downstream",
        // "origin/destination" and "origin/source/destination" are words.
        if !label, ["origin", "upstream"].contains(parts[0]), !last.contains(":"),
           branchNames.contains(last) || last.contains(where: { "-_.0123456789".contains($0) }) {
            return parts[0] + " " + last
        }
        let folders = parts.dropLast()
        let dotFolder = parts.contains { $0.hasPrefix(".") } && parts.contains { !$0.hasPrefix(".") }
        let file = folders.allSatisfy { $0 == $0.lowercased() }
            && captures(last, "^[A-Za-z0-9_-][A-Za-z0-9._-]*\\.([a-z]+)$").map { fileExtensions.contains($0[0]) } == true
        guard label || roots.contains(parts[0]) || (dotFolder && folders.contains { $0.hasPrefix(".") }) || file else {
            return nil
        }
        guard let colon = last.firstIndex(of: ":") else { return last }
        let package = String(last[..<colon]), target = String(last[last.index(after: colon)...])
        return package == target ? package : package + " " + target
    }

    // MARK: Helpers

    /// Splits off the brackets, quotes and punctuation around a word.
    static func peel(_ word: String) -> (String, String, String) {
        let opening: Set<Character> = ["(", "[", "{", "\"", "'", "“", "‘"]
        let closing: Set<Character> = [")", "]", "}", "\"", "'", "”", "’", ",", ".", ";", ":", "!", "?"]
        var core = Substring(word)
        var lead = ""
        while let c = core.first, opening.contains(c) { lead.append(c); core = core.dropFirst() }
        var trailing: [Character] = []
        while let c = core.last, closing.contains(c) { trailing.append(c); core = core.dropLast() }
        return (lead, String(core), String(trailing.reversed()))
    }

    private static func matches(_ s: String, _ pattern: String) -> Bool {
        s.range(of: pattern, options: .regularExpression) != nil
    }

    /// `s` with each match of `pattern` replaced by `with` its captures (0
    /// the whole match).
    private static func replace(_ s: String, _ pattern: String, with: ([String]) -> String) -> String {
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return s }
        let ns = s as NSString
        var result = ""
        var at = 0
        for match in regex.matches(in: s, range: NSRange(location: 0, length: ns.length)) {
            result += ns.substring(with: NSRange(location: at, length: match.range.location - at))
            let groups = (0..<match.numberOfRanges).map { i in
                match.range(at: i).location == NSNotFound ? "" : ns.substring(with: match.range(at: i))
            }
            result += with(groups)
            at = match.range.location + match.range.length
        }
        return result + ns.substring(from: at)
    }

    private static func captures(_ s: String, _ pattern: String) -> [String]? {
        guard let regex = try? NSRegularExpression(pattern: pattern),
              let match = regex.firstMatch(in: s, range: NSRange(s.startIndex..., in: s)) else { return nil }
        return (1..<match.numberOfRanges).map { i in
            Range(match.range(at: i), in: s).map { String(s[$0]) } ?? ""
        }
    }
}
