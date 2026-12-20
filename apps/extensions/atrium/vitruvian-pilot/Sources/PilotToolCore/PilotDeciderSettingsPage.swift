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

import VitruvianToolKit
import VitruvianToolProtocol

/// Well-formed Atrium block IDs for Pilot's Fast Decider & Safety settings section.
public enum DeciderBlocks {
    public static let mode = "decider.mode"
    public static let injectionGuard = "decider.injectionGuard"
    public static let geminiKey = "decider.geminiKey"
    public static let openaiKey = "decider.openaiKey"

    /// True when `block` belongs to the Fast Decider & Safety section.
    public static func owns(_ block: String?) -> Bool {
        guard let block else { return false }
        return block.hasPrefix("decider.")
    }
}

public extension PilotDeciderPanelState {
    /// Renders the Fast Decider & Safety controls inside Atrium's Pilot Settings panel.
    @UITreeBuilder
    func settingsBlocks(composer: Bool) -> [UIBlock] {
        let resolved = resolution
        heading("Fast Decider & Safety")
        choice(
            DeciderBlocks.mode,
            title: "Safety & click decider",
            value: settings.mode.rawValue,
            options: PilotDeciderMode.allCases.map {
                UIChoiceOption(value: $0.rawValue, title: .plain($0.title))
            }
        )
        text(.plain(settings.mode.summary), style: .secondary)
        row(
            nil,
            "Active decider",
            subtitle: .plain(resolved.activeSummary),
            icon: resolved.usesGeminiDecision ? "bolt.shield" : "shield"
        )
        if settings.mode == .auto || settings.mode == .geminiDecision {
            toggle(
                DeciderBlocks.injectionGuard,
                "Screen for on-screen prompt injections",
                isOn: settings.promptInjectionGuard
            )
            text(
                "Checks screenshots in the same ~150 ms Gemini Decision 2 call and pauses for confirmation when untrusted page instructions look suspicious.",
                style: .secondary
            )
            field(
                DeciderBlocks.geminiKey,
                title: .plain(hasGeminiKey ? "Gemini API key (Saved, shared with Pilot)" : "Gemini API key"),
                kind: .secret,
                submitTitle: composer ? "Save" : nil,
                clearOnSubmit: composer ? true : nil
            )
            text(
                .plain("Stored only in your Keychain under \(AgentRunner.keychainService). Reused across Gemini planner, Live mode, Companion Studio, and Gemini Decision 2."),
                style: .secondary
            )
        } else if settings.mode == .openaiDecisions {
            field(
                DeciderBlocks.openaiKey,
                title: .plain(hasOpenAIKey ? "OpenAI API key (Saved, shared with Pilot)" : "OpenAI API key"),
                kind: .secret,
                submitTitle: composer ? "Save" : nil,
                clearOnSubmit: composer ? true : nil
            )
            text(
                .plain("Stored only in your Keychain under \(AgentRunner.keychainService)."),
                style: .secondary
            )
        }
        if let msg = statusMessage, !msg.isEmpty {
            text(.plain(msg), style: .secondary)
        }
    }
}
