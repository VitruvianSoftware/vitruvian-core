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

import CoreGraphics
import Foundation
import FreefallClient
import PilotToolCore
import VitruvianToolProtocol
import XCTest

final class CompanionStudioTests: XCTestCase {
    private func brainPath() -> String? {
        let env = ProcessInfo.processInfo.environment
        guard let rel = env["PILOT_BRAIN"] else { return nil }
        let base = env["TEST_SRCDIR"].map { "\($0)/_main/" } ?? ""
        return FileManager.default.fileExists(atPath: base + rel) ? base + rel : rel
    }

    private func makeTestTempDir(_ label: String) throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("pilot-companion-studio-\(label)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    private func makeSamplePreviewURI() throws -> String {
        let cs = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
        let ctx = try XCTUnwrap(CGContext(
            data: nil, width: 64, height: 64, bitsPerComponent: 8, bytesPerRow: 256, space: cs,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        ))
        ctx.clear(CGRect(x: 0, y: 0, width: 64, height: 64))
        ctx.setFillColor(CGColor(srgbRed: 0.49, green: 0.36, blue: 1.0, alpha: 1.0))
        ctx.fillEllipse(in: CGRect(x: 12, y: 12, width: 40, height: 40))
        let img = try XCTUnwrap(ctx.makeImage())
        return try CompanionImageCutout.makeCompactPreview(from: img, initialSize: 64).1
    }

    // MARK: - Preferences, Settings Store & URL Validation

    func testCompanionImageSettingsLoadingAndURLValidation() throws {
        let defaults = CompanionImageSettings.load { _ in nil }
        XCTAssertEqual(defaults, CompanionImageSettings(engine: .living, model: "", baseURL: ""))

        for engine in CompanionImageEngine.allCases {
            let loaded = CompanionImageSettings.load { key in
                switch key {
                case CompanionImageSettings.engineKey: return engine.rawValue
                case CompanionImageSettings.modelKey: return "  test-model\n"
                case CompanionImageSettings.baseURLKey: return "https://images.example.com/v1"
                default: return nil
                }
            }
            XCTAssertEqual(loaded.engine, engine)
            XCTAssertEqual(loaded.model, "test-model")
            XCTAssertEqual(loaded.baseURL, "https://images.example.com/v1")
        }

        let invalid = CompanionImageSettings.load { key in
            switch key {
            case CompanionImageSettings.engineKey: return "not-an-engine"
            case CompanionImageSettings.baseURLKey: return "http://evil.example.com/v1"
            default: return nil
            }
        }
        XCTAssertEqual(invalid.engine, .living)
        XCTAssertEqual(invalid.baseURL, "")

        // Allowed URLs: HTTPS anywhere or loopback HTTP.
        for validURL in [
            "https://api.example.com/v1",
            "https://images.internal.local:8443/v1",
            "http://127.0.0.1:7860/v1",
            "http://localhost:8000/v1",
            "http://[::1]:8080/v1",
            "http://127.0.1.5:5000/v1",
        ] {
            XCTAssertTrue(CompanionImageSettings.isValidBaseURL(validURL), "expected valid: \(validURL)")
            XCTAssertTrue(PilotPreferences.isValidCompanionBaseURL(validURL), "expected valid: \(validURL)")
        }

        // Refused URLs: cleartext non-loopback HTTP, credentials, bad schemes, whitespace.
        for badURL in [
            "",
            "   ",
            "nonsense",
            "http://example.com/v1",
            "http://192.168.1.42:8000/v1",
            "http://10.0.0.5:8000/v1",
            "http://localhost.evil.com/v1",
            "https://user:pass@example.com/v1",
            "http://user@127.0.0.1:8000/v1",
            "file:///etc/passwd",
            "ftp://example.com/v1",
            "https://example.com/has space",
        ] {
            XCTAssertFalse(CompanionImageSettings.isValidBaseURL(badURL), "expected invalid: \(badURL)")
            XCTAssertFalse(PilotPreferences.isValidCompanionBaseURL(badURL), "expected invalid: \(badURL)")
        }

        // Atomic CompanionSettingsStore persistence & corrupt-file fallback.
        let dir = try makeTestTempDir("settings")
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = CompanionSettingsStore(toolDataDirectory: dir)
        XCTAssertEqual(store.load(), CompanionImageSettings())

        let saved = try store.save(CompanionImageSettings(
            engine: .custom,
            model: "flux-schnell",
            baseURL: "http://127.0.0.1:7860/v1"
        ))
        XCTAssertEqual(saved.engine, .custom)
        XCTAssertEqual(store.load(), saved)

        // Corrupt JSON falls back cleanly to defaults.
        try Data("{corrupt".utf8).write(to: store.settingsURL)
        XCTAssertEqual(store.load(), CompanionImageSettings())
    }

    func testCompanionSizeSettingsBackwardCompatibilityAndRoundTrip() throws {
        // Legacy settings.json without "size" decodes cleanly to .medium (64 pt).
        let legacyJSON = Data(#"{"engine":"gemini","model":"auto","baseURL":""}"#.utf8)
        let decodedLegacy = try JSONDecoder().decode(CompanionImageSettings.self, from: legacyJSON)
        XCTAssertEqual(decodedLegacy.engine, .gemini)
        XCTAssertEqual(decodedLegacy.model, "auto")
        XCTAssertEqual(decodedLegacy.size, .medium)
        XCTAssertEqual(decodedLegacy.size.points, 64)

        // Unknown size value degrades gracefully to .medium without discarding engine/model/baseURL.
        let unknownSizeJSON = Data(#"{"engine":"custom","model":"flux","baseURL":"https://images.example.com/v1","size":"giant"}"#.utf8)
        let decodedUnknown = try JSONDecoder().decode(CompanionImageSettings.self, from: unknownSizeJSON)
        XCTAssertEqual(decodedUnknown.engine, .custom)
        XCTAssertEqual(decodedUnknown.model, "flux")
        XCTAssertEqual(decodedUnknown.baseURL, "https://images.example.com/v1")
        XCTAssertEqual(decodedUnknown.size, .medium)

        // Expected raw values, points, titles, JSON round-trip, key-value loader, and atomic store persistence for all 4 sizes.
        let expected: [(CompanionSize, String, CGFloat, String)] = [
            (.small, "small", 42, "Small (42 pt)"),
            (.medium, "medium", 64, "Medium (64 pt)"),
            (.large, "large", 96, "Large (96 pt)"),
            (.extraLarge, "extra-large", 128, "Extra Large (128 pt)"),
        ]
        XCTAssertEqual(CompanionSize.allCases.count, expected.count)

        let dir = try makeTestTempDir("size-settings")
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = CompanionSettingsStore(toolDataDirectory: dir)

        for (size, rawValue, points, title) in expected {
            XCTAssertEqual(size.rawValue, rawValue)
            XCTAssertEqual(size.points, points)
            XCTAssertEqual(size.title, title)

            let settings = CompanionImageSettings(engine: .living, model: "", baseURL: "", size: size)
            let encoded = try JSONEncoder().encode(settings)
            let decoded = try JSONDecoder().decode(CompanionImageSettings.self, from: encoded)
            XCTAssertEqual(decoded, settings)

            let kvLoaded = CompanionImageSettings.load { key in
                key == CompanionImageSettings.sizeKey ? rawValue : nil
            }
            XCTAssertEqual(kvLoaded.size, size)

            let saved = try store.save(settings)
            XCTAssertEqual(saved.size, size)
            XCTAssertEqual(store.load(), saved)
        }
    }

    // MARK: - Studio State Transitions

    func testStudioStateTransitionsAndEngineModelOptions() {
        var studio = CompanionStudioState()
        XCTAssertFalse(studio.isOpen)
        XCTAssertFalse(studio.availableEngines.contains(.applePlayground))

        // Selecting apple-playground while unavailable falls back safely to .living.
        studio.selectEngine(.applePlayground, hasKey: false)
        XCTAssertEqual(studio.settings.engine, .living)

        // Once available, apple-playground appears and can be selected.
        studio.imagePlaygroundAvailable = true
        XCTAssertTrue(studio.availableEngines.contains(.applePlayground))
        studio.selectEngine(.applePlayground, hasKey: false)
        XCTAssertEqual(studio.settings.engine, .applePlayground)

        // Gemini defaults to "auto" -> "Auto (Latest: ...)" plus discovered models, capped at 64.
        studio.selectEngine(.gemini, hasKey: true)
        XCTAssertEqual(studio.settings.engine, .gemini)
        XCTAssertEqual(studio.settings.model, "auto")
        XCTAssertTrue(studio.keyReusedFromPilot)
        XCTAssertEqual(studio.modelOptions(for: .gemini).first?.value, "auto")
        XCTAssertEqual(
            studio.modelOptions(for: .gemini).first?.title,
            .plain("Auto (Latest: gemini-nano-banana-3)")
        )

        let manyModels = (0..<80).map { "gemini-image-v\($0)" }
        studio.updateModelList(
            CompanionImageModelList(models: ["auto", "gemini-nano-banana-4"] + manyModels, defaultModel: "gemini-nano-banana-4"),
            for: .gemini
        )
        let geminiOpts = studio.modelOptions(for: .gemini)
        XCTAssertEqual(geminiOpts.first?.value, "auto")
        XCTAssertEqual(geminiOpts.first?.title, .plain("Auto (Latest: gemini-nano-banana-4)"))
        XCTAssertLessThanOrEqual(geminiOpts.count, UILimits.maxChoiceOptions)
        XCTAssertEqual(Set(geminiOpts.map(\.value)).count, geminiOpts.count, "no duplicate choice values")

        // Custom URL validation rejects cleartext non-loopback without losing prior valid value.
        studio.selectEngine(.custom, hasKey: false)
        XCTAssertFalse(studio.keyReusedFromPilot)
        XCTAssertTrue(studio.setBaseURL("http://127.0.0.1:7860/v1"))
        XCTAssertEqual(studio.settings.baseURL, "http://127.0.0.1:7860/v1")
        XCTAssertFalse(studio.setBaseURL("http://remote-host.example/v1"))
        XCTAssertEqual(studio.settings.baseURL, "http://127.0.0.1:7860/v1", "invalid URL must not overwrite saved URL")
        XCTAssertNotNil(studio.statusMessage)

        // Draft generation -> ready -> apply -> reset transitions.
        let luna = CompanionDesigner.designOffline(prompt: "a purple cosmic owl named Luna", variation: 0)
        studio.beginGenerating(prompt: "a purple cosmic owl named Luna", engine: .living)
        XCTAssertTrue(studio.isGenerating)
        XCTAssertTrue(studio.hasDraftBanner)
        XCTAssertTrue(studio.activeProfile.isDefault, "active companion stays untouched while generating")

        let draft = CompanionDraft(
            profile: luna,
            avatarPNG: nil,
            previewDataURI: "data:image/png;base64,iVBORw0KGgo=",
            designSource: .offline,
            variation: 0,
            engineLabel: "Living Character"
        )
        studio.finishGenerating(draft)
        XCTAssertFalse(studio.isGenerating)
        XCTAssertTrue(studio.hasDraftBanner)

        let applied = studio.applyDraft()
        XCTAssertEqual(applied, draft)
        XCTAssertEqual(studio.activeProfile.name, "Luna")
        XCTAssertEqual(studio.activePreviewDataURI, draft.previewDataURI)
        XCTAssertFalse(studio.hasDraftBanner)

        // Failure & cancel leave active companion untouched.
        studio.failGenerating(prompt: "a neon fox", engine: .gemini, error: "missing GEMINI_API_KEY")
        XCTAssertTrue(studio.hasDraftBanner)
        XCTAssertEqual(studio.activeProfile.name, "Luna")
        studio.cancelDraft()
        XCTAssertFalse(studio.hasDraftBanner)
        XCTAssertEqual(studio.activeProfile.name, "Luna")

        // Reset restores default companion.
        studio.applyReset()
        XCTAssertTrue(studio.activeProfile.isDefault)
        XCTAssertEqual(studio.activeProfile.name, CompanionProfile.defaultName)

        // Size picker state transitions work for both default and custom companions.
        studio.selectSize(.large)
        XCTAssertEqual(studio.settings.size, .large)
        XCTAssertTrue(studio.statusMessage?.contains("Large (96 pt)") == true)
        studio.activeProfile = luna
        studio.selectSize(.extraLarge)
        XCTAssertEqual(studio.settings.size, .extraLarge)
        XCTAssertEqual(studio.statusMessage, "Companion size set to Extra Large (128 pt).")
    }

    // MARK: - UITree Encoding, Protocol Validation & Size Budget

    func testStudioAndIslandUITreeEncodingAndLimits() throws {
        let previewURI = try makeSamplePreviewURI()
        XCTAssertLessThan(previewURI.utf8.count, CompanionImageCutout.maxPreviewDataURIBytes)

        let luna = CompanionDesigner.designOffline(prompt: "a sleepy purple cosmic owl named Luna", variation: 0)
        let readyDraft = CompanionDraft(
            profile: luna,
            avatarPNG: nil,
            previewDataURI: previewURI,
            designSource: .offline,
            variation: 0,
            engineLabel: "Living Character"
        )

        var scenarios: [(String, CompanionStudioState)] = []

        // 1. Default collapsed
        scenarios.append(("default-collapsed", CompanionStudioState()))

        // 2. Expanded Studio across every engine (including apple-playground, custom, cloud with reused key)
        for engine in CompanionImageEngine.allCases {
            var s = CompanionStudioState()
            s.isOpen = true
            s.imagePlaygroundAvailable = true
            s.activeProfile = luna
            s.activePreviewDataURI = previewURI
            s.selectEngine(engine, hasKey: engine.keyName != nil)
            if engine == .custom {
                _ = s.setBaseURL("https://images.example.com/v1")
                s.selectModel("flux-schnell")
            } else if engine == .ollama {
                s.updateModelList(CompanionImageModelList(models: ["x/z-image-turbo", "x/flux2-klein"], defaultModel: "x/z-image-turbo"), for: .ollama)
            } else if engine == .omlx {
                s.updateModelList(CompanionImageModelList(models: [], defaultModel: "", problem: "not running"), for: .omlx)
            }
            scenarios.append(("studio-\(engine.rawValue)", s))
        }

        // 3. In-chat generating draft (studio collapsed)
        var generating = CompanionStudioState()
        generating.beginGenerating(prompt: "a neon cyber fox named Nova", engine: .gemini)
        scenarios.append(("draft-generating", generating))

        // 4. Ready draft + active preview both present simultaneously (worst-case tree byte size)
        var dualPreview = CompanionStudioState()
        dualPreview.isOpen = true
        dualPreview.activeProfile = luna
        dualPreview.activePreviewDataURI = previewURI
        dualPreview.finishGenerating(readyDraft)
        scenarios.append(("draft-ready-dual-preview", dualPreview))

        // 5. Failed raster draft showing Living Character fallback button
        var failed = CompanionStudioState()
        failed.isOpen = true
        failed.failGenerating(prompt: "a golden dragon", engine: .openai, error: "OPENAI_API_KEY is missing")
        scenarios.append(("draft-failed", failed))

        let pilot = PilotTool(runner: DryRunChecks())
        var agent = AgentState()
        agent.companionName = "Luna"
        agent.said = "All set!"

        for (label, studio) in scenarios {
            for composer in [false, true] {
                let islandTree = pilot.islandPage(agent: agent, companion: studio, composer: composer)
                let settingsTree = pilot.settingsPage(companion: studio, composer: composer)

                for (pageName, tree) in [("island", islandTree), ("settings", settingsTree)] {
                    let data = try JSONEncoder().encode(tree)
                    XCTAssertLessThan(
                        data.count,
                        UILimits.maxTreeBytes,
                        "\(label) (\(pageName), composer=\(composer)) exceeded 256 KB tree limit: \(data.count) bytes"
                    )
                    XCTAssertLessThanOrEqual(
                        tree.blocks.count,
                        UILimits.maxBlocks,
                        "\(label) (\(pageName)) exceeded \(UILimits.maxBlocks) blocks"
                    )
                    let decoded = try JSONDecoder().decode(UITree.self, from: data)
                    XCTAssertEqual(decoded.blocks.count, tree.blocks.count)

                    if !composer {
                        for block in decoded.blocks {
                            if case .field(let f) = block.content {
                                XCTAssertNil(f.submitTitle, "\(label)/\(pageName) leaked submitTitle without composer")
                                XCTAssertNil(f.submitIcon, "\(label)/\(pageName) leaked submitIcon without composer")
                                XCTAssertNotEqual(f.clearOnSubmit, true, "\(label)/\(pageName) leaked clearOnSubmit without composer")
                            }
                        }
                    }
                }
            }
        }

        // Verify expected key controls appear in rendered JSON.
        let dualJSON = String(decoding: try JSONEncoder().encode(pilot.islandPage(agent: agent, companion: dualPreview, composer: true)), as: UTF8.self)
        XCTAssertTrue(dualJSON.contains(CompanionBlocks.applyDraft))
        XCTAssertTrue(dualJSON.contains(CompanionBlocks.retryDraft))
        XCTAssertTrue(dualJSON.contains(CompanionBlocks.cancelDraft))
        XCTAssertTrue(dualJSON.contains(CompanionBlocks.reset))
        XCTAssertTrue(dualJSON.contains("Luna: All set!"))

        let failedJSON = String(decoding: try JSONEncoder().encode(pilot.islandPage(agent: agent, companion: failed, composer: true)), as: UTF8.self)
        XCTAssertTrue(failedJSON.contains(CompanionBlocks.fallbackLiving))
        XCTAssertTrue(failedJSON.contains("Use Free Living Character instead"))

        // Uploaded image drafts label retry as "Choose another..." instead of "Try again".
        var uploaded = CompanionStudioState()
        let uploadProfile = CompanionProfile(
            mode: .image,
            prompt: "",
            name: "Pixel",
            tone: "",
            palette: .mintPlush,
            trailStyle: .sparkles,
            imageFilename: CompanionProfile.defaultAvatarFilename,
            engineUsed: "upload"
        )
        uploaded.finishGenerating(CompanionDraft(
            profile: uploadProfile,
            avatarPNG: Data([0x89, 0x50]),
            previewDataURI: previewURI,
            designSource: nil,
            variation: 0,
            engineLabel: "Uploaded image"
        ))
        let uploadJSON = String(decoding: try JSONEncoder().encode(pilot.islandPage(agent: agent, companion: uploaded, composer: true)), as: UTF8.self)
        XCTAssertTrue(uploadJSON.contains("Choose another..."))
        XCTAssertFalse(uploadJSON.contains("Try again"))
        XCTAssertTrue(dualJSON.contains("Try again"))

        var geminiReused = CompanionStudioState()
        geminiReused.isOpen = true
        geminiReused.selectEngine(.gemini, hasKey: true)
        let geminiJSON = String(decoding: try JSONEncoder().encode(pilot.settingsPage(companion: geminiReused, composer: true)), as: UTF8.self)
        XCTAssertTrue(geminiJSON.contains("reused from Pilot"))
        XCTAssertTrue(geminiJSON.contains("Auto (Latest: gemini-nano-banana-3)"))

        // Verify CompanionBlocks.size picker appears with all 4 options in both island and Settings panels.
        for size in CompanionSize.allCases {
            var sized = CompanionStudioState()
            sized.isOpen = true
            sized.activeProfile = luna
            sized.activePreviewDataURI = previewURI
            sized.selectSize(size)

            for (pageName, tree) in [
                ("island", pilot.islandPage(agent: agent, companion: sized, composer: true)),
                ("settings", pilot.settingsPage(companion: sized, composer: true)),
            ] {
                let encoded = try JSONEncoder().encode(tree)
                XCTAssertLessThan(encoded.count, UILimits.maxTreeBytes, "\(pageName) exceeded 256 KB for size \(size)")
                XCTAssertLessThanOrEqual(tree.blocks.count, UILimits.maxBlocks, "\(pageName) exceeded 200 blocks for size \(size)")

                let sizeBlock = try XCTUnwrap(
                    tree.blocks.first { $0.id == CompanionBlocks.size },
                    "\(pageName) missing \(CompanionBlocks.size) picker"
                )
                guard case .choice(let choice) = sizeBlock.content else {
                    XCTFail("\(CompanionBlocks.size) in \(pageName) should be a choice block")
                    return
                }
                XCTAssertEqual(choice.title, .plain("Companion size"))
                XCTAssertEqual(choice.value, size.rawValue)
                XCTAssertEqual(choice.options.map(\.value), ["small", "medium", "large", "extra-large"])
                XCTAssertEqual(
                    choice.options.map(\.title),
                    [
                        .plain("Small (42 pt)"),
                        .plain("Medium (64 pt)"),
                        .plain("Large (96 pt)"),
                        .plain("Extra Large (128 pt)"),
                    ]
                )
            }
        }
    }

    // MARK: - AgentRunner Companion Env & Intent Interception

    func testAgentRunnerCompanionEnvPropagation() {
        // Default companion passes no companion env vars and clears stale inherited ones.
        let defaultEnv = AgentRunner.brainEnvironment(
            model: "ollama:gemma4:26b",
            base: [
                "FREEFALL_COMPANION_NAME": "Stale",
                "FREEFALL_COMPANION_TONE": "Stale tone",
            ],
            token: "tok",
            key: { _ in nil },
            companion: .default
        )
        XCTAssertNil(defaultEnv["FREEFALL_COMPANION_NAME"])
        XCTAssertNil(defaultEnv["FREEFALL_COMPANION_TONE"])

        // Custom companion propagates FREEFALL_COMPANION_NAME and FREEFALL_COMPANION_TONE.
        let custom = CompanionProfile(
            mode: .living,
            prompt: "a purple cosmic owl named Luna",
            name: "Luna",
            tone: "Warm, observant, and concise.",
            palette: .cosmicPurple,
            living: LivingTraits(silhouette: .owl, eyes: .starry, mouth: .beak, headgear: .none, flair: .wings),
            trailStyle: .sparkles
        )
        let customEnv = AgentRunner.brainEnvironment(
            model: "ollama:gemma4:26b",
            base: [:],
            token: "tok",
            key: { _ in nil },
            companion: custom
        )
        XCTAssertEqual(customEnv["FREEFALL_COMPANION_NAME"], "Luna")
        XCTAssertEqual(customEnv["FREEFALL_COMPANION_TONE"], "Warm, observant, and concise.")

        // setCompanion updates AgentState.companionName and clears on reset.
        let runner = AgentRunner(brainPath: "/nonexistent/pilot-brain")
        runner.setCompanion(custom)
        XCTAssertEqual(runner.state.companionName, "Luna")
        XCTAssertEqual(runner.state.displayName, "Luna")
        runner.setCompanion(.default)
        XCTAssertNil(runner.state.companionName)
        XCTAssertEqual(runner.state.displayName, "Pilot")

        // refreshKey ignores unrelated Keychain accounts without altering hasKey.
        XCTAssertTrue(runner.setModel("gemini:gemini-4-neon"))
        let beforeRefresh = runner.state.hasKey
        runner.refreshKey(forAccount: "OPENAI_API_KEY")
        XCTAssertEqual(runner.state.hasKey, beforeRefresh)
    }

    func testAgentRunnerInterceptsCustomizeAndResetIntentsForTypedAndVoiceInput() {
        let runner = AgentRunner(brainPath: "/nonexistent/pilot-brain")
        runner.setMode(.background)  // No targetApp: any unintercepted screen task fails with backgroundNeedsApp.

        var captured: [CompanionIntentResult] = []
        runner.companionIntentHandler = { intent in
            captured.append(intent)
            return true
        }

        // Typed customization prompt is intercepted before screen automation.
        runner.run("customize your companion to a purple cosmic owl named Luna")
        XCTAssertEqual(captured, [.customize(prompt: "a purple cosmic owl named Luna")])
        XCTAssertNil(runner.state.error)
        XCTAssertEqual(runner.state.phase, .idle)
        XCTAssertTrue(runner.state.history.isEmpty)

        // Voice reset prompt (heardSpeech -> run) is intercepted before screen automation.
        runner.heardSpeech("reset your companion")
        XCTAssertEqual(captured, [.customize(prompt: "a purple cosmic owl named Luna"), .reset])
        XCTAssertEqual(runner.state.heard, "reset your companion")
        XCTAssertNil(runner.state.error)
        XCTAssertEqual(runner.state.phase, .idle)

        // Ordinary screen tasks are NEVER intercepted.
        runner.run("open Chrome and draw a fox")
        XCTAssertEqual(captured.count, 2)
        XCTAssertEqual(runner.state.error, AgentRunner.backgroundNeedsApp)

        runner.heardSpeech("change my avatar in Slack")
        XCTAssertEqual(captured.count, 2)
        XCTAssertEqual(runner.state.error, AgentRunner.backgroundNeedsApp)
    }

    // MARK: - CompanionBrainCLI Scoped Env & Live Model Listing

    func testCompanionBrainCLIEnvironmentIsolationAndLiveOpenAIModelList() throws {
        let allKeys: [String: String] = [
            "GEMINI_API_KEY": "g-secret",
            "OPENAI_API_KEY": "o-secret",
            "OPENROUTER_API_KEY": "r-secret",
            "CUSTOM_IMAGE_API_KEY": "c-secret",
            "ANTHROPIC_API_KEY": "a-secret",
        ]

        // Gemini gets ONLY GEMINI_API_KEY; unrelated keys are scrubbed even if present in base env.
        let geminiEnv = CompanionBrainCLI.imageEnvironment(
            engine: .gemini,
            base: ["PATH": "/usr/bin", "OPENAI_API_KEY": "leaked", "ANTHROPIC_API_KEY": "leaked"],
            key: { allKeys[$0] }
        )
        XCTAssertEqual(geminiEnv["GEMINI_API_KEY"], "g-secret")
        XCTAssertNil(geminiEnv["OPENAI_API_KEY"])
        XCTAssertNil(geminiEnv["OPENROUTER_API_KEY"])
        XCTAssertNil(geminiEnv["CUSTOM_IMAGE_API_KEY"])
        XCTAssertNil(geminiEnv["ANTHROPIC_API_KEY"])

        // oMLX reads ~/.omlx settings and injects no cloud API keys.
        let omlxHome = try makeTestTempDir("omlx")
        defer { try? FileManager.default.removeItem(at: omlxHome) }
        try Data(#"{"server":{"host":"127.0.0.1","port":8123}}"#.utf8)
            .write(to: omlxHome.appendingPathComponent("settings.json"))
        try Data("omlx-secret\n".utf8)
            .write(to: omlxHome.appendingPathComponent("api-key"))
        let omlxEnv = CompanionBrainCLI.imageEnvironment(
            engine: .omlx,
            base: ["GEMINI_API_KEY": "leaked"],
            key: { allKeys[$0] },
            omlxHome: omlxHome
        )
        XCTAssertEqual(omlxEnv["FREEFALL_OPENAI_COMPATIBLE_BASE_URL"], "http://127.0.0.1:8123/v1")
        XCTAssertEqual(omlxEnv["OPENAI_COMPATIBLE_API_KEY"], "omlx-secret")
        XCTAssertNil(omlxEnv["GEMINI_API_KEY"])

        // Ollama injects no secrets at all.
        let ollamaEnv = CompanionBrainCLI.imageEnvironment(
            engine: .ollama,
            base: ["OPENAI_API_KEY": "leaked"],
            key: { allKeys[$0] }
        )
        XCTAssertNil(ollamaEnv["OPENAI_API_KEY"])

        // Live smoke check against the real `pilot-brain image models --provider openai`.
        if let brain = brainPath() {
            let list = CompanionBrainCLI.listImageModels(brainPath: brain, engine: .openai, key: { _ in nil })
            XCTAssertEqual(list.models, ["gpt-image-1", "gpt-image-1-mini"])
            XCTAssertEqual(list.defaultModel, "gpt-image-1")
            XCTAssertNil(list.problem)
        }
    }

    // MARK: - Manifest Contract

    func testManifestDeclaresCustomizeCommandAndSettingsPanelWithinLimits() throws {
        let url = try XCTUnwrap(PilotToolCoreTests.manifestURL())
        let data = try Data(contentsOf: url)
        let manifest = try ToolManifestFile.read(data).get()

        let commands = manifest.contributes?.commands ?? []
        let customize = try XCTUnwrap(commands.first { $0.id == "customizeCompanion" })
        XCTAssertEqual(customize.title.english, "Pilot: Customize Companion")
        XCTAssertEqual(customize.icon, "sparkles")
        XCTAssertEqual(customize.surfaces, ["commandBar"])

        let panels = manifest.contributes?.panels ?? []
        XCTAssertTrue(panels.contains { $0.id == PilotTool.islandPanel && $0.placement == "island" })
        XCTAssertTrue(panels.contains { $0.id == PilotTool.settingsPanel && $0.placement == "settings" })

        XCTAssertLessThanOrEqual(manifest.preferences?.count ?? 0, ManifestLimits.maxPreferences)
    }
}
