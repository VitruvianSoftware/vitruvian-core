# Vitruvian Pilot Phase 3 Implementation Plan

1. **Rust Fast-Lane Modules (`brain/src/fastlane/`)**:
   - `web.rs`: SSRF-safe HTTPS fetcher (DNS IP blocking, manual 3-hop redirect re-validation, 512 KiB cap, HTML-to-text readability), DuckDuckGo HTML search fallback, optional Firecrawl `/v1/scrape` & `/v1/search`, and untrusted prompt fencing.
   - `mcp_client.rs`: Pure-Rust stdio JSON-RPC 2.0 MCP client (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`), `kill_on_drop(true)`, scrubbed child env, read-only vs mutating classification.
   - `shortcuts.rs`: Allow-listed `/usr/bin/shortcuts run` wrapper with strict validation, scrubbed env, and testable seam.
   - `mod.rs`: `FastLaneConfig` (JSON file + env loading), deterministic intent router (`WebUrl`, `WebSearch`, `Shortcut`, `McpTool`, allow-list denials), and planner synthesis helpers.

2. **Brain Session Integration (`brain/src/lib.rs`, `server.rs`, `session.rs`, `main.rs`)**:
   - Add `fastlane: FastLaneConfig` to `server::Options` (default off for parity tests, loaded from env/config file in `main.rs`).
   - Add `Session::ask_confirm_summary` reusing Pilot's native `confirm.request` flow.
   - Dispatch fast-lane tasks in `Session::start` after routines and instant commands, honoring `dry-run` preview, `guide` read-only rules, and Allow/Deny confirmation gating, emitting spoken/card answers via `say`.

3. **Swift Atrium Extension (`PilotFastLaneSettings*`, `AgentRunner.swift`, `Pages.swift`, `main.swift`)**:
   - Add `PilotFastLaneSettings.swift` + atomic `<ToolData>/fastlane/settings.json` store.
   - Add `PilotFastLaneSettingsPage.swift` (Protocol 2 compliant toggles, allow-listed Shortcuts field, optional Firecrawl Keychain key field, config path display).
   - Wire into `AgentRunner`, `Pages`, `main.swift`, `README.md`, and `PilotFastLaneSettingsTests.swift`.

4. **Security Review, Tests, Formatting & Landing**:
   - Run `aegis` read-only security review on Phase 3 changes.
   - Run `bazel run //:tidy`, all Rust tests, Linux-safe tests, and macOS Swift/conformance/minos tests.
   - Commit/push as `wren`, open PR, approve as `scout`, enqueue auto-merge, monitor to green/land, verify post-merge pipeline, and run full worktree hygiene (`--prune --execute` + `bazel-cache:gc`).
