# Syncing Upstream Freefall

Vitruvian Pilot tracks `walidboulanouar/freefall` (`upstream/`) via
`//packages/upstream-track`. Vendored: Freefall's Swift client
(`app/Sources/FreefallCore/`, `app/Sources/FreefallClient/`), its protocol
(`protocol/`), its Rust brain crates (`clients/protocol/`,
`clients/brain/{pycompat,gate,lines}/`) and `LICENSE`; everything else is a
`deleted` row in `local-changes.tsv`. Always follow [`AGENTS.md`](../../../../AGENTS.md) and the
umbrella weekly sync entrypoint [`apps/extensions/atrium/SYNC.md`](../SYNC.md).

Upstream changes far more often in the parts Pilot does **not** vendor (the
Python brain, its tests, the Rust clients). Those still show up in the sync
report through `watch_hints` in `BUILD`. A sync that only touches excluded
paths needs no code change, but read each hint: it says what Pilot has to
port or decide.

## Routine Sync

1. Start from an isolated worktree off `origin/main` (if an open sync PR already exists, check out its branch instead; in a shallow cloud session, run `git fetch --unshallow origin` in the main checkout first and extend `<assigned>`):
   ```sh
   # In a cloud session (main checkout on <assigned>):
   bazel run //tools/worktree -- <assigned>-pilot
   # Or locally:
   bazel run //tools/worktree -- feat/vitruvian-pilot-sync-YYYYMMDD
   ```
2. Check upstream drift and behind commits. If `0` behind and `0` drift, stop. Fix pre-existing drift in its own commit first:
   ```sh
   bazel run //apps/extensions/atrium/vitruvian-pilot:track_upstream -- status
   ```
3. Preview and apply the sync to `upstream/` with a report:
   ```sh
   bazel run //apps/extensions/atrium/vitruvian-pilot:track_upstream -- sync --dry-run
   bazel run //apps/extensions/atrium/vitruvian-pilot:track_upstream -- \
     sync --report /tmp/vitruvian-pilot-sync.md
   ```
4. Resolve any `<<<<<<<` markers, keeping upstream's fix and each row's `why`.
   Refresh `patches/*.patch` (none yet) and update `UPSTREAM.md` with the new
   pinned commit, tree and sync date.
5. Act on the report's hints:
   - **`app/Package.swift`**: upstream changed how its client builds (a new framework, a language mode, the macOS floor). Mirror it in `BUILD`'s `:FreefallCore` / `:FreefallClient` and re-run `:minos_test`.
   - **`protocol/`**: the wire contract changed. Pilot's Rust brain and `PilotToolCore` must speak the new version.
   - **`src/freefall/`, `tests/`**: upstream's Python brain changed. Re-record the oracle the Rust brain is held to, and port the behaviour or record why not, in the PR description:
     ```sh
     uv venv /tmp/ff && uv pip install --python /tmp/ff/bin/python /tmp/freefall-at-new-base pillow
     /tmp/ff/bin/python -I apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/record_dry_run_session.py \
       /tmp/freefall-at-new-base/protocol/freefall-protocol.v1.json \
       apps/extensions/atrium/vitruvian-pilot/brain/tests/fixtures/dry_run_session.json
     bazel test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_parity_test
     ```
   - **`clients/brain/`, `clients/protocol/`**: vendored upstream Rust; the sync merges it. Run every `freefall_*_test` and `:pilot_brain_parity_test`. A new crate under `clients/brain/` ports more of the brain: vendor it (and drop Pilot's own copy of that logic) or record why not.
   - **New top-level upstream path**: decide whether to vendor it or add a `deleted` row; never leave a path unlisted.
6. Check that no Freefall brand asset entered `upstream/`: no images, icons, `assets/` or `app/Resources/` (`:upstream_test` fails if those rows go missing).
7. If upstream added user-visible text that names Freefall in a file Pilot shows, see `UPSTREAM.md` → Branding.

## Verification Gate & Opening the PR

Run all Linux-safe checks locally (including in Ubuntu cloud routine sessions) before committing, confirming every exit status is `0`:

```sh
bazel run //apps/extensions/atrium/vitruvian-pilot:track_upstream -- check
bazel test //apps/extensions/atrium/vitruvian-pilot/...
bazel run //tools/license:check
bazel run //tools/license:verify
bazel run //tools/dupcheck -- --diff origin/main...HEAD --strict
bazel run //:tidy
```

On macOS, also build upstream's Swift and run the Swift, conformance and minos checks before pushing (in Ubuntu cloud sessions, verify these on the PR's `xcode-27` mac-tools jobs, scanning logs for `\.swift:[0-9]+:[0-9]+: error`, `FAILED`, or `failed to build`):

```sh
bazel test --config=macos-app --nocache_test_results \
  //apps/extensions/atrium/vitruvian-pilot:PilotToolCoreTests \
  //apps/extensions/atrium/vitruvian-pilot:vitruvian_pilot_test \
  //apps/extensions/atrium/vitruvian-pilot:minos_test
bazel build --config=macos-app //apps/extensions/atrium/vitruvian-pilot:tool-folder
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- \
  validate bazel-bin/apps/extensions/atrium/vitruvian-pilot/built/vitruvian-pilot
```

Then commit, push, open, and monitor the PR through the sanctioned Bazel targets (always use `feat(vitruvian-pilot):` so `release-please` cuts a release and updates the Atrium catalog automatically):

- **Local session (agent keys available):**
  ```sh
  bazel run //tools/git:commit -- --agent <you> -F /tmp/vitruvian-pilot-commit.msg \
    apps/extensions/atrium/vitruvian-pilot
  bazel run //tools/git:push -- --agent <you>
  bazel run //tools/agent-app -- pr-create --agent <you> \
    --title "feat(vitruvian-pilot): sync upstream Freefall to <short-sha>" \
    --body-file /tmp/vitruvian-pilot-sync.md
  bazel run //tools/agent-app -- pr-enqueue --agent <you> <pr#>
  bazel run //tools/watch-pr -- <pr#>
  ```
- **Cloud session (keyless; no Bitwarden):** commit with `feat(vitruvian-pilot): sync upstream Freefall to <short-sha>` and full body in `/tmp/vitruvian-pilot-commit.msg` via `bazel run //tools/git:commit -- -F /tmp/vitruvian-pilot-commit.msg --all`, then `bazel run //tools/git:push` (auto-opens and auto-enqueues the PR via `agent-pr-open` and `agent-pr-automerge`), monitor CI until squashed onto `main`, confirm `bazel run //tools/pipeline-status -- <pr#>` exits `0`, and remove the worktree (`bazel run //tools/worktree -- --remove <branch> --delete-branch`).
