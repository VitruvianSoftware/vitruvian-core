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
import VitruvianToolProtocol

/// Atomic persistence for `<ToolData>/companion/settings.json` beside `profile.json`.
public struct CompanionSettingsStore: Sendable {
    public let directory: URL

    public init(toolDataDirectory: URL) {
        self.directory = toolDataDirectory.appendingPathComponent("companion", isDirectory: true)
    }

    public init(companionDirectory: URL) {
        self.directory = companionDirectory
    }

    public var settingsURL: URL { directory.appendingPathComponent("settings.json") }

    /// Loads saved companion image settings, falling back cleanly to defaults if missing or corrupt.
    public func load() -> CompanionImageSettings {
        guard let data = try? Data(contentsOf: settingsURL),
              let decoded = try? JSONDecoder().decode(CompanionImageSettings.self, from: data)
        else { return CompanionImageSettings() }
        return decoded.sanitized()
    }

    /// Saves `settings` atomically via temp file + replace.
    @discardableResult
    public func save(_ settings: CompanionImageSettings) throws -> CompanionImageSettings {
        let fm = FileManager.default
        try fm.createDirectory(at: directory, withIntermediateDirectories: true)
        let clean = settings.sanitized()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(clean)
        let tempURL = directory.appendingPathComponent(".settings.json.tmp-\(UUID().uuidString)")
        do {
            try data.write(to: tempURL, options: [])
            if fm.fileExists(atPath: settingsURL.path) {
                _ = try fm.replaceItemAt(settingsURL, withItemAt: tempURL)
            } else {
                try fm.moveItem(at: tempURL, to: settingsURL)
            }
        } catch {
            try? fm.removeItem(at: tempURL)
            throw error
        }
        return clean
    }
}

/// Discovered image models for one provider (`pilot-brain image models`).
public struct CompanionImageModelList: Codable, Equatable, Sendable {
    public var models: [String]
    public var defaultModel: String
    public var problem: String?

    enum CodingKeys: String, CodingKey {
        case models
        case defaultModel = "default"
        case problem
    }

    public init(models: [String] = [], defaultModel: String = "", problem: String? = nil) {
        self.models = models
        self.defaultModel = defaultModel
        self.problem = problem
    }

    public static func decode(_ data: Data) -> CompanionImageModelList? {
        try? JSONDecoder().decode(CompanionImageModelList.self, from: data)
    }
}

/// Metadata printed by `pilot-brain image generate`.
public struct CompanionImageGenerationOutput: Codable, Equatable, Sendable {
    public var model: String
    public var hasAlphaHint: Bool

    enum CodingKeys: String, CodingKey {
        case model
        case hasAlphaHint = "has_alpha_hint"
    }

    public init(model: String, hasAlphaHint: Bool) {
        self.model = model
        self.hasAlphaHint = hasAlphaHint
    }
}

/// A generated or uploaded companion preview awaiting user confirmation (Apply / Try again / Cancel).
public struct CompanionDraft: Equatable, Sendable {
    public var profile: CompanionProfile
    /// Processed 256x256 RGBA PNG bytes when `profile.mode == .image`.
    public var avatarPNG: Data?
    /// Compact `< 40 KB` base64 PNG data URI for Atrium's inline `ImageBlock`.
    public var previewDataURI: String?
    /// Which synthesis tier created the companion's metadata, or `nil` for direct uploads.
    public var designSource: CompanionDesignSource?
    /// Variation counter incremented on "Try again".
    public var variation: Int
    /// Concise engine badge shown on the draft card (e.g. `"Living Character"`, `"Gemini (gemini-nano-banana-3)"`).
    public var engineLabel: String

    public init(
        profile: CompanionProfile,
        avatarPNG: Data? = nil,
        previewDataURI: String? = nil,
        designSource: CompanionDesignSource? = nil,
        variation: Int = 0,
        engineLabel: String
    ) {
        self.profile = profile
        self.avatarPNG = avatarPNG
        self.previewDataURI = previewDataURI
        self.designSource = designSource
        self.variation = variation
        self.engineLabel = engineLabel
    }
}

/// Lifecycle of an in-progress or pending companion draft preview.
public enum CompanionDraftPhase: Equatable, Sendable {
    case idle
    case generating(prompt: String, engine: CompanionImageEngine, status: String)
    case ready(CompanionDraft)
    case failed(prompt: String, engine: CompanionImageEngine, error: String)
}

/// Complete UI and configuration state for Companion Studio (shared by the island panel and Settings panel).
public struct CompanionStudioState: Equatable, Sendable {
    /// Fallback Gemini model shown in the `Auto (Latest: ...)` label before discovery completes.
    public static let geminiFallbackModel = "gemini-nano-banana-3"

    /// Whether the collapsible Companion Studio section is open inside the island panel.
    public var isOpen: Bool = false
    /// Currently active companion profile (persisted at `<ToolData>/companion/profile.json`).
    public var activeProfile: CompanionProfile = .default
    /// Cached compact `< 40 KB` preview URI of the active companion.
    public var activePreviewDataURI: String?
    /// Persisted image engine / model / custom URL configuration.
    public var settings: CompanionImageSettings = CompanionImageSettings()
    /// Current text in Companion Studio's description field.
    public var promptText: String = ""
    /// Active draft preview state (rendered whenever non-idle, including after in-chat prompts).
    public var draft: CompanionDraftPhase = .idle
    /// True only when macOS 15.1+ Apple Image Playground reports available at runtime.
    public var imagePlaygroundAvailable: Bool = false
    /// Discovered image models keyed by `CompanionImageEngine.rawValue`.
    public var imageModels: [String: CompanionImageModelList] = [:]
    /// True when the active engine's Keychain key exists under `dev.vitruvian.pilot`.
    public var hasEngineKey: Bool = false
    /// Concise feedback message shown after actions like Apply, Reset, or invalid URL entry.
    public var statusMessage: String?
    /// True while the 4-second on-screen overlay test is playing.
    public var testingOnScreen: Bool = false

    public init() {}

    /// Image engines offered in the picker (`apple-playground` omitted unless available at runtime).
    public var availableEngines: [CompanionImageEngine] {
        CompanionImageEngine.allCases.filter { engine in
            engine != .applePlayground || imagePlaygroundAvailable
        }
    }

    public var isGenerating: Bool {
        if case .generating = draft { return true }
        return false
    }

    public var hasDraftBanner: Bool {
        draft != .idle
    }

    /// True when the active engine shares a Keychain API key account with Pilot's planner models.
    public var keyReusedFromPilot: Bool {
        guard hasEngineKey else { return false }
        switch settings.engine {
        case .gemini, .openai, .openrouter: return true
        case .living, .applePlayground, .ollama, .omlx, .custom: return false
        }
    }

    /// Human-readable label for the currently active companion's engine.
    public var activeEngineLabel: String {
        if activeProfile.isDefault {
            return "Default orange droplet"
        }
        return Self.displayEngineLabel(for: activeProfile.engineUsed)
    }

    /// Formats a stored `engineUsed` identifier (e.g. `"living"`, `"gemini:gemini-nano-banana-3"`, `"upload"`) for display.
    public static func displayEngineLabel(for engineUsed: String) -> String {
        let trimmed = engineUsed.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return CompanionImageEngine.living.shortTitle }
        if trimmed == "upload" { return "Uploaded image" }
        if let exact = CompanionImageEngine(rawValue: trimmed) {
            return exact.shortTitle
        }
        let parts = trimmed.split(separator: ":", maxSplits: 1)
        if parts.count == 2,
           let eng = CompanionImageEngine(rawValue: String(parts[0])) {
            let model = String(parts[1]).trimmingCharacters(in: .whitespaces)
            return model.isEmpty ? eng.shortTitle : "\(eng.shortTitle) (\(model))"
        }
        return trimmed
    }

    /// Hint text shown below the Image Engine picker explaining how the selected engine works.
    public static func engineHint(for engine: CompanionImageEngine) -> String {
        switch engine {
        case .living:
            return "Free, built-in 60 Hz animated character. No API key or extra downloads needed."
        case .applePlayground:
            return "Free on-device 3D and illustration art through Apple Image Playground."
        case .ollama:
            return "Runs locally on this Mac through Ollama. No API key or cloud fees."
        case .omlx:
            return "Runs locally on this Mac using your oMLX settings (~/.omlx). No cloud fees."
        case .gemini:
            return "Auto uses Gemini's latest image model with native transparent backgrounds. Needs a Gemini API key."
        case .openai:
            return "Generates transparent PNG stickers with OpenAI (gpt-image-1). Needs an OpenAI API key."
        case .openrouter:
            return "Uses image-output models on OpenRouter. Needs an OpenRouter API key."
        case .custom:
            return "Any HTTPS or local loopback OpenAI-compatible /v1/images/generations endpoint."
        }
    }

    /// Safe, deduplicated choice options (capped at `UILimits.maxChoiceOptions`) for the active engine's model picker.
    public func modelOptions(for engine: CompanionImageEngine) -> [UIChoiceOption] {
        var options: [UIChoiceOption] = []
        var seen = Set<String>()

        func appendOption(value: String, title: String) {
            let cleanVal = CompanionProfile.sanitizeSingleLine(value, maxLength: UILimits.maxChoiceValueLength)
            guard !cleanVal.isEmpty, cleanVal.unicodeScalars.count <= UILimits.maxChoiceValueLength,
                  seen.insert(cleanVal).inserted,
                  options.count < UILimits.maxChoiceOptions
            else { return }
            options.append(UIChoiceOption(value: cleanVal, title: .plain(title)))
        }

        let currentPinned = settings.engine == engine
            ? CompanionProfile.sanitizeSingleLine(settings.model, maxLength: UILimits.maxChoiceValueLength)
            : ""
        let list = imageModels[engine.rawValue]

        switch engine {
        case .living, .applePlayground, .custom:
            return []

        case .gemini:
            let resolvedLatest = (list?.defaultModel.isEmpty == false ? list!.defaultModel : Self.geminiFallbackModel)
            appendOption(value: "auto", title: "Auto (Latest: \(resolvedLatest))")
            if !currentPinned.isEmpty, currentPinned.lowercased() != "auto" {
                appendOption(value: currentPinned, title: currentPinned)
            }
            for model in list?.models ?? [] {
                appendOption(value: model, title: model)
            }
            return options

        case .openai:
            if !currentPinned.isEmpty {
                appendOption(value: currentPinned, title: currentPinned)
            }
            for model in engine.fixedModels {
                appendOption(value: model, title: model)
            }
            return options

        case .openrouter:
            if !currentPinned.isEmpty {
                appendOption(value: currentPinned, title: currentPinned)
            }
            let def = (list?.defaultModel.isEmpty == false ? list!.defaultModel : engine.defaultModel)
            if !def.isEmpty {
                appendOption(value: def, title: def)
            }
            for model in list?.models ?? [] {
                appendOption(value: model, title: model)
            }
            return options

        case .ollama, .omlx:
            if !currentPinned.isEmpty {
                appendOption(value: currentPinned, title: currentPinned)
            }
            if let def = list?.defaultModel, !def.isEmpty {
                appendOption(value: def, title: def)
            }
            for model in list?.models ?? [] {
                appendOption(value: model, title: model)
            }
            return options
        }
    }

    /// Selected value matching one of `modelOptions(for:)` when rendered as a `choice` block.
    public func selectedModelChoiceValue(for engine: CompanionImageEngine) -> String {
        let clean = CompanionProfile.sanitizeSingleLine(settings.model, maxLength: UILimits.maxChoiceValueLength)
        switch engine {
        case .gemini:
            return clean.isEmpty || clean.lowercased() == "auto" ? "auto" : clean
        default:
            if !clean.isEmpty { return clean }
            return modelOptions(for: engine).first?.value ?? engine.defaultModel
        }
    }

    // MARK: - State Transitions

    public mutating func toggleOpen() {
        isOpen.toggle()
    }

    public mutating func openStudio() {
        isOpen = true
    }

    /// Updates the on-screen size for custom companions.
    public mutating func selectSize(_ size: CompanionSize) {
        settings.size = size
        statusMessage = activeProfile.isDefault
            ? "Companion size set to \(size.title) (applies to custom companions)."
            : "Companion size set to \(size.title)."
    }

    /// Switches the active image engine, setting a sensible default model for that engine.
    public mutating func selectEngine(_ engine: CompanionImageEngine, hasKey: Bool) {
        let resolvedEngine = (engine == .applePlayground && !imagePlaygroundAvailable) ? .living : engine
        let changed = settings.engine != resolvedEngine
        settings.engine = resolvedEngine
        hasEngineKey = hasKey
        statusMessage = nil
        if changed {
            if let list = imageModels[resolvedEngine.rawValue], !list.defaultModel.isEmpty, resolvedEngine != .gemini {
                settings.model = list.defaultModel
            } else {
                settings.model = resolvedEngine.defaultModel
            }
        }
    }

    public mutating func selectModel(_ model: String) {
        let clean = CompanionProfile.sanitizeSingleLine(model, maxLength: CompanionImageSettings.maxModelLength)
        if settings.engine == .gemini, clean.isEmpty || clean.lowercased() == "auto" {
            settings.model = "auto"
        } else {
            settings.model = clean
        }
        statusMessage = nil
    }

    /// Updates `settings.baseURL` after validating HTTPS or loopback HTTP.
    /// Returns `true` if accepted (including empty string to clear), `false` if rejected.
    @discardableResult
    public mutating func setBaseURL(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            settings.baseURL = ""
            statusMessage = nil
            return true
        }
        guard CompanionImageSettings.isValidBaseURL(trimmed) else {
            statusMessage = "Base URL must use https:// or local loopback http:// (127.0.0.1, localhost, [::1])."
            return false
        }
        settings.baseURL = String(trimmed.prefix(CompanionImageSettings.maxBaseURLLength))
        statusMessage = "Custom base URL saved."
        return true
    }

    public mutating func beginGenerating(prompt: String, engine: CompanionImageEngine, status: String? = nil) {
        let cleanPrompt = CompanionProfile.sanitizeSingleLine(prompt, maxLength: CompanionProfile.maxPromptLength)
        promptText = cleanPrompt
        let defaultStatus: String
        switch engine {
        case .living: defaultStatus = "Designing your Living Character preview…"
        case .applePlayground: defaultStatus = "Waiting for Apple Image Playground…"
        default: defaultStatus = "Generating companion image with \(engine.shortTitle)…"
        }
        draft = .generating(prompt: cleanPrompt, engine: engine, status: status ?? defaultStatus)
        statusMessage = nil
    }

    public mutating func finishGenerating(_ readyDraft: CompanionDraft) {
        draft = .ready(readyDraft)
        statusMessage = nil
    }

    public mutating func failGenerating(prompt: String, engine: CompanionImageEngine, error: String) {
        let cleanError = CompanionProfile.sanitizeSingleLine(error, maxLength: 300)
        draft = .failed(
            prompt: CompanionProfile.sanitizeSingleLine(prompt, maxLength: CompanionProfile.maxPromptLength),
            engine: engine,
            error: cleanError.isEmpty ? "Image generation failed." : cleanError
        )
    }

    /// Commits a `.ready` draft into `activeProfile`, returning the applied draft (or `nil` if no draft was ready).
    @discardableResult
    public mutating func applyDraft(activePreviewDataURI: String? = nil) -> CompanionDraft? {
        guard case .ready(let ready) = draft else { return nil }
        activeProfile = ready.profile.sanitized()
        self.activePreviewDataURI = activePreviewDataURI ?? ready.previewDataURI
        draft = .idle
        statusMessage = "Applied companion: \(activeProfile.name)."
        return ready
    }

    public mutating func cancelDraft() {
        draft = .idle
    }

    public mutating func applyReset(defaultPreviewDataURI: String? = nil) {
        activeProfile = .default
        activePreviewDataURI = defaultPreviewDataURI
        draft = .idle
        statusMessage = "Restored Pilot's default orange droplet companion."
    }

    public mutating func updateModelList(_ list: CompanionImageModelList, for engine: CompanionImageEngine) {
        imageModels[engine.rawValue] = list
        if settings.engine == engine, settings.model.isEmpty, engine != .gemini, !list.defaultModel.isEmpty {
            settings.model = list.defaultModel
        }
    }
}

// MARK: - `pilot-brain` CLI Bridges (`ask`, `image models`, `image generate`)

public enum CompanionBrainCLIError: Error, Equatable, LocalizedError, Sendable {
    case launchFailed(String)
    case timedOut(String)
    case commandFailed(String)
    case invalidOutput(String)

    public var errorDescription: String? {
        switch self {
        case .launchFailed(let msg): return "Could not run pilot-brain: \(msg)"
        case .timedOut(let msg): return msg
        case .commandFailed(let msg): return msg
        case .invalidOutput(let msg): return msg
        }
    }
}

/// Runs `pilot-brain ask` (tier-2 companion synthesis) and `pilot-brain image models|generate`
/// with strictly scoped per-provider Keychain / oMLX environments.
public enum CompanionBrainCLI {
    /// Environment keys scrubbed before injecting only the selected provider's credential.
    private static let providerSecretKeys: [String] = [
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "OPENAI_API_KEY",
        "OPENROUTER_API_KEY",
        "CUSTOM_IMAGE_API_KEY",
        "ANTHROPIC_API_KEY",
        "CLAUDE_API_KEY",
        "DEEPSEEK_API_KEY",
        "AI_GATEWAY_API_KEY",
        "TRUSTEDROUTER_API_KEY",
        "AZURE_OPENAI_API_KEY",
        "OPENAI_COMPATIBLE_API_KEY",
    ]

    /// Builds a minimal, scoped environment for `pilot-brain ask <model>`.
    public static func askEnvironment(
        model: String,
        base: [String: String],
        key: (String) -> String?,
        omlxHome: URL = AgentModels.defaultOMLXHome,
        preferences: PilotPreferences = PilotPreferences()
    ) -> [String: String] {
        var env = base
        for secretKey in providerSecretKeys {
            env.removeValue(forKey: secretKey)
        }
        env.removeValue(forKey: "FREEFALL_OPENAI_COMPATIBLE_BASE_URL")
        if let keyName = AgentModels.keyName(for: model), let value = key(keyName), !value.isEmpty {
            env[keyName] = value
        }
        env.merge(AgentModels.brainEnv(for: model, omlxHome: omlxHome)) { _, new in new }
        if !preferences.azureResource.isEmpty {
            env["FREEFALL_AZURE_BASE_URL"] = preferences.azureResource
        }
        return env
    }

    /// Builds a minimal, scoped environment for `pilot-brain image models|generate`,
    /// injecting ONLY the credential needed by `engine` (plus `~/.omlx` settings for `.omlx`).
    public static func imageEnvironment(
        engine: CompanionImageEngine,
        base: [String: String],
        key: (String) -> String?,
        omlxHome: URL = AgentModels.defaultOMLXHome
    ) -> [String: String] {
        var env = base
        for secretKey in providerSecretKeys {
            env.removeValue(forKey: secretKey)
        }
        switch engine {
        case .gemini, .openai, .openrouter, .custom:
            if let keyName = engine.keyName, let value = key(keyName), !value.isEmpty {
                env[keyName] = value
            }
        case .omlx:
            env.merge(AgentModels.brainEnv(for: "omlx:any", omlxHome: omlxHome)) { _, new in new }
        case .ollama, .living, .applePlayground:
            break
        }
        return env
    }

    /// Runs `pilot-brain ask <active-model> <prompt>` for Tier-2 companion design synthesis.
    public static func ask(
        brainPath: String,
        model: String,
        instructions: String,
        prompt: String,
        baseEnv: [String: String] = ProcessInfo.processInfo.environment,
        key: (String) -> String?,
        omlxHome: URL = AgentModels.defaultOMLXHome,
        preferences: PilotPreferences = PilotPreferences(),
        timeout: TimeInterval = 25
    ) throws -> String {
        let spec = AgentModels.brainSpec(for: model)
        guard AgentModels.valid(spec) else {
            throw CompanionBrainCLIError.commandFailed("Invalid model spec for companion synthesis.")
        }
        let combined = instructions + "\n\n" + prompt
        let env = askEnvironment(
            model: model,
            base: baseEnv,
            key: key,
            omlxHome: omlxHome,
            preferences: preferences
        )
        let result = try runProcess(
            executable: brainPath,
            arguments: ["ask", spec, combined],
            environment: env,
            timeout: timeout
        )
        if result.status == 0 {
            let reply = String(decoding: result.stdout, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            if !reply.isEmpty { return reply }
            throw CompanionBrainCLIError.invalidOutput("Model returned an empty reply.")
        }
        let errText = String(decoding: result.stderr, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        throw CompanionBrainCLIError.commandFailed(errText.isEmpty ? "pilot-brain ask failed (exit \(result.status))." : errText)
    }

    /// Runs `pilot-brain image models --provider <engine> [--base-url <url>]`.
    public static func listImageModels(
        brainPath: String,
        engine: CompanionImageEngine,
        baseURL: String? = nil,
        baseEnv: [String: String] = ProcessInfo.processInfo.environment,
        key: (String) -> String?,
        omlxHome: URL = AgentModels.defaultOMLXHome,
        timeout: TimeInterval = 15
    ) -> CompanionImageModelList {
        guard let provider = engine.brainProviderName else {
            return CompanionImageModelList()
        }
        var args = ["image", "models", "--provider", provider]
        if let trimmed = baseURL?.trimmingCharacters(in: .whitespacesAndNewlines), !trimmed.isEmpty {
            args += ["--base-url", trimmed]
        }
        let env = imageEnvironment(engine: engine, base: baseEnv, key: key, omlxHome: omlxHome)
        do {
            let result = try runProcess(executable: brainPath, arguments: args, environment: env, timeout: timeout)
            if result.status == 0, let parsed = CompanionImageModelList.decode(result.stdout) {
                return parsed
            }
            let errText = String(decoding: result.stderr, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            return CompanionImageModelList(
                models: engine.fixedModels,
                defaultModel: engine.defaultModel,
                problem: errText.isEmpty ? "could not list models" : errText
            )
        } catch {
            return CompanionImageModelList(
                models: engine.fixedModels,
                defaultModel: engine.defaultModel,
                problem: error.localizedDescription
            )
        }
    }

    /// Runs `pilot-brain image generate --provider <engine> [--model <id>] [--base-url <url>] --prompt <text> --out <path>`.
    public static func generateImage(
        brainPath: String,
        engine: CompanionImageEngine,
        model: String?,
        baseURL: String?,
        prompt: String,
        outURL: URL,
        baseEnv: [String: String] = ProcessInfo.processInfo.environment,
        key: (String) -> String?,
        omlxHome: URL = AgentModels.defaultOMLXHome,
        timeout: TimeInterval = 100
    ) throws -> CompanionImageGenerationOutput {
        guard let provider = engine.brainProviderName else {
            throw CompanionBrainCLIError.commandFailed("\(engine.shortTitle) does not use pilot-brain image generation.")
        }
        var args = ["image", "generate", "--provider", provider]
        if let cleanModel = model?.trimmingCharacters(in: .whitespacesAndNewlines), !cleanModel.isEmpty {
            args += ["--model", cleanModel]
        }
        if let cleanBase = baseURL?.trimmingCharacters(in: .whitespacesAndNewlines), !cleanBase.isEmpty {
            args += ["--base-url", cleanBase]
        }
        args += ["--prompt", prompt, "--out", outURL.path]

        let env = imageEnvironment(engine: engine, base: baseEnv, key: key, omlxHome: omlxHome)
        let result = try runProcess(executable: brainPath, arguments: args, environment: env, timeout: timeout)
        if result.status == 0 {
            guard let parsed = try? JSONDecoder().decode(CompanionImageGenerationOutput.self, from: result.stdout) else {
                throw CompanionBrainCLIError.invalidOutput("pilot-brain image generate returned invalid metadata.")
            }
            return parsed
        }
        let errText = String(decoding: result.stderr, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        throw CompanionBrainCLIError.commandFailed(
            errText.isEmpty ? "Image generation failed (exit \(result.status))." : errText
        )
    }

    // MARK: - Process Runner

    private struct ProcessOutput {
        let status: Int32
        let stdout: Data
        let stderr: Data
    }

    private final class DataBuffer: @unchecked Sendable {
        var data = Data()
    }

    private static func runProcess(
        executable: String,
        arguments: [String],
        environment: [String: String],
        timeout: TimeInterval
    ) throws -> ProcessOutput {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        process.environment = environment

        let stdoutPipe = Pipe()
        let stderrPipe = Pipe()
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = stdoutPipe
        process.standardError = stderrPipe

        let done = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in done.signal() }

        do {
            try process.run()
        } catch {
            throw CompanionBrainCLIError.launchFailed(error.localizedDescription)
        }

        let outBuf = DataBuffer()
        let errBuf = DataBuffer()
        let readGroup = DispatchGroup()

        readGroup.enter()
        DispatchQueue.global(qos: .userInitiated).async {
            outBuf.data = stdoutPipe.fileHandleForReading.readDataToEndOfFile()
            readGroup.leave()
        }

        readGroup.enter()
        DispatchQueue.global(qos: .userInitiated).async {
            errBuf.data = stderrPipe.fileHandleForReading.readDataToEndOfFile()
            readGroup.leave()
        }

        let waitResult = done.wait(timeout: .now() + max(1, timeout))
        if waitResult == .timedOut {
            process.terminate()
            _ = done.wait(timeout: .now() + 2)
            _ = readGroup.wait(timeout: .now() + 2)
            throw CompanionBrainCLIError.timedOut("Timed out after \(Int(timeout)) seconds.")
        }

        _ = readGroup.wait(timeout: .now() + 5)
        return ProcessOutput(status: process.terminationStatus, stdout: outBuf.data, stderr: errBuf.data)
    }
}
