# Upstream Tracking — DashHub

- **Upstream repository:** https://github.com/alexistb2904/DashHub
- **License:** MIT (Copyright (c) 2026 Alexis Thierry-Bellefond)
- **Pinned commit:** `848dd05862c9936e0b309eb26ef00a04b52bb7dd` (2026-12-05)
- **Last synced:** `2026-12-05`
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
- `packaging/`, `docs/`, `.github/`, `.impeccable/`
- `web/src/`, `web/package.json`, `web/pnpm-lock.yaml` (omitted from the checked-in tree so DashHub's TypeScript 7 frontend does not conflict with `vitruvian-core`'s TypeScript 6 pnpm workspace; rebuild `web/dist/` from the pinned upstream tarball via `pnpm install --frozen-lockfile && pnpm build` when syncing)

## Local Patches (`patches/`)

All patches are env-gated so upstream semantics stay intact when env vars are unset:

1. [`patches/001-paths-bundle-env.patch`](./patches/001-paths-bundle-env.patch) — honors `DASHHUB_BUNDLE` in `server/dashhub/paths.py` so `bin/tool` can launch DashHub against the bundled `upstream/` folder directly.
2. [`patches/002-admin-token-and-marketplace-gate.patch`](./patches/002-admin-token-and-marketplace-gate.patch) — enforces `VITRUVIAN_HUB_ADMIN_TOKEN` (via `Authorization: Bearer`, `HttpOnly; SameSite=Strict` `vhub_admin` cookie, or one-time `?token=` redirect on `GET` `/app`, `/edit`, `/setup`) on `/api/admin/*` and PC-only routes in `server/dashhub/web.py`, and gates `/api/admin/market/{install,manual}` behind `VITRUVIAN_HUB_MARKETPLACE=1`.
3. [`patches/003-disable-agents-auto-hook-rewrite.patch`](./patches/003-disable-agents-auto-hook-rewrite.patch) — prevents `plugins/agents/plugin.py` (`_refresh_hooks`) from modifying `~/.claude/settings.json`, `~/.codex/hooks.json`, or `~/.gemini/config/hooks.json` on startup unless `VITRUVIAN_HUB_AUTO_HOOKS=1`.
4. [`patches/004-macos-native-adapters.patch`](./patches/004-macos-native-adapters.patch) — adds native macOS (`darwin`) adapters for system/volume/app controls (`server/dashhub/builtin/macos.py`), app metadata/icons (`server/dashhub/web.py`), clipboard (`plugins/clipboard`), batteries (`plugins/battery`), Spotify/Music playback (`plugins/media/macos.py`), internal notifications (`plugins/notifications`), and direct SteelSeries HID / offline status handling (`plugins/sonar/macos.py`).
5. [`patches/005-macos-power-watch.patch`](./patches/005-macos-power-watch.patch) — adds a stdlib `ctypes` macOS (`darwin`) IOKit power watcher (`IORegisterForSystemPower` + `CFRunLoop`) in `server/dashhub/power.py` that acknowledges `kIOMessageCanSystemSleep` / `kIOMessageSystemWillSleep` via `IOAllowPowerChange`, emits `"sleep"` on `kIOMessageSystemWillSleep` (so DashHub publishes SSE `power: {"state": "sleep"}` to Cast displays), and emits `"wake"` on `kIOMessageSystemHasPoweredOn` (waking `CastKeeper` instances immediately).
