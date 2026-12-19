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

/// Well-formed Atrium block IDs for Companion Studio and the inline draft preview card.
public enum CompanionBlocks {
    public static let toggleStudio = "companion.toggle"
    public static let prompt = "companion.prompt"
    public static let size = "companion.size"
    public static let engine = "companion.engine"
    public static let modelPick = "companion.modelPick"
    public static let modelCustom = "companion.modelCustom"
    public static let baseURL = "companion.baseURL"
    public static let apiKey = "companion.apiKey"
    public static let upload = "companion.upload"
    public static let testOnScreen = "companion.test"
    public static let reset = "companion.reset"
    public static let applyDraft = "companion.draft.apply"
    public static let retryDraft = "companion.draft.retry"
    public static let cancelDraft = "companion.draft.cancel"
    public static let fallbackLiving = "companion.draft.fallbackLiving"
    public static let refreshModels = "companion.models.refresh"

    /// True when `block` belongs to Companion Studio or its draft preview card.
    public static func owns(_ block: String?) -> Bool {
        guard let block else { return false }
        return block.hasPrefix("companion.")
    }
}

public extension CompanionStudioState {
    /// Draft preview card shown whenever a companion draft is generating, ready, or failed
    /// (whether triggered from in-chat "Ask Pilot" or from Companion Studio).
    @UITreeBuilder
    func draftBlocks() -> [UIBlock] {
        switch draft {
        case .idle:
            [UIBlock]()

        case let .generating(prompt, engine, status):
            heading("Companion preview")
            progress(nil, label: .plain(status))
            if !prompt.isEmpty {
                text(.plain("Prompt: \(prompt) · Engine: \(engine.shortTitle)"), style: .secondary)
            }
            button(CompanionBlocks.cancelDraft, "Cancel")

        case let .ready(ready):
            heading("Companion preview")
            if let uri = ready.previewDataURI, !uri.isEmpty {
                image(uri, alt: .plain("\(ready.profile.name) companion preview"), height: 96)
            }
            row(
                nil,
                .plain(ready.profile.name),
                subtitle: .plain(ready.profile.tone.isEmpty ? "Default Pilot speaking tone" : ready.profile.tone),
                icon: "sparkles",
                trailing: .plain(ready.engineLabel)
            )
            button(CompanionBlocks.applyDraft, "Apply", style: .prominent)
            if ready.profile.engineUsed == "upload" {
                button(CompanionBlocks.retryDraft, "Choose another...")
            } else {
                button(CompanionBlocks.retryDraft, "Try again")
            }
            button(CompanionBlocks.cancelDraft, "Cancel")

        case let .failed(_, engine, error):
            heading("Companion preview")
            text(.plain("\(engine.shortTitle) could not create the preview: \(error)"), style: .secondary)
            if engine != .living {
                button(CompanionBlocks.fallbackLiving, "Use Free Living Character instead", style: .prominent)
            }
            button(CompanionBlocks.retryDraft, "Try again")
            button(CompanionBlocks.cancelDraft, "Cancel")
        }
    }

    /// Companion Studio UI blocks.
    /// - When `standalone == false` (inside the island panel), renders a compact **Companion**
    ///   toggle button that expands into the full studio section when opened.
    /// - When `standalone == true` (inside Atrium's Settings panel for Pilot), renders the full
    ///   studio directly without a collapse toggle.
    @UITreeBuilder
    func studioBlocks(composer: Bool, standalone: Bool = false) -> [UIBlock] {
        if !standalone {
            let toggleLabel: String = isOpen
                ? "Hide Companion"
                : (activeProfile.isDefault ? "Companion" : "Companion: \(activeProfile.name)")
            button(CompanionBlocks.toggleStudio, .plain(toggleLabel))
            if !isOpen, let msg = statusMessage, !msg.isEmpty {
                text(.plain(msg), style: .secondary)
            }
        }

        if standalone || isOpen {
            heading("Companion Studio")

            if standalone && hasDraftBanner {
                draftBlocks()
                divider()
            }

            // Current companion preview card.
            if let uri = activePreviewDataURI, !uri.isEmpty {
                image(uri, alt: .plain("\(activeProfile.name) active companion"), height: 96)
            }
            row(
                nil,
                .plain(activeProfile.name),
                subtitle: .plain(activeProfile.tone.isEmpty ? "Default Pilot speaking tone" : activeProfile.tone),
                icon: "sparkles",
                trailing: .plain(activeEngineLabel)
            )

            // On-screen companion size picker (updates the live overlay immediately).
            let sizeOptions = CompanionSize.allCases.map {
                UIChoiceOption(value: $0.rawValue, title: .plain($0.title))
            }
            choice(
                CompanionBlocks.size,
                title: "Companion size",
                value: settings.size.rawValue,
                options: sizeOptions
            )

            // Prompt input.
            field(
                CompanionBlocks.prompt,
                title: "Describe your companion",
                value: promptText.isEmpty ? nil : promptText,
                placeholder: "Describe your companion (look, name, vibe)...",
                submitTitle: composer ? "Create preview" : nil,
                submitIcon: composer ? "sparkles" : nil,
                clearOnSubmit: composer ? false : nil
            )
            text("Describe a look, name, and vibe, or ask in Ask Pilot (for example: \"customize your companion to a cosmic owl named Luna\").",
                 style: .secondary)

            // Image engine picker.
            let engineOptions = availableEngines.map {
                UIChoiceOption(value: $0.rawValue, title: .plain($0.title))
            }
            let selectedEngineValue = availableEngines.contains(settings.engine)
                ? settings.engine.rawValue
                : CompanionImageEngine.living.rawValue
            choice(
                CompanionBlocks.engine,
                title: "Image Engine",
                value: selectedEngineValue,
                options: engineOptions,
                enabled: !isGenerating
            )
            text(.plain(Self.engineHint(for: settings.engine)), style: .secondary)

            // Dynamic model picker / custom model field depending on engine.
            modelBlocks(composer: composer)

            // Custom OpenAI-compatible Base URL field.
            if settings.engine.requiresBaseURL {
                field(
                    CompanionBlocks.baseURL,
                    title: "Base URL",
                    value: settings.baseURL,
                    placeholder: "https://example.com/v1 or http://127.0.0.1:7860/v1",
                    submitTitle: composer ? "Save URL" : nil
                )
                text("HTTPS or local loopback HTTP only (127.0.0.1, localhost, [::1]).", style: .secondary)
            }

            // Cloud / optional custom API key field.
            if settings.engine.keyName != nil {
                let keyTitle: String = {
                    if hasEngineKey && keyReusedFromPilot {
                        return "API key (Saved, reused from Pilot)"
                    }
                    if hasEngineKey {
                        return "API key (Saved)"
                    }
                    return settings.engine.supportsOptionalAPIKey ? "API key (optional)" : "API key"
                }()
                field(
                    CompanionBlocks.apiKey,
                    title: .plain(keyTitle),
                    kind: .secret,
                    submitTitle: composer ? "Save" : nil,
                    clearOnSubmit: composer ? true : nil
                )
                let keyHint = keyReusedFromPilot
                    ? "Saved in your Keychain under \(AgentRunner.keychainService) and shared with Pilot's planner."
                    : "Stored only in your Keychain under \(AgentRunner.keychainService); never written to profile.json or logs."
                text(.plain(keyHint), style: .secondary)
            }

            // Studio utility actions.
            button(CompanionBlocks.upload, "Upload image...", enabled: !isGenerating)
            button(
                CompanionBlocks.testOnScreen,
                testingOnScreen ? "Testing on screen…" : "Test on screen",
                enabled: !testingOnScreen
            )
            if !activeProfile.isDefault {
                button(CompanionBlocks.reset, "Reset to default", style: .destructive, enabled: !isGenerating)
            }

            if let msg = statusMessage, !msg.isEmpty {
                text(.plain(msg), style: .secondary)
            }
        }
    }

    @UITreeBuilder
    private func modelBlocks(composer: Bool) -> [UIBlock] {
        switch settings.engine {
        case .living, .applePlayground:
            [UIBlock]()

        case .custom:
            field(
                CompanionBlocks.modelCustom,
                title: "Image Model",
                value: settings.model,
                placeholder: "e.g. flux-schnell or gpt-image-1",
                submitTitle: composer ? "Use" : nil
            )

        case .gemini, .openai, .openrouter, .ollama, .omlx:
            let options = modelOptions(for: settings.engine)
            if !options.isEmpty {
                choice(
                    CompanionBlocks.modelPick,
                    title: "Image Model",
                    value: selectedModelChoiceValue(for: settings.engine),
                    options: options,
                    enabled: !isGenerating
                )
            } else if let problem = imageModels[settings.engine.rawValue]?.problem, !problem.isEmpty {
                text(.plain("\(settings.engine.shortTitle): \(problem)."), style: .secondary)
            } else if settings.engine.supportsModelListing {
                text(.plain("Checking \(settings.engine.shortTitle) image models…"), style: .secondary)
            }

            if settings.engine == .gemini || settings.engine == .openrouter {
                let pinned = (settings.model.lowercased() == "auto") ? "" : settings.model
                field(
                    CompanionBlocks.modelCustom,
                    title: "Pin model ID (optional)",
                    value: pinned,
                    placeholder: settings.engine == .gemini ? "Leave blank for Auto (Latest)" : "e.g. google/gemini-3.1-flash-image",
                    submitTitle: composer ? "Pin" : nil
                )
            }
        }
    }
}
