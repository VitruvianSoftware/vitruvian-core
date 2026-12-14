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

import AgentTelemetry
import ColabGPU
import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
#if canImport(FoundationModels)
import FoundationModels
#endif

/// Something that turns instructions and a prompt into text: Apple Intelligence, a
/// subscription CLI, or an API.
public protocol MeetingTextGenerating: Sendable {
    /// Who wrote the notes, for "Notes written by …".
    var credit: String { get }
    /// The most transcript characters one call takes; longer transcripts are done in parts.
    var maxTranscriptChars: Int { get }
    func generate(instructions: String, prompt: String) async throws -> String
}

public enum MeetingNotesError: Error, LocalizedError, Equatable {
    case unavailable(String)
    case failed(String)
    case declined(String)
    case nothingToSummarize

    public var errorDescription: String? {
        switch self {
        case .unavailable(let why): return why
        case .failed(let why): return why
        case .declined(let why): return why
        case .nothingToSummarize: return "There is no transcript to write notes from yet"
        }
    }
}

/// Builds the prompts, runs one call or several (for long transcripts and small models), and
/// reads the model's JSON back into `MeetingNotes`.
public enum MeetingNotesWriter {
    public static let notesInstructions = """
        You write notes for a recorded meeting from its transcript. Each transcript line starts with \
        [mm:ss] and the speaker's name. "You" is the person who recorded the meeting; the other names are \
        the other participants. Use only what the transcript says: never invent names, dates, numbers or \
        tasks, and leave a list empty when the meeting had none. Write in the same language as the \
        transcript. Answer with one JSON object and nothing else.
        """

    public static let partInstructions = """
        You take notes on one part of a longer meeting. Each line starts with [mm:ss] and the speaker's \
        name; "You" is the person who recorded it. Write terse bullet notes: each topic with the [mm:ss] \
        time it starts, decisions, action items with who owns them, and names, numbers and dates exactly \
        as said. Use only what this part says. Write in the language of the text. No preamble.
        """

    static let jsonShape = """
        {"title": "short specific title, at most 8 words", "summary": "two to four sentences on the main \
        topics and outcomes", "keyPoints": ["..."], "decisions": ["..."], "actionItems": [{"task": "...", \
        "owner": "who, if said", "due": "when, if said"}], "chapters": [{"start": "mm:ss", "title": "two to \
        five words", "summary": "one sentence"}]}
        """

    /// Transcript lines as notes providers read them, long turns split at 600 characters.
    public static func transcriptLines(meeting: MeetingRecord, segments: [MeetingSegment]) -> [String] {
        MeetingFormat.turns(segments, meeting: meeting).flatMap { turn -> [String] in
            let head = "[\(MeetingFormat.clock(turn.startMs))] \(turn.speakerName): "
            var lines: [String] = []
            var rest = Substring(turn.text)
            while rest.count > 600 {
                let cut = rest.prefix(600)
                let end = cut.lastIndex(of: " ") ?? cut.endIndex
                lines.append(head + rest[rest.startIndex..<end])
                rest = rest[end...].drop { $0 == " " }
            }
            if !rest.isEmpty { lines.append(head + rest) }
            return lines
        }
    }

    /// Consecutive lines grouped into parts of at most `maxChars`.
    public static func parts(_ lines: [String], maxChars: Int) -> [String] {
        var out: [String] = []
        var current = ""
        for line in lines {
            if !current.isEmpty && current.count + line.count + 1 > maxChars {
                out.append(current)
                current = ""
            }
            current += current.isEmpty ? line : "\n" + line
        }
        if !current.isEmpty { out.append(current) }
        return out
    }

    static func finalPrompt(meeting: MeetingRecord, speakers: [String], body: String) -> String {
        var prompt = "Meeting length: \(MeetingFormat.duration(meeting.durationMs))."
        if !speakers.isEmpty { prompt += " Speakers: \(speakers.joined(separator: ", "))." }
        if let app = meeting.app, !app.isEmpty { prompt += " Call app: \(app)." }
        if !meeting.attendees.isEmpty {
            prompt += " Invited (the calendar event's guests; \"Them\" lines may be any of them): "
                + meeting.attendees.joined(separator: ", ") + "."
        }
        prompt += "\n\nAnswer with only a JSON object shaped like:\n\(jsonShape)\n\n\(body)"
        return prompt
    }

    public static func write(meeting: MeetingRecord, segments: [MeetingSegment],
                             generator: any MeetingTextGenerating, provider: SummaryProviderKind,
                             model: String?, now: Date,
                             progress: (@Sendable (String) -> Void)? = nil) async throws -> MeetingNotes {
        let lines = transcriptLines(meeting: meeting, segments: segments)
        guard !lines.isEmpty else { throw MeetingNotesError.nothingToSummarize }
        let speakers = MeetingFormat.speakerNames(MeetingFormat.turns(segments, meeting: meeting))
        let limit = max(1_000, generator.maxTranscriptChars)
        let transcript = lines.joined(separator: "\n")

        let body: String
        if transcript.count <= limit {
            body = "Meeting transcript:\n\n" + transcript
        } else {
            var notes = try await summarizeParts(parts(lines, maxChars: limit), generator: generator,
                                                 label: "Part", progress: progress)
            // Keep condensing until the notes fit one call (a small model and a long meeting).
            var rounds = 0
            while notes.joined(separator: "\n\n").count > limit && rounds < 3 {
                rounds += 1
                let grouped = parts(notes, maxChars: limit)
                notes = try await summarizeParts(grouped, generator: generator, label: "Notes group",
                                                 progress: progress)
            }
            var joined = notes.joined(separator: "\n\n")
            if joined.count > limit { joined = String(joined.prefix(limit)) }
            body = "Notes on consecutive parts of the meeting, in order:\n\n" + joined
        }
        progress?("Writing notes…")
        let reply = try await generator.generate(instructions: notesInstructions,
                                                 prompt: finalPrompt(meeting: meeting, speakers: speakers, body: body))
        let notes = parse(reply, provider: provider, model: model, now: now)
        guard !notes.isEmpty || !notes.title.isEmpty else {
            throw MeetingNotesError.failed("The notes provider answered with nothing")
        }
        return notes
    }

    private static func summarizeParts(_ parts: [String], generator: any MeetingTextGenerating, label: String,
                                       progress: (@Sendable (String) -> Void)?) async throws -> [String] {
        var notes: [String] = []
        for (index, part) in parts.enumerated() {
            try Task.checkCancellation()
            progress?("Reading part \(index + 1) of \(parts.count)…")
            let text = try await generator.generate(
                instructions: partInstructions,
                prompt: "\(label) \(index + 1) of \(parts.count):\n\n\(part)"
            )
            notes.append("\(label) \(index + 1):\n\(text.trimmingCharacters(in: .whitespacesAndNewlines))")
        }
        return notes
    }

    // MARK: Reading the answer

    /// The model's JSON, read leniently; an answer that is not JSON becomes the summary.
    public static func parse(_ reply: String, provider: SummaryProviderKind, model: String?, now: Date) -> MeetingNotes {
        var notes = MeetingNotes(provider: provider.rawValue, model: model?.isEmpty == true ? nil : model,
                                 generatedAt: now)
        guard let object = jsonObject(in: reply) else {
            notes.summary = stripFences(reply)
            return notes
        }
        notes.title = String(MeetingFormat.oneLine(string(object["title"])).prefix(120))
        notes.summary = string(object["summary"]).trimmingCharacters(in: .whitespacesAndNewlines)
        notes.keyPoints = strings(object["keyPoints"] ?? object["key_points"])
        notes.decisions = strings(object["decisions"])
        notes.actionItems = list(object["actionItems"] ?? object["action_items"]).compactMap { item -> MeetingActionItem? in
            if let text = item as? String, !text.isEmpty { return MeetingActionItem(task: text) }
            guard let dict = item as? [String: Any] else { return nil }
            let task = string(dict["task"] ?? dict["text"] ?? dict["item"])
            guard !task.isEmpty else { return nil }
            let owner = string(dict["owner"] ?? dict["assignee"])
            let due = string(dict["due"] ?? dict["deadline"])
            return MeetingActionItem(task: task, owner: owner.isEmpty ? nil : owner, due: due.isEmpty ? nil : due)
        }
        notes.chapters = list(object["chapters"]).compactMap { item -> MeetingChapter? in
            guard let dict = item as? [String: Any] else { return nil }
            let title = string(dict["title"] ?? dict["name"])
            guard !title.isEmpty else { return nil }
            var start: Int64 = 0
            if let ms = dict["startMs"] as? NSNumber {
                start = ms.int64Value
            } else if let text = (dict["start"] as? String) ?? (dict["time"] as? String),
                      let ms = MeetingFormat.parseClock(text.trimmingCharacters(in: CharacterSet(charactersIn: "[] "))) {
                start = ms
            } else if let seconds = dict["start"] as? NSNumber {
                start = Int64(seconds.doubleValue * 1_000)
            }
            let summary = string(dict["summary"])
            return MeetingChapter(startMs: start, title: title, summary: summary.isEmpty ? nil : summary)
        }.sorted { $0.startMs < $1.startMs }
        return notes
    }

    static func jsonObject(in text: String) -> [String: Any]? {
        guard let start = text.firstIndex(of: "{"), let end = text.lastIndex(of: "}"), start < end else { return nil }
        let candidate = String(text[start...end])
        return (try? JSONSerialization.jsonObject(with: Data(candidate.utf8))) as? [String: Any]
    }

    static func stripFences(_ text: String) -> String {
        text.components(separatedBy: "\n")
            .filter { !$0.trimmingCharacters(in: .whitespaces).hasPrefix("```") }
            .joined(separator: "\n")
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func string(_ value: Any?) -> String {
        switch value {
        case let text as String: return text.trimmingCharacters(in: .whitespacesAndNewlines)
        case let number as NSNumber: return number.stringValue
        default: return ""
        }
    }

    private static func list(_ value: Any?) -> [Any] {
        value as? [Any] ?? []
    }

    private static func strings(_ value: Any?) -> [String] {
        list(value).compactMap { item -> String? in
            let text: String
            if let dict = item as? [String: Any] {
                text = string(dict["text"] ?? dict["point"] ?? dict["decision"])
            } else {
                text = string(item)
            }
            return text.isEmpty ? nil : text
        }
    }
}

// MARK: - Providers

/// Apple Intelligence through FoundationModels (macOS 26), on this Mac.
public enum AppleIntelligence {
    /// nil when Apple Intelligence can write notes here; otherwise why not, in a few words.
    public static var unavailableReason: String? {
        #if canImport(FoundationModels)
        if #available(macOS 26.0, *) {
            let model = SystemLanguageModel.default
            if model.isAvailable { return nil }
            if case .unavailable(let reason) = model.availability {
                return "Apple Intelligence is unavailable (\(reason))"
            }
            return "Apple Intelligence is unavailable"
        }
        #endif
        return "Apple Intelligence needs macOS 26 or later"
    }

    public static var isAvailable: Bool { unavailableReason == nil }
}

public struct AppleIntelligenceGenerator: MeetingTextGenerating {
    public init() {}

    public var credit: String { "Apple Intelligence on this Mac" }
    /// The on-device model reads about 4,096 tokens, instructions and answer included.
    public var maxTranscriptChars: Int { 6_000 }

    public func generate(instructions: String, prompt: String) async throws -> String {
        #if canImport(FoundationModels)
        if #available(macOS 26.0, *) {
            // Instructions go in the prompt: the plainest call the framework offers.
            let session = LanguageModelSession()
            let response = try await session.respond(to: instructions + "\n\n" + prompt)
            return response.content
        }
        #endif
        throw MeetingNotesError.unavailable(AppleIntelligence.unavailableReason ?? "Apple Intelligence is unavailable")
    }
}

/// A subscription CLI, run headless: `claude -p` (Claude Code) or `agy -p` (Antigravity).
public struct CLITextGenerator: MeetingTextGenerating {
    public enum Tool: String, Sendable {
        case claude
        case antigravity
    }

    public let tool: Tool
    public let executable: URL
    public let model: String
    public let runner: any ColabCommandRunning
    public let timeout: TimeInterval

    public init(tool: Tool, executable: URL, model: String, runner: any ColabCommandRunning = ProcessColabRunner(),
                timeout: TimeInterval = 900) {
        self.tool = tool
        self.executable = executable
        self.model = model
        self.runner = runner
        self.timeout = timeout
    }

    public var credit: String {
        let name = tool == .claude ? "Claude Code" : "Antigravity"
        return model.isEmpty ? name : "\(name) (\(model))"
    }

    public var maxTranscriptChars: Int { 300_000 }

    public func arguments(prompt: String) -> [String] {
        switch tool {
        case .claude:
            var args = ["-p", "--output-format", "json"]
            if !model.isEmpty { args += ["--model", model] }
            return args
        case .antigravity:
            var args = ["-p", prompt, "--output-format", "json", "--print-timeout", "\(Int(timeout))s"]
            if !model.isEmpty { args += ["--model", model] }
            return args
        }
    }

    public func generate(instructions: String, prompt: String) async throws -> String {
        let full = instructions + "\n\n" + prompt
        // An empty folder, so the CLI picks up no project of the person's.
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-scribe-notes",
                                                                                   isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let environment = tool == .claude ? ClaudeQuotaReader.cliEnvironment() : AntigravityQuotaReader.cliEnvironment()
        let result = try await runner.run(
            executable: executable.path,
            arguments: arguments(prompt: full),
            environment: environment,
            workingDirectory: folder,
            stdinData: tool == .claude ? Data(full.utf8) : nil,
            timeout: timeout,
            onOutputLine: nil
        )
        return try Self.read(result, tool: tool)
    }

    static func read(_ result: ColabCommandResult, tool: Tool) throws -> String {
        let out = result.stdout.trimmingCharacters(in: .whitespacesAndNewlines)
        let name = tool == .claude ? "Claude Code" : "Antigravity"
        if let object = MeetingNotesWriter.jsonObject(in: out) {
            switch tool {
            case .claude:
                let text = object["result"] as? String ?? ""
                if (object["is_error"] as? Bool) == true {
                    throw MeetingNotesError.failed("\(name): \(text.isEmpty ? "failed" : String(text.prefix(300)))")
                }
                if !text.isEmpty { return text }
            case .antigravity:
                let inner = object["result"] as? [String: Any] ?? object
                if let text = inner["response"] as? String, !text.isEmpty { return text }
                if let error = inner["error"] as? String, !error.isEmpty {
                    throw MeetingNotesError.failed("\(name): \(String(error.prefix(300)))")
                }
            }
        }
        if result.exitCode != 0 {
            let detail = [result.stderr, result.stdout]
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .first { !$0.isEmpty } ?? "exit \(result.exitCode)"
            throw MeetingNotesError.failed("\(name) failed: \(String(detail.prefix(300)))")
        }
        guard !out.isEmpty else { throw MeetingNotesError.failed("\(name) answered with nothing") }
        return out
    }
}

/// Anthropic's Messages API with an API key.
public struct AnthropicGenerator: MeetingTextGenerating {
    public static let endpoint = URL(string: "https://api.anthropic.com/v1/messages")!
    /// Models that take server-side refusal fallback (`fallbacks: "default"`).
    static let fallbackModels: Set<String> = [
        "claude-fable-5-2", "claude-fable-5-1", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5",
    ]

    public let apiKey: String
    public let model: String
    public let session: URLSession

    public init(apiKey: String, model: String, session: URLSession = .shared) {
        self.apiKey = apiKey
        self.model = model
        self.session = session
    }

    public var credit: String { "Anthropic (\(model))" }
    public var maxTranscriptChars: Int { 400_000 }

    public func request(instructions: String, prompt: String) throws -> URLRequest {
        var request = URLRequest(url: Self.endpoint, timeoutInterval: 600)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "content-type")
        request.setValue(apiKey, forHTTPHeaderField: "x-api-key")
        request.setValue("2026-10-21", forHTTPHeaderField: "anthropic-version")
        var body: [String: Any] = [
            "model": model,
            "max_tokens": 16_000,
            "system": instructions,
            "messages": [["role": "user", "content": prompt]],
        ]
        if Self.fallbackModels.contains(model) {
            request.setValue("server-side-fallback-2026-07-01", forHTTPHeaderField: "anthropic-beta")
            body["fallbacks"] = "default"
        }
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        return request
    }

    public func generate(instructions: String, prompt: String) async throws -> String {
        let (data, response) = try await session.data(for: try request(instructions: instructions, prompt: prompt))
        let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        try HTTPReply.check(response, object: object, provider: "Anthropic")
        if object["stop_reason"] as? String == "refusal" {
            throw MeetingNotesError.declined("Claude declined to write notes for this meeting")
        }
        let text = (object["content"] as? [[String: Any]] ?? [])
            .filter { $0["type"] as? String == "text" }
            .compactMap { $0["text"] as? String }
            .joined()
        guard !text.isEmpty else { throw MeetingNotesError.failed("Anthropic answered with no text") }
        return text
    }
}

/// OpenAI's Chat Completions shape: OpenAI, OpenRouter and Ollama.
public struct OpenAICompatibleGenerator: MeetingTextGenerating {
    public let baseURL: URL
    public let apiKey: String?
    public let model: String
    public let name: String
    public let maxTranscriptChars: Int
    public let session: URLSession

    public init(baseURL: URL, apiKey: String?, model: String, name: String, maxTranscriptChars: Int,
                session: URLSession = .shared) {
        self.baseURL = baseURL
        self.apiKey = apiKey
        self.model = model
        self.name = name
        self.maxTranscriptChars = maxTranscriptChars
        self.session = session
    }

    public var credit: String { "\(name) (\(model))" }

    public func request(instructions: String, prompt: String) throws -> URLRequest {
        var request = URLRequest(url: baseURL.appendingPathComponent("chat/completions"), timeoutInterval: 600)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if let apiKey, !apiKey.isEmpty {
            request.setValue("Bearer \(apiKey)", forHTTPHeaderField: "Authorization")
        }
        request.setValue("Vitruvian Scribe", forHTTPHeaderField: "X-Title")
        let body: [String: Any] = [
            "model": model,
            "messages": [
                ["role": "system", "content": instructions],
                ["role": "user", "content": prompt],
            ],
        ]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        return request
    }

    public func generate(instructions: String, prompt: String) async throws -> String {
        let (data, response) = try await session.data(for: try request(instructions: instructions, prompt: prompt))
        let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        try HTTPReply.check(response, object: object, provider: name)
        let choices = object["choices"] as? [[String: Any]] ?? []
        let message = choices.first?["message"] as? [String: Any]
        guard let text = message?["content"] as? String, !text.isEmpty else {
            throw MeetingNotesError.failed("\(name) answered with no text")
        }
        return text
    }
}

/// Google's Gemini API with an API key.
public struct GeminiGenerator: MeetingTextGenerating {
    public let apiKey: String
    public let model: String
    public let session: URLSession

    public init(apiKey: String, model: String, session: URLSession = .shared) {
        self.apiKey = apiKey
        self.model = model
        self.session = session
    }

    public var credit: String { "Google Gemini (\(model))" }
    public var maxTranscriptChars: Int { 400_000 }

    public func request(instructions: String, prompt: String) throws -> URLRequest {
        let escaped = model.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? model
        guard let url = URL(string: "https://generativelanguage.googleapis.com/v1beta/models/\(escaped):generateContent")
        else { throw MeetingNotesError.failed("Bad Gemini model name \(model)") }
        var request = URLRequest(url: url, timeoutInterval: 600)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(apiKey, forHTTPHeaderField: "x-goog-api-key")
        let body: [String: Any] = [
            "systemInstruction": ["parts": [["text": instructions]]],
            "contents": [["role": "user", "parts": [["text": prompt]]]],
        ]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        return request
    }

    public func generate(instructions: String, prompt: String) async throws -> String {
        let (data, response) = try await session.data(for: try request(instructions: instructions, prompt: prompt))
        let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        try HTTPReply.check(response, object: object, provider: "Gemini")
        let candidates = object["candidates"] as? [[String: Any]] ?? []
        let content = candidates.first?["content"] as? [String: Any]
        let text = (content?["parts"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String }.joined()
        guard !text.isEmpty else { throw MeetingNotesError.failed("Gemini answered with no text") }
        return text
    }
}

enum HTTPReply {
    /// Throws the provider's own error message for a non-2xx answer.
    static func check(_ response: URLResponse, object: [String: Any], provider: String) throws {
        guard let http = response as? HTTPURLResponse else { return }
        guard !(200..<300).contains(http.statusCode) else { return }
        var message = ""
        if let error = object["error"] as? [String: Any] {
            message = error["message"] as? String ?? ""
        } else if let error = object["error"] as? String {
            message = error
        }
        if message.isEmpty { message = HTTPURLResponse.localizedString(forStatusCode: http.statusCode) }
        let hint = http.statusCode == 401 || http.statusCode == 403 ? " Check the API key in Scribe Settings." : ""
        throw MeetingNotesError.failed("\(provider) error \(http.statusCode): \(String(message.prefix(300))).\(hint)")
    }
}

/// Picks the notes provider the settings name.
public enum MeetingNotesProviders {
    /// The provider that will actually write notes: Automatic becomes Apple Intelligence or nothing.
    public static func effectiveKind(_ settings: MeetingSettings,
                                     appleIntelligenceAvailable: Bool = AppleIntelligence.isAvailable)
        -> SummaryProviderKind? {
        switch settings.summaryProvider {
        case .automatic: return appleIntelligenceAvailable ? .appleIntelligence : nil
        case .off: return nil
        default: return settings.summaryProvider
        }
    }

    /// A generator for `kind`, or an error saying what is missing.
    public static func generator(for kind: SummaryProviderKind, settings: MeetingSettings, secrets: SecretStore,
                                 runner: any ColabCommandRunning = ProcessColabRunner(),
                                 session: URLSession = .shared) throws -> any MeetingTextGenerating {
        let model = settings.summaryModel(for: kind)
        switch kind {
        case .automatic, .appleIntelligence:
            if let why = AppleIntelligence.unavailableReason { throw MeetingNotesError.unavailable(why) }
            return AppleIntelligenceGenerator()
        case .claudeCode:
            guard let exe = ClaudeQuotaReader.findClaudeExecutable() else {
                throw MeetingNotesError.unavailable("Claude Code is not installed: no `claude` command was found")
            }
            return CLITextGenerator(tool: .claude, executable: exe, model: model, runner: runner)
        case .antigravity:
            guard let exe = AntigravityQuotaReader.findAgyExecutable() else {
                throw MeetingNotesError.unavailable("Antigravity is not installed: no `agy` command was found")
            }
            return CLITextGenerator(tool: .antigravity, executable: exe, model: model, runner: runner)
        case .anthropic:
            return AnthropicGenerator(apiKey: try key(kind, secrets), model: model, session: session)
        case .openAI:
            return OpenAICompatibleGenerator(baseURL: URL(string: "https://api.openai.com/v1")!,
                                             apiKey: try key(kind, secrets), model: model, name: "OpenAI",
                                             maxTranscriptChars: 300_000, session: session)
        case .gemini:
            return GeminiGenerator(apiKey: try key(kind, secrets), model: model, session: session)
        case .openRouter:
            return OpenAICompatibleGenerator(baseURL: URL(string: "https://openrouter.ai/api/v1")!,
                                             apiKey: try key(kind, secrets), model: model, name: "OpenRouter",
                                             maxTranscriptChars: 150_000, session: session)
        case .ollama:
            var base = settings.ollamaBaseURL.trimmingCharacters(in: .whitespacesAndNewlines)
            if base.isEmpty { base = MeetingSettings().ollamaBaseURL }
            while base.hasSuffix("/") { base.removeLast() }
            guard let url = URL(string: base.hasSuffix("/v1") ? base : base + "/v1") else {
                throw MeetingNotesError.unavailable("The Ollama address \(base) is not a URL")
            }
            // Ollama's default context is small, so long meetings are summarised in parts.
            return OpenAICompatibleGenerator(baseURL: url, apiKey: nil, model: model, name: "Ollama",
                                             maxTranscriptChars: 12_000, session: session)
        case .off:
            throw MeetingNotesError.unavailable("Meeting notes are turned off")
        }
    }

    private static func key(_ kind: SummaryProviderKind, _ secrets: SecretStore) throws -> String {
        guard let key = secrets.key(for: kind) else {
            let name = kind.title.replacingOccurrences(of: " API key", with: "")
            throw MeetingNotesError.unavailable("Add your \(name) API key in Scribe Settings › Meetings")
        }
        return key
    }
}
