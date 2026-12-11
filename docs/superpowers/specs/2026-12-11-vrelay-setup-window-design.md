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
  that writes a one-item request (`create_request`, which never replaces a request still waiting), nudges the
  agent, waits until the agent names the request as handled and exits 0. It waits up to 120 s for the agent to
  take the request (then withdraws it), and once the agent is asking, up to 600 s for the person to answer. On a non-zero exit it returns `false`. `openSettings` opens the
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

- `vrelay permissions` on a Mac with a screen session (none of `SSH_CONNECTION`, `SSH_CLIENT` or `SSH_TTY`
  set, and the setup app is present) opens the window and prints one line: "Opened the setup window. To do it here instead: vrelay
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
  - Row flags (my call): folders and AppleScript `helperCanAsk: true`. Accessibility, Screen Recording and
    Full Disk Access `false`: they open their pane, and the panel docks beside it with the drag section (see
    "Rex-style guidance"). Accessibility isn't asked through the agent, because macOS's own Accessibility
    alert would pop up on top of System Settings: two things at once.
- **Read-again signal:** PR #6397 is adding it (fix round 4): a signal that only makes the agent read its
  permissions again in a fresh child, without reloading the rules. This branch merges that in before Task 2.
- **`--report` freshness:** if the agent's report is older than 10 s, every service is reported `unknown`, so
  a stale reading never shows as granted. The first poll after the window opens can therefore read "unknown"
  for about 2 s.
- **The window** is `PermissionsWindowController.present(appName: "Vitruvian Desktop Relay", center:)`, with the
  package's own title and buttons. Not `presentIfNeeded`: it must open every time it is asked for. The app quits
  when the panel closes (its `NSWindow.willCloseNotification`), not when its last window closes: the docking
  code orders the panel out while System Settings covers it, and on macOS 27.2.1 AppKit then quit the app with
  no click. Automatic and sudden termination are off while the panel is up.
- **System Events** is started in the background on launch, if it isn't running, and left running on exit, so
  vrelay's AppleScript read gets a real answer instead of "Can't check".
- **Which vrelay the setup app runs:** `../../MacOS/vrelay` relative to the setup app, which is always the same
  version.
- **Screen session test:** none of `SSH_CONNECTION`, `SSH_CLIENT` or `SSH_TTY` set (an empty one counts as
  unset), and the setup app is present. If `open` fails, `vrelay permissions` falls back to the terminal flow;
  the no-arguments path prints a line and its usage on stderr instead. The no-arguments path also requires that stdin, stdout and stderr are not terminals.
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

## Rex-style guidance (added 2026-12-11, James: "the same exact experience as I got from Rex's onboarding")

James's words: Rex "positioned its window next to the macOS dialog that opened so users could drag the app into
position while ours was hidden behind." A static study of Rex's shipped app (no code, text or art copied) gives
the behaviour below. This goes into `MacPermissions`, behind the existing `PermissionsWindowController` API, so
vrelay and every other app that uses the package gets it with no app changes. The numbers are Rex's; keep them
unless a test on a real Mac shows a reason not to.

### The panel

The permissions window becomes a floating panel that never takes focus:
- an `NSPanel` (titled, closable, non-activating, full-size content view), title and traffic lights hidden,
  transparent title bar, clear background (SwiftUI draws the chrome);
- floating level, `hidesOnDeactivate = false`, `becomesKeyOnlyIfNeeded`, movable by its background;
- joins all Spaces and works as a full-screen auxiliary;
- sized to its content and shown with `orderFrontRegardless()`, so System Settings keeps focus.

### Finding System Settings (no permission needed)

- Take System Settings' process ids from `NSRunningApplication` (`com.apple.systempreferences`).
- Take one `CGWindowListCopyWindowInfo` snapshot (on-screen only, no desktop elements) and keep windows that:
  - belong to those pids;
  - are on the wanted layer (0 for the main window; the modal-panel level for the Open panel that "+" opens);
  - have alpha > 0.05 and are at least 300 × 200 pt.
- Pick the largest, and convert it to Cocoa coordinates using the primary screen's height.
- Read only the pid, bounds, layer, alpha, window number and on-screen flag. Never read window names, which
  would need Screen Recording. Use no Accessibility API.

### Docking beside it (the "sidecar")

- **Join.** Starts when a row opens a privacy pane. Poll every 0.1 s, for up to 6 s, until the same window has
  the same frame twice in a row (it has finished opening). If it never settles, give up quietly.
- **Place.** The screen is the one overlapping the window most; use its visible frame.
  - 16 pt gap, top edges aligned, right side by default.
  - If that side doesn't fit, try the other side. If neither fits, take the roomier one.
  - Finally, clamp the panel into the visible frame.
  - Animate in over 0.35 s, ease-in-out.
- **Follow.** Every 1/30 s, and on every screen refresh while the left mouse button is down (so it keeps up
  while the person drags System Settings). Also re-place it when the screens change.
  - Animated moves take 0.25 s, ease-out. While the button is down, it jumps instead.
  - Do window lookups off the main thread, on one serial queue.
- **Hide.** Hide the panel while System Settings is at least 60 % covered by other apps' windows. Measure that
  with a 12 × 12 grid of points over its content area: the frame minus a 232 pt sidebar and a 52 pt toolbar,
  inset 12 pt. Bring the panel back when System Settings is uncovered.
- **Leave.**
  - If the person moves the panel themselves, stop following and leave it where they put it. Allow 2 s of
    grace after each of our own moves, so our animations don't count as theirs.
  - If the target goes away: when the Open panel closed and System Settings is still there, join System Settings
    again; otherwise hide and stop.
  - Closing the panel tears everything down.

### The drag section

Shown in the panel while a permission that is granted by adding the app to a list is open and not yet granted:
Full Disk Access, Screen Recording, and Accessibility. Rex has no Accessibility row; we add it with the same
flow.
- **The draggable icon.** The helper app's icon (for vrelay, the outer `Vitruvian Desktop Relay.app`, not the
  setup app).
  - Open-hand cursor on hover, closed hand while pressed.
  - A drag starts after 4 pt of movement and carries the app's file URL.
  - It animates back to its place if the drag is cancelled.
  - It has an accessibility label saying what it is and where to drag it.
- **Instructions by macOS version.**
  - Before macOS 27.3: drag the icon into the list in System Settings.
  - On 27.3 and later: numbered steps. 1) Click + below the list. 2) Drag the icon into the window that opens.
    3) Click Add. Done steps turn into a green check. The step text follows what's on screen: before the Open
    panel appears it says to click +; once the panel is up, it says to drag into it.
  - Before 27.3 the line also offers "+": "Drag the icon into the list in System Settings, or click + below the
    list and choose <app>. If it's already there, switch it on." From 27.3 the steps get the line "If <app> is
    already there, switch it on." The name is the dragged app's.
  - A `denied` row gets the same icon and words (and the ghost drag and drop guide). `denied` is not proof the
    app is listed: on macOS 27.2.1 Full Disk Access preflight says "not allowed" whether or not the app is in
    the list, and Accessibility can hold a denied record for an app the list doesn't show.
- **While the person is really dragging.**
  - The panel goes above the spotlight (floating level, then +2 while dragging).
  - On every screen, a click-through spotlight dims everything at 50 % black except the drop target: the list
    area before 27.3, the Open panel from 27.3. The target gets a rounded hole and a thin bright ring (about
    2–3 pt, 0.55 opacity). Fade in over 0.18 s.
  - Track the target at 30 Hz. Tear it down when the drag ends.

### The ghost drag (teaching loop)

While a drag permission is open, not granted, no real drag has started, a drop target exists, and the panel is
visible, a see-through copy of the app icon flies from the panel's icon to the drop spot.
- **What you see.** 96 pt, about 0.55 opacity, with the system closed-hand cursor drawn over it.
- **The window.** A click-through overlay at a level above modal panels, covering only the flight path.
- **The path.** A quadratic curve.
  - End point: before 27.3, the list area's horizontal centre, at whichever is higher of its centre and 130 pt
    below its top. From 27.3, the Open panel's centre.
  - Control point: halfway across, and above the higher end by 25 % of the distance, kept below the top of the
    screen minus half the icon width minus 16 pt.
- **The loop, one 3.65 s cycle:**
  - opacity: 0→1 over 0.2 s, hold 1.95 s, 1→0 over 0.3 s, hold 1.2 s;
  - progress: hold 0.15 s, then 0→1 over 2.0 s on a slow-start, soft-landing curve (bezier (0.45, 0), (0.15, 1)),
    hold 0.3 s, then back to 0 over 1.2 s while invisible;
  - scale: spring to 1.08 over 0.15 s, ease back to 1.0 over 2.0 s, hold 1.5 s.
- It stops as soon as the real drag starts, or when any condition fails.

### The notifications prompt guide

For a local Notifications row only. Bring the app forward, then dim every screen except the corner where macOS
shows its banner, ring it, and draw a short "Options, then Allow" hint under it. The banner rectangle is anchored
to the primary screen's visible top-right and inset by version:
- below 26: 344 × 76, 16 pt from the right, 12.5 pt from the top;
- 26: 343 × 73, 16.5 and 16;
- 27 and later: 344 × 74, 17 and 12.

All have corner radius 18, and the hole is grown by 4 pt. Remove the guide on the answer, or when the person
clicks outside it.

### Seeing the grant quickly

Refresh the rows:
- on the Darwin notification `com.apple.tcc.access.changed`;
- when the app becomes active;
- every 1 s while the panel is open.

The row turning granted stops the ghost and drop guide. Nothing opens the next permission by itself; each row
waits for a click. (This adds to the fresh-read work the package owner is doing for the stale-cache problem, and
doesn't replace it.)

### Testing

Unit-test the logic with fake window lists, a fake clock and fake screens:
- the window filter and largest-pick;
- the coordinate flip;
- the settle detection;
- the dock frame: each side, fallback and clamp;
- the coverage grid;
- leave-on-move with the grace period;
- the curve's control point and end points;
- the keyframe constants;
- which permissions get the drag section;
- the instruction text by macOS version and row state;
- the banner rectangles by version.

The animations and panels themselves are checked live on James's Mac (macOS 27.2.1, so the list-drag path). The
27.3+ "+" path can only be unit-tested here.
