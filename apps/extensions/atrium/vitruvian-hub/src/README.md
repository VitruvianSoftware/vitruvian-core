# Src

## Overview

Component package providing implementation for `apps/extensions/atrium/vitruvian-hub/src`.

## Interface

- Internal implementation components (`main.rs`, `supervisor.rs`, `runtime.rs`, `http_local.rs`, `sha256.rs`)

## Invariants

- Atrium JSON-RPC handlers never block on network I/O, Python provisioning, or Cast discovery.
- Every block ID in `ui/render` satisfies `^[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)*$`.

## Side Effects

- `[runtime.rs]`: downloads pinned `uv` via `/usr/bin/curl` and installs hash-locked Python 3.12 wheels into `ToolData/dev.vitruvian.hub/runtime/`.
- `[supervisor.rs]`: spawns `python -m dashhub --managed` and communicates over loopback TCP (`127.0.0.1`).

## Verification

- Run: `bazel test //apps/extensions/atrium/vitruvian-hub:vitruvian_hub_unit_test`
