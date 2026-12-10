# Vitruvian Hub Extension (`dev.vitruvian.hub`)

A Protocol 2 Vitruvian Atrium extension that supervises [DashHub](https://github.com/alexistb2904/DashHub) (MIT) on macOS, letting users design touch widget dashboards in DashHub's editor and cast them to Google Nest Hub and Cast displays over their local network.

## Overview

- **Protocol 2 Rust supervisor (`bin/tool`):** Built on `vitruvian-tool-kit` without blocking Atrium's 2-second JSON-RPC reply limit.
- **First-run Python 3.12 runtime:** Provisions a private `uv` environment inside `ToolData/dev.vitruvian.hub/runtime/` from SHA-256–pinned `uv` and hash-locked binary-only wheels (`python/requirements-{arm64,x86_64}.lock`).
- **Dynamic Island & Command Bar:** Discovers Cast displays, casts/recasts/stops dashboards with 1 tap, shows closed-island status, and opens the browser dashboard editor (`http://127.0.0.1:<port>/edit`) protected by a per-launch admin token.

## Interface

- Manifest: [vitruvian-tool.json](./vitruvian-tool.json)
- Supervisor & runtime: [src/](./src/README.md)
- Upstream tracking & patches: [UPSTREAM.md](./UPSTREAM.md)

## Invariants

- Outside `Application Support` (or when `VITRUVIAN_HUB_DRY_RUN=1`), `bin/tool` runs in dry-run mode without downloading `uv` or spawning Python.
- DashHub's marketplace installer and AI agent auto-hook rewriter remain disabled unless explicitly enabled (`VITRUVIAN_HUB_MARKETPLACE=1`, `VITRUVIAN_HUB_AUTO_HOOKS=1`).
- `/api/admin/*` and `/edit`, `/setup`, `/app` require the per-launch `VITRUVIAN_HUB_ADMIN_TOKEN`.
- The **Claude questions** widget (`upstream/plugins/claude_questions/`, off until turned on) only answers Claude from this Mac or a screen the owner paired: the screen shows a six-digit code and the owner allows it on the phone (Remote helper v1.20) or in Atrium's Vitruvian Hub panel. A Cast display is known by its address plus its display key (`upstream/server/dashhub/screen_key.py`, carried in the address Hub casts), any other screen by a random key kept in its browser. An address alone never counts: not DashHub's blanket "every other device" setting, not a client set to control. It never installs a Claude Code hook; it reads the Vitruvian Remote helper's questions. See [docs/claude-questions.md](./docs/claude-questions.md).
- The **AI Telemetry** widget (`upstream/plugins/vitruvian_telemetry/`) delegates quota probing and schema handling to `//packages/agent-telemetry` (`bin/vitruvian-telemetry`), reading Vitruvian Atrium's live snapshot when fresh and falling back to live Swift quota readers otherwise; it redacts account identifiers on view-only screens.

- The **Dev Focus** widget (`upstream/plugins/vitruvian_dev_focus/`, off until turned on) only talks to tools on this Mac over loopback addresses, keeps their tokens in the Hub process, and accepts its switches only from admin or control screens on the same origin. View-only screens see counts and on/off, never chat titles, previews, callers or device names.

## Side Effects

- Downloads pinned `uv` and Python 3.12 wheels into `ToolData/dev.vitruvian.hub/runtime/` on first live launch.
- Starts `python -m dashhub --managed` listening on the local network (`0.0.0.0:<port>`) so configured Cast displays can load `/`.
- With the Claude questions widget on: reads the Remote helper's pairing token (`ToolData/dev.vitruvian.remote/config/token`, else `~/.config/vitruvian-remote-agent/token`) and calls the helper on `127.0.0.1` every 2 seconds while a screen is open (all the time when "Announce on a Google display" is set). With that setting it runs Vitruvian Speaker's installed tool (`Tools/dev.vitruvian.speaker/bin/tool`) once per new question.
- With the Dev Focus widget on: every 15 seconds while a screen is open, calls Courier (`127.0.0.1:23390`, token from the widget's setting or `ToolData/dev.vitruvian.courier/token`) and the Remote helper (`127.0.0.1:7411`, pairing token as above). Its Speaker switch rewrites only the `enabled` key of `ToolData/dev.vitruvian.speaker/settings.json`, atomically and under Speaker's `settings.json.lock`.

## Verification

```sh
# Build the self-contained extension folder
bazel build //apps/extensions/atrium/vitruvian-hub:tool-folder

# Run unit tests, SDK conformance suite, version_test, and minos_test
bazel test //apps/extensions/atrium/vitruvian-hub/...

# Validate the built folder with vitruvian-tool
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- \
  validate bazel-bin/apps/extensions/atrium/vitruvian-hub/built/vitruvian-hub
```
