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

/// Result of inspecting an "Ask Pilot" prompt before launching a screen automation task.
public enum CompanionIntentResult: Equatable, Sendable {
    /// Ordinary desktop task — route to Pilot's screen agent untouched.
    case none
    /// User asked to restore Pilot's default orange droplet companion.
    case reset
    /// User asked to customize Pilot's own companion, carrying the extracted design description.
    case customize(prompt: String)
}

/// High-precision classifier detecting explicit companion customization or reset prompts
/// inside "Ask Pilot" while never hijacking ordinary screen tasks.
public enum CompanionIntent {
    /// Classifies user text submitted to "Ask Pilot" or push-to-talk.
    public static func classify(_ text: String) -> CompanionIntentResult {
        let normalized = normalizeInput(text)
        guard !normalized.isEmpty else { return .none }

        // Reject ordinary multi-step desktop actions or prompts clearly targeting external apps/UI.
        if looksLikeExternalScreenTask(normalized) {
            return .none
        }

        let stripped = stripPoliteLeadIn(normalized)
        guard !stripped.isEmpty else { return .none }

        if looksLikeExternalScreenTask(stripped) {
            return .none
        }

        if isResetIntent(stripped) {
            return .reset
        }

        if let extracted = extractCustomizePrompt(from: stripped) {
            let cleaned = cleanExtractedPrompt(extracted)
            if cleaned.count >= 2 {
                return .customize(prompt: cleaned)
            }
        }

        return .none
    }

    // MARK: - Normalization & Guardrails

    private static func normalizeInput(_ raw: String) -> String {
        let collapsed = raw
            .replacingOccurrences(of: "’", with: "'")
            .replacingOccurrences(of: "‘", with: "'")
            .replacingOccurrences(of: "“", with: "\"")
            .replacingOccurrences(of: "”", with: "\"")
            .replacingOccurrences(of: "—", with: " - ")
            .replacingOccurrences(of: "–", with: " - ")
        let parts = collapsed.components(separatedBy: .whitespacesAndNewlines).filter { !$0.isEmpty }
        return parts.joined(separator: " ")
    }

    private static let leadInRegexes: [NSRegularExpression] = [
        try! NSRegularExpression(pattern: #"^(?:hey|hi|ok|okay)\s+pilot[,:\s]+"#, options: .caseInsensitive),
        try! NSRegularExpression(pattern: #"^pilot[,:\s]+"#, options: .caseInsensitive),
        try! NSRegularExpression(pattern: #"^(?:please|pls)\s+"#, options: .caseInsensitive),
        try! NSRegularExpression(pattern: #"^(?:can|could|would|will)\s+you\s+(?:please\s+)?"#, options: .caseInsensitive),
        try! NSRegularExpression(pattern: #"^i(?:'d|\s+would|\s+want\s+you)?\s+(?:like\s+you\s+to|want\s+you\s+to|like\s+to)\s+"#, options: .caseInsensitive),
    ]

    private static func stripPoliteLeadIn(_ text: String) -> String {
        var current = text
        var changed = true
        var guardCount = 0
        while changed && guardCount < 5 {
            changed = false
            guardCount += 1
            for regex in leadInRegexes {
                let nsRange = NSRange(current.startIndex..<current.endIndex, in: current)
                if let match = regex.firstMatch(in: current, options: [], range: nsRange),
                   let swiftRange = Range(match.range, in: current),
                   swiftRange.lowerBound == current.startIndex
                {
                    current = String(current[swiftRange.upperBound...]).trimmingCharacters(in: .whitespaces)
                    changed = true
                }
            }
        }
        return current
    }

    /// Desktop verbs at the start of a request almost always indicate a real screen task.
    private static let leadingScreenVerbRegex = try! NSRegularExpression(
        pattern: #"^(?:open|launch|click|tap|press|type|write|search|google|find|scroll|close|quit|download|upload|draw|paint|sketch|navigate|go\s+to|visit|ask\s+(?:claude|chatgpt|gemini|codex)|copy|paste|move|drag|select|inspect|show\s+me|take\s+a\s+screenshot)\b"#,
        options: .caseInsensitive
    )

    /// External app / webpage / UI target phrases that signal the user is operating another app, not Pilot's companion.
    private static let externalAppContextRegex = try! NSRegularExpression(
        pattern: #"(?:\b(?:in|on|inside|from|for|to)\s+(?:slack|github|discord|zoom|figma|chrome|safari|firefox|arc|brave|finder|settings|system\s+settings|keynote|linear|notion|photoshop|illustrator|sketch|blender|vscode|vs\s*code|xcode|cursor|teams|messages|mail|gmail|twitter|x\.com|reddit|instagram|youtube|spotify|steam|jira|confluence|asana|canva|unsplash|dribbble|this\s+app|this\s+page|this\s+window|this\s+tab|this\s+site|this\s+slide|this\s+document|this\s+file|this\s+form|the\s+browser|the\s+toolbar|the\s+sidebar|the\s+page|the\s+website)\b|\b(?:profile\s+picture|profile\s+photo|toolbar|wallpaper|desktop\s+background|chrome\s+theme|dark\s+mode|light\s+mode|git\s+branch|password|filters?)\b)"#,
        options: .caseInsensitive
    )

    private static func looksLikeExternalScreenTask(_ text: String) -> Bool {
        let range = NSRange(text.startIndex..<text.endIndex, in: text)
        if leadingScreenVerbRegex.firstMatch(in: text, options: [], range: range) != nil {
            return true
        }
        if externalAppContextRegex.firstMatch(in: text, options: [], range: range) != nil {
            return true
        }
        return false
    }

    // MARK: - Reset Patterns

    private static let resetRegexes: [NSRegularExpression] = [
        // "reset your companion", "reset my companion", "reset companion", "remove custom companion", "clear custom companion"
        try! NSRegularExpression(
            pattern: #"^(?:reset|restore|revert|clear|remove)\s+(?:(?:your|my|the|pilot's|custom)\s+)*(?:companion|buddy|mascot)(?:\s+(?:back\s+)?to\s+(?:the\s+|your\s+)?(?:default|original)(?:\s+(?:look|avatar|droplet|companion))?)?[.!?]*$"#,
            options: .caseInsensitive
        ),
        // "reset your avatar / look / appearance / persona / character / style / design"
        try! NSRegularExpression(
            pattern: #"^(?:reset|restore|revert)\s+(?:your|pilot's)\s+(?:avatar|look|appearance|persona|character|style|design|form|name|voice|tone)(?:\s+(?:back\s+)?to\s+(?:the\s+|your\s+)?(?:default|original))?[.!?]*$"#,
            options: .caseInsensitive
        ),
        // "reset yourself" / "reset pilot"
        try! NSRegularExpression(
            pattern: #"^(?:reset|restore|revert)\s+(?:yourself|pilot)(?:\s+(?:back\s+)?to\s+(?:the\s+|your\s+)?(?:default|original)(?:\s+(?:look|avatar|companion|droplet))?)?[.!?]*$"#,
            options: .caseInsensitive
        ),
        // "go back to your default companion / avatar / look / orange droplet"
        try! NSRegularExpression(
            pattern: #"^(?:go|switch|change|revert|return)\s+back\s+to\s+(?:(?:your|the|pilot's)\s+)?(?:(?:default|original)\s+(?:companion|avatar|look|appearance|persona|character|buddy|mascot|droplet|drop)|orange\s+droplet)[.!?]*$"#,
            options: .caseInsensitive
        ),
        // "use the default companion / avatar / look / orange droplet"
        try! NSRegularExpression(
            pattern: #"^(?:use|restore|bring\s+back)\s+(?:(?:your|the|pilot's)\s+)?(?:(?:default|original)\s+(?:companion|avatar|look|appearance|persona|character|buddy|mascot|droplet|drop)|orange\s+droplet)[.!?]*$"#,
            options: .caseInsensitive
        ),
    ]

    private static func isResetIntent(_ text: String) -> Bool {
        let range = NSRange(text.startIndex..<text.endIndex, in: text)
        return resetRegexes.contains { $0.firstMatch(in: text, options: [], range: range) != nil }
    }

    // MARK: - Customize Patterns

    private struct CustomizePattern {
        let regex: NSRegularExpression
        let prefixWith: String?
        let preserveGroup: Int

        init(_ pattern: String, prefixWith: String? = nil, preserveGroup: Int = 1) {
            self.regex = try! NSRegularExpression(pattern: pattern, options: .caseInsensitive)
            self.prefixWith = prefixWith
            self.preserveGroup = preserveGroup
        }
    }

    private static let customizePatterns: [CustomizePattern] = [
        // 1. Rename / call yourself -> keep "named ..." context so designer extracts the name.
        CustomizePattern(
            #"^(?:rename|call)\s+(?:yourself|pilot|(?:your|my|the|pilot's)\s+(?:companion|buddy|mascot))\s+(?:to\s+|as\s+)?(.+)$"#,
            prefixWith: "named "
        ),
        CustomizePattern(
            #"^(?:change|set|update)\s+(?:(?:your|pilot's)|(?:your|my|the|pilot's)\s+(?:companion's|buddy's|mascot's))\s+name\s+(?:to|as)\s+(.+)$"#,
            prefixWith: "named "
        ),

        // 2. Explicit companion/buddy/mascot noun with connector ("customize your companion to ...", "make my companion a ...").
        CustomizePattern(
            #"^(?:customize|customise|change|update|edit|set|restyle|redesign|turn|transform|switch)\s+(?:your|my|the|pilot's)\s+(?:companion|buddy|mascot)\s*(?:(?:to\s+look\s+like|to\s+be|into|to|as|like)\s+|[:\-]\s*)(.+)$"#
        ),
        CustomizePattern(
            #"^make\s+(?:your|my|the|pilot's)\s+(?:companion|buddy|mascot)\s+(?:(?:look\s+like|into|be|to\s+be)\s+)?(.+)$"#
        ),

        // 3. Explicit second-person / Pilot-possessive appearance nouns ("change your look to ...", "customize your avatar as ...").
        // Deliberately excludes "my avatar" / "the avatar" so user account tasks in other apps are never intercepted.
        CustomizePattern(
            #"^(?:customize|customise|change|update|edit|set|restyle|redesign|turn|transform|switch)\s+(?:your|pilot's)\s+(?:look|avatar|appearance|persona|character|vibe|style|form)\s*(?:(?:to\s+look\s+like|to\s+be|into|to|as|like)\s+|[:\-]\s*)(.+)$"#
        ),

        // 4. Direct self-transformation ("turn yourself into ...", "make yourself a ...", "customize pilot to ...").
        CustomizePattern(
            #"^(?:turn|transform|change|customize|customise|restyle|redesign)\s+(?:yourself|pilot)\s*(?:(?:to\s+look\s+like|to\s+be|into|to|as|like)\s+|[:\-]\s*)(.+)$"#
        ),
        CustomizePattern(
            #"^make\s+(?:yourself|pilot)\s+(?:(?:look\s+like|into|be|to\s+be)\s+)?(.+)$"#
        ),
        CustomizePattern(
            #"^turn\s+into\s+(.+)$"#
        ),
        CustomizePattern(
            #"^become\s+((?:a|an|my)\s+.+)$"#
        ),
        CustomizePattern(
            #"^dress\s+(?:yourself\s+)?(?:up\s+)?(?:as|like)\s+(.+)$"#
        ),

        // 5. Explicit companion creation ("design a companion: ...", "new companion: ...", "create a companion named ...").
        CustomizePattern(
            #"^(?:design|create|build|generate|make)\s+(?:(?:a|my|your)\s+)?(?:new\s+)?(?:pilot\s+)?companion\s+(?:(?:that\s+is|who\s+is|to\s+be|as|like)\s+|[:\-]\s*)(.+)$"#
        ),
        CustomizePattern(
            #"^(?:design|create|build|generate|make)\s+(?:(?:a|my|your)\s+)?(?:new\s+)?(?:pilot\s+)?companion\s+(named\s+.+|with\s+.+)$"#
        ),
        CustomizePattern(
            #"^new\s+(?:pilot\s+)?companion\s*[:\-]\s*(.+)$"#
        ),
    ]

    private static func extractCustomizePrompt(from text: String) -> String? {
        let nsRange = NSRange(text.startIndex..<text.endIndex, in: text)
        for pattern in customizePatterns {
            guard let match = pattern.regex.firstMatch(in: text, options: [], range: nsRange),
                  match.numberOfRanges > pattern.preserveGroup,
                  let captureRange = Range(match.range(at: pattern.preserveGroup), in: text)
            else { continue }

            let rawCaptured = String(text[captureRange]).trimmingCharacters(in: .whitespacesAndNewlines)
            guard !rawCaptured.isEmpty else { continue }

            if let prefix = pattern.prefixWith {
                if rawCaptured.lowercased().hasPrefix(prefix.lowercased()) {
                    return rawCaptured
                }
                return prefix + rawCaptured
            }
            return rawCaptured
        }
        return nil
    }

    private static func cleanExtractedPrompt(_ raw: String) -> String {
        var out = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        while let last = out.last, ".!?".contains(last) {
            out.removeLast()
        }
        out = out.trimmingCharacters(in: .whitespacesAndNewlines)
        if (out.hasPrefix("\"") && out.hasSuffix("\"")) || (out.hasPrefix("'") && out.hasSuffix("'")), out.count >= 2 {
            out = String(out.dropFirst().dropLast()).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return out
    }
}
