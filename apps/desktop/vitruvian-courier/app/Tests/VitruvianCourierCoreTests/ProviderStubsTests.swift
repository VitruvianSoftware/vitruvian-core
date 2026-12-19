// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import MacTestSupport
import XCTest

@testable import VitruvianCourierCore

@MainActor
final class ProviderStubsTests: XCTestCase {
    override func tearDown() async throws {
        AppLockGate.shared.resetForTesting()
    }

    func testAIPreferencesDefaultsPersistenceAndAppLockGateReversion() {
        let suiteName = "test.courier.ai.prefs.\(UUID().uuidString)"
        let defaults = ScratchDefaults.suite(named: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let prefs = AIPreferences(defaults: defaults)
        XCTAssertFalse(prefs.enableContextualAI)
        XCTAssertEqual(prefs.selectedEngine, .appleIntelligence)
        XCTAssertEqual(prefs.selectedModel, "")
        XCTAssertEqual(prefs.customBaseURL, "")
        XCTAssertEqual(prefs.selectedModelByProvider, [:])
        XCTAssertEqual(prefs.responseLanguage, "English")
        XCTAssertEqual(prefs.translationLanguages, ["English"])
        XCTAssertFalse(prefs.mentionAIInChats)
        XCTAssertFalse(prefs.useWhisperForTalkToType)
        XCTAssertFalse(prefs.autoTranscribeVoiceNotes)
        XCTAssertEqual(prefs.transcriptionLanguage, "Auto-Detect")
        XCTAssertTrue(prefs.enableSlashCommands)
        XCTAssertTrue(AIPreferences.supportedTranslationLanguages.contains("Arabic"))
        XCTAssertTrue(AIPreferences.supportedTranslationLanguages.contains("Spanish"))

        // Mutate while unlocked and verify persistence across reload
        prefs.enableContextualAI = true
        prefs.selectedEngine = .openAI
        prefs.selectedModel = "gpt-4o-mini"
        prefs.customBaseURL = "https://llm.example.com/v1"
        prefs.selectedModelByProvider = ["openAI": "gpt-4o-mini", "ollama": "llama3.2"]
        prefs.responseLanguage = "Spanish"
        prefs.translationLanguages = ["English", "Arabic", "Spanish"]
        prefs.mentionAIInChats = true
        prefs.aiMentionsSystemPrompt = "Be concise."
        prefs.useWhisperForTalkToType = true
        prefs.autoTranscribeVoiceNotes = true
        prefs.transcriptionLanguage = "English"
        prefs.enableSlashCommands = false

        let reloaded = AIPreferences(defaults: defaults)
        XCTAssertTrue(reloaded.enableContextualAI)
        XCTAssertEqual(reloaded.selectedEngine, .openAI)
        XCTAssertEqual(reloaded.selectedModel, "gpt-4o-mini")
        XCTAssertEqual(reloaded.customBaseURL, "https://llm.example.com/v1")
        XCTAssertEqual(reloaded.selectedModelByProvider, ["openAI": "gpt-4o-mini", "ollama": "llama3.2"])
        XCTAssertEqual(reloaded.responseLanguage, "Spanish")
        XCTAssertEqual(reloaded.translationLanguages, ["English", "Arabic", "Spanish"])
        XCTAssertTrue(reloaded.mentionAIInChats)
        XCTAssertEqual(reloaded.aiMentionsSystemPrompt, "Be concise.")
        XCTAssertTrue(reloaded.useWhisperForTalkToType)
        XCTAssertTrue(reloaded.autoTranscribeVoiceNotes)
        XCTAssertEqual(reloaded.transcriptionLanguage, "English")
        XCTAssertFalse(reloaded.enableSlashCommands)

        // Lock Vitruvian Courier and verify mutations are reverted by AppLockGate
        let lockSuite = "test.courier.ai.lock.\(UUID().uuidString)"
        let lockDefaults = ScratchDefaults.suite(named: lockSuite)!
        defer { lockDefaults.removePersistentDomain(forName: lockSuite) }
        let lifecycle = SystemLifecycleModel(defaults: lockDefaults)
        AppLockGate.shared.bind(lifecycle)
        lifecycle.lockNow()
        XCTAssertTrue(AppLockGate.shared.isLocked)

        reloaded.enableContextualAI = false
        reloaded.selectedEngine = .customOpenAICompatible
        reloaded.customBaseURL = "https://locked.example.com/v1"
        reloaded.selectedModelByProvider = [:]
        reloaded.useWhisperForTalkToType = false
        reloaded.translationLanguages = ["French"]

        XCTAssertTrue(reloaded.enableContextualAI, "Locked mutation must revert")
        XCTAssertEqual(reloaded.selectedEngine, .openAI, "Locked mutation must revert")
        XCTAssertEqual(reloaded.customBaseURL, "https://llm.example.com/v1", "Locked mutation must revert")
        XCTAssertEqual(reloaded.selectedModelByProvider, ["openAI": "gpt-4o-mini", "ollama": "llama3.2"], "Locked mutation must revert")
        XCTAssertTrue(reloaded.useWhisperForTalkToType, "Locked mutation must revert")
        XCTAssertEqual(reloaded.translationLanguages, ["English", "Arabic", "Spanish"], "Locked mutation must revert")
    }
}
