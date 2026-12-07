---
status: in-progress
---
<!--
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->

# Vitruvian Hub for Phones

## Why

[Vitruvian Hub](../../../apps/extensions/atrium/vitruvian-hub/README.md) (`dev.vitruvian.hub`) currently supervises DashHub on macOS and casts touch widget dashboards only to Google Nest Hub and Cast displays on the local network. Meanwhile, [Vitruvian Remote](../../../apps/mobile/vitruvian-remote/docs/phone-bridge.md) connects Android phones to the Mac via `macagent` (`127.0.0.1:7411`), supports only a single `PhoneBridge` link at a time, and requires Tailscale for pairing and transport.

Extending Vitruvian Hub to Android phones unlocks two real setups:

- **Spare desk phone on a stand:** Always-on dashboard kiosk over local Wi-Fi (even without Tailscale), with keep-screen-on, automatic dimming when the Mac sleeps, and instant profile/page casting from Vitruvian Hub's Dynamic Island.
- **Daily-driver phone (at desk or away):** Simultaneous `PhoneBridge` link alongside a desk phone, a `Vitruvian Hub` module inside Vitruvian Remote, and a tap-to-open notification when the Mac casts a dashboard while the phone is locked or in another app.

## Goals

1. **Multi-phone `PhoneBridge`:** Support daily-driver phones and spare desk phones simultaneously, keyed by persistent `device.id` instead of a single global link slot.
2. **Tailscale + opt-in safe LAN mode:** Allow phones on the same Wi-Fi/LAN to pair and talk to `macagent` without Tailscale (`--lan` / `VITRUVIAN_REMOTE_LAN=1`), while enforcing paired bearer-token auth on every LAN endpoint except `/healthz`, `/pair`, and `/v1/pair`.
3. **Automatic transport fallback & dual QR pairing:** Embed both Tailscale and LAN URLs in pairing QR codes and transparently fall back to the working host URL in `AgentClient`.
4. **Full DashHub parity in Vitruvian Remote:** Host DashHub inside a `Hub` module using Android `WebView` so every DashHub plugin and PR #6013's `@a2ui/web_core` `claude_questions` widget work automatically, while Android's native `androidx.a2ui` (`ClaudeQuestionCard` / `VitruvianA2ui`) continues handling native prompts via `/v1/claude/questions`.
5. **Least-privilege proxy security:** Proxy DashHub through `macagent` with a scoped per-launch `VITRUVIAN_HUB_CLIENT_TOKEN` (`X-Vitruvian-Hub-Client` header) that downgrades loopback proxy traffic to DashHub's `"control"` role (never `"admin"`), seals admin routes, and redacts API secrets in `_screen_deck()`.
6. **Mac-to-phone casting:** Discover linked phones from `macagent` inside `dev.vitruvian.hub`, surface them alongside Cast displays in Atrium's Dynamic Island with per-phone `profile:` / `pages:` casting, update an active `HubScreen` immediately, or post a tap-to-open Android notification when backgrounded/locked.

## Non-goals & deferred work

- **USB / ADB tethering transport:** Explicitly deferred. All phone traffic uses Tailscale or opt-in LAN Wi-Fi over HTTP/SSE.
- **Re-implementing DashHub widgets in Jetpack Compose:** DashHub plugins and custom UIs run inside the hosted `WebView`. Native Android screens keep using Compose and `androidx.a2ui`.
- **Adding new `@maven` dependencies on Android:** The `Hub` module uses Android SDK `android.webkit.WebView` via `androidx.compose.ui.viewinterop.AndroidView` and `//packages/design-system/android` tokens exclusively.
- **Phone-side dashboard editing:** Editing layouts, marketplace installs, and server setup stay Mac-only (`/edit`, `/setup`, `/app`, `/api/admin/*`).

## Anti-goals

- Exposing unauthenticated Mac telemetry (`/v1/metrics`, `/v1/sessions`, `/v1/hub/status`, etc.) to the local Wi-Fi LAN. Even read-tier endpoints require a paired bearer token when called from a non-loopback, non-Tailscale address.
- Passing `VITRUVIAN_HUB_ADMIN_TOKEN` to `macagent` or the phone, or letting loopback proxying inherit DashHub's default `127.0.0.1 -> "admin"` trust.
- Letting one phone's `POST /v1/phone/link` evict another physical phone's active `PhoneBridge` session.
- Leaking DashHub `apis[]` headers, bearer tokens, or request bodies to phone clients.

## Architecture overview

```mermaid
flowchart LR
    subgraph Mac["macOS Host"]
        subgraph HubExt["Vitruvian Hub (dev.vitruvian.hub)"]
            Sup["supervisor.rs\nDynamic Island & Casts"]
            DashHub["DashHub (aiohttp)\n127.0.0.1 / 0.0.0.0:<hub_port>"]
            ClientFile["hub-client.json (0600)\nport + VITRUVIAN_HUB_CLIENT_TOKEN"]
            Sup -->|"manages & writes"| ClientFile
            Sup -->|"spawns --managed"| DashHub
        end

        subgraph RemoteMac["Vitruvian Remote Mac"]
            MacMenu["macmenu / dev.vitruvian.remote\nallowLan toggle + QRPairing"]
            MacAgent["macagent (127.0.0.1 / 0.0.0.0:7411)\nLAN auth guard + Multi-PhoneBridge + /hub proxy"]
            MacMenu -->|"--lan + QR"| MacAgent
        end

        Sup -->|"GET /v1/phone\nPOST /v1/phone/cast"| MacAgent
        MacAgent -->|"reads port & client_token"| ClientFile
        MacAgent -->|"loopback + X-Vitruvian-Hub-Client\n(forced role=control)"| DashHub
    end

    subgraph Phones["Android Phones (Daily Driver & Spare Desk Phone)"]
        Bridge["PhoneBridgeService\nSSE /v1/phone/link (keyed by device.id)"]
        Notif["Tap-to-open Notification\n(when backgrounded/locked)"]
        HubScreen["HubScreen (WebView)\n/hub?_vhub_session=... + vremote_hub cookie"]
        NativeA2UI["Native androidx.a2ui\n/v1/claude/questions"]
        Bridge -->|"hub.open / hub.close"| Notif
        Bridge -->|"foreground live update"| HubScreen
    end

    Phones <-->|"Tailscale (100.64.0.0/10) or\nOpt-in LAN (Bearer / vremote_hub cookie)"| MacAgent
```

## Design

### 1. Multi-phone `PhoneBridge`

Today `macagent/rs/src/phone.rs` holds a single `link: Option<PhoneLinkState>`, so connecting a spare desk phone disconnects the daily-driver phone (`replaced by a new link`).

- **Persistent device identity:**
  - Android persists a stable `deviceId` (generated UUID) and an editable `deviceName` (defaulting to `Build.MODEL`) in `Persistence.kt`.
  - `POST /v1/phone/link` extends `device` with `{ "id": "<uuid>", "name": "<label>", "model": ..., "android": ..., "app_version": ... }` and sends `capabilities: ["a2ui", "hub"]`.
  - For older phones that omit `device.id`, `macagent` synthesizes `legacy:<model>` so backward compatibility holds.
- **Per-device session table:**
  - `PhoneBridge` replaces the single link slot with `links: HashMap<String, PhoneLinkState>` keyed by `device.id`, plus `primary_id: Option<String>`.
  - Opening a link only replaces an existing link with the **same** `device.id`; other linked phones stay connected concurrently.
  - Each `PhoneLinkState` tracks its own `tools`, `capabilities`, `trust_until`, and `hub_active: bool`.
  - `PhoneBridge::call_device(&self, device_id: &str, tool: &str, args: JsonValue, timeout: Duration)` dispatches a tool call to a specific device; `PhoneBridge::set_hub_active(&self, device_id: &str, active: bool)` records whether Hub is open on that phone.
- **Backward-compatible status & casting endpoint:**
  - `GET /v1/phone` retains all existing top-level fields (`connected`, `since`, `device`, `tools`, `trust_until`, `capabilities`) reflecting `primary_id` (or the most recently connected device), and adds `"devices": [{ id, name, model, android, app_version, connected, since, trust_until, tools, capabilities, hub_active }]`.
  - `POST /v1/phone/cast` (act tier, bearer-protected) accepts `{ "device_id": "<id>", "action": "open" | "close", "show": "<optional profile:...|pages:...>", "title": "<optional display title>" }`, validates `action`, invokes `hub.open` or `hub.close` on `device_id` via `call_device`, updates `hub_active`, and returns `{ "ok": true, "device_id": "...", "result": ... }`.

### 2. Tailscale + opt-in safe LAN mode & fallback pairing

Spare desk phones often sit on home Wi-Fi without Tailscale. LAN access is **opt-in** and strictly authenticated:

- **Mac agent listener & classification (`macagent`):**
  - `macagent` adds `--lan` (default `false`; also honors `VITRUVIAN_REMOTE_LAN=1`). When enabled, it binds cleanly on `0.0.0.0:<port>` (instead of separate loopback + tailnet sockets, avoiding port conflicts).
  - `is_tailscale_addr(&str) -> bool` matches `100.64.0.0/10` (RFC 6598 CGNAT).
  - `is_lan_or_external_addr(&str) -> bool` matches `!is_loopback_addr && !is_tailscale_addr`.
  - In `Server::handle`, before dispatching **any** route other than `/healthz`, `/pair`, and `/v1/pair`, if `is_lan_or_external_addr(&req.remote_addr)`:
    - Require a valid `Authorization: Bearer <token>` header (constant-time comparison against the pairing token), or a valid `vremote_hub` session cookie on Hub proxy routes.
    - Return `401 Unauthorized` `{"error":"pairing required on LAN"}` when missing, or `403 Forbidden` when invalid.
  - `GET /healthz` adds `"lan_enabled": bool`.
- **Mac extension UI & dual QR (`macmenu`):**
  - `RemoteSettings` gains `allowLan: Bool = false`; `AgentSupervisor` passes `--lan` when enabled; `Pages.swift` and `RemoteToolController.swift` expose the toggle.
  - `QRPairing.swift` resolves local Wi-Fi IPv4 addresses (`en0`/`en1`) when `allowLan` is enabled, embeds both Tailscale and LAN URLs in the QR payload, and allows QR pairing even when Tailscale is down if `allowLan` is on.
- **Android client (`AgentClient`, `HostsScreen`, `Persistence`):**
  - `AgentHostEntry` stores an optional `lanBaseUrl: String?`. QR parsing extracts both Tailscale and LAN URLs, and the Hosts/pairing screen allows manual LAN IP entry without Tailscale.
  - When paired, `AgentClient` sends `Authorization: Bearer <token>` on **all** requests (reads as well as acts), ensuring opt-in LAN mode works seamlessly across every screen.
  - If the primary `baseUrl` fails to connect and `lanBaseUrl` is configured, `AgentClient` transparently retries via `lanBaseUrl` and remembers the working endpoint for the active session.

### 3. Security model: scoped client token, role downgrade & defense-in-depth

Because `macagent` proxies from loopback (`127.0.0.1`) to DashHub (`127.0.0.1:<hub_port>`), DashHub's default rule (`127.0.0.1 -> "admin"`) would dangerously elevate every phone request to local PC admin unless explicitly downgraded.

```mermaid
sequenceDiagram
    participant Phone as Android WebView
    participant Agent as macagent (:7411)
    participant Hub as DashHub (127.0.0.1:<hub_port>)

    Phone->>Agent: POST /v1/hub/session (Authorization: Bearer <paired_token>)
    Agent-->>Phone: 200 { session_token, bootstrap_url: "/hub?_vhub_session=<tok>" }

    Phone->>Agent: GET /hub?_vhub_session=<tok>&show=profile:desk
    Agent->>Agent: Validate & consume _vhub_session, mint vremote_hub cookie
    Agent-->>Phone: 302 Found -> /hub?show=profile:desk (Set-Cookie: vremote_hub=<tok>; HttpOnly; SameSite=Lax; Path=/)

    Phone->>Agent: GET /hub?show=profile:desk (Cookie: vremote_hub=<tok>)
    Agent->>Agent: Verify vremote_hub cookie & block /api/admin/*, /edit, /setup, /app
    Agent->>Hub: GET /?show=profile:desk (Host/Origin: 127.0.0.1:<hub_port>, X-Vitruvian-Hub-Client: <client_token>)
    Hub->>Hub: hmac.compare_digest -> force role = "control" (never "admin")
    Hub-->>Agent: HTML / SSE (with _screen_deck() redacting apis[] secrets)
    Agent-->>Phone: Streamed response
```

1. **Scoped client token (`dev.vitruvian.hub`):**
   - On launch, `supervisor.rs` generates a random `VITRUVIAN_HUB_CLIENT_TOKEN`, distinct from `VITRUVIAN_HUB_ADMIN_TOKEN`.
   - `supervisor.rs` passes `VITRUVIAN_HUB_CLIENT_TOKEN` to the DashHub child environment and writes `hub-client.json` (`{"port": <u16>, "client_token": "<hex>"}`, mode `0600`) inside `ToolData/dev.vitruvian.hub/runtime/`.
   - On shutdown/restart or token change, `hub-client.json` is updated/cleaned up; tests can override the path with `VITRUVIAN_HUB_CLIENT_INFO`.
2. **DashHub middleware enforcement (`patches/002-admin-token-and-marketplace-gate.patch` / `routes/base.py`):**
   - `guard()` checks `X-Vitruvian-Hub-Client` with `hmac.compare_digest` against `VITRUVIAN_HUB_CLIENT_TOKEN` **before** applying loopback `"admin"` elevation.
   - Any request presenting a matching `X-Vitruvian-Hub-Client` is forcibly assigned `role = "control"` (never `"admin"`).
   - Because `role != "admin"`, DashHub's existing guard rejects `/api/admin/*`, `/edit`, `/setup`, and `/app` with `403 Forbidden`, and `_screen_deck(cfg, "control")` strips `apis[]` headers/bodies/secrets on `/api/events` SSE streams.
   - Requests without `X-Vitruvian-Hub-Client` from `127.0.0.1` keep local Atrium/browser admin behavior (still gated by `VITRUVIAN_HUB_ADMIN_TOKEN` on admin routes).
   - DashHub also exposes a lightweight `GET /api/client/meta` endpoint (accessible at `"control"` role) returning available profiles and pages for `macagent`'s `/v1/hub/status`.
3. **`macagent` reverse proxy (`macagent/rs/src/hub.rs`):**
   - Reads `hub-client.json` (or `VITRUVIAN_HUB_CLIENT_INFO`) dynamically so Hub restarts/port changes take effect without restarting `macagent`.
   - `GET /v1/hub/status` (read tier on loopback/Tailscale, bearer-required on LAN): probes `127.0.0.1:<port>/api/client/meta` with `X-Vitruvian-Hub-Client`, returning `{ "available": bool, "reason": String, "profiles": [...], "pages": [...] }`.
   - `POST /v1/hub/session` (always `act` bearer token): mints a random 32-byte hex `session_token` in a bounded in-memory store (max 32, 24h TTL, cleared on `macagent` token rotation) and returns `{ "session_token": "<hex>", "bootstrap_url": "/hub?_vhub_session=<hex>" }`.
   - `GET /hub`:
     - If `?_vhub_session=<token>` is valid, strips `_vhub_session` while preserving `show`/`profile`/`pages` query parameters and responds `302 Found` to `/hub?...` with `Set-Cookie: vremote_hub=<token>; HttpOnly; SameSite=Lax; Path=/`.
     - Otherwise requires a valid `vremote_hub` cookie or `Authorization: Bearer <paired_token>` and proxies to `127.0.0.1:<hub_port>/` (preserving query string), injecting `X-Vitruvian-Hub-Client`, `Host: 127.0.0.1:<hub_port>`, and rewriting `Origin` to `http://127.0.0.1:<hub_port>`.
   - **Subresources & SSE:**
     - Proxies DashHub's SPA paths (`/assets/*`, `/api/*`, `/p/*`, `/icons/*`, `/sounds/*`, `/ext/*`, `/favicon*`, `/manifest*`) **only** when a valid `vremote_hub` cookie or `Authorization: Bearer` is present (otherwise `401`/`403`).
     - Defense-in-depth block: `macagent` explicitly rejects `/api/admin/*`, `/edit`, `/setup`, and `/app` with `403 Forbidden` before proxying upstream.
     - For `/api/events` and `/api/audio` (or any `Content-Type: text/event-stream` response), streams chunks directly without buffering and honors `req.cancel` so client disconnects close the upstream socket immediately.

### 4. Vitruvian Remote `Hub` module, `WebView` & A2UI coexistence

- **Module entry (`AppsScreen` & `Screen.Hub`):**
  - `AppsScreen` adds a **Vitruvian Hub** module showing live Hub status from `GET /v1/hub/status`, an optional profile/page selector, and an **Open Hub** button (or honest `reason` when `available == false`, and pairing prompt when unpaired).
- **Immersive `WebView` (`HubScreen.kt`):**
  - Calls `POST /v1/hub/session` and loads `<activeBaseUrl>/hub?_vhub_session=<token>[&show=...]` inside `android.webkit.WebView` via `AndroidView`.
  - Enables JavaScript, DOM storage, wide viewport (`useWideViewPort`, `loadWithOverviewMode`), and `MIXED_CONTENT_COMPATIBILITY_MODE` for local HTTP.
  - `shouldOverrideUrlLoading` keeps navigation inside the `WebView` **only** for the active `macagent` origin (`host` + `port`). External links (such as MCP link requests from PR #6013) open in the system browser via `Intent(Intent.ACTION_VIEW, uri)`.
- **Coexistence with native `androidx.a2ui`:**
  - DashHub plugins and PR #6013's `@a2ui/web_core` `claude_questions` widget run natively inside the `WebView` against `/api/*` through the `/hub` proxy.
  - Vitruvian Remote's existing `androidx.a2ui` renderer (`ClaudeQuestionCard.kt` / `VitruvianA2ui.kt`) continues handling native prompts (`GET /v1/claude/questions`, `POST /v1/claude/questions/answer`) on all non-Hub screens and notifications without conflict.
- **Desk kiosk controls & foldable support:**
  - Sticky immersive system bars while `HubScreen` is active.
  - A collapsible overlay bar (toggled by a subtle top-right pill or system back) built strictly with `//packages/design-system/android` tokens (`Vitruvian`, `Space.s1..s8`, `VitruvianType`, `VButton`, `VSwitch`, `Tag`) provides:
    - **Keep screen on** (`WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON`, persisted, default `true`).
    - **Dim on Mac sleep** (persisted, default `true`): injects a JS listener on DashHub's `power` SSE event calling `@JavascriptInterface fun onPowerState(state: String)`, setting `window.attributes.screenBrightness = 0.01f` on `"sleep"` and restoring `-1f` on `"wake"`.
    - **Profile / page switcher** populated from `/v1/hub/status`.
    - **Reload** and **Exit** buttons.
  - `DisposableEffect.onDispose` cleanly restores system bars, `screenBrightness = -1f`, and clears `FLAG_KEEP_SCREEN_ON`.
  - Responsive layout supports folded, unfolded, and tabletop foldable postures as well as landscape desk stands.

### 5. Phone casting tools, notifications & Dynamic Island discovery

- **Phone-side tools (`PhoneTools` in `Tools.kt`):**
  - Registers `hub.open({ show?, title? })` and `hub.close()` with `tier = ToolTier.Read` so a paired Mac can cast to the phone without requiring the Accessibility trust window.
  - **`hub.open`:** If `Screen.Hub` is currently active in the foreground, updates the `WebView` target immediately (`show` query param); otherwise posts a tap-to-open Android notification (`"Vitruvian Hub"`, `"Cast dashboard from <Mac>"`) whose pending intent launches `MainActivity` with `DeepLink.Hub(show)`.
  - **`hub.close`:** Cancels any active Hub cast notification and signals `RemoteState` to exit `Screen.Hub` if active.
- **Vitruvian Hub Atrium extension (`dev.vitruvian.hub`):**
  - Polls `GET http://127.0.0.1:7411/v1/phone` (loopback read-tier) alongside mDNS Cast discovery.
  - Surfaces connected `devices[]` (showing `name` / `model`, connected state, and `hub_active`) alongside Nest Hub / Cast displays in the Dynamic Island panel.
  - Provides per-phone `Cast` (with `profile:<id>` or `pages:<id,...>` target) and `Stop` actions backed by `POST http://127.0.0.1:7411/v1/phone/cast` (authorized using the Mac's local `vitruvian-remote-agent` token file from `~/.config/vitruvian-remote-agent/token` or Atrium's `dev.vitruvian.remote` config dir when present).

## Rollout & PR split

This work ships across four scoped pull requests to isolate blast radius and keep CI/review focused:

| PR | Scope | Owner / Subsystem |
|---|---|---|
| **PR 1** | Design spec (`docs/superpowers/specs/2026-12-07-vitruvian-hub-phones-design.md`) | Spec (`spec-writer`) |
| **PR 2** | Multi-phone `PhoneBridge`, opt-in `--lan` auth guard, `/hub` reverse proxy (`hub.rs`), `macmenu` LAN toggle & dual QR | `apps/mobile/vitruvian-remote/{macagent,macmenu}/` |
| **PR 3** | `VITRUVIAN_HUB_CLIENT_TOKEN` + `hub-client.json` (`0600`), DashHub `"control"` role downgrade + `/api/client/meta`, phone discovery & Dynamic Island casting | `apps/extensions/atrium/vitruvian-hub/` |
| **PR 4** | Android `Hub` module (`HubScreen.kt`), `WebView` kiosk controls, tap-to-open notifications, `hub.open`/`hub.close`, LAN + Tailscale fallback | `apps/mobile/vitruvian-remote/src/` + `BUILD` |

## Done when

- Two Android phones (e.g., daily driver + spare desk phone) link simultaneously to `macagent` over `POST /v1/phone/link` without displacing each other, and appear in `GET /v1/phone` `devices[]`.
- With `--lan` enabled, unauthenticated LAN requests to any endpoint outside `/healthz`, `/pair`, and `/v1/pair` fail with `401`; paired bearer requests succeed, and QR pairing works with and without Tailscale.
- `HubScreen` opens DashHub inside Vitruvian Remote's `WebView`, renders DashHub plugins and `claude_questions` widgets, dims on Mac sleep (`power` SSE), opens external links in the system browser, and restores screen/system bars on exit.
- Proxy requests through `/hub` or `/api/*` carry `X-Vitruvian-Hub-Client` and run strictly as DashHub `"control"` role: `/api/admin/*`, `/edit`, `/setup`, and `/app` return `403`, and `_screen_deck()` redacts `apis[]` secrets.
- Casting to a phone from `dev.vitruvian.hub`'s Dynamic Island updates an open `HubScreen` immediately or posts a tap-to-open notification when backgrounded/locked.

## What's left to the builder

- Exact `hub-client.json` polling/caching cadence in `hub.rs` and `GET /v1/phone` polling cadence in `dev.vitruvian.hub/src/supervisor.rs`.
- Specific Compose layout refinements across folded, unfolded, and tabletop postures within `//packages/design-system/android` tokens.
- Unit and integration test helper layout in `macagent`, `vitruvian-hub`, and `vitruvian-remote`.
