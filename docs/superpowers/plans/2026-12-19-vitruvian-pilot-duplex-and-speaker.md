# Vitruvian Pilot Phase 2 Implementation Plan

1. **Rust Brain (`brain/src/live/duplex.rs` & `brain/src/live/mod.rs`)**:
   - Implement `GeminiDuplexBackend` over `/v1beta/interactions/live` with `interaction.create` / `interaction.connect`, 100 ms zero-PCM keepalive, 1 FPS `input.video.append`, async `function_call`/`function_result`, overlapping transcript tracking, cumulative usage delta extraction, `interaction.requires_reconnection` handling, `full_duplex() == true`, and `interaction.complete` teardown.
   - Wire `"interactions"` in `brain/src/live/mod.rs` and update backend unit tests.
   - Add loopback WebSocket tests in `duplex.rs`.

2. **Manifest & Preferences (`vitruvian-tool.json`, `PilotPreferences.swift`, `AgentPage.swift`)**:
   - Add `"gemini-duplex:gemini-live-duplex-1"` to `live` preference options and `PilotPreferences.liveModels`.
   - Show full-duplex hint copy in `AgentPage.swift` when a `gemini-duplex:` model is selected.

3. **Swift Voice Settings & Vitruvian Speaker Bridge**:
   - Add `Sources/PilotToolCore/PilotVoiceSettings.swift` (`PilotVoiceOutput`, `PilotVoiceSettings`, `PilotVoiceResolution`, `PilotVoiceSettingsStore`, `PilotVoicePanelState`).
   - Add `Sources/PilotToolCore/VitruvianSpeakerBridge.swift` (executable discovery, speech text sanitization, child env scrubbing, `PilotReplySpeaker` serialized runner with cancellation and `SystemSpeech` fallback).
   - Add `Sources/PilotToolCore/PilotVoiceSettingsPage.swift` (`VoiceBlocks`, Settings UI section with Test voice button).
   - Wire into `AgentRunner.swift`, `Pages.swift`, and `Sources/PilotTool/main.swift`.

4. **Tests, Docs, Formatting & Verification**:
   - Add `Tests/PilotToolCoreTests/PilotVoiceSettingsTests.swift` and update `README.md`.
   - Run `bazel run //:tidy` and verify all Rust, Linux-safe, Swift, conformance, and minos Bazel test targets pass.
   - Open PR as `wren`, approve as `scout`, enqueue auto-merge, and monitor to landing.
