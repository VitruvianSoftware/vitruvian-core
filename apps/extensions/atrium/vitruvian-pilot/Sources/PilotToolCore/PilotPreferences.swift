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
    public static let pointerKey = "pointer"
    public static let speakRepliesKey = "speakReplies"
    public static let drawingsVisibleKey = "drawingsVisible"
    public static let flyToTargetsKey = "flyToTargets"
    public static let azureResourceKey = "azureResource"
    public static let routinesKey = "keepRoutines"
    public static let memoryKey = "memory"
    public static let languageKey = "speechLanguage"
    public static let hideAppsKey = "hideApps"
    public static let liveKey = "live"
    public static let keys = [confirmationsKey, askEveryActionKey, pointerKey, speakRepliesKey,
                              drawingsVisibleKey, flyToTargetsKey, azureResourceKey, routinesKey, memoryKey,
                              languageKey, hideAppsKey, liveKey]
    /// Freefall's Live models (`live_provider`): off unless one is picked.
    public static let liveModels = ["off", "gemini-live:gemini-live-1", "openai-realtime:gpt-realtime-2.1"]
    /// The languages push-to-talk understands (Scribe's list).
    public static let languages = ["auto", "en", "es", "fr", "de", "it", "pt", "ja", "ko", "zh"]
    /// Freefall's `MAX_MEMORY_CHARS`: the brain refuses longer.
    public static let maxMemory = 2000

    /// Ask before sending, deleting, paying or entering a password (Freefall's
    /// Settings > Safety; quitting an app and closing a window always ask).
    public var confirmations = true
    /// Ask before every click and keystroke (OpenSky's Ask before).
    public var askEveryAction = false
    public var pointer: PilotPointer = .standard
    /// Speak replies aloud with the Mac's own voice (Freefall's Speak replies).
    public var speakReplies = false
    /// The model sees its own drawings in the frames (Freefall's default).
    public var drawingsVisible = true
    /// The companion flies to each step (Freefall's default).
    public var flyToTargets = true
    /// Azure OpenAI's resource address (`https://<name>.openai.azure.com`).
    public var azureResource = ""
    /// "show numbers" and "click 2" (OpenSky's choose by number): always
    /// on, as in OpenSky (Atrium shows at most 16 settings).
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
        if let v = string(pointerKey).flatMap(PilotPointer.init(rawValue:)) { p.pointer = v }
        if let v = bool(speakRepliesKey) { p.speakReplies = v }
        if let v = bool(drawingsVisibleKey) { p.drawingsVisible = v }
        if let v = bool(flyToTargetsKey) { p.flyToTargets = v }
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

    /// Patch 004's and 005's switches, read when a session starts.
    public func applyProcessEnv() {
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
}
