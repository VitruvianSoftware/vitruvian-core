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

/// How Pilot chooses its safety and verification decider (risk scoring, step-done
/// verification, stale-plan detection, and fast Live Accessibility target picking).
public enum PilotDeciderMode: String, CaseIterable, Codable, Equatable, Sendable {
    /// Use Google's Gemini Decision 2 whenever `GEMINI_API_KEY` is saved in
    /// Pilot's Keychain; otherwise match the active planner.
    case auto = "auto"
    /// Always prefer Gemini Decision 2 (`gemini-decision:gemini-decision-2`).
    case geminiDecision = "gemini-decision"
    /// Always match the active planner (OpenAI Decisions for OpenAI, structured JSON for others).
    case matchPlanner = "match-planner"
    /// Use OpenAI Decisions (`openai:gpt-6-luna`) when `OPENAI_API_KEY` is saved.
    case openaiDecisions = "openai-decisions"
    /// Offline keyword risk checks only (no network calls for safety/verification).
    case local = "local"

    public var title: String {
        switch self {
        case .auto: return "Auto (Gemini Decision 2 when Gemini key saved)"
        case .geminiDecision: return "Gemini Decision 2 (fast, ~150 ms)"
        case .matchPlanner: return "Match active planner"
        case .openaiDecisions: return "OpenAI Decisions (gpt-6-luna)"
        case .local: return "Local offline keywords"
        }
    }

    public var summary: String {
        switch self {
        case .auto:
            return "Uses Gemini Decision 2 (~150 ms) on any planner once a Gemini API key is saved; otherwise matches the planner."
        case .geminiDecision:
            return "Uses Google's Gemini Decision 2 (~150 ms) for fast UI picking, risk scoring, and step-done checks."
        case .matchPlanner:
            return "Uses OpenAI Decisions for OpenAI models and asks your active planner model to score in JSON."
        case .openaiDecisions:
            return "Uses OpenAI's Decisions API (gpt-6-luna) regardless of which planner model is selected."
        case .local:
            return "Offline keyword checks only; cannot inspect screenshots to confirm a task finished."
        }
    }
}

/// Resolved decider launch spec and user-facing status for the active model and Keychain state.
public struct PilotDeciderResolution: Equatable, Sendable {
    /// Value for `pilot-brain --decider <spec>`, or `nil` for the brain's default (`openai:gpt-6-luna`).
    public var spec: String?
    /// Plain-English summary shown in Settings.
    public var activeSummary: String
    /// Keychain account name required when the selected mode is waiting on a missing key.
    public var missingKeyAccount: String?
    /// True when Gemini Decision 2 is actively selected.
    public var usesGeminiDecision: Bool

    public init(
        spec: String?,
        activeSummary: String,
        missingKeyAccount: String? = nil,
        usesGeminiDecision: Bool = false
    ) {
        self.spec = spec
        self.activeSummary = activeSummary
        self.missingKeyAccount = missingKeyAccount
        self.usesGeminiDecision = usesGeminiDecision
    }
}

/// Persistent Fast Decider & Safety settings stored atomically under `<ToolData>/decider/settings.json`
/// (Atrium Protocol 2 caps manifest preferences at 16 entries, which Pilot already uses).
public struct PilotDeciderSettings: Codable, Equatable, Sendable {
    public static let geminiDecisionSpec = "gemini-decision:gemini-decision-2"
    public static let promptInjectionGuardEnv = "FREEFALL_PROMPT_INJECTION_GUARD"

    public var mode: PilotDeciderMode = .auto
    /// Batched on-screen prompt-injection screening when using Gemini Decision 2.
    public var promptInjectionGuard: Bool = true

    public init(mode: PilotDeciderMode = .auto, promptInjectionGuard: Bool = true) {
        self.mode = mode
        self.promptInjectionGuard = promptInjectionGuard
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.mode = (try? container.decodeIfPresent(PilotDeciderMode.self, forKey: .mode)) ?? .auto
        self.promptInjectionGuard = (try? container.decodeIfPresent(Bool.self, forKey: .promptInjectionGuard)) ?? true
    }

    /// Resolves the effective `--decider` spec and UI summary for `modelSpec` given Keychain key presence.
    public func resolve(for modelSpec: String, hasKey: (String) -> Bool) -> PilotDeciderResolution {
        let fallback = AgentModels.decider(for: modelSpec)
        let fallbackSummary = fallback == nil
            ? "OpenAI Decisions (matching OpenAI planner)"
            : "Match active planner (\(modelSpec))"
        switch mode {
        case .auto:
            if hasKey("GEMINI_API_KEY") {
                return PilotDeciderResolution(
                    spec: Self.geminiDecisionSpec,
                    activeSummary: "Gemini Decision 2 (~150 ms, using saved Gemini key)",
                    missingKeyAccount: nil,
                    usesGeminiDecision: true
                )
            }
            return PilotDeciderResolution(
                spec: fallback,
                activeSummary: fallbackSummary,
                missingKeyAccount: nil,
                usesGeminiDecision: false
            )
        case .geminiDecision:
            if hasKey("GEMINI_API_KEY") {
                return PilotDeciderResolution(
                    spec: Self.geminiDecisionSpec,
                    activeSummary: "Gemini Decision 2 (~150 ms)",
                    missingKeyAccount: nil,
                    usesGeminiDecision: true
                )
            }
            return PilotDeciderResolution(
                spec: fallback,
                activeSummary: "Waiting for Gemini API key (falling back to planner until saved)",
                missingKeyAccount: "GEMINI_API_KEY",
                usesGeminiDecision: false
            )
        case .matchPlanner:
            return PilotDeciderResolution(
                spec: fallback,
                activeSummary: fallbackSummary,
                missingKeyAccount: nil,
                usesGeminiDecision: false
            )
        case .openaiDecisions:
            if hasKey("OPENAI_API_KEY") {
                return PilotDeciderResolution(
                    spec: nil,
                    activeSummary: "OpenAI Decisions (gpt-6-luna)",
                    missingKeyAccount: nil,
                    usesGeminiDecision: false
                )
            }
            return PilotDeciderResolution(
                spec: fallback,
                activeSummary: "Waiting for OpenAI API key (falling back to planner until saved)",
                missingKeyAccount: "OPENAI_API_KEY",
                usesGeminiDecision: false
            )
        case .local:
            return PilotDeciderResolution(
                spec: "local",
                activeSummary: "Local offline keyword checks",
                missingKeyAccount: nil,
                usesGeminiDecision: false
            )
        }
    }

    /// Keychain account name needed by `deciderSpec`, or `nil` when it uses no separate cloud key.
    public static func requiredKeyName(forDeciderSpec deciderSpec: String?) -> String? {
        guard let deciderSpec else { return "OPENAI_API_KEY" }
        let lower = deciderSpec.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if lower == "gemini-decision"
            || lower.hasPrefix("gemini-decision:")
            || lower.hasPrefix("gemini:gemini-decision") {
            return "GEMINI_API_KEY"
        }
        if lower == "openai"
            || lower.hasPrefix("openai:")
            || lower == "openai-decisions"
            || lower == "decisions" {
            return "OPENAI_API_KEY"
        }
        return nil
    }

    /// Environment variables passed to `pilot-brain` for these decider settings.
    public var brainEnv: [String: String] {
        [Self.promptInjectionGuardEnv: promptInjectionGuard ? "1" : "0"]
    }

    /// True when changing Keychain key `account` can change the resolved decider.
    public func caresAboutKey(account: String) -> Bool {
        switch mode {
        case .auto, .geminiDecision:
            return account == "GEMINI_API_KEY"
        case .openaiDecisions:
            return account == "OPENAI_API_KEY"
        case .matchPlanner, .local:
            return false
        }
    }
}

/// Atomic JSON store for `PilotDeciderSettings` under `<ToolData>/decider/settings.json`.
public struct PilotDeciderSettingsStore: Sendable {
    public let directory: URL

    public init(toolDataDirectory: URL) {
        self.directory = toolDataDirectory.appendingPathComponent("decider", isDirectory: true)
    }

    public init(deciderDirectory: URL) {
        self.directory = deciderDirectory
    }

    public var settingsURL: URL { directory.appendingPathComponent("settings.json") }

    /// Loads saved decider settings, falling back cleanly to defaults if missing or corrupt.
    public func load() -> PilotDeciderSettings {
        guard let data = try? Data(contentsOf: settingsURL),
              let decoded = try? JSONDecoder().decode(PilotDeciderSettings.self, from: data)
        else { return PilotDeciderSettings() }
        return decoded
    }

    /// Persists `settings` atomically with owner-only file permissions.
    @discardableResult
    public func save(_ settings: PilotDeciderSettings) throws -> PilotDeciderSettings {
        let fm = FileManager.default
        try fm.createDirectory(at: directory, withIntermediateDirectories: true,
                               attributes: [.posixPermissions: 0o700])
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(settings)
        let tempURL = directory.appendingPathComponent(".settings.json.\(UUID().uuidString).tmp")
        do {
            try data.write(to: tempURL, options: .atomic)
            try? fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: tempURL.path)
            _ = try fm.replaceItemAt(settingsURL, withItemAt: tempURL)
        } catch {
            try? fm.removeItem(at: tempURL)
            throw error
        }
        return settings
    }
}

/// Panel state rendered in Pilot's Settings panel (`Fast Decider & Safety`).
public struct PilotDeciderPanelState: Equatable, Sendable {
    public var settings: PilotDeciderSettings
    public var activeModel: String
    public var hasGeminiKey: Bool
    public var hasOpenAIKey: Bool
    public var statusMessage: String?

    public init(
        settings: PilotDeciderSettings = PilotDeciderSettings(),
        activeModel: String = AgentModels.defaultSpec,
        hasGeminiKey: Bool = false,
        hasOpenAIKey: Bool = false,
        statusMessage: String? = nil
    ) {
        self.settings = settings
        self.activeModel = activeModel
        self.hasGeminiKey = hasGeminiKey
        self.hasOpenAIKey = hasOpenAIKey
        self.statusMessage = statusMessage
    }

    public var resolution: PilotDeciderResolution {
        settings.resolve(for: activeModel) { account in
            switch account {
            case "GEMINI_API_KEY": return hasGeminiKey
            case "OPENAI_API_KEY": return hasOpenAIKey
            default: return false
            }
        }
    }
}
