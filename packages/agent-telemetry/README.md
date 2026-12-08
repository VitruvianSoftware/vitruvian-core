# agent-telemetry

Shared Swift library (`AgentTelemetry`) and macOS CLI helper (`vitruvian-telemetry`) for AI coding-agent telemetry and live quota limits.

## Overview

- **`AgentTelemetry` (`//packages/agent-telemetry:AgentTelemetry`):** Canonical `Codable` `AgentTelemetrySnapshot` schema, `0600` atomic `AgentTelemetryStore`, `AntigravityQuotaReader` (`agy usage --json` + local `language_server` fallback), and `ClaudeQuotaReader` (`claude` stream-json `get_usage` control protocol).
- **`vitruvian-telemetry` (`//packages/agent-telemetry:vitruvian-telemetry`):** Lightweight CLI helper used by Vitruvian Hub's standalone `vitruvian_telemetry` widget. Reads Vitruvian Atrium's live snapshot when fresh and falls back to live CLI quota probes when Atrium is closed or stale.

## Interface

- `AgentTelemetrySnapshot`, `ProviderTelemetry`, `QuotaWindow`, `ProviderSpend`, `RouteSpend`, `TotalSpending`, `AgentTelemetryCoding`
- `AgentTelemetryStore` (`save`, `load`, `loadLatest`, `defaultURL`, `candidateURLs`)
- `AntigravityQuotaReader` (`probeQuota`, `probeViaCLI`, `parseQuotaResponse`, `findAgyExecutable`, `cliEnvironment`, `resetCache`)
- `ClaudeQuotaReader` (`probeViaCLI`, `parseUsageResponse`, `findClaudeExecutable`, `cliEnvironment`)
- CLI: `vitruvian-telemetry snapshot [--max-age <seconds>] [--live] [--file <path>]`

## Invariants

- Apple/macOS toolchain only (`APPLE_TOOLCHAIN_ONLY`); build and test with `--config=macos-app`.
- `AgentTelemetryStore.save` writes temporary files with `0600` permissions inside `0700` parent directories and renames atomically.
- Consumers never duplicate `agy` or `claude` quota probing logic; both Vitruvian Atrium and Vitruvian Hub depend on this package.

## Verification

```sh
bazel test --config=macos-app //packages/agent-telemetry:AgentTelemetryTests
bazel build --config=macos-app //packages/agent-telemetry:vitruvian-telemetry
```
