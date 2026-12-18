# `//tools/worktree` — isolated worktrees with per-worktree Bazel servers

This checkout is routinely shared across sessions and agents. If two of them do
branch work in the same working tree they stomp each other's `HEAD` and contend
on a single Bazel server / `output_base`. **Branch work must happen in a git
worktree** (issue #455).

This tool wraps `git worktree add` and — crucially — writes a gitignored
`user.bazelrc` into the new worktree pinning a unique `--output_user_root` and
capping that server's idle lifetime (`--max_idle_secs=1800`), so each worktree
runs its own Bazel server and analysis cache instead of fighting over the main
checkout's, and idle servers do not pile up across the worktree fleet. It also
removes worktrees again, but only when that cannot lose work.

## Usage

```sh
bazel run //tools/worktree -- <branch> [base-ref]   # create; base defaults to origin/main
bazel run //tools/worktree -- --init [--force] [--quiet] [--if-linked]  # isolate an existing linked worktree
bazel run //tools/worktree -- --detach <ref> <name> # a scratch tree at <ref>, no branch
bazel run //tools/worktree -- --list                # list worktrees
bazel run //tools/worktree -- --remove <branch|name> # remove that worktree or scratch tree (branch kept)
bazel run //tools/worktree -- --remove <branch> --force          # ...with its uncommitted files
bazel run //tools/worktree -- --remove <branch> --delete-branch  # ...and its branch, if clean AND landed
bazel run //tools/worktree -- --remove <branch> --delete-branch  # (no worktree) a branch with no commits of its own
bazel run //tools/worktree -- --remove <branch> --delete-branch --landed-as 3425,3431  # a branch with no worktree whose work landed changed
bazel run //tools/worktree -- --prune               # dry run: what would go, what stays and why
bazel run //tools/worktree -- --prune --execute     # remove them, with their branches, and landed branches with no worktree
bazel run //tools/worktree -- --lock [reason]       # keep the worktree you run it from safe from every pruner
bazel run //tools/worktree -- --unlock              # let it go again
```

`--lock` and `--unlock` act on the worktree you run them from; add
`--on <branch|name>` to act on another one.

Then `cd` into the printed path and work there. Commit, push and catch up with
main through [`//tools/git`](../git/README.md).

## Scratch trees (`--detach`)

For reading or building code at some commit without a branch: reviewing a PR,
bisecting, comparing. `--detach <ref> <name>` makes `<worktrees>/<name>` at
`<ref>`, detached, with its own Bazel output root like any other worktree. It is
marked as a scratch tree inside its git directory (not among its files).

`--remove <name>` removes it. `--prune` removes it once it is clean, unlocked,
has no Bazel server running, is still at the commit it was made at, and has
not been used for a day (`WORKTREE_SCRATCH_TTL_HOURS`). "Used" means its index,
HEAD or HEAD reflog changed, which checkouts, resets and builds' git calls do.
A scratch tree someone moved to another commit is never pruned, and nor is a
detached worktree made by hand.

## Locking (`--lock`)

A locked worktree is kept by `--prune`, by `git worktree prune`, and by the
Antigravity hygiene pruner. Lock a worktree you are using for longer than one
session. `--remove` also refuses a locked worktree and names the `--unlock`
command. With no reason given, the lock says who locked it and when.

## What `--prune` removes

A worktree goes only when **every** one of these holds. Anything else is kept,
and the dry run prints the reason next to it.

| Kept when… | Why |
|---|---|
| it is the primary checkout, or the worktree you ran the command from | never removed |
| it is locked (`git worktree lock`) | somebody's work in progress; the lock reason is shown |
| it has uncommitted or untracked files | unsaved work |
| a Bazel server is running for it | it is in use |
| its branch has no commits of its own yet | almost always a worktree that was just made |
| `//tools/landed -- --branch <branch>` says it is not landed | commits that are not on `origin/main` |
| it is detached and not a scratch tree, or its directory is missing | nothing to check against |
| it is a scratch tree used in the last day, or moved off the commit it was made at | still in use; `--lock` keeps it longer |

"Landed" means every commit on the **local** branch is on `origin/main`: the
branch is behind main, or merging it into main would change nothing (this is
what survives a squash merge), or its PR merged and the local branch has nothing
past the PR's head, or nothing past it that main lacks (empty commits, merges
with no hand-made resolution, patches main already has). A branch whose PR
merged but which then got more local commits of new work is **not** landed.

### Branches with no worktree

`--prune` then looks at local branches that are not checked out anywhere,
such as one whose worktree was removed by hand or with a plain `--remove`. Such
a branch is deleted only when it has commits of its own and
`//tools/landed -- --branch` says it is landed, by the same rule as above. A
branch level with `main` is kept and named, since it is more often about to be
used than abandoned; `main` itself and any branch checked out in a worktree are
never touched.

`--execute` re-checks each worktree just before removing it, and each branch
just before deleting it.

## Notes

- The parent directory for worktrees defaults to `<repo-parent>/<repo>-worktrees`;
  override with the `WORKTREE_ROOT` environment variable.
- Run from the primary checkout or from inside any worktree: paths always come
  from the primary checkout. A worktree is never removed by a command run from
  inside it; run that from the primary checkout.
- The generated `user.bazelrc` is picked up via `.bazelrc`'s
  `try-import %workspace%/user.bazelrc` and is never committed (`user.bazelrc` is
  gitignored). Edit or delete it freely. It also pins `startup
  --max_idle_secs=1800`, so an idle worktree server reaps itself after 30
  minutes instead of Bazel's default 3 hours: with one server per worktree, the
  default let idle fleets hold tens of GB. The caches are on disk, so the only
  cost is the next command's JVM cold start.
- The per-worktree output root (`~/.cache/bazel/worktrees/<repo>-<branch>`) gets a
  `.vitruvian-worktree` file naming the worktree. `//tools/bazel-cache:gc` uses
  it to tell an orphaned root from a live one.
- Removing a worktree first stops its Bazel server in **both** places it can
  have one (the default output root and its own), then deletes both of its
  caches: its own output root, and the default output base a plain `bazel` run
  there made (`<bazel root>/<md5 of its path>`). The second is skipped if a
  server is still live there, or if that base's `DO_NOT_BUILD_HERE` names a
  different workspace. Before, that base was left for `//tools/bazel-cache:gc`,
  which keeps a missing workspace's base for a day in case it comes back.
- `--remove` finds the worktree by the branch checked out in it, so it works
  for a worktree made by hand under any directory name. It exits non-zero and
  removes nothing when no worktree has that branch.
- `--remove` keeps a worktree that has uncommitted or untracked files, and lists
  them. `--remove <branch> --force` removes it with them. `--delete-branch` never
  does: it needs a clean worktree. A locked worktree is kept either way: unlock
  it first.
- Without `--delete-branch`, `--remove` keeps the branch.
- `--remove <branch> --delete-branch` on a branch with **no worktree** and no
  commits of its own (everything on it is already on `main`) deletes it outright:
  it holds no work. A branch with commits of its own needs `--landed-as`.
- `--landed-as <PR,PR>` is for a local branch with **no worktree** whose work
  reached `main` in a changed form (a follow-up PR reworked its last commit, say),
  so `landed` can't match it line for line and `--prune` keeps it. You name the
  PRs the work went into, after checking; the tool then deletes the branch only if
  every named PR is on `main` (a squash commit whose title ends in `(#N)`), no
  commit of the branch's own is newer than the newest of them (a later commit can
  be in none of them), and GitHub has no copy of the branch. It prints the old tip,
  so `bazel run //tools/worktree -- <name> <sha>` brings it back (as a worktree on
  that branch). A branch that has a worktree goes
  through the normal `--delete-branch` instead.

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for tools/worktree/src.

## Integrating with agent harnesses

Agent harnesses (Claude Desktop, Antigravity, OpenCode, Thinkrail) often spawn
sessions directly inside their own linked git worktrees (for example
`.claude/worktrees/<name>`). To avoid creating duplicate worktrees under
`<repo>-worktrees/` while keeping Bazel isolation and cleanup:

1. **Stay in the linked worktree** you started in, and initialize it in place:
   - Fast zero-Bazel helper (for hooks and scripts):
     `./tools/worktree/init-worktree.sh [--force] [--quiet]`
   - Bazel target equivalent:
     `bazel run //tools/worktree -- --init [--force] [--quiet] [--if-linked]`
   Both write a gitignored `user.bazelrc` pinning an isolated `--output_user_root`
   and `--max_idle_secs=1800`, copy the primary checkout's build cache block, and
   record `.vitruvian-worktree` so `//tools/bazel-cache:gc` and `--prune` manage it.
2. **Zero-Bazel cleanup on harness teardown:**
   `./tools/worktree/cleanup-worktree.sh [worktree_path]` (or JSON on stdin with
   `worktree_path`/`path`) stops any live Bazel server for that worktree and
   removes its isolated cache directory under `~/.cache/bazel/worktrees/`.
3. **Hook wiring snippets** (repo hook files require maintainer approval):
   - `.claude/session-start.sh` (right before `exit 0`):
     `"${root}/tools/worktree/init-worktree.sh" --quiet || true`
   - `.claude/settings.json` (`hooks.WorktreeRemove`):
     `[{"hooks":[{"type":"command","command":"\"$CLAUDE_PROJECT_DIR/tools/worktree/cleanup-worktree.sh\"","timeout":30}]}]`
   - `.agents/hooks.json` (`SessionStart` inside a hook spec):
     `[{"type":"command","command":"../tools/worktree/init-worktree.sh --quiet","timeout":30}]`
   - Git `post-checkout` (`tools/githooks/post-checkout`, enabled when `core.hooksPath` is `tools/githooks`): automatically runs `init-worktree.sh --quiet` on branch checkouts in linked worktrees.

