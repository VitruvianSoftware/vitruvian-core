# Version-Pin Exceptions

Tracks every application/file that deviates from the repo's **canonical version** for a tool, and **why** — read alongside the policy in
[Application Development Principles §2.12 — One canonical version; pins are temporary](application-development-principles.md#212-one-canonical-version-pins-are-temporary).

**Policy recap.** The repo runs one canonical (latest) version per tool, declared once in its source-of-truth: `.bazelversion` (Bazel), `go.work` (Go),
`.nvmrc` (Node), the root `packageManager` (pnpm). Everything else — every `go.mod`, every Dockerfile `FROM node:`, every app's `packageManager` —
must match it. A deviation is allowed only as a **deliberate, temporary, justified** exception.

Each exception lives in two places, kept in sync by the conformance check:

- **`tools/conformance/version-pins.tsv`** — the **authoritative, machine-readable** registry the gate reads (`file`, `tool`, `pinned_value`, `review_by`, `owner`, `reason`).
- **this document** — the human-readable record of the _why_, the risk, and the removal plan.

`bazel run //tools/conformance:check` (required CI check **conformance-check**) fails on: any undeclared drift; a pin whose file has caught up to canonical (delete it);
a pin past its `review_by`; and a registry pin that is **not documented in this file**. So an exception cannot be added silently, held forever, or left undocumented.

---

## Current exceptions

### The Vitruvian SDK's Go kit: Go 1.22, not 1.26.6

- **Files:** `packages/vitruvian-sdk/go/go.mod`, `packages/vitruvian-sdk/samples/hello-go/go.mod` and `packages/vitruvian-sdk/samples/hello-panel-go/go.mod`.
- **Why:** the Go kit is published (module `github.com/VitruvianSoftware/vitruvian-sdk/go`) for other people's tools. Its `go` line is the oldest Go they may build it with, not the Go this repository builds with: on 1.26.6 every author would need 1.26.6. The samples say the same so they show what the kit needs. Bazel builds both with the canonical SDK either way.
- **Risk:** the kit using something of Go's standard library newer than 1.22. `//packages/vitruvian-sdk:go_kit_vet_test` runs `go vet` on the kit as its own module, which refuses exactly that; Bazel's build does not see it.
- **Removal:** when the kit raises its floor to the canonical Go, or the repository decides a published module's floor is not a pin. Re-justify at each `review_by` while the kit supports Go 1.22.

### Upstream tinkerglass dev container and isolated pnpm manifest (`24.11.0` / `12.23.0`)

- **Files:** `apps/embedded/tinkerglass/host/dev/Dockerfile` (`node 24.11.0`) and `apps/embedded/tinkerglass/package.json` (`pnpm 12.23.0`).
- **Why:** `apps/embedded/tinkerglass/` is an upstream-tracked AGPL-3.0 tree (`tinkerglass-org/tinkerglass`) kept verbatim against `local-changes.tsv` so three-way upstream syncs stay conflict-free. Upstream's `host/dev/Dockerfile` is only for upstream's `./tg dev test --container`, and its isolated `package.json`/`pnpm-lock.yaml` is never joined to the root pnpm workspace.
- **Risk:** Low. Bazel builds and CI (`//apps/embedded/tinkerglass:release_zip`, `:web`, `:cli`) use the monorepo's canonical `@nodejs_toolchains` and `@pnpm` toolchains via `host_tools/scripts/tg_bazel.sh`, not `host/dev/Dockerfile`.
- **Removal:** Remove once upstream `tinkerglass-org/tinkerglass` advances to canonical Node/pnpm or once `//tools/conformance` treats upstream-tracked vendored subtrees as exempt from root tool pins.

### Vitruvian Userkit's upstreams: their own pnpm, not the canonical one

- **Files:** `apps/extensions/chrome/vitruvian-userkit/upstream-stylus/package.json` and `apps/extensions/chrome/vitruvian-userkit/upstream-violentmonkey/package.json`.
- **Why:** both folders are verbatim copies of upstream source (Stylus, Violentmonkey; see `apps/extensions/chrome/vitruvian-userkit/UPSTREAM.md`). Each is built with the pnpm its `packageManager` names and its own `pnpm-lock.yaml`, outside the monorepo workspace. Editing their `packageManager` would be a local patch that every upstream sync has to carry, and the copy would no longer prove byte-identical to upstream (`track_* -- check`).
- **Risk:** none to the monorepo's own builds: neither folder is a pnpm workspace member. A pnpm bug that affects only the upstream's version would show in the Userkit build (`vitruvian-userkit-e2e.yaml`).
- **Removal:** never while Userkit vendors these upstreams; each row moves to the upstream's new version in the sync that brings it (`apps/extensions/chrome/vitruvian-userkit/SYNC.md`). Re-justify at each `review_by`.

> **Retired — `apps/suites/vitruvian-tabs/api/Dockerfile` (Node 20), removed 2026-06-25.** This was the seed exception. On review it turned out to be **vestigial**: vitruvian-tabs's API image is built by Bazel (`//apps/suites/vitruvian-tabs/api:image`, a `node_image`) whose Node version is bound to `.nvmrc` through the toolchain (`node_version_from_nvmrc`), so the standalone `node:20` Dockerfile was a pre-Bazel leftover that nothing built. It was **deleted** rather than bumped — the real build was already on canonical Node. The general lesson is below.

---

## Preventing this class of exception

The cleanest way to avoid a hardcoded-version drift is to **not hardcode the version in the Dockerfile** — source it from the canonical file instead. The repo has two build paths, both of which can do this:

- **Bazel-built images** (`node_image`, e.g. `//apps/suites/vitruvian-tabs/api:image`) already get their Node version from `.nvmrc` via the toolchain (`node.toolchain(node_version_from_nvmrc = "//:.nvmrc")` in `MODULE.bazel`). Nothing to pin — bump `.nvmrc` and every Bazel image follows. This is why vitruvian-tabs's Dockerfile was dead weight.
- **Dockerfile-built images** (e.g. `oauth-user-inspector`) parameterize the major via a build arg instead of hardcoding it:

  ```dockerfile
  # NODE_VERSION defaults to the repo canonical (.nvmrc major); CI passes it explicitly.
  ARG NODE_VERSION=22
  FROM node:${NODE_VERSION}-slim AS build
  ...
  ```

  The deploy workflow passes `--build-arg NODE_VERSION="$(cut -d. -f1 .nvmrc)"`, so CI builds always track `.nvmrc`. The conformance check resolves the `ARG NODE_VERSION` default and still enforces it equals canonical, so even the local-build default can't silently drift.

A genuine exception (an app that truly cannot run on canonical yet) is then an explicit, tracked deviation — an overridden build arg plus a registry row — not an invisible hardcoded `FROM node:<major>`.

---

## Adding an exception

1. Add a row to [`tools/conformance/version-pins.tsv`](../../tools/conformance/version-pins.tsv): `file`, `tool`, `pinned_value`, `review_by` (YYYY-MM-DD), `owner`, `reason`.
2. Add a matching entry to **Current exceptions** above — the _why_, the risk, and the removal criteria. The conformance check fails if a registry pin isn't documented here.
3. Keep `review_by` short (weeks to a few months). An exception is a temporary state with a plan to exit, not a resting place — when it expires, the check fails until you re-justify (with a fresh, shorter horizon) or remove it.

## Removing an exception

When the constraint clears, align the file to canonical, then delete **both** the `version-pins.tsv` row and the entry here. The conformance check will refuse to pass while either half is stale.
