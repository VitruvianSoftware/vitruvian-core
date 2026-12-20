# Vitruvian Pilot Phase 1: Google Decision 2 (`gemini-decision-2`) Fast Decider & Safety Guard

## Overview

Add Google's **Gemini Decision 2** (`gemini-decision-2`, via the Gemini Developer Decisions API `POST /v1beta/decisions`) as a first-class decider in Vitruvian Pilot alongside the existing OpenAI Decisions, structured-model, local keyword, and fake deciders.

Because Gemini Decision 2 evaluates up to 1,000 typed questions (`noul`, `choice`, `score`) over shared text and screenshots in a single ~150 ms forward pass with zero generated output tokens, adding it unlocks three concrete upgrades for users without an OpenAI subscription:

1. **Fast risk, step-done, and stale-plan checks on any planner:** Users running Ollama, oMLX, Antigravity, Claude Code, Copilot, ChatGPT, or Gemini can use their existing `GEMINI_API_KEY` for fast (~150 ms) safety and verification checks instead of waiting for a full generative `structured:` call.
2. **Fast ~150 ms macOS Accessibility target picking (`ax_choice`):** Ports Freefall's missing middle tier in `brain/src/live/resolve.rs` using a single batched `has_match` (`noul`) + `pick` (`choice` over numbered AX elements plus `"other"`) request before falling back to a slow vision grounding model.
3. **Batched on-screen prompt-injection screening:** Piggybacks a `prompt_injection` (`noul`) question onto the same `risk` (`score`) request at zero extra latency (toggleable, enabled by default), escalating suspicious screens to user confirmation.

## Architecture

### 1. Rust Brain (`apps/extensions/atrium/vitruvian-pilot/brain/src/`)

- **`decide/gemini.rs` (new):**
  - Implements `GeminiDecisions` (`gemini-decision:gemini-decision-2` default; also accepts `gemini-decision:gemini-decision-1`, and `gemini:gemini-decision-2` / `gemini:gemini-decision-1` matching upstream `Disclosure.swift`).
  - Sends `POST {base_url}/decisions` (`https://generativelanguage.googleapis.com/v1beta` or validated `FREEFALL_GEMINI_BASE_URL`) with headers `x-goog-api-key` and `content-type: application/json`.
  - Encodes shared input using Interactions API content blocks (`{"type": "text", "text": ...}` and `{"type": "image", "data": "<base64>", "mime_type": f.mime, "resolution": "medium"}`), inserting a non-empty fallback text block if both text and images are empty.
  - Maps `Kind::Predicate` -> `noul` (`answers[name].noul`), `Kind::Score(levels)` -> `score` with ordered `criteria` strings (`answers[name].score`), and `ChoiceQuestion` -> batched `has_match` (`noul`) + `pick` (`choice` with `criteria` map capped at 254 elements plus `"other"` catch-all).
  - For `risk_and_injection`, sends both `risk` (`score` 0-4 with explicit linear rubric descriptions) and `prompt_injection` (`noul`) in one request when `prompt_injection_guard` is enabled (`FREEFALL_PROMPT_INJECTION_GUARD` unset or truthy).
  - Treats Gemini Decisions safety-filter HTTP 400 responses (`safety`, `prohibited_content`, `blocklist`, `image_safety`, `content_blocked`) conservatively as `DecideError::Malformed` so the safety gate asks for user confirmation instead of falling back silently.
  - Uses existing `Http` transport so API keys never appear in URLs, logs, or error strings.

- **`decide/mod.rs`:**
  - Adds `ChoiceQuestion`, `ChoiceAnswer`, and `RiskVerdict` structs plus default `Decider::choose` and `Decider::risk_and_injection` trait methods so existing deciders (`Local`, `Fake`, `OpenAiDecisions`, `Structured`) keep full parity without behavioral changes.
  - Registers `gemini-decision` (and `gemini` for `gemini-decision-*` models) in `from_spec`.

- **`safety.rs`:**
  - Adds `PROMPT_INJECTION_THRESHOLD: f64 = 0.75` and `RiskCheck::score_and_injection(...)` (keeping `RiskCheck::score(...)` intact for existing callers/tests).
  - In `assess(...)`, if `prompt_injection >= PROMPT_INJECTION_THRESHOLD`, returns `confirm` with reason `"possible on-screen prompt injection (p >= 0.75)"` even when the action's base risk score is low.

- **`live/resolve.rs` & `session/live_session.rs`:**
  - Adds `pub ax_choice: u64` to `Stats` and reports it in `Resolver::stats_json()`.
  - Adds `Resolver::with_decider(Arc<dyn Decider>)` and wires `self.decider` into `Resolver` in `live_session.rs`.
  - When exact `match_ax` does not match after the AX wait window and valid AX candidates exist, runs a 3-second bounded `choose` call over up to 254 actionable candidates plus `"other"`. Accepts the match only when `choice != "other"`, `scope_probability.unwrap_or(1.0) >= 0.55`, and `confidence >= 0.65`; otherwise falls through to the vision grounder or `None`.

### 2. Swift Atrium Extension (`apps/extensions/atrium/vitruvian-pilot/Sources/`)

- **`PilotDeciderSettings.swift` (new):**
  - Persists `PilotDeciderSettings` (`mode: PilotDeciderMode`, `promptInjectionGuard: Bool`) atomically under `<ToolData>/decider/settings.json` (respecting Atrium Protocol 2's 16-preference manifest limit).
  - Modes:
    - `auto` (default): Uses `gemini-decision:gemini-decision-2` whenever `GEMINI_API_KEY` is saved in Pilot's Keychain (`dev.vitruvian.pilot`), otherwise falls back to existing match-planner logic (`openai` for OpenAI planners, `structured:<planner>` for others).
    - `gemini-decision`: Explicitly requests `gemini-decision:gemini-decision-2` (falls back to match-planner with an inline missing-key prompt if `GEMINI_API_KEY` is absent).
    - `match-planner`: Always matches the active planner (legacy behavior).
    - `openai-decisions`: Uses `openai:gpt-6-luna` when `OPENAI_API_KEY` is saved.
    - `local`: Uses offline keyword checks only.
  - Exposes `PilotDeciderSettings.resolve(for:hasKey:)` and `requiredKeyName(forDeciderSpec:)`.

- **`PilotDeciderSettingsPage.swift` (new) & `Pages.swift`:**
  - Renders a **Fast Decider & Safety** section inside Atrium's Pilot Settings panel (`settingsPage`) above Companion Studio: mode selector, active-decider status row, prompt-injection screening toggle, and shared Keychain API key entry (`GEMINI_API_KEY` / `OPENAI_API_KEY`).

- **`AgentRunner.swift` & `PilotTool/main.swift`:**
  - Launches `pilot-brain` with the resolved `--decider` argument and injects the decider's Keychain API key (`GEMINI_API_KEY` or `OPENAI_API_KEY`) into the brain environment even when the main planner uses a different vendor (Ollama, oMLX, Antigravity, Claude Code, Copilot, ChatGPT).
  - Exports `FREEFALL_PROMPT_INJECTION_GUARD=1|0` into the brain environment.
  - Restarts an idle brain (or defers restart until the active task/Live session finishes) when decider settings or shared keys change.

## Security & Privacy Invariants

- API keys stay exclusively in macOS Keychain (`dev.vitruvian.pilot`) and the child `pilot-brain` process environment; never written to `settings.json`, logs, or URLs.
- `egress.rs` continues to treat `gemini-decision:*` as a cloud (non-local) decider so remote callers cannot silently exfiltrate frames to Google without user configuration.
- Upstream vendored files under `upstream/` remain completely unmodified (`:upstream_test` stays green).
- Existing Python parity test fixtures (`risk_parity`, `egress_parity`, `gate_parity`, `turn_parity`, `live`) stay 100% green.

## Verification Plan

1. Rust unit tests (`:pilot_brain_unit_test`) with loopback mock HTTP server verifying request payloads, response parsing, safety-400 handling, batched risk + prompt-injection escalation, and AX choice resolution.
2. All Rust parity & integration tests (`:pilot_brain_risk_parity_test`, `:pilot_brain_egress_parity_test`, `:pilot_brain_parity_test`, `:pilot_brain_live_test`, `:pilot_brain_control_test`, `:pilot_brain_server_test`).
3. Swift unit tests (`:PilotToolCoreTests`) covering `PilotDeciderSettings` resolution, persistence, `AgentRunner.brainEnvironment`, and Protocol 2 UITree conformance for `settingsPage`.
4. Full package validation (`:version_test`, `:upstream_test`, `:vitruvian_pilot_test`, `:minos_test`, `vitruvian-tool validate`).
