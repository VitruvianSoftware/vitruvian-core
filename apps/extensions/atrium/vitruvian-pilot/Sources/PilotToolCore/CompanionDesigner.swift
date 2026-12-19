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
#if canImport(FoundationModels)
import FoundationModels
#endif

/// On-device Apple Intelligence availability and single-turn synthesis through `FoundationModels` (macOS 26+).
/// Weak-linked so Pilot continues to launch on macOS 14.0+.
public enum CompanionAppleIntelligence {
    /// `nil` when Apple Intelligence is available on this Mac; otherwise a concise reason why not.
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

    /// Runs a single prompt against the on-device `SystemLanguageModel`.
    public static func generate(instructions: String, prompt: String) async throws -> String {
        #if canImport(FoundationModels)
        if #available(macOS 26.0, *) {
            let session = LanguageModelSession()
            let response = try await session.respond(to: instructions + "\n\n" + prompt)
            return response.content
        }
        #endif
        throw CompanionDesignerError.appleIntelligenceUnavailable(
            unavailableReason ?? "Apple Intelligence is unavailable"
        )
    }
}

public enum CompanionDesignerError: Error, Equatable, LocalizedError, Sendable {
    case appleIntelligenceUnavailable(String)

    public var errorDescription: String? {
        switch self {
        case .appleIntelligenceUnavailable(let reason): return reason
        }
    }
}

/// Which synthesis tier produced a `CompanionDesignResult`.
public enum CompanionDesignSource: String, Codable, Equatable, Sendable {
    case appleIntelligence
    case configuredModel
    case offline
}

/// Output of `CompanionDesigner.synthesize(prompt:variation:)`.
public struct CompanionDesignResult: Equatable, Sendable {
    public let profile: CompanionProfile
    public let source: CompanionDesignSource

    public init(profile: CompanionProfile, source: CompanionDesignSource) {
        self.profile = profile
        self.source = source
    }
}

/// Cascading prompt-to-profile synthesizer:
/// 1. On-device Apple Intelligence (`FoundationModels`, macOS 26+) when enabled and available.
/// 2. Injectable text-LLM handler (wired by Pilot to `pilot-brain ask` with the user's configured model).
/// 3. Deterministic offline keyword designer (works offline with zero models or keys).
public struct CompanionDesigner: Sendable {
    public typealias LLMHandler = @Sendable (_ instructions: String, _ prompt: String) async throws -> String

    public let enableAppleIntelligence: Bool
    private let appleIntelligenceHandler: LLMHandler?
    private let configuredModelHandler: LLMHandler?

    /// Creates a designer. Pass `llmHandler` to wire Pilot's configured text model (`pilot-brain ask`).
    public init(
        enableAppleIntelligence: Bool = true,
        llmHandler: LLMHandler? = nil,
        appleIntelligenceHandler: LLMHandler? = nil
    ) {
        self.enableAppleIntelligence = enableAppleIntelligence
        self.configuredModelHandler = llmHandler
        self.appleIntelligenceHandler = appleIntelligenceHandler
    }

    /// Synthesizes a strictly validated Living `CompanionProfile` from a natural-language user prompt.
    /// Increments of `variation` (`0, 1, 2...`) encourage fresh variations on "Try again".
    public func synthesize(
        prompt rawPrompt: String,
        variation: Int = 0,
        engineUsed: String = CompanionImageEngine.living.rawValue
    ) async -> CompanionDesignResult {
        let cleanPrompt = CompanionProfile.sanitizeSingleLine(rawPrompt, maxLength: CompanionProfile.maxPromptLength)
        let instructions = Self.synthesisInstructions()
        let userPrompt = Self.synthesisUserPrompt(prompt: cleanPrompt, variation: variation)

        // 1. Apple Intelligence (macOS 26+ on-device)
        if enableAppleIntelligence {
            let canRunAI = appleIntelligenceHandler != nil || CompanionAppleIntelligence.isAvailable
            if canRunAI {
                let runner = appleIntelligenceHandler ?? { inst, user in
                    try await CompanionAppleIntelligence.generate(instructions: inst, prompt: user)
                }
                if let raw = try? await runner(instructions, userPrompt),
                   let parsed = Self.parseSynthesizedProfile(from: raw, originalPrompt: cleanPrompt, engineUsed: engineUsed)
                {
                    return CompanionDesignResult(profile: parsed, source: .appleIntelligence)
                }
            }
        }

        // 2. Pilot's configured text model (`pilot-brain ask`)
        if let configuredModelHandler {
            if let raw = try? await configuredModelHandler(instructions, userPrompt),
               let parsed = Self.parseSynthesizedProfile(from: raw, originalPrompt: cleanPrompt, engineUsed: engineUsed)
            {
                return CompanionDesignResult(profile: parsed, source: .configuredModel)
            }
        }

        // 3. Deterministic offline keyword designer
        let offline = Self.designOffline(prompt: cleanPrompt, variation: variation, engineUsed: engineUsed)
        return CompanionDesignResult(profile: offline, source: .offline)
    }

    // MARK: - Prompt Templates

    /// System instructions guiding an LLM to emit a single structured JSON companion profile.
    public static func synthesisInstructions() -> String {
        """
        You design cute desktop AI companions for Vitruvian Pilot.
        Respond with ONLY a single JSON object (no prose, no markdown outside JSON) matching this exact schema:
        {
          "name": "Short display name (1-32 chars, or Vitruvian Pilot if none implied)",
          "tone": "One concise sentence describing speaking style (<= 240 chars, empty if neutral)",
          "palette": {
            "primary": "#RRGGBB",
            "highlight": "#RRGGBB",
            "shadow": "#RRGGBB",
            "accent": "#RRGGBB",
            "trail": "#RRGGBB"
          },
          "living": {
            "silhouette": "plush|orb|drop|cat|fox|owl|robot|ghost|dragon|star",
            "eyes": "kawaii|round|visor|starry|catSlit|minimal",
            "mouth": "none|smile|cat|beak|visor",
            "headgear": "none|halo|crown|wizardHat|headphones|antenna|leaf|horns|beanie|bow",
            "flair": "none|wings|cape|sparkles|flame|cyberRings|blush|scarf|glasses"
          },
          "trailStyle": "dots|sparkles|bubbles|embers|neon"
        }
        Use harmonious, readable high-contrast colors. Pick traits that faithfully match the user's request.
        """
    }

    /// Formats the user prompt and optional variation seed for synthesis models.
    public static func synthesisUserPrompt(prompt: String, variation: Int = 0) -> String {
        let clean = CompanionProfile.sanitizeSingleLine(prompt, maxLength: CompanionProfile.maxPromptLength)
        if variation > 0 {
            return "Design a companion for: \(clean)\nVariation #\(variation): explore a fresh complementary accent, accessory, or expression while honoring every detail requested."
        }
        return "Design a companion for: \(clean)"
    }

    /// Builds a clean, isolated mascot sticker prompt for raster image generation models.
    public static func stickerImagePrompt(for userPrompt: String, profile: CompanionProfile? = nil) -> String {
        let cleaned = CompanionProfile.sanitizeSingleLine(userPrompt, maxLength: 320)
        let subject: String
        if !cleaned.isEmpty {
            subject = cleaned
        } else if let profile, let living = profile.living {
            subject = "cute \(living.silhouette.rawValue) companion"
        } else {
            subject = "cute friendly glowing mascot"
        }
        return "Single cute stylized desktop companion character: \(subject). Centered, full body visible with clear silhouette, expressive face, soft studio lighting, isolated on a transparent or plain solid contrasting background, no text, no watermark, no frame."
    }

    // MARK: - Robust JSON Extraction & Parsing

    /// Extracts the first balanced JSON object `{ ... }` from raw LLM output, handling `<think>` blocks,
    /// markdown ```json code fences, and surrounding commentary.
    public static func extractJSONObject(from raw: String) -> String? {
        var text = raw
        // Remove <think>...</think> blocks if present.
        if let thinkRegex = try? NSRegularExpression(pattern: #"<think>[\s\S]*?</think>"#, options: .caseInsensitive) {
            let range = NSRange(text.startIndex..<text.endIndex, in: text)
            text = thinkRegex.stringByReplacingMatches(in: text, options: [], range: range, withTemplate: "")
        }

        // Prefer content inside a fenced ```json ... ``` or ``` ... ``` block when present.
        if let fenceRegex = try? NSRegularExpression(pattern: #"```(?:json)?\s*([\s\S]*?)```"#, options: .caseInsensitive) {
            let range = NSRange(text.startIndex..<text.endIndex, in: text)
            let matches = fenceRegex.matches(in: text, options: [], range: range)
            for match in matches {
                if match.numberOfRanges > 1,
                   let innerRange = Range(match.range(at: 1), in: text),
                   let found = firstBalancedJSONObject(in: String(text[innerRange]))
                {
                    return found
                }
            }
        }

        return firstBalancedJSONObject(in: text)
    }

    private static func firstBalancedJSONObject(in text: String) -> String? {
        var startIndex: String.Index?
        var depth = 0
        var inString = false
        var escaped = false

        var idx = text.startIndex
        while idx < text.endIndex {
            let ch = text[idx]
            if inString {
                if escaped {
                    escaped = false
                } else if ch == "\\" {
                    escaped = true
                } else if ch == "\"" {
                    inString = false
                }
            } else {
                if ch == "\"" {
                    inString = true
                } else if ch == "{" {
                    if depth == 0 { startIndex = idx }
                    depth += 1
                } else if ch == "}" {
                    if depth > 0 {
                        depth -= 1
                        if depth == 0, let start = startIndex {
                            return String(text[start...idx])
                        }
                    }
                }
            }
            idx = text.index(after: idx)
        }
        return nil
    }

    /// Parses raw LLM output (plain JSON or markdown-fenced JSON) into a strictly validated `CompanionProfile`.
    /// Any omitted fields inherit sensible defaults from the offline keyword designer.
    public static func parseSynthesizedProfile(
        from raw: String,
        originalPrompt: String,
        engineUsed: String = CompanionImageEngine.living.rawValue
    ) -> CompanionProfile? {
        guard let jsonString = extractJSONObject(from: raw),
              let data = jsonString.data(using: .utf8),
              let dict = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else { return nil }

        // Require at least one recognized companion key so unrelated JSON objects aren't accepted silently.
        let recognizedKeys: Set<String> = ["name", "tone", "palette", "living", "trailStyle", "silhouette", "eyes", "mouth", "headgear", "flair"]
        guard !recognizedKeys.isDisjoint(with: dict.keys) else { return nil }

        let baseline = designOffline(prompt: originalPrompt, variation: 0, engineUsed: engineUsed)
        let baseLiving = baseline.living ?? .default

        let rawName = (dict["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        let name: String
        if let rawName, !rawName.isEmpty {
            name = rawName
        } else {
            name = baseline.name
        }

        let tone = (dict["tone"] as? String) ?? baseline.tone

        // Palette
        let palette: CompanionPalette
        if let pDict = dict["palette"] as? [String: Any] {
            let pPrimary = CompanionPalette.normalizedHex(pDict["primary"] as? String ?? "", fallback: baseline.palette.primary)
            let derived = CompanionPalette.derived(fromPrimaryHex: pPrimary)
            palette = CompanionPalette(
                primary: pPrimary,
                highlight: CompanionPalette.normalizedHex(pDict["highlight"] as? String ?? "", fallback: derived.highlight),
                shadow: CompanionPalette.normalizedHex(pDict["shadow"] as? String ?? "", fallback: derived.shadow),
                accent: CompanionPalette.normalizedHex(pDict["accent"] as? String ?? "", fallback: derived.accent),
                trail: CompanionPalette.normalizedHex(pDict["trail"] as? String ?? "", fallback: derived.trail)
            )
        } else {
            palette = baseline.palette
        }

        // Living traits (accept either nested `living` dict or top-level trait keys)
        let lDict = (dict["living"] as? [String: Any]) ?? dict
        let living = LivingTraits(
            silhouette: CompanionSilhouette.parse(lDict["silhouette"] as? String, default: baseLiving.silhouette),
            eyes: CompanionEyeStyle.parse(lDict["eyes"] as? String, default: baseLiving.eyes),
            mouth: CompanionMouthStyle.parse(lDict["mouth"] as? String, default: baseLiving.mouth),
            headgear: CompanionHeadgear.parse(lDict["headgear"] as? String, default: baseLiving.headgear),
            flair: CompanionFlair.parse(lDict["flair"] as? String, default: baseLiving.flair)
        )

        let rawTrail = (dict["trailStyle"] as? String) ?? (dict["trail_style"] as? String)
        let trailStyle = CompanionTrailStyle.parse(rawTrail, default: baseline.trailStyle)

        return CompanionProfile(
            version: CompanionProfile.currentVersion,
            mode: .living,
            prompt: originalPrompt,
            name: name,
            tone: tone,
            palette: palette,
            living: living,
            trailStyle: trailStyle,
            imageFilename: nil,
            engineUsed: engineUsed
        ).sanitized()
    }

    // MARK: - Rich Deterministic Offline Keyword Designer

    /// Synthesizes a charming, varied Living `CompanionProfile` entirely offline from prompt keywords.
    public static func designOffline(
        prompt rawPrompt: String,
        variation: Int = 0,
        engineUsed: String = CompanionImageEngine.living.rawValue
    ) -> CompanionProfile {
        let cleanPrompt = CompanionProfile.sanitizeSingleLine(rawPrompt, maxLength: CompanionProfile.maxPromptLength)
        let lower = cleanPrompt.lowercased()
        let seed = stableHash(cleanPrompt) &+ UInt64(max(0, variation)) &* 0x9E37_79B9_7F4A_7C15

        let name = extractName(from: cleanPrompt) ?? CompanionProfile.defaultName
        let (silhouette, explicitSilhouette) = detectSilhouette(lower: lower, variation: variation, seed: seed)
        let (palette, explicitColor) = detectPalette(lower: lower, rawPrompt: cleanPrompt, silhouette: silhouette, variation: variation, seed: seed)
        let eyes = detectEyes(lower: lower, silhouette: silhouette, variation: variation)
        let mouth = detectMouth(lower: lower, silhouette: silhouette)
        let headgear = detectHeadgear(lower: lower, silhouette: silhouette, variation: variation, seed: seed)
        let flair = detectFlair(lower: lower, silhouette: silhouette, headgear: headgear, variation: variation, seed: seed)
        let trailStyle = detectTrailStyle(lower: lower, silhouette: silhouette, flair: flair, variation: variation)
        let tone = detectTone(lower: lower, silhouette: silhouette, explicitSilhouette: explicitSilhouette, explicitColor: explicitColor)

        let living = LivingTraits(
            silhouette: silhouette,
            eyes: eyes,
            mouth: mouth,
            headgear: headgear,
            flair: flair
        )

        return CompanionProfile(
            version: CompanionProfile.currentVersion,
            mode: .living,
            prompt: cleanPrompt,
            name: name,
            tone: tone,
            palette: palette,
            living: living,
            trailStyle: trailStyle,
            imageFilename: nil,
            engineUsed: engineUsed
        ).sanitized()
    }

    // MARK: - Offline Extractors

    private static let nameRegexes: [NSRegularExpression] = [
        // Quoted name: named "Sir Hoot", called 'Captain Byte'
        try! NSRegularExpression(pattern: #"\b(?:named|called|name\s+is|name\s*:)\s*["']([^"']{1,32})["']"#, options: .caseInsensitive),
        // Unquoted 1-2 word name stopping before prepositions/conjunctions/punctuation
        try! NSRegularExpression(
            pattern: #"\b(?:named|called|name\s+is|name\s*:)\s+([A-Za-z0-9][A-Za-z0-9'_-]*(?:\s+(?!(?:with|who|wearing|in|on|from|that|and|the|a|an|is|are|who's|but|for|of|as)\b)[A-Za-z0-9][A-Za-z0-9'_-]*)?)"#,
            options: .caseInsensitive
        ),
    ]

    /// Extracts an explicit name such as `"named Luna"` or `"called Byte"` from a prompt.
    public static func extractName(from prompt: String) -> String? {
        let range = NSRange(prompt.startIndex..<prompt.endIndex, in: prompt)
        for regex in nameRegexes {
            if let match = regex.firstMatch(in: prompt, options: [], range: range),
               match.numberOfRanges > 1,
               let swiftRange = Range(match.range(at: 1), in: prompt)
            {
                let candidate = String(prompt[swiftRange])
                    .trimmingCharacters(in: CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: ".,!?;:")))
                let sanitized = CompanionProfile.sanitizeSingleLine(candidate, maxLength: CompanionProfile.maxNameLength)
                if !sanitized.isEmpty {
                    // Capitalize single lowercase names like "named luna" -> "Luna".
                    if sanitized == sanitized.lowercased(), let first = sanitized.first {
                        return first.uppercased() + sanitized.dropFirst()
                    }
                    return sanitized
                }
            }
        }
        return nil
    }

    private static func containsAny(_ lower: String, _ keywords: [String]) -> Bool {
        for kw in keywords {
            if kw.contains(" ") {
                if lower.contains(kw) { return true }
            } else if matchesWord(lower, kw) {
                return true
            }
        }
        return false
    }

    private static func matchesWord(_ lower: String, _ word: String) -> Bool {
        var searchStart = lower.startIndex
        while let range = lower.range(of: word, range: searchStart..<lower.endIndex) {
            let beforeOK: Bool
            if range.lowerBound == lower.startIndex {
                beforeOK = true
            } else {
                let prev = lower[lower.index(before: range.lowerBound)]
                beforeOK = !prev.isLetter && !prev.isNumber
            }
            let afterOK: Bool
            if range.upperBound == lower.endIndex {
                afterOK = true
            } else {
                let next = lower[range.upperBound]
                afterOK = !next.isLetter && !next.isNumber
            }
            if beforeOK && afterOK { return true }
            searchStart = range.upperBound
        }
        return false
    }

    private static func detectSilhouette(lower: String, variation: Int, seed: UInt64) -> (CompanionSilhouette, Bool) {
        let table: [(CompanionSilhouette, [String])] = [
            (.owl, ["owl", "owlet", "hoot", "bird", "barn owl", "snowy owl"]),
            (.fox, ["fox", "kitsune", "fennec", "vulpine", "red fox"]),
            (.cat, ["cat", "kitty", "kitten", "neko", "feline", "tabby", "calico", "panther", "lynx"]),
            (.dragon, ["dragon", "drake", "wyvern", "wyrm", "dino", "dinosaur", "lizard"]),
            (.robot, ["robot", "bot", "mech", "mecha", "android", "droid", "cyborg", "automaton", "cybernetic"]),
            (.ghost, ["ghost", "phantom", "spirit", "wisp", "spooky", "specter", "spectre", "boo", "poltergeist"]),
            (.star, ["star", "comet", "nova", "luma", "sun", "astral", "constellation", "starlight"]),
            (.drop, ["drop", "droplet", "raindrop", "waterdrop", "slime", "dew", "teardrop", "blob"]),
            (.orb, ["orb", "sphere", "crystal", "pearl", "planet", "marble", "globe", "core", "bubble"]),
            (.plush, ["plush", "plushie", "jolly", "bear", "teddy", "bunny", "rabbit", "mochi", "marshmallow", "cloud", "puff", "penguin", "panda", "frog", "duck", "puppy", "dog", "corgi"]),
        ]
        for (silhouette, words) in table where containsAny(lower, words) {
            return (silhouette, true)
        }
        if variation == 0 {
            return (.plush, false)
        }
        let defaults: [CompanionSilhouette] = [.plush, .orb, .star, .cat, .owl, .fox, .robot, .ghost]
        return (defaults[Int(seed % UInt64(defaults.count))], false)
    }

    private static let hexInTextRegex = try! NSRegularExpression(pattern: #"#[0-9A-Fa-f]{6}\b"#)

    private static func detectPalette(
        lower: String,
        rawPrompt: String,
        silhouette: CompanionSilhouette,
        variation: Int,
        seed: UInt64
    ) -> (CompanionPalette, Bool) {
        // Explicit hex color(s) inside the prompt take top priority.
        let nsRange = NSRange(rawPrompt.startIndex..<rawPrompt.endIndex, in: rawPrompt)
        let hexMatches = hexInTextRegex.matches(in: rawPrompt, options: [], range: nsRange)
        if let first = hexMatches.first, let r1 = Range(first.range, in: rawPrompt) {
            let primary = String(rawPrompt[r1])
            let accent = hexMatches.dropFirst().first.flatMap { Range($0.range, in: rawPrompt).map { String(rawPrompt[$0]) } }
            return (CompanionPalette.derived(fromPrimaryHex: primary, accentHex: accent), true)
        }

        let colorTable: [(CompanionPalette, [String])] = [
            (.cosmicPurple, ["purple", "violet", "lavender", "amethyst", "cosmic", "galaxy", "nebula", "mystic", "indigo", "lilac", "plum"]),
            (.cyberCyan, ["cyan", "teal", "aqua", "turquoise", "neon", "cyber", "cyberpunk", "electric", "synthwave", "hologram"]),
            (.mintPlush, ["mint", "green", "emerald", "sage", "forest", "moss", "jade", "lime", "leafy", "botanical"]),
            (.sakuraPink, ["pink", "sakura", "rose", "magenta", "pastel", "bubblegum", "berry", "peach", "blush pink"]),
            (.emberFox, ["orange", "amber", "ember", "sunset", "coral", "tangerine", "autumn", "rust", "fiery", "copper"]),
            (.solarGold, ["gold", "golden", "yellow", "solar", "honey", "lemon", "sunny", "sunshine", "royal gold"]),
            (.crimsonDragon, ["red", "crimson", "ruby", "scarlet", "cherry", "lava", "flame", "fire"]),
            (.oceanBlue, ["blue", "ocean", "sapphire", "azure", "sky", "ice", "icy", "frost", "arctic", "cobalt", "navy"]),
            (.moonstoneMist, ["white", "snow", "snowy", "silver", "ivory", "pearl", "cloud", "ghostly", "moonlight", "mist"]),
            (.obsidianNoir, ["black", "dark", "midnight", "obsidian", "shadow", "noir", "gothic", "void", "charcoal"]),
        ]

        var matched: [CompanionPalette] = []
        for (palette, words) in colorTable where containsAny(lower, words) {
            matched.append(palette)
        }

        if var primaryPalette = matched.first {
            // If a second color is mentioned (e.g. "purple owl with golden wings"), tint the accent with it!
            if matched.count >= 2 {
                primaryPalette.accent = matched[1].primary
            }
            if variation > 0 {
                primaryPalette = shiftPaletteVariation(primaryPalette, variation: variation)
            }
            return (primaryPalette, true)
        }

        // Signature palette per silhouette when user didn't specify a color.
        let signature: CompanionPalette
        switch silhouette {
        case .owl: signature = .cosmicPurple
        case .fox: signature = .emberFox
        case .cat: signature = .sakuraPink
        case .dragon: signature = .mintPlush
        case .robot: signature = .cyberCyan
        case .ghost: signature = .moonstoneMist
        case .star: signature = .solarGold
        case .drop: signature = .oceanBlue
        case .orb: signature = .cosmicPurple
        case .plush: signature = .mintPlush
        }

        if variation == 0 {
            return (signature, false)
        }
        let allPalettes: [CompanionPalette] = [
            .cosmicPurple, .mintPlush, .cyberCyan, .emberFox, .sakuraPink, .oceanBlue, .solarGold, .crimsonDragon,
        ]
        return (allPalettes[Int(seed % UInt64(allPalettes.count))], false)
    }

    private static func shiftPaletteVariation(_ palette: CompanionPalette, variation: Int) -> CompanionPalette {
        guard let rgb = CompanionPalette.rgbComponents(hex: palette.primary) else { return palette }
        let (h, s, v) = CompanionPalette.rgbToHSB(r: rgb.r, g: rgb.g, b: rgb.b)
        // Subtle hue nudge (+/- 4%) and fresh accent rotation so "Try again" feels fresh while honoring the requested color family.
        let offsets: [Double] = [0.0, 0.035, -0.035, 0.06, -0.06]
        let delta = offsets[variation % offsets.count]
        let shifted = CompanionPalette.hsbToRGB(h: h + delta, s: s, b: v)
        let accentOffsets: [Double] = [0.14, 0.45, 0.72, 0.25, 0.58]
        let accentRGB = CompanionPalette.hsbToRGB(h: h + accentOffsets[variation % accentOffsets.count], s: min(0.95, max(0.7, s)), b: 0.96)
        return CompanionPalette.derived(
            fromPrimaryHex: CompanionPalette.hexString(r: shifted.r, g: shifted.g, b: shifted.b),
            accentHex: CompanionPalette.hexString(r: accentRGB.r, g: accentRGB.g, b: accentRGB.b)
        )
    }

    private static func detectEyes(lower: String, silhouette: CompanionSilhouette, variation: Int) -> CompanionEyeStyle {
        if containsAny(lower, ["visor", "led", "cyber", "sci-fi", "hud", "neon eyes", "robotic"]) { return .visor }
        if containsAny(lower, ["starry", "cosmic", "galaxy", "stardust", "astral", "dreamy", "magic", "celestial"]) { return .starry }
        if containsAny(lower, ["slit", "sly", "fierce", "sharp", "feline"]) { return .catSlit }
        if containsAny(lower, ["minimal", "zen", "simple", "chill", "tiny eyes"]) { return .minimal }
        if containsAny(lower, ["wide eyes", "big eyes", "curious", "round eyes"]) { return .round }
        if containsAny(lower, ["kawaii", "cute", "adorable", "chibi", "sweet"]) { return .kawaii }

        let defaults: [CompanionEyeStyle]
        switch silhouette {
        case .robot: defaults = [.visor, .round, .minimal]
        case .owl: defaults = [.round, .starry, .kawaii]
        case .cat, .fox: defaults = [.catSlit, .kawaii, .starry]
        case .dragon: defaults = [.catSlit, .round, .starry]
        case .star, .orb: defaults = [.starry, .kawaii, .minimal]
        case .ghost: defaults = [.kawaii, .minimal, .round]
        case .plush, .drop: defaults = [.kawaii, .round, .minimal]
        }
        return defaults[variation % defaults.count]
    }

    private static func detectMouth(lower: String, silhouette: CompanionSilhouette) -> CompanionMouthStyle {
        if containsAny(lower, ["beak", "owl", "bird", "parrot", "duck", "penguin"]) { return .beak }
        if containsAny(lower, ["visor", "robot", "mech", "droid", "cyborg"]) { return .visor }
        if containsAny(lower, ["cat mouth", "whisker", "neko", "kitty", "kitten", "cat", "fox"]) { return .cat }
        if containsAny(lower, ["silent", "stoic", "mysterious", "mouthless", "minimal"]) { return .none }
        switch silhouette {
        case .owl: return .beak
        case .cat, .fox: return .cat
        case .robot: return .visor
        case .ghost, .orb: return .none
        case .plush, .drop, .dragon, .star: return .smile
        }
    }

    private static func detectHeadgear(
        lower: String,
        silhouette: CompanionSilhouette,
        variation: Int,
        seed: UInt64
    ) -> CompanionHeadgear {
        let table: [(CompanionHeadgear, [String])] = [
            (.wizardHat, ["wizard", "witch", "mage", "sorcerer", "wizard hat", "magic hat", "pointy hat", "merlin"]),
            (.crown, ["crown", "king", "queen", "royal", "prince", "princess", "tiara", "monarch"]),
            (.halo, ["halo", "angel", "angelic", "saint", "heavenly"]),
            (.headphones, ["headphones", "headset", "lofi", "lo-fi", "dj", "music", "beats", "gamer"]),
            (.antenna, ["antenna", "antennae", "alien", "radar", "radio", "signal"]),
            (.leaf, ["leaf", "sprout", "plant", "botanical", "forest", "moss", "pikmin", "nature"]),
            (.horns, ["horns", "horned", "devil", "imp", "demon", "oni"]),
            (.beanie, ["beanie", "knit", "winter hat", "skater", "snowy cap"]),
            (.bow, ["bow", "ribbon", "coquette"]),
        ]
        for (gear, words) in table where containsAny(lower, words) {
            return gear
        }
        if containsAny(lower, ["no hat", "plain", "minimal"]) { return .none }
        if silhouette == .robot { return variation % 2 == 0 ? .antenna : .headphones }
        if silhouette == .dragon { return .horns }
        if variation == 0 { return .none }
        let bonus: [CompanionHeadgear] = [.none, .halo, .leaf, .beanie, .crown, .headphones, .bow]
        return bonus[Int(seed % UInt64(bonus.count))]
    }

    private static func detectFlair(
        lower: String,
        silhouette: CompanionSilhouette,
        headgear: CompanionHeadgear,
        variation: Int,
        seed: UInt64
    ) -> CompanionFlair {
        let table: [(CompanionFlair, [String])] = [
            (.wings, ["wings", "winged", "fairy", "butterfly", "angel", "feather", "feathered", "stardust wings"]),
            (.cape, ["cape", "cloak", "hero", "superhero", "mantle", "vampire"]),
            (.flame, ["flame", "flames", "fire", "fiery", "ember", "blaze", "lava", "phoenix"]),
            (.cyberRings, ["cyber", "cyberpunk", "hologram", "rings", "orbit", "orbital", "quantum", "matrix", "futuristic", "neon"]),
            (.glasses, ["glasses", "specs", "spectacles", "nerd", "nerdy", "scholar", "bookish", "monocle", "shades", "sunglasses"]),
            (.scarf, ["scarf", "winter", "explorer", "adventurer", "autumn"]),
            (.blush, ["blush", "rosy", "shy", "sleepy", "cozy", "plush", "kawaii", "chibi"]),
            (.sparkles, ["sparkle", "sparkles", "sparkly", "cosmic", "stardust", "magic", "glitter", "shimmer", "galaxy", "star"]),
        ]
        for (flair, words) in table where containsAny(lower, words) {
            return flair
        }
        if containsAny(lower, ["plain", "minimal", "clean"]) { return .none }
        if headgear == .wizardHat { return .sparkles }
        switch silhouette {
        case .owl, .dragon: return variation % 2 == 0 ? .wings : .sparkles
        case .robot: return .cyberRings
        case .plush, .cat, .fox: return variation % 2 == 0 ? .blush : .sparkles
        case .ghost, .star, .orb, .drop:
            let opts: [CompanionFlair] = [.sparkles, .none, .blush, .cyberRings]
            return opts[Int(seed % UInt64(opts.count))]
        }
    }

    private static func detectTrailStyle(
        lower: String,
        silhouette: CompanionSilhouette,
        flair: CompanionFlair,
        variation: Int
    ) -> CompanionTrailStyle {
        if containsAny(lower, ["ember", "embers", "fire", "flame", "lava", "blaze", "phoenix"]) || flair == .flame {
            return .embers
        }
        if containsAny(lower, ["bubble", "bubbles", "water", "ocean", "aqua", "drop", "raindrop", "underwater"]) || silhouette == .drop {
            return .bubbles
        }
        if containsAny(lower, ["neon", "cyber", "laser", "synth", "hologram", "electric", "robot"]) || flair == .cyberRings || silhouette == .robot {
            return .neon
        }
        if containsAny(lower, ["sparkle", "sparkles", "star", "stardust", "cosmic", "galaxy", "magic", "wizard", "fairy"]) || flair == .sparkles || flair == .wings {
            return .sparkles
        }
        if containsAny(lower, ["dots", "minimal", "classic", "clean"]) {
            return .dots
        }
        let defaults: [CompanionTrailStyle] = [.sparkles, .dots, .bubbles, .neon, .embers]
        return defaults[variation % defaults.count]
    }

    private static func detectTone(
        lower: String,
        silhouette: CompanionSilhouette,
        explicitSilhouette: Bool,
        explicitColor: Bool
    ) -> String {
        var traits: [String] = []
        if containsAny(lower, ["pirate", "ahoy", "buccaneer", "captain"]) {
            return "Cheerful nautical pirate flair, playful and concise."
        }
        if containsAny(lower, ["sleepy", "drowsy", "nap", "cozy"]) { traits.append("warm and cozy") }
        if containsAny(lower, ["calm", "zen", "gentle", "peaceful", "chill", "lofi", "lo-fi"]) { traits.append("calm and reassuring") }
        if containsAny(lower, ["playful", "bubbly", "cheerful", "happy", "bouncy", "cute", "kawaii"]) { traits.append("playful and upbeat") }
        if containsAny(lower, ["witty", "clever", "sarcastic", "snarky", "dry", "sly"]) { traits.append("witty and sharp") }
        if containsAny(lower, ["wise", "mystic", "cosmic", "wizard", "sage", "scholar", "owl"]) { traits.append("observant and thoughtful") }
        if containsAny(lower, ["royal", "noble", "king", "queen", "crown", "formal"]) { traits.append("poised and courteous") }
        if containsAny(lower, ["cyber", "robot", "tech", "hacker", "nerd", "precise"]) { traits.append("crisp and analytical") }
        if containsAny(lower, ["energetic", "excited", "fiery", "bold", "hero", "dragon"]) { traits.append("spirited and encouraging") }
        if containsAny(lower, ["concise", "brief", "short", "direct"]) { traits.append("concise") }

        if traits.isEmpty {
            if explicitSilhouette || explicitColor {
                switch silhouette {
                case .owl: return "Warm, observant, and concise."
                case .fox: return "Clever, agile, and friendly."
                case .cat: return "Playful, poised, and concise."
                case .robot: return "Crisp, helpful, and upbeat."
                case .ghost: return "Whimsical, gentle, and brief."
                case .dragon: return "Spirited, loyal, and concise."
                case .star, .orb: return "Bright, calm, and encouraging."
                case .plush, .drop: return "Warm, friendly, and concise."
                }
            }
            return "Warm, helpful, and concise."
        }

        if !traits.contains("concise") {
            traits.append("concise")
        }
        let joined = traits.prefix(3).joined(separator: ", ")
        guard let first = joined.first else { return "" }
        return first.uppercased() + joined.dropFirst() + "."
    }

    private static func stableHash(_ text: String) -> UInt64 {
        // FNV-1a 64-bit
        var hash: UInt64 = 0xCBF2_9CE4_8422_2325
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash &*= 0x0000_0100_0000_01B3
        }
        return hash
    }
}
