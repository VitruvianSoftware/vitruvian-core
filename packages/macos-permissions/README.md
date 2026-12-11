# MacPermissions

## What it gives you

A shared way for a macOS app to say which privacy permissions it needs and why, and to show whether each one is on right now. Status reads never pop a system dialog: the package looks, it does not ask.

The model is `MacPermission` (the 18 permissions, with the name people see, an SF Symbol, the System Settings pane to open, the Info.plist usage keys and, for the file-access permissions, the TCC service name), `PermissionStatus` (granted, denied, not determined, unknown), and `PermissionRequirement` (one permission an app needs, with the reason to show). Status checks, a live `PermissionCenter` and SwiftUI views build on it.

## When to use it

- A macOS app that needs one or more privacy permissions and wants to show people a checklist of them up front, with live status and a button to the right Settings pane.
- The planned consumers are Vitruvian Speaker, Courier, Code and the Remote menu app.

## When not to use it

- Vitruvian Atrium's permission rows. Atrium keeps its own localized permissions system; it uses only this package's Local Network read (`LocalStatusSource`) and ask (`LivePermissionAsker`).
- Other platforms. It is macOS only (14 or later).
- Asking for a permission at a surprising moment. The package reports status; when to ask is the app's call.

## Example

```swift
import MacPermissions

let needs = [
    PermissionRequirement(.microphone, reason: "To hear you when you speak."),
    PermissionRequirement(.accessibility, reason: "To type into other apps.", isOptional: true),
]

for need in needs {
    print(need.permission.title, need.permission.settingsURL)
}
```

## Depend on it

`//packages/macos-permissions/swift:MacPermissions`

Apps that build with SwiftPM carry a copy of this folder beside themselves; `swift/Package.swift` lists the same targets as `swift/BUILD`. A source file added to the folder is built by both or by neither.

## Constraints

- Apple/macOS toolchain only (`APPLE_TOOLCHAIN_ONLY`); build with `--config=macos-app`.
- Foundation, AppKit and SwiftUI only; no third-party dependencies.
- Swift 6 language mode.
- Status reads never prompt. For the file-access permissions the status checks use the private `TCCAccessPreflight` call, which Apple does not document and could change; the package treats any result it does not recognise as `unknown`.
- No app-specific assumptions: no bundle IDs, product names or features live in the package.
