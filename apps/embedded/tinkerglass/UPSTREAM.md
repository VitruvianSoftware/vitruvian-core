# Upstream Tracking — tinkerglass

- **Upstream repository:** https://github.com/tinkerglass-org/tinkerglass
- **License:** AGPL-3.0-or-later (`LICENSE` preserved verbatim)
- **Pinned commit:** `8a8686f282c089e816d9dfa0ae4c3e485abd0ec9` (2026-12-21)
- **Local changes ledger:** [`local-changes.tsv`](./local-changes.tsv)
- **Sync runbook:** [`SYNC.md`](./SYNC.md)
- **Daily watch workflow:** [`.github/workflows/tinkerglass-upstream-watch.yaml`](../../../.github/workflows/tinkerglass-upstream-watch.yaml)

## Layout and Isolation

`apps/embedded/tinkerglass/` tracks the upstream `tinkerglass` repository directly (`local_subdir = ""`, `strip_mit_header = False`). Upstream source files and `LICENSE` (AGPL-3.0-or-later) are kept verbatim with no MIT header rewrites.

- `apps/embedded/tinkerglass/pnpm-lock.yaml` and `pnpm-workspace.yaml` remain isolated inside `apps/embedded/tinkerglass/` and are not merged into the monorepo root `pnpm-workspace.yaml` or `pnpm-lock.yaml`.
- Device binaries are built hermetically using Bazel's `@androidndk` (`tools/android_ndk/extension.bzl`), `@nodejs_toolchains`, and `@pnpm` via `host_tools/scripts/tg_bazel.sh`.

## Excluded Upstream Paths

- `.github/` — Upstream GitHub Actions workflows are replaced by monorepo workflows under `.github/workflows/tinkerglass*.yaml`, `delivery-tinkerglass.yaml`, and `copybara-export-tinkerglass.yaml`.

## Added Monorepo Files

- `BUILD`, `version.bzl` — Hermetic Bazel build/test/release/delivery/upstream-tracking targets.
- `OWNERS`, `catalog-info.yaml` — Monorepo ownership and Backstage catalog entry.
- `release-please-config.json`, `.release-please-manifest.json` — Release automation (`tinkerglass-vX.Y.Z`).
- `UPSTREAM.md`, `SYNC.md`, `local-changes.tsv` — Upstream tracking docs and machine-checked diff ledger.
- `host_tools/` — Hermetic Bazel runner (`host_tools/scripts/tg_bazel.sh`), release publisher (`host_tools/src/publish/`), and version lockstep test (`host_tools/src/version_test.rs`).
