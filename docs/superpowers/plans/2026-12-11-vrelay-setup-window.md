# vrelay setup window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rex-style setup window for Vitruvian Desktop Relay, built on the shared `MacPermissions` package, that shows the agent's live permissions and asks for one at a time, through the agent.

**Architecture:** A small SwiftUI app nested in the vrelay app (`Contents/Helpers/`) shows `MacPermissions`' onboarding window. Its rows are `.helper` rows: their state comes from `vrelay permissions --report`, and their ask button runs `vrelay permissions --ask <key>`, so the agent asks macOS as itself. The package gets four small additive hooks so helper rows can ask. `vrelay permissions`, the post-login offer and opening the app all open the window on a Mac with a screen; the terminal flow stays as the fallback.

**Tech Stack:** Swift 6 / SwiftUI (rules_swift, rules_apple `macos_application`), Rust (vrelay connector and its packaging scripts), Bazel.

**Spec:** `docs/superpowers/specs/2026-12-11-vrelay-setup-window-design.md` (read it whole, especially "Settled after the builder check").

## Global Constraints

- Product name in every user-facing string: "Vitruvian Desktop Relay". Plain, short wording.
- The setup app never asks macOS for a permission itself. Every ask goes through `vrelay permissions --ask`.
- At most one ask at a time: while any row is asking, every ask button is disabled.
- `MacPermissions` changes are additive and default to today's behaviour. Remote, Speaker, Code, Courier and Atrium must behave exactly as before, and their existing package tests must stay green unchanged.
- `--report` never shows a reading older than 10 s as anything but `unknown`.
- The setup app is optional everywhere: no setup app means the terminal flow, never an error.
- No Bazel data dependency from a Rust target on a macOS-only target. `//...` must still build on Linux.
- No changes under `.github/`. Release wiring goes in the protected Task 8 PR.
- Repo rules (AGENTS.md): Bazel targets only (`bazel test`, `bazel run //tools/format`, `bazel run //:tidy`, `//tools/git:commit -- --agent wren`). Never touch the real `~/Library/LaunchAgents`, `~/.local/share/vrelay`, `~/Library/Application Support/vrelay`, Keychain items or agent configs from tests.

## Review Focus

1. A helper row whose agent is not running, or whose `--ask` exits non-zero: the row must fall back to "Open Settings" behaviour or say what is wrong. It must never spin forever or read "granted".
2. Two quick clicks on different rows: the second must wait, not replace the first request.
3. The window left open for minutes: polling must not pile up processes or signals. One `--report` runs at a time, and the package's 2 s limit kills a hung one.
4. A `denied` folder row: no ask button, only Open Settings (macOS will not ask again).
5. `vrelay permissions` over SSH, in tmux over SSH, or with the setup app missing: the terminal flow, unchanged.

---

### Task 1: MacPermissions hooks for helper rows that can ask

**Files:**
- Modify: `packages/macos-permissions/Sources/MacPermissions/Model/PermissionRequirement.swift`
- Modify: `packages/macos-permissions/Sources/MacPermissions/System/PermissionAsker.swift`
- Modify: `packages/macos-permissions/Sources/MacPermissions/Center/PermissionCenter.swift` (`request`, around line 124)
- Modify: `packages/macos-permissions/Sources/MacPermissions/Views/PermissionRow.swift` (`RowAction`, line 178) and wherever the row decides whether its button is enabled
- Test: `packages/macos-permissions/Tests/MacPermissionsTests/PermissionCenterTests.swift`, `ViewLogicTests.swift`, `Fakes.swift`
- Docs: `packages/macos-permissions/README.md` (a short "Helper rows that can ask" section)

**Interfaces:**
- Produces:
  - `PermissionRequirement.init(..., helperCanAsk: Bool = false, ...)` and `public let helperCanAsk: Bool`
  - `PermissionAsker.askHelper(_ requirement: PermissionRequirement) async -> Bool`, with a protocol-extension default returning `false`
  - `PermissionCenter.isAnyAsking: Bool` (or an equivalent the row view reads to disable ask buttons)

- [ ] Write failing tests, using the existing fakes and adding `askHelper` to the fake asker:
  - `helperRowThatCanAskCallsAskHelperWhenNotDetermined`: `askHelper` is called once, the id is in `asking` during the call, and the row is refreshed after.
  - `helperRowThatCanAskOpensSettingsWhenAskHelperReturnsFalse`.
  - `helperRowThatCanAskOpensSettingsWhenDenied` (no `askHelper` call).
  - `helperRowWithoutFlagStillOnlyOpensSettings`: today's behaviour.
  - `secondRequestWhileAskingDoesNothing`: a different row while one is asking.
  - `RowAction`: `.helper` + `helperCanAsk` + `notDetermined` gives the ask action; `denied` or `unknown` gives `.openSettings`; without the flag, unchanged.
  - Ask buttons are disabled while any row is asking.
- [ ] Run `bazel test //packages/macos-permissions:MacPermissionsTests` and confirm the new tests fail.
- [ ] Implement it, keeping every default at today's behaviour.
- [ ] Run the tests until they pass, with every existing test unchanged and green. Also run `bazel test //packages/macos-permissions/...`.
- [ ] Commit `feat(macos-permissions): let helper rows ask through their helper`.

### Task 2: `vrelay permissions --report` and `--ask <key>`

First merge PR #6397's latest branch into this one: `bazel run //tools/git:sync -- --merge --from origin/feat/vrelay-permissions`. That brings in the permissions-only read-again signal from fix round 4. Find its name in `apps/suites/vitruvian-relay/connector/src/status.rs` / `link.rs`.

**Files:**
- Modify: `apps/suites/vitruvian-relay/connector/src/main.rs` (the `permissions` argument match, around line 423)
- Modify: `apps/suites/vitruvian-relay/connector/src/permissions.rs` (new `report_json` / `ask_one` functions with injectable agent and clock, next to `run_with`)
- Modify: `apps/suites/vitruvian-relay/connector/src/privacy.rs` (`Service::mac_permission_key()`, `State::wire()`)
- Test: `apps/suites/vitruvian-relay/connector/src/permissions_tests.rs`, `privacy_tests.rs`

**Interfaces:**
- Produces:
  - `vrelay permissions --report`: nudges with the read-again signal, then prints one line of JSON and exits 0:
    `{"services":[{"service":"<MacPermission key>","status":"granted|denied|not_determined|unknown"}…],"responsible_path":"…"}`.
    It covers all seven services. Every status is `unknown` when the report is older than 10 s or missing. It exits 1 when the agent is not running.
  - `vrelay permissions --ask <mac-permission-key>`: accepts `desktop_folder|documents_folder|downloads_folder|automation|accessibility`. It writes a one-item request, nudges, and waits until `handled` names it (at most 120 s). Exit 0 when handled, 1 when not running, 2 on timeout, 64 on an unknown key. One short line on stderr for each failure.
  - Key map: desktop→desktop_folder, documents→documents_folder, downloads→downloads_folder, applescript→automation; accessibility, screen_recording and full_disk_access are unchanged.
  - State map: allowed→granted, not_allowed→denied, not_asked→not_determined, unknown→unknown.

- [ ] Write failing tests: every key and state maps; a stale or missing report gives all `unknown`; not running exits 1; `--ask` writes exactly one item and returns when handled; timeout, unknown key and `full_disk_access`/`screen_recording` (which cannot be asked) are rejected; `--report` sends the read-again signal, not SIGHUP.
- [ ] Implement it, reusing `write_request`, `AgentStatus` and the existing wait loop pieces.
- [ ] Run `bazel test //apps/suites/vitruvian-relay/...` until green.
- [ ] Commit `feat(vrelay): permissions --report and --ask for the setup window`.

### Task 3: The setup app (Swift)

**Files:**
- Create: `apps/suites/vitruvian-relay/connector/setup/BUILD`: a `swift_library` `VrelaySetupLib` (deps `//packages/macos-permissions:MacPermissions`), a `macos_application` `VitruvianDesktopRelaySetup` (bundle_id `dev.vitruvian.vrelay.setup`, bundle_name `Vitruvian Desktop Relay Setup`, minimum_os_version `14.0`, `tags = ["manual"]`, `target_compatible_with = APPLE_TOOLCHAIN_ONLY`, the connector's `scripts/macos/AppIcon.icns` as its icon), and a `swift_test`. Model it on Remote's `macmenu/BUILD` (in the mac-permissions-remote worktree).
- Create: `setup/Info.plist` (`LSUIElement` false), `setup/Sources/VrelaySetup/*.swift`, `setup/Tests/*.swift`
- Create: `setup/README.md` (what it is, how to build it with `--config=macos-app`)

**Interfaces:**
- Consumes: Task 1's `helperCanAsk` and `askHelper`; Task 2's `--report` and `--ask`.
- Produces:
  - `VrelayRequirements.all(appURL: URL) -> [PermissionRequirement]`: the seven rows from the spec's table, ids `vrelay.<mac-permission-key>`, origin `.helper(appURL:)`, `helperCanAsk` as settled in the spec, and the spec's reason copy verbatim.
  - `VrelayBridge`: finds `../../MacOS/vrelay` relative to `Bundle.main.bundleURL` and the outer app URL (two levels up). It runs a command through an injectable runner and decodes `--report` with `HelperPermissionReport`.
  - `VrelayAsker: PermissionAsker`:
    - `askHelper` runs `--ask <key>` and returns `exit == 0`. For Accessibility it then opens the Accessibility pane.
    - `ask` is never used (all rows are helper rows), so it does nothing.
    - `openSettings` opens the pane URL.
  - `@main` app: one `PermissionCenter(requirements:local:helper:asker:)` with `HelperStatusSource(fetch:)` over the bridge, `PermissionsWindowController.present(appName: "Vitruvian Desktop Relay", center:)`, and quit when the last window closes.

- [ ] Write failing tests: the requirement list (ids, order, flags, reasons, origin URL); the bridge's paths from a fake bundle URL; report decoding through a fake runner (good, bad JSON, exit 1); `askHelper` exit codes; Accessibility opens its pane after a successful ask; `openSettings` uses `MacPermission.settingsURL`.
- [ ] Implement it.
- [ ] Run `bazel test --config=macos-app //apps/suites/vitruvian-relay/connector/setup/...` and `bazel build --config=macos-app //apps/suites/vitruvian-relay/connector/setup:VitruvianDesktopRelaySetup` until green. Use whichever config Remote's app builds with; check `.bazelrc`.
- [ ] Commit `feat(vrelay): the setup window app`.

### Task 4: Packaging the setup app inside the vrelay app

**Files:**
- Modify: `apps/suites/vitruvian-relay/connector/scripts/src/package.rs`, `package_main.rs`, `bundle.rs`, `lib.rs` (`stage_app`/install), `payload.rs` only if needed
- Test: `scripts/src/package_tests.rs`, `scripts/tests/package_tarball_test.rs` (or wherever the entry list is pinned), install tests

**Interfaces:**
- Produces:
  - `--setup-app <path>` on `scripts:package` and `scripts:install`: a `macos_application` zip, or an unpacked `.app`.
  - When given, it is placed at `Vitruvian Desktop Relay.app/Contents/Helpers/Vitruvian Desktop Relay Setup.app`. It is signed before the outer app: Developer ID, hardened runtime, no entitlements, `--identifier dev.vitruvian.vrelay.setup`; ad hoc when unsigned.
  - It is covered by the arm64 check and by the payload tree hash. When absent, the output matches today's.

- [ ] Write failing tests with the fake `codesign`: the signing order is nested app then outer app; the nested app gets no `--entitlements` and the right identifier; the tarball entry list includes the helper when given and is unchanged when not; `check_unpacked` accepts both; a non-arm64 setup executable is rejected.
- [ ] Implement it.
- [ ] Run `bazel test //apps/suites/vitruvian-relay/...` until green.
- [ ] Commit `feat(vrelay): ship the setup window inside the app`.

### Task 5: Opening the window

**Files:**
- Modify: `apps/suites/vitruvian-relay/connector/src/main.rs` (no-arguments path; `permissions` with `--terminal`; the post-login offer)
- Modify: `apps/suites/vitruvian-relay/connector/src/permissions.rs` (a `SetupWindow` seam: find the app, decide whether there is a screen session, open it)
- Test: `permissions_tests.rs`, plus a test for the no-arguments decision
- Docs: connector `README.md`, `plugin/skills/vrelay-setup/SKILL.md`, `ARCHITECTURE.md`

**Interfaces:**
- Produces:
  - `vrelay permissions` opens the setup app with `/usr/bin/open` and prints "Opened the setup window. To do it here instead: vrelay permissions --terminal". It does this when there is no `SSH_CONNECTION` or `SSH_TTY` and the setup app exists. Otherwise, or with `--terminal`, or when `open` fails, it runs today's terminal flow.
  - After `vrelay login`, a yes to the offer takes the same path.
  - `vrelay` with no arguments, and with stdin, stdout and stderr all not terminals, opens the setup app and exits 0. Otherwise it prints usage, as today.

- [ ] Write failing tests with fake env, opener and file checks: each condition in the bullets above, including `--terminal`, a missing app, a failed `open`, SSH, and the no-arguments terminal versus non-terminal cases.
- [ ] Implement it.
- [ ] Run `bazel test //apps/suites/vitruvian-relay/...` until green, then format and `bazel run //:tidy`.
- [ ] Commit `feat(vrelay): open the setup window from permissions, login and the app`.

---

## Rex-style guidance (Tasks 6–9, package-only)

These four tasks implement the spec section "Rex-style guidance". They touch only
`packages/macos-permissions/` and keep the public API (`PermissionsWindowController.present` /
`presentIfNeeded`, `PermissionCenter`, the views' public inits) source-compatible. Put the new code in
`Sources/MacPermissions/Guide/`. Every constant in the spec goes in one `GuideConstants` enum, so a test can pin
each value. Logic goes in pure types that take an injected window-list source, clock and screens. AppKit glue
stays thin. Build and test with `bazel test --config=macos-app //packages/macos-permissions/...`.

### Task 6: Floating panel, finding System Settings, docking

**Files:** `Guide/SettingsWindowLocator.swift`, `Guide/DockGeometry.swift`, `Guide/Coverage.swift`,
`Guide/Sidecar.swift` (join, follow, hide, leave state machine), `Views/PermissionsWindowController.swift`
(NSWindow → NSPanel per the spec), tests.

**Interfaces:**
- Produces:
  - `protocol WindowListSource { func snapshot() -> [WindowInfo] }`, with the live implementation over
    `CGWindowListCopyWindowInfo`.
  - `WindowInfo{number, pid, bounds(Quartz), layer, alpha, onScreen}`.
  - `SettingsWindowLocator.find(in:pids:layer:knownNumber:) -> WindowInfo?`.
  - `DockGeometry.frame(panel: CGSize, target: CGRect, visible: CGRect, preferRight: Bool) -> CGRect`.
  - `Coverage.fraction(target: CGRect, above: [CGRect]) -> Double`.
  - `Sidecar.join(target: .settings | .openPanel)` and `Sidecar.stop()`, plus an observable `isFollowing`.

- [ ] Tests first:
  - the filter (pid, layer, alpha 0.05, 300 × 200, largest) and the coordinate flip;
  - settle detection on a fake clock (same number and frame twice; 6 s give-up);
  - the dock frame: right, fallback left, roomier side, clamp;
  - coverage with the grid at 0.59 and 0.60;
  - leave when the origin moved after the 2 s grace, but not within it;
  - Open panel gone with System Settings present means re-join; System Settings gone means stop.
- [ ] Implement it. The panel is created per the spec. `PermissionCenter.openSettings`, and the helper ask path
  that ends in a pane, tells the controller to join.
- [ ] Run the tests until green, and check that existing tests stay green unchanged. Commit
  `feat(macos-permissions): dock the permissions panel beside System Settings`.

### Task 7: The drag section, drop guide and spotlight

**Files:** `Views/DraggableAppIcon.swift` (upgrade), `Views/DragSection.swift`, `Views/PickerSteps.swift`,
`Guide/SpotlightPanel.swift`, `Guide/DropGuide.swift`, tests.

**Interfaces:**
- Consumes: Task 6's locator, `Sidecar` and panel.
- Produces:
  - `DragSection(permission:status:appURL:openPanelVisible:)`.
  - `GuideConstants.dragPermissions = [.fullDiskAccess, .screenRecording, .accessibility]`.
  - `Instructions.for(permission:status:osVersion:openPanelVisible:) -> [Step] | String`.
  - `SpotlightPanel.show(hole:on:)` and `.hide()`.

- [ ] Tests first:
  - which permissions get the section, and only while not granted;
  - the text by version: below 27.3 "drag into the list"; 27.3 and later the three steps, the step state
    following the Open panel, done steps checked; `denied` gives "switch it on";
  - the 4 pt drag threshold;
  - the drag carries the file URL of `appURL`;
  - the panel level is raised by 2 during a drag and restored after;
  - the spotlight hole follows the target.
- [ ] Implement it.
- [ ] Run the tests until green. Commit `feat(macos-permissions): drag section with a spotlight on the drop target`.

### Task 8: The ghost drag loop

**Files:** `Guide/GhostDrag.swift` (overlay panel and SwiftUI keyframes), `Guide/GhostPath.swift` (pure
geometry), tests.

**Interfaces:**
- Consumes: Task 6's target and Task 7's icon frame.
- Produces: `GhostPath.endPoint(target:osVersion:)`, `GhostPath.control(start:end:visibleTop:iconWidth:)`,
  `GhostDrag.start(from:to:)` and `.stop()`.

- [ ] Tests first:
  - the end point for each macOS version, including the 130 pt rule;
  - the control point: 25 % lift, capped under the top margin;
  - the keyframe constants (3.65 s; each track's segments as in the spec);
  - it runs only when not dragging, a target exists and the panel is visible;
  - it stops on a real drag.
- [ ] Implement it.
- [ ] Run the tests until green. Commit `feat(macos-permissions): ghost drag that shows where to drop the app`.

### Task 9: Faster grant detection, and the notifications prompt guide

First, merge the package owner's latest #6394 branch:
`bazel run //tools/git:sync -- --merge --from origin/claude/mac-permission-onboarding-8abf05`. Their fresh-read
change also touches `PermissionCenter.refresh`.

**Files:** `Center/PermissionCenter.swift` (refresh triggers), `Guide/PromptGuide.swift`, tests.

**Interfaces:**
- Produces:
  - `PermissionCenter` refreshes on `com.apple.tcc.access.changed` (`notify_register_dispatch`), on app
    activation, and on a 1 s tick while live updates are on.
  - `PromptGuide.bannerRect(osMajor:osMinor:visible:) -> CGRect`.

- [ ] Tests first:
  - each trigger causes one refresh, with triggers coalesced so they never stack;
  - the 1 s tick only runs while live updates are on;
  - the banner rects for macOS below 26, 26, and 27 and later (sizes, insets, radius 18, grow 4);
  - the guide goes away on the answer or on a click outside it.
- [ ] Implement it.
- [ ] Run the tests until green. Commit `feat(macos-permissions): see grants at once, and guide the notifications prompt`.
