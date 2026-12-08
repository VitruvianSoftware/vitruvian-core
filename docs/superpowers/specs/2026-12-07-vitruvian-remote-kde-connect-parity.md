---
status: approved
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

# Vitruvian Remote: Full KDE Connect macOS Parity & Clean-Room LAN Interop

- **Date:** 2026-12-07
- **Product:** `apps/mobile/vitruvian-remote/` (Android app, `macagent`, `macmenu` / `RemoteToolCore`) & `packages/kdeconnect-protocol/`
- **Contracts governed:** [`apps/mobile/vitruvian-remote/macagent/API.md`](../../../apps/mobile/vitruvian-remote/macagent/API.md), [`apps/mobile/vitruvian-remote/docs/phone-bridge.md`](../../../apps/mobile/vitruvian-remote/docs/phone-bridge.md), [`apps/mobile/vitruvian-remote/docs/PRIVACY.md`](../../../apps/mobile/vitruvian-remote/docs/PRIVACY.md), [`apps/mobile/vitruvian-remote/macmenu/atrium-extension/vitruvian-tool.json`](../../../apps/mobile/vitruvian-remote/macmenu/atrium-extension/vitruvian-tool.json)

## Why

Vitruvian Remote already covers areas KDE Connect does not touch (observability for CPU/GPU/ANE/VMs/K8s, Claude Code & Antigravity control, A2UI permission prompts, Vitruvian Speaker orchestration, and reverse-MCP Phone Bridge tools), while Bluetooth HID covers Mac trackpad, keyboard, media keys, and lock/sleep without a Mac daemon. However, several everyday phone–Mac continuity workflows expected by KDE Connect users on macOS are missing or only half-wired:

- Real-time phone → Mac events (incoming calls, live notifications, battery/signal telemetry, clipboard push) instead of polling or MCP-only calls.
- Bidirectional file sharing (`~/Downloads` inbox on Mac, Android Share Sheet target, Mac → phone file push) and a scoped phone file browser.
- Interactive Mac media metadata/seek (`mpriscontrol`), Android media remote (`mprisremote`), audio output device switching (`systemvolume`), Android stream volume control (`remotesystemvolume`), and auto-pause music on incoming call (`pausemusic`).
- Presentation mode (touch/gyroscope laser pointer overlay + slide stepping), Mac keep-awake (`screensaver-inhibit`), bidirectional `ping` / `findmyphone` / `findthisdevice` / `lockdevice`, and agent-backed keyboard/pointer fallback when Bluetooth HID is not paired.
- Optional interoperable KDE Connect v7/v8 LAN protocol support so the Mac agent (and/or phone) can talk to upstream KDE Connect peers on Linux and Windows without copying any GPL/KDE code.

## Goals

1. **100% parity with all 20 macOS-supported upstream KDE Connect plugins** across Vitruvian Remote (Android app), `macagent` (Rust daemon), and `macmenu` / `RemoteToolCore` (Atrium Protocol 2 desktop extension).
2. **4 Mac-first bonus plugins** that upstream `kdeconnect-kde` disables on macOS (`findthisdevice`, `pausemusic`, `lockdevice`, and a SAF-scoped Phone File Browser equivalent to `sftp`).
3. **Zero-regression integration** with existing transports: Bluetooth HID (`BluetoothHidTransport.kt` / `HidCodes.kt`), Tailscale HTTP + Phone Bridge (`macagent/API.md`), multi-phone `PhoneBridge` & Safe LAN Mode (`--lan` / `VITRUVIAN_REMOTE_LAN=1`), and existing `vitruvian-remote` house rules (`//packages/design-system/android`, 3 foldable postures, no hardcoded design tokens).
4. **Clean-room MIT Rust KDE Connect v7/v8 LAN protocol library** in `packages/kdeconnect-protocol/`, disabled by default in `macagent` and gated behind explicit opt-in (`VITRUVIAN_REMOTE_KDECONNECT_LAN=1` / `--kdeconnect-lan`).
5. **Strict security & privacy guarantees**: constant-time bearer auth on every Act endpoint, explicit 6-digit pairing + TLS ECDSA P-256 certificate pinning (TOFU + v8 verification code) for KDE Connect LAN, path-traversal prevention, 256 MiB transfer cap, and zero auto-execution of received files.

## Non-goals & Upstream Exclusions

### Upstream Linux-only plugins excluded from parity

Two plugins in upstream `kdeconnect-kde` depend on Linux kernel or KDE Wayland subsystems and are disabled on macOS upstream; both are explicitly out of scope:

| Upstream Plugin | Upstream Dependency | Why Excluded on macOS | Vitruvian Remote Alternative |
|---|---|---|---|
| `digitizer` | `libevdev` / Linux `/dev/uinput` kernel virtual tablet | macOS has no user-space virtual stylus/tablet device API without an Apple-signed DriverKit `IOHIDUserDevice` entitlement. | Touch trackpad + relative mouse via `BluetoothHidTransport` (and `CGEvent` fallback in Slice 4). |
| `virtualmonitor` | `krdpserver` / KWin Wayland screencast portals & PipeWire | Tied to KDE Plasma Wayland portals and an embedded RDP server rather than macOS `CGVirtualDisplay` / ScreenCaptureKit. | Existing `GET /v1/screen` zoomed Screen Peek (`width=200..1600`, fractional crop `x,y,w,h`) in `macagent`. |

### Additional non-goals

- **No GPL/KDE code or KDE branding.** `packages/kdeconnect-protocol/` is authored clean-room from public KDE Connect protocol behavior under MIT license. No upstream `kdeconnect-kde` or `kdeconnect-android` source or assets are copied.
- **No `MANAGE_EXTERNAL_STORAGE` or Android SFTP daemon.** Phone file browsing uses Android Storage Access Framework (`ACTION_OPEN_DOCUMENT_TREE`) persisted grants rather than broad storage permissions or running an SSH/SFTP server on the phone.
- **No background clipboard snooping on Android 10+.** Android restricts background clipboard reads to the foreground app or system IME; Android → Mac clipboard push uses explicit user actions (Share Sheet, in-app "Push clipboard" action, or foreground sync when Vitruvian Remote is open), never accessibility clipboard scraping.
- **No auto-execution of received files or links.** Received files on Mac or Android are written to disk only; never `open`ed, `chmod +x`ed, or auto-installed.

---

## Complete Plugin Parity Matrix (20 Upstream + 4 Bonus)

Legend for current status on `origin/main` (plus multi-phone / Safe LAN baseline from `feat(vitruvian-remote)`):
- **Shipped:** Working end-to-end today.
- **Partial:** Core primitive exists on one side or via MCP/HID only; needs parity wiring/UI/SSE.
- **Missing:** Net-new capability delivered in Slices 1–4.

### Part A — The 20 KDE Connect macOS Plugins

| # | KDE Connect Plugin | Current Status | Mac Side (`macagent` + `macmenu`) | Android Side (`vitruvian-remote`) | Target Slice |
|---|---|---|---|---|---|
| 1 | `battery` | **Partial** | `GET /v1/metrics` reports Mac battery (`%`, AC, `draw_watts`, `system_watts`). Add phone battery state from `/v1/phone/events` into `GET /v1/phone` + Atrium island/panel badge + low-battery ntfy alert. | `phone.status` reads `BatteryManager` on MCP poll. Emit `battery.changed` events over `/v1/phone/events` on ≥5% change or plug/unplug. Display Mac battery (already on Home/Mac). | Slice 3 |
| 2 | `connectivity-report` | **Partial** | Surface phone `connectivity` (Wi-Fi/cellular, SSID/carrier if permitted, signal bars, metered) in `GET /v1/phone` and Atrium panel. | `phone.status` reads `ConnectivityManager` / `NetworkCapabilities`. Emit `connectivity.changed` events over `/v1/phone/events` (cellular signal via `TelephonyCallback` when `READ_PHONE_STATE` granted). | Slice 3 |
| 3 | `clipboard` | **Partial** | `GET /v1/clipboard` (`pbpaste`) & `POST /v1/clipboard` (`pbcopy`) shipped. Add Mac clipboard watcher (opt-in, polls `NSPasteboard.general.changeCount`, respects `org.nspasteboard.ConcealedType` / `TransientType`) emitting `clipboard` update to connected phone(s). | Manual Push/Pull clipboard buttons exist in Remote/Console. Add foreground/Quick-Tile push, receive Mac clipboard into `ClipboardManager` (if `clipboard_sync` opt-in enabled), and Android Share → Mac clipboard action. | Slice 1 |
| 4 | `share` | **Missing** | Add `POST /v1/share/file` (streaming multipart/raw upload, 256 MiB cap, safe write to `~/Downloads`), `POST /v1/share/url` (validated `http://`/`https://`, opens or queues notification in Atrium), and Mac → phone `POST /v1/phone/share` via Phone Bridge / Atrium command. | Add `AndroidManifest.xml` `ACTION_SEND` / `ACTION_SEND_MULTIPLE` Share Sheet activity (`ShareReceiverActivity` / intent handler in `MainActivity`), `phone.share.receive` tool (saves to `Downloads` via `MediaStore` or opens notification), and `POST /v1/share/file` uploader with progress. | Slice 1 |
| 5 | `notifications` | **Partial** | Agent → phone via ntfy (`--ntfy-url`) shipped. `notifications.{list,reply,dismiss}` work via MCP. Add live phone → Mac notification mirror via `/v1/phone/events` (`notification.posted`, `notification.removed`), stored in bounded ring buffer (`GET /v1/phone/notifications`) and rendered as Atrium notifications / panel with inline Reply & Dismiss. | `BridgeNotificationListener` maintains `active` map and supports `list`/`reply`/`dismiss`. When `notification_mirror` opt-in is enabled, push sanitized `posted`/`removed` events to `/v1/phone/events` (respecting per-app filter + sensitive/ongoing exclusions). | Slice 2 |
| 6 | `ping` | **Missing** | Add `POST /v1/ping` (act) to receive phone ping (triggers macOS notification + subtle Atrium chime) and `POST /v1/phone/ping` (act) to ping a connected phone (`device_id` optional) with optional `message`. | Add `phone.ping` (`read` tier, displays notification + haptic) and a "Ping Mac" button in Remote / Quick Actions / Hosts card. | Slice 1 |
| 7 | `findmyphone` | **Missing** | Add `POST /v1/phone/ring` (act) `{device_id?, action:"start"|"stop"}` dispatching `phone.ring` to make the phone ring loudly until stopped. | Add `phone.ring` (`act` or `read`—see Security model: always audible, full-screen `RingActivity` + foreground notification with **Stop Ringing**, plays `USAGE_ALARM` ringtone overriding silent mode via `AudioManager`, auto-stops after 60 s). | Slice 1 |
| 8 | `telephony` | **Missing** | Surface live `call_state` (`idle`, `ringing`, `offhook`, caller name/number if `READ_CONTACTS` granted) in `GET /v1/phone`, Atrium island alert + incoming call card, and `POST /v1/phone/call-action` (`dismiss` / `mute_ringer` / `reply_sms`). | Register `TelephonyCallback` (`READ_PHONE_STATE`) in `PhoneBridgeService` when permission granted; emit `telephony.state` over `/v1/phone/events`. Add `phone.telephony.action` (`outbound` for `reply_sms`, `act` for `mute_ringer`/`end_or_silence`). | Slice 2 |
| 9 | `sms` | **Partial** | `sms.list` & `sms.send` exist for MCP. Add HTTP endpoints `GET /v1/phone/sms/threads`, `GET /v1/phone/sms/messages?thread_id=…`, and `POST /v1/phone/sms/send` (proxied over Phone Bridge to connected phone) + Atrium SMS viewer/reply panel + live `sms.received` event over `/v1/phone/events`. | Keep `sms.list`/`sms.send`; add `sms.threads` (`read`) and `sms.thread` (`read`, reads `Telephony.Sms` + `Telephony.Mms` parts metadata) and `SMS_RECEIVED` listener emitting `sms.received` events when SMS sync is enabled. | Slice 2 |
| 10 | `contacts` | **Partial** | `contacts.search` exists for MCP. Add `GET /v1/phone/contacts?q=…&limit=…` proxying `contacts.search` / `contacts.list` so Atrium SMS/call UIs resolve names without separate MCP setup. | Keep `contacts.search` (`read`); add `contacts.list` (`read`, paginated name + normalized phones + emails + photo_hash) with `READ_CONTACTS` check. | Slice 2 |
| 11 | `mousepad` | **Partial** | Bluetooth HID pointer/scroll/buttons work with zero Mac install. Add `POST /v1/input/pointer` (act) `{dx, dy, scroll_dx, scroll_dy, button?, action?}` in `macagent` using CoreGraphics `CGEvent` (requires Accessibility permission; reports honest error with System Settings path if denied) as a Tailscale/LAN fallback. | `Trackpad` in `RemoteScreen.kt` & `Dock.kt` drives `BluetoothHidTransport`. Add automatic or user-selectable fallback transport (`HID` vs `Agent`) when Bluetooth HID is disconnected and Mac agent is paired. | Slice 4 |
| 12 | `remotecontrol` | **Partial** | Covered by Bluetooth HID + `POST /v1/input/pointer` + `POST /v1/input/key` fallback, plus presenter/media shortcuts. | Unified Remote screen (`RemoteScreen.kt`) drives pointer, clicks, navigation shortcuts (Spaces, Mission Control, Spotlight, Screenshot). | Slice 4 |
| 13 | `remotekeyboard` | **Partial** | HID keyboard (`HidCodes.kt`) works for US-ASCII keys/chords. Add `POST /v1/input/text` & `POST /v1/input/key` (act) in `macagent` using `CGEventKeyboardSetUnicodeString` / virtual keycodes so Unicode, emojis, and dictation work seamlessly even without HID. | Add live soft-keyboard / text-composition bar on `RemoteScreen.kt` forwarding keystrokes/text to HID (ASCII/chords) or `macagent` (`POST /v1/input/text` for Unicode/dictation). | Slice 4 |
| 14 | `presenter` | **Missing** | Add `POST /v1/presenter` (act) `{action:"pointer_move"|"pointer_hide"|"next"|"prev"|"blank"|"start"|"stop", x?, y?, dx?, dy?}`. `macmenu` / `RemoteToolCore` hosts a click-through, always-on-top translucent NSWindow laser-dot overlay driven by IPC/local socket from `macagent` (falls back gracefully if `macmenu` isn't running); slide keys dispatch via `CGEvent` / HID (`Right`/`Left`/`B`/`F5`). | Add **Presenter** mode card/modal in `RemoteScreen.kt`: touch/gyroscope (`Sensor.TYPE_GYROSCOPE`) relative laser control, large Next/Prev slide buttons, Blank screen (`B`), Start/End slideshow, and calibration/sensitivity slider. | Slice 3 |
| 15 | `mpriscontrol` | **Partial** | HID media keys (play/pause, next, prev) work blindly. Add `GET /v1/media` (read: `{available, players:[{id, name, playing, title, artist, album, duration_ms, position_ms, artwork_base64?}], active_player}`) and `POST /v1/media/control` (act: `{player?, action:"play"|"pause"|"play_pause"|"next"|"prev"|"stop"|"seek", position_ms?}`) via macOS Now Playing / AppleScript adapters (Music, Spotify, Chrome/Safari/IINA where exposed) + HID fallback. | Upgrade `RemoteScreen.kt` media plate from blind transport buttons to live Now Playing card (title, artist, album art, scrub/seek bar, player switcher, transport controls). | Slice 3 |
| 16 | `mprisremote` | **Missing** | Add `GET /v1/phone/media` and `POST /v1/phone/media` (act) proxying `phone.media.state` / `phone.media.control`, plus live `media.changed` events over `/v1/phone/events` shown in Atrium `remote` panel (play/pause/next/prev/seek + title/artist). | Add `phone.media.state` (`read`) and `phone.media.control` (`act`) backed by `MediaSessionManager.getActiveSessions` (using existing `BridgeNotificationListener` component) + metadata/playback emitter on `/v1/phone/events`. | Slice 3 |
| 17 | `systemvolume` | **Partial** | `GET /v1/audio` & `POST /v1/audio` shipped (`volume_percent`, `muted`). Extend with `mute` toggle (`muted: bool`), `devices:[{id, name, uid, is_default, volume_percent, muted, supports_volume}]`, and `POST /v1/audio/device` (act) to switch default output device via CoreAudio (`AudioObjectGetPropertyData` / `AudioObjectSetPropertyData`, falling back to `SwitchAudioSource` if present). | Add mute toggle button and audio output device picker sheet on `RemoteScreen.kt` / `MacScreen.kt` using `GET /v1/audio` `devices[]`. | Slice 3 |
| 18 | `remotesystemvolume` | **Missing** | Add `GET /v1/phone/volume` and `POST /v1/phone/volume` (act) `{stream:"music"|"ring"|"notification"|"alarm"|"voice_call", percent?, muted?}` proxied over Phone Bridge + Atrium panel sliders. | Add `phone.volume.get` (`read`) and `phone.volume.set` (`act`) using `AudioManager` (`getStreamVolume`/`getStreamMaxVolume`/`setStreamVolume`/`adjustStreamVolume`), honoring DND/min-max bounds. | Slice 3 |
| 19 | `runcommand` / `remotecommands` | **Partial** | Phone → Mac: `POST /v1/exec` & custom macros on phone shipped; add `GET /v1/commands` (read: curated/named Mac commands configured in `~/.config/vitruvian-remote-agent/commands.json` + optional allow-list mode for macros) and `POST /v1/commands/run` (`{id}`). Mac → Phone: `apps.open` exists; add `GET /v1/phone/commands` & `POST /v1/phone/commands/run` (`phone.command.run`). | Add named **Commands** grid alongside Macros (discoverable from `GET /v1/commands`), and allow user-configured safe phone quick-actions (`phone.command.run`, `act` tier, e.g., toggle hotspot/flashlight/Do Not Disturb/shortcuts). | Slice 4 |
| 20 | `screensaver-inhibit` | **Missing** | Add `GET /v1/inhibit` (read: `{active, reasons:[string], since?}`) and `POST /v1/inhibit` (act: `{enabled:bool, reason?:string, ttl_seconds?:int}`) backed by a child `caffeinate -d -i -w <pid>` / `IOPMAssertionCreateWithName` (`PreventUserIdleDisplaySleep`) held inside `macagent` (automatically released on exit or TTL expiry). | Add **Keep Mac Awake** toggle in `RemoteScreen.kt` (and Quick Settings / Presenter auto-inhibit option while presenting). | Slice 3 |

### Part B — The 4 Bonus Plugins (Disabled on macOS in Upstream KDE Connect)

Upstream `kdeconnect-kde` disables these four plugins on macOS due to missing platform implementations or sandboxing constraints. Vitruvian Remote implements all four natively:

| # | Bonus Plugin (KDE Connect Equivalent) | Current Status | Mac Side (`macagent` + `macmenu`) | Android Side (`vitruvian-remote`) | Target Slice |
|---|---|---|---|---|---|
| B1 | `findthisdevice` (Find My Mac) | **Missing** | Add `POST /v1/find` (act) `{action:"start"|"stop", message?:string}`: plays an audible chime on the Mac's default output (`afplay /System/Library/Sounds/Ping.aiff` loop or `NSSound` via `macmenu` at non-muted alert level, capped at 30 s) and displays a high-visibility **Find This Mac** Atrium alert window with a Dismiss button. | Add **Find This Mac** action on `HostsScreen.kt` and `RemoteScreen.kt` (also accessible when `UNREACHABLE` prompt offers local retry or Ping/Find when reachable). | Slice 1 |
| B2 | `pausemusic` (Auto-Pause on Phone Call) | **Missing** | Subscribe to `telephony.state` from `/v1/phone/events`. When enabled (`--pause-on-call` / Atrium toggle, default **off** until opted in), if phone transitions to `ringing` or `offhook` and Mac media is playing, pause Mac playback (recording `paused_by_call=true`); optionally resume on return to `idle` if `resume_after_call` is enabled and playback wasn't manually resumed in between. | Driven automatically by the Slice 2 `telephony.state` event stream; add **Pause Mac media on call** setting in Phone Bridge / Settings. | Slice 3 |
| B3 | `lockdevice` (Bidirectional Lock) | **Partial** | Phone → Mac: HID `Cmd+Ctrl+Q` and Quick Tile shipped; add `POST /v1/power` `action:"lock"` (`osascript` / `CGSession -suspend` / `pmset displaysleepnow` fallback). Mac → Phone: add `POST /v1/phone/lock` (act) proxying `phone.lock`. | Add `phone.lock` (`act` tier) using `AccessibilityService.performGlobalAction(GLOBAL_ACTION_LOCK_SCREEN)` (API 28+, no Device Admin needed when Accessibility is granted; honest error naming Settings → Accessibility otherwise). | Slice 3 |
| B4 | `sftp`-equivalent (SAF-Scoped Phone File Browser) | **Missing** | Add `GET /v1/phone/files/roots`, `GET /v1/phone/files/list`, `GET /v1/phone/files/download`, `POST /v1/phone/files/upload`, `DELETE /v1/phone/files` (act tier, capped at 256 MiB, proxying `files.*` tools over Phone Bridge) + Atrium File Browser panel/command. | Add `files.roots` (`read`), `files.list` (`read`), `files.stat` (`read`), `files.read` (`read`, chunked/base64 or HTTP upload transfer for >1 MiB), `files.write` (`act`), `files.delete` (`outbound` or `act` — see Security model: `outbound` unless trust window open). Backed strictly by user-selected SAF `ACTION_OPEN_DOCUMENT_TREE` persisted grants (`takePersistableUriPermission`). | Slice 4 |

---

## Architecture & Wire Contracts

```
┌───────────────────────────┐            Tailscale / Safe LAN (`--lan`)            ┌────────────────────────────────┐
│   Android App             │ ◄─── HTTP + Bearer (`macagent/API.md` v1.19+) ─────► │  macagent (Rust, :7411)        │
│   vitruvian-remote        │ ─── POST /v1/phone/link (SSE calls ↓) ────────────── │  - Sampler + CoreAudio/CGEvent │
│   - Compose UI (3 post.)  │ ◄── POST /v1/phone/result (tool results ↑) ───────── │  - PhoneBridge (multi-device)  │
│   - Bluetooth HID         │ ─── POST /v1/phone/events (live phone events ↑) ──── │  - MCP /mcp/phone (loopback)   │
│   - PhoneBridgeService    │ ◄── GET  /v1/events (SSE Mac → phone events ↓) ───── │  - Share inbox (~/Downloads)   │
│   - SAF File Provider     │                                                      │  - Optional KDE Connect LAN    │
└───────────────────────────┘                                                      │    (`packages/kdeconnect-proto`)│
                                                                                   └───────────────┬────────────────┘
                                                                                                   │ Local IPC / HTTP
                                                                                                   ▼
                                                                                   ┌────────────────────────────────┐
                                                                                   │  macmenu / RemoteToolCore      │
                                                                                   │  Atrium Protocol 2 Extension   │
                                                                                   │  - Island & Settings panels    │
                                                                                   │  - Notification/Call/Share UI  │
                                                                                   │  - Laser Presenter overlay     │
                                                                                   └────────────────────────────────┘
```

### 1. `macagent/API.md` Additions (v1.19 – v1.22)

All new endpoints follow `macagent/API.md` rules: JSON responses carry `Cache-Control: no-store`, errors use `{"error":"<message>"}`, every Act endpoint requires `Authorization: Bearer <token>` (constant-time comparison) and logs `act <kind>: <summary>` without logging secrets or message bodies. Under Safe LAN Mode (`--lan` / `VITRUVIAN_REMOTE_LAN=1`), all endpoints except `/healthz`, `/pair`, and `/v1/pair` require auth from non-loopback peers.

#### 1.1 Bidirectional Real-Time Event Streams (SSE)

- **Phone → Mac push (`POST /v1/phone/events`, act tier):**
  Instead of opening a separate bidirectional WebSocket, the phone posts batched or real-time events to the already-paired agent (compatible with `PhoneBridge` multi-device keying by `device_id` via `device_id` field or `X-Device-Id` header):
  ```json
  {
    "device_id": "pixel-fold-abc123",
    "events": [
      {
        "type": "notification.posted" | "notification.removed" | "telephony.state" |
                "sms.received" | "clipboard.changed" | "battery.changed" |
                "connectivity.changed" | "media.changed",
        "timestamp": "2026-12-07T16:10:00Z",
        "payload": { }
      }
    ]
  }
  ```
  `macagent` validates event schemas, enforces size limits (max 256 KiB per batch, max 64 events/batch), updates per-device state in `PhoneBridge`, triggers ntfy/Atrium hooks/auto-pause rules, and fans updates out to Mac SSE subscribers (`GET /v1/events/mac` loopback for `macmenu`).
- **Mac → Phone push (`GET /v1/events`, act tier, `text/event-stream`):**
  Phone subscribes with `?device_id=...`. Keepalive `: keepalive` every 20 s. Emits:
  - `event: clipboard` → `{"text":"...","hash":"..."}` (only when Mac clipboard sync opt-in is active and pasteboard is not marked `ConcealedType` / `TransientType`)
  - `event: share` → `{"id":"s-1","kind":"file"|"url","name":"...","size":1234,"mime":"...","url":"..."}`
  - `event: ping` → `{"message":"...","at":"..."}`
  - `event: ring` → `{"action":"start"|"stop"}`
  - `event: media` → `{"playing":bool,"title":"...","artist":"...","album":"..."}`
  - `event: phone_update` → `{"device_id":"...","event":"..."}`

#### 1.2 Slice 1 Endpoints (Continuity)

| Method | Path | Tier | Contract |
|---|---|---|---|
| `POST` | `/v1/ping` | act | `{"message"?: string}` (≤200 chars) → `200 {"ok": true}`; posts local macOS/Atrium notification + chime. |
| `POST` | `/v1/find` | act | `{"action": "start"\|"stop", "message"?: string}` → `200 {"ok": true, "ringing": bool}`; starts/stops 30 s bounded chime + Atrium alert. |
| `POST` | `/v1/share/file` | act | Headers `X-File-Name` (required), `Content-Length` (≤ 268,435,456 bytes = 256 MiB, else `413`). Streams body to temp file in `~/Downloads/.vitruvian-tmp-*`, fsyncs, and atomically renames to sanitized unique path inside `~/Downloads`. Returns `201 {"ok": true, "path": "~/Downloads/...", "bytes": N, "sha256": "..."}`. |
| `POST` | `/v1/share/url` | act | `{"url": "https://..."\|"http://...", "title"?: string}` → validates scheme (`http`/`https` only, ≤ 2 KiB), posts notification / queues in Atrium **without** auto-executing non-HTTP schemes; returns `200 {"ok": true}`. |
| `GET` | `/v1/share/pending/{id}` | act | Streams a Mac-initiated share file (`≤ 256 MiB`) staged in memory/temp registry to the target phone when `share` event arrives. |
| `POST` | `/v1/phone/share` | act | `{"device_id"?: string, "kind": "file"\|"url"\|"text", "path"?: string, "url"?: string, "text"?: string}` → dispatches to phone via `share` event or `phone.share.receive`. |
| `POST` | `/v1/phone/ping` | act | `{"device_id"?: string, "message"?: string}` → invokes `phone.ping`. |
| `POST` | `/v1/phone/ring` | act | `{"device_id"?: string, "action": "start"\|"stop"}` → invokes `phone.ring`. |
| `POST` | `/v1/clipboard/sync` | act | `{"enabled": bool}` → enables/disables Mac clipboard change watcher (default `false`). |

#### 1.3 Slice 2 Endpoints (Comms)

| Method | Path | Tier | Contract |
|---|---|---|---|
| `GET` | `/v1/phone/notifications` | act | `{"notifications": [{key, app, package, title, text, when, can_reply, device_id}]}` (latest snapshot from `PhoneBridge` ring buffer or live `notifications.list` fallback). |
| `POST` | `/v1/phone/notifications/action` | act | `{"device_id"?: string, "key": string, "action": "dismiss"\|"reply", "text"?: string}` → invokes `notifications.dismiss` or `notifications.reply`. |
| `POST` | `/v1/phone/call-action` | act | `{"device_id"?: string, "action": "mute_ringer"\|"decline"\|"reply_sms", "number"?: string, "text"?: string}` → invokes `phone.telephony.action` or `sms.send`. |
| `GET` | `/v1/phone/sms/threads` | act | `?device_id=...&limit=30` → invokes `sms.threads` over Phone Bridge. |
| `GET` | `/v1/phone/sms/messages` | act | `?device_id=...&thread_id=...&limit=50` → invokes `sms.thread` over Phone Bridge. |
| `POST` | `/v1/phone/sms/send` | act | `{"device_id"?: string, "to": string, "text": string}` → invokes `sms.send` (respecting phone `outbound` approval/trust-window rules). |
| `GET` | `/v1/phone/contacts` | act | `?device_id=...&q=...&limit=50` → invokes `contacts.search` or `contacts.list`. |

#### 1.4 Slice 3 Endpoints (Media, Presenter, Power, Telemetry)

| Method | Path | Tier | Contract |
|---|---|---|---|
| `GET` | `/v1/media` | read | `{"available": bool, "reason": string, "active_player": string, "players": [{id, name, playing, title, artist, album, duration_ms, position_ms, can_seek}]}`. |
| `POST` | `/v1/media/control` | act | `{"player"?: string, "action": "play"\|"pause"\|"play_pause"\|"next"\|"prev"\|"stop"\|"seek", "position_ms"?: int}` → replies with refreshed `GET /v1/media` shape. |
| `GET` | `/v1/audio` | read | Extends existing `{volume_percent, muted}` with `devices: [{id, name, uid, is_default, volume_percent, muted, supports_volume}]`. |
| `POST` | `/v1/audio` | act | Extends existing `{volume_percent}` with optional `muted: bool` (if both or either provided). |
| `POST` | `/v1/audio/device` | act | `{"id": string}` → switches default macOS output device, returns refreshed `GET /v1/audio`. |
| `GET` | `/v1/phone/media` | act | `?device_id=...` → invokes `phone.media.state`. |
| `POST` | `/v1/phone/media` | act | `{"device_id"?: string, "session_id"?: string, "action": "play"\|"pause"\|"next"\|"prev"\|"stop"\|"seek", "position_ms"?: int}` → invokes `phone.media.control`. |
| `GET` | `/v1/phone/volume` | act | `?device_id=...` → invokes `phone.volume.get`. |
| `POST` | `/v1/phone/volume` | act | `{"device_id"?: string, "stream": "music"\|"ring"\|"notification"\|"alarm"\|"voice_call", "percent"?: int, "muted"?: bool}` → invokes `phone.volume.set`. |
| `POST` | `/v1/presenter` | act | `{"action": "pointer_move"\|"pointer_hide"\|"next"\|"prev"\|"blank"\|"start"\|"stop", "x"?: float, "y"?: float, "dx"?: float, "dy"?: float}` → drives Atrium laser window + slide key dispatch. |
| `GET` | `/v1/inhibit` | read | `{"active": bool, "reasons": [string], "expires_at": string\|null}`. |
| `POST` | `/v1/inhibit` | act | `{"enabled": bool, "reason"?: string, "ttl_seconds"?: int}` (max 28800 s = 8 h). |
| `POST` | `/v1/power` | act | Extends `action` enum `"sleep"\|"restart"` with `"lock"` (`CGSession -suspend` / `pmset displaysleepnow` fallback). |
| `POST` | `/v1/phone/lock` | act | `{"device_id"?: string}` → invokes `phone.lock`. |
| `GET` | `/v1/phone` | read | Extends per-device entries in `devices[]` (and top-level primary device) with `battery: {percent, charging, temperature_c?}`, `connectivity: {type, name, signal_level, metered}`, `call_state: {state, number?, name?}`. |

#### 1.5 Slice 4 Endpoints (Input Fallback, Commands, SAF Files, KDE Connect LAN)

| Method | Path | Tier | Contract |
|---|---|---|---|
| `POST` | `/v1/input/pointer` | act | `{"dx"?: float, "dy"?: float, "scroll_dx"?: float, "scroll_dy"?: float, "button"?: "left"\|"right"\|"middle", "action"?: "down"\|"up"\|"click"\|"double_click"}` → injects `CGEvent` (returns `503` with Accessibility instructions if denied). |
| `POST` | `/v1/input/text` | act | `{"text": string}` (≤ 4 KiB) → injects Unicode string via `CGEventKeyboardSetUnicodeString`. |
| `POST` | `/v1/input/key` | act | `{"key": string, "modifiers"?: ["cmd"\|"ctrl"\|"alt"\|"shift"]}` → maps named key + modifiers to `CGEvent`. |
| `GET` | `/v1/commands` | read | `{"commands": [{id, name, description}], "allowlist_only": bool}` from `~/.config/vitruvian-remote-agent/commands.json`. |
| `POST` | `/v1/commands/run` | act | `{"id": string}` → executes configured command via `/v1/exec` machinery. |
| `GET` | `/v1/phone/files/roots` | act | `?device_id=...` → invokes `files.roots`. |
| `GET` | `/v1/phone/files/list` | act | `?device_id=...&root_id=...&path=...` → invokes `files.list`. |
| `GET` | `/v1/phone/files/download` | act | `?device_id=...&root_id=...&path=...` → streams file (`≤ 256 MiB`) via chunked `files.read`. |
| `POST` | `/v1/phone/files/upload` | act | `?device_id=...&root_id=...&path=...` (≤ 256 MiB) → writes via `files.write`. |
| `DELETE` | `/v1/phone/files` | act | `?device_id=...&root_id=...&path=...` → deletes via `files.delete`. |
| `GET` | `/v1/kdeconnect/peers` | act | Lists discovered/paired LAN peers (`device_id`, `name`, `type`, `state`, `verification_key`, `trusted`). Returns `{enabled: false, reason: "opt-in with VITRUVIAN_REMOTE_KDECONNECT_LAN=1"}` when disabled. |
| `POST` | `/v1/kdeconnect/pair` | act | `{"device_id": string, "action": "request"\|"accept"\|"reject"\|"unpair"}` → advances `packages/kdeconnect-protocol` pairing state machine. |

---

### 2. Android Phone Bridge Tools & Permissions

All new Phone Bridge tools live in `apps/mobile/vitruvian-remote/src/main/kotlin/dev/vitruvian/remote/bridge/` and must be registered in `ToolRegistry` (`Tools.kt`), obey `BridgePolicy.decide`, emit bounded audit entries (`BridgeAuditEntry`, arguments ≤40 chars, summary ≤80 chars), and append the untrusted-input warning sentence on every read/input-bearing tool.

| Tool Name | Tier | Android Permission / Grant Required | Behavior & Return Shape | Slice |
|---|---|---|---|---|
| `phone.ping` | `read` | `POST_NOTIFICATIONS` (optional; returns status even if muted) | Shows notification with `message` and triggers short vibration; returns `{ok: true}`. | 1 |
| `phone.ring` | `act` | None (`POST_NOTIFICATIONS` recommended for full-screen intent) | Starts/stops `RingActivity` + looping `RingtoneManager(TYPE_ALARM)` at overridden alarm stream (60 s auto-timeout); returns `{ringing: bool}`. | 1 |
| `phone.share.receive` | `act` | None (writes to `MediaStore.Downloads`) | Downloads staged file from `macagent` (`/v1/share/pending/{id}`, ≤256 MiB) or saves URL notification; never auto-launches APK/executable; returns `{saved_uri, name, bytes}`. | 1 |
| `phone.clipboard.push` | `act` | Foreground-only (`ClipboardManager`) | Reads current phone clipboard if app is foreground/focused (honest error if backgrounded on Android 10+) and returns `{text}` / pushes event. | 1 |
| `phone.telephony.action` | `act` (mute) / `outbound` (decline/reply) | `READ_PHONE_STATE` (+ `ANSWER_PHONE_CALLS` if declining on API 28+, or `SEND_SMS` for `reply_sms`) | Silences ringer (`AudioManager` / `TelecomManager.silenceRinger`), ends call if permitted, or delegates to `sms.send`. | 2 |
| `sms.threads` | `read` | `READ_SMS` + `READ_CONTACTS` (optional enrichment) | Queries `Telephony.Sms.Conversations` / `MmsSms` newest threads (`thread_id`, `snippet`, `address`, `contact_name?`, `date`, `unread_count`). | 2 |
| `sms.thread` | `read` | `READ_SMS` | Queries messages in `thread_id` (paginated `limit`, `before_ms`; includes MMS part metadata `mime`, `size` without inline binary blobs). | 2 |
| `contacts.list` | `read` | `READ_CONTACTS` | Paginated `ContactsContract.Contacts` (`id`, `name`, `numbers`, `emails`). | 2 |
| `phone.media.state` | `read` | Notification access (`BridgeNotificationListener`) | Queries `MediaSessionManager.getActiveSessions(ComponentName(..., BridgeNotificationListener))`; returns active sessions, metadata, playback state, position. | 3 |
| `phone.media.control` | `act` | Notification access | Dispatches `MediaController.TransportControls` (`play`, `pause`, `skipToNext`, `skipToPrevious`, `stop`, `seekTo`). | 3 |
| `phone.volume.get` | `read` | None | Reads `AudioManager` stream volumes (`music`, `ring`, `notification`, `alarm`, `voice_call`) with `percent`, `raw`, `max`, `muted`. | 3 |
| `phone.volume.set` | `act` | None (`ACCESS_NOTIFICATION_POLICY` only if unmuting ringer out of DND) | Sets stream volume / mute within `[0, max]` bounds; returns refreshed stream state. | 3 |
| `phone.lock` | `act` | Accessibility Service (`BridgeAccessibilityService`) | Calls `performGlobalAction(GLOBAL_ACTION_LOCK_SCREEN)` (API 28+); returns honest Settings prompt if Accessibility is off. | 3 |
| `phone.command.run` | `act` | Varies per user-defined action | Runs only user-configured allow-listed phone shortcuts (e.g., flashlight toggle via `CameraManager.setTorchMode`, DND toggle, open app/shortcut). Never arbitrary shell execution. | 4 |
| `files.roots` | `read` | SAF `ACTION_OPEN_DOCUMENT_TREE` persisted grant | Lists user-granted SAF tree roots (`root_id`, `display_name`, `tree_uri_hash`, `writable`). | 4 |
| `files.list` | `read` | SAF persisted grant | Lists entries under `(root_id, rel_path)` (`name`, `is_dir`, `size`, `mime`, `modified_ms`); rejects `..` and escapes. | 4 |
| `files.stat` | `read` | SAF persisted grant | Returns single entry metadata under `(root_id, rel_path)`. | 4 |
| `files.read` | `read` | SAF persisted grant | Reads chunk `(offset, length ≤ 1 MiB)` base64-encoded for streaming by `macagent` up to 256 MiB total. | 4 |
| `files.write` | `act` | SAF persisted grant | Writes chunk/file into `(root_id, rel_path)` (total ≤ 256 MiB, atomic/clean failure, sanitized filename). | 4 |
| `files.delete` | `outbound` | SAF persisted grant | Deletes entry under `(root_id, rel_path)` (destructive → `outbound` tier so user explicitly approves unless trust window is open). | 4 |

**Manifest & UI synchronization (`apps/mobile/vitruvian-remote/`):**
- `AndroidManifest.xml`: add `READ_PHONE_STATE` (with clear rationale comment matching existing manifest style; never requested at startup), `ANSWER_PHONE_CALLS` (optional for call decline, granted on Phone Bridge screen), and `<activity>` / `<intent-filter>` for `ACTION_SEND` & `ACTION_SEND_MULTIPLE` (`*/*` and `text/plain`) so users can share files/links from any Android app directly to a paired Mac.
- `PhoneBridgeScreen.kt`: add Permission rows with **Grant** buttons for `Phone state (telephony)`, `Media sessions` (links to Notification access), and **Shared Phone Folders (SAF)** (`ACTION_OPEN_DOCUMENT_TREE` picker + Revoke button per root).
- **House rules:** Every new Kotlin UI component uses `//packages/design-system/android` tokens (`Space`, `Vitruvian`, `VitruvianType`, `Plate`, `VButton`, `VSwitch`), passes all 3 foldable postures (`Folded`, `Unfolded`, `Tabletop`), keeps `BUILD` manually updated (`# gazelle:ignore`), and updates `AppInfo.openSourceLicenses` + `AppInfoTest` if any `@maven` dependency changes (none expected).

---

### 3. `macmenu / RemoteToolCore` Protocol 2 Atrium Panels

`apps/mobile/vitruvian-remote/macmenu/` already implements a Protocol 2 Atrium extension (`vitruvian-tool.json`, `RemoteToolController.swift`, `Pages.swift`). Parity adds the following Atrium surfaces while keeping the existing **General**, **Pairing & Bridge**, **Notifications**, and **Integrations** settings sections clean:

1. **`vitruvian-tool.json` additions:**
   - Commands (`surfaces: ["commandBar"]`):
     - `ringPhone` ("Ring Paired Phone")
     - `shareFileToPhone` ("Send File to Paired Phone…")
     - `toggleKeepAwake` ("Keep Mac Awake (Inhibit Sleep)")
     - `toggleClipboardSync` ("Turn Clipboard Sync on or off")
   - Uses (`uses`): keep `notify`, `clipboard.write`, `open`; no new privilege escalation.
2. **`RemotePages` (`Pages.swift`) island & panel additions:**
   - **Island status mark & expanded `remote` panel:**
     - Phone telemetry badges: live phone battery %, network type, active incoming/ongoing call banner (with **Silence** / **Dismiss** / **Quick SMS** buttons), and latest mirrored phone notifications (with **Reply** inline text field + **Dismiss** button).
     - Quick-action strip: **Ping Phone**, **Ring Phone**, **Send File…**, **Keep Awake** toggle, **Clipboard Sync** toggle, **Phone Media** mini-controls (when phone media is playing).
     - **KDE Connect LAN** section (visible only when `VITRUVIAN_REMOTE_KDECONNECT_LAN=1` or `--kdeconnect-lan` is toggled on in Settings → Integrations): lists discovered LAN peers, shows the **8-chunk SHA-256 verification key** for pending pairing requests, and provides **Accept** / **Reject** / **Unpair** buttons.
   - **Settings (`settings` panel):**
     - **Integrations** gains: `Clipboard Sync` toggle, `Auto-pause Mac media on incoming call` toggle, `KDE Connect LAN Interop (opt-in)` toggle, and `Mac Commands config` path (`~/.config/vitruvian-remote-agent/commands.json`).
   - **Laser Presenter Overlay (`PresenterOverlayWindow` in `macmenu` / `RemoteToolCore`):**
     - Translucent, borderless, non-activating, `ignoresMouseEvents = true`, `level = .screenSaver` `NSWindow` rendering a smooth high-contrast red/Vitruvian-accent laser dot (`x, y` normalized `[0.0, 1.0]` across the active display) driven by `macagent` local IPC, fading out automatically after 2 s of inactivity or on `pointer_hide` / `stop`.
   - **Phone File Browser panel (`phoneFiles` or expandable sub-view in `remote` panel, Slice 4):**
     - Browse SAF roots exposed by the connected phone, download to `~/Downloads`, upload a Mac file, or delete (triggers phone `outbound` approval).

---

### 4. Slice 5: `//packages/kdeconnect-protocol` Clean-Room MIT Rust Crate

Located at `packages/kdeconnect-protocol/` per [`packages/README.md`](../../../packages/README.md) and [`2026-11-20-shared-packages-convention.md`](./2026-11-20-shared-packages-convention.md).

#### 4.1 Package Hygiene & Dependencies
- Files: `README.md`, `catalog-info.yaml` (`spec.type: library`), `LICENSE` (MIT), `BUILD` (`rust_library` + `rust_test`), `Cargo.toml` (workspace member if needed or pure `@crates` Bazel aliases), and entry in `packages/README.md` via `bazel run //tools/packages-index -- --write`.
- **Zero GPL/KDE code:** authored purely from public protocol wire behavior.
- **Zero new external crates:** reuse crates already locked in `Cargo.lock` (`rustls`, `ring`, `serde`, `serde_json`, `base64`, `uuid`). Self-signed ECDSA P-256 X.509 v3 DER certificates and SPKI SHA-256 parsing are generated directly with `ring` to avoid adding `rcgen`/`x509-parser` or expanding OSV surface.

#### 4.2 Module Architecture (`packages/kdeconnect-protocol/src/`)
1. **`packet.rs` — `NetworkPacket` v7/v8 JSON-line codec:**
   - Wire frame: single UTF-8 JSON object terminated by `\n` (`id`: u64/i64 millis, `type`: string, `body`: JSON object, optional `payloadSize`: i64, optional `payloadTransferInfo`: `{port: u16}`).
   - Strict input bounds: max packet line 1 MiB, max `payloadSize` 256 MiB (`268_435_456` bytes), rejects negative/overflow payload sizes and malformed `type` strings.
   - Typed builders & parsers for all KDE Connect v7/v8 packet types: `kdeconnect.identity`, `kdeconnect.pair`, `kdeconnect.ping`, `kdeconnect.battery`, `kdeconnect.connectivity_report`, `kdeconnect.clipboard`, `kdeconnect.clipboard.connect`, `kdeconnect.share.request`, `kdeconnect.notification`, `kdeconnect.notification.request`, `kdeconnect.notification.action`, `kdeconnect.notification.reply`, `kdeconnect.findmyphone.request`, `kdeconnect.telephony`, `kdeconnect.sms.*`, `kdeconnect.contacts.*`, `kdeconnect.mpris`, `kdeconnect.mpris.request`, `kdeconnect.systemvolume`, `kdeconnect.systemvolume.request`, `kdeconnect.mousepad.request`, `kdeconnect.mousepad.keyboardstate`, `kdeconnect.presenter`, `kdeconnect.runcommand`, `kdeconnect.runcommand.request`, `kdeconnect.lock`, `kdeconnect.lock.request`, `kdeconnect.sftp`, `kdeconnect.sftp.request`.
2. **`identity.rs` — UDP 1716 discovery & Identity negotiation:**
   - UDP port `1716` broadcast/multicast/unicast datagram serialization (`kdeconnect.identity` with `deviceId`, `deviceName`, `deviceType`, `protocolVersion` = `8` with v7 fallback, `tcpPort` in `1716..=1764`, `incomingCapabilities`, `outgoingCapabilities`).
   - Strict capability string sanitization and rate-limited peer table.
3. **`tls.rs` — Mutual-auth TLS & v8 Verification Key:**
   - Generates/persists ECDSA P-256 identity keypair + self-signed X.509 v3 DER cert with `deviceId` in CN & SAN DNSName (`ring`).
   - `rustls` mutual-auth client & server configs (TLS 1.2/1.3) using a custom `ServerCertVerifier` / `ClientCertVerifier` enforcing TOFU + persistent trusted-certificate store.
   - **KDE Connect v8 pairing verification key:** `SHA-256` over the lexicographically sorted pair of peer & local SubjectPublicKeyInfo (or DER certificate) bytes, formatted as 8 uppercase hex chunks (or 4-byte/8-char chunks per v8 spec) so Mac and Linux/Android peers display the exact matching verification code during pairing.
4. **`pair.rs` — Explicit Pairing State Machine:**
   - States: `Unpaired`, `RequestedByUs`, `RequestedByPeer`, `Paired`.
   - Enforces explicit user confirmation (`accept` / `reject`), 30 s pairing request timeout, automatic transition to `Unpaired` on TLS cert mismatch (never silently re-trusts a changed cert), and persistent atomic `0600` trusted peer store.
5. **`transfer.rs` — TCP Payload Upload/Download:**
   - Connects to / listens on `payloadTransferInfo.port` over TLS (`rustls`), enforces strict `256 MiB` (`268_435_456` bytes) cap, 30 s idle / connect timeouts, exact `payloadSize` byte verification, and path-traversal filename sanitization (strips directory components, rejects `.` / `..` / NUL / control chars).

---

## Security & Privacy Model

| Surface | Threat | Control |
|---|---|---|
| **Tailscale / Safe LAN HTTP (`macagent`)** | Unauthorized control or data exfiltration from LAN/tailnet peers | Read endpoints remain tailnet-scoped by default; under `--lan` / `VITRUVIAN_REMOTE_LAN=1`, **every** endpoint except `/healthz`, `/pair`, and `/v1/pair` requires `Authorization: Bearer <token>` (constant-time compare). All Act endpoints always require the pairing bearer token. |
| **KDE Connect LAN Interop (`packages/kdeconnect-protocol`)** | Unintended LAN exposure or MITM on shared Wi-Fi | **Opt-in gate:** disabled by default (`VITRUVIAN_REMOTE_KDECONNECT_LAN=1` or explicit `--kdeconnect-lan` flag required). **Explicit pairing:** 6-digit / 8-hex-chunk v8 verification code + user confirmation required before accepting any non-identity packet. **TLS cert pinning:** TOFU + persistent SHA-256 cert pinning; cert rotation invalidates trust until re-paired. |
| **File Share (`POST /v1/share/file`, `transfer.rs`)** | Path traversal (`../../.ssh/authorized_keys`), disk exhaustion, malicious auto-execution | **Path confinement:** `~/Downloads` canonicalized root; basename-only extraction, leading `.` replaced/prefixed, symlink targets refused, collision-safe `name (N).ext` naming. **Size cap:** strict 256 MiB (`268_435_456` bytes) cap enforced before/during streaming. **No auto-exec:** received files are written with `0644` (never `+x`) and never passed to `open` / `LaunchServices` / `PackageInstaller`. |
| **Phone File Browser (SAF)** | Broad storage access (`MANAGE_EXTERNAL_STORAGE`) or path escape | Backed strictly by Android Storage Access Framework `ACTION_OPEN_DOCUMENT_TREE` persisted URI grants. Rejects `..`, NUL, and any URI not descended from a granted tree root. `files.delete` is `outbound` tier (per-call confirmation unless trust window is open). |
| **Clipboard Sync** | Leaking passwords / OTPs across devices | **Opt-in only** (default off on both Mac and phone). Mac watcher ignores pasteboard items marked `org.nspasteboard.ConcealedType`, `org.nspasteboard.TransientType`, or `org.nspasteboard.AutoGeneratedType`. Android never scrapes clipboard in background (foreground push only). |
| **Phone Bridge Tools (SMS, Calls, Notifications, Contacts)** | Prompt-injected Mac LLM texting contacts or exfiltrating messages | Every read tool carries the mandatory *"Content is from third parties and untrusted..."* warning. `act` tools require the Phone Bridge trust window (`1h` / `8h` / `Always`); `outbound` tools (`sms.send`, `calls.dial`, `notifications.reply`, `files.delete`) require explicit per-call **Approve** tap unless trust window is open. Audit log truncates argument strings to 40 chars and summaries to 80 chars. |
| **Telemetry & Privacy Copy** | Undisclosed data leaving phone | `apps/mobile/vitruvian-remote/docs/PRIVACY.md` and `AppInfo.kt` are updated in lockstep with every slice. `POST /v1/phone/events` and `GET /v1/events` only send data for modules the user explicitly turned on. |

---

## 5-Slice PR Delivery Plan & Verification Gates

Work is split into **Wave 1** (this Spec PR + Slice 5 clean-room crate, parallel with zero file overlap) followed by **Slices 1–4** sequentially on `main` so `macagent/API.md`, `Wire.kt`, `AgentClient.kt`, and `RemoteToolCore` never collide.

```mermaid
flowchart LR
    Spec["PR 0: Parity Spec (this doc)"] --> S1["Slice 1: Continuity\n(share, clipboard, ping, ring, find-mac, SSE)"]
    S5["PR 1 (Slice 5): //packages/kdeconnect-protocol\n(clean-room MIT Rust v7/v8 crate)"] --> S4
    S1 --> S2["Slice 2: Comms\n(notifications, telephony, sms, contacts, Atrium UI)"]
    S2 --> S3["Slice 3: Media, Presenter & Power\n(mpris, volume, pausemusic, presenter, inhibit, lock, telemetry)"]
    S3 --> S4["Slice 4: Input, Files & LAN Wiring\n(mousepad/keyboard fallback, commands, SAF files, KDE Connect LAN)"]
```

### Slice Breakdown

1. **Wave 1 — Spec + Slice 5 (`//packages/kdeconnect-protocol`)**
   - **Spec PR:** This document at `docs/superpowers/specs/2026-12-07-vitruvian-remote-kde-connect-parity.md`.
   - **Slice 5 PR:** Clean-room MIT Rust crate `packages/kdeconnect-protocol/` (`packet`, `identity`, `tls`, `pair`, `transfer`) + `packages/README.md` index update + loopback TLS pairing & packet round-trip tests.
2. **Slice 1 — Continuity (`clipboard`, `share`, `ping`, `findmyphone`, `findthisdevice`, SSE bus)**
   - `macagent`: `GET /v1/events`, `POST /v1/phone/events`, `POST /v1/share/file` (256 MiB cap, `~/Downloads` safe writer), `POST /v1/share/url`, `GET /v1/share/pending/{id}`, `POST /v1/phone/share`, `POST /v1/ping`, `POST /v1/phone/ping`, `POST /v1/find`, `POST /v1/phone/ring`, `POST /v1/clipboard/sync` (opt-in pasteboard watcher).
   - Android: `ShareReceiverActivity` (`ACTION_SEND`/`ACTION_SEND_MULTIPLE`), `RingActivity` + alarm audio override, `phone.ping`, `phone.ring`, `phone.share.receive`, `phone.clipboard.push`, **Find This Mac** & **Ping Mac** buttons, SSE subscriber, opt-in Clipboard Sync toggle.
   - `macmenu`: **Ring Phone**, **Send File…**, **Clipboard Sync** toggle, **Find This Mac** alert window.
3. **Slice 2 — Comms (`notifications`, `telephony`, `sms`, `contacts`)**
   - `macagent`: `GET /v1/phone/notifications`, `POST /v1/phone/notifications/action`, `POST /v1/phone/call-action`, `GET /v1/phone/sms/threads`, `GET /v1/phone/sms/messages`, `POST /v1/phone/sms/send`, `GET /v1/phone/contacts`.
   - Android: `TelephonyCallback` (`READ_PHONE_STATE`) + `phone.telephony.action`, `sms.threads`, `sms.thread`, `SMS_RECEIVED` event emitter, `contacts.list`, live notification mirror toggle in `BridgeNotificationListener`.
   - `macmenu`: Atrium incoming call banner (silence/decline/quick-SMS), live notification list with inline reply & dismiss, SMS quick-reply drawer.
4. **Slice 3 — Media, Presenter, Power & Telemetry (`mpriscontrol`, `mprisremote`, `pausemusic`, `systemvolume`, `remotesystemvolume`, `presenter`, `screensaver-inhibit`, `lockdevice`, `battery`, `connectivity-report`)**
   - `macagent`: `GET /v1/media`, `POST /v1/media/control`, CoreAudio output device switching (`/v1/audio` + `/v1/audio/device`), `GET/POST /v1/phone/media`, `GET/POST /v1/phone/volume`, `POST /v1/presenter`, `GET/POST /v1/inhibit` (`caffeinate`), `POST /v1/power` `lock`, `POST /v1/phone/lock`, auto-pause-on-call subscriber, live phone battery & connectivity in `GET /v1/phone`.
   - Android: `phone.media.state`, `phone.media.control`, `phone.volume.get`, `phone.volume.set`, `phone.lock` (`AccessibilityService`), Now Playing rich card, audio device picker, stream volume sliders, **Presenter** mode (touch/gyro laser + slide controls), **Keep Mac Awake** toggle, **Pause Mac media on call** toggle.
   - `macmenu`: `PresenterOverlayWindow` translucent laser dot, Phone Media mini-controls, Keep Awake toggle, phone battery/signal status badges.
5. **Slice 4 — Input, Files & KDE Connect LAN Wiring (`mousepad`, `remotecontrol`, `remotekeyboard`, `runcommand`, SAF File Browser, `packages/kdeconnect-protocol` integration)**
   - `macagent`: `POST /v1/input/pointer`, `POST /v1/input/text`, `POST /v1/input/key` (`CGEvent` fallback), `GET /v1/commands`, `POST /v1/commands/run`, `/v1/phone/files/*` HTTP proxy, and `kdeconnect_lan` service wiring `//packages/kdeconnect-protocol` behind `VITRUVIAN_REMOTE_KDECONNECT_LAN=1` (`GET /v1/kdeconnect/peers`, `POST /v1/kdeconnect/pair`).
   - Android: Agent fallback input transport when Bluetooth HID is disconnected, Unicode/dictation live keyboard bar, named Commands grid + `phone.command.run`, SAF `ACTION_OPEN_DOCUMENT_TREE` picker + `files.{roots,list,stat,read,write,delete}`.
   - `macmenu`: Atrium Phone File Browser & KDE Connect LAN peer pairing UI (showing 8-chunk verification key + Accept/Reject/Unpair).

### Verification Gates (Mandatory on Every Slice PR)

Every PR must run and pass before review/enqueue:
1. **Rust tests:** `bazel test //packages/kdeconnect-protocol/...` (Wave 1 & Slice 4) and `bazel test //apps/mobile/vitruvian-remote/macagent/...` (including path-traversal, 256 MiB cap, bearer-auth, and `AgentClient.kt` contract-parity tests).
2. **Kotlin JVM tests:** `bazel test //apps/mobile/vitruvian-remote:...` (including `bridge_policy_test`, `wire_test`, `derive_test`, `format_test`, `app_info_test`) + `bazel build //apps/mobile/vitruvian-remote:app` when `ANDROID_HOME` is configured.
3. **macOS Atrium & Menu Bar tests:** `bazel test --config=macos-app //apps/mobile/vitruvian-remote/macmenu/...` and `bazel build --config=macos-app //apps/mobile/vitruvian-remote/macmenu:VitruvianRemote`.
4. **Docs, Tokens & Repo Hygiene:**
   - `bazel run //tools/techdocs:check` (whenever `apps/mobile/vitruvian-remote/docs/` or `mkdocs.yml` changes)
   - `bazel run //tools/packages-index -- --check` (when `packages/` changes)
   - `bazel run //tools/license:check` and `bazel run //tools/license:verify`
   - `bazel run //tools/dupcheck -- --diff origin/main...HEAD --strict`
   - `bazel run //:tidy`
   - `bazel run //tools/secret-scan -- --range origin/main..HEAD`
5. **Foldable & Design-System Compliance (Android UI slices):** zero hardcoded `Color(...)`, `.dp`, or off-ramp font sizes; verified across Folded, Unfolded, and Tabletop postures; `macagent/API.md` + `docs/phone-bridge.md` + `docs/PRIVACY.md` updated in the same PR.
