# MacPermissions

## What it gives you

A shared way for a macOS app to say which privacy permissions it needs and why, and to show whether each one is on right now. Reading the status never pops a system dialog: the package looks, it does not ask. Asking happens only when the person clicks a row's "Allow…" button.

- **Model.** `MacPermission` (the 18 permissions, each with the name people see, an SF Symbol, the System Settings pane, and the Info.plist usage keys it needs), `PermissionStatus` (granted, denied, not asked yet, unknown) and `PermissionRequirement` (one permission an app needs, with the reason to show).
- **Live status.** `PermissionCenter` holds the rows and their statuses. It re-checks every 2 seconds while a permissions view is on screen and when the app comes to the front. Each row updates as soon as its own check answers, so a slow one (the Local Network check can take 2 seconds) never holds up the rest.
- **Two places a status comes from.** `LocalStatusSource` checks this app's own permissions. `HelperStatusSource` reads them from a helper process that holds its own (a background agent): one fetch per refresh, given up after 2 seconds so a stuck helper can't freeze the rows.
- **Views.** A first-run window (`PermissionsWindowController`), a Settings section (`PermissionsSettingsView`), and the rows they share. Each row has at most one button: "Allow…" when macOS can still ask, "Open Settings" when only System Settings can change it. Automation rows offer "Allow…" even when the target apps aren't running (it opens each one hidden, asks, and quits it). Full Disk Access rows show the app's icon to drag into the Settings list, since macOS never asks for that one.

## When to use it

- A macOS app that needs one or more privacy permissions and wants to show people a checklist up front, with live status and the right button for each.
- Vitruvian Speaker, Courier, Code and the Remote menu app use all of it.
- Vitruvian Atrium uses part of it: it keeps its own localized permissions screens and borrows only the Local Network and Bluetooth checks.
- A background helper written in Rust that holds permissions of its own uses the Rust crate (below) to check them and serve them to the app that shows them. Vitruvian Remote's Mac agent does.

## When not to use it

- Other platforms. It is macOS only (14 or later).
- Asking for a permission at a surprising moment. The package reports status; it asks only from a click on a row.
- Strings in other languages. The package's own text is English only; the reasons are the app's.

## Example

```swift
import MacPermissions

// What the app needs, in the person's words. A row with `origin: .helper` is
// read from the helper, not from this app.
enum AppPermissions {
    static let all = [
        PermissionRequirement(.microphone, reason: "To hear you when you speak."),
        PermissionRequirement(
            .automation, reason: "Pauses your music while it reads a message aloud.", isOptional: true,
            automationTargets: [AutomationTarget(bundleID: "com.apple.Music", name: "Music")]),
        PermissionRequirement(
            .localNetwork, reason: "Plays announcements on your home speakers.", isOptional: true,
            bonjourServiceType: "_googlecast._tcp"),
        PermissionRequirement(
            .screenRecording, reason: "Sends a picture of your screen to your phone.",
            origin: .helper(appURL: Agent.bundleURL)),
    ]

    // The helper serves its own report; this asks it.
    static let helper = HelperStatusSource {
        let (data, _) = try await URLSession.shared.data(from: Agent.permissionsURL)
        return try JSONDecoder().decode(HelperPermissionReport.self, from: data)
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    // One center for the whole app: the first-run window and Settings share it.
    let permissions = PermissionCenter(requirements: AppPermissions.all, helper: AppPermissions.helper)

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Shows once, and again only when a new version lists a new permission.
        PermissionsWindowController.presentIfNeeded(appName: "Example", center: permissions)
    }
}

// The Settings window's Permissions section:
//     PermissionsSettingsView(center: appDelegate.permissions)

// A feature that already browses the network on its own says so, so the Local
// Network row shows a live status without the package having to ask:
//     LocalStatusSource.markLocalNetworkAsked(in: .standard)
```

**Every row's usage keys must be in your Info.plist.** Without one, macOS kills the app the moment it asks for camera, microphone, contacts and the like. The package won't ask for a row whose key is missing (it opens Settings instead, and the row's note names the key), but the row is still broken. Check it in a test:

```swift
func testInfoPlistCoversEveryPermissionRow() throws {
    let plist = try XCTUnwrap(NSDictionary(contentsOf: appInfoPlistURL) as? [String: Any])
    XCTAssertEqual(missingUsageDescriptionKeys(for: AppPermissions.all, infoDictionary: plist), [])
}
```

## Rust helpers

A helper process holds its own permissions, and an app can't read another app's. So the helper checks them itself and serves the result; the app reads it with `HelperStatusSource`. The crate in `rust/` does the helper's half in Rust, with the standard library and nothing else.

- `screen_recording()`, `accessibility()`, `automation(bundle_id)`, `preflight(tcc_service)` and `responsible_path()`: the same checks as the Swift package, and like them they only look. Automation of an app that isn't running reads unknown.
- `Report { entries, responsible_path }` and `to_json()`: the JSON `HelperPermissionReport` decodes, `{"services":[{"service":"screen_recording","status":"granted"}],"responsible_path":"/…"}`. The service names are the `MacPermission` raw values (`service::SCREEN_RECORDING` and so on); `responsible_path` is left out when there is none.
- A check answers for the process macOS holds responsible: the helper itself when launchd starts it, but the parent app when it runs as another app's child. `responsible_path()` says which, so the app can show it.
- Off macOS every check reads unknown, so a crate that links it still builds and tests on Linux.

```rust
use macos_permissions::{self as perms, service, Report};

let report = Report {
    entries: vec![
        (service::SCREEN_RECORDING.into(), perms::screen_recording()),
        (service::FULL_DISK_ACCESS.into(), perms::preflight(perms::TCC_FULL_DISK_ACCESS)),
        (service::AUTOMATION.into(), perms::automation("com.apple.systemevents")),
    ],
    responsible_path: perms::responsible_path(),
};
let body = report.to_json(); // serve this to the app, on loopback only
```

## Depend on it

`//packages/macos-permissions:MacPermissions`

Apps that build with SwiftPM carry a copy of this folder beside themselves and depend on it by path (`.package(path: ".../packages/macos-permissions")`, product `MacPermissions`). SwiftPM names a path dependency after its folder, so the Swift package sits at the folder's root: it is `macos-permissions` both here and in the mirrors. `Package.swift` lists the same targets as `BUILD`. A source file added to the folder is built by both or by neither.

The Rust crate is `//packages/macos-permissions/rust:macos_permissions` (crate `macos_permissions`). It sits in `rust/` beside the Swift package, as other languages do in `packages/vitruvian-sdk`.

## Constraints

- Apple/macOS toolchain only (`APPLE_TOOLCHAIN_ONLY`); build with `--config=macos-app`.
- Swift 6 language mode.
- Apple frameworks only, no third-party dependencies: Foundation, AppKit, SwiftUI, Combine, AVFoundation, Contacts, EventKit, Photos, Speech, CoreBluetooth, Network, IOKit, UserNotifications, ApplicationServices and CoreGraphics.
- One private framework, loaded at run time: the file-access checks (Full Disk Access, Desktop, Documents, Downloads) call `TCCAccessPreflight` from `TCC.framework` through `dlopen`, in Swift and in Rust alike. Apple does not document it and could change it; if it is missing or answers something the package doesn't recognise, the row reads "Can't check", never a guess.
- The Rust crate uses the standard library only, no third-party crates. Its macOS checks are compiled and tested only on a Mac (`bazel test //packages/macos-permissions/rust/...`); the Linux CI runners build and test the stand-ins that read unknown.
- Requirement IDs must be unique: `PermissionCenter` stops the app on a repeat (pass `id:` to list one permission twice).
- No app-specific assumptions: no bundle IDs, product names or features live in the package.
