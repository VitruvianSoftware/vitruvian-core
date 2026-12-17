# License

## Overview
Subsystem blueprint grouping child modules under `tools/license`.

The licence-header gates:

- `bazel run //tools/license:add` writes missing MIT headers (addlicense).
- `bazel run //tools/license:check` fails when a header is missing (addlicense
  `-check`: presence only).
- `bazel run //tools/license:verify` fails when a header that is present is
  not a complete MIT + VitruvianSoftware header (full text or the SPDX short
  form), or an app's `LICENSE` is not MIT + VitruvianSoftware. See
  [src/README.md](./src/README.md).

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for tools/license/src.
