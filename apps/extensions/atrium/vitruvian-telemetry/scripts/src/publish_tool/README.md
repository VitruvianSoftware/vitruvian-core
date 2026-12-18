# Publish Tool

## Overview
The `:publish-tool` release packager for `apps/extensions/atrium/vitruvian-telemetry`. It only describes
this extension (`EXTENSION`); the program is `atrium_extension_scripts::publish` in
[`//packages/atrium-extension-scripts`](../../../../../../../packages/atrium-extension-scripts/README.md).

## Interface
- `[lib.rs:EXTENSION]`
- `[lib.rs:derive_version]`
- `[lib.rs:run]`

## Invariants
- `derive_version("vitruvian-telemetry-v1.2.3") == "1.2.3"`
- unknown CLI flags return exit code 2 (`atrium_extension_scripts::publish::run`)

## Side Effects
- Invokes `bazel build`, `file`, `zip`, `sha256sum` or `shasum`, and `gh release upload` (unless `--dry-run` or no `TAG`)

## Verification
- Run: `bazel test //apps/extensions/atrium/vitruvian-telemetry:publish_tool_lib_test //packages/atrium-extension-scripts:atrium_extension_scripts_test`
