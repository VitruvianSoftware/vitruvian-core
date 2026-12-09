# Vitruvian PagerDuty Atrium Extension (`dev.vitruvian.pagerduty`)

A Protocol 2 Vitruvian Atrium extension written in Rust on `//packages/vitruvian-sdk/kits/rust`. It is a face for [`pdctl`](../README.md): it holds no credentials and never talks to PagerDuty itself. Every read and write is a `pdctl` call, so it shares `pdctl`'s sign-in, shared `cache.json`, runbook matching and fail-closed `audit.log`.

## Features

- **Closed-island status (`contributes.status`):** `2 P1` (triggered P1s), `3 New` (triggered), `1 Ack` (only acknowledged), `On-call` (you are on call, nothing active), or nothing when idle. A failure shows `Err`. Not set up or no `pdctl` shows no mark.
- **Dynamic Island panel (`pagerduty`):** the active incidents (triggered first, P1 first) with one-tap **Ack**, **Snooze 1h** and a two-step **Resolve** (Resolve, then Confirm resolve; Cancel puts it back), a matched-runbook indicator with its autonomy, who is on call now, **Refresh** and **Open dashboard**.
- **Settings panel (`settings`):** sign-in status, region, poll interval, and the setup command (`pdctl setup --token`) when it is not set up.
- **Command Bar and Shortcuts:** `refreshIncidents`, `ackLatestIncident`, `snoozeLatestIncident` (1 hour), `openDashboard`.

The app wakes a tool only when it sends something, so the extension reads `pdctl snapshot` when it starts, when a panel opens, and after each tap or command. The poll interval Settings shows is the watcher's, which keeps the cache fresh.

## How it calls `pdctl`

`pdctl` is found, in order, at `--pdctl <path>`, `PDCTL_BIN`, `~/.local/bin/pdctl`, `/opt/homebrew/bin/pdctl`, `/usr/local/bin/pdctl`, then `PATH`. It is started with `std::process::Command` and an argv array, never a shell, and incident ids are checked (`[A-Za-z0-9_-]`, no leading `-`) and must be in the last snapshot before they are passed on.

| Need | Call |
|---|---|
| Setup state | `pdctl doctor --json` |
| Incidents and on-call | `pdctl snapshot --json` |
| Ack | `pdctl action ack <id> --json` |
| Snooze 1 hour | `pdctl action snooze <id> --duration 1h --json` |
| Resolve (after two taps) | `pdctl action resolve <id> --confirm --json` |
| Dashboard | `pdctl dashboard` |

The process sits behind a `PdRunner` trait, so the unit tests run offline against a recorded `pdctl`.

## Build & Verify

```bash
bazel build //apps/mcp/vitruvian-pagerduty-mcp/atrium-extension:tool-folder
bazel test //apps/mcp/vitruvian-pagerduty-mcp/atrium-extension/...
```

`conformance_test` runs `//packages/vitruvian-sdk:conformance` on the built folder with no `pdctl` to find. `version_test` holds `vitruvian-tool.json` to `release-please`'s layout and lockstep versions, `minos_test` checks the binary runs on Vitruvian Atrium's oldest supported macOS, and `publish-tool` packages `:tool-folder` for the release workflow.

Users install **Vitruvian PagerDuty** (`dev.vitruvian.pagerduty`) inside **Vitruvian Atrium -> Settings -> Extensions** from the signed tool catalog (published by `.github/workflows/vitruvian-pagerduty-mcp-release.yaml`).
