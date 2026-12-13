<!--
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->

# Syncing an upstream

Daily watch workflows (`vitruvian-userkit-stylus-upstream-watch.yaml`,
`vitruvian-userkit-violentmonkey-upstream-watch.yaml`) keep one issue open per upstream —
"Upstream Stylus: changes to sync", "Upstream Violentmonkey: changes to sync" — while it is
ahead of the pinned commit. To act on one (`<id>` is `stylus` or `violentmonkey`):

1. Start a branch: `bazel run //tools/worktree -- claude/userkit-sync-<id>`.
2. Merge upstream in:
   ```sh
   bazel run //apps/extensions/chrome/vitruvian-userkit:track_<id> -- sync --report /tmp/sync.md
   ```
   This three-way merges `upstream-<id>/` from the `# base` commit to upstream's head and moves
   the `# base` line. Userkit carries no patches, so a conflict means a file was edited here by
   mistake: take upstream's version.
3. Read the report's watch hints. They flag the upstream files Userkit's host depends on
   (manifests, offscreen handling, message format). For each one flagged, check the matching
   rule in `host/` or `tenants.json` still holds.
4. Build and test the result:
   ```sh
   bazel run //apps/extensions/chrome/vitruvian-userkit:build -- --out /tmp/userkit
   bazel run //apps/extensions/chrome/vitruvian-userkit:e2e -- /tmp/userkit
   bazel test //apps/extensions/chrome/vitruvian-userkit/...
   ```
   - The assembler stops on a manifest key it has no rule for: add a rule to
     `mergeManifests` in `tools/assemble.mjs`, with a test in `tests/assemble.test.mjs`.
   - It stops on two tenants shipping the same path: give the clash a rule (most likely a
     new shared file Userkit should own), never rename upstream files.
   - An end-to-end failure is a coexistence rule the upstream change broke: fix `host/`.
5. If the upstream's `packageManager` pnpm version changed, update its row in
   `tools/conformance/version-pins.tsv` to match (`bazel run //tools/conformance:check` says so).
6. Prove the copy is exact: `bazel run //apps/extensions/chrome/vitruvian-userkit:track_<id> -- check`.
7. Commit as `fix(vitruvian-userkit): sync <Upstream> to <version>` (a `fix` releases Userkit),
   push, and open the PR. The watch issue closes itself on the next run after it merges.
