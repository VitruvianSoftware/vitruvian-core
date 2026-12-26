# Plan

## Overview
Subsystem blueprint grouping child modules under `tools/pipeline/plan`.

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for tools/pipeline/plan/src.


## How a `tools/` change is classified
`gates.rs::check_global_impact` decides whether a changed `tools/` path runs every
Presubmit unit ("global") or only what the dependency graph reaches. Anything not
listed below is global: an unknown path runs everything.

- **Not global, reaches nothing:** inert tools (`INERT_TOOLS`, `tools/repin`) and docs
  files, so docs mixed with code no longer force a sweep. Here "docs" is only Markdown
  (`*.md`) and the `DOCS_NAMES` files (`catalog-info.yaml`, `OWNERS`, `OWNERS.yaml`,
  `CODEOWNERS`): a `.txt`, `.png`, `.svg` or `.jpg` file in a global directory may be data
  a toolchain reads, so it stays global. A pip lock (`requirements*.txt`,
  `requirements/*.txt`) is a lockfile, never docs, anywhere (`is_docs_only` included).
  For `is_docs_only`, a `.txt` is docs only under a docs directory or as a license text
  (`OFL*.txt`, `LICENSE*.txt`); any other may be data.
- **Runtime wrappers (`RUNTIME_WRAPPERS`: `tools/bazel`):** not global. Every CI bazel
  call on Linux runs the wrapper, and ci.yaml's `macos-build` job runs on macOS for a
  `tools/bazel` change (it is in `//tools/ci:macos_paths`' `FIXED_TOOLS_ENTRIES`). The file
  still maps to `//tools`, so the units are whatever rdeps
  finds there (the wrapper's own test, which uses it as data).
- **Graph-scoped (`GRAPH_SCOPED_TOOLS`):** `tools/BUILD`, `src/`, `package.json` and the
  `agent-plugins/`, `apple-signing/`, `colab/`, `crates/` (not `crates/hub/`), `devtool/`,
  `dupcheck/`, `gomod/`, `maven/`, `packages-index/`, `pagerduty/`, `pnpm/`, `remote/` and
  `sentry/` packages. A change runs the tests that depend on its package (rdeps). Two kinds
  stay global: a `.bzl` file (rdeps does not follow load edges), and a BUILD file whose
  content at the planned revision, or a main-repository `.bzl` it loads, declares a
  toolchain or platform (`toolchain(`, `toolchain_type(`, `platform(`,
  `constraint_setting(`, `constraint_value(`). A BUILD file that cannot be read is global.
- **Global:** everything else, e.g. the `.bazelrc` files, `downloader.cfg`,
  `workspace-status.sh`, `tools.lock.json`, `platforms/`, `toolchains/` (except scoped
  toolchains such as `toolchains/kotlin/`), `go_deps/`, `rules_rs/`, `android_ndk/`,
  `android_sdk/`, `crates/hub/`, `testinfra/`, `apple/` and every macro-only package.

At the root, `MODULE.bazel`, `MODULE.bazel.lock`, `.bazelrc`, `.bazelversion`, `BUILD`,
`BUILD.bazel`, `gazelle_python.yaml`, `REPO.bazel` and `.bazelignore` are global.

`check_global_impact` is path-only: it counts a graph-scoped BUILD file as global because
it cannot see the file's content. The plan itself, `plan_against_older_map` and
`//tools/ci:affected_targets` call `check_global_impact_in`, which reads the checkout. The
older-map widening reads the files from git with `check_global_impact_with`.

## Which units a change wakes: per file, when the map can

The dependency map (`--emit-rdeps-map`, built on each main commit) records which
tests depend on each package. Since per-file selection it also records every
main-repo source file (`files`) and, for every unit, the packages
(`unit_packages`) and source files (`unit_files`) its targets reach: its own
`test_targets`, and the non-manual tests under its own packages.

With those, a changed file wakes a unit like this:

- **Per file:** a file the map knows (a source file at the diff base), that is no
  BUILD or `.bzl` file and resolves to exactly its own package, wakes a unit only
  if the unit's targets read it. A catalog bump (`catalog/tools.json`) no longer
  wakes `mac-tools`, which reads `catalog/src` and the public key but not the
  catalog itself.
- **Per package, as before:** everything else. BUILD and `.bzl` files (they can
  change any target in the package), files that are new since the base (a glob
  may pick them up), files no target names, and the packages the gates add (a
  scoped toolchain's users). These wake a unit when the package is one of its own,
  one its targets reach, or (Linux units) a new package under one of its own.
- **A unit the map does not describe** (its query could not be computed) keeps the
  per-package rule on every changed package.

The plan's `targets` and `affected_packages` stay per package: `build-test`
(`//tools/ci:affected_targets`) builds and tests from them, and treats an empty
target list as a reason for a full sweep. Only Presubmit's unit matrix narrows.

A map without these fields (an older one, or one whose per-file queries failed)
plans exactly as before. `bazel run //tools/pipeline/replay -- --per-file` plans
recent main commits with and without them; see its README.

