# Upstream tinkerglass Sync Runbook

This runbook describes how to sync `apps/embedded/tinkerglass/` with upstream [`tinkerglass-org/tinkerglass`](https://github.com/tinkerglass-org/tinkerglass) and land the update on `main`. It is enrolled in [`docs/guides/upstream-sync.md`](../../../docs/guides/upstream-sync.md) so Antigravity's `Weekly Upstream Projects Sync` automation (`weekly-atrium-extensions-sync`, Mondays at 07:30 `America/Los_Angeles`) runs it automatically alongside sibling upstream-backed projects.

[`UPSTREAM.md`](./UPSTREAM.md) records the pinned commit and monorepo integration notes. [`local-changes.tsv`](./local-changes.tsv) is the machine-checked ledger of every difference between `apps/embedded/tinkerglass/` and the pinned upstream tree. Always follow [`AGENTS.md`](../../../AGENTS.md).

## Goal

Bring `apps/embedded/tinkerglass/` to upstream `tinkerglass`'s latest `main` while preserving every monorepo-only file (`BUILD`, `version.bzl`, `OWNERS`, `catalog-info.yaml`, `release-please-config.json`, `.release-please-manifest.json`, `UPSTREAM.md`, `SYNC.md`, `local-changes.tsv`, `host_tools/`) and keeping `upstream_test`, `version_test`, `publish_test`, and `release_zip` green.

## Where the work happens

1. Start from the latest `origin/main` in a dedicated worktree:
   ```sh
   bazel run //tools/worktree -- feat/tinkerglass-sync-YYYYMMDD
   ```
2. If an open PR already syncs `tinkerglass` (title starting with `feat(tinkerglass): sync upstream`), drive that PR to merged before opening another.
3. Commit with `bazel run //tools/git:commit` and push with `bazel run //tools/git:push` (pass `--agent <you>` locally when agent keys exist).

## Steps

### 1. Check upstream status and drift

```sh
bazel run //apps/embedded/tinkerglass:track_upstream -- status
```

- If it reports 0 commits behind and 0 drift, stop: `tinkerglass` is caught up.
- If it reports unlisted drift, reconcile it first (explain intentional monorepo changes in `local-changes.tsv`, or revert unintended edits).

### 2. Sync upstream source

```sh
bazel run //apps/embedded/tinkerglass:track_upstream -- sync --report /tmp/tinkerglass-sync.md
```

Read `/tmp/tinkerglass-sync.md` carefully:
- Resolve any merge conflicts while preserving upstream AGPL-3.0-or-later headers verbatim and keeping monorepo files intact.
- Search for leftover `<<<<<<<` conflict markers under `apps/embedded/tinkerglass/`.
- Check whether upstream added files under `.github/` (covered by `.github/` `deleted` prefix) or updated `package.json` version:
  - If upstream bumped `package.json`'s `version`, keep `.release-please-manifest.json` and `version.bzl` aligned or document intentional monorepo version divergence in `local-changes.tsv`.
- Update the pinned commit SHA and date in `UPSTREAM.md`.

### 3. Verify before committing

```sh
bazel run //apps/embedded/tinkerglass:track_upstream -- check
bazel test \
  //apps/embedded/tinkerglass:upstream_test \
  //apps/embedded/tinkerglass:publish_test \
  //apps/embedded/tinkerglass:version_test \
  //apps/embedded/tinkerglass:test
bazel build //apps/embedded/tinkerglass:release_zip
bazel run //tools/license:check
bazel run //tools/license:verify
```

### 4. Commit, open PR, and land

1. Commit as `feat(tinkerglass): sync upstream to <short-sha>` with a summary of upstream commits landed and verification results.
2. Open and enqueue the PR via `bazel run //tools/agent-app -- pr-create --agent <you>` and `pr-enqueue --agent <you>` (`wren` for Antigravity's automation), monitor with `bazel run //tools/watch-pr -- <pr#>`, confirm `bazel run //tools/pipeline-status -- <pr#>` exits `0`, and remove the worktree once landed (`bazel run //tools/worktree -- --remove <branch> --delete-branch`).
