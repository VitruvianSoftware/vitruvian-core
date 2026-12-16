# Repo-Wide Upstream Sync Registry & Runbook

This guide is the central registry and execution runbook for **all upstream-tracked components** in `vitruvian-core`, spanning Atrium extensions, web apps, desktop apps, and embedded firmware.

When a scheduled cloud routine or maintainer runs a repo-wide upstream sync, process the components in [the registry table](#registered-upstream-components) below. Adding a new upstream-tracked project to this table enrolls it automatically in repo-wide sync discovery with zero extra routine setup.

Before changing any files, read [`AGENTS.md`](../../AGENTS.md) and the component's own `UPSTREAM.md` and `SYNC.md`.

---

## Registered upstream components

| Component | Path | Upstream repo | Tracker target | Watch workflow | Tracking issue title | Sync runbook | Sync PR title prefix | Sync model |
|---|---|---|---|---|---|---|---|---|
| `vitruvian-hub` | `apps/extensions/atrium/vitruvian-hub/` | `alexistb2904/DashHub` | `//apps/extensions/atrium/vitruvian-hub:track_upstream` | [`.github/workflows/vitruvian-hub-upstream-watch.yaml`](../../.github/workflows/vitruvian-hub-upstream-watch.yaml) | `Upstream DashHub: changes to sync` | [`apps/extensions/atrium/vitruvian-hub/SYNC.md`](../../apps/extensions/atrium/vitruvian-hub/SYNC.md) | `feat(vitruvian-hub): sync upstream DashHub` | `//packages/upstream-track` (`local-changes.tsv`) |
| `vitruvian-pilot` | `apps/extensions/atrium/vitruvian-pilot/` | `walidboulanouar/freefall` | `//apps/extensions/atrium/vitruvian-pilot:track_upstream` | [`.github/workflows/vitruvian-pilot-upstream-watch.yaml`](../../.github/workflows/vitruvian-pilot-upstream-watch.yaml) | `Upstream Freefall: changes to sync` | [`apps/extensions/atrium/vitruvian-pilot/SYNC.md`](../../apps/extensions/atrium/vitruvian-pilot/SYNC.md) | `feat(vitruvian-pilot): sync upstream Freefall` | `//packages/upstream-track` (`local-changes.tsv`) |
| `vitruvian-scribe` | `apps/extensions/atrium/vitruvian-scribe/` | `cjpais/handy` | `//apps/extensions/atrium/vitruvian-scribe:track_upstream` | [`.github/workflows/vitruvian-scribe-upstream-watch.yaml`](../../.github/workflows/vitruvian-scribe-upstream-watch.yaml) | `Upstream Handy: changes to sync` | [`apps/extensions/atrium/vitruvian-scribe/SYNC.md`](../../apps/extensions/atrium/vitruvian-scribe/SYNC.md) | `feat(vitruvian-scribe): sync upstream Handy` | `//packages/upstream-track` (`local-changes.tsv`) |
| `gods-eye-view` | `apps/web/gods-eye-view/` | `bilawalsidhu/gods-eye-view` | `//apps/web/gods-eye-view:track_upstream` | [`.github/workflows/gods-eye-view-upstream-watch.yaml`](../../.github/workflows/gods-eye-view-upstream-watch.yaml) | `Upstream gods-eye-view: changes to sync` | [`apps/web/gods-eye-view/upstream/SYNC.md`](../../apps/web/gods-eye-view/upstream/SYNC.md) | `feat(gods-eye-view): sync upstream` | Three-way merge (`upstream/local-changes.tsv`) |
| `vitruvian-atrium` | `apps/desktop/vitruvian-atrium/` | `vorssaint-utils` | `//apps/desktop/vitruvian-atrium:track_upstream` | [`.github/workflows/vitruvian-atrium-upstream-watch.yaml`](../../.github/workflows/vitruvian-atrium-upstream-watch.yaml) | `Upstream vorssaint-utils: commits to triage and port` | [`apps/desktop/vitruvian-atrium/upstream/SYNC.md`](../../apps/desktop/vitruvian-atrium/upstream/SYNC.md) | `feat(vitruvian-atrium): port upstream batch` | Per-commit ledger (`upstream/ledger.tsv`) |
| `tinkerglass` | `apps/embedded/tinkerglass/` | `tinkerglass` (AGPL-3.0-or-later) | `//apps/embedded/tinkerglass:track_upstream` | [`.github/workflows/tinkerglass-upstream-watch.yaml`](../../.github/workflows/tinkerglass-upstream-watch.yaml) | `Upstream tinkerglass: changes to sync` | [`apps/embedded/tinkerglass/SYNC.md`](../../apps/embedded/tinkerglass/SYNC.md) | `feat(tinkerglass): sync upstream` | `//packages/upstream-track` (`local-changes.tsv`) |

> **Atrium-only weekly extension routine:** [`apps/extensions/atrium/SYNC.md`](../../apps/extensions/atrium/SYNC.md) remains the dedicated entrypoint for Atrium extension syncs (`vitruvian-hub`, `vitruvian-pilot`, `vitruvian-scribe`) and documents the shared cloud-session rules. For Atrium extension conventions, see [`docs/guides/upstream-backed-atrium-extensions.md`](./upstream-backed-atrium-extensions.md).

---

## Shared cloud-session & worktree rules

1. **Unshallow if needed:** A fresh cloud checkout may be shallow; `track_upstream` needs commit history to compare upstream bases cleanly. In the main checkout, run:
   ```sh
   if [ "$(git rev-parse --is-shallow-repository)" = "true" ]; then
     git fetch --unshallow origin
   fi
   ```
2. **One branch & worktree per component:** Read `<assigned>` in the main checkout (`git branch --show-current`). For each component `<slug>` that needs a sync:
   - In a cloud session, extend `<assigned>` (`bazel run //tools/worktree -- <assigned>-<slug>`) so pushes stay within the session's assigned branch prefix (`claude/**`).
   - Outside a cloud session, use `feat/<component>-sync-<YYYYMMDD>`.
   - If an open sync PR already exists for that component (title starting with its **Sync PR title prefix**), check out its branch (`bazel run //tools/worktree -- <existing-branch>`) and drive it to green and merged before starting another.
3. **Bazel-wrapped git & PR operations:**
   - **Local session (agent keys available):** pass `--agent <you>` to `//tools/git:commit` and `//tools/git:push`, then open and enqueue the PR with `bazel run //tools/agent-app -- pr-create --agent <you>` and `pr-enqueue`.
   - **Cloud session (keyless):** omit `--agent`. Commit with `-F <message-file>` using a complete, PR-ready title and body (`.github/workflows/agent-pr-open.yaml` opens the PR from the commit message on first push, and `.github/workflows/agent-pr-automerge.yaml` arms auto-merge automatically). Never mint another agent's token and never merge past the merge queue.
4. **Conventional commit type:** Always use `feat(<scope>): ...` (never `chore(...)`) for sync PRs so `release-please` cuts a release automatically when applicable.
5. **Disk pressure recovery:** If a worktree build fails with `No space left on device`, run `bazel run //tools/bazel-cache:gc -- --execute` (never `rm -r` a Bazel cache).

---

## Repo-wide sync loop

For each component in [the registry table](#registered-upstream-components):

1. **Check open sync PRs first:** `bazel run //tools/agent-app -- read pr list --state open`. Drive any existing sync PR to green and merged before starting a new branch.
2. **Check status:** Run `bazel run <Tracker target> -- status`.
   - If caught up (`0` behind and `0` drift / nothing untriaged or pending), record `"caught up at <base-sha>"` and move to the next component.
   - If pre-existing drift exists in `local-changes.tsv`, resolve it cleanly per the component's `SYNC.md`.
3. **Execute the component's `SYNC.md`:** Run `sync` (or `triage` + `port` for `vitruvian-atrium`), resolve conflicts while keeping `UPSTREAM.md` and `local-changes.tsv` (or `ledger.tsv`) in lockstep, run any component-specific rebuild hooks, and pass the verification gate documented in that component's `SYNC.md`.
   - Note for `tinkerglass`: preserve verbatim AGPL-3.0-or-later upstream license headers (`apps/embedded/tinkerglass/` is exempt from `//tools/license` MIT enforcement).
4. **Monitor through merge & post-merge health:** Let auto-merge land the PR via the merge queue, confirm `bazel run //tools/pipeline-status -- <pr#>` exits `0`, remove the worktree and branch (`bazel run //tools/worktree -- --remove <branch> --delete-branch`), and re-run `status`.
