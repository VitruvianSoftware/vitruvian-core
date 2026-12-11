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

# Mac permissions in each app Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give Vitruvian Speaker, Courier and Code the shared permissions step (first run + Settings), complete their usage strings and entitlements, and close Atrium's gaps (Local Network, Bluetooth, System Events rows; honest strings naming its tools).

**Architecture:** Each app builds a list of `PermissionRequirement`s with its own reason text, owns one `PermissionCenter`, opens `PermissionsWindowController.presentIfNeeded` once after launch, and adds a "Permissions" Settings tab hosting `PermissionsSettingsView`. Atrium keeps its own system and only borrows the package's Local Network and Bluetooth checks.

**Tech Stack:** Swift 6, SwiftUI, Bazel `rules_apple`/`rules_swift`, SwiftPM mirrors, Copybara (`tools/copybara/copy.bara.sky`).

**Spec:** `docs/superpowers/specs/2026-12-11-mac-permissions-onboarding-design.md`. The package API is `docs/superpowers/plans/2026-12-11-mac-permissions-package.md` (Interfaces blocks of its Tasks 1–5).

## Global Constraints

- Starts only after the package PR has landed on `main`. Each task is its own branch (`bazel run //tools/worktree -- <branch>`) and its own PR, scout-reviewed, landed through the merge queue.
- Bazel dep: `//packages/macos-permissions/swift:MacPermissions`. SwiftPM: `.package(path: "<relative path to>/packages/macos-permissions/swift")`, product `MacPermissions`.
- A mirrored app (Code, Courier, Speaker) gets the package copied beside it by Copybara: add `"packages/macos-permissions/swift": "macos-permissions"` to that workflow's `extra_exports` and a `core.replace` rewriting the `Package.swift` path, exactly like the existing `syntax-highlight` / `colab-gpu` entries; Code also gets the reverse `import_transformations` entry and its `mirror_build_test` layout.
- Reason text: one plain line, says what it is for, and for optional rows names the setting that needs it. Honest wording for child processes follows Rex: "An AI agent running in Vitruvian Code wants to use your camera. Vitruvian Code does not use the camera itself."
- Status reads never prompt. Do not call any asking API at launch.
- Each app's README gets a "Permissions" section: one line per permission, why, and whether optional.
- Verify entitlements match usage on the built app: `codesign -d --entitlements - <App>.app`.
- Release-scope: a `feat` PR releases the product whose folder it changes; one product per PR.
- Commit/push/PR only via `//tools/git:commit -- --agent wren`, `//tools/git:push -- --agent wren`, `//tools/agent-app -- pr-create --agent wren` (with `AGENT_KEY_DIR=/Users/james/Workspace/gh/application/vitruvian/vitruvian-core/tools/sync-env-secrets/agent-keys` in worktrees).

## Review Focus

1. **First run on top of another first-run flow** (Courier's account login, Code's setup): the permissions window must not cover a sheet the person must answer first. Expect: present after the app's own first-run flow finishes, or on the next launch. Test per app by reading the startup order and by running a fresh test copy.
2. **A setting turned on later** (Speaker's Cast, Pause media): the row is optional, so the step doesn't nag; when the person turns the setting on, the row is already in Settings. Expect: optional rows always listed in Settings. Covered by each app's requirements test.
3. **An existing Cast user upgrades**: Speaker has browsed before, so Local Network must read live, not "Not asked yet". Expect: Speaker calls `LocalStatusSource.markLocalNetworkAsked` when its Cast discovery starts. Test in Task 1.
4. **The mirror build**: the standalone repos build with SwiftPM. Expect: Copybara copies the package and rewrites the path; Code's `mirror_build_test` passes. Test in Tasks 2–3.
5. **A Code agent touches the camera**: without the entitlement, refused silently. Expect: the built app's entitlements include the six added keys. Test in Task 3 with a codesign check in its scripts test.

---

### Task 1: Vitruvian Speaker

**Files:**
- Create: `apps/desktop/vitruvian-speaker/Sources/VitruvianSpeakerCore/SpeakerPermissions.swift` (requirements builder), `Tests/VitruvianSpeakerTests/SpeakerPermissionsTests.swift`
- Modify: `apps/desktop/vitruvian-speaker/BUILD` (dep on the package for the Core lib, the views lib and the app), `Package.swift` (path dep `../../../packages/macos-permissions/swift`), `Sources/VitruvianSpeaker/App.swift` (own the center; present first run), `Sources/VitruvianSpeaker/SettingsView.swift` (a "Permissions" tab, `systemImage: "lock.shield"`), `Sources/VitruvianSpeakerCore/CastSpeaker.swift:333` (mark Local Network asked when browsing starts), `README.md`, `tools/copybara/copy.bara.sky` (home-speaker `extra_exports` + path rewrite to `macos-permissions`)

**Interfaces:**
- Consumes: package API (`PermissionRequirement`, `AutomationTarget`, `PermissionCenter`, `PermissionsWindowController`, `PermissionsSettingsView`, `LocalStatusSource.markLocalNetworkAsked`).
- Produces: `public enum SpeakerPermissions { public static func requirements() -> [PermissionRequirement] }`

- [ ] **Step 1: Failing test** `SpeakerPermissionsTests.testRequirements`: exactly two requirements; `.automation` is optional, its `automationTargets` bundle IDs equal the `MediaPause` app list's IDs in order (`com.google.Chrome`, `com.brave.Browser`, `com.microsoft.edgemac`, Arc's, Vivaldi's, `com.apple.Safari`, `com.apple.Music`, `com.spotify.client`, `com.apple.QuickTimePlayerX` — derive from the existing enum, do not retype); reason contains "Pause media while announcing"; `.localNetwork` is optional, `bonjourServiceType == "_googlecast._tcp"`, reason contains "Use selected voice on Home speakers".
- [ ] **Step 2: Run** `bazel test --config=macos-app //apps/desktop/vitruvian-speaker:VitruvianSpeakerTests --test_filter=SpeakerPermissionsTests` → FAIL.
- [ ] **Step 3: Implement** `SpeakerPermissions.requirements()`; wire BUILD/Package.swift; in `App.swift` create one `PermissionCenter(requirements: SpeakerPermissions.requirements())` and call `PermissionsWindowController.presentIfNeeded(appName: "Vitruvian Speaker", center:)` once on the main queue after `AppSide.launch()` — and only when the app is the side in use (design 7.3: when the person chose the Atrium extension, the app stays quiet, so no window); add the Settings tab hosting `PermissionsSettingsView(center:)`; call `LocalStatusSource.markLocalNetworkAsked(in: .standard)` where Cast browsing starts.
- [ ] **Step 4: Run** the Speaker tests (`bazel test --config=macos-app //apps/desktop/vitruvian-speaker/...`) → PASS.
- [ ] **Step 5: Copybara + README.** Add the home-speaker export entry; README "Permissions" section (Automation: optional, for Pause media; Local Network: optional, for Cast). Run `bazel test //tools/copybara/...` if such a target exists, else validate with `bazel run //tools/copybara:validate` or whatever the folder's README names.
- [ ] **Step 6: Run the app.** Build a test copy with a distinct bundle ID if the app has one (else `bazel build --config=macos-app //apps/desktop/vitruvian-speaker:VitruvianSpeaker`, sign with the local Developer ID), launch with a scratch defaults domain, see the step appear with two optional rows, confirm no dialog appears, open Settings → Permissions. Screenshot both (`screencapture -l <windowID>`). Record in the PR.
- [ ] **Step 7: Commit, push, PR, scout review, enqueue, watch.**

### Task 2: Vitruvian Courier

**Files:**
- Create: `apps/desktop/vitruvian-courier/app/Sources/VitruvianCourierCore/CourierPermissions.swift`, `Tests/VitruvianCourierCoreTests/CourierPermissionsTests.swift`, `Sources/VitruvianCourier/PermissionsSettingsPane.swift`
- Modify: `app/BUILD`, `app/Package.swift` (path dep `../../../../packages/macos-permissions/swift`), `Sources/VitruvianCourier/SettingsWindow.swift` (new pane "Permissions"), `Sources/VitruvianCourier/AppDelegate.swift:395` (present first run after the login/onboarding flow), `apps/desktop/vitruvian-courier/README.md`, `tools/copybara/copy.bara.sky` (courier `extra_exports` + `app/Package.swift` path rewrite to `../macos-permissions`)

**Interfaces:**
- Produces: `public enum CourierPermissions { public static func requirements() -> [PermissionRequirement] }`

- [ ] **Step 1: Failing test** `testRequirements`: order and optionality exactly — `.notifications` (required), `.contacts`, `.calendars`, `.microphone`, `.speechRecognition`, `.downloadsFolder` (all optional); each reason non-empty and ≤ 120 characters; `.microphone` reason mentions "voice notes"; `.downloadsFolder` reason mentions "attachments".
- [ ] **Step 2: Run** `bazel test --config=macos-app //apps/desktop/vitruvian-courier/app:VitruvianCourierCoreTests --test_filter=CourierPermissionsTests` → FAIL.
- [ ] **Step 3: Implement** the builder, the pane (hosting `PermissionsSettingsView`), the settings pane enum case, and the first-run call. Strings use Courier's `String(localized:)` convention for the pane title; the reasons are passed as `String(localized:)` too.
- [ ] **Step 4: Run** `bazel test --config=macos-app //apps/desktop/vitruvian-courier/app/...` → PASS (the view snapshot tests may need the new pane's snapshot regenerated; follow the folder's README for that).
- [ ] **Step 5: Copybara + README.**
- [ ] **Step 6: Run the test copy** (`bazel run //apps/desktop/vitruvian-courier/app:run_test_copy` or the folder's documented way; it has its own bundle ID, so James's installed Courier and its grants are untouched). See the step, no dialog, Settings → Permissions; screenshots.
- [ ] **Step 7: Commit, push, PR, review, enqueue, watch.**

### Task 3: Vitruvian Code

**Files:**
- Create: `apps/desktop/vitruvian-code/macos/Sources/VitruvianCodeCore/CodePermissions.swift`, `Tests/VitruvianCodeTests/CodePermissionsTests.swift`
- Modify: `macos/BUILD` (dep; `mirror_build_test` data gets `//packages/macos-permissions/swift:mirror_files`), `macos/Package.swift` (path dep `../../../../packages/macos-permissions/swift`), `macos/scripts/src/mirror_build_test.rs` (lay the package out at `macos-permissions/` beside `macos/`, as it does for `syntax-highlight`), `Sources/VitruvianCode/App.swift` (AppDelegate: present first run), `Sources/VitruvianCode/SettingsView.swift` (a "Permissions" tab), `Resources/Info.plist` (usage strings), `Resources/VitruvianCode.entitlements`, `apps/desktop/vitruvian-code/README.md`, `tools/copybara/copy.bara.sky` (vitruvian-code `extra_exports`, export and import transformations)

**Interfaces:**
- Produces: `public enum CodePermissions { public static func requirements() -> [PermissionRequirement] }`

- [ ] **Step 1: Failing tests.** `testRequirements`: order — `.fullDiskAccess` (optional), `.desktopFolder`, `.documentsFolder`, `.downloadsFolder`, `.automation` with targets `com.apple.systemevents` "System Events" and `com.apple.finder` "Finder", `.notifications`, `.screenRecording` (optional), `.localNetwork` (optional). `testInfoPlistDeclaresEveryChildResource` (reads `Resources/Info.plist` from the test's runfiles): keys present and each value contains "Vitruvian Code does not" — `NSDesktopFolderUsageDescription`, `NSDocumentsFolderUsageDescription`, `NSDownloadsFolderUsageDescription`, `NSNetworkVolumesUsageDescription`, `NSRemovableVolumesUsageDescription`, `NSCameraUsageDescription`, `NSMicrophoneUsageDescription`, `NSContactsUsageDescription`, `NSCalendarsFullAccessUsageDescription`, `NSCalendarsWriteOnlyAccessUsageDescription`, `NSRemindersFullAccessUsageDescription`, `NSPhotoLibraryUsageDescription`, `NSLocationUsageDescription`, `NSBluetoothAlwaysUsageDescription`, `NSAudioCaptureUsageDescription`, `NSSpeechRecognitionUsageDescription`; `NSLocalNetworkUsageDescription` present; `NSAppleEventsUsageDescription` kept. `testEntitlements`: `Resources/VitruvianCode.entitlements` has `com.apple.security.device.camera`, `com.apple.security.device.audio-input`, `com.apple.security.personal-information.addressbook`, `com.apple.security.personal-information.calendars`, `com.apple.security.personal-information.location`, `com.apple.security.personal-information.photos-library` set to true, and keeps `com.apple.security.automation.apple-events`.
- [ ] **Step 2: Run** `bazel test --config=macos-app //apps/desktop/vitruvian-code/macos:VitruvianCodeTests --test_filter=CodePermissionsTests` → FAIL.
- [ ] **Step 3: Implement** the builder (reasons: FDA "Lets agents open files anywhere on your Mac without macOS asking each time."; folders "Lets agents read and write files you keep in <Folder>."; Automation "Lets agents control other apps with AppleScript when a task asks for it."; Notifications "Tells you when an agent finishes or needs you."; Screen Recording "Lets agents take screenshots when a task asks for it."; Local Network "Lets agents reach dev servers and devices on your network."), the plist strings (Rex pattern, "An AI agent running in Vitruvian Code wants to … Vitruvian Code does not … itself."), the entitlements, the tab and the first-run call.
- [ ] **Step 4: Run** `bazel test --config=macos-app //apps/desktop/vitruvian-code/macos/...` incl. `mirror_build_test` → PASS.
- [ ] **Step 5: Copybara + README.**
- [ ] **Step 6: Run the test copy** (bundle `com.vitruviansoftware.code.clickthrough`, see the folder's AGENTS/README for `--state-dir`); see the step, no dialog, Settings → Permissions; `codesign -d --entitlements -` shows the six keys; screenshots.
- [ ] **Step 7: Commit, push, PR, review, enqueue, watch.**

### Task 4: Vitruvian Atrium

**Files:**
- Modify: `apps/desktop/vitruvian-atrium/Sources/VitruvianAtrium/Core/FeatureCatalog.swift:46` (add `localNetwork`, `bluetooth`, `automationSystemEvents` to `AppPermission`), `Services/Permissions.swift` (published state for the three; System Events via its existing `automationStatus(for:)` with a new `AutomationTarget.systemEvents = "com.apple.systemevents"`), `UI/Settings/FeatureHubSettings.swift` (rows: status, title, explainer, request and open-settings cases for the three), `Core/Localization.swift` + every `Core/Localizations/Strings+*.swift` (titles and explainers in all 13 languages plus English), `Resources/Info.plist` (rewrite `NSMicrophoneUsageDescription`, `NSLocalNetworkUsageDescription`, `NSAppleEventsUsageDescription` to also name the tools), `BUILD` + `Package.swift` (package dep, or Atrium's own checks if its SwiftPM build can't take path deps — see Step 3), `README.md`
- Test: the folder's existing permission/feature tests (`Tests/*Permission*`, `Tests/FeatureCatalog*`), plus a new `Tests/PermissionRowsTests.swift`

- [ ] **Step 1: Failing tests.** `PermissionRowsTests`: `AppPermission.allCases` contains `.localNetwork`, `.bluetooth`, `.automationSystemEvents`; each has a non-empty title and explainer in every `L10n` language (use the folder's existing all-languages test helper if there is one); `Info.plist`'s Local Network string names "Vitruvian Hub", "Vitruvian TV", "Vitruvian Remote" and "Vitruvian Speaker"; its Microphone string names "Vitruvian Scribe".
- [ ] **Step 2: Run** `bazel test --config=macos-app //apps/desktop/vitruvian-atrium:<the test target that holds these>` → FAIL.
- [ ] **Step 3: Implement.** Local Network status uses the package's `LocalStatusSource` rule (never probe unless asked; Atrium calls `markLocalNetworkAsked` when a tool or the Speaker extension first browses — if Atrium cannot see that, it marks asked when the person presses Allow); Bluetooth via `CBManager.authorization`. Ruling to apply: if Atrium's `Package.swift` cannot take a path dependency without breaking its mirror (it has none today), keep the package as a Bazel-only dep behind `#if canImport(MacPermissions)` exactly as Atrium already handles Bazel-only `SentryLite`; if Atrium handles SentryLite differently, follow that pattern.
- [ ] **Step 4: Run** `bazel test --config=macos-app //apps/desktop/vitruvian-atrium/...` → PASS.
- [ ] **Step 5: Run the app by hand** with `bazel run --config=macos-app //apps/desktop/vitruvian-atrium:by-hand -- …` against a locally built copy (tell James first: it is his daily app; prefer a test copy if the folder has one). See the three new rows in Settings → Permissions with live status, no dialog on open; screenshot.
- [ ] **Step 6: Commit, push, PR, review, enqueue, watch.**
