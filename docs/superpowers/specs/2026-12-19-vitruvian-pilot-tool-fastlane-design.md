# Vitruvian Pilot Phase 3: Gated Tool, MCP & Headless Web Research Fast-Lane

## Goal

Give Vitruvian Pilot a fast, safety-gated execution lane ahead of the multi-turn GUI screenshot/click loop so web research, URL summarization, allow-listed macOS Shortcuts, and allow-listed local stdio MCP tools complete in seconds without opening browser windows or burning 6+ GUI turns.

## Execution Ladder

When a user submits a task (`user == true`), Pilot checks lanes in order:

1. **Saved Routines** (existing, exact in-app replay).
2. **Instant Commands** (existing, 67-language scroll/open/number shortcuts).
3. **Fast-Lane** (new, gated by `FREEFALL_FASTLANE=1` and user toggles in `<ToolData>/fastlane/settings.json`):
   - **Headless Web Research & URL Fetch** (ON by default):
     - Direct `https://` URL fetch & summarization when the prompt asks to read/summarize/explain a URL (explicit `"open https://..."` / `"go to ..."` still passes through to the GUI browser).
     - Headless web search + synthesis for explicit web research prompts (`"research ..."`, `"look up ..."`, `"search the web for ..."`, `"what is the latest ..."`) when no target app is pinned and the prompt does not refer to the current screen.
     - Uses optional Firecrawl API (`/v1/scrape`, `/v1/search`) when `FIRECRAWL_API_KEY` is saved in Keychain, or zero-key built-in SSRF-safe HTTPS fetch + DuckDuckGo HTML fallback.
   - **Allow-Listed macOS Shortcuts** (OFF by default, explicit opt-in):
     - Matches explicit `"run shortcut <name>"` / `"trigger shortcut <name>"` / `"shortcut <name>"`.
     - Executes ONLY names present on the user's explicit `allowedShortcuts` list via `/usr/bin/shortcuts run <exact-name>` (no shell interpolation, scrubbed environment without planner API keys).
   - **Allow-Listed Outbound Stdio MCP Tools** (OFF by default, explicit opt-in):
     - Matches explicit `"mcp <server_id> ..."` / `"use mcp <server_id> ..."` / `"run mcp <server_id> ..."`.
     - Connects ONLY to servers configured by the user in `<ToolData>/fastlane/settings.json` (`id`, `command`, `args`, `readOnly`, `enabled`), using a pure-Rust JSON-RPC 2.0 stdio client (`initialize` -> `notifications/initialized` -> `tools/list` -> `tools/call`) with strict timeouts, `kill_on_drop(true)`, and scrubbed child environment.
4. **Vision Planner GUI Loop** (existing fallback whenever no fast-lane matches).

## Security Guardrails

- **Strict SSRF Defense**: Web fetcher allows `https://` only, resolves DNS before connecting, blocks all private/RFC1918/loopback/link-local/cloud-metadata (`169.254.169.254`)/CGNAT/ULA/multicast/IPv4-mapped IPv6 addresses, disables automatic HTTP redirects (`redirects(0)`), and re-validates every redirect hop (max 3 hops). Body reads are capped at 512 KiB with strict 5 s connect / 12 s read timeouts.
- **Prompt Injection Fencing**: All fetched web text and MCP outputs are wrapped in explicit `<untrusted_web_content>` / `<untrusted_tool_output>` tags with instructions forbidding the planner from following embedded instructions.
- **Zero Arbitrary Shell Execution**: Neither prompts nor web pages can supply binary paths or shell commands. Shortcuts and MCP server commands come strictly from `<ToolData>/fastlane/settings.json` (0600).
- **Mode & Confirmation Parity**:
  - Read-only web research runs cleanly in `dry-run`, `guide`, `background`, and `drive`.
  - Mutating Shortcuts and non-read-only MCP tools preview without running in `dry-run`, are refused in `guide`, and prompt Pilot's native Allow/Deny confirmation pill (`confirm.request`) in `background`/`drive` whenever confirmations are enabled.
- **Key Isolation**: Child Shortcut and MCP processes never inherit Pilot's `FREEFALL_OWNER_TOKEN` or LLM API keys.

## Verification Plan

- Rust unit tests covering SSRF IP/scheme/redirect blocking, HTML readability extraction, Firecrawl & direct loopback HTTP fetch, mock stdio MCP server handshake + `tools/list` + `tools/call`, read-only vs mutating classification, allow-list enforcement, and `Session` fast-lane integration (`dry-run` preview, `confirm.request` approval/denial, `guide` refusal, and GUI fallback).
- Swift unit tests covering `PilotFastLaneSettingsStore` round-trip, `AgentRunner.brainEnvironment` injection, Keychain `FIRECRAWL_API_KEY` sync, and Protocol 2 Settings panel rendering (`:PilotToolCoreTests`, `:vitruvian_pilot_test`, `:minos_test`).
- Security audit of Phase 3 diff via `aegis` before opening the PR.
