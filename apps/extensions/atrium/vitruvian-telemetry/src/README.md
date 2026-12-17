# Src

## Overview
Component package providing the native Rust Atrium Protocol 2 tool implementation for `apps/extensions/atrium/vitruvian-telemetry/src`.

## Interface
- Protocol 2 external tool binary (`bin/tool`) wired via `vitruvian_tool_kit` and `antigravity_telemetry_lib`.

## Invariants
- Never prints to stdout (stdout is the JSON-RPC link with Vitruvian Atrium).
- Runs in dry-run mode outside `Application Support` unless `VITRUVIAN_TELEMETRY_LIVE=1` is set.

## Side Effects
- Spawns one background exporter thread (`vitruvian-telemetry-exporter`) in live mode.
- Reads local transcript JSONL files, updates `~/.gemini/antigravity/.telemetry_state.json`, and POSTs OTLP payloads to the configured collector endpoint.
- Retires legacy Python `com.google.antigravity.telemetry` LaunchAgents on live startup.

## Verification
- Run: `bazel test //apps/extensions/atrium/vitruvian-telemetry/...`
