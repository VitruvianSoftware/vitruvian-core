# Syncing Upstream Handy & transcribe.cpp

Vitruvian Scribe tracks `cjpais/handy` (`upstream/`) via `//packages/upstream-track`
and `handy-computer/transcribe.cpp` (`third_party/transcribe-cpp/` + pinned dylib SHA-256s).

## Routine Sync (`cjpais/handy`)

1. Check upstream drift and behind commits:
   ```sh
   bazel run //apps/extensions/atrium/vitruvian-scribe:track_upstream -- status
   ```
2. Preview and apply the sync to `upstream/`:
   ```sh
   bazel run //apps/extensions/atrium/vitruvian-scribe:track_upstream -- sync --dry-run
   bazel run //apps/extensions/atrium/vitruvian-scribe:track_upstream -- sync
   ```
3. Verify no Handy brand assets (`*.png`, `icons/`, `sponsor-images/`) entered `upstream/`
   and update `UPSTREAM.md` with the new pinned commit and sync date.
4. If `upstream/src-tauri/src/catalog/catalog.json` changed curated model IDs or schema:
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
3. Run the full verification suite on macOS:
   ```sh
   bazel test --config=macos-app \
     //apps/extensions/atrium/vitruvian-scribe:ScribeToolCoreTests \
     //apps/extensions/atrium/vitruvian-scribe:conformance_test \
     //apps/extensions/atrium/vitruvian-scribe:minos_test \
     //apps/extensions/atrium/vitruvian-scribe:version_test \
     //apps/extensions/atrium/vitruvian-scribe:catalog_test \
     //apps/extensions/atrium/vitruvian-scribe:publish_tool_lib_test \
     //apps/extensions/atrium/vitruvian-scribe:upstream_test
   bazel run //tools/license:verify
   bazel run //tools/dupcheck -- --diff origin/main...HEAD --strict
   bazel run //:tidy
   ```
   and re-run the offline `--transcribe-wav` Metal smoke test.
