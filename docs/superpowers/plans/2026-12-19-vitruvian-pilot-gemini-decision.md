# Vitruvian Pilot Gemini Decision 2 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add Google's Gemini Decision 2 (`gemini-decision-2`) as a first-class decider in Vitruvian Pilot for ~150 ms AX target picking, risk/done/replan checks on any planner using a Gemini API key, and batched on-screen prompt-injection screening, with Auto mode and a Settings panel override.

**Architecture:** Implement `GeminiDecisions` in a new Rust module (`brain/src/decide/gemini.rs`), extend `Decider` with additive `choose` and `risk_and_injection` methods, wire them into `safety.rs` and `live/resolve.rs`, and expose `PilotDeciderSettings` (stored at `<ToolData>/decider/settings.json`) in the Atrium Settings panel and `AgentRunner` launch environment.

**Tech Stack:** Rust 2024 (`pilot_brain`, `ureq`, `serde_json`, `base64`, `tokio`), Swift 5 (`PilotToolCore`, `PilotTool`, `VitruvianToolKit`), Bazel.

## Global Constraints

- Never modify files under `apps/extensions/atrium/vitruvian-pilot/upstream/` (`:upstream_test` must pass).
- Never exceed Atrium Protocol 2's 16 manifest preferences in `vitruvian-tool.json` (store new settings atomically under `<ToolData>/decider/settings.json`).
- Keep `settingsPage` under 200 UI blocks and 256 KB JSON, and gate `field` `submitTitle`/`clearOnSubmit` on `composer`.
- Preserve 100% pass rate across all existing Rust parity tests and Swift tests.
- All repo git writes and tests run through Bazel targets.

---

### Task 1: Add `GeminiDecisions` backend and `Decider` extensions (`brain/src/decide/`)

**Files:**
- Create: `apps/extensions/atrium/vitruvian-pilot/brain/src/decide/gemini.rs`
- Modify: `apps/extensions/atrium/vitruvian-pilot/brain/src/decide/mod.rs`

**Interfaces:**
- Produces:
  - `pub struct ChoiceQuestion<'a> { pub name: &'a str, pub instructions: &'a str, pub criteria: Vec<(String, String)>, pub scope_instructions: Option<&'a str> }`
  - `pub struct ChoiceAnswer { pub choice: String, pub confidence: f64, pub scope_probability: Option<f64> }`
  - `pub struct RiskVerdict { pub score: Option<Value>, pub prompt_injection: Option<f64> }`
  - `Decider::choose(&self, q: &ChoiceQuestion, text: &str, images: &[Frame]) -> Result<Option<ChoiceAnswer>, DecideError>`
  - `Decider::risk_and_injection(&self, text: &str, images: &[Frame]) -> Result<RiskVerdict, DecideError>`
  - `decide::from_spec("gemini-decision[:gemini-decision-2|gemini-decision-1]", env)` and `decide::from_spec("gemini:gemini-decision-2|gemini-decision-1", env)`

- [ ] **Step 1:** Add `ChoiceQuestion`, `ChoiceAnswer`, `RiskVerdict`, default trait methods, and `Fake` test hooks in `brain/src/decide/mod.rs`.
- [ ] **Step 2:** Create `brain/src/decide/gemini.rs` implementing `GeminiDecisions` against `POST {base_url}/decisions` (`x-goog-api-key`, Interactions-API `text` + `image` blocks, `noul`/`score`/`choice` parsing, batched `risk_and_injection` & `choose`, safety-filter HTTP 400 -> `DecideError::Malformed`), plus loopback HTTP mock tests.
- [ ] **Step 3:** Register `gemini-decision` and `gemini` (`gemini-decision-*`) in `decide::from_spec`.
- [ ] **Step 4:** Run `bazel test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_unit_test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_risk_parity_test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_egress_parity_test`.

### Task 2: Wire batched prompt-injection guard into `safety.rs` and AX choice tier into `live/resolve.rs`

**Files:**
- Modify: `apps/extensions/atrium/vitruvian-pilot/brain/src/safety.rs`
- Modify: `apps/extensions/atrium/vitruvian-pilot/brain/src/live/resolve.rs`
- Modify: `apps/extensions/atrium/vitruvian-pilot/brain/src/session/live_session.rs`

**Interfaces:**
- Consumes: `Decider::risk_and_injection`, `Decider::choose`, `ChoiceQuestion`, `ChoiceAnswer`, `RiskVerdict` from Task 1.
- Produces:
  - `safety::PROMPT_INJECTION_THRESHOLD: f64 = 0.75`
  - `RiskCheck::score_and_injection`
  - `Resolver::with_decider(self, decider: Arc<dyn Decider>) -> Resolver`
  - `resolve::Stats { ax, ax_choice, grounder, miss }`

- [ ] **Step 1:** Update `safety.rs` to evaluate `risk_and_injection` and escalate `prompt_injection >= 0.75` to `confirm` with reason `"possible on-screen prompt injection (...)"`, plus unit tests.
- [ ] **Step 2:** Update `live/resolve.rs` with `with_decider`, `ax_choice` counter, bounded 3 s `choose_ax` middle tier (up to 254 interactive controls + `"other"`, `scope >= 0.55`, `confidence >= 0.65`), and wire `.with_decider(Arc::clone(&self.decider))` in `session/live_session.rs`, plus unit tests.
- [ ] **Step 3:** Run all Rust tests: `bazel test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_unit_test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_gate_parity_test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_risk_parity_test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_live_test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_parity_test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_server_test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_control_test`.

### Task 3: Add Swift `PilotDeciderSettings`, Settings Panel UI, and `AgentRunner` wiring

**Files:**
- Create: `apps/extensions/atrium/vitruvian-pilot/Sources/PilotToolCore/PilotDeciderSettings.swift`
- Create: `apps/extensions/atrium/vitruvian-pilot/Sources/PilotToolCore/PilotDeciderSettingsPage.swift`
- Create: `apps/extensions/atrium/vitruvian-pilot/Tests/PilotToolCoreTests/PilotDeciderSettingsTests.swift`
- Modify: `apps/extensions/atrium/vitruvian-pilot/Sources/PilotToolCore/Pages.swift`
- Modify: `apps/extensions/atrium/vitruvian-pilot/Sources/PilotToolCore/AgentRunner.swift`
- Modify: `apps/extensions/atrium/vitruvian-pilot/Sources/PilotTool/main.swift`
- Modify: `apps/extensions/atrium/vitruvian-pilot/README.md`

**Interfaces:**
- Produces:
  - `PilotDeciderMode`, `PilotDeciderSettings`, `PilotDeciderResolution`, `PilotDeciderSettingsStore`, `PilotDeciderPanelState`, `DeciderBlocks`
  - `AgentRunner.deciderSettings`, `AgentRunner.setDeciderSettings(_:)`

- [ ] **Step 1:** Create `PilotDeciderSettings.swift` and `PilotDeciderSettingsPage.swift`.
- [ ] **Step 2:** Wire into `Pages.swift`, `AgentRunner.swift` (including `--decider`, Keychain key injection for non-Gemini planners, `FREEFALL_PROMPT_INJECTION_GUARD`, deferred restart while busy/live, and `refreshKey`), and `PilotTool/main.swift`.
- [ ] **Step 3:** Add comprehensive Swift unit tests in `PilotDeciderSettingsTests.swift`.
- [ ] **Step 4:** Update `README.md` to document Fast Decider & Safety (`gemini-decision-2`), Auto mode, AX choice picking, and prompt-injection screening.
- [ ] **Step 5:** Run full verification suite (`--config=macos-app` Swift/Rust/conformance/minos + Linux-safe version/upstream tests + `vitruvian-tool validate`).
