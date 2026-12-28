# Upstream Tracking — DashHub

- **Upstream repository:** https://github.com/alexistb2904/DashHub
- **License:** MIT (Copyright (c) 2026 Alexis Thierry-Bellefond)
- **Pinned commit:** `f34125c4c2769caf4521d15ad85921a51541d835` (2026-12-28, `Merge branch 'feat/desktop-widgets': Escape closes a sheet from the moment it shows`)
- **Last synced:** `2026-12-28`
- **Local changes ledger:** [`local-changes.tsv`](./local-changes.tsv)
- **Sync runbook:** [`SYNC.md`](./SYNC.md)
- **Daily watch workflow:** [`.github/workflows/vitruvian-hub-upstream-watch.yaml`](../../../../.github/workflows/vitruvian-hub-upstream-watch.yaml)

## Vendored Tree (`upstream/`)

Only the runtime-required DashHub components live in `upstream/`:

- `upstream/LICENSE` — upstream MIT license notice
- `upstream/server/dashhub/` — Python aiohttp server and CastKeeper (`__pycache__` omitted)
- `upstream/plugins/` — built-in dashboard plugins (`_template/`, `__pycache__`, `test_*.py` omitted)
- `upstream/web/dist/` — production Preact/Vite SPA bundle rebuilt from `web/` at the pinned commit

### Excluded upstream paths

- `promo/` (109 MB promotional media)
- `market/` (DashHub hosted marketplace web app)
- `desktop/` (Tauri wrapper; replaced by Vitruvian Hub's Atrium Protocol 2 Rust supervisor)
- `companion/`, `legacy-companion/`, `install.ps1`, `install.sh`, `uninstall.ps1`, `uninstall.sh` (Android Companion app and standalone installers/uninstallers)
- `packaging/`, `native/`, `docs/`, `.github/`, `.impeccable/`, `examples/`, `external-plugins/`
- `web/src/`, `web/package.json`, `web/pnpm-lock.yaml` (omitted from the checked-in tree so DashHub's TypeScript 7 frontend does not conflict with `vitruvian-core`'s TypeScript 6 pnpm workspace; rebuild `web/dist/` from the pinned upstream tarball via `pnpm install --frozen-lockfile && pnpm build` when syncing)

## Added plugins (`upstream/plugins/claude_questions/`, `upstream/plugins/vitruvian_cluster/`, `upstream/plugins/vitruvian_dev_focus/`, `upstream/plugins/vitruvian_github/`, `upstream/plugins/vitruvian_pagerduty/`, `upstream/plugins/vitruvian_telemetry/`)

Vitruvian Hub's own widgets, not part of DashHub (listed in `local-changes.tsv` as `added`), so upstream syncs never conflict with them:

- `upstream/plugins/claude_questions/`: draws the Vitruvian Remote helper's A2UI screens for Claude Code's questions and forwards answers to the helper. `a2ui-core.js` is generated: refresh it with `bazel run //apps/extensions/atrium/vitruvian-hub:update_a2ui_bundle`. Design and findings: [docs/claude-questions.md](./docs/claude-questions.md).
- `upstream/plugins/vitruvian_cluster/`: cluster health widget (`vitruvian_cluster.health`): nodes, Argo CD Applications, failing pods and optional Alertmanager alerts, read with `kubectl get` and an SSRF-checked Alertmanager GET. Opt-in; refresh is admin/control only; `redact()` hides names, addresses, namespaces and alert text from view-only screens.
- `upstream/plugins/vitruvian_dev_focus/`: Dev Focus desk widget (off until turned on). Reads Vitruvian Courier's unread chats (loopback `POST /v0/mcp`, `search_chats`), the Vitruvian Remote helper's phone battery, charging and call state and Keep Mac Awake (`/v1/phone`, `/v1/inhibit`, `/v1/alerts/battery`, `/v1/host`), and Vitruvian Speaker's `enabled` flag (`ToolData/dev.vitruvian.speaker/settings.json`). Its switches (Keep Mac Awake, Speaker on/off, silence a ringing call, Deep Focus / Desk Ready presets) check the screen's role and Origin; view-only screens get chat previews, caller details and device names redacted.
- `upstream/plugins/vitruvian_github/`: GitHub pull request widget (off until turned on). Lists open pull requests you wrote and ones waiting on your review, with check status, merge state and merge-queue position, read through the `gh` CLI the owner already signed in to (`gh api graphql`, argv only, no shell). From a control or admin screen it can re-run a listed PR's failed workflow run (`gh run rerun <id> --failed`) and open the PR in the Mac's browser; view-only screens see counts and statuses only.
- `upstream/plugins/vitruvian_pagerduty/`: PagerDuty widget (off until turned on). Shows open (triggered and acknowledged) incidents and who is on call from `pdctl snapshot --json`, refreshes with `pdctl snapshot --json --refresh`, and acknowledges with `pdctl action ack <id> --json`, the same commands the Vitruvian PagerDuty Atrium extension uses (`apps/mcp/vitruvian-pagerduty-mcp/atrium-extension/src/pd_bridge.rs`). It finds `pdctl` in the same order: `PDCTL_BIN`, `~/.local/bin/pdctl`, `/opt/homebrew/bin/pdctl`, `/usr/local/bin/pdctl`, then `PATH`. View-only screens see counts and urgency only.
- `upstream/plugins/vitruvian_telemetry/`: standalone AI telemetry widget powered by the shared `//packages/agent-telemetry` Swift package (`bin/vitruvian-telemetry`, reading Vitruvian Atrium's live `agent-telemetry.json` snapshot and falling back to shared Swift quota readers).

## Local Patches (`patches/`)

All patches are env-gated so upstream semantics stay intact when env vars are unset, except 009, a plain bug fix:

1. [`patches/001-paths-bundle-env.patch`](./patches/001-paths-bundle-env.patch) — honors `DASHHUB_BUNDLE` in `server/dashhub/paths.py` so `bin/tool` can launch DashHub against the bundled `upstream/` folder directly.
2. [`patches/002-admin-token-and-marketplace-gate.patch`](./patches/002-admin-token-and-marketplace-gate.patch) — enforces `VITRUVIAN_HUB_ADMIN_TOKEN` (via `Authorization: Bearer`, `HttpOnly; SameSite=Strict` `vhub_admin` cookie, or one-time `?token=` redirect on `GET` `/app`, `/edit`, `/setup`) on `/api/admin/*` and PC-only routes in `server/dashhub/routes/base.py`, and gates `/api/admin/market/{install,manual}` behind `VITRUVIAN_HUB_MARKETPLACE=1` in `server/dashhub/routes/extensions.py`.
3. [`patches/003-disable-agents-auto-hook-rewrite.patch`](./patches/003-disable-agents-auto-hook-rewrite.patch) — prevents `plugins/agents/plugin.py` (`_refresh_hooks`) from modifying `~/.claude/settings.json`, `~/.codex/hooks.json`, or `~/.gemini/config/hooks.json` on startup unless `VITRUVIAN_HUB_AUTO_HOOKS=1`.
4. [`patches/004-macos-native-adapters.patch`](./patches/004-macos-native-adapters.patch) — keeps direct SteelSeries HID / offline status handling on macOS (`plugins/sonar/plugin.py` and `plugins/sonar/macos.py`); all other macOS adapters (system controls, app metadata/icons, clipboard, batteries, Spotify/Music playback, internal notifications) now come directly from upstream DashHub's native macOS support (`server/dashhub/macos/` and plugin modules).
5. [`patches/005-macos-power-watch.patch`](./patches/005-macos-power-watch.patch) — adds a stdlib `ctypes` macOS (`darwin`) IOKit power watcher (`IORegisterForSystemPower` + `CFRunLoop`) in `server/dashhub/power.py` that acknowledges `kIOMessageCanSystemSleep` / `kIOMessageSystemWillSleep` via `IOAllowPowerChange`, emits `"sleep"` on `kIOMessageSystemWillSleep` (so DashHub publishes SSE `power: {"state": "sleep"}` to Cast displays), and emits `"wake"` on `kIOMessageSystemHasPoweredOn` (waking `CastKeeper` instances immediately).
6. [`patches/006-phone-client-token.patch`](./patches/006-phone-client-token.patch) — honors `VITRUVIAN_HUB_CLIENT_TOKEN` (`X-Vitruvian-Hub-Client` header) in `server/dashhub/routes/base.py` (`guard`) to force `role = "control"` and `req["phone_client"] = True` (never `"admin"`, even from loopback, keeping `/api/admin/*` and `/edit`, `/setup`, `/app` returning `403 Forbidden`), preserves that `"control"` role in `server/dashhub/web.py` SSE/manifest responses, and exposes read-only `GET /api/client/meta` (allowed for `"control"` and `"admin"`).
7. [`patches/007-cast-screen-keys.patch`](./patches/007-cast-screen-keys.patch) — gives each registered Cast display a key (`server/dashhub/screen_key.py`, added: an HMAC of the display's address under `VITRUVIAN_HUB_ADMIN_TOKEN`). `cast_url` in `server/dashhub/cast.py` appends it as `k=`, `_keepers` in `server/dashhub/routes/preferences.py` passes it, and `server/dashhub/web.py`'s events stream marks a page without its key so `CastKeeper` recasts it. The Claude questions widget requires the key to answer. Off when `VITRUVIAN_HUB_ADMIN_TOKEN` is unset.
8. _Superseded upstream_: Patch 008 (`008-macos-coreaudio-volume.patch`) was adopted by upstream DashHub as `server/dashhub/macos/coreaudio.py` (in-process `ctypes` CoreAudio reads with `SlowReading` fallback).
9. [`patches/009-redact-underscore-plugin-ids.patch`](./patches/009-redact-underscore-plugin-ids.patch) — `server/dashhub/host.py` (`visible`) found the extension behind a state key by the text before the first `_`, so for ids that contain `_` (`vitruvian_github`, `vitruvian_telemetry`, `claude_questions`) it found nothing and view-only screens got the unredacted state. It now picks the longest extension id the key equals or starts with (`<id>_`). Upstream behaviour for single-word ids is unchanged.
10. [`patches/010-antigravity-pretooluse-passthrough.patch`](./patches/010-antigravity-pretooluse-passthrough.patch) — `plugins/agents/approval_hook.py` (`reply`) returned `{"decision": "ask"}` on Antigravity `PreToolUse` even though Antigravity is telemetry-only (not in `APPROVERS`), forcing permission prompts in Turbo mode. It now returns `{}` like `gemini`.
11. [`patches/011-opencode-v2-plugin.patch`](./patches/011-opencode-v2-plugin.patch) — `plugins/agents/bridges/opencode.js` exported a bare OpenCode V1 plugin function, which OpenCode V2 rejects (`Plugin must export a default definition with an id and an effect or setup function`). It now default-exports `{ id: "dashhub", setup, server: DashHubPlugin }` so OpenCode V2 loads cleanly via `setup(ctx)` (`ctx.event.subscribe`, `ctx.tool.hook`, `ctx.permission.reply`, `ctx.session.form`, `ctx.vcs.diff`) while retaining V1 (`1.18.29+`) compatibility via `server()`.
