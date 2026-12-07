# Upstream DashHub Sync Runbook

This runbook describes how to sync `apps/extensions/atrium/vitruvian-hub/upstream/`
with upstream [`alexistb2904/DashHub`](https://github.com/alexistb2904/DashHub)
and land the update on `main`.

[`UPSTREAM.md`](./UPSTREAM.md) records the pinned commit, vendored scope, and
local patches (`patches/`). [`local-changes.tsv`](./local-changes.tsv) is the
machine-checked ledger of every difference between `upstream/` and the pinned
upstream tree. Always follow the repository's [`AGENTS.md`](../../../../AGENTS.md)
(use Bazel targets for all git, GitHub, and build/test operations).

## Goal

Bring `apps/extensions/atrium/vitruvian-hub/upstream/` to upstream DashHub's
latest `main` while preserving every Vitruvian Hub patch in `patches/` and
keeping `local-changes.tsv`, `upstream/web/dist/`, and
`python/requirements-{arm64,x86_64}.lock` up to date and verified green.

## Where the work happens

1. Start from the latest `origin/main` in a dedicated worktree:
   ```sh
   bazel run //tools/worktree -- feat/vitruvian-hub-sync-YYYYMMDD
   ```
2. If an open PR already syncs DashHub (title starting with
   `feat(vitruvian-hub): sync upstream`), drive that PR to merged before opening
   another.
3. Commit and push via `//tools/git:commit -- --agent <you> ...` and
   `//tools/git:push -- --agent <you>`. Open and enqueue the PR with
   `//tools/agent-app -- pr-create` and `pr-enqueue`.

## Steps

### 1. Check upstream status and drift

```sh
bazel run //apps/extensions/atrium/vitruvian-hub:track_upstream -- status
```

- If it reports 0 commits behind and 0 drift, stop — the extension is caught up.
- If it reports drift in `local-changes.tsv`, reconcile that first in its own
  commit (either document an intentional local change with its `patches/` entry
  and reason, or revert an unintended edit). Never blindly list unexplained
  drift.

### 2. Sync upstream source into `upstream/`

```sh
bazel run //apps/extensions/atrium/vitruvian-hub:track_upstream -- sync --report /tmp/vitruvian-hub-sync.md
```

Read `/tmp/vitruvian-hub-sync.md` carefully:
- Resolve any merge conflicts while preserving both upstream's behavior and the
  invariant described in `local-changes.tsv` and `patches/001..005`.
- Search for leftover `<<<<<<<` conflict markers under `upstream/`.
- Check whether upstream added any new test files (`server/test_*.py`,
  `plugins/*/test_*.py`) or non-runtime root files that should be excluded from
  the shipped bundle and added as `deleted` rows in `local-changes.tsv`.
- Re-generate any modified patch files in `patches/` so `patches/` matches the
  applied diff against the new base commit, and update the pinned commit/date
  in `UPSTREAM.md`.

### 3. Rebuild `upstream/web/dist/` when upstream `web/` changed

If the sync report flags changes under `web/` (DashHub's Preact/Vite SPA):

1. Export upstream's `web/` directory at the new pinned commit SHA into an
   isolated temporary directory outside `vitruvian-core` (so DashHub's
   TypeScript 7 frontend never touches the monorepo's pnpm workspace):
   ```sh
   TMP_WEB="$(mktemp -d)"
   CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/vitruvian-upstream-apps-extensions-atrium-vitruvian-hub"
   # Export web/ from the upstream cache at <new-sha> into "$TMP_WEB"
   git -C "$CACHE_DIR" archive <new-sha> web | tar -x -C "$TMP_WEB"
   ```
2. Build the production SPA bundle using Bazel's `pnpm`:
   ```sh
   bazel run -- @pnpm//:pnpm --dir "$TMP_WEB/web" install --frozen-lockfile
   bazel run -- @pnpm//:pnpm --dir "$TMP_WEB/web" build
   ```
3. Replace `apps/extensions/atrium/vitruvian-hub/upstream/web/dist/` with
   `$TMP_WEB/web/dist/` and remove `$TMP_WEB`.
4. Confirm `upstream/web/dist/index.html` and `upstream/web/dist/assets/` are
   present and that `web/dist/` remains listed as `added` in `local-changes.tsv`.

### 4. Refresh Python lockfiles when upstream `server/requirements.txt` changed

If the sync report flags changes to `server/requirements.txt`:

1. Inspect the diff of `server/requirements.txt` at the new pinned commit and
   update `apps/extensions/atrium/vitruvian-hub/python/requirements.in` with any
   new or bumped runtime packages needed on macOS.
2. Re-compile both hash-locked binary-wheel lockfiles (`arm64` and `x86_64`) for
   Python 3.12 using the pinned `uv` binary (matching `src/runtime.rs`):
   ```sh
   uv pip compile apps/extensions/atrium/vitruvian-hub/python/requirements.in \
     --python-version 3.12 --python-platform aarch64-apple-darwin \
     --generate-hashes --no-header \
     -o apps/extensions/atrium/vitruvian-hub/python/requirements-arm64.lock

   uv pip compile apps/extensions/atrium/vitruvian-hub/python/requirements.in \
     --python-version 3.12 --python-platform x86_64-apple-darwin \
     --generate-hashes --no-header \
     -o apps/extensions/atrium/vitruvian-hub/python/requirements-x86_64.lock
   ```
3. Verify the runtime supervisor still compiles (it embeds both lockfiles via
   `compile_data`) and that `src/runtime.rs` hash-lock verification passes.

### 5. Verify before committing

Run all checks and confirm every exit status is 0:

```sh
# 1. Upstream ledger parity (offline structural check + live check against cache)
bazel run //apps/extensions/atrium/vitruvian-hub:track_upstream -- check

# 2. All Vitruvian Hub unit, power, SDK conformance, version, minos, and upstream tests
bazel test //apps/extensions/atrium/vitruvian-hub/...

# 3. Validate the assembled extension folder with vitruvian-tool (macOS)
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- \
  validate bazel-bin/apps/extensions/atrium/vitruvian-hub/built/vitruvian-hub

# 4. Repo-wide hygiene checks
bazel run //tools/license:check
bazel run //tools/license:verify
bazel run //tools/dupcheck -- --diff origin/main...HEAD --strict
bazel run //:tidy
```

### 6. Commit, open PR, and land

1. Commit as `feat(vitruvian-hub): sync upstream DashHub to <short-sha>` with a
   summary of upstream commits landed, conflicts resolved, whether `web/dist/`
   or Python locks were rebuilt, and verification results.
2. Open the PR with `bazel run //tools/agent-app -- pr-create --agent <you> ...`,
   monitor checks with `bazel run //tools/watch-pr -- <pr#>`, enqueue once
   approved, and confirm `bazel run //tools/pipeline-status -- <pr#>` is green.
3. Clean up the worktree once landed (`bazel run //tools/worktree -- --remove <branch> --delete-branch`).
