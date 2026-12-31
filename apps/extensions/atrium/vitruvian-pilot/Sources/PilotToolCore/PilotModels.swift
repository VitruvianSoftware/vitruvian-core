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
import FreefallCore

/// Where Pilot's model comes from: the panel's Provider picker.
public enum ModelProvider: String, CaseIterable, Sendable {
    case ollama, omlx, agy
    case claudeCode = "claude-code"
    case copilot
    /// The ChatGPT plan through the Codex CLI (`chatgpt:`).
    case chatgpt
    case anthropic, openai, gemini, openrouter
    /// Freefall's Vercel AI Gateway and OpenSky's TrustedRouter and Azure
    /// OpenAI: one key each.
    case vercel, trustedrouter, azure
    /// Gemini's computer-use model (Freefall's `gemini-computer-use:`).
    case geminiComputerUse = "gemini-computer-use"
    /// Anything else, typed as vendor:model.
    case other

    public var title: String {
        switch self {
        case .ollama: return "On this Mac: Ollama"
        case .omlx: return "On this Mac: oMLX"
        case .agy: return "Antigravity (agy)"
        case .claudeCode: return "Claude Code"
        case .copilot: return "GitHub Copilot"
        case .chatgpt: return "ChatGPT plan (Codex)"
        case .anthropic: return "Anthropic"
        case .openai: return "OpenAI"
        case .gemini: return "Gemini"
        case .openrouter: return "OpenRouter"
        case .vercel: return "Vercel AI Gateway"
        case .trustedrouter: return "TrustedRouter"
        case .azure: return "Azure OpenAI"
        case .geminiComputerUse: return "Gemini Computer Use"
        case .other: return "Other (type vendor:model)"
        }
    }

    /// The spec's vendor (`vendor:model`); none for Other.
    public var vendor: String? { self == .other ? nil : rawValue }

    /// Read from this Mac while Pilot runs (its models, or whether it is
    /// installed), not a fixed list.
    public var isLive: Bool { [.ollama, .omlx, .agy, .claudeCode, .copilot, .chatgpt, .vercel, .trustedrouter].contains(self) }

    /// The model is typed (an Azure deployment has the name its owner gave it).
    public var typesModel: Bool { self == .other || self == .azure }

    /// An agent harness on the person's own sign-in, run in a sandbox.
    public var isHarness: Bool { [.agy, .claudeCode, .copilot, .chatgpt].contains(self) }

    /// The provider a spec belongs to.
    public static func of(_ spec: String) -> ModelProvider {
        let vendor = spec.split(separator: ":", maxSplits: 1).first.map {
            $0.trimmingCharacters(in: .whitespaces).lowercased()
        } ?? ""
        switch vendor {
        case "claude": return .anthropic
        case "google": return .gemini
        default: return ModelProvider(rawValue: vendor).flatMap { $0 == .other ? nil : $0 } ?? .other
        }
    }

    /// The model part of a spec.
    public static func model(_ spec: String) -> String {
        spec.split(separator: ":", maxSplits: 1).dropFirst().first.map {
            $0.trimmingCharacters(in: .whitespaces)
        } ?? ""
    }
}

/// One provider's models, or why there are none.
public struct ProviderModels: Equatable, Sendable {
    public var models: [String]
    /// Why the list is empty or stale: "not running", "not installed".
    public var problem: String?
    public init(models: [String], problem: String? = nil) {
        self.models = models
        self.problem = problem
    }
}

/// The models each provider offers, read from this Mac for Ollama, oMLX and
/// agy, fixed for the cloud vendors.
public enum PilotModels {
    /// Atrium shows at most 64 options in a picker.
    public static let maxModels = 60

    /// Claude Code's models (it has no list command): Sonnet first.
    public static let claudeCodeModels = ["claude-sonnet-5-5", "claude-opus-5-5", "claude-haiku-5-5", "claude-fable-5-2"]
    /// Copilot picks its own model with auto; another is typed under Other.
    public static let copilotModels = ["auto"]

    /// Helium Medium: the lowest agy tier that aimed right on a 7680-wide
    /// screen (Low missed; measured 2026-12-18).
    public static let agyDefault = "gemini-helium-medium"
    /// The gateways' first picks: Freefall's own example for Vercel, and
    /// TrustedRouter's router (it picks a model per request).
    public static let vercelDefault = "google/gemini-3.1-flash-lite"
    public static let trustedRouterDefault = "trustedrouter/auto"
    /// OpenSky's one-click local model: small, reads screenshots, 1.9 GB.
    public static let localStarter = "qwen3-vl:2b-instruct"
    public static let localStarterSize = "1.9 GB"

    /// One line of Ollama's `/api/pull` stream: its status and how far it is
    /// (0...1, when it says), or its error.
    public static func pullProgress(_ line: Data) -> (status: String, fraction: Double?, error: String?)? {
        guard let j = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { return nil }
        if let e = j["error"] as? String { return (status: "", fraction: nil, error: e) }
        let status = j["status"] as? String ?? ""
        let done = (j["completed"] as? NSNumber)?.doubleValue
        let total = (j["total"] as? NSNumber)?.doubleValue
        let fraction = done.flatMap { d in total.flatMap { $0 > 0 ? min(1, d / $0) : nil } }
        return (status: status, fraction: fraction, error: nil)
    }

    /// The default computer-use model. Freefall 0.3.1 went to the smaller
    /// `gemini-3.5-flash-lite`; Pilot keeps the newer one, as its brain does
    /// (`gemini_computer_use.rs`).
    public static let geminiComputerUseDefault = "gemini-4-neon"

    /// The cloud vendors' models: Freefall's own default for each
    /// (`BrainLaunch.providers`), and for Anthropic the current Claude family.
    public static func fixed(_ provider: ModelProvider) -> [String] {
        var out: [String] = []
        if let vendor = provider.vendor,
           let def = BrainLaunch.providers.first(where: { $0.vendor == vendor })?.defaultModel {
            out.append(def)
        }
        if provider == .geminiComputerUse { out.append(geminiComputerUseDefault) }
        if provider == .anthropic {
            out += ["claude-sonnet-5-5", "claude-opus-5-5", "claude-fable-5-2", "claude-haiku-5-5"]
        }
        return out.reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
    }

    /// The models the picker offers for `provider` (`current` kept when it
    /// is not listed), at most `maxModels`.
    public static func options(_ provider: ModelProvider, lists: [String: ProviderModels], current: String?) -> [String] {
        var models = provider.isLive ? (lists[provider.rawValue]?.models ?? []) : fixed(provider)
        if let current, !current.isEmpty, !models.contains(current) { models.insert(current, at: 0) }
        return Array(models.prefix(maxModels))
    }

    /// The model a provider starts on when it is picked.
    public static func defaultModel(_ provider: ModelProvider, lists: [String: ProviderModels]) -> String? {
        switch provider {
        case .ollama:
            let models = lists[provider.rawValue]?.models ?? []
            return models.contains(AgentModels.defaultModelName) ? AgentModels.defaultModelName : models.first
        case .agy:
            let models = lists[provider.rawValue]?.models ?? []
            return models.contains(agyDefault) ? agyDefault : models.first
        case .claudeCode, .copilot, .chatgpt:
            return lists[provider.rawValue]?.models.first
        case .vercel:
            let models = lists[provider.rawValue]?.models ?? []
            return models.contains(vercelDefault) ? vercelDefault : models.first
        case .trustedrouter:
            let models = lists[provider.rawValue]?.models ?? []
            return models.contains(trustedRouterDefault) ? trustedRouterDefault : models.first
        case .azure:
            return nil
        case .omlx:
            return lists[provider.rawValue]?.models.first
        case .other:
            return nil
        default:
            return fixed(provider).first
        }
    }

    // MARK: - Reading the lists (pure)

    /// Ollama's `/api/tags`, keeping models whose `/api/show` capabilities
    /// include vision (`capabilities`: name -> list); a model with no answer
    /// is kept (an older Ollama does not say).
    public static func ollamaModels(tags: Data, capabilities: [String: [String]]) -> [String] {
        guard let json = try? JSONSerialization.jsonObject(with: tags) as? [String: Any],
              let models = json["models"] as? [[String: Any]] else { return [] }
        return models.compactMap { $0["name"] as? String }
            .filter { name in capabilities[name].map { $0.contains("vision") } ?? true }
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }

    /// oMLX's `/v1/models`, without its speech, voice and embedding models.
    public static func omlxModels(_ data: Data) -> [String] {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let models = json["data"] as? [[String: Any]] else { return [] }
        let notChat = ["tts", "asr", "whisper", "parakeet", "embed", "speech", "voice"]
        return models.compactMap { $0["id"] as? String }
            .filter { id in !notChat.contains { id.lowercased().contains($0) } }
    }

    /// `agy models`: one `id<TAB>name` line per model, without the
    /// orchestrators (agents that hand work to other agents, not models).
    public static func agyModels(_ output: String) -> [String] {
        output.split(whereSeparator: \.isNewline).compactMap { line in
            let id = line.split(separator: "\t", maxSplits: 1).first.map(String.init)?
                .trimmingCharacters(in: .whitespaces) ?? ""
            guard !id.isEmpty, !id.contains(" "), !id.contains("orchestrator"),
                  id.hasPrefix("gemini") || id.hasPrefix("claude") || id.hasPrefix("gpt") else { return nil }
            return id
        }
    }

    /// A gateway's `/v1/models` (OpenAI's shape), keeping models that read
    /// images: Vercel tags them `vision`, TrustedRouter lists `image` among
    /// `architecture.input_modalities`. `first` comes first, then the big
    /// labs' models, then the rest, each in the list's own order.
    public static func gatewayModels(_ data: Data, first: String) -> [String] {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let models = json["data"] as? [[String: Any]] else { return [] }
        let seeing = models.compactMap { m -> String? in
            guard let id = m["id"] as? String, !id.isEmpty, id.count <= 128 else { return nil }
            let tags = m["tags"] as? [String] ?? []
            let inputs = (m["architecture"] as? [String: Any])?["input_modalities"] as? [String] ?? []
            let kind = m["type"] as? String
            guard tags.contains("vision") || inputs.contains("image"), kind == nil || kind == "language" else { return nil }
            return id
        }
        let labs = ["anthropic/", "google/", "openai/", "trustedrouter/"]
        let big = seeing.filter { id in labs.contains { id.hasPrefix($0) } && id != first }
        let rest = seeing.filter { id in !labs.contains { id.hasPrefix($0) } && id != first }
        return (seeing.contains(first) ? [first] : []) + big + rest
    }

    /// `pilot-brain chatgpt status`: "default" (Codex picks a model the plan
    /// includes) and the models Codex offers, once it is signed in with
    /// ChatGPT; else why not.
    public static func chatgptModels(_ status: Data) -> ProviderModels {
        guard let json = try? JSONSerialization.jsonObject(with: status) as? [String: Any] else {
            return ProviderModels(models: [], problem: "could not ask Codex")
        }
        switch json["signIn"] as? String {
        case "chatgpt":
            let listed = (json["models"] as? [String]) ?? []
            return ProviderModels(models: ["default"] + listed.filter { $0 != "default" })
        case "api-key":
            return ProviderModels(models: [], problem: "Codex uses an API key; sign in with ChatGPT")
        case "signed-out":
            return ProviderModels(models: [], problem: "not signed in")
        case "missing":
            return ProviderModels(models: [], problem: "not installed")
        default:
            return ProviderModels(models: [], problem: "could not tell if Codex is signed in")
        }
    }

    /// Whether the panel offers Sign in with ChatGPT: Codex is installed
    /// and not on a ChatGPT sign-in (its status has been read).
    public static func needsChatGPTSignIn(_ lists: [String: ProviderModels]) -> Bool {
        guard let list = lists[ModelProvider.chatgpt.rawValue] else { return false }
        return list.models.isEmpty && list.problem != "not installed"
    }

    /// The sign-in link in a line `codex login` printed, only when it is
    /// OpenAI's own sign-in page over HTTPS (Freefall's `signInPage`).
    public static func signInLink(in line: String) -> URL? {
        for word in line.split(whereSeparator: { $0.isWhitespace || "\"'<>".contains($0) }) {
            guard word.hasPrefix("https://"),
                  let url = URL(string: String(word).trimmingCharacters(in: CharacterSet(charactersIn: ".,;)"))),
                  url.scheme == "https", url.host?.lowercased() == "auth.openai.com", url.user == nil, url.port == nil
            else { continue }
            return url
        }
        return nil
    }

    // MARK: - Reading the lists (this Mac)

    /// Reads every live provider's list (seconds; off the main thread) and
    /// hands them to `done`, keyed by provider.
    /// With `includeAgy`, also the slow ones: agy, and the ChatGPT plan
    /// through `brain` (`bin/pilot-brain`).
    public static func readAll(includeAgy: Bool = true, brain: String? = nil,
                               done: @escaping @Sendable ([String: ProviderModels]) -> Void) {
        DispatchQueue.global(qos: .utility).async {
            var out: [String: ProviderModels] = [:]
            out[ModelProvider.ollama.rawValue] = readOllama()
            out[ModelProvider.omlx.rawValue] = readOMLX()
            if includeAgy { out[ModelProvider.agy.rawValue] = readAgy() }
            if includeAgy, let brain { out[ModelProvider.chatgpt.rawValue] = readChatGPT(brain) }
            out[ModelProvider.vercel.rawValue] = readGateway("https://ai-gateway.vercel.sh/v1/models", first: vercelDefault)
            out[ModelProvider.trustedrouter.rawValue] = readGateway("https://api.trustedrouter.com/v1/models",
                                                                   first: trustedRouterDefault)
            out[ModelProvider.claudeCode.rawValue] = installed(
                ["/opt/homebrew/bin/claude", "/usr/local/bin/claude", NSHomeDirectory() + "/.local/bin/claude"],
                models: claudeCodeModels)
            out[ModelProvider.copilot.rawValue] = installed(copilotPrograms(), models: copilotModels)
            done(out)
        }
    }

    static func get(_ url: URL, headers: [String: String] = [:], body: Data? = nil, timeout: TimeInterval = 3) -> Data? {
        var req = URLRequest(url: url, timeoutInterval: timeout)
        headers.forEach { req.setValue($1, forHTTPHeaderField: $0) }
        if let body {
            req.httpMethod = "POST"
            req.httpBody = body
        }
        let box = DataBox()
        let done = DispatchSemaphore(value: 0)
        URLSession.shared.dataTask(with: req) { data, response, _ in
            if (response as? HTTPURLResponse)?.statusCode == 200 { box.data = data }
            done.signal()
        }.resume()
        _ = done.wait(timeout: .now() + timeout + 1)
        return box.data
    }

    final class DataBox: @unchecked Sendable { var data: Data? }

    static func readOllama() -> ProviderModels {
        let base = URL(string: "http://127.0.0.1:11434/api/")!
        guard let tags = get(base.appendingPathComponent("tags")) else {
            return ProviderModels(models: [], problem: "not running")
        }
        let names = ollamaModels(tags: tags, capabilities: [:])
        var caps: [String: [String]] = [:]
        for name in names {
            let body = try? JSONSerialization.data(withJSONObject: ["model": name])
            if let d = get(base.appendingPathComponent("show"), headers: ["Content-Type": "application/json"], body: body),
               let j = try? JSONSerialization.jsonObject(with: d) as? [String: Any],
               let c = j["capabilities"] as? [String] {
                caps[name] = c
            }
        }
        let models = ollamaModels(tags: tags, capabilities: caps)
        return ProviderModels(models: models, problem: models.isEmpty ? "no model that reads screenshots" : nil)
    }

    static func readOMLX() -> ProviderModels {
        let env = AgentModels.brainEnv(for: "omlx:any")
        guard let base = env["FREEFALL_OPENAI_COMPATIBLE_BASE_URL"], let url = URL(string: base + "/models") else {
            return ProviderModels(models: [], problem: "not installed")
        }
        let headers = env["OPENAI_COMPATIBLE_API_KEY"].map { ["Authorization": "Bearer \($0)"] } ?? [:]
        guard let data = get(url, headers: headers) else { return ProviderModels(models: [], problem: "not running") }
        let models = omlxModels(data)
        return ProviderModels(models: models, problem: models.isEmpty ? "no chat model" : nil)
    }

    /// A harness's fixed models when one of `programs` is installed.
    public static func installed(_ programs: [String], models: [String]) -> ProviderModels {
        programs.contains { FileManager.default.isExecutableFile(atPath: $0) }
            ? ProviderModels(models: models)
            : ProviderModels(models: [], problem: "not installed")
    }

    /// Copilot's native program in npx's cache (as the brain finds it).
    static func copilotPrograms() -> [String] {
        let cache = URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent(".npm/_npx")
        let dirs = (try? FileManager.default.contentsOfDirectory(at: cache, includingPropertiesForKeys: nil)) ?? []
        return dirs.map { $0.appendingPathComponent("node_modules/@github/copilot-darwin-arm64/copilot").path }
    }

    /// A gateway's public model list (no key needed to read it).
    static func readGateway(_ url: String, first: String) -> ProviderModels {
        guard let u = URL(string: url), let data = get(u, timeout: 8) else {
            return ProviderModels(models: [], problem: "could not reach it")
        }
        let models = gatewayModels(data, first: first)
        return ProviderModels(models: models, problem: models.isEmpty ? "no model that reads screenshots" : nil)
    }

    static func readChatGPT(_ brain: String) -> ProviderModels {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: brain)
        p.arguments = ["chatgpt", "status"]
        let out = Pipe()
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        guard (try? p.run()) != nil else { return ProviderModels(models: [], problem: "could not ask Codex") }
        let deadline = Date().addingTimeInterval(30)
        while p.isRunning, Date() < deadline { usleep(50_000) }
        if p.isRunning { p.terminate() }
        return chatgptModels(out.fileHandleForReading.readDataToEndOfFile())
    }

    static func readAgy() -> ProviderModels {
        let agy = URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent(".local/bin/agy")
        guard FileManager.default.isExecutableFile(atPath: agy.path) else {
            return ProviderModels(models: [], problem: "not installed")
        }
        let p = Process()
        p.executableURL = agy
        p.arguments = ["models"]
        let out = Pipe()
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        guard (try? p.run()) != nil else { return ProviderModels(models: [], problem: "not installed") }
        let deadline = Date().addingTimeInterval(20)
        while p.isRunning, Date() < deadline { usleep(50_000) }
        if p.isRunning { p.terminate() }
        let text = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        let models = agyModels(text)
        return ProviderModels(models: models, problem: models.isEmpty ? "not signed in (run agy once)" : nil)
    }
}
