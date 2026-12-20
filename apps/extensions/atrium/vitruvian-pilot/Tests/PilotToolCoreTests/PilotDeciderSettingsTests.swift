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
import PilotToolCore
import VitruvianToolKit
import VitruvianToolProtocol
import XCTest

final class PilotDeciderSettingsTests: XCTestCase {
    func testAutoUsesGeminiDecisionWhenGeminiKeyIsSavedRegardlessOfPlanner() {
        let settings = PilotDeciderSettings(mode: .auto, promptInjectionGuard: true)
        for planner in [
            "ollama:gemma4:26b",
            "omlx:Qwen4-35B-A3B-oQ6e-mtp",
            "agy:helium-medium",
            "claude-code:sonnet",
            "openai:gpt-5.4",
            "gemini:gemini-2.5-flash",
        ] {
            let res = settings.resolve(for: planner, hasKey: { $0 == "GEMINI_API_KEY" })
            XCTAssertEqual(res.spec, PilotDeciderSettings.geminiDecisionSpec, planner)
            XCTAssertTrue(res.usesGeminiDecision, planner)
            XCTAssertNil(res.missingKeyAccount, planner)
        }
    }

    func testAutoFallsBackToPlannerWhenNoGeminiKeyIsSaved() {
        let settings = PilotDeciderSettings(mode: .auto)
        let ollama = settings.resolve(for: "ollama:gemma4:26b", hasKey: { _ in false })
        XCTAssertEqual(ollama.spec, "structured:ollama:gemma4:26b")
        XCTAssertFalse(ollama.usesGeminiDecision)

        let openai = settings.resolve(for: "openai:gpt-5.4", hasKey: { $0 == "OPENAI_API_KEY" })
        XCTAssertNil(openai.spec, "OpenAI planner falls back to brain default OpenAI Decisions")
        XCTAssertFalse(openai.usesGeminiDecision)
    }

    func testManualModesAndMissingKeyFallbacks() {
        let geminiMissing = PilotDeciderSettings(mode: .geminiDecision)
            .resolve(for: "ollama:gemma4:26b", hasKey: { _ in false })
        XCTAssertEqual(geminiMissing.spec, "structured:ollama:gemma4:26b")
        XCTAssertEqual(geminiMissing.missingKeyAccount, "GEMINI_API_KEY")
        XCTAssertFalse(geminiMissing.usesGeminiDecision)

        let matchPlanner = PilotDeciderSettings(mode: .matchPlanner)
            .resolve(for: "ollama:gemma4:26b", hasKey: { $0 == "GEMINI_API_KEY" })
        XCTAssertEqual(matchPlanner.spec, "structured:ollama:gemma4:26b")
        XCTAssertFalse(matchPlanner.usesGeminiDecision)

        let openaiOk = PilotDeciderSettings(mode: .openaiDecisions)
            .resolve(for: "ollama:gemma4:26b", hasKey: { $0 == "OPENAI_API_KEY" })
        XCTAssertNil(openaiOk.spec)
        XCTAssertNil(openaiOk.missingKeyAccount)

        let local = PilotDeciderSettings(mode: .local)
            .resolve(for: "gemini:gemini-2.5-flash", hasKey: { _ in true })
        XCTAssertEqual(local.spec, "local")
    }

    func testBrainEnvironmentInjectsGeminiKeyForNonGeminiPlannerWhenDecision2Active() {
        let keys = ["GEMINI_API_KEY": "test-gemini-secret"]
        let env = AgentRunner.brainEnvironment(
            model: "ollama:gemma4:26b",
            base: ["PATH": "/usr/bin"],
            token: "tok-123",
            key: { keys[$0] },
            deciderSettings: PilotDeciderSettings(mode: .auto, promptInjectionGuard: true)
        )
        XCTAssertEqual(env["GEMINI_API_KEY"], "test-gemini-secret")
        XCTAssertEqual(env[PilotDeciderSettings.promptInjectionGuardEnv], "1")

        let envGuardOff = AgentRunner.brainEnvironment(
            model: "ollama:gemma4:26b",
            base: [:],
            token: "tok-123",
            key: { keys[$0] },
            deciderSettings: PilotDeciderSettings(mode: .matchPlanner, promptInjectionGuard: false)
        )
        XCTAssertNil(envGuardOff["GEMINI_API_KEY"], "matchPlanner on Ollama should not inject unused Gemini key")
        XCTAssertEqual(envGuardOff[PilotDeciderSettings.promptInjectionGuardEnv], "0")
    }

    func testStoreRoundTripAndCorruptFallback() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("pilot-decider-tests-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let store = PilotDeciderSettingsStore(toolDataDirectory: dir)
        XCTAssertEqual(store.load(), PilotDeciderSettings())

        let custom = PilotDeciderSettings(mode: .geminiDecision, promptInjectionGuard: false)
        try store.save(custom)
        XCTAssertEqual(store.load(), custom)

        try Data("not-json".utf8).write(to: store.settingsURL)
        XCTAssertEqual(store.load(), PilotDeciderSettings())
    }

    func testSettingsPageRendersDeciderControlsWithinProtocolLimits() throws {
        let pilot = PilotTool(runner: DryRunChecks())
        for mode in PilotDeciderMode.allCases {
            for composer in [false, true] {
                let decider = PilotDeciderPanelState(
                    settings: PilotDeciderSettings(mode: mode, promptInjectionGuard: true),
                    activeModel: "ollama:gemma4:26b",
                    hasGeminiKey: mode == .auto || mode == .geminiDecision,
                    hasOpenAIKey: mode == .openaiDecisions,
                    statusMessage: "Ready"
                )
                let tree = pilot.settingsPage(companion: CompanionStudioState(), decider: decider, composer: composer)
                let data = try JSONEncoder().encode(tree)
                XCTAssertLessThan(data.count, UILimits.maxTreeBytes)
                XCTAssertLessThanOrEqual(tree.blocks.count, UILimits.maxBlocks)
                let decoded = try JSONDecoder().decode(UITree.self, from: data)
                if !composer {
                    for block in decoded.blocks {
                        if case .field(let f) = block.content {
                            XCTAssertNil(f.submitTitle)
                            XCTAssertNotEqual(f.clearOnSubmit, true)
                        }
                    }
                }
            }
        }
        let geminiState = PilotDeciderPanelState(
            settings: PilotDeciderSettings(mode: .auto, promptInjectionGuard: true),
            activeModel: "ollama:gemma4:26b",
            hasGeminiKey: true
        )
        let json = String(decoding: try JSONEncoder().encode(
            pilot.settingsPage(companion: CompanionStudioState(), decider: geminiState, composer: true)
        ), as: UTF8.self)
        XCTAssertTrue(json.contains(DeciderBlocks.mode))
        XCTAssertTrue(json.contains(DeciderBlocks.injectionGuard))
        XCTAssertTrue(json.contains(DeciderBlocks.geminiKey))
        XCTAssertTrue(json.contains("Gemini Decision 2"))
    }
}
