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

// The listen-back check: before a part of an AI-voice announcement plays, the
// AI voice's own server writes down what the audio says (Parakeet, a speech
// recognition model, through mlx-audio's `/v1/audio/transcriptions`), and this
// compares it with the words the part was asked to say. A part that dropped a
// phrase, garbled its words or ran on past them into babble is made again
// once; if that fails too, the Mac voice says that part (`AIVoiceSpeaker`).
// Everything here is pure: the request, reading the answer, and the score.

public enum AIVoiceListenBack {
    // MARK: The model

    /// Parakeet TDT 0.6B v3, as mlx-community converted it: about 2.5 GB,
    /// downloaded with the voice model the first time the AI voice is
    /// prepared, and loaded beside it in the same server.
    public static let modelID = "mlx-community/parakeet-tdt-0.6b-v3"
    /// The exact Hugging Face commit it is loaded at (the repository's `sha`
    /// on huggingface.co, looked up 2026-12-09), as for the voice models.
    public static let revision = "ed2b7e8c15f9aaa0b5772e2efb986255eaef7e15"
    /// Roughly what the first download takes, for the status line.
    public static let downloadNote = "about 2.5 GB, first time only"
    /// The model's folder in the Hugging Face download cache.
    public static var cacheFolderName: String { "models--" + modelID.replacingOccurrences(of: "/", with: "--") }

    /// How long the first part of an announcement may take to be made and
    /// checked before it plays anyway, unchecked, as it arrives. On the dev
    /// Mac with nothing else on the GPU (about 4.7 s of audio a second) a
    /// first part of up to about 15 s of speech is made and checked in this
    /// time; on a busy or slower Mac the wait is never longer than this, and
    /// the part plays as it would have without the check.
    public static let firstPartWait: TimeInterval = 4

    /// Below this much memory the check is not loaded: held in bfloat16 it
    /// takes about 1.5 GB next to the voice model's 2.5 GB (measured on the
    /// dev Mac), too much for an 8 GB Mac to spare.
    public static let minimumMemoryBytes: UInt64 = 16 * 1024 * 1024 * 1024

    /// Whether this Mac has room for the check.
    public static func fits(physicalMemory: UInt64 = ProcessInfo.processInfo.physicalMemory) -> Bool {
        physicalMemory >= minimumMemoryBytes
    }

    // MARK: Asking the server

    /// `pcm` (16-bit mono at the voice's rate) as a POST to `base`'s
    /// transcription endpoint, as a WAV in a multipart form. The answer is
    /// mlx-audio's ndjson: one line holding the model's whole result, with
    /// each token's time (`heardWords`).
    public static func transcriptionRequest(base: URL, pcm: Data, timeout: TimeInterval,
                                            boundary: String = "vitruvian-\(UUID().uuidString)") -> URLRequest {
        var request = URLRequest(url: base.appendingPathComponent("v1/audio/transcriptions"), timeoutInterval: timeout)
        request.httpMethod = "POST"
        request.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        var body = Data()
        func field(_ name: String, _ value: String) {
            body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(name)\"\r\n\r\n\(value)\r\n".utf8))
        }
        field("model", modelID)
        field("response_format", "ndjson")
        body.append(Data(("--\(boundary)\r\nContent-Disposition: form-data; name=\"file\"; filename=\"part.wav\"\r\n"
            + "Content-Type: audio/wav\r\n\r\n").utf8))
        body.append(SpokenClipStore.wav(pcm))
        body.append(Data("\r\n--\(boundary)--\r\n".utf8))
        request.httpBody = body
        return request
    }

    /// A word the check heard, and when, in seconds into the part.
    public struct HeardWord: Equatable, Sendable {
        public var text: String
        public var start: Double
        public var end: Double

        public init(_ text: String, start: Double, end: Double) {
            self.text = text
            self.start = start
            self.end = end
        }
    }

    /// The words in the server's answer: its last ndjson line is the whole
    /// result, `{"text", "sentences": [{"tokens": [{"text", "start", "end"}]}]}`.
    /// A token that starts with a space starts a word; the others continue
    /// it. nil when the answer is not that.
    public static func heardWords(fromTranscription data: Data) -> [HeardWord]? {
        let lines = String(decoding: data, as: UTF8.self).split(whereSeparator: \.isNewline)
        guard let last = lines.last(where: { !$0.trimmingCharacters(in: .whitespaces).isEmpty }),
              let json = try? JSONSerialization.jsonObject(with: Data(last.utf8)) as? [String: Any],
              let sentences = json["sentences"] as? [[String: Any]] else { return nil }
        var words: [HeardWord] = []
        for sentence in sentences {
            for token in sentence["tokens"] as? [[String: Any]] ?? [] {
                guard let text = token["text"] as? String,
                      let start = (token["start"] as? NSNumber)?.doubleValue,
                      let end = (token["end"] as? NSNumber)?.doubleValue else { continue }
                if text.hasPrefix(" ") || words.isEmpty {
                    words.append(HeardWord(text.trimmingCharacters(in: .whitespaces), start: start, end: end))
                } else {
                    words[words.count - 1].text += text
                    words[words.count - 1].end = end
                }
            }
        }
        return words
    }

    // MARK: The score

    /// How a part's audio compared with its words.
    public struct Score: Equatable, Sendable {
        /// Words wrong, missing or extra, over the words asked for (word
        /// error rate, after both sides are put in one spelling: `normalize`).
        public var errorRate: Double
        public var words: Int
        /// The longest run of words asked for in a row that were not heard
        /// (missing, or heard as something else): a dropped phrase.
        public var longestMiss: Int
        /// Seconds of the audio that no word asked for accounts for, past
        /// the ordinary pauses: babble, or a long silence or hum.
        public var unexplainedSeconds: Double
        /// The audio's length.
        public var seconds: Double
        /// What was heard, as compared.
        public var heard: String
        /// The words of the longest miss.
        public var missed: String
        /// How far into the audio it is still the words: the end of the last
        /// word heard right before the first stretch that is not (a gap the
        /// words do not explain, of more than `badGap` past the ordinary
        /// pause, or more than `maximumMiss` words in a row wrong, missing or
        /// extra). The whole audio's last such word when there is none. 0
        /// when it never was. What a failed take can still play up to.
        public var cleanSeconds: Double = 0
        /// The words asked for that were heard right up to `cleanSeconds`.
        public var cleanWords: Int = 0
        /// When the first word heard after the clean part starts; nil when
        /// none was. A cut never reaches past it.
        public var nextHeardStart: Double?

        /// Whether the part may play: see `maximumErrorRate`,
        /// `maximumMiss` and `maximumUnexplainedSeconds`.
        public var passed: Bool { failure == nil }

        /// Why it may not play; nil when it may.
        public var failure: String? {
            if unexplainedSeconds > AIVoiceListenBack.maximumUnexplainedSeconds {
                return String(format: "%.1f s of the audio is not the words", unexplainedSeconds)
            }
            if longestMiss > AIVoiceListenBack.maximumMiss {
                return "\(longestMiss) words in a row were not heard (\"\(missed)\")"
            }
            if errorRate > AIVoiceListenBack.maximumErrorRate {
                return String(format: "%.0f%% of the words were wrong or missing", errorRate * 100)
            }
            return nil
        }
    }

    // The limits were set from 407 parts made by the production model
    // (replays of the five flagged clips' texts on a private copy of the
    // server, the earlier replays, and the flagged originals). The 347 good
    // ones had at most 24% of their words wrong (14% at the 95th
    // percentile; the worst, two email addresses the voice read letter by
    // letter before the text cleaning said them in words), at most 5 words
    // in a row unheard (the same email addresses), and at most 3.3 seconds
    // the words did not explain. The bad ones that babbled had 4.1 to 97 s
    // of such audio, and the phrases dropped were 7 to 51 words. Of 54 bad
    // parts 42 fail, and no good part does.

    /// The most of a part's words that may be wrong or missing.
    public static let maximumErrorRate = 0.35
    /// The most words asked for in a row that may go unheard.
    public static let maximumMiss = 5
    /// The most audio, past the ordinary pauses, that the words need not
    /// account for.
    public static let maximumUnexplainedSeconds = 4.0

    /// The pause allowed between two words heard before the gap counts as
    /// unexplained, and the lead-in allowed before the first.
    static let ordinaryPause = 1.5
    static let leadIn = 1.0
    /// A single gap between words heard right, past the ordinary pause (or
    /// the lead-in), longer than this is where the words stopped matching
    /// (`Score.cleanSeconds`): babble, or a long silence or hum. The good
    /// parts the limits were set from had at most 3.3 s of such gaps in all.
    /// A word said so wrong it takes more than 3.5 s counts too: the cut
    /// then comes early, which loses words but never plays babble.
    static let badGap = 2.0

    /// Scores `heard` (what the audio says, `seconds` long) against `text`.
    public static func score(text: String, heard: [HeardWord], seconds: Double) -> Score {
        let expected = normalize(text: text)
        let got = normalize(heard: heard)
        let expectedWords = expected.map(\.word)
        let gotWords = got.map(\.word)
        let ops = align(expectedWords, gotWords)
        // A comparison sign is not a word asked for: said or not, it is
        // never counted, as right or as wrong (`comparisons`).
        let asked = expected.filter { comparisons[$0.word] == nil }.count
        var errors = 0
        var matchedTimes: [(Double, Double)] = []
        var run: [String] = []
        var longest: [String] = []
        func closeRun() {
            if run.count > longest.count { longest = run }
            run = []
        }
        // Where the words stop matching: the first long gap between words
        // heard right, or the first long run of words wrong, missing or
        // extra. After a word wrong, a word right counts only when the next
        // is right too: babble can contain the next word asked for ("the")
        // by chance, but not two in a row. So a take wrong every other word
        // is clean only up to its first wrong word, far short of the half a
        // cut needs, and is left out: the check already failed it, and
        // half-mangled speech is not worth playing.
        var cleanSeconds = 0.0
        var cleanWords = 0
        var lastClean: Int?
        var stopped = false
        var wrongInARow = 0
        var wrongSinceClean = false
        var tentative: (end: Double, words: Int, heard: Int)?
        // Heard words `first...last`, right, for `words` words asked for.
        func heardRight(_ first: Int, _ last: Int, words: Int) {
            guard !stopped else { return }
            let previous = tentative?.end ?? cleanSeconds
            let pause = lastClean == nil && tentative == nil ? leadIn : ordinaryPause
            if got[first].start - previous - pause > badGap {
                stopped = true
            } else if wrongSinceClean && tentative == nil {
                tentative = (got[last].end, words, last)
            } else {
                if let held = tentative {
                    cleanWords += held.words
                    tentative = nil
                }
                cleanSeconds = max(cleanSeconds, got[last].end)
                cleanWords += words
                lastClean = last
                wrongSinceClean = false
                wrongInARow = 0
            }
        }
        for op in ops {
            switch op.kind {
            case .match:
                if let first = op.heard.first, let last = op.heard.last {
                    heardRight(first, last, words: op.expected.count)
                }
                for j in op.heard { matchedTimes.append((got[j].start, got[j].end)) }
                closeRun()
            case .substitute, .delete:
                errors += op.expected.count
                run += op.expected.map { expected[$0].word }
                wrongInARow += op.expected.count
                wrongSinceClean = true
                tentative = nil
            case .insert:
                errors += 1
                wrongInARow += 1
                wrongSinceClean = true
                tentative = nil
            case .filler:
                break
            case .sign:
                // The words said right for a comparison sign are the
                // text's, so their time is accounted for, and the words are
                // right up to there; they are not words asked for, so they
                // neither count nor end a run of misses. One of them
                // misheard, or a sign heard that the text does not have,
                // is a word extra.
                let right = signWordsRight(op, expected: expectedWords, heard: gotWords)
                for j in right { matchedTimes.append((got[j].start, got[j].end)) }
                if op.wrong > 0 {
                    errors += op.wrong
                    wrongInARow += op.wrong
                    wrongSinceClean = true
                    tentative = nil
                } else if let first = op.heard.first, let last = op.heard.last {
                    heardRight(first, last, words: 0)
                }
            }
            if wrongInARow > maximumMiss { stopped = true }
        }
        closeRun()
        let nextHeardStart = lastClean.flatMap { $0 + 1 < got.count ? got[$0 + 1].start : nil }
        var unexplained = 0.0
        var previous = 0.0
        for (k, (start, end)) in matchedTimes.enumerated() {
            let gap = start - previous - (k == 0 ? leadIn : ordinaryPause)
            if gap > 0 { unexplained += gap }
            previous = max(previous, end)
        }
        if matchedTimes.isEmpty {
            unexplained = seconds
        } else {
            unexplained += max(0, seconds - previous - ordinaryPause)
        }
        return Score(
            errorRate: Double(errors) / Double(max(1, asked)), words: asked,
            longestMiss: longest.count, unexplainedSeconds: (unexplained * 100).rounded() / 100, seconds: seconds,
            heard: got.map { comparisons[$0.word]?.sign ?? $0.word }.joined(separator: " "),
            missed: longest.joined(separator: " "),
            cleanSeconds: cleanSeconds, cleanWords: cleanWords, nextHeardStart: nextHeardStart)
    }

    // MARK: One spelling for both sides

    /// A word as compared, with when it was heard (0 for the text's own).
    struct Token: Equatable {
        var word: String
        var start: Double
        var end: Double
    }

    static let ones: [String: Int] = {
        var map: [String: Int] = [:]
        for (i, word) in ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
                          "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen",
                          "eighteen", "nineteen"].enumerated() { map[word] = i }
        map["oh"] = 0
        return map
    }()
    static let tens: [String: Int] = [
        "twenty": 20, "thirty": 30, "forty": 40, "fifty": 50, "sixty": 60, "seventy": 70, "eighty": 80, "ninety": 90,
    ]
    static let scales: [String: Int] = ["hundred": 100, "thousand": 1000, "million": 1_000_000]
    /// Said between two numbers that are written as one: "0.1.77" heard as
    /// "zero point one point seventy seven", "19/19" as "19 of 19".
    static let joiners: Set<String> = ["point", "dot", "of", "slash", "dash", "hyphen", "colon"]
    /// Heard for a symbol the text writes and does not say ("PR #6153" as
    /// "PR number 6153"), or a filler: never counted as extra.
    /// ("minu" is "minus" with its plural "s" taken off, as `words` does.)
    static let fillers: Set<String> = ["number", "hash", "pound", "dot", "point", "slash", "dash", "hyphen",
                                       "colon", "underscore", "um", "uh", "minu"]
    /// Units said in full for what the text abbreviates ("94s" heard as
    /// "94 seconds"), after `words` took the plural off.
    static let units: [String: String] = [
        "second": "s", "sec": "s", "millisecond": "ms", "minute": "min", "megabyte": "mb", "gigabyte": "gb",
        "kilobyte": "kb", "terabyte": "tb", "versu": "vs",
    ]

    /// A comparison sign before a number ("<5%", "size<=64", ">2x"), as the
    /// one word `words` makes of it, and what the voice may say for it.
    /// The text's cleaning says comparisons in words (`SayableStrings`);
    /// until 2026-12-16 it left a bare "<" or ">" on a plain number and a
    /// sign with no space before it ("<5%", "count<10"), and it still leaves
    /// some, on purpose: "<3" (a heart), a sign after a number ("10<20"),
    /// one in a word with another sign ("requests>=2.28,<3", "Array<3>"),
    /// a bare one before a negative number ("x<-5"). Text cleaned without
    /// that step reaches this check too. The voice reads a sign aloud most
    /// of the time ("the error rate is less than 5% today", "use x less
    /// than or equal to 5", measured 2026-12-15), and sometimes skips it
    /// ("latency is now 50 milliseconds"). Dropped as a mark, the sign left
    /// those words extra, so a short part said right failed the check. So
    /// the sign is a word that may be said, in one of these ways (words as
    /// `words` spells them: "les" is "less"), or not at all, and costs
    /// nothing either way (`align`); a word of the way said misheard costs
    /// that word. Any other word heard there still counts as extra. Each
    /// sign's word is four letters, so `same` can only ever take it for
    /// itself.
    static let comparisons: [String: (sign: String, said: [[String]])] = [
        "cmlt": ("<", [["les", "than"], ["fewer", "than"], ["under"], ["below"]]),
        "cmle": ("<=", [["les", "than", "or", "equal", "to"], ["les", "than", "or", "equal"], ["at", "most"],
                        ["no", "more", "than"], ["up", "to"]]),
        "cmgt": (">", [["greater", "than"], ["more", "than"], ["over"], ["above"]]),
        "cmge": (">=", [["greater", "than", "or", "equal", "to"], ["greater", "than", "or", "equal"], ["at", "least"],
                        ["no", "les", "than"]]),
        "cmne": ("!=", [["is", "not", "equal", "to"], ["not", "equal", "to"], ["not", "equal"], ["is", "not"],
                        ["doe", "not", "equal"]]),
        "cmeq": ("==", [["is", "equal", "to"], ["equal", "to"], ["equal"], ["is"]]),
    ]
    /// Each sign as written, longest first, and its word.
    static let comparisonSigns: [(String, String)] = [
        ("!==", "cmne"), ("===", "cmeq"), ("<=", "cmle"), (">=", "cmge"), ("!=", "cmne"), ("==", "cmeq"),
        ("≤", "cmle"), ("≥", "cmge"), ("<", "cmlt"), (">", "cmgt"),
    ]
    /// A comparison sign right before a number, or a version: not part of
    /// an arrow ("->", "=>", "<-") or a longer run of signs.
    static let comparisonSign = try! NSRegularExpression(
        pattern: "(?<![-=<>!])(!==|===|<=|>=|!=|==|≤|≥|<|>)(?=[ \\t]*(?:version[ \\t]+|v)?[0-9])")

    static func normalize(text: String) -> [Token] { normalize([(text, 0, 0)]) }

    static func normalize(heard: [HeardWord]) -> [Token] { normalize(heard.map { ($0.text, $0.start, $0.end) }) }

    /// Lower case; "&", "%", "+", "@" said in words; a comparison sign
    /// before a number a word of its own (`comparisons`); a possessive "'s"
    /// and then apostrophes dropped;
    /// numbers written with dots, commas, slashes or dashes inside ("0.1.77",
    /// "1,313", "19/19") as one run of digits; letters and digits apart
    /// ("v3" as "v 3"); every other mark a break; a plural "s" dropped from a
    /// word of four letters or more; units in one spelling (`units`); then
    /// number words as digits (`numbers`)
    /// and digits said around a joiner as one (`joined`).
    static func normalize(_ raw: [(String, Double, Double)]) -> [Token] {
        var tokens: [Token] = []
        for (text, start, end) in raw {
            for word in words(text) { tokens.append(Token(word: units[word] ?? word, start: start, end: end)) }
        }
        return joined(numbers(tokens))
    }

    // A number written with marks inside it: "0.1.77", "1,313", "19/19".
    static let digitGroups = try! NSRegularExpression(pattern: "[0-9]+(?:[.,/:\\-][0-9]+)+")

    static func words(_ text: String) -> [String] {
        var t = text.lowercased().replacingOccurrences(of: "\u{2019}", with: "'").replacingOccurrences(of: "\u{2018}", with: "'")
        for (symbol, said) in [("&", " and "), ("%", " percent "), ("+", " plus "), ("@", " at ")] {
            t = t.replacingOccurrences(of: symbol, with: said)
        }
        // A comparison sign before a number is a word of its own
        // (`comparisons`). A look over the bytes first: most text has none.
        // ("≤" and "≥" are E2 89 A4 and E2 89 A5.)
        if t.utf8.contains(where: { $0 == 0x3C || $0 == 0x3E || $0 == 0x3D || $0 == 0xE2 }) {
            let ns = t as NSString
            var rebuilt = ""
            var at = 0
            for match in comparisonSign.matches(in: t, range: NSRange(location: 0, length: ns.length)) {
                let sign = ns.substring(with: match.range)
                rebuilt += ns.substring(with: NSRange(location: at, length: match.range.location - at))
                rebuilt += " " + (comparisonSigns.first { $0.0 == sign }?.1 ?? "") + " "
                at = match.range.location + match.range.length
            }
            t = rebuilt + ns.substring(from: at)
        }
        // A possessive is the word ("Louis's" is "Louis"), then other
        // apostrophes go ("it's" is "its").
        t = t.replacingOccurrences(of: "'s\\b", with: "", options: .regularExpression)
        t = t.replacingOccurrences(of: "'", with: "")
        // "0.1.77" -> "0177", "1,313" -> "1313", "19/19" -> "1919".
        let ns = t as NSString
        var rebuilt = ""
        var at = 0
        for match in digitGroups.matches(in: t, range: NSRange(location: 0, length: ns.length)) {
            rebuilt += ns.substring(with: NSRange(location: at, length: match.range.location - at))
            rebuilt += ns.substring(with: match.range).filter(\.isASCIIDigitCharacter)
            at = match.range.location + match.range.length
        }
        t = rebuilt + ns.substring(from: at)
        t = t.replacingOccurrences(of: "(?<=[a-z])(?=[0-9])|(?<=[0-9])(?=[a-z])", with: " ", options: .regularExpression)
        var out: [String] = []
        var current = ""
        for c in t {
            if c.isASCII && (c.isLetter || c.isNumber) {
                current.append(c)
            } else if !current.isEmpty {
                out.append(current)
                current = ""
            }
        }
        if !current.isEmpty { out.append(current) }
        return out.map { word in
            word.count > 3 && word.hasSuffix("s") && !word.allSatisfy(\.isASCIIDigitCharacter) ? String(word.dropLast()) : word
        }
    }

    static func isNumberWord(_ word: String) -> Bool { ones[word] != nil || tens[word] != nil || scales[word] != nil }

    /// A run of number words as one run of digits, group by group as said:
    /// "sixty two seventy seven" -> "6277", "six one five three" -> "6153",
    /// "one hundred twenty" -> "120", "one hundred and five" -> "105",
    /// "twenty twenty six" -> "2026".
    static func numbers(_ tokens: [Token]) -> [Token] {
        enum Last { case none, ones, teen, tens, scale }
        var out: [Token] = []
        var i = 0
        while i < tokens.count {
            let word = tokens[i].word
            let starts = isNumberWord(word) && scales[word] == nil
                && (word != "oh" || (i + 1 < tokens.count && isNumberWord(tokens[i + 1].word)))
            guard starts else {
                out.append(tokens[i])
                i += 1
                continue
            }
            var total = 0
            var current = 0
            var last = Last.none
            var groups: [Int] = []
            let first = i
            while i < tokens.count {
                let w = tokens[i].word
                // "one hundred and seventy three": the "and" is the number's.
                if w == "and", last == .scale, i + 1 < tokens.count, isNumberWord(tokens[i + 1].word),
                   scales[tokens[i + 1].word] == nil {
                    i += 1
                    continue
                }
                guard isNumberWord(w) else { break }
                if let scale = scales[w] {
                    current = max(current, 1) * scale
                    if scale >= 1000 {
                        total += current
                        current = 0
                    }
                    last = .scale
                } else if let ten = tens[w] {
                    if last == .ones || last == .teen || last == .tens {
                        groups.append(total + current)
                        total = 0
                        current = 0
                    }
                    current += ten
                    last = .tens
                } else if let one = ones[w] {
                    if last == .tens, one < 10, current % 10 == 0 {
                        current += one
                        last = .ones
                    } else if last == .scale || last == .none {
                        current += one
                        last = one >= 10 ? .teen : .ones
                    } else {
                        groups.append(total + current)
                        total = 0
                        current = one
                        last = one >= 10 ? .teen : .ones
                    }
                }
                i += 1
            }
            groups.append(total + current)
            out.append(Token(word: groups.map(String.init).joined(), start: tokens[first].start, end: tokens[i - 1].end))
        }
        return out
    }

    /// Digits, a joiner, digits: one run of digits ("0 point 177" -> "0177").
    static func joined(_ tokens: [Token]) -> [Token] {
        var out: [Token] = []
        var i = 0
        while i < tokens.count {
            guard tokens[i].word.isAllDigits else {
                out.append(tokens[i])
                i += 1
                continue
            }
            var token = tokens[i]
            var j = i + 1
            while j + 1 < tokens.count, joiners.contains(tokens[j].word), tokens[j + 1].word.isAllDigits {
                token.word += tokens[j + 1].word
                token.end = tokens[j + 1].end
                j += 2
            }
            out.append(token)
            i = j
        }
        return out
    }

    // MARK: Lining them up

    struct Step: Equatable {
        /// `sign`: a comparison sign in the text, said in one of its ways
        /// or not at all, or one written in what was heard (`comparisons`).
        enum Kind: Equatable { case match, substitute, delete, insert, filler, sign }
        var kind: Kind
        /// Indexes into the words asked for, and into the words heard.
        var expected: [Int]
        var heard: [Int]
        /// For a `sign`: the words heard for it that were not its words
        /// ("s than or equal to" for "less than or equal to": 1).
        var wrong = 0
    }

    /// Whether two words are the same word: equal, or (five letters or more,
    /// not numbers) within a quarter of their letters of each other, as a
    /// misheard name is ("atreum" for "atrium"). Shorter words must match:
    /// "rate" is not "rare".
    static func same(_ a: String, _ b: String) -> Bool {
        if a == b { return true }
        if a.isAllDigits || b.isAllDigits || min(a.count, b.count) < 5 { return false }
        return Double(editDistance(Array(a), Array(b))) / Double(max(a.count, b.count)) <= 0.25
    }

    static func editDistance(_ a: [Character], _ b: [Character]) -> Int {
        guard !a.isEmpty else { return b.count }
        guard !b.isEmpty else { return a.count }
        var previous = Array(0...b.count)
        for (i, ca) in a.enumerated() {
            var current = [i + 1]
            for (j, cb) in b.enumerated() {
                current.append(min(previous[j + 1] + 1, current[j] + 1, previous[j] + (ca == cb ? 0 : 1)))
            }
            previous = current
        }
        return previous[b.count]
    }

    /// The heard words of a `sign` step said right: those of the closest of
    /// its ways, or the same sign heard. None for a sign heard that the
    /// text does not have.
    static func signWordsRight(_ step: Step, expected: [String], heard: [String]) -> [Int] {
        guard let i = step.expected.first, let sign = comparisons[expected[i]] else { return [] }
        if step.heard.count == 1, heard[step.heard[0]] == expected[i] { return step.heard }
        let best = sign.said.filter { $0.count == step.heard.count }.map { said in
            zip(said, step.heard).compactMap { same($0, heard[$1]) ? $1 : nil }
        }.max { $0.count < $1.count }
        return best ?? []
    }

    /// The cheapest way to turn `expected` into `heard`: a word for a word
    /// (free when `same`), a word missing, a word extra (free for a filler),
    /// and, free, one word for two run together or apart ("worktrees" for
    /// "work trees"). A comparison sign in the text is free, said in one of
    /// its ways or not said. One in what was heard stands for its words in
    /// the text, or for the same sign; otherwise it is a word extra.
    static func align(_ expected: [String], _ heard: [String]) -> [Step] {
        let n = expected.count
        let m = heard.count
        let infinity = Int.max / 2
        var cost = Array(repeating: Array(repeating: infinity, count: m + 1), count: n + 1)
        var back = Array(repeating: Array(repeating: (i: 0, j: 0, kind: Step.Kind.match, wrong: 0), count: m + 1),
                         count: n + 1)
        cost[0][0] = 0
        // Looked up once, not at every cell.
        let expectedSigns = expected.map { comparisons[$0]?.said }
        let heardSigns = heard.map { comparisons[$0]?.said }
        let expectedIsSign = expectedSigns.map { $0 != nil }
        let heardIsSign = heardSigns.map { $0 != nil }
        for i in 0...n {
            for j in 0...m {
                let c = cost[i][j]
                guard c < infinity else { continue }
                func relax(_ ii: Int, _ jj: Int, _ add: Int, _ kind: Step.Kind) {
                    guard ii <= n, jj <= m, c + add < cost[ii][jj] else { return }
                    cost[ii][jj] = c + add
                    back[ii][jj] = (i, j, kind, kind == .sign ? add : 0)
                }
                let expectedSign = i < n && expectedIsSign[i]
                let heardSign = j < m && heardIsSign[j]
                if expectedSign {
                    // Not said, or said one of its ways. A way said with a
                    // word misheard costs that word, as in the rest of the
                    // text, and never more than the words were extra.
                    relax(i + 1, j, 0, .sign)
                    for said in expectedSigns[i]! where j + said.count <= m {
                        var wrong = 0
                        for k in said.indices where !same(said[k], heard[j + k]) { wrong += 1 }
                        if wrong < said.count { relax(i + 1, j + said.count, wrong, .sign) }
                    }
                    if j < m, heard[j] == expected[i] { relax(i + 1, j + 1, 0, .sign) }
                }
                if heardSign {
                    // Written as a sign for what the text says in words.
                    for said in heardSigns[j]! where i + said.count <= n
                        && zip(said, expected[i..<(i + said.count)]).allSatisfy({ same($0, $1) }) {
                        relax(i + said.count, j + 1, 0, .match)
                    }
                    // Not in the text, or not this one: a word extra.
                    relax(i, j + 1, 1, .sign)
                }
                if !expectedSign, !heardSign {
                    if i < n, j < m {
                        let isSame = same(expected[i], heard[j])
                        relax(i + 1, j + 1, isSame ? 0 : 1, isSame ? .match : .substitute)
                    }
                    if i < n, j + 1 < m, expected[i] == heard[j] + heard[j + 1] { relax(i + 1, j + 2, 0, .match) }
                    if i + 1 < n, j < m, expected[i] + expected[i + 1] == heard[j] { relax(i + 2, j + 1, 0, .match) }
                }
                if i < n, !expectedSign { relax(i + 1, j, 1, .delete) }
                if j < m, !heardSign {
                    let free = fillers.contains(heard[j])
                    relax(i, j + 1, free ? 0 : 1, free ? .filler : .insert)
                }
            }
        }
        var steps: [Step] = []
        var i = n
        var j = m
        while i > 0 || j > 0 {
            let from = back[i][j]
            steps.append(Step(kind: from.kind, expected: Array(from.i..<i), heard: Array(from.j..<j), wrong: from.wrong))
            i = from.i
            j = from.j
        }
        return steps.reversed()
    }
}

extension Character {
    fileprivate var isASCIIDigitCharacter: Bool { isASCII && isNumber }
}

extension String {
    fileprivate var isAllDigits: Bool { !isEmpty && allSatisfy { $0.isASCII && $0.isNumber } }
}
