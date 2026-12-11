---
status: approved
date: 2026-12-11
approved_by: James ("Yes, build the setup window that way. I really like their approach.")
---

# vrelay setup window (Rex-style permissions onboarding)

## Why

On 2026-12-11 James ran `vrelay permissions` in a terminal. Within a few seconds, System Settings, a Finder
window and macOS's AppleScript dialog all popped up together. He clicked the AppleScript dialog without
noticing it ("I'm not sure… I didn't get a dialogue like the one that Rex presented which was very
professional and polished"). Rex shows its own branded setup window: one row per permission, a plain
reason, a live status pill, and one button per row. It asks macOS for a single thing only when you click
that row. James wants vrelay to work the same way, built on the shared permissions step another session
made for every Vitruvian Mac app (PR #6394, Swift package `MacPermissions`).

## Goals

- A window titled for Vitruvian Desktop Relay that lists what vrelay can be allowed to reach on this Mac,
  with each row's live state, and one click per row to set it up.
- At most one macOS dialog or System Settings pane in front of the person at a time, and only after a click.
- The window shows vrelay's real state: the agent's own permissions, read fresh by the agent (PR #6397).
- Reuse `MacPermissions` views and model unchanged, apart from one small additive hook (below).
- Open the window wherever the person would otherwise get the terminal questions on a Mac with a screen.

## Non-goals

- No menu bar app, no sign-in in the window, no editing of `rules.toml` from it.
- No change to what the agent asks or how (PR #6397's request file and SIGHUP stay the only path).
- No window over SSH or without a logged-in screen: the terminal flow (`vrelay permissions --terminal`) stays.

## Anti-goals (a failure even if it "works")

- The window asking macOS itself. macOS would charge the grant to the setup app, not to the agent, so the
  agent would still be refused while the window shows a granted state.
- More than one dialog or pane at a time, or anything appearing without a click.
- A row reading "allowed" from a stale reading.

## Approaches considered

| | Approach | Trade-off |
|---|---|---|
| **A (chosen)** | A small Swift app nested in the vrelay app (`Contents/Helpers/`), built from `MacPermissions`, reading and asking through the agent | Reuses #6394 as is; the agent stays the only identity macOS charges; adds a Swift build to vrelay's packaging |
| B | The Rust agent hosts its own UI (a webview or Tauri) | New heavy dependencies, no reuse of #6394, our own UI to keep consistent by hand |
| C | Make the app's main executable a Swift app and the Rust agent a helper inside it | Changes the code identity macOS just granted (Desktop, Documents, Downloads, AppleScript), so everyone is asked again; a large packaging change |

## Design

### Where it runs

`Vitruvian Desktop Relay.app/Contents/Helpers/Vitruvian Desktop Relay Setup.app`, a regular (Dock-visible
while open) SwiftUI app, bundle id `dev.vitruvian.vrelay.setup`, with the same icon. It quits when its window
closes or Done is clicked. It never asks macOS for a permission itself and needs none of its own.

### Rows

Built with `PermissionRequirement`, ids `vrelay.<key>`, origin `.helper(appURL: <the outer vrelay .app>)`,
so the draggable icon drags the agent's app, never the setup app:

| Row (`MacPermission`) | vrelay key | Optional | Reason (copy) |
|---|---|---|---|
| desktop_folder | desktop | no | So AI apps can read and save files on your Desktop. |
| documents_folder | documents | no | So AI apps can read and save files in Documents. |
| downloads_folder | downloads | no | So AI apps can read and save files in Downloads. |
| automation (target `com.apple.systemevents`) | applescript | yes | Lets AI apps control other apps with AppleScript. |
| accessibility | accessibility | yes | Lets AI apps press keys and click for you. This also lets them read what apps show. |
| screen_recording | screen_recording | yes | Lets AI apps see your screen. |
| full_disk_access | full_disk_access | yes | Reaches everything, including Mail, Messages and other apps' data. Most people should leave this off. |

### Reading the state

`HelperStatusSource(fetch:)` runs `<vrelay> permissions --report`. That new hidden mode nudges the agent with
PR #6397's permissions-only read-again signal (not SIGHUP, which also reloads the rules), so the agent reads
again in a fresh child. Without waiting for that read, it prints the agent's
latest report from `status.json` in the `HelperPermissionReport` shape `MacPermissions` decodes:
`{"services":[{"service":"desktop_folder","status":"granted"},…],"responsible_path":"…"}`. The translation
from vrelay's keys and states (`allowed→granted`, `not_allowed→denied`, `not_asked→not_determined`,
`unknown→unknown`) lives in Rust, as Remote's does. It exits non-zero if the agent is not running (the row
then says the helper isn't running). The center polls every 2 s while the window is open, so each poll's
nudge feeds the next poll.

### Asking

Folder and AppleScript dialogs can only be raised by the agent: macOS charges the responsible process, and
Files & Folders and Automation have no "+" in System Settings. So a click must reach the agent.

- **Package hook (additive, in `MacPermissions`):** `PermissionAsker` gains
  `func askHelper(_ requirement: PermissionRequirement) async -> Bool`, with a default implementation that
  returns `false`. For a `.helper` row, `PermissionCenter.request` calls it first. On `true` it refreshes the
  row; on `false` it opens Settings exactly as today. Remote and the other apps are unchanged.
- **`VrelayAsker`** (in the setup app): `askHelper` runs `<vrelay> permissions --ask <key>`, a new hidden mode
  that writes a one-item request (`write_request`), nudges the agent, waits until the agent names the request
  as handled (at most 120 s) and exits 0. On a non-zero exit it returns `false`. `openSettings` opens the
  pane URL like `LivePermissionAsker`.
- Per row:
  - Desktop, Documents, Downloads and AppleScript ask through the agent. The macOS dialog names Vitruvian
    Desktop Relay.
  - Accessibility asks through the agent, which adds the app to the list switched off, then opens the
    Accessibility pane.
  - Screen Recording and Full Disk Access open their pane with the draggable icon. The agent can't raise
    these: `CGRequestScreenCaptureAccess` from the agent shows nothing.
- One request at a time (see "Settled after the builder check").

### Where it opens

- `vrelay permissions` on a Mac with a screen session (no `SSH_CONNECTION`/`SSH_TTY`, and the setup app is
  present) opens the window and prints one line: "Opened the setup window. To do it here instead: vrelay
  permissions --terminal". Otherwise, and with `--terminal`, it runs the existing terminal flow.
- After `vrelay login`, the existing "Set up macOS permissions now? [Y/n]" opens the window under the same
  conditions.
- Opening the app itself (double-clicking `Vitruvian Desktop Relay.app` or `open -a`): `vrelay` started with
  no arguments and no terminal opens the setup app instead of printing usage. launchd always passes `run` and
  agents always pass `mcp`, so neither path changes.

### Building and shipping

- Bazel: `apps/suites/vitruvian-relay/connector/setup/` with a `swift_library` depending on
  `//packages/macos-permissions:MacPermissions`, a `macos_application` (`VitruvianDesktopRelaySetup`,
  `minimum_os_version` matching the package, `manual`, `APPLE_TOOLCHAIN_ONLY`) and a `swift_test`. Same
  layout as Remote's `macmenu/BUILD`.
- The Rust packaging (`scripts:package`, `scripts:install`) takes the built app as data. It unpacks the app
  into `Contents/Helpers/`, then signs it (Developer ID with hardened runtime, no entitlements; ad hoc when
  unsigned) before the outer app is signed. The payload hash then covers it.
- If the release workflow needs a change to build it, that change goes into the already-protected Task 8 PR
  (notarization). No change to `.github/` here.

## Settled after the builder check (2026-12-11)

- **Package changes are four small additive pieces**, all defaulting to today's behaviour:
  - `PermissionRequirement` gains `helperCanAsk: Bool = false`.
  - The row's action reads it: a `.helper` row with `helperCanAsk` and status `notDetermined` shows the ask button
    ("Allow…"). `denied` and `unknown` stay "Open Settings", because macOS never asks again after a "No".
  - `PermissionAsker.askHelper(_:) async -> Bool` defaults to `false`. `PermissionCenter.request` calls it only
    for such rows, inserts the id into `asking` while it runs, and refreshes the row afterwards. While `asking` is
    non-empty, every ask button is disabled: the agent takes one request at a time, and a second request would
    replace the first.
  - Row flags (my call): folders and AppleScript `helperCanAsk: true`; Accessibility `true`, because the agent
    adds the app to the list and `VrelayAsker` then opens the Accessibility pane itself; Screen Recording and
    Full Disk Access `false`, so they open their pane, with the draggable icon.
- **Read-again signal:** PR #6397 is adding it (fix round 4): a signal that only makes the agent read its
  permissions again in a fresh child, without reloading the rules. This branch merges that in before Task 2.
- **`--report` freshness:** if the agent's report is older than 10 s, every service is reported `unknown`, so
  a stale reading never shows as granted. The first poll after the window opens can therefore read "unknown"
  for about 2 s.
- **The window** is `PermissionsWindowController.present(appName: "Vitruvian Desktop Relay", center:)`, with the
  package's own title and buttons. Not `presentIfNeeded`: it must open every time it is asked for. The app quits
  when its last window closes (`applicationShouldTerminateAfterLastWindowClosed`).
- **Which vrelay the setup app runs:** `../../MacOS/vrelay` relative to the setup app, which is always the same
  version.
- **Screen session test:** no `SSH_CONNECTION` or `SSH_TTY`, and the setup app is present. If `open` fails, fall
  back to the terminal flow. The no-arguments path also requires that stdin, stdout and stderr are not terminals.
- **Opening the app while the agent runs** starts a new `vrelay` with no arguments: checked on James's Mac on
  2026-12-11 with `open`, which printed vrelay's usage. So double-clicking can open the setup window.
- **Packaging:** the setup app is an optional input, `--setup-app <macos_application zip>`, on `scripts:package`
  and `scripts:install`. It is not a Bazel data dependency, which would pull a macOS-only target into the Rust
  binaries and break `//...` on Linux. Build it with `bazel build --config=macos-app` and sign it before the
  outer app (Developer ID, no entitlements, identifier `dev.vitruvian.vrelay.setup`; ad hoc when unsigned). Add
  it to the arm64 check and to the tarball's expected entries. The release can build it only once the protected
  Task 8 PR adds that step. Until then, releases ship without it, and `vrelay permissions` uses the terminal
  flow.
- **Folder rows:** all three are shown, with the plain reasons above and no stronger wording.

## Left to the builder

File and type names inside the setup app; exact SwiftUI wiring of `PermissionsWindowController` and app
lifecycle; how `vrelay` finds the setup app (path relative to its own executable, falling back to the
installed location); test seams. Keep all user-facing text plain and short, and name the product
"Vitruvian Desktop Relay" throughout.

## Depends on

PR #6394 (the package) and PR #6397 (agent-side reading and asking). This branch merges both until they
land. The PR opens once both are on `main`.
