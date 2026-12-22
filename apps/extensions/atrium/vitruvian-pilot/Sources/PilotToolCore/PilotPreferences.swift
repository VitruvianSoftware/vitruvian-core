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
import FreefallClient
import FreefallCore

/// How the mouse may be used while Pilot works (Settings > Pilot).
public enum PilotPointer: String, CaseIterable, Sendable {
    /// Freefall's three motion rules (`PointerTolerance`).
    case sensitive, standard, assistive
    /// OpenSky's: moving the mouse never stops a task (patch 004); a click,
    /// key, scroll or drag still does.
    case keepGoing = "keep-going"

    public var tolerance: PointerTolerance {
        switch self {
        case .sensitive: return .sensitive
        case .assistive: return .assistive
        case .standard, .keepGoing: return .standard
        }
    }
}

/// The options in Atrium's Settings for Pilot (the manifest's titled
/// preferences): each one Freefall's or OpenSky's, off unless it is on in
/// both by default.
public struct PilotPreferences: Equatable, Sendable {
    public static let confirmationsKey = "confirmations"
    public static let askEveryActionKey = "askEveryAction"
    public static let onlyPeopleAllowKey = "onlyPeopleAllow"
    public static let pointerKey = "pointer"
    public static let speakRepliesKey = "speakReplies"
    public static let drawingsVisibleKey = "drawingsVisible"
    public static let flyToTargetsKey = "flyToTargets"
    public static let azureResourceKey = "azureResource"
    public static let numbersKey = "numbers"
    public static let routinesKey = "keepRoutines"
    public static let memoryKey = "memory"
    public static let languageKey = "speechLanguage"
    public static let hideAppsKey = "hideApps"
    public static let liveKey = "live"
    public static let keys = [confirmationsKey, askEveryActionKey, onlyPeopleAllowKey, pointerKey, speakRepliesKey,
                              drawingsVisibleKey, flyToTargetsKey, azureResourceKey, numbersKey, routinesKey, memoryKey,
                              languageKey, hideAppsKey, liveKey]
    /// Freefall's Live models (`live_provider`): off unless one is picked.
    public static let liveModels = [
        "off",
        "gemini-live:gemini-live-1",
        "gemini-duplex:gemini-live-duplex-1",
        "openai-realtime:gpt-realtime-2.1",
    ]
    /// The languages push-to-talk understands (Scribe's list).
    public static let languages = ["auto", "en", "es", "fr", "de", "it", "pt", "ja", "ko", "zh"]
    /// Freefall's `MAX_MEMORY_CHARS`: the brain refuses longer.
    public static let maxMemory = 2000

    /// Ask before sending, deleting, paying or entering a password (Freefall's
    /// Settings > Safety; quitting an app and closing a window always ask).
    public var confirmations = true
    /// Ask before every click and keystroke (OpenSky's Ask before).
    public var askEveryAction = false
    /// Allow counts only from a person, not from another program that clicks
    /// it (`ApprovalOrigin`; on). Off for a remote desktop Pilot does not know.
    public var onlyPeopleAllow = true
    public var pointer: PilotPointer = .standard
    /// Speak replies aloud with the Mac's own voice (Freefall's Speak replies).
    public var speakReplies = false
    /// The model sees its own drawings in the frames (Freefall's default).
    public var drawingsVisible = true
    /// The companion flies to each step (Freefall's default).
    public var flyToTargets = true
    /// Azure OpenAI's resource address (`https://<name>.openai.azure.com`).
    public var azureResource = ""
    /// "show numbers" and "click 2" (OpenSky's choose by number; on).
    public var numbers = true
    /// Offer a finished task as a routine and keep it (patch 005; on).
    public var keepRoutines = true
    /// Freefall's Memory: what Pilot should know about you. Only the planner
    /// prompt sees it, as untrusted context; empty turns Memory off (and
    /// with it Pilot's memory of earlier tasks).
    public var memory = ""
    /// The language you speak to Pilot ("auto": detected). Freefall's
    /// `--stt-language`: speech becomes text in it, and the model is told so;
    /// commands stay English.
    public var speechLanguage = "auto"
    /// Apps Pilot never sees on the whole screen (names or bundle ids,
    /// comma-separated; patch 006).
    public var hideApps = ""
    /// Freefall's Live mode: one realtime model hears you and sees the
    /// screen while it is on ("off": no Live).
    public var live = "off"

    /// The Live model, when one is picked.
    public var liveSpec: String? { live == "off" ? nil : live }

    /// The Keychain account (and environment variable) Live's key is in.
    public var liveKeyName: String? {
        guard let spec = liveSpec else { return nil }
        return spec.hasPrefix("openai-realtime:") ? "OPENAI_API_KEY" : "GEMINI_API_KEY"
    }

    /// Who hears and sees you while Live is on.
    public var liveCompany: String? {
        guard let spec = liveSpec else { return nil }
        return spec.hasPrefix("openai-realtime:") ? "OpenAI" : "Google"
    }

    /// The language for speech to text: nil when detected.
    public var transcriptionLanguage: String? { speechLanguage == "auto" ? nil : speechLanguage }

    public init() {}

    /// Reads them back: a value missing or of the wrong kind keeps its default.
    public static func load(bool: (String) -> Bool?, string: (String) -> String?) -> PilotPreferences {
        var p = PilotPreferences()
        if let v = bool(confirmationsKey) { p.confirmations = v }
        if let v = bool(askEveryActionKey) { p.askEveryAction = v }
        if let v = bool(onlyPeopleAllowKey) { p.onlyPeopleAllow = v }
        if let v = string(pointerKey).flatMap(PilotPointer.init(rawValue:)) { p.pointer = v }
        if let v = bool(speakRepliesKey) { p.speakReplies = v }
        if let v = bool(drawingsVisibleKey) { p.drawingsVisible = v }
        if let v = bool(flyToTargetsKey) { p.flyToTargets = v }
        if let v = bool(numbersKey) { p.numbers = v }
        if let v = bool(routinesKey) { p.keepRoutines = v }
        if let v = string(languageKey), languages.contains(v) { p.speechLanguage = v }
        if let v = string(liveKey), liveModels.contains(v) { p.live = v }
        if let v = string(hideAppsKey) { p.hideApps = String(v.trimmingCharacters(in: .whitespaces).prefix(1000)) }
        if let v = string(memoryKey) {
            p.memory = String(v.trimmingCharacters(in: .whitespacesAndNewlines).prefix(maxMemory))
        }
        if let v = string(azureResourceKey).map({ $0.trimmingCharacters(in: .whitespaces) }),
           isAzureResource(v) { p.azureResource = v }
        return p
    }

    /// `https://<name>.openai.azure.com` (with or without `/openai/v1`), as
    /// the brain takes it.
    public static func isAzureResource(_ s: String) -> Bool {
        var root = s.hasSuffix("/") ? String(s.dropLast()) : s
        if root.hasSuffix("/openai/v1") { root = String(root.dropLast("/openai/v1".count)) }
        guard root.hasPrefix("https://"), root.hasSuffix(".openai.azure.com") else { return false }
        let name = root.dropFirst("https://".count).dropLast(".openai.azure.com".count)
        return !name.isEmpty && name.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
    }

    /// Freefall's client session with these options.
    public func apply(to config: inout SessionConfig) {
        config.confirmations = confirmations
        config.pointerTolerance = pointer.tolerance
        config.speech = SpeechSettings(enabled: speakReplies)
        config.drawingsVisible = drawingsVisible
        config.flyToTargets = flyToTargets
        // Live answers in a voice (Freefall's app plays it).
        config.speakLive = liveSpec != nil
    }

    /// What the brain is started with for these options.
    public var brainEnv: [String: String] {
        // OpenSky's instant commands in 67 languages: always on in Pilot.
        var env: [String: String] = ["FREEFALL_INSTANT_LANGUAGES": "1"]
        if askEveryAction { env["FREEFALL_ASK_EVERY_ACTION"] = "1" }
        if !azureResource.isEmpty { env["FREEFALL_AZURE_BASE_URL"] = azureResource }
        if numbers { env["FREEFALL_NUMBERS"] = "1" }
        if let lang = transcriptionLanguage { env["FREEFALL_STT_LANGUAGE"] = lang }
        if let spec = liveSpec { env["FREEFALL_LIVE"] = spec }
        return env
    }

    /// Patches 004, 005, 006 and 008's switches, read when a session starts.
    public func applyProcessEnv() {
        // Patch 008: "show numbers" draws every badge at once, on its own layer.
        if numbers {
            setenv("FREEFALL_NUMBER_BADGES", "1", 1)
        } else {
            unsetenv("FREEFALL_NUMBER_BADGES")
        }
        if hideApps.isEmpty {
            unsetenv("FREEFALL_EXCLUDE_APPS")
        } else {
            setenv("FREEFALL_EXCLUDE_APPS", hideApps, 1)
        }
        if keepRoutines {
            setenv("FREEFALL_ROUTINES", "1", 1)
        } else {
            unsetenv("FREEFALL_ROUTINES")
        }
        if pointer == .keepGoing {
            setenv("FREEFALL_MOTION_NEVER_STOPS", "1", 1)
        } else {
            unsetenv("FREEFALL_MOTION_NEVER_STOPS")
        }
    }

    /// Validates a custom companion image generation base URL.
    /// Allows `https://` or loopback `http://` (`127.0.0.1`, `localhost`, `[::1]`).
    public static func isValidCompanionBaseURL(_ raw: String) -> Bool {
        CompanionImageSettings.isValidBaseURL(raw)
    }
}

/// Persistent image engine settings for Companion Studio, stored atomically at
/// `<ToolData>/companion/settings.json` beside `profile.json` (Protocol 2
/// manifests cap `preferences` at 16 entries, which Pilot already uses, and
/// Pilot exposes these settings in both its Settings panel and island Studio).
public struct CompanionImageSettings: Codable, Equatable, Sendable {
    public static let engineKey = "companionImageEngine"
    public static let modelKey = "companionImageModel"
    public static let baseURLKey = "companionImageBaseURL"
    public static let sizeKey = "companionSize"
    public static let maxModelLength = 128
    public static let maxBaseURLLength = 512

    public var engine: CompanionImageEngine = .living
    /// Model ID for the active engine (`""` or `"auto"` for Gemini resolves to latest).
    public var model: String = ""
    /// Custom OpenAI-compatible base URL (HTTPS or loopback HTTP only).
    public var baseURL: String = ""
    /// On-screen size for custom companions (default: Medium, 64 pt).
    public var size: CompanionSize = .medium

    public init(
        engine: CompanionImageEngine = .living,
        model: String = "",
        baseURL: String = "",
        size: CompanionSize = .medium
    ) {
        self.engine = engine
        self.model = model
        self.baseURL = baseURL
        self.size = size
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let rawEngine = try container.decodeIfPresent(String.self, forKey: .engine)
        let rawModel = try container.decodeIfPresent(String.self, forKey: .model)
        let rawBaseURL = try container.decodeIfPresent(String.self, forKey: .baseURL)
        let decodedSize = (try? container.decodeIfPresent(CompanionSize.self, forKey: .size)) ?? .medium
        var loaded = Self.load { key in
            switch key {
            case Self.engineKey: return rawEngine
            case Self.modelKey: return rawModel
            case Self.baseURLKey: return rawBaseURL
            default: return nil
            }
        }
        loaded.size = decodedSize
        self = loaded
    }

    /// Reads settings from a key-value source, applying safe defaults for missing or invalid values.
    public static func load(string: (String) -> String?) -> CompanionImageSettings {
        var s = CompanionImageSettings()
        if let raw = string(engineKey)?.trimmingCharacters(in: .whitespacesAndNewlines),
           let parsed = CompanionImageEngine(rawValue: raw) {
            s.engine = parsed
        }
        if let raw = string(modelKey) {
            s.model = CompanionProfile.sanitizeSingleLine(raw, maxLength: maxModelLength)
        }
        if let raw = string(baseURLKey)?.trimmingCharacters(in: .whitespacesAndNewlines),
           !raw.isEmpty,
           isValidBaseURL(raw) {
            s.baseURL = String(raw.prefix(maxBaseURLLength))
        }
        if let raw = string(sizeKey)?.trimmingCharacters(in: .whitespacesAndNewlines),
           let parsed = CompanionSize(rawValue: raw) {
            s.size = parsed
        }
        return s
    }

    /// Validates a custom companion image base URL: allows `https://` to any host or
    /// cleartext `http://` to loopback hosts only (`127.0.0.1`, `localhost`, `[::1]`,
    /// or `127.x.x.x`), refusing credentials and non-loopback `http://`.
    public static func isValidBaseURL(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.count <= maxBaseURLLength,
              !trimmed.contains(where: { $0.isWhitespace || $0.isNewline }),
              let comps = URLComponents(string: trimmed),
              let scheme = comps.scheme?.lowercased(),
              let host = comps.host?.lowercased(), !host.isEmpty,
              comps.user == nil, comps.password == nil
        else { return false }
        if scheme == "https" {
            return true
        }
        if scheme == "http" {
            return isLoopbackHost(host)
        }
        return false
    }

    public static func isLoopbackHost(_ host: String) -> Bool {
        let normalized = host.lowercased()
            .trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        if normalized == "localhost" || normalized == "127.0.0.1"
            || normalized == "::1" || normalized == "0:0:0:0:0:0:0:1" {
            return true
        }
        if normalized.hasPrefix("127.") {
            let parts = normalized.split(separator: ".", omittingEmptySubsequences: false)
            if parts.count == 4, parts.allSatisfy({ UInt8($0) != nil }) {
                return true
            }
        }
        return false
    }

    /// Effective model string for the active engine (falls back to `engine.defaultModel` when empty).
    public var effectiveModel: String {
        let clean = CompanionProfile.sanitizeSingleLine(model, maxLength: Self.maxModelLength)
        return clean.isEmpty ? engine.defaultModel : clean
    }

    public func sanitized() -> CompanionImageSettings {
        var copy = self
        copy.model = CompanionProfile.sanitizeSingleLine(model, maxLength: Self.maxModelLength)
        let trimmedURL = baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        copy.baseURL = Self.isValidBaseURL(trimmedURL) ? String(trimmedURL.prefix(Self.maxBaseURLLength)) : ""
        return copy
    }
}
