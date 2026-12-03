# Vitruvian Speaker Shared Rulebook Test Cases

These JSON files capture the single rulebook for Vitruvian Speaker's settings catalog, choice lists, numeric limits, visibility rules, quiet hours, speaker ordering, active outputs summary, and chat monitor status belief rules.

## Who reads these files

- **Swift engine tests (now):** `//apps/desktop/vitruvian-speaker:VitruvianSpeakerTests` (`Tests/VitruvianSpeakerTests/SharedRulebookCasesTests.swift` and `Tests/VitruvianSpeakerTests/ControlsManifestTests.swift`) loads every `.json` file in this directory and checks `VitruvianSpeakerCore` (`SettingsCatalog`, `SpeakerConfig`, `SpeakerDevice`, `ChatMonitorConfig`, `ChatMonitorStatus`, `VitruvianSpeakerStateContract.supportedOperations`) against it.
- **Vitruvian Remote tests:**
  - Rust Mac helper tests: `//apps/mobile/vitruvian-remote/macagent:macagent_test` (reads `state_v1.json` and `controls.json`)
  - Kotlin state & derivation tests: `//apps/mobile/vitruvian-remote:derive_test` and `//apps/mobile/vitruvian-remote:wire_test` (read `state_v1.json` and `controls.json`)

## Files

- `choices.json` — Every choice setting's key, label, default value, and `(value, label)` options (speech length, announcement style, style model, voice engine including the AI voice, the AI voice's stock voices, Gemini voices including cloned and custom active voice, chat announce mode, and Google Chat source).
- `limits.json` — Numeric limits, steps, defaults, and clamping cases for speaker volume, announcement volume, media pause margin, and chat poll interval.
- `visibility.json` — `SpeakerConfig` visibility flags (`showsHomeControls`, `showsHomeCastVoice`, `showsVoiceEngine`, `usesVoiceEngine`, `geminiSpeaks`, `showsGeminiVoice`, `showsAnnouncementStyle`, `showsStyleGeminiKey`) and `SettingsCatalog` entry visibility across configurations.
- `quiet_hours.json` — `HH:mm` parsing, same-day and overnight window evaluation, and the 48 half-hour picker options with off-grid saved times kept first.
- `snooze.json` — Snooze bounds (`1...240`), preset intervals (`15, 30, 60, 120`), omitted-minutes default fallback, custom duration parsing, `snooze_queue` announce outcomes, delivery cap (`50`) / 12h expiry / lead-in, and status formatting with queued count.
- `speakers.json` — `SpeakerDevice.displayLine`, `SpeakerConfig.uniqueTargets()` deduplication and name sorting, and `SpeakerConfig.removeTarget(_:)` picking the next speaker by name.
- `outputs_label.json` — `SpeakerConfig.activeOutputsLabel` across output combinations and the phone's `"Your phone"` → `"This phone"` substitution.
- `chat_monitor_status.json` — `ChatMonitorStatus.believed(ownerRunning:)` clearing `isRunning` and `lastError` when the owning process is no longer running.
- `oauth_client_override.json` — Google sign-in client override rule: a blank secret with an unchanged client ID keeps the stored secret; a blank secret with a changed client ID clears it; a blank client ID clears both.
- `controls.json` — Non-catalog extension controls manifest (`id`, `label`, `via`: an `--apply` op, a CLI flag, or `helper:<name>` for something the Mac helper does itself (e.g. voice preview runs macOS `say`), `phone` `"supported"` | `"excluded"`, and `reason` when excluded). Checked by `ControlsManifestTests` in `VitruvianSpeakerTests` (every `VitruvianSpeakerStateContract.supportedOperations` name appears as `via`), `macagent_test` (every supported control is mapped by the Mac helper), and `derive_test` (every supported control has a phone control).
- `state_v1.json` — Golden `--state --json` contract v1 document produced from a fixed scratch configuration (multiple homes with one selected, multiple speakers, quiet hours, chat sources, Gemini voice engine, and installed Claude Code hook) with all secret values redacted.

## `hooks/`

Real-shaped captures for the coding-agent hooks, redacted (every prompt and reply is replaced; only the structure is real). Read by `Tests/VitruvianSpeakerTests/AgentHookRegressionTests.swift`, not by the rulebook tests above.

- `hooks/claude_code_transcript.jsonl` — rows of a Claude Code 2.1.331 session transcript holding three turns: two a person typed and one a `<task-notification>` started, each ending in a `stop_hook_summary` row.
- `hooks/claude_code_queued_prompt.jsonl` — Claude Code 2.1.33x-shaped rows (built from real rows' keys, all text replaced): a typed turn, then a turn a `<task-notification>` started into which the person typed a message mid-turn, recorded as a `queued_command` attachment (`commandMode: "prompt"`, `origin.kind: "human"`, `humanTurn: true`). The last row is the reply the `Stop` hook has not seen yet.
- `hooks/claude_code_interrupted_turn.jsonl` — the same shape for a turn interrupted with Esc: "Say hi." → a speaker-broadcast tool call → the `[Request interrupted by user]` row (no `stop_hook_summary`, as an interrupted turn runs no `Stop` hook) → the next typed question and its reply.
- `hooks/opencode_context.json` — what `ctx.session.context` returned to a plugin in OpenCode 2.x for one finished turn.
- `hooks/codex_0173_*.jsonl` — rollouts a real Codex 0.173.0 wrote (`codex_0173_interactive.jsonl`: a terminal turn, `originator: codex-tui`; `codex_0173_exec.jsonl`: `codex exec`, `source: exec`), with long text trimmed and paths made generic; `codex_0173_broadcast_turn.jsonl` is the interactive one with a `speaker-broadcast` call added. 0.173 writes a person's prompt and the model's reply as `event_msg` `item_completed` events (`UserMessage`, `AgentMessage`); the hook reads these and the older `user_message` / `agent_message` events.
- `hooks/codex_*.jsonl` — session rollouts in the older (0.118) event shape (`~/.codex/sessions/**/rollout-*.jsonl`), built from the structure of real ones with every prompt and reply replaced by synthetic text: `codex_person_turn.jsonl` (two typed turns, mid-turn commentary then a final answer, the last turn cut where `Stop` runs), `codex_exec_run.jsonl` (`codex exec`: `source: "exec"`), `codex_subagent.jsonl` (`source: {"subagent": ...}`), `codex_broadcast_turn.jsonl` (a turn whose shell call ran `speaker-broadcast`) and `codex_automated_turn.jsonl` (a turn triggered by `automation_heartbeat_scheduled`). `hooks/codex_stop_payload.json` is the `Stop` hook's stdin (`codex-rs/hooks/schema/generated/stop.command.input.schema.json`, Codex rust-v0.173.0).
