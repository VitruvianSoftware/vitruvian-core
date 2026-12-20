# Weekly Upstream Extension Sync

Steps an agent follows every week to bring every upstream-backed Vitruvian Atrium extension up to its upstream's latest `main` and land it on `main`. Antigravity's scheduled automation (`Weekly Upstream Projects Sync`, sidecar `weekly-atrium-extensions-sync`) runs this every Monday at 7:30 AM (`America/Los_Angeles`) alongside non-extension components from [`docs/guides/upstream-sync.md`](../../../docs/guides/upstream-sync.md), reading runbooks from `origin/main`. Anyone can also run it by hand the same way.

The schedule and sidecar config live in James's Antigravity config, not in this repository: they hold the cron trigger and point to [`docs/guides/upstream-sync.md`](../../../docs/guides/upstream-sync.md) and this file. When you add a new upstream-backed Atrium extension to `vitruvian-core`, add one row to [the registry table](#registered-extensions) below: no new automation setup is required, and the next Monday run will pick it up automatically.

Read the repository's [`AGENTS.md`](../../../AGENTS.md), the [SOP (`docs/guides/upstream-backed-atrium-extensions.md`)](../../../docs/guides/upstream-backed-atrium-extensions.md), and each extension's own `UPSTREAM.md` and `SYNC.md` before changing anything.

## Goal

Every registered extension matches its upstream's latest commit plus only the changes its `local-changes.tsv` lists, merged on `main` with all checks green — so `release-please` → `publish-tool` → `catalog-bump` → `catalog-publish` delivers the update to **Vitruvian Atrium → Settings → Extensions** hands-off.

## Registered extensions

| Extension | Tracker target | Sync runbook | Sync PR title prefix |
|---|---|---|---|
| `vitruvian-hub` | `//apps/extensions/atrium/vitruvian-hub:track_upstream` | [`vitruvian-hub/SYNC.md`](./vitruvian-hub/SYNC.md) | `feat(vitruvian-hub): sync upstream DashHub` |
| `vitruvian-pilot` | `//apps/extensions/atrium/vitruvian-pilot:track_upstream` | [`vitruvian-pilot/SYNC.md`](./vitruvian-pilot/SYNC.md) | `feat(vitruvian-pilot): sync upstream Freefall` |
| `vitruvian-scribe` | `//apps/extensions/atrium/vitruvian-scribe:track_upstream` | [`vitruvian-scribe/SYNC.md`](./vitruvian-scribe/SYNC.md) | `feat(vitruvian-scribe): sync upstream Handy` |

> **Other upstream-tracked components repo-wide:** Non-Atrium components (`gods-eye-view`, `vitruvian-atrium`, and embedded `tinkerglass`) are registered in the central repo-wide registry [`docs/guides/upstream-sync.md`](../../../docs/guides/upstream-sync.md). If a repo-wide scheduled sync runs from this entrypoint, consult [`docs/guides/upstream-sync.md`](../../../docs/guides/upstream-sync.md) so `tinkerglass` (`//apps/embedded/tinkerglass:track_upstream`) and siblings are discovered automatically.

## Where the work happens (scheduled automation & manual runs)

`agent-guard` blocks raw git writes (`git add`, `commit`, `push`, `checkout -b`, …) and `//tools/git:commit` refuses in the main checkout. Never modify, stash, check out, or commit files in the main checkout. Follow these rules in order:

1. **Fetch & unshallow if needed:** Run `git fetch origin --quiet` first. If working from a shallow checkout, unshallow so `track_upstream` compares upstream history cleanly:
   ```sh
   if [ "$(git rev-parse --is-shallow-repository)" = "true" ]; then
     git fetch --unshallow origin
   fi
   ```
2. **One branch & worktree per extension:** For each extension `<noun>` (`hub`, `pilot`, `scribe`, ...) that needs a sync:
   - If an open sync PR already exists for that extension, work on its branch (`bazel run //tools/worktree -- <existing-branch>`).
   - Otherwise, start fresh from `origin/main` with `feat/vitruvian-<noun>-sync-<YYYYMMDD>` (or `<assigned>-<noun>` if running in a headless session with a pre-assigned branch prefix):
     ```sh
     bazel run //tools/worktree -- feat/vitruvian-<noun>-sync-$(date +%Y%m%d)
     ```
   - `cd` into the printed worktree path and run all edits, builds, tests, commits, and pushes there.
3. **Commit & push via Bazel targets:**
   - **Antigravity automation & local sessions (agent keys present in `~/.config/abrialcode/agent-keys/` or `tools/sync-env-secrets/agent-keys/`):** pass `--agent wren` (or `--agent <you>`) to `//tools/git:commit` and `//tools/git:push`, open the PR with `bazel run //tools/agent-app -- pr-create --agent wren`, and arm auto-merge with `//tools/agent-app -- pr-enqueue --agent wren`.
   - **Keyless headless session (no agent keys / no Bitwarden):** leave `--agent` off. Commit with `-F <message-file>` using a complete, PR-ready title and body (`.github/workflows/agent-pr-open.yaml` populates the PR directly from the commit message on first push to `claude/**` or `agent/**`, and `.github/workflows/agent-pr-automerge.yaml` arms auto-merge into the merge queue automatically). Push with `bazel run //tools/git:push`, then monitor PR checks and job logs with `//tools/agent-app -- read ...`. Never mint another agent's token and never merge past the merge queue.
4. **Commit type drives automatic catalog delivery:** Always commit the sync as `feat(vitruvian-<noun>): sync upstream ...` (conventional `feat`), **not** `chore(...)`, so `release-please` cuts the release → `publish-tool` builds the macOS tool zip → `catalog-bump` updates `catalog/tools.json` → `catalog-publish` signs and publishes it to Vitruvian Atrium.
5. **Disk space recovery:** Worktrees keep their own Bazel output roots. If a build fails with `No space left on device`, run `bazel run //tools/bazel-cache:gc -- --execute` (never `rm -r` a Bazel cache).

## Weekly loop

Process the extensions in [the registry table](#registered-extensions) one at a time, in order:

1. **Check for an in-flight sync PR first:** List open PRs targeting the extension (`bazel run //tools/agent-app -- read pr list --state open` or the session's GitHub tool). If an open PR already has title starting with that row's **Sync PR title prefix**, drive that PR to green and merged before starting a new sync branch.
2. **Check status:** Run `bazel run <Tracker target> -- status`.
   - If `0` commits behind and `0` drift, record `"caught up at <base-sha>"` in your final summary and move to the next extension.
   - If pre-existing drift exists in `local-changes.tsv`, fix it in its own commit before syncing (never add unexplained rows).
3. **Follow the extension's `SYNC.md`:** Run `sync`, resolve conflicts while keeping `patches/` and `UPSTREAM.md` in lockstep, run any extension-specific rebuild hooks (for example `upstream/web/dist/` or Python locks in Hub; `transcribe.cpp` or `vitruvian-tool.json` models in Scribe), and run the verification gate in that extension's `SYNC.md`.
   - Note for Linux checkouts: if running on Linux instead of macOS, run the Linux local verification commands documented in that extension's `SYNC.md` locally, and verify macOS-only Swift/Clang/Mach-O checks (`Presubmit/vitruvian-<noun>`, `CI/macos-build`) on the pull request's `xcode-27` CI runners (scanning logs for `\.swift:[0-9]+:[0-9]+: error`, `FAILED`, or `failed to build` on failure). On macOS workstation runs (including Antigravity's automation), run the macOS checks directly too.
4. **Drive through merge & verify post-merge health:** Let auto-merge land the PR via the merge queue (only protected-path changes like `.github/workflows/**` wait for `@ipv1337` approval — routine syncs should never touch `.github/workflows/**`). Once squashed onto `main`, confirm `bazel run //tools/pipeline-status -- <pr#>` exits `0`, remove the worktree and branch (`bazel run //tools/worktree -- --remove <branch> --delete-branch`), and check `status` again.
5. **Summarize all extensions:** Report per extension whether it was already caught up, merged (with PR link, new upstream commit SHA, release status, and any follow-ups), or left open with the exact blocker.
