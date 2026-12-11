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

# Mac permissions package Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `packages/macos-permissions/swift`, the Swift module `MacPermissions`: the permission model, status checks that never prompt, helper-reported status, and the SwiftUI rows, first-run step, Settings view and window that every Mac app will reuse.

**Architecture:** A pure model layer (permissions, statuses, requirements, the helper report) sits under two system seams: `PermissionChecks` (read-only; no method on it can prompt) and `PermissionAsker` (the only way to make macOS ask). `LocalStatusSource` and `HelperStatusSource` turn checks into statuses; `PermissionCenter` (`@MainActor ObservableObject`) owns live statuses and drives the views. Tests use fakes of both seams.

**Tech Stack:** Swift 6, SwiftUI + AppKit, macOS 14+, XCTest, Bazel `rules_swift` (`swift_library`, `//tools/swift-test-preferences:defs.bzl` `swift_test`) and a mirroring SwiftPM `Package.swift`.

**Spec:** `docs/superpowers/specs/2026-12-11-mac-permissions-onboarding-design.md`

## Global Constraints

- License: MIT (VitruvianSoftware header on every file, as `packages/syntax-highlight`). Write everything fresh: copy nothing from Atrium (GPL-3) or Courier (AGPL-3).
- macOS 14+, Swift 6 language mode (`features = ["swift.enable_v6"]`), Apple frameworks only, no third-party deps.
- `Package.swift` MUST mirror `BUILD` (same targets, same sources); Code and Courier mirrors build with SwiftPM.
- Public Bazel target: `//packages/macos-permissions/swift:MacPermissions`; every other target private.
- No app-specific assumptions: no Vitruvian bundle IDs, product names or features in the package.
- Reading status never prompts. Only `PermissionAsker` methods may, and only from a user click.
- `TCCAccessPreflight` mapping: 0 → `.granted`, 1 → `.denied`, 2 → `.notDetermined`, anything else (or symbol missing) → `.unknown`. Use it only for `fullDiskAccess`, `desktopFolder`, `documentsFolder`, `downloadsFolder`.
- First-run defaults key: `MacPermissions.onboardedPermissions`. Local Network asked flag key: `MacPermissions.localNetworkAsked`.
- Copy: onboarding title "Grant System Permissions"; drag hint "Click + below the list in System Settings, then drag the icon above into the window that opens."; buttons "Allow…", "Open Settings", "Continue", "Skip for now".
- Build/test only through Bazel: `bazel test --config=macos-app //packages/macos-permissions/...`.

## Review Focus

1. **A check that prompts.** Opening the step on a fresh install must show no dialog. Expect: every `LocalStatusSource` path calls only `PermissionChecks`; Local Network never browses unless the asked flag is set. Test in Task 3.
2. **A helper that is down or old.** `HelperStatusSource` fetch throws or returns `{}` / unknown service names / unknown statuses. Expect: rows read `.unknown` with the note "The helper isn't running", never crash, never `.granted`. Test in Task 2.
3. **Automation target not installed or not running.** Expect: not-installed targets are hidden from the row; installed-but-not-running ones read `.unknown` ("Open <App> to check"); the row's overall status ignores hidden targets. Test in Task 3.
4. **Notifications check in a bundle-less or moved process.** `UNUserNotificationCenter.current()` kills a process whose bundle can't be resolved. Expect: the live check returns `.unknown` when `Bundle.main.bundleIdentifier == nil` or the bundle path is gone. Test in Task 3 through the live guard function.
5. **Requirements change between versions.** A new version adds a permission. Expect: the step shows again once; a version with the same or fewer permissions does not show it. Test in Task 4.

---

## File structure

```
packages/macos-permissions/
  README.md                 package docs (Decision 3 sections)
  catalog-info.yaml         Backstage library entry
  swift/
    BUILD                   swift_library MacPermissions (public), swift_test MacPermissionsTests, mirror_files
    Package.swift           mirrors BUILD
    Sources/MacPermissions/
      Model/MacPermission.swift          enum + metadata (title, symbol, pane URL, plist keys, TCC service)
      Model/PermissionStatus.swift       enum + preflight mapping + RequirementStatus
      Model/PermissionRequirement.swift  struct + AutomationTarget + StatusOrigin
      Model/HelperPermissionReport.swift Codable wire type
      System/PermissionChecks.swift      protocol (read-only) + LivePermissionChecks
      System/PermissionAsker.swift       protocol (may prompt) + LivePermissionAsker
      System/TCCPreflight.swift          dlopen TCCAccessPreflight + responsible process path
      System/LocalNetworkProbe.swift     Bonjour browse with timeout
      Sources/LocalStatusSource.swift
      Sources/HelperStatusSource.swift
      PermissionCenter.swift
      PermissionsOnboarding.swift        first-run rule
      Views/PermissionRow.swift
      Views/DraggableAppIcon.swift
      Views/PermissionsList.swift
      Views/PermissionsOnboardingView.swift
      Views/PermissionsSettingsView.swift
      Views/PermissionsWindowController.swift
    Tests/MacPermissionsTests/
      Fakes.swift
      ModelTests.swift
      HelperReportTests.swift
      LocalStatusSourceTests.swift
      PermissionCenterTests.swift
      OnboardingRuleTests.swift
      ViewSnapshotTests.swift
```

---

### Task 1: Package skeleton and model

**Files:**
- Create: `packages/macos-permissions/{README.md,catalog-info.yaml}`, `packages/macos-permissions/swift/{BUILD,Package.swift}`
- Create: `Sources/MacPermissions/Model/{MacPermission,PermissionStatus,PermissionRequirement}.swift`
- Test: `Tests/MacPermissionsTests/ModelTests.swift`
- Modify: `packages/README.md` (regenerate with `bazel run //tools/packages-index -- --write`)

**Interfaces:**
- Produces:
  - `public enum MacPermission: String, Codable, CaseIterable, Sendable` with cases and raw values `accessibility "accessibility"`, `screenRecording "screen_recording"`, `fullDiskAccess "full_disk_access"`, `desktopFolder "desktop_folder"`, `documentsFolder "documents_folder"`, `downloadsFolder "downloads_folder"`, `automation "automation"`, `notifications "notifications"`, `contacts "contacts"`, `calendars "calendars"`, `reminders "reminders"`, `photos "photos"`, `microphone "microphone"`, `camera "camera"`, `speechRecognition "speech_recognition"`, `bluetooth "bluetooth"`, `localNetwork "local_network"`, `inputMonitoring "input_monitoring"`.
  - On it: `var title: String`, `var symbolName: String`, `var settingsURL: URL`, `var usageDescriptionKeys: [String]`, `var tccService: String?`.
  - `public enum PermissionStatus: String, Codable, Sendable { case granted, denied, notDetermined = "not_determined", unknown }` with `init(preflightValue: Int32)`.
  - `public struct RequirementStatus: Equatable, Sendable { public var overall: PermissionStatus; public var targets: [String: PermissionStatus]; public var note: String? }` (`targets` keyed by bundle ID, Automation only).
  - `public struct AutomationTarget: Hashable, Sendable { public let bundleID: String; public let name: String }`
  - `public enum StatusOrigin: Sendable { case local; case helper(appURL: URL?) }`
  - `public struct PermissionRequirement: Identifiable, Sendable { public let id: String; public let permission: MacPermission; public let reason: String; public let isOptional: Bool; public let automationTargets: [AutomationTarget]; public let bonjourServiceType: String?; public let origin: StatusOrigin }` with `init(_ permission:, reason:, isOptional: Bool = false, automationTargets: [AutomationTarget] = [], bonjourServiceType: String? = nil, origin: StatusOrigin = .local, id: String? = nil)`; `id` defaults to `permission.rawValue`.

- [ ] **Step 1: Write the failing tests** in `ModelTests.swift`:
  - `testPreflightMapping`: `PermissionStatus(preflightValue: 0) == .granted`, `1 == .denied`, `2 == .notDetermined`, `-1` and `7 == .unknown`.
  - `testEveryPermissionHasAPaneURL`: for every case, `settingsURL.scheme == "x-apple.systempreferences"`; `notifications.settingsURL.absoluteString == "x-apple.systempreferences:com.apple.Notifications-Settings.extension"`; `fullDiskAccess` ends with `?Privacy_AllFiles`, `screenRecording` with `?Privacy_ScreenCapture`, `localNetwork` with `?Privacy_LocalNetwork`, `inputMonitoring` with `?Privacy_ListenEvent`, `desktopFolder`/`documentsFolder`/`downloadsFolder` with `?Privacy_FilesAndFolders`.
  - `testTCCServicesOnlyWhereReliable`: `tccService` is non-nil exactly for `fullDiskAccess` (`kTCCServiceSystemPolicyAllFiles`), `desktopFolder` (`kTCCServiceSystemPolicyDesktopFolder`), `documentsFolder` (`…DocumentsFolder`), `downloadsFolder` (`…DownloadsFolder`).
  - `testUsageKeys`: `camera → ["NSCameraUsageDescription"]`, `calendars → ["NSCalendarsFullAccessUsageDescription"]`, `localNetwork → ["NSLocalNetworkUsageDescription"]`, `automation → ["NSAppleEventsUsageDescription"]`, `accessibility → []`, `screenRecording → []`, `fullDiskAccess → []`.
  - `testWireValuesAreSnakeCase`: `MacPermission.screenRecording.rawValue == "screen_recording"`, `PermissionStatus.notDetermined.rawValue == "not_determined"`.
  - `testRequirementIDDefaultsToPermission`: `PermissionRequirement(.camera, reason: "x").id == "camera"`; with `id: "camera-preview"` it is `"camera-preview"`.

- [ ] **Step 2: Run them to see them fail**

Run: `bazel test --config=macos-app //packages/macos-permissions/swift:MacPermissionsTests`
Expected: build failure (types not defined).

- [ ] **Step 3: Write the skeleton and the model.** `BUILD` copies `packages/syntax-highlight/BUILD` (swift_library `MacPermissions`, `features = ["swift.enable_v6"]`, `APPLE_TOOLCHAIN_ONLY`, public; `swift_test` `MacPermissionsTests` depending only on `:MacPermissions` (no `MacTestSupport`: the Code, Courier and Speaker mirrors copy this folder beside the app, where a path to `macos-test-support` would not resolve); `filegroup mirror_files` with visibility for `//apps/desktop/vitruvian-code/macos:__pkg__` and `//apps/desktop/vitruvian-courier/app:__pkg__`). `Package.swift` mirrors it (product `MacPermissions`; no package dependencies at all). README sections: what it gives you, when to use it, when not to (Atrium keeps its own system), example, depend on it, constraints (incl. "status reads never prompt" and the private `TCCAccessPreflight` note). `catalog-info.yaml` like `packages/syntax-highlight` with name `macos-permissions`, tags `swift, macos, permissions, tcc, swiftui`, `vitruvian.dev/bazel-target: //packages/macos-permissions/swift:MacPermissions`.

- [ ] **Step 4: Run the tests** — same command; Expected: PASS. Then `bazel run //tools/packages-index -- --write` and confirm `packages/README.md` gains a `macos-permissions` row.

- [ ] **Step 5: Commit** — `bazel run //tools/git:commit -- --agent wren -m "feat(macos-permissions): add the permission model" packages/macos-permissions packages/README.md`

---

### Task 2: Private TCC preflight, the helper report, and `HelperStatusSource`

**Files:**
- Create: `System/TCCPreflight.swift`, `Model/HelperPermissionReport.swift`, `Sources/HelperStatusSource.swift`, and the protocol `PermissionStatusSource` (in `Sources/HelperStatusSource.swift`'s neighbour `Sources/PermissionStatusSource.swift`)
- Test: `Tests/MacPermissionsTests/HelperReportTests.swift`

**Interfaces:**
- Consumes: Task 1 types.
- Produces:
  - `public enum TCCPreflight { public static func status(service: String) -> PermissionStatus; public static func responsibleProcessPath(for pid: pid_t = getpid()) -> String? }` — `dlopen("/System/Library/PrivateFrameworks/TCC.framework/TCC", RTLD_NOW)`, `dlsym "TCCAccessPreflight"` as `@convention(c) (CFString, CFDictionary?) -> Int32`; responsible pid via `dlsym(RTLD_DEFAULT, "responsibility_get_pid_responsible_for_pid")`, path via `proc_pidpath`. Missing symbol → `.unknown` / `nil`. Cache the symbol lookups.
  - `public struct HelperPermissionReport: Codable, Equatable, Sendable { public struct Entry: Codable, Equatable, Sendable { public let service: String; public let status: String }; public let services: [Entry]; public let responsiblePath: String? }` (JSON key `responsible_path`), with `func status(for permission: MacPermission) -> PermissionStatus` (missing or unrecognised → `.unknown`).
  - `public protocol PermissionStatusSource: Sendable { func status(for requirement: PermissionRequirement) async -> RequirementStatus; func responsiblePath() async -> String? }`
  - `public struct HelperStatusSource: PermissionStatusSource { public init(fetch: @escaping @Sendable () async throws -> HelperPermissionReport) }` — on throw: `RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't running")`.

- [ ] **Step 1: Write the failing tests** in `HelperReportTests.swift`:
  - `testDecodesReport`: decoding `{"services":[{"service":"screen_recording","status":"granted"},{"service":"accessibility","status":"denied"}],"responsible_path":"/A.app/Contents/MacOS/a"}` gives `.granted` for `.screenRecording`, `.denied` for `.accessibility`, `.unknown` for `.camera`, and `responsiblePath == "/A.app/Contents/MacOS/a"`.
  - `testUnknownServiceSkippedAndUnknownStatusIsUnknown`: `{"services":[{"service":"teleport","status":"granted"},{"service":"camera","status":"maybe"}]}` decodes (no throw); `.camera → .unknown`; no `responsible_path` → `nil`.
  - `testEmptyObjectDecodesAsNoServices`: `{}` — decoding must not throw (treat missing `services` as empty); every permission → `.unknown`.
  - `testHelperDownReadsUnknownWithNote`: `HelperStatusSource(fetch: { throw URLError(.cannotConnectToHost) })` → `status(for: PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: nil)))` is `RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't running")`.
  - `testPreflightOfBogusServiceIsNotGranted`: `TCCPreflight.status(service: "kTCCServiceBogusForTest") != .granted` (live call; never prompts).

- [ ] **Step 2: Run to see them fail** — `bazel test --config=macos-app //packages/macos-permissions/swift:MacPermissionsTests` → FAIL (types missing).
- [ ] **Step 3: Implement** the four files per the Interfaces block. `HelperPermissionReport` uses a custom `init(from:)` with `decodeIfPresent` for `services`.
- [ ] **Step 4: Run tests** → PASS.
- [ ] **Step 5: Commit** — `bazel run //tools/git:commit -- --agent wren -m "feat(macos-permissions): read TCC status and helper reports" packages/macos-permissions`

---

### Task 3: Checks, asks, and `LocalStatusSource`

**Files:**
- Create: `System/PermissionChecks.swift`, `System/PermissionAsker.swift`, `System/LocalNetworkProbe.swift`, `Sources/LocalStatusSource.swift`
- Test: `Tests/MacPermissionsTests/Fakes.swift`, `Tests/MacPermissionsTests/LocalStatusSourceTests.swift`

**Interfaces:**
- Consumes: Tasks 1–2.
- Produces:
  - `public protocol PermissionChecks: Sendable` — read-only, never prompts:
    `func accessibility() -> PermissionStatus`, `func screenRecording() -> PermissionStatus`, `func tcc(_ service: String) -> PermissionStatus`, `func notifications() async -> PermissionStatus`, `func contacts() -> PermissionStatus`, `func calendars() -> PermissionStatus`, `func reminders() -> PermissionStatus`, `func photos() -> PermissionStatus`, `func microphone() -> PermissionStatus`, `func camera() -> PermissionStatus`, `func speechRecognition() -> PermissionStatus`, `func bluetooth() -> PermissionStatus`, `func inputMonitoring() -> PermissionStatus`, `func isInstalled(bundleID: String) -> Bool`, `func isRunning(bundleID: String) -> Bool`, `func automation(bundleID: String) -> PermissionStatus` (`AEDeterminePermissionToAutomateTarget(…, typeWildCard, typeWildCard, false)`: `noErr → .granted`, `errAEEventNotPermitted → .denied`, `errAEEventWouldRequireUserConsent → .notDetermined`, else `.unknown`), `func localNetworkProbe(serviceType: String) async -> PermissionStatus` (browse; `.ready → .granted`, `.waiting` with DNS error `kDNSServiceErr_PolicyDenied` (-65570) `→ .denied`, timeout 2 s or anything else `→ .unknown`).
  - `public struct LivePermissionChecks: PermissionChecks` — public status APIs (`AXIsProcessTrusted`, `CGPreflightScreenCaptureAccess`, `UNUserNotificationCenter.getNotificationSettings`, `CNContactStore`/`EKEventStore`(`.event`, `.reminder`)/`PHPhotoLibrary.authorizationStatus(for: .readWrite)`/`AVCaptureDevice`/`SFSpeechRecognizer`/`CBManager.authorization`/`IOHIDCheckAccess(kIOHIDRequestTypeListenEvent)`), `TCCPreflight` for `tcc(_:)`. `notifications()` returns `.unknown` when `Self.canAskNotificationCenter(bundleID: Bundle.main.bundleIdentifier, bundlePath: Bundle.main.bundlePath)` is false — `public static func canAskNotificationCenter(bundleID: String?, bundlePath: String) -> Bool` (nil ID or missing path → false).
  - `public protocol PermissionAsker: Sendable` — may prompt, only from a click: `func ask(_ requirement: PermissionRequirement) async`; `func openSettings(_ permission: MacPermission)`.
  - `public struct LivePermissionAsker: PermissionAsker` — per spec "Ask" column: AX prompt option `"AXTrustedCheckOptionPrompt": true` then open pane; `CGRequestScreenCaptureAccess()` then open pane; FDA → open pane only; folders → `FileManager.contentsOfDirectory` of `~/Desktop|Documents|Downloads` off the main actor; Automation → for each installed target not granted: launch hidden (`NSWorkspace.OpenConfiguration` `activates = false`, `hides = true`) if not running, wait up to 5 s for it to run, `AEDeterminePermissionToAutomateTarget(…, true)` off the main actor, terminate it if this call launched it; notifications/contacts/calendars/reminders/photos/mic/camera/speech → their request APIs; Bluetooth → keep a `CBCentralManager` alive 10 s; Input Monitoring → `IOHIDRequestAccess`; Local Network → `localNetworkProbe` then set `MacPermissions.localNetworkAsked = true` in the injected `UserDefaults`.
  - `public struct LocalStatusSource: PermissionStatusSource { public static let localNetworkAskedKey = "MacPermissions.localNetworkAsked"; public static func markLocalNetworkAsked(in defaults: UserDefaults); public init(checks: PermissionChecks = LivePermissionChecks(), defaults: UserDefaults = .standard) }` (apps whose own feature already browses the network call `markLocalNetworkAsked` when it does, so existing users see a live status) — routes by permission; folders/FDA via `checks.tcc(permission.tccService!)`; Automation: only installed targets, each `isRunning ? automation(bundleID:) : .unknown` with note "Open <name> to check" when any is unknown; overall = `.denied` if any denied, else `.notDetermined` if any not determined, else `.granted` if all granted, else `.unknown`; no installed targets → `.unknown` with note "None of these apps are installed". Local Network: if `defaults.bool(forKey: "MacPermissions.localNetworkAsked")` is false → `.notDetermined` and **no probe**; else probe with `requirement.bonjourServiceType ?? firstNSBonjourService ?? "_http._tcp"`. `responsiblePath()` → `TCCPreflight.responsibleProcessPath()`.
  - `public func resolvedBonjourServiceType(requirement: PermissionRequirement, infoDictionary: [String: Any]?) -> String` (free function, testable).

- [ ] **Step 1: Write the fakes and failing tests.** `Fakes.swift`: `final class FakeChecks: PermissionChecks, @unchecked Sendable` with settable results per method and a `calls: [String]` log, plus `final class FakeAsker: PermissionAsker, @unchecked Sendable` recording `asked: [String]` and `opened: [MacPermission]`. Tests in `LocalStatusSourceTests.swift`:
  - `testLocalNetworkNeverAskedDoesNotProbe`: fresh `ScratchDefaults` suite; status is `.notDetermined`; `FakeChecks.calls` has no `"localNetworkProbe"`.
  - `testLocalNetworkAskedProbesWithDeclaredType`: flag true, `bonjourServiceType: "_googlecast._tcp"`, probe returns `.denied` → `.denied`; the probe was called with `"_googlecast._tcp"`.
  - `testBonjourTypeFallbacks`: `resolvedBonjourServiceType` returns the requirement's type, else `infoDictionary["NSBonjourServices"][0]`, else `"_http._tcp"`.
  - `testAutomationHidesUninstalledAndUnknownWhenNotRunning`: targets A (installed, running, granted), B (installed, not running), C (not installed) → `targets == ["A": .granted, "B": .unknown]`, `overall == .unknown`, `note == "Open B to check"` (B's display name).
  - `testAutomationOverallPrecedence`: running targets {granted, denied, notDetermined} → `.denied`; {granted, notDetermined} → `.notDetermined`; {granted, granted} → `.granted`.
  - `testFoldersUseTCCService`: `.downloadsFolder` calls `tcc("kTCCServiceSystemPolicyDownloadsFolder")` and returns its value.
  - `testNotificationGuard`: `LivePermissionChecks.canAskNotificationCenter(bundleID: nil, bundlePath: "/tmp") == false`; with ID and a non-existent path → false; with ID and `NSTemporaryDirectory()` → true.
  - `testStatusPathNeverAsks`: run `LocalStatusSource.status(for:)` over one requirement of every `MacPermission` case with a `FakeChecks`; assert a `FakeAsker` passed alongside saw nothing (the source has no asker — assert by type: `LocalStatusSource` has no stored property of type `PermissionAsker`, via `Mirror`).

- [ ] **Step 2: Run to see them fail** — same Bazel test command → FAIL.
- [ ] **Step 3: Implement** the four files per Interfaces. Blocking calls (AE, probe) must not run on the main actor: `LocalStatusSource.status(for:)` is `nonisolated async`; wrap AE calls in `Task.detached`.
- [ ] **Step 4: Run tests** → PASS.
- [ ] **Step 5: Commit** — `bazel run //tools/git:commit -- --agent wren -m "feat(macos-permissions): check status without prompting" packages/macos-permissions`

---

### Task 4: `PermissionCenter` and the first-run rule

**Files:**
- Create: `PermissionCenter.swift`, `PermissionsOnboarding.swift`
- Test: `PermissionCenterTests.swift`, `OnboardingRuleTests.swift`

**Interfaces:**
- Consumes: Tasks 1–3.
- Produces:
  - `@MainActor public final class PermissionCenter: ObservableObject` with `public init(requirements: [PermissionRequirement], local: PermissionStatusSource = LocalStatusSource(), helper: PermissionStatusSource? = nil, asker: PermissionAsker = LivePermissionAsker(), pollInterval: TimeInterval = 2)`; `public let requirements: [PermissionRequirement]`; `@Published public private(set) var statuses: [String: RequirementStatus]`; `@Published public private(set) var responsiblePath: String?`; `@Published public private(set) var lastRefreshed: Date?`; `public func refresh() async`; `public func request(_ id: String) async` (helper-origin rows: open Settings only, never ask); `public func openSettings(_ id: String)`; `public func beginLiveUpdates(_ token: UUID)` / `public func endLiveUpdates(_ token: UUID)` (poll while ≥1 token; also refresh on `NSApplication.didBecomeActiveNotification`); `public var requiredRequirements` / `optionalRequirements`.
  - `public enum PermissionsOnboarding { public static let defaultsKey = "MacPermissions.onboardedPermissions"; public static func shouldShow(_ requirements: [PermissionRequirement], defaults: UserDefaults) -> Bool; public static func markShown(_ requirements: [PermissionRequirement], defaults: UserDefaults) }` — stores the union of shown requirement IDs as `[String]`.

- [ ] **Step 1: Failing tests.** `OnboardingRuleTests`: fresh suite → `shouldShow([camera])` true; after `markShown([camera])` → false; `shouldShow([camera, microphone])` true; after marking that → `shouldShow([camera])` false (fewer is fine); empty requirements → false. `PermissionCenterTests` (with fakes; an in-test `FakeSource: PermissionStatusSource` returning canned statuses): `refresh()` fills `statuses` for every requirement ID and sets `lastRefreshed`; helper-origin requirement is read from the helper source, local from local; `request("camera")` calls `FakeAsker.ask` once with that requirement and then refreshes; `request` on a helper-origin row calls `openSettings` and not `ask`; `beginLiveUpdates`/`endLiveUpdates` with `pollInterval: 0.05` → statuses refreshed ≥2 times within 0.5 s while begun, and the count stops growing after `end`.
- [ ] **Step 2: Run to see them fail** → FAIL.
- [ ] **Step 3: Implement.** Refresh all requirements concurrently (`withTaskGroup`); keep a `Timer` on the main run loop while tokens exist.
- [ ] **Step 4: Run tests** → PASS.
- [ ] **Step 5: Commit** — `-m "feat(macos-permissions): live permission center and first-run rule"`

---

### Task 5: Views and the window

**Files:**
- Create: `Views/{PermissionRow,DraggableAppIcon,PermissionsList,PermissionsOnboardingView,PermissionsSettingsView,PermissionsWindowController}.swift`
- Test: `ViewSnapshotTests.swift`

**Interfaces:**
- Consumes: Task 4.
- Produces:
  - `public struct PermissionsList: View { public init(center: PermissionCenter) }` — required rows, then an "Optional" header and optional rows; registers live updates in `onAppear`/`onDisappear` with a stable `@State` UUID.
  - `public struct PermissionRow: View { public init(requirement: PermissionRequirement, status: RequirementStatus?, onAllow: @escaping () -> Void, onOpenSettings: @escaping () -> Void) }` — pill colours: granted green, denied orange, notDetermined grey "Not asked yet", unknown grey "Can't check" (+ `note` beneath), nil → `ProgressView` "Checking…". Button: notDetermined → "Allow…"; denied or unknown → "Open Settings"; granted → none. Automation shows one line per `status.targets` entry (target name + small pill). Screen Recording row adds "macOS may ask you to reopen the app." Helper-origin rows with a non-nil `appURL` and status ≠ granted show `DraggableAppIcon` and the drag hint copy.
  - `public struct DraggableAppIcon: View { public init(appURL: URL) }` — `NSWorkspace.shared.icon(forFile:)`, 48 pt, `.onDrag { NSItemProvider(object: appURL as NSURL) }`.
  - `public struct PermissionsOnboardingView: View { public init(appName: String, center: PermissionCenter, onFinish: @escaping () -> Void) }` — title "Grant System Permissions", subtitle "So \(appName) doesn't stop to ask while you're using it.", the list in a `ScrollView`, footer "Skip for now" (secondary) and "Continue" (default action).
  - `public struct PermissionsSettingsView: View { public init(center: PermissionCenter) }` — `Form { PermissionsList }` plus a footer: "macOS asks on behalf of: <responsiblePath's app name>" when known, and "Checked <relative time>".
  - `@MainActor public final class PermissionsWindowController: NSWindowController` with `public static func present(appName: String, center: PermissionCenter)` (reuses one window; brings it front with `NSApp.activate`) and `public static func presentIfNeeded(appName: String, center: PermissionCenter, defaults: UserDefaults = .standard)` (does nothing unless `PermissionsOnboarding.shouldShow`; calls `markShown` when the window closes by Continue, Skip or the close button).

- [ ] **Step 1: Failing render test.** `ViewSnapshotTests.testRowsRenderEveryState` (`@MainActor`): build a `PermissionCenter` with a `FakeSource` giving one requirement per status (granted camera, denied microphone, notDetermined contacts, unknown automation with two targets and a note, helper-origin screen recording with `appURL: URL(fileURLWithPath: "/System/Applications/Calculator.app")`), `await center.refresh()`, host `PermissionsOnboardingView` and `PermissionsSettingsView` in an `NSHostingView` 560 wide under both `.aqua` and `.darkAqua`, `layoutSubtreeIfNeeded()`, and assert `fittingSize.height > 200`; write a PNG of each to `$TEST_UNDECLARED_OUTPUTS_DIR` (via `bitmapImageRepForCachingDisplay` + `cacheDisplay`) for eyeballing. No `MacTestSupport` (see Task 1).
- [ ] **Step 2: Run to see it fail** → FAIL.
- [ ] **Step 3: Implement the views.** Follow system styling (no custom palette); SF Symbols from `MacPermission.symbolName`.
- [ ] **Step 4: Run tests** → PASS; open the PNGs from the test outputs (`bazel-testlogs/packages/macos-permissions/swift/MacPermissionsTests/test.outputs/outputs.zip`) and look at them: every state readable in light and dark.
- [ ] **Step 5: Commit** — `-m "feat(macos-permissions): onboarding step, settings view and window"`

---

### Task 6: Land the package

- [ ] Run `bazel run //:tidy` (memory: CI tidy includes shfmt), `bazel run //tools/format`, `aspect lint //packages/macos-permissions/...`, the license add helper, and `bazel run //tools/conformance` if it exists for packages; fix anything.
- [ ] `bazel run //tools/git:push -- --agent wren`, then `bazel run //tools/agent-app -- pr-create --agent wren --title "feat(macos-permissions): shared Mac permissions step" --body-file <file>` (body: what, why, how verified, link the spec; ends with the Claude Code line).
- [ ] Scout review (subagent `scout`), fix every finding with a test, re-review, `pr-enqueue`, `//tools/watch-pr`, `//tools/pipeline-status`.
