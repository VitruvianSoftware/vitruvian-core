# Vitruvian Telemetry Extension (`dev.vitruvian.telemetry`)

A Protocol 2 Vitruvian Atrium extension, written in native Rust on the SDK's
Rust kit (`vitruvian-tool-kit`), that embeds
[`//tools/antigravity-telemetry:antigravity_telemetry_lib`](../../../../tools/antigravity-telemetry/README.md)
to stream Antigravity, `agy`, and Claude Code transcript telemetry (OTLP metrics
and traces) to your collector in the background.

Replacing the legacy Python `session_exporter.py` LaunchAgent with this native
Rust Atrium extension eliminates the multi-gigabyte native heap leak in Apple's
Python 3.9 `SSLContext`/`_scproxy` path and adds exponential backoff with
deduplicated error logging when the collector is unreachable.

## Features

- **Background OTLP Exporter (`onLaunch`):**
  - Tails `~/.gemini/antigravity/brain/`, `~/.gemini/antigravity-cli/brain/`,
    `~/.gemini/antigravity-ide/brain/`, and `~/.claude/projects/` on a 2-second
    incremental scan loop.
  - Exports cumulative OTLP metrics (`/v1/metrics`) and tool-call spans
    (`/v1/traces`) with exponential backoff (10s to 300s) on failures.
- **Automatic Legacy Migration:**
  - On first live launch inside Vitruvian Atrium, detects and retires any legacy
    Python `com.google.antigravity.telemetry` LaunchAgent and removes stale
    `~/.gemini/hooks/session_exporter.py`.
- **Dynamic Island Panel (`telemetry`) & Closed-Island Status (`contributes.status`):**
  - Displays live collector connectivity (`Streaming`, `Retrying`, `Paused`),
    per-surface session/turn/tool/token totals, and 1-click actions (`Export
    Now`, `Backfill All Transcripts`, `Pause/Resume`).
- **Settings Panel (`settings`):**
  - Configure the OTLP collector endpoint (`endpoint`, default
    `https://otel.lab.ipv1337.dev`), pause/resume background export, toggle
    closed-island status, and manually retire a legacy LaunchAgent.

## Building & Validating

```sh
# Build the self-contained extension folder: vitruvian-tool.json and bin/tool
bazel build //apps/extensions/atrium/vitruvian-telemetry:tool-folder

# Unit tests, version/layout check, macOS minos check, and SDK conformance suite
bazel test //apps/extensions/atrium/vitruvian-telemetry/...

# Build and zip the release asset without uploading it (macOS only)
bazel run //apps/extensions/atrium/vitruvian-telemetry:publish-tool -- --dry-run
```

Outside the installed app's data folder (anything not under `Application
Support`) the tool runs dry without spawning the background exporter or touching
local transcripts/launchd, which is how the conformance suite exercises it. Set
`VITRUVIAN_TELEMETRY_LIVE=1` to run live from elsewhere.

To add the built folder in Vitruvian Atrium, open **Settings → Extensions → Add
from Folder…** and select
`bazel-bin/apps/extensions/atrium/vitruvian-telemetry/built/vitruvian-telemetry`
(or install directly under
`~/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.telemetry`).

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for apps/extensions/atrium/vitruvian-telemetry/src.
- [scripts/src/publish_tool](./scripts/src/publish_tool/README.md): Release packager for Vitruvian Telemetry.
