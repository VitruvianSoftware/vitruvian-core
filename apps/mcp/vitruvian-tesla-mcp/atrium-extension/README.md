# Vitruvian Tesla Atrium Extension (`dev.vitruvian.tesla`)

A Protocol 2 Vitruvian Atrium extension written in Go on `//packages/vitruvian-sdk/go/toolkit`. It shares your existing `~/.config/vitruvian/tesla-mcp/` keys, OAuth tokens, wake budget, and `audit.log` with `teslactl`.

## Features

- **Closed-island status (`contributes.status`):** Shows battery percentage beside a car indicator when charging, conditioning, or needing attention—updated from cached reads and commands without waking a sleeping car in the background.
- **Dynamic Island panel (`tesla`):** Shows battery, range, charging state, cabin temperatures, and lock/Sentry status with 1-click climate, lock, charging, trunk/window closing, target temp/charge-limit pickers, destination input, and two-step confirmations for security-sensitive actions (unlock, open trunk/frunk, vent windows, open charge port, Sentry off).
- **Command Bar & Shortcuts:** `refreshStatus`, `startClimate`, `stopClimate`, `lockDoors`, `startCharging`, `stopCharging`, `flashLights`, and `sendClipboardNav`.

## Build & Verify

```bash
bazel build //apps/mcp/vitruvian-tesla-mcp/atrium-extension:tool-folder
bazel test //apps/mcp/vitruvian-tesla-mcp/atrium-extension/...
```

To add it in Vitruvian Atrium, open **Settings -> Extensions -> Add from Folder…** and select `bazel-bin/apps/mcp/vitruvian-tesla-mcp/atrium-extension/built/vitruvian-tesla` (or install into `~/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.tesla`).
