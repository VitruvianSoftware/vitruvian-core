# Vitruvian Pilot Phase 2: Full-Duplex Gemini Live Duplex 1 & Vitruvian Speaker Voice Output

## Goal

Upgrade Vitruvian Pilot's voice experience in two complementary ways:

1. **Full-duplex Live mode (`gemini-duplex:gemini-live-duplex-1`)**: Implement Google's Live Interactions API WebSocket protocol (`/v1beta/interactions/live`) in Pilot's Rust brain so users can choose **Gemini Live Duplex** in Live mode — enabling natural backchanneling, smooth mid-sentence barge-in, continuous 1 FPS screen observation, async tool calling, and transparent server-initiated reconnection.
2. **Vitruvian Speaker voice output**: Route Pilot's non-Live spoken replies (`say` and Guide answer cards) through **Vitruvian Speaker** when installed (`--no-history --say <text>`), so replies automatically use the user's configured Qwen3-TTS local AI voice, Gemini TTS custom voice, or home/Mac output instead of only the built-in macOS `AVSpeechSynthesizer`, with automatic fallback to macOS speech if Vitruvian Speaker is unavailable or exits non-zero.

## Design Decisions

### 1. Rust Brain: `brain/src/live/duplex.rs`

- **Transport & Endpoint**: Reuses `brain/src/live/ws.rs` (TLS with `webpki-roots`, `x-goog-api-key` header never leaked in URLs or errors) against `wss://<host>/<version>/interactions/live` (default `wss://generativelanguage.googleapis.com/v1beta/interactions/live`).
- **Session creation (`interaction.create`)**: Sends `"store": false`, `model` (default `gemini-live-duplex-1`), `system_instruction`, function-style `tools`, and `generation_config`:
  - `thinking_level`: `"medium"` by default (configurable via `FREEFALL_DUPLEX_THINKING_LEVEL` limited to `"low" | "medium" | "high"`; `"minimal"` is rejected by the model and never sent).
  - `speech_config`: `[{"voice": "Fola", "language": "en-US"}]` (voice overridable via `FREEFALL_DUPLEX_VOICE`).
  - `audio_config`: `{"input_stream": "audio/pcm;rate=16000"}`.
- **Continuous zero-PCM keepalive**: Spawns a background Tokio task on `connect()` that sends 100 ms of zero-filled 16 kHz PCM (`3,200` bytes, base64-encoded) via `input.audio.append` whenever no microphone audio was sent in the last 100 ms. Prevents full-duplex inference stalls and the 60 s `session_idle_timeout`. Never sends `input.audio.stop` or mid-session discrete text turns (`send_text` returns `Ok(())`).
- **Overlapping transcripts & barge-in**: Tracks concurrent `output.transcript.start` / `.delta` / `.stop` streams by `transcript_id`, ignoring `transcription_type == "interim"`. User transcripts emit `Activity(true)` -> `TranscriptIn { is_final: false }` -> `TranscriptIn { is_final: true }` + `Activity(false)`, driving `LiveAgent`'s existing full-duplex barge-in and spoken-stop logic (`full_duplex() == true`). Model transcripts emit `TranscriptOut` and `TurnComplete`.
- **Cumulative usage deltas**: Duration-billed `gemini-live-duplex-1` emits cumulative usage on `interaction.status_update` and terminal events; `duplex.rs` tracks the previous cumulative count and emits only non-negative deltas to `LiveAgent`.
- **Reconnection**: On `interaction.requires_reconnection` (or unexpected socket drop when `interaction_id` is known and not closed), detaches cleanly (`interaction.disconnect`), opens a new WebSocket, and sends `{"event_type": "interaction.connect", "id": "<interaction_id>"}`.
- **Clean teardown**: `close()` cancels the keepalive task, sends `{"event_type": "interaction.complete"}` best-effort, and closes the socket.

### 2. Swift Atrium Extension: Live Duplex Option & Vitruvian Speaker Voice

- **Live option**: Adds `"gemini-duplex:gemini-live-duplex-1"` to the existing `"live"` preference options in `vitruvian-tool.json` and `PilotPreferences.liveModels` (staying within Protocol 2's 16-preference cap). Reuses the shared `GEMINI_API_KEY` Keychain entry.
- **Voice settings (`<ToolData>/voice/settings.json`)**: Adds `PilotVoiceSettings` (`output: .auto | .vitruvianSpeaker | .macSystem`, defaulting to `.auto` = use Vitruvian Speaker when installed, else Mac system voice) and renders a **Voice Output** section in Pilot's Settings panel with a **Test voice** button.
- **Inter-app boundary (#82)**: Respects Vitruvian Speaker's package visibility boundary by invoking the installed Vitruvian Speaker binary out-of-process (`--no-history --say <cleaned text>`), discovering it in order:
  1. `VITRUVIAN_SPEAKER_PROGRAM` (override for tests/custom setups)
  2. Sibling Atrium extension (`../../dev.vitruvian.speaker/bin/tool` relative to Pilot's `bin/tool`)
  3. Default Atrium extensions directory (`~/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.speaker/bin/tool`)
  4. Standalone app (`/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker`, `~/Applications/...`)
- **Non-overlapping playback & fallback**: When `speakReplies` is enabled and Vitruvian Speaker is resolved, `AgentRunner.sessionConfig` suppresses upstream `ClientSession`'s built-in `AVSpeechSynthesizer` (`config.speech = SpeechSettings(enabled: false)`) and routes `say` and Guide `answer` events through `PilotReplySpeaker` (serialized queue, scrubbed coding-agent env vars so `--say` runs as direct user speech, instant cancellation on `stopTask()`/`startLive()`/`shutdown()`, and automatic fallback to `SystemSpeech` on failure).

## Verification Plan

- Rust unit + loopback WebSocket tests in `duplex.rs` and `live/mod.rs` (`:pilot_brain_unit_test` plus full brain test suite).
- Swift unit tests in `PilotVoiceSettingsTests.swift` covering discovery, settings persistence, text cleaning, env scrubbing, serialized queue/cancellation/fallback, `AgentRunner.sessionConfig` suppression, Live Duplex preference loading, and Protocol 2 Settings panel rendering (`:PilotToolCoreTests`).
- Full Atrium packaging & conformance (`:vitruvian_pilot_test`, `:minos_test`, `:version_test`, `:publish_tool_lib_test`, `:upstream_test`, `//:tidy`).
