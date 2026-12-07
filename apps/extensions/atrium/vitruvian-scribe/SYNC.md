# Syncing Upstream Handy & transcribe.cpp

Vitruvian Scribe tracks `cjpais/handy` (`upstream/`) via `//packages/upstream-track`
and `handy-computer/transcribe.cpp` (`third_party/transcribe-cpp/` + pinned dylib SHA-256s).
Always follow [`AGENTS.md`](../../../../AGENTS.md) and the umbrella weekly sync entrypoint
[`apps/extensions/atrium/SYNC.md`](../SYNC.md).

## Routine Sync (`cjpais/handy`)

1. Start from an isolated worktree off `origin/main` (if an open sync PR already exists, check out its branch instead; in a shallow cloud session, run `git fetch --unshallow origin` in the main checkout first and extend `<assigned>`):
   ```sh
   # In a cloud session (main checkout on <assigned>):
   bazel run //tools/worktree -- <assigned>-scribe
   # Or locally:
   bazel run //tools/worktree -- feat/vitruvian-scribe-sync-YYYYMMDD
   ```
2. Check upstream drift and behind commits:
   ```sh
   bazel run //apps/extensions/atrium/vitruvian-scribe:track_upstream -- status
   ```
3. Preview and apply the sync to `upstream/` with a report:
   ```sh
   bazel run //apps/extensions/atrium/vitruvian-scribe:track_upstream -- sync --dry-run
   bazel run //apps/extensions/atrium/vitruvian-scribe:track_upstream -- \
     sync --report /tmp/vitruvian-scribe-sync.md
   ```
4. Verify no Handy brand assets (`*.png`, `icons/`, `sponsor-images/`) entered `upstream/`
   and update `UPSTREAM.md` with the new pinned commit and sync date.
5. If `upstream/src-tauri/src/catalog/catalog.json` changed curated model IDs or schema:
   - Check `vitruvian-tool.json`'s `selectedModel` preference options against `catalog.json`.
   - Check whether upstream bumped `transcribe.cpp` (in Handy's `src-tauri/Cargo.toml` or `catalog.json`).

## Bumping `transcribe.cpp`

When a new `handy-computer/transcribe.cpp` release ships:

1. Download `include/transcribe.h`, `include/transcribe/vad.h`, and `LICENSE` from the new tag
   into `third_party/transcribe-cpp/`.
2. Update the version tag, URLs, and SHA-256 digests in
   `Sources/ScribeToolCore/RuntimeProvisioner.swift` and `UPSTREAM.md` for both:
   - `transcribe-native-<ver>-macos-arm64-metal.tar.gz`
   - `transcribe-native-<ver>-macos-x86_64-cpu.tar.gz`

## Verification Gate & Opening the PR

Run all Linux-safe checks locally (including in Ubuntu cloud routine sessions) before committing, confirming every exit status is `0`:

```sh
bazel run //apps/extensions/atrium/vitruvian-scribe:track_upstream -- check
bazel test \
  //apps/extensions/atrium/vitruvian-scribe:version_test \
  //apps/extensions/atrium/vitruvian-scribe:catalog_test \
  //apps/extensions/atrium/vitruvian-scribe:publish_tool_lib_test \
  //apps/extensions/atrium/vitruvian-scribe:upstream_test
bazel run //tools/license:check
bazel run //tools/license:verify
bazel run //tools/dupcheck -- --diff origin/main...HEAD --strict
bazel run //:tidy
```

On macOS, also run the Swift, conformance, and live Metal checks before pushing (in Ubuntu cloud sessions, verify these on the PR's `xcode-27` `Presubmit/vitruvian-scribe` and `CI/macos-build` jobs, scanning logs for `\.swift:[0-9]+:[0-9]+: error`, `FAILED`, or `failed to build`):

```sh
bazel test --config=macos-app --nocache_test_results \
  //apps/extensions/atrium/vitruvian-scribe:ScribeToolCoreTests \
  //apps/extensions/atrium/vitruvian-scribe:conformance_test \
  //apps/extensions/atrium/vitruvian-scribe:minos_test
bazel build --config=macos-app //apps/extensions/atrium/vitruvian-scribe:tool-folder
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- \
  validate bazel-bin/apps/extensions/atrium/vitruvian-scribe/built/vitruvian-scribe
```

If running on macOS, also re-run the offline `--transcribe-wav` Metal smoke test against a 16 kHz mono WAV fixture.

Then commit, push, open, and monitor the PR through the sanctioned Bazel targets (always use `feat(vitruvian-scribe):` so `release-please` cuts a release and updates the Atrium catalog automatically):

- **Local session (agent keys available):**
  ```sh
  bazel run //tools/git:commit -- --agent <you> -F /tmp/vitruvian-scribe-commit.msg \
    apps/extensions/atrium/vitruvian-scribe
  bazel run //tools/git:push -- --agent <you>
  bazel run //tools/agent-app -- pr-create --agent <you> \
    --title "feat(vitruvian-scribe): sync upstream Handy to <short-sha>" \
    --body-file /tmp/vitruvian-scribe-sync.md
  bazel run //tools/agent-app -- pr-enqueue --agent <you> <pr#>
  bazel run //tools/watch-pr -- <pr#>
  ```
- **Cloud session (keyless; no Bitwarden):** commit with `feat(vitruvian-scribe): sync upstream Handy to <short-sha>` and full body in `/tmp/vitruvian-scribe-commit.msg` via `bazel run //tools/git:commit -- -F /tmp/vitruvian-scribe-commit.msg --all`, then `bazel run //tools/git:push` (auto-opens and auto-enqueues the PR via `agent-pr-open` and `agent-pr-automerge`), monitor CI until squashed onto `main`, confirm `bazel run //tools/pipeline-status -- <pr#>` exits `0`, and remove the worktree (`bazel run //tools/worktree -- --remove <branch> --delete-branch`).
