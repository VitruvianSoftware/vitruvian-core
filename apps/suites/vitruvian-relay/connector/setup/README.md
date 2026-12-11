# Vitruvian Desktop Relay setup window

## What it is

A small SwiftUI app that shows the shared `MacPermissions` window for the permissions the Vitruvian Desktop Relay agent needs: Desktop, Documents and Downloads folders, AppleScript, Accessibility, Screen Recording and Full Disk Access. `vrelay` ships it inside its own app, in `Contents/Helpers/`, and opens it for `vrelay permissions`.

It asks macOS for nothing itself and needs no permission of its own. It reads the agent's state with `vrelay permissions --report`. A click on a folder or AppleScript row runs `vrelay permissions --ask <key>`, so the agent raises the macOS dialog (macOS charges the dialog to the app that asks, and these have no "+" in System Settings). Accessibility, Screen Recording and Full Disk Access open their System Settings pane, where the window shows the draggable app icon.

It quits when its window closes.

## Layout

- `Sources/VrelaySetupCore/`: the rows (`VrelayRequirements`), how it runs `vrelay` (`VrelayBridge`, `CommandRunner`) and the asker (`VrelayAsker`).
- `Sources/VrelaySetup/`: the `@main` app, kept apart so the tests link without a second `main`.
- `Tests/`: the rows, the bridge and asker against a fake runner, and the real runner against `/bin/sh`.

`vrelay` is found at `../../MacOS/vrelay` from the setup app's own bundle, so the two are always the same version.

## Build and test

macOS only. Everything here is `manual` and Apple-toolchain only, so `bazel build //...` on Linux skips it.

```sh
bazel test  --config=macos-app //apps/suites/vitruvian-relay/connector/setup/...
bazel build --config=macos-app //apps/suites/vitruvian-relay/connector/setup:VitruvianDesktopRelaySetup
```

The build leaves `bazel-bin/apps/suites/vitruvian-relay/connector/setup/VitruvianDesktopRelaySetup.zip`, holding `Vitruvian Desktop Relay Setup.app` with the connector's `scripts/macos/AppIcon.icns` as its icon. The release unpacks it into `Contents/Helpers/` and signs it before the outer app (see the connector's `scripts:package`).
