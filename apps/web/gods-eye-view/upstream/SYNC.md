# Weekly upstream sync

The steps an agent follows to bring `apps/web/gods-eye-view` up to upstream's
latest and land it on `main`. A scheduled Claude Code routine runs it every Monday
morning, Pacific time, in a fresh cloud session that reads this file from `main`.
Anyone can run it by hand the same way.

The routine itself lives in James's Claude account, not in this repository: it
holds only the schedule and a pointer to this file. To change how the sync works,
change this file in a pull request; the next run follows the version on `main`.

[`README.md`](README.md) is the authority on what this copy is, the list of local
changes and the tool. Read it first, with the repository's
[`AGENTS.md`](../../../../AGENTS.md). This file adds the order of work and what
earlier syncs learned.

## Goal

The copy is upstream's latest `main` plus only the changes
[`local-changes.tsv`](local-changes.tsv) lists, on `main`, with its checks green.

## Where the work happens

agent-guard refuses raw git writes (`git add`, `commit`, `push`, `checkout -b`,
...), and `//tools/git:commit` refuses in the main checkout. A routine session
starts in the main checkout, on a branch the session assigned. The worktree tool
cannot take that branch, since the main checkout already has it. So, on 2026-10-19,
a sync that passed every check was never committed. Work like this instead:

- **Your own branch in a worktree.** Run
  `bazel run //tools/worktree -- <assigned branch>-sync` (it starts from
  `origin/main`), `cd` into the path it prints, and do every step below there.
  `<assigned branch>` is the one the session put the main checkout on
  (`git branch --show-current` there). Extend that name rather than inventing
  one: a cloud session's git access is scoped to its assigned branch, and a name
  that extends it is known to push. Outside a session, any `claude/gev-sync-<YYYYMMDD>`.
  This branch is the one to commit to, push and open the pull request from.
  This file is your permission to push it instead of the branch the session
  assigned. Do not stop to ask. Driving an open sync pull request (step 1)
  means working on its branch instead: `bazel run //tools/worktree -- <its branch>`.
- **Commit and push through the targets**:
  `bazel run //tools/git:commit -- -F <message file> --all` and
  `bazel run //tools/git:push`. Run them from inside the worktree.
- **Identity.** Where agent keys exist (`tools/sync-env-secrets/agent-keys/` in
  the main checkout), pass `--agent <your name>` to commit and push, and use
  `bazel run //tools/agent-app -- pr-create --agent <your name>` and `pr-enqueue`
  for the pull request. A cloud session has no keys: they come from Bitwarden,
  which it cannot reach, and agent-app then refuses with
  `no key at .../<name>.pem`. There, leave `--agent` off: the commit carries
  the session's own git identity and the push uses the session's GitHub access.
  Open the pull request, turn on auto-merge and read checks with the session's
  GitHub tools. Never mint another agent's token, and never merge past the queue.
- **JavaScript tooling through Bazel.** agent-guard refuses bare `pnpm`; re-lock
  with `bazel run -- @pnpm//:pnpm --dir "$PWD" install --lockfile-only` from the
  worktree root.
- **Disk.** The worktree builds in an output root of its own, a few GB on top
  of the main checkout's. If a build fails with "No space left on device", run
  `bazel run //tools/bazel-cache:gc -- --execute` (without `--execute` it only
  lists what it would delete). Never `rm -r` a Bazel cache.

## Steps

1. Start from the latest `origin/main`, in a worktree (above). If an open pull request already syncs
   this app (its title starts with "feat(gods-eye-view): sync upstream"), drive
   that one to merged before starting another.
2. Run `bazel run //apps/web/gods-eye-view:track_upstream -- status`. If it is 0
   commits behind and reports no problem, stop and report "caught up at" the base.
3. If `status` reports problems with the list, fix them first, in a commit of
   their own: list a deliberate change with why, or undo one nobody needs. Never
   list a change just to make the check pass without knowing why it exists; ask
   instead.
4. Run `bazel run //apps/web/gods-eye-view:track_upstream -- sync --report /tmp/gev-sync.md`
   and read the report. It moves the base and leaves the merge in the working tree.
   Then:
   - resolve every conflict, keeping both upstream's change and the reason for
     the local one (the row's why). Search for leftover `<<<<<<<` markers;
   - for each file merged into a local change, check the change still does its
     job;
   - run `bazel run //tools/license:add` for the new files;
   - when `package.json` changed, re-lock from the worktree root
     (`bazel run -- @pnpm//:pnpm --dir "$PWD" install --lockfile-only`) and
     commit `pnpm-lock.yaml`. A dependency upstream adds or bumps must resolve
     to the one version the rest of the repository uses
     ([`docs/dependency-versioning/javascript.md`](../../../../docs/dependency-versioning/javascript.md)).
     Keep the versions the row for `package.json` explains;
   - when upstream added a top-level directory, decide whether `BUILD.bazel`'s
     globs need it: they name directories one by one;
   - upstream's provider routes (`server/providers/`) reach production on
     their own: `server.mjs` mounts them (README.md, "The production server").
     For the dev-server wiring the report lists, decide whether `server.mjs`
     needs the change. When `:server_test` fails because upstream added a
     dev-only route, decide whether production should serve it and update the
     test's list; when it fails because the image lacks a file, add its
     top-level directory to the Dockerfile's runtime-stage `COPY` lines.
5. Before every push, run these and check each exit status. Piping one through
   `tail` hides a failure.
   - `bazel run //apps/web/gods-eye-view:track_upstream -- check`
   - `bazel test //apps/web/gods-eye-view:unit_tests //apps/web/gods-eye-view:server_test //apps/web/gods-eye-view:tle_mirror_test //apps/web/gods-eye-view:cesium_assets_test //apps/web/gods-eye-view:upstream_test`
     and the Rust ports of upstream's gates, which CI runs and a sync that changes
     upstream's rules must port: `:scripts_test :check_import_directions_test
     :check_package_boundaries_test :check_format_scope_test`, and the Rust e2e
     suite, which reads upstream files by path: `//apps/web/gods-eye-view/tests/e2e:all`
   - `bazel build //apps/web/gods-eye-view:build`
   - `bazel run //tools/license:check`
   - `bazel run //tools/license:verify`: CI runs it too, and it catches what `:check` and `:add` miss.
6. Commit as `feat(gods-eye-view): sync upstream to <short sha>`, with the
   report's "What landed upstream" list and an "Adapted to this copy:" paragraph
   naming each conflict and how it was resolved, and every follow-up left for
   later. Commit and push as "Where the work happens" says, then open the pull
   request with the same title. Its body is a table of the
   upstream pull requests that landed and what each changes here, then the
   conflicts and follow-ups, then the test plan. Turn on auto-merge and follow
   the pull request's activity.
7. Drive it to merged. A failure on a commit your own push replaced, whose jobs
   it cancelled, is not a failure. Never skip or disable a test. If an upstream
   test fails only in this repository's sandbox, adapt the test or the harness
   and list it in `local-changes.tsv`; if it fails because upstream is broken,
   say so in the pull request rather than patch upstream's code here. If the sync
   cannot be made green after a few honest attempts, leave the pull request open
   with one comment naming what blocks it, and report that.
8. After it merges, run `bazel run //tools/pipeline-status -- <sha>` for the
   squashed commit, then `status` again. If upstream moved meanwhile, sync again.
9. Report the pull request merged, the upstream commit the copy now matches,
   the follow-ups left (above all, dev-server wiring production may need), and anything
   a maintainer must decide.

## What earlier syncs learned

- In a cloud session (no agent keys), `agent-pr-open.yaml` opens the pull
  request and titles it with the branch's **oldest** commit's subject, and the
  session cannot retitle it. On 2026-12-07 a step 3 list fix committed first
  titled the sync `chore(...)`. Without keys, put step 3's fix in the sync
  commit (say so in its message) rather than in a commit of its own.
- Upstream moves files often. A local change to a file upstream moved shows as
  "upstream deleted it, and this copy changes it": carry the change to the new
  path (`git diff -M` on the upstream clone finds it) and rename the row.
- Upstream's CelesTrak provider asks for OMM JSON (2026-12); the TLE mirror
  publishes `<group>.json` to match. If upstream changes the format again,
  change `scripts/src/tle_mirror.rs` with it, or production loses satellites.
- `:unit_tests` is a suite of the sharded `:unit_tests_parallel`, because
  upstream's tests outgrew one presubmit job. If it times out again, raise
  the shard count. (Upstream dropped its allocation probes in #2325, and the
  exclusive `:unit_tests_allocation` that ran them went with them.)

- `BUILD.bazel` is named so because a file named `BUILD` collides with upstream's
  `build/` directory on case-insensitive file systems. Never add a `BUILD` file.
- Bazel tests run in a sandbox with no `.git`, a `node` shim on `PATH`, and an
  event loop that exits when only abandoned promises are left. Upstream tests
  that shell out to git, spawn `node`, or wait on a promise nothing keeps alive
  need the adaptations the list already records. Look there first when one fails.
- `vite-plugin-cesium`'s asset copy fails under rules_js; `vite.config.js` replaces
  it. If upstream changes how Cesium's assets are copied, keep `dist/cesium`
  complete: `cesium_assets_test` checks it.
- pnpm does not hoist transitive dependencies the way npm does, so an upstream
  import of a package npm happened to hoist must be declared in `package.json`.
- `//tools/license:add` skips a file that says "copyright" or "licensed under" in its first 30 lines
  (a URL, a doc comment), and `:verify` then calls that a non-MIT header. Prepend the MIT header by
  hand (copy it from `src/camera.js`). The 2026-11-16 sync hit this in two files.
- The landing view is `HOME_VIEW` (Irvine, CA) in `src/camera.js`.
- Dependabot bumps this app's dependencies between syncs, and a major bump can
  change upstream files to keep the build green. `status` then reports them as
  unlisted changes. Read the bump's pull request (`git log -1 -- <path>`) for
  the reason, and list the file with it. #3581 (satellite.js 7) and
  #3601 (vite 8) were the first.
