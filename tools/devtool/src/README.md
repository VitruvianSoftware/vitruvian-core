# Src

## Overview
The logic for `//tools/devtool`: the allowlist, version comparison, finding and probing the copies of a tool on PATH, and the install, upgrade and status commands.

## Interface
- `[lib.rs:run]`
- `[lib.rs:parse_tools]`
- `[lib.rs:compare_versions]`
- `[lib.rs:extract_version]`
- `[lib.rs:scan_copies]`
- `[lib.rs:decide]`

## Invariants
- Only names in `tools.json` are ever installed.
- Every command is printed before it runs; `--dry-run` runs none that change the machine.

## Side Effects
- Runs `npm` and `brew` (install, uninstall, upgrade, reinstall) when asked.

## Verification
- Run: `bazel test //tools/devtool/...`
