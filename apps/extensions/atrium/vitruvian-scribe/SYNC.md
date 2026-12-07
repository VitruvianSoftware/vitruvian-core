# Syncing Upstream Handy & transcribe.cpp

Vitruvian Scribe tracks `cjpais/handy` (`upstream/`) via `//packages/upstream-track`
and `handy-computer/transcribe.cpp` (`third_party/transcribe-cpp/` + pinned dylib SHA-256s).

## Routine Sync (`cjpais/handy`)

1. Start from an isolated worktree:
   ```sh
   bazel run //tools/worktree -- sync/vitruvian-scribe-handy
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

Run the full verification suite before committing:

```sh
bazel run //apps/extensions/atrium/vitruvian-scribe:track_upstream -- check
bazel test --config=macos-app --nocache_test_results \
  //apps/extensions/atrium/vitruvian-scribe:ScribeToolCoreTests \
  //apps/extensions/atrium/vitruvian-scribe:conformance_test \
  //apps/extensions/atrium/vitruvian-scribe:minos_test \
  //apps/extensions/atrium/vitruvian-scribe:version_test \
  //apps/extensions/atrium/vitruvian-scribe:catalog_test \
  //apps/extensions/atrium/vitruvian-scribe:publish_tool_lib_test \
  //apps/extensions/atrium/vitruvian-scribe:upstream_test
bazel build --config=macos-app //apps/extensions/atrium/vitruvian-scribe:tool-folder
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- \
  validate bazel-bin/apps/extensions/atrium/vitruvian-scribe/built/vitruvian-scribe
bazel run //tools/license:check
bazel run //tools/license:verify
bazel run //tools/dupcheck -- --diff origin/main...HEAD --strict
bazel run //:tidy
```

Re-run the offline `--transcribe-wav` Metal smoke test against a 16 kHz mono WAV fixture.

Then commit, push, open, and monitor the PR through the sanctioned Bazel targets:

```sh
bazel run //tools/git:commit -- --agent <you> -m "chore(vitruvian-scribe): sync upstream handy to <sha>" \
  apps/extensions/atrium/vitruvian-scribe
bazel run //tools/git:push -- --agent <you>
bazel run //tools/agent-app -- pr-create --agent <you> \
  --title "chore(vitruvian-scribe): sync upstream handy to <sha>" \
  --body-file /tmp/vitruvian-scribe-sync.md
bazel run //tools/watch-pr -- <pr#>
```
