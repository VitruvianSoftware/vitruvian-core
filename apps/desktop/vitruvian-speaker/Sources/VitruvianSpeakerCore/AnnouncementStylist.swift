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
import os
#if canImport(FoundationModels)
import FoundationModels
#endif

// Rewording a coding agent's reply before it is spoken
// (`announcement_style`): "As written" reads the reply cleaned for speech,
// as Vitruvian Speaker always has; "Written for listening" has a language
// model say the whole reply again for the ear, and is spoken only when it
// kept every fact (`ListeningFidelity`); the other styles have a model say
// it again in a sentence or two. The model is the user's choice
// (`style_model`): Gemini with the saved key, or a local oMLX server, else
// Apple's on-device model, else the reply as written. Whatever comes back
// is cleaned for speech again, because models still say file paths and
// markdown when told not to.

/// Words an announcement in the configured style. Never throws and never
/// returns nothing for text that cleans to something.
public protocol AnnouncementStyling: Sendable {
    func style(_ text: String, config: SpeakerConfig) async -> String
}

/// One model that rewrites text by an instruction.
public protocol StyleRewriting: Sendable {
    /// `apiKey` is the Gemini key for a model that needs one; nil otherwise.
    func rewrite(_ text: String, instructions: String, apiKey: String?) async throws -> String
    /// The same, with room for `maxOutputTokens` (nil: the model's short
    /// default). A whole reply said again ("Written for listening") needs
    /// about as much room as the reply.
    func rewrite(_ text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?) async throws -> String
}

extension StyleRewriting {
    public func rewrite(_ text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?) async throws -> String {
        try await rewrite(text, instructions: instructions, apiKey: apiKey)
    }
}

public enum StyleRewriteError: LocalizedError, Equatable {
    case timedOut
    case unavailable(String)
    case badResponse(String)

    public var errorDescription: String? {
        switch self {
        case .timedOut: return "The model did not answer in time."
        case .unavailable(let why): return why
        case .badResponse(let why): return why
        }
    }
}

public struct AnnouncementStylist: AnnouncementStyling {
    public static let logger = Logger(subsystem: "com.vitruviansoftware.speaker", category: "style")

    /// Each model gets this long before the next one is tried.
    public static let modelTimeout: Double = 4

    /// The most a rewrite can add to an announcement: both models timing out.
    public static let worstCaseSeconds: Double = modelTimeout * 2

    /// How long each model gets to say a whole reply again ("Written for
    /// listening"), from the style lab on 31 of James's replies
    /// (2026-12-09): Gemini answered 124 rewrites in a median 1.8 s, the
    /// slowest 4.5 s, so it gets twice that; oMLX runs locally on Apple
    /// silicon so it gets 15 s; Apple's on-device model took a median 8 to
    /// 13 s over 62, the slowest 25.8 s, so it gets a little more.
    public static let listeningTimeouts = ListeningTimeouts(gemini: 10, omlx: 15, apple: 30)

    public struct ListeningTimeouts: Sendable, Equatable {
        public var gemini: Double
        public var omlx: Double
        public var apple: Double
        public init(gemini: Double, omlx: Double = 15, apple: Double) {
            self.gemini = gemini
            self.omlx = omlx
            self.apple = apple
        }
    }

    /// The most a rewrite can add for `config`'s style: every model it may
    /// try timing out.
    public static func worstCaseSeconds(for config: SpeakerConfig) -> Double {
        guard config.effectiveAnnouncementStyle == .listening else { return worstCaseSeconds }
        switch config.effectiveStyleModel {
        case .apple: return listeningTimeouts.apple
        case .omlx: return listeningTimeouts.omlx + listeningTimeouts.apple
        case .gemini: return listeningTimeouts.gemini + listeningTimeouts.apple
        }
    }

    /// Room for a whole reply said again: a reply of `inputLimit` characters
    /// is under a thousand tokens.
    public static let listeningOutputTokens = 2048

    /// What a model sees of the reply, at most. Apple's on-device model has
    /// a small context; the start of a reply carries its point.
    static let inputLimit = 3000

    let gemini: StyleRewriting
    let omlxFactory: @Sendable (SpeakerConfig) -> any StyleRewriting
    let apple: StyleRewriting
    let geminiKey: @Sendable () -> String?
    let timeout: Double
    let listeningTimeouts: ListeningTimeouts
    let log: @Sendable (String) -> Void

    public init(
        gemini: StyleRewriting = GeminiStyleRewriter(),
        omlx: StyleRewriting? = nil,
        omlxFactory: (@Sendable (SpeakerConfig) -> any StyleRewriting)? = nil,
        apple: StyleRewriting = AppleStyleRewriter(),
        geminiKey: @escaping @Sendable () -> String? = { SecretStore.shared.load().geminiApiKey },
        timeout: Double = AnnouncementStylist.modelTimeout,
        listeningTimeouts: ListeningTimeouts = AnnouncementStylist.listeningTimeouts,
        log: @escaping @Sendable (String) -> Void = { AnnouncementStylist.logger.notice("\($0, privacy: .public)") }
    ) {
        self.gemini = gemini
        if let omlxFactory {
            self.omlxFactory = omlxFactory
        } else if let omlx {
            self.omlxFactory = { _ in omlx }
        } else {
            self.omlxFactory = { config in
                OMLXStyleRewriter(baseURL: config.omlxURL, model: config.omlxModel)
            }
        }
        self.apple = apple
        self.geminiKey = geminiKey
        self.timeout = timeout
        self.listeningTimeouts = listeningTimeouts
        self.log = log
    }

    /// True when `config` asks for a rewrite: any style but "As written",
    /// and a custom style only once it has an instruction.
    public static func rewrites(_ config: SpeakerConfig) -> Bool {
        switch config.effectiveAnnouncementStyle {
        case .verbatim: return false
        case .custom: return !config.effectiveCustomStylePrompt.isEmpty
        default: return true
        }
    }

    public func style(_ text: String, config: SpeakerConfig) async -> String {
        let length = config.effectiveSpeechLength
        guard Self.rewrites(config), let instructions = Self.instructions(for: config) else {
            return GoogleHomeClient.cleanForSpeech(text, length: length)
        }
        if config.effectiveAnnouncementStyle == .listening {
            return await forListening(text, instructions: instructions, config: config)
        }
        if Self.summarises(config), Self.isAlreadyShort(text) {
            return GoogleHomeClient.cleanForSpeech(text, length: length)
        }
        let input = Self.modelInput(text)
        guard !input.isEmpty else { return GoogleHomeClient.cleanForSpeech(text, length: length) }

        switch config.effectiveStyleModel {
        case .gemini:
            let key = geminiKey()?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if key.isEmpty {
                log("Style with Gemini: no Gemini API key saved; using Apple's on-device model.")
            } else if let out = await attempt(gemini, input, instructions, key: key, name: "Gemini", length: length) {
                return out
            }
        case .omlx:
            if let out = await attempt(omlxFactory(config), input, instructions, key: nil, name: "oMLX", length: length) {
                return out
            }
        case .apple:
            break
        }
        if let out = await attempt(apple, input, instructions, key: nil, name: "Apple's on-device model", length: length) {
            return out
        }
        return GoogleHomeClient.cleanForSpeech(text, length: length)
    }

    /// One model, under the time limit; nil when it failed or said nothing
    /// that survives cleaning.
    private func attempt(
        _ model: StyleRewriting, _ input: String, _ instructions: String, key: String?, name: String,
        length: SpeechLength
    ) async -> String? {
        do {
            let raw = try await Self.withTimeLimit(timeout) {
                try await model.rewrite(input, instructions: instructions, apiKey: key)
            }
            let spoken = GoogleHomeClient.cleanForSpeech(raw, length: length)
            if spoken.isEmpty {
                log("\(name) returned nothing to say; trying the next way.")
                return nil
            }
            return spoken
        } catch {
            log("\(name) could not restyle the announcement (\(error.localizedDescription)); trying the next way.")
            return nil
        }
    }

    /// "Written for listening": Gemini (when chosen, with a key) or oMLX
    /// (when chosen), then Apple's model, each under its `listeningTimeouts`;
    /// the first rewrite that keeps every fact and adds none is spoken,
    /// cleaned like any other. Otherwise the reply as written, as "As written"
    /// would say it.
    private func forListening(_ text: String, instructions: String, config: SpeakerConfig) async -> String {
        let length = config.effectiveSpeechLength
        let asWritten = GoogleHomeClient.cleanForSpeech(text, length: length)
        // One or two short sentences: cleaning already says them well, and a
        // model could only change them.
        if Self.isAlreadyShort(text) { return asWritten }
        let input = Self.listeningInput(text, length: length)
        guard !input.isEmpty else { return asWritten }
        switch config.effectiveStyleModel {
        case .gemini:
            let key = geminiKey()?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if key.isEmpty {
                log("Written for listening with Gemini: no Gemini API key saved; using Apple's on-device model.")
            } else if let out = await listen(gemini, input, instructions, key: key, name: "Gemini",
                                             limit: listeningTimeouts.gemini, length: length) {
                return out
            }
        case .omlx:
            if let out = await listen(omlxFactory(config), input, instructions, key: nil, name: "oMLX",
                                      limit: listeningTimeouts.omlx, length: length) {
                return out
            }
        case .apple:
            break
        }
        if let out = await listen(apple, input, instructions, key: nil, name: "Apple's on-device model",
                                  limit: listeningTimeouts.apple, length: length) {
            return out
        }
        log("Written for listening: no rewrite kept every fact; reading the reply as written.")
        return asWritten
    }

    /// One model's rewrite for listening, under the time limit; nil when it
    /// failed, timed out, or did not keep the reply's facts.
    private func listen(
        _ model: StyleRewriting, _ input: String, _ instructions: String, key: String?, name: String,
        limit: Double, length: SpeechLength
    ) async -> String? {
        let started = Date()
        do {
            let raw = try await Self.withTimeLimit(limit) {
                try await model.rewrite(input, instructions: instructions, apiKey: key,
                                        maxOutputTokens: Self.listeningOutputTokens)
            }
            let seconds = String(format: "%.1f", Date().timeIntervalSince(started))
            // Checked as the model wrote it, before cleaning says numbers
            // and names in words.
            let report = ListeningFidelity.check(original: input, rewrite: raw)
            guard report.passes else {
                log("Written for listening: \(name)'s rewrite \(report.summary) facts (\(seconds) s); not used.")
                return nil
            }
            let spoken = GoogleHomeClient.cleanForSpeech(raw, length: length, maxCharacters: Self.listeningCap(length))
            guard !spoken.isEmpty else {
                log("Written for listening: \(name) returned nothing to say.")
                return nil
            }
            log("Written for listening: \(name) rewrote the reply in \(seconds) s.")
            return spoken
        } catch {
            log("Written for listening: \(name) could not rewrite the reply (\(error.localizedDescription)).")
            return nil
        }
    }

    // MARK: Pure rules (tested)

    /// What every style shares: speakable, short, and true to the reply.
    static let baseInstructions = """
        You rewrite a message from a coding assistant into what a smart speaker will say aloud to the person \
        who asked for the work. Reply with only the words to speak: one or two short sentences of plain \
        spoken English. No markdown, lists, code, file paths, URLs, commands or emoji. Keep the facts and \
        never add any. If something failed or needs the person's attention, say so.
        """

    /// "Written for listening": the whole reply, every fact kept, said for
    /// the ear. Worked out on real replies (the flagged clips, where the AI
    /// voice read a markdown table's pipes as "absolute value"); each rule
    /// answers something seen there.
    static let listeningInstructions = """
        You rewrite a message from a coding assistant so that a text-to-speech voice can read it aloud to the \
        person who asked for the work. They will only hear it, never see it.

        Keep every fact: every number, count, name, PR or issue number, version, date, time, result and \
        decision, and anything that failed or needs the person's attention. Do not summarise or leave anything \
        out. Never add anything the message does not say: no new numbers, totals, names, reasons, opinions, \
        conclusions, or outcome words such as passed or failed that it does not use.

        Write it for the ear:
        - Plain spoken sentences only. No markdown, tables, bullet points, headings, emoji, or decorative \
        symbols such as | # * ~ → ≈.
        - Say a table row by row, one sentence per row, naming what each value is. If a table is only numbers, \
        say each row as a short list.
        - A bulleted or numbered list is not a table. Say a list of short items, such as names, as one sentence \
        after the message's own lead-in, joined with commas and "and": "Six Mac jobs are still waiting to start: \
        the Mac build, Atrium, the Courier app, mac-tools, Wand and Code." Never repeat the lead-in or one \
        sentence pattern for each item, and never add a count of the items that the message does not give. \
        When items are long or each holds several facts, give each its own short sentence, worded to fit what \
        that item says.
        - Say a PR or issue number as "PR 6277" or "issue 412", with all of its digits.
        - Name a file by the meaningful part of its file name, never its whole path or its folders. Leave out \
        web addresses.
        - Keep every other name, abbreviation, code, command and version exactly as written: do not expand, \
        translate or spell them out.
        - Round a measurement where the exact digits do not matter to a listener: "51.4s" becomes "about 51 \
        seconds". Keep exact digits for counts, versions, IDs, times and money.
        - Say "19/19" as "19 of 19", and say units in words: seconds, minutes, percent, gigabytes.
        - Keep the message's order and its "I" and "you". Use short sentences.

        Reply with only the rewritten message, and nothing about yourself.
        """

    /// The instruction for `config`'s style; nil for "As written" and for a
    /// custom style without one.
    public static func instructions(for config: SpeakerConfig) -> String? {
        let style: String
        switch config.effectiveAnnouncementStyle {
        case .verbatim: return nil
        case .listening: return listeningInstructions
        case .plain: style = "Summarise what happened plainly and simply."
        case .briefing: style = "Say it as a short status update: what was done, then what is next or needs attention."
        case .casual: style = "Say it warmly and casually, the way a helpful colleague would in passing."
        case .custom:
            let custom = config.effectiveCustomStylePrompt
            guard !custom.isEmpty else { return nil }
            style = "Style: \(custom)"
        }
        return baseInstructions + "\n" + style
    }

    /// The styles that exist to make a reply shorter ("Plain", "Briefing").
    /// "Casual" and a custom style are asked for a voice, so they reword even
    /// a short reply.
    static func summarises(_ config: SpeakerConfig) -> Bool {
        switch config.effectiveAnnouncementStyle {
        case .plain, .briefing: return true
        case .verbatim, .listening, .casual, .custom: return false
        }
    }

    /// The most words a reply can have and still need no summary.
    static let shortReplyWords = 30

    /// True when the whole reply, cleaned for speech, is already one or two
    /// sentences of at most `shortReplyWords` words: what every style asks a
    /// model for. Summarising it can only change what it says. Seen live on
    /// 2026-12-04: "This is a Codex test through Speaker." came back from
    /// Apple's on-device model as "The test failed. You need to check the
    /// results." Judged on the whole reply, never on what the speech length
    /// would keep, so a long reply cut to a headline is still summarised.
    public static func isAlreadyShort(_ text: String) -> Bool {
        // As written: a hash said letter by letter is still one word.
        let spoken = GoogleHomeClient.cleanForSpeech(text, length: .full, sayable: false)
        guard !spoken.isEmpty else { return false }
        // cleanForSpeech leaves one line; split its sentences the way it does.
        let sentences = spoken
            .replacingOccurrences(of: "(?<=[.!?])\\s+", with: "\n", options: .regularExpression)
            .split(separator: "\n").filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
        // Words are counted on the reply as the model would see it too, so a
        // reply past the cleaner's length cap is never mistaken for short.
        let words = max(
            spoken.split(whereSeparator: { $0.isWhitespace }).count,
            modelInput(text).split(whereSeparator: { $0.isWhitespace }).count)
        return sentences.count <= 2 && words <= shortReplyWords
    }

    /// The reply as a model should see it: no code blocks, one line, capped.
    static func modelInput(_ text: String) -> String {
        var s = text.replacingOccurrences(of: "```[\\s\\S]*?```", with: " ", options: .regularExpression)
        s = s.replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return s.count > inputLimit ? String(s.prefix(inputLimit)) : s
    }

    /// The most a rewrite for listening may say: twice the speech length's
    /// cap. It says the part of the reply "As written" would have said
    /// (`listeningInput`), in more words: on James's replies a rewrite ran
    /// 1.0 to 1.2 times as long as the reply, and 1.5 times for a table said
    /// row by row (the style lab, 2026-12-09).
    public static func listeningCap(_ length: SpeechLength) -> Int { length.maxCharacters * 2 }

    /// The reply as a model rewriting it for listening should see it: no
    /// code blocks, a table's rows still one per line, and about what "As
    /// written" would say at this speech length (its cap and a quarter, for
    /// the markdown cleaning removes; at most `inputLimit`), cut at a line,
    /// else a sentence, else a word.
    public static func listeningInput(_ text: String, length: SpeechLength) -> String {
        var s = text.replacingOccurrences(of: "```[\\s\\S]*?```", with: "\n", options: .regularExpression)
        s = s.replacingOccurrences(of: "[ \\t]+", with: " ", options: .regularExpression)
        s = s.replacingOccurrences(of: " ?\n ?", with: "\n", options: .regularExpression)
        s = s.replacingOccurrences(of: "\n{3,}", with: "\n\n", options: .regularExpression)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let cap = min(inputLimit, length.maxCharacters + length.maxCharacters / 4)
        guard s.count > cap else { return s }
        let head = String(s.prefix(cap))
        for boundary in ["\n", ". ", " "] {
            if let r = head.range(of: boundary, options: .backwards),
               head.distance(from: head.startIndex, to: r.lowerBound) > cap / 2 {
                let cut = boundary == ". " ? head[..<r.upperBound] : head[..<r.lowerBound]
                return cut.trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        return head
    }

    /// What `--announce`'s time limit should allow to be spoken for `text` in
    /// `config`'s style. A rewrite for listening can take more words than
    /// the reply took to write (a table said row by row), so half as many
    /// again, up to `listeningCap`.
    public static func spokenForTiming(_ text: String, config: SpeakerConfig) -> String {
        let length = config.effectiveSpeechLength
        let spoken = GoogleHomeClient.cleanForSpeech(text, length: length)
        guard config.effectiveAnnouncementStyle == .listening, rewrites(config) else { return spoken }
        let longer = spoken + " " + spoken.prefix(spoken.count / 2)
        return String(longer.prefix(listeningCap(length)))
    }

    /// Runs `body`, throwing `StyleRewriteError.timedOut` after `seconds`.
    static func withTimeLimit<T: Sendable>(
        _ seconds: Double, _ body: @escaping @Sendable () async throws -> T
    ) async throws -> T {
        try await withThrowingTaskGroup(of: T.self) { group in
            group.addTask { try await body() }
            group.addTask {
                try await Task.sleep(for: .seconds(seconds))
                throw StyleRewriteError.timedOut
            }
            defer { group.cancelAll() }
            guard let first = try await group.next() else { throw StyleRewriteError.timedOut }
            return first
        }
    }
}

// MARK: - Gemini

/// Gemini's text model through the REST API, with the key in a header
/// (never the URL, which ends up in logs).
public struct GeminiStyleRewriter: StyleRewriting {
    /// Fast and stable; thinking is switched off below so it answers well
    /// inside `AnnouncementStylist.modelTimeout`.
    public static let model = "gemini-3.5-flash"
    public static var endpoint: URL {
        URL(string: "https://generativelanguage.googleapis.com/v1beta/models/\(model):generateContent")!
    }

    public typealias Send = @Sendable (URLRequest) async throws -> (Data, URLResponse)

    let send: Send

    public init(send: @escaping Send = { try await URLSession.shared.data(for: $0) }) {
        self.send = send
    }

    public func rewrite(_ text: String, instructions: String, apiKey: String?) async throws -> String {
        try await rewrite(text, instructions: instructions, apiKey: apiKey, maxOutputTokens: nil)
    }

    public func rewrite(_ text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?) async throws -> String {
        guard let apiKey, !apiKey.isEmpty else { throw StyleRewriteError.unavailable("No Gemini API key.") }
        let (data, response) = try await send(Self.request(
            text, instructions: instructions, apiKey: apiKey, maxOutputTokens: maxOutputTokens))
        try GeminiAPI.check(response, data)
        return try Self.parse(data)
    }

    /// A short rewrite (nil `maxOutputTokens`) is a sentence or two; a whole
    /// reply said again gets the room asked for and is held closer to the
    /// text (a lower temperature).
    static func request(_ text: String, instructions: String, apiKey: String,
                        maxOutputTokens: Int? = nil) throws -> URLRequest {
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(apiKey, forHTTPHeaderField: "x-goog-api-key")
        let body: [String: Any] = [
            "systemInstruction": ["parts": [["text": instructions]]],
            "contents": [["role": "user", "parts": [["text": text]]]],
            "generationConfig": [
                "temperature": maxOutputTokens == nil ? 0.4 : 0.2,
                "maxOutputTokens": maxOutputTokens ?? 200,
                "thinkingConfig": ["thinkingBudget": 0],
            ],
        ]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        return request
    }

    /// The text of the first candidate's parts, joined.
    static func parse(_ data: Data) throws -> String {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let candidates = json["candidates"] as? [[String: Any]],
              let content = candidates.first?["content"] as? [String: Any],
              let parts = content["parts"] as? [[String: Any]] else {
            throw StyleRewriteError.badResponse("Gemini's answer had no text.")
        }
        let text = parts.compactMap { $0["text"] as? String }.joined(separator: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { throw StyleRewriteError.badResponse("Gemini's answer had no text.") }
        return text
    }
}

/// What the Gemini API's callers share.
enum GeminiAPI {
    /// Throws for anything but a 2xx, with Google's own message when there
    /// is one ("API key not valid…"), never the key.
    static func check(_ response: URLResponse, _ data: Data) throws {
        guard let http = response as? HTTPURLResponse else { return }
        guard (200..<300).contains(http.statusCode) else {
            throw GeminiAPIError(status: http.statusCode, message: message(in: data))
        }
    }

    /// `{"error": {"message": …}}`, or that inside a list, as the
    /// Interactions API answers (seen live, 2026-10-19).
    static func message(in data: Data) -> String? {
        let json = try? JSONSerialization.jsonObject(with: data)
        let object = (json as? [String: Any]) ?? (json as? [[String: Any]])?.first
        guard let error = object?["error"] as? [String: Any] else { return nil }
        return error["message"] as? String
    }
}

public struct GeminiAPIError: LocalizedError, Equatable {
    public let status: Int
    public let message: String?

    public var errorDescription: String? {
        "Gemini answered \(status)" + (message.map { ": \($0)" } ?? "")
    }
}

// MARK: - Apple on-device

/// Apple's on-device model (FoundationModels), on macOS 26 and later with
/// Apple Intelligence on. Unavailable is an error, so the stylist falls
/// back to the reply as written.
public struct AppleStyleRewriter: StyleRewriting {
    public init() {}

    public func rewrite(_ text: String, instructions: String, apiKey: String?) async throws -> String {
        try await rewrite(text, instructions: instructions, apiKey: apiKey, maxOutputTokens: nil)
    }

    public func rewrite(_ text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?) async throws -> String {
        #if canImport(FoundationModels)
        if #available(macOS 26.0, *) {
            let model = SystemLanguageModel.default
            guard case .available = model.availability else {
                throw StyleRewriteError.unavailable("Apple's on-device model is not available on this Mac.")
            }
            let session = LanguageModelSession(model: model, instructions: instructions)
            // A whole reply said again is held closer to the text; a short
            // rewrite keeps the model's defaults, as before.
            let options = maxOutputTokens.map { GenerationOptions(temperature: 0.2, maximumResponseTokens: $0) }
                ?? GenerationOptions()
            let response = try await session.respond(to: text, options: options)
            return response.content
        }
        #endif
        throw StyleRewriteError.unavailable("Apple's on-device model needs macOS 26 or later.")
    }
}

// MARK: - oMLX (local OpenAI-compatible server)

/// Local oMLX text model over OpenAI-compatible HTTP (`POST /v1/chat/completions`),
/// with optional model auto-discovery via `GET /v1/models` and API key lookup via
/// `OMLX_API_KEY` or `~/.omlx/settings.json` (`auth.api_key`).
public struct OMLXStyleRewriter: StyleRewriting {
    public typealias Send = @Sendable (URLRequest) async throws -> (Data, URLResponse)
    public typealias EnvLookup = @Sendable (String) -> String?
    public typealias FileReader = @Sendable (URL) -> Data?

    /// Non-chat model types skipped when auto-discovering a chat model from `/v1/models`.
    static let nonChatModelTypes: Set<String> = ["audio_tts", "audio_stt", "embedding", "reranker"]

    let baseURLString: String?
    let configuredModel: String?
    let send: Send
    let env: EnvLookup
    let homeDirectory: URL
    let readFile: FileReader

    public init(
        baseURL: String? = nil,
        model: String? = nil,
        send: @escaping Send = { try await URLSession.shared.data(for: $0) },
        env: @escaping EnvLookup = { ProcessInfo.processInfo.environment[$0] },
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser,
        readFile: @escaping FileReader = { try? Data(contentsOf: $0) }
    ) {
        self.baseURLString = baseURL
        self.configuredModel = model
        self.send = send
        self.env = env
        self.homeDirectory = homeDirectory
        self.readFile = readFile
    }

    public func rewrite(_ text: String, instructions: String, apiKey: String?) async throws -> String {
        try await rewrite(text, instructions: instructions, apiKey: apiKey, maxOutputTokens: nil)
    }

    public func rewrite(_ text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?) async throws -> String {
        let baseURL = try Self.normalizedBaseURL(baseURLString)
        let resolvedKey = resolveAPIKey(explicit: apiKey, baseURL: baseURL)
        let modelID = try await resolveModel(baseURL: baseURL, apiKey: resolvedKey)
        let request = try Self.chatCompletionsRequest(
            baseURL: baseURL,
            model: modelID,
            text: text,
            instructions: instructions,
            apiKey: resolvedKey,
            maxOutputTokens: maxOutputTokens
        )
        let (data, response) = try await send(request)
        try Self.checkHTTP(response, data)
        return try Self.parseChatCompletion(data)
    }

    /// Normalizes a configured base URL by trimming whitespace and trailing
    /// slashes and appending `/v1` when not already present. Blank or nil
    /// defaults to `SpeakerConfig.defaultOMLXURL`.
    public static func normalizedBaseURL(_ raw: String?) throws -> URL {
        let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let candidate = trimmed.isEmpty ? SpeakerConfig.defaultOMLXURL : trimmed
        var stripped = candidate
        while stripped.hasSuffix("/") { stripped.removeLast() }
        guard let url = URL(string: stripped),
              let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = url.host, !host.isEmpty else {
            throw StyleRewriteError.unavailable("Invalid oMLX server URL: \(candidate)")
        }
        let path = url.path
        if path == "/v1" || path.hasSuffix("/v1") {
            return url
        }
        return url.appendingPathComponent("v1")
    }

    /// Validation message for an `omlx_url` setting; nil when empty (uses default)
    /// or valid `http://` / `https://` URL with a host.
    public static func urlProblem(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        do {
            _ = try normalizedBaseURL(trimmed)
            return nil
        } catch {
            return "The oMLX server URL must start with http:// or https:// (like \(SpeakerConfig.defaultOMLXURL)), not \(trimmed)"
        }
    }

    /// Whether `url` targets this Mac's loopback interface.
    public static func isLoopbackURL(_ url: URL) -> Bool {
        guard let host = url.host?.lowercased() else { return false }
        return host == "127.0.0.1" || host == "localhost" || host == "::1"
    }

    /// Resolves the oMLX API key in priority order:
    /// 1. Explicit `apiKey` parameter (if non-empty)
    /// 2. `OMLX_API_KEY` environment variable
    /// 3. `~/.omlx/settings.json` (`auth.api_key`) — loopback URLs only
    /// 4. `nil` (omit `Authorization` header)
    func resolveAPIKey(explicit: String?, baseURL: URL? = nil) -> String? {
        if let explicit = explicit?.trimmingCharacters(in: .whitespacesAndNewlines), !explicit.isEmpty {
            return explicit
        }
        if let fromEnv = env("OMLX_API_KEY")?.trimmingCharacters(in: .whitespacesAndNewlines), !fromEnv.isEmpty {
            return fromEnv
        }
        if let baseURL, !Self.isLoopbackURL(baseURL) {
            return nil
        }
        let settingsURL = homeDirectory
            .appendingPathComponent(".omlx", isDirectory: true)
            .appendingPathComponent("settings.json")
        if let data = readFile(settingsURL),
           let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let auth = json["auth"] as? [String: Any],
           let fileKey = (auth["api_key"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
           !fileKey.isEmpty {
            return fileKey
        }
        return nil
    }

    /// Uses configured `omlx_model` when non-empty, otherwise fetches
    /// `GET <baseURL>/models` and selects the first chat-capable model.
    private func resolveModel(baseURL: URL, apiKey: String?) async throws -> String {
        let explicit = configuredModel?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !explicit.isEmpty {
            return explicit
        }
        let request = Self.modelsRequest(baseURL: baseURL, apiKey: apiKey)
        let (data, response) = try await send(request)
        try Self.checkHTTP(response, data)
        return try Self.parseFirstChatModel(data)
    }

    static func modelsRequest(baseURL: URL, apiKey: String?) -> URLRequest {
        var request = URLRequest(url: baseURL.appendingPathComponent("models"))
        request.httpMethod = "GET"
        if let apiKey, !apiKey.isEmpty {
            request.setValue("Bearer \(apiKey)", forHTTPHeaderField: "Authorization")
        }
        return request
    }

    static func parseFirstChatModel(_ data: Data) throws -> String {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let models = json["data"] as? [[String: Any]] else {
            throw StyleRewriteError.badResponse("oMLX /models response had no model list.")
        }
        for entry in models {
            guard let rawID = entry["id"] as? String else { continue }
            let id = rawID.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !id.isEmpty else { continue }
            if let rawType = entry["model_type"] as? String {
                let normalizedType = rawType.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                if nonChatModelTypes.contains(normalizedType) {
                    continue
                }
            }
            return id
        }
        throw StyleRewriteError.unavailable("No chat model available on oMLX server.")
    }

    static func chatCompletionsRequest(
        baseURL: URL,
        model: String,
        text: String,
        instructions: String,
        apiKey: String?,
        maxOutputTokens: Int? = nil
    ) throws -> URLRequest {
        let endpoint = baseURL
            .appendingPathComponent("chat")
            .appendingPathComponent("completions")
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if let apiKey, !apiKey.isEmpty {
            request.setValue("Bearer \(apiKey)", forHTTPHeaderField: "Authorization")
        }
        let body: [String: Any] = [
            "model": model,
            "messages": [
                ["role": "system", "content": instructions],
                ["role": "user", "content": text],
            ],
            "temperature": maxOutputTokens == nil ? 0.4 : 0.2,
            "max_tokens": maxOutputTokens ?? 200,
        ]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        return request
    }

    /// Extracts `choices[0].message.content`, strips `<think>...</think>`
    /// reasoning blocks (and any unclosed `<think>` tail), and trims whitespace.
    static func parseChatCompletion(_ data: Data) throws -> String {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let choices = json["choices"] as? [[String: Any]],
              let message = choices.first?["message"] as? [String: Any],
              let content = message["content"] as? String else {
            throw StyleRewriteError.badResponse("oMLX's answer had no text.")
        }
        let cleaned = stripThinkBlocks(content)
        guard !cleaned.isEmpty else {
            throw StyleRewriteError.badResponse("oMLX's answer had no text.")
        }
        return cleaned
    }

    /// Removes `<think>...</think>` blocks (case-insensitive, across newlines)
    /// and any unclosed trailing `<think>...` block so reasoning text is never spoken.
    public static func stripThinkBlocks(_ text: String) -> String {
        var out = text.replacingOccurrences(
            of: "(?is)<think>.*?</think>",
            with: "",
            options: .regularExpression
        )
        out = out.replacingOccurrences(
            of: "(?is)<think>.*$",
            with: "",
            options: .regularExpression
        )
        return out.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    static func checkHTTP(_ response: URLResponse, _ data: Data) throws {
        guard let http = response as? HTTPURLResponse else { return }
        guard (200..<300).contains(http.statusCode) else {
            throw OMLXAPIError(status: http.statusCode, message: errorMessage(in: data))
        }
    }

    private static func errorMessage(in data: Data) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        if let error = object["error"] as? [String: Any], let msg = error["message"] as? String {
            return msg
        }
        if let detail = object["detail"] as? String {
            return detail
        }
        return nil
    }
}

public struct OMLXAPIError: LocalizedError, Equatable, Sendable {
    public let status: Int
    public let message: String?

    public var errorDescription: String? {
        "oMLX answered \(status)" + (message.map { ": \($0)" } ?? "")
    }
}
