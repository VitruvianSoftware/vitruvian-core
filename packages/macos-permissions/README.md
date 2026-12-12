# MacPermissions

## What it gives you

A shared way for a macOS app to say which privacy permissions it needs and why, and to show whether each one is on right now. Reading the status never pops a system dialog: the package looks, it does not ask. Asking happens only when the person clicks a row's "Allow…" button.

- **Model.** `MacPermission` (the 18 permissions, each with the name people see, an SF Symbol, the System Settings pane, and the Info.plist usage keys it needs), `PermissionStatus` (granted, denied, not asked yet, unknown) and `PermissionRequirement` (one permission an app needs, with the reason to show).
- **Live status.** `PermissionCenter` holds the rows and their statuses. It re-checks when macOS says a permission changed (the `com.apple.tcc.access.changed` notification), when the app comes to the front, and every second while a permissions view is on screen, so a grant shows at once. A row still being checked is never checked twice at once: a tick skips it, and a change or activation has it checked once more when that check ends, however many came meanwhile. With fresh readings on, that is about one child process a second while a view is open, and usually one at a time: the read after an ask can briefly overlap a tick's. Each row updates as soon as its own check answers, so a slow one (the Local Network check can take 2 seconds) never holds up the rest. An app should turn on fresh readings (below), or a permission switched on after the first check won't show.
- **Automation answers are remembered.** macOS can only check Automation for a target app that is running. So each answer seen (a check while the target runs, or the result of asking) is kept in the app's `UserDefaults` under `MacPermissions.automation.<bundle ID>`, and a target that isn't running shows its last answer with its age ("Music: allowed as of 2 days ago"). Asking skips a target last known to be allowed, so it isn't opened again. A remembered answer can go stale: if the person changes it in System Settings while the target is closed, the row shows the old answer until the target runs again. So when one of your own Apple Events fails with -1743 (`errAEEventNotPermitted`), call `LocalStatusSource.recordAutomationAnswer(.denied, for: bundleID, in: defaults)`.
- **Two places a status comes from.** `LocalStatusSource` checks this app's own permissions. `HelperStatusSource` reads them from a helper process that holds its own (a background agent): one fetch per refresh, given up after 2 seconds so a stuck helper can't freeze the rows.
- **Views.** A first-run window (`PermissionsWindowController`), a Settings section (`PermissionsSettingsView`), and the rows they share. Each row has at most one button: "Allow…" when macOS can still ask, "Open Settings" when only System Settings can change it. Automation rows offer "Allow…" even when the target apps aren't running (it opens each one hidden, asks, and quits it). Full Disk Access rows show the app's icon to drag into the Settings list, since macOS never asks for that one. Presenting the first-run window while it is open brings it to the front; if the app has replaced its `PermissionCenter` since, the same window shows the new center's rows. The window, where it is, its termination hold and its `onClose` stay, so `present` returns the same window and nothing closes. That includes a `presentIfNeeded` callback: when the window closes it marks the old center's permissions as shown, not the new center's.
- **The window docks beside System Settings.** The first-run window is a floating panel that never takes focus. When a row opens a System Settings pane (`PermissionCenter.settingsPaneOpened` says which), the panel waits for System Settings' window to finish opening, moves in beside it and follows it, so the person can drag the app into the list with the panel in view. It hides while other apps' windows cover System Settings. It never disappears for good: when System Settings closes, the panel goes back to where it was and stops following, and while System Settings is minimised or on another Space the panel waits there and docks again when it comes back. If the person moves the panel, it stays where they put it. Finding the window reads only window positions and owners from the window list, so it needs no Screen Recording or Accessibility permission. On macOS 27.3 and later it moves beside the Open panel that System Settings' "+" button shows. It waits at most 10 minutes for an off-screen System Settings window to come back.
- **The panel shows what to drag, and where.** While the pane last opened is Full Disk Access, Screen Recording or Accessibility and that row isn't on, the panel shows the app's icon to drag (the helper's for a helper's row) and what to do with it: before macOS 27.3, drag it into the list or click "+" and choose the app; from 27.3, three numbered steps through "+" and the Open panel, which tick off as the Open panel appears and as the icon is dropped into it (whether or not the panel is docked). Both also say to switch the app on if it is in the list already. A `denied` row gets the icon too: macOS reports Full Disk Access as not allowed whether or not the app is listed, and can keep a denied Accessibility record for an app the list doesn't show, so `denied` never means "listed". While the icon is dragged, every screen is dimmed except the drop target (the list, or the Open panel from 27.3), and the panel rises above the dim until the drag ends.
- **A ghost shows where to drop it.** While the person isn't dragging the icon, a see-through copy of it, held by a closed-hand cursor, flies in a loop from the panel's icon to the drop spot: into the list before macOS 27.3 (its centre, or 130 pt below its top if that is higher), into the Open panel from 27.3. It runs only while the panel is on screen and uncovered and there is somewhere to drop, and it stops as soon as a real drag starts. If that drag ends with the permission still off, it comes back 2 seconds later. While System Settings isn't running it looks for it once a second instead of ten times. It draws in a click-through overlay that covers just its path and never takes focus.
- **The notifications prompt is pointed out.** When the person clicks "Allow…" on this app's own Notifications row and macOS hasn't asked before, the window brings the app forward (so macOS shows the prompt now, as this app's) and dims every screen except the top-right corner where macOS shows its banner, with a ring around it and "Click Options, then Allow" under it. macOS doesn't say where the banner is, so its place comes from its size on each macOS version. The dim goes once the person answers, when they click anywhere outside the ring, or when the window closes.

## When to use it

- A macOS app that needs one or more privacy permissions and wants to show people a checklist up front, with live status and the right button for each.
- Vitruvian Speaker, Courier, Code and the Remote menu app use all of it.
- Vitruvian Atrium uses part of it: it keeps its own localized permissions screens and borrows only the Local Network check and ask (`LocalStatusSource`, `LivePermissionAsker`).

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
// Likewise a feature that sends Apple Events records what it learned:
//     LocalStatusSource.recordAutomationAnswer(.granted, for: "com.apple.Music", in: .standard)
```

## Helper rows that can ask

A helper row only opens System Settings by default, because this app can't make macOS ask on the helper's behalf. If the helper can show the dialog itself, say so with `helperCanAsk: true` and give the asker a way to reach the helper:

```swift
PermissionRequirement(
    .desktopFolder, reason: "Lets Claude read files on your Desktop.",
    origin: .helper(appURL: Agent.bundleURL), helperCanAsk: true)

struct AgentAsker: PermissionAsker {
    let live = LivePermissionAsker()
    func ask(_ requirement: PermissionRequirement) async { await live.ask(requirement) }
    func openSettings(_ permission: MacPermission) { live.openSettings(permission) }
    // True when the helper took the ask. False opens System Settings instead.
    func askHelper(_ requirement: PermissionRequirement) async -> Bool { await Agent.ask(requirement.permission) }
}
```

Such a row shows "Allow…" only while its status is "not asked yet". After a "No", or when the status can't be read, it is "Open Settings" again, because macOS never asks twice. While `askHelper` runs the row is in `PermissionCenter.asking`, and the row is read again afterwards. Asks go one at a time (the helper takes one request at a time, and two macOS dialogs shouldn't stack), so while any row is asking (`PermissionCenter.isAnyAsking`) every "Allow…" button is disabled, this app's own rows included, and `request` ignores a second ask. "Open Settings" buttons on the other rows still work. `askHelper` must return in bounded time (give up after a timeout and return `false`): while it runs, the row stays in `asking` and every "Allow…" stays off. `askHelper` defaults to returning `false`, and `helperCanAsk` to `false`, so an app that sets neither never asks through a helper.

An app that sets neither still gets the changes made for Vitruvian Relay's setup window:

- The rows are re-checked every second while a permissions view is on screen, not every 2 seconds.
- The first-run window is a floating panel that never activates the app, and docks beside System Settings when a row opens it (above).
- Asks go one at a time for this app's own rows too: while one row asks, every "Allow…" is disabled.
- `PermissionsWindowController.present` returns the window (`@discardableResult`, so existing calls compile unchanged), so an app that lives only while it is open can watch for it closing.
- `present` brings the window to the front without activating the app, both when it opens and when it is open already.
- While the panel exists it holds off automatic and sudden termination, so an app that quits after its last window closes isn't ended while the panel hides behind other windows.

**Every row's usage keys must be in your Info.plist.** Without one, macOS kills the app the moment it asks for camera, microphone, contacts and the like. The package won't ask for a row whose key is missing (it opens Settings instead, and the row's note names the key), but the row is still broken. Check it in a test:

```swift
func testInfoPlistCoversEveryPermissionRow() throws {
    let plist = try XCTUnwrap(NSDictionary(contentsOf: appInfoPlistURL) as? [String: Any])
    XCTAssertEqual(missingUsageDescriptionKeys(for: AppPermissions.all, infoDictionary: plist), [])
}
```

Apps signed with the hardened runtime also need an entitlement for some usage strings (Automation, camera, microphone, contacts, calendars, location, photos). Without it macOS refuses the prompt silently. `missingHardenedRuntimeEntitlements(infoDictionary:entitlements:)` returns the ones your signature lacks; assert it is empty in the same test, with your `.entitlements` file loaded as a dictionary.

## Fresh readings

Inside a process launched as an app, macOS answers most status reads from a cache it fills on the first read. Measured on macOS 27.2: in five reads from an app, only the first reached macOS's permission service (tccd); a bare command-line tool reached it all five times. Even a grant made through the app's own prompt doesn't clear it, so the row stays grey until the app restarts. A new process has no cache, and macOS still counts the app as responsible for it, so it gets the app's current answers. With fresh readings on, each refresh starts one short-lived copy of the app's own executable, which reads the plain rows (`MacPermission.hasPlainCheck`: all but Automation, Local Network and notifications, which reach the system every time), prints them and exits. If a child fails, prints anything else, or is killed for taking over 5 seconds, those rows are read in the app for that refresh; the window keeps showing the last status while it waits, so a slow child only delays an update. Five seconds leaves room for the first launch of a large app just installed or updated, while macOS scans it. A child that prints more than 64 KiB is killed, and that counts as a failure. After two failed child reads in a row the app stops starting children until it restarts, and logs why once. A good read resets the count, and a failure counts only if its read started at least 5 seconds after the last counted one's, so reads that overlap it (an Allow click during a refresh, or a second window polling at another time) never count twice.

Two steps, in this order:

```swift
// 1. First thing in main, before any UI. In a probe launch it prints and exits.
@main
enum Main {
    static func main() {
        PermissionProbe.runIfRequested()
        ExampleApp.main()  // your App, without its own @main
    }
}

// 2. Then read through it.
let permissions = PermissionCenter(
    requirements: AppPermissions.all, local: LocalStatusSource(freshReads: .thisApp),
    helper: AppPermissions.helper)
```

Don't do step 2 without step 1. The first two refreshes would each start a second copy of the whole app, killed after 5 seconds; then the app logs that `PermissionProbe.runIfRequested()` likely isn't called first in `main`, and from then on statuses are read in the app and stop updating live. The child's environment carries `PermissionProbe.environmentVariable` (`MACPERMISSIONS_PROBE`) set to `"1"`, for code that runs before `runIfRequested`. A process with it set never starts a child of its own, so a copy can't start further copies.

## Depend on it

`//packages/macos-permissions:MacPermissions`

Apps that build with SwiftPM carry a copy of this folder beside themselves and depend on it by path (`.package(path: ".../packages/macos-permissions")`, product `MacPermissions`). SwiftPM names a path dependency after its folder, so the Swift package sits at the folder's root: it is `macos-permissions` both here and in the mirrors. `Package.swift` lists the same targets as `BUILD`. A source file added to the folder is built by both or by neither.

A Rust crate for helpers written in Rust, when one is added, goes in `rust/` beside the Swift package, as other languages do in `packages/vitruvian-sdk`.

## Constraints

- Apple/macOS toolchain only (`APPLE_TOOLCHAIN_ONLY`); build with `--config=macos-app`.
- Swift 6 language mode.
- Apple frameworks only, no third-party dependencies: Foundation, AppKit, SwiftUI, Combine, AVFoundation, Contacts, EventKit, Photos, Speech, CoreBluetooth, Network, IOKit, UserNotifications, ApplicationServices, CoreGraphics, os and notify (the system's notification library, for macOS's permissions-changed signal).
- One private framework, loaded at run time: the file-access checks (Full Disk Access, Desktop, Documents, Downloads) call `TCCAccessPreflight` from `TCC.framework` through `dlopen`. Apple does not document it and could change it; if it is missing or answers something the package doesn't recognise, the row reads "Can't check", never a guess.
- Requirement IDs must be unique: `PermissionCenter` stops the app on a repeat (pass `id:` to list one permission twice).
- No app-specific assumptions: no bundle IDs, product names or features live in the package.
