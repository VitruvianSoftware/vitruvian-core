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

# Mac permissions, asked up front

## In short

macOS asks for a privacy permission the first time a feature needs it. If
nobody is at the Mac, the feature just fails. James hit this with vrelay: a
remote call sat waiting while macOS asked about the Desktop folder and System
Events.

Every Vitruvian Mac app should say, on first run and in Settings, which
permissions it needs and why, let the person grant them in one sitting, and
show each one's live state. Checking the state must never pop a dialog.

The pattern is Rex's (`/Applications/Rex.app`, build 2275): one row per
permission with a plain reason, a button that opens the exact System Settings
pane, and a live status.

vrelay is out of scope here: another session is doing it in Rust.

## What each app uses today

Checked against the code on `main` at `980bd2688` (2026-12-11).

| App | Permissions it uses | Evidence | Up-front step today |
|---|---|---|---|
| **Vitruvian Atrium** (GPL-3, menu bar) | Accessibility, Screen Recording, Full Disk Access, Files & Folders, Notifications, Automation (Finder, players), System Audio, Microphone, Camera, App Management, Calendars, **Bluetooth**, **Local Network** | `Services/Permissions.swift`; `Core/FeatureCatalog.swift:46` lists 12 rows; `Info.plist` declares Bluetooth (battery levels) and Local Network (Speaker extension's Cast) but no row shows them | Yes: onboarding "permissions" step and a Settings portal, localized in 8 languages |
| **Vitruvian Code** (MIT, menu bar) | Notifications itself. It starts AI agents with `posix_spawn` (`VitruvianCodeCore/AgentProcess.swift:334`), so macOS holds Code responsible for anything they touch: protected folders, AppleScript, screen capture, camera, microphone, contacts, calendars, reminders, photos, local network | `Info.plist` declares only `NSAppleEventsUsageDescription` | None |
| **Vitruvian Courier** (AGPL-3, Dock app) | Notifications, Contacts, Calendars, Microphone, Speech Recognition, Downloads folder | `Notifier.swift:94`, `ContactsBridge.swift:295`, `CalendarBridge.swift:517`, `VoiceRecorderModel.swift:193`, `TalkToTypeModel.swift:26`, `ComposerPreferences.swift:334` | None; it asks in context |
| **Vitruvian Speaker** (MIT, menu bar) | Automation of Music, Spotify, QuickTime, Safari, Chrome, Brave, Edge, Arc, Vivaldi (only with "Pause media while announcing"); Local Network (only with "Use selected voice on Home speakers") | `MediaPause.swift:96-117`, `CastSpeaker.swift:333` (Bonjour browse), `:475` (listener on all interfaces) | None |
| **Vitruvian Remote** menu app (MIT, menu bar) and its **Mac agent** (Rust daemon) | The agent: Screen Recording (`screencapture`, `sampler.rs:804`), Accessibility (System Events key codes, `presenter.rs:71`), Automation (System Events, Spotify, Music, QuickTime, VLC, `media.rs`), Local Network (KDE Connect LAN, `kdeconnect_lan.rs:1149`; HTTP on `0.0.0.0`, `main.rs:430`), and anything a paired phone runs through `/v1/exec` | The agent runs three ways (`RemoteMenuCore/RemoteProfile.swift:31`): a bare binary under launchd (`~/.local/bin/vitruvian-remote-agent`), a child of the menu app, or a child of Atrium's Remote tool. Neither the menu app's `Info.plist` nor the agent declares any usage string | None |

Not apps, so out of scope: `packages/peripherals` (a CLI), `tools/ops/macos-power-agent`
(an ops tool), Atrium's root fan-control helper (no privacy permission).
Atrium's extensions (Speaker, Remote, GitHub tools) run as Atrium's children,
so Atrium's rows already cover them.

### Atrium tools: where most of these apps actually run

Speaker, Code, Courier and Remote each also ship as an **Atrium tool**
(`atrium-extension/vitruvian-tool.json`), and so do Scribe (offline
dictation), Hub (casts dashboards to Nest Hubs), TV (ADB over the LAN),
GitHub, Tesla and PagerDuty. On this Mac only Atrium and Courier are installed
as apps; the rest run as tools. Atrium starts every tool as a plain child
process with no responsibility disclaim (`ProcessTransport.swift`), so macOS
asks on behalf of **Atrium** for anything a tool touches: Scribe's
microphone, Hub's and TV's local network, Speaker's media-app Automation,
the Code tool's agents' folders.

Ruling for this project (my call): Atrium's step must cover what its tools
use. Its PR adds the missing rows (Local Network, Bluetooth, and Automation
targets its tools script) and rewrites the usage strings that today
describe only Atrium's own features (Microphone says "only for a screen
recording", Local Network names only Speaker) so they also name the tools.
A better design, where each tool's manifest declares the permissions it
needs and Atrium asks when the tool is turned on, changes the public tool
protocol (`"protocol": "2"`), so it is a separate follow-up, not part of
this work.

## Goals

- Each app shows a permissions step the first time it runs, and again when a
  later version needs a permission the person has not seen yet.
- Each app has a Permissions section in Settings (or a "Permissions…" menu
  item where there is no Settings window) with the same rows.
- Every row shows live status: granted, denied, not asked yet, or "can't be
  checked". It updates while visible and when the app comes back to the front.
- Reading status never shows a dialog. Only a click on a row's button may.
- Each app's `Info.plist` has an honest usage string for every resource it or
  its child processes may touch. Without one, macOS refuses some services
  silently.
- Each app's README lists its permissions and why.
- A background helper that runs other programs is a real app bundle, so
  dialogs and System Settings show its name and icon.

## Non-goals

- vrelay (another session).
- Rewriting Atrium's permission system. It is mature, localized and tied to
  its feature picker. It gets the two missing rows, nothing more.
- Localizing the shared package's strings. English only for now; apps pass
  their own reason text.
- Changing how any feature asks at the moment of use. Those prompts stay as a
  fallback for someone who skipped the step.

## Anti-goals

These would make it a failure even if it "works":

- A status check that pops a dialog (for example listing `~/Downloads` to see
  whether it is readable, or starting a Bonjour browse to test Local Network
  when the person was never asked).
- A row that claims "granted" when it cannot know.
- Nagging: the step blocks nothing, and "Skip for now" is always there.
- Grants lost on every update because the signature changed. Release builds
  stay Developer ID signed with the same team; ad-hoc local builds are for
  development only and the README says so.

## Approaches considered

1. **One shared Swift package, adopted by the four apps without a step;
   Atrium keeps its own and gains its two missing rows.** Picked. It follows
   the repo's rule (code two products use goes in `packages/`), gives the
   four apps one look and one tested set of checks, and leaves Atrium's
   localized, feature-aware system alone.
2. **One shared package for all five, replacing Atrium's system.** Rejected:
   a large, risky rewrite of working code for no user-visible gain, and
   Atrium's 8 languages would regress to English.
3. **A copy in each app.** Rejected: four copies of the same tricky checks,
   which `AGENTS.md` forbids.

The package must be written fresh. Atrium is GPL-3 and Courier is AGPL-3; the
package is MIT so every app may use it, so no code is copied from either.

For Remote's agent, two ways were considered: only declare usage strings in
the menu app (which covers the "child of the menu app" mode), or also make
the launchd agent a real app bundle that reports its own permissions. Picked
both: the launchd mode is the default install, and it is exactly vrelay's
problem.

## The design

### Overview

```mermaid
flowchart LR
  subgraph App["Each app (Code, Courier, Speaker, Remote menu)"]
    Req["Requirements list<br/>(permission + plain reason)"] --> Center
    Center["PermissionCenter<br/>live statuses"] --> Onb["First-run step"]
    Center --> Set["Settings → Permissions"]
  end
  Center -->|"in-process checks<br/>(never prompt)"| Local["LocalStatusSource"]
  Center -->|"helper's own report"| Helper["HelperStatusSource"]
  Helper -->|"GET /v1/permissions"| Agent["Remote agent .app<br/>TCCAccessPreflight on itself"]
```

### The package: `packages/macos-permissions/`

```
packages/macos-permissions/
  README.md            what, when, when not, example, targets, constraints
  catalog-info.yaml    type: library; tags swift, rust, macos, permissions, tcc, ui
  BUILD, Package.swift Swift module MacPermissions (Bazel BUILD + SwiftPM Package.swift)
  Sources/, Tests/     the Swift module's sources and tests
  rust/                small crate for helpers written in Rust (see "Rust helpers")
```

Public Bazel target: `//packages/macos-permissions:MacPermissions`.
`Package.swift` mirrors `BUILD`, like `packages/syntax-highlight`, because
Vitruvian Code and Courier are mirrored to standalone repos that build with
SwiftPM. macOS 14+, Swift 6 language mode, Apple frameworks only.

#### Model

- `MacPermission`: `accessibility`, `screenRecording`, `fullDiskAccess`,
  `desktopFolder`, `documentsFolder`, `downloadsFolder`, `automation`,
  `notifications`, `contacts`, `calendars`, `reminders`, `photos`,
  `microphone`, `camera`, `speechRecognition`, `bluetooth`, `localNetwork`,
  `inputMonitoring`. Each knows its title, SF Symbol, System Settings pane,
  and the `Info.plist` key it needs (if any). String raw values, snake_case,
  are the wire format shared with Rust helpers.
- `PermissionStatus`: `granted`, `denied`, `notDetermined`, `unknown`
  ("can't be checked from here"), plus `checking`.
- `PermissionRequirement`: one row. The permission, the app's one-line
  reason, whether it is optional ("only needed if you turn on X"), and for
  Automation the target apps (bundle ID and name).

No app-specific assumptions: no bundle IDs, product names or features are
baked in. A future vrelay setup window can use it as is.

#### Status checks (never prompt)

| Permission | Check | Ask (only on a click) |
|---|---|---|
| Accessibility | `AXIsProcessTrusted()` | `AXIsProcessTrustedWithOptions(prompt: true)`, then open the pane |
| Screen Recording | `CGPreflightScreenCaptureAccess()` | `CGRequestScreenCaptureAccess()`, then open the pane; the row notes a relaunch may be needed |
| Full Disk Access | `TCCAccessPreflight(kTCCServiceSystemPolicyAllFiles)` | open the pane, show the draggable app icon |
| Desktop / Documents / Downloads | `TCCAccessPreflight(kTCCServiceSystemPolicy{Desktop,Documents,Downloads}Folder)` | list the folder off the main thread, which makes macOS ask |
| Automation | `AEDeterminePermissionToAutomateTarget(…, askUserIfNeeded: false)` per target; a target that is not running (or whose check fails) shows its last recorded answer with an "as of" note (`MacPermissions.automation.<bundle ID>` in the app's defaults, written by each check of a running target and each ask); `unknown` ("open <App> to check") if it never answered | the same call with `askUserIfNeeded: true`, off the main thread; if the target is not running, launch it hidden first and quit it afterwards; skip a target last known to be allowed; record each answer |
| Notifications | `UNUserNotificationCenter.getNotificationSettings` (guarded: skip when the bundle cannot be resolved, which otherwise kills the process) | `requestAuthorization` |
| Contacts / Calendars / Reminders / Photos | `CNContactStore`, `EKEventStore`, `PHPhotoLibrary` `authorizationStatus` | their `requestAccess` |
| Microphone / Camera | `AVCaptureDevice.authorizationStatus` | `requestAccess` |
| Speech Recognition | `SFSpeechRecognizer.authorizationStatus()` | `requestAuthorization` |
| Bluetooth | `CBManager.authorization` | create a `CBCentralManager` |
| Input Monitoring | `IOHIDCheckAccess(listenEvent)` | `IOHIDRequestAccess` |
| Local Network | No API reads it. If this app has asked before (a flag the package keeps), a short Bonjour browse is safe and tells granted from denied (a denial shows as `PolicyDenied`). Never asked: `notDetermined` | the same browse, which makes macOS ask; then set the flag |

`TCCAccessPreflight` is private (`TCC.framework`), loaded with `dlopen` at
runtime; if it is missing the row reads `unknown`, never a guess. Measured on
this Mac (macOS 27.2): it returns 0 for granted, 1 for denied, 2 for not
asked, and matches the public APIs where both exist. It also returns 1 for a
service it does not track (Local Network, a made-up name), so it is used only
for the services above. The package also reports which app macOS holds
responsible (`responsibility_get_pid_responsible_for_pid`), shown in a
diagnostics line, because a check run from a child process answers for the
responsible app.

Wire value mapping for the package: 0 → granted, 1 → denied, 2 → not
asked, anything else → unknown.

#### Status sources

- `LocalStatusSource`: the checks above, in this process. For apps whose own
  process is the one macOS asks about.
- `HelperStatusSource`: for an app whose permissions belong to a helper
  process (a GUI cannot read another app's permissions). It takes an async
  closure that fetches a `HelperPermissionReport` from the helper:
  `{"services":[{"service":"screen_recording","status":"granted"}],"responsible_path":"/…/Vitruvian Remote Agent.app/Contents/MacOS/…"}`.
  Unknown services are skipped; unknown statuses read `unknown`; a helper
  that does not answer makes every row `unknown` with "the helper isn't
  running".
- A requirement can name its source, so one window can mix both.

#### `PermissionCenter`

`@MainActor ObservableObject`. Holds the requirements and their statuses.
Refreshes when the app becomes active, and every 2 seconds while a
permissions view is on screen (the view registers and unregisters itself).
Checks that may block (Automation, the Local Network browse, the helper
fetch) run off the main thread. `request(_:)` runs the "Ask" column;
`openSettings(_:)` opens the pane.

Pane links use
`x-apple.systempreferences:com.apple.preference.security?Privacy_<Name>`
(`Privacy_Accessibility`, `Privacy_ScreenCapture`, `Privacy_AllFiles`,
`Privacy_FilesAndFolders`, `Privacy_Automation`, `Privacy_Contacts`,
`Privacy_Calendars`, `Privacy_Reminders`, `Privacy_Photos`,
`Privacy_Microphone`, `Privacy_Camera`, `Privacy_SpeechRecognition`,
`Privacy_Bluetooth`, `Privacy_LocalNetwork`, `Privacy_ListenEvent`), and
`x-apple.systempreferences:com.apple.Notifications-Settings.extension` for
notifications.

#### Views

- `PermissionRow`: icon, title, the app's reason, a status pill (green
  granted, orange denied, grey not asked, grey "can't check"), and one
  button: "Allow…" when not asked, "Open Settings" when denied, nothing when
  granted. Automation lists each installed target app on its own line under
  one row.
- **Drag-in variant** for a helper app that is hard to add to a list (Full
  Disk Access, Accessibility, Screen Recording for a helper): the row shows
  the helper's icon, draggable as a file URL, with "Click + below the list in
  System Settings, then drag the icon above into the window that opens."
- `PermissionsList`: the rows, required first, then "Optional".
- `PermissionsOnboardingView`: title "Grant System Permissions", one line on
  why ("so <App> doesn't stop to ask while you're using it"), the list, and
  "Continue" / "Skip for now".
- `PermissionsSettingsView`: the same list for a Settings tab, with a
  diagnostics footer (responsible app, last refreshed).
- `PermissionsWindow`: an AppKit window hosting the onboarding view, for
  apps without SwiftUI scenes or for a menu item.
- First-run rule (`PermissionsOnboarding.shouldShow`): show when the
  requirements contain a permission this app has never shown in the step. The
  shown set is stored in the app's `UserDefaults` under
  `MacPermissions.onboardedPermissions`. So it shows once, and again only
  when a new version adds a permission.

### Each app

| App | Rows (reason text is the app's own) | Where | Plist changes |
|---|---|---|---|
| Speaker | Automation (installed players and browsers, optional: "Pause media while announcing"), Local Network (optional: Cast) | first-run window, new Settings tab "Permissions" | none needed; already declares both |
| Courier | Notifications, Contacts, Calendars, Microphone, Speech Recognition, Downloads folder | first-run window, new Settings pane "Permissions" | none needed; already declares all |
| Code | Full Disk Access (optional, recommended: agents open files anywhere without asking), Desktop / Documents / Downloads, Automation (System Events, Finder), Screen Recording (optional), Notifications, Local Network (optional) | first-run window, new Settings tab "Permissions" | add Rex-style honest strings for every resource a child may touch: Desktop, Documents, Downloads, network and removable volumes, camera, microphone, contacts, calendars (full and write-only), reminders (full), photos, location, Bluetooth, local network, system audio, speech recognition; keep Apple Events. **Entitlements:** add the hardened-runtime entitlements that match (`device.camera`, `device.audio-input`, `personal-information.addressbook`, `.calendars`, `.location`, `.photos-library`), as Rex has; without them macOS can refuse a hardened app's children silently (my call, additive) |
| Remote (developer install: menu app + launchd agent) | Agent rows, read from the agent: Screen Recording, Accessibility, Full Disk Access (optional), Automation (System Events), Local Network (reads "can't check"). Menu app rows: none of its own | "Permissions…" menu item and a first-run window | menu app: usage strings for what the agent touches when it is the menu app's child; agent bundle: its own `Info.plist` with the same strings |
| Atrium | adds Bluetooth and Local Network rows to its existing portal and onboarding "other permissions" list, using the package's checks; adds Automation targets its tools script (System Events; the browsers and players Speaker pauses) where no row covers them | existing surfaces | rewrite the Microphone, Local Network and Apple Events strings so they also name the tools that use them (Scribe's dictation; Speaker's, Hub's and TV's local network; Remote's agent; Speaker's media pausing), because Atrium starts tools with its own permissions |

Every app's task also checks that its hardened-runtime entitlements match what it
uses (`codesign -d --entitlements -` on the built app). A usage string without the
matching entitlement still fails silently.

Honest wording follows Rex: say who uses it and that the app itself does not,
when that is true. For example: "An AI agent running in Vitruvian Code wants
to use your camera. Vitruvian Code does not use the camera itself."

### Remote's agent becomes an app bundle

How Remote ships matters here (checked 2026-12-11):

- **The shipped route is the Atrium tool.** `vitruvian-remote-release.yaml`
  publishes the APK and the Atrium tool zip. Atrium starts the tool, and the
  tool starts the agent, as plain child processes, so macOS asks on behalf of
  Atrium and Atrium's rows cover the agent. The agent copy in the tool folder
  stays a bare binary.
- **The menu app plus launchd agent is a developer install**
  (`bazel run …:install`; `macagent/README.md` calls it "From source with
  Bazel (development)"). The installer signs the agent with a self-signed
  "Vitruvian Remote Agent" identity, which is stable across rebuilds. The
  bundle keeps that identity: no new release pipeline, no workflow change
  (my call).

For the developer install:

- Build `Vitruvian Remote Agent.app` around the existing Rust binary:
  `Contents/MacOS/vitruvian-remote-agent`, `Info.plist` with
  `LSUIElement` true, bundle ID `com.vitruviansoftware.remote.agent`, the
  usage strings, and Remote's icon.
- The launchd installer points `ProgramArguments` at the binary inside the
  bundle and installs the bundle at
  `~/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app`.
  The old `~/.local/bin/vitruvian-remote-agent` path stays as a symlink so
  scripts and the Claude permission hook keep working.
- The agent serves `GET /v1/permissions`, read-only and answered only to
  loopback callers (my call): the `HelperPermissionReport` above, plus
  `responsible_path`. It checks Full Disk Access with `TCCAccessPreflight`,
  Screen Recording with `CGPreflightScreenCaptureAccess`, Accessibility with
  `AXIsProcessTrusted`, and Automation of System Events with
  `AEDeterminePermissionToAutomateTarget(askUserIfNeeded: false)`. Local
  Network is reported `unknown`. Reading it never prompts.
- There is no "ask now" endpoint (my call): the menu app cannot make the
  agent's own process ask. Screen Recording, Accessibility and Full Disk
  Access rows use the drag-in variant; Automation and Local Network rows say
  macOS asks the first time Remote uses them.
- The menu app shows those rows with `HelperStatusSource`, using the
  drag-in variant pointing at the agent bundle.
- Signing: the bundle is signed with the installer's existing self-signed
  identity, so grants survive rebuilds.

### Rust helpers

`packages/macos-permissions/rust/` holds a small crate: `TCCAccessPreflight`
through `dlopen`, `responsibility_get_pid_responsible_for_pid`, the
public checks above (`CGPreflightScreenCaptureAccess`, `AXIsProcessTrusted`,
`AEDeterminePermissionToAutomateTarget`), and the `HelperPermissionReport`
type with the same JSON as the Swift side. Remote's
agent uses it; vrelay can switch to it. If the vrelay session lands its own
copy first, this crate takes that code instead of a second version (agreed
over the session channel before writing it).

## Verification

- Unit tests: the preflight value mapping, the report decoding (unknown
  services skipped, unknown statuses → `unknown`), the first-run rule, the
  Local Network "never asked → not determined, no browse" rule, and that no
  check path calls an asking API (a fake system layer records calls).
- Each app: build, run, see the step, grant one permission, watch its row
  turn green without a relaunch (Screen Recording excepted, which macOS may
  require one for), and see no dialog appear from just opening the step.
- `codesign -dv` on each built app shows a stable identity; the README notes
  that ad-hoc local builds lose grants on rebuild.

## Delivery

One PR per piece, in order, each with a scout review:

1. The package (Swift + tests; Rust crate in step 6).
2. Speaker.
3. Courier (plus its Copybara mirror wiring).
4. Code (plus its Copybara mirror wiring and child usage strings).
5. Atrium's two rows.
6. Remote: the Rust crate, the agent bundle and `/v1/permissions`, the menu
   app's rows.

## Left to the builder

- Exact layout, spacing and colours, following each app's existing look.
- Where in each app's startup the first-run window opens (after any existing
  first-run flow, never on top of a login sheet).
- How long the Local Network browse waits (about 2 seconds is plenty).
