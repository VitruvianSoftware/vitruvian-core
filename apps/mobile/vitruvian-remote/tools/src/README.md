# Src

## Overview
Component package providing implementation for `apps/mobile/vitruvian-remote/tools/src`.

## Interface
- `[publish.rs:strip_version_prefix]`
- `[publish.rs:version_from_manifest]`
- `[publish.rs:version_from_build_file]`
- `[publish.rs:resolve_version]`
- `[publish.rs:run]`

## Invariants
- None

## Side Effects
- None

## Verification
- Run: `bazel test //apps/mobile/vitruvian-remote/tools/src/...`
