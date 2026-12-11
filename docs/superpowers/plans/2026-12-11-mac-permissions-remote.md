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

# Mac permissions for Vitruvian Remote Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remote's developer install (menu app + launchd agent) gets an up-front permissions window: the agent becomes `Vitruvian Remote Agent.app`, reports its own permissions at `GET /v1/permissions`, and the menu app shows them with the shared package.

**Architecture:** A small Rust crate in `packages/macos-permissions/rust` computes a `HelperPermissionReport` for the calling process without prompting. The agent serves it to loopback callers. The installer wraps the agent binary in an app bundle under Application Support and points launchd inside it. The menu app uses `HelperStatusSource` (fetching `http://127.0.0.1:7411/v1/permissions`) and the drag-in rows.

**Tech Stack:** Rust (std only + `libc` if already in the lockfile), Bazel `rules_rust`, Swift 6 menu app, the `MacPermissions` package.

**Spec:** `docs/superpowers/specs/2026-12-11-mac-permissions-onboarding-design.md` ("Remote's agent becomes an app bundle", "Rust helpers").

## Global Constraints

- Starts after the package PR lands. One PR for the crate + agent endpoint + bundle installer, one for the menu app — or one PR if small.
- If the vrelay session has landed equivalent Rust code by then, the crate takes that code (move, don't fork). Check `packages/macos-permissions/rust` and `apps/suites/vitruvian-relay/connector` on `main` first, and never edit the vrelay folder.
- JSON wire format, exactly the Swift side's: `{"services":[{"service":"<MacPermission raw value>","status":"granted|denied|not_determined|unknown"}],"responsible_path":"<path or omitted>"}`.
- Preflight mapping 0/1/2/other → granted/denied/not_determined/unknown; `TCCAccessPreflight` only for `full_disk_access`.
- Agent checks: `full_disk_access` (preflight), `screen_recording` (`CGPreflightScreenCaptureAccess`), `accessibility` (`AXIsProcessTrusted`), `automation` for `com.apple.systemevents` (`AEDeterminePermissionToAutomateTarget`, ask = false; target not running → unknown), `local_network` → `unknown`. Nothing prompts.
- `/v1/permissions` answers only loopback callers (403 otherwise), GET only, no token.
- Bundle: `~/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app`, bundle ID `com.vitruviansoftware.remote.agent`, `LSUIElement` true, executable `Contents/MacOS/vitruvian-remote-agent`, Remote's icon, usage strings for Apple Events, Local Network (and the Rex-style child strings, since `/v1/exec` runs arbitrary programs). launchd `ProgramArguments[0]` points inside the bundle; `~/.local/bin/vitruvian-remote-agent` becomes a symlink to it. Signed with the installer's existing `SIGN_ID`.
- The agent copy inside Atrium's tool folder stays a bare binary (Atrium is responsible there).

## Review Focus

1. **Agent down**: menu rows read "can't check — the helper isn't running", never green.
2. **Upgrade from a bare-binary install**: existing plist and binary get replaced by the bundle; old grants were keyed to the bare binary, so rows read not granted and the window shows again (new requirement IDs). Expect: installer migrates cleanly and the README says to grant once more.
3. **A LAN caller hits `/v1/permissions`**: 403.
4. **Claude permission hook path**: `~/.claude/settings.json` hook still invokes `vitruvian-remote-agent permission-hook` via the symlink.
5. **paths_match_installer_test**: the menu app's idea of where the agent lives matches the installer.

### Task 1: Rust crate `macos_permissions`

- Files: `packages/macos-permissions/rust/{BUILD,Cargo.toml if the repo's crates need one,src/lib.rs}`; README section; `catalog-info.yaml` gains tag `rust` and the second target.
- Produces: `pub enum Status { Granted, Denied, NotDetermined, Unknown }` (serde-free `as_str()` → wire strings); `pub fn preflight(service: &str) -> Status`; `pub fn responsible_path() -> Option<String>`; `pub fn screen_recording() -> Status`; `pub fn accessibility() -> Status`; `pub fn automation(bundle_id: &str) -> Status`; `pub struct Report { pub entries: Vec<(String, Status)>, pub responsible_path: Option<String> }` with `pub fn to_json(&self) -> String`.
- Tests: mapping 0/1/2/7; `to_json` exact string for a two-entry report with and without `responsible_path` (escape quotes and backslashes in the path); `preflight("kTCCServiceBogusForTest") != Granted`.

### Task 2: Agent endpoint and bundle installer

- Files: `apps/mobile/vitruvian-remote/macagent/rs/src/server.rs` (route `/v1/permissions`), new `rs/src/permissions.rs`, `macagent/BUILD` (dep on the crate), `macagent/scripts/src/lib.rs` + `install_main.rs` (bundle layout, plist, symlink, signing), `macagent/Resources/AgentInfo.plist` (new), `macagent/README.md`, `macagent/API.md`.
- Tests: route returns 200 + JSON with the five services for a loopback test request and 403 for `192.168.1.50:4444`; installer unit tests for the new paths (`installer_paths_match_contract` updated), plist renders the in-bundle program path, symlink created.

### Task 3: Menu app permissions window

- Files: `apps/mobile/vitruvian-remote/macmenu/Sources/RemoteMenuCore/RemotePermissions.swift` (requirements: helper-origin `screenRecording`, `accessibility`, `fullDiskAccess` (optional), `automation` [System Events], `localNetwork` (optional), each with `origin: .helper(appURL: <bundle URL>)`), `Sources/RemoteMenu/App.swift` ("Permissions…" menu item; first-run `presentIfNeeded`), `AgentClient.swift` (fetch `/v1/permissions` → `HelperPermissionReport`), `Resources/Info.plist` (child-mode usage strings), `BUILD`, `README.md`, `Tests/` (requirements test; decode of a canned agent response).
- Run: install the dev build, open the menu app, see the window, agent rows live; screenshot.
