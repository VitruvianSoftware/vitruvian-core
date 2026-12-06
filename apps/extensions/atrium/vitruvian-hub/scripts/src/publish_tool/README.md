# Publish Tool

## Overview
Component package providing implementation for `apps/extensions/atrium/vitruvian-hub/scripts/src/publish_tool`.

## Interface
- `[lib.rs:Config]`
- `[lib.rs:derive_version]`
- `[lib.rs:parse_args]`
- `[lib.rs:read_manifest_version]`
- `[lib.rs:resolve_version]`
- `[lib.rs:check_manifest_version]`
- `[lib.rs:run]`

## Invariants
- `[lib.rs:365]`: `derive_version("vitruvian-hub-v1.2.3") == "1.2.3"`
- `[lib.rs:378]`: unknown CLI flags return exit code 2

## Side Effects
- Invokes `bazel build`, `zip`, `shasum`, and `gh release upload` (unless `--dry-run`)

## Verification
- Run: `bazel test //apps/extensions/atrium/vitruvian-hub:publish_tool_lib_test`
