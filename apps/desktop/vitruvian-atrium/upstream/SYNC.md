# Weekly upstream sync

The steps an agent follows to port everything upstream published since the last
sync and land it on `main`. A scheduled Claude Code routine runs it every Monday
morning, Pacific time, in a fresh cloud session that reads this file from
`main`. Anyone can run it by hand the same way.

The routine itself lives in James's Claude account, not in this repository: it
holds only the schedule and a pointer to this file. To change how the sync works,
change this file in a pull request; the next run follows the version on `main`.

The process it carries out is the one in [`UPSTREAM.md`](../UPSTREAM.md),
"Tracking and porting upstream", which stays the authority: the ledger, the
`track_upstream` tool, triage, porting and the commit format. Read it first, with
the repository's [`AGENTS.md`](../../../../AGENTS.md) and this app's
[`AGENTS.md`](../AGENTS.md). This file adds the order of work and what earlier
syncs learned.

## Goal

Every upstream commit is in the ledger, none is `pending`, and every port is on
`main` with its checks green.

## Where the work happens

agent-guard refuses raw git writes (`git add`, `commit`, `push`, `checkout -b`,
...), and `//tools/git:commit` refuses in the main checkout. A routine session
starts in the main checkout, on a branch the session assigned, and the worktree
tool cannot take that branch, since the main checkout already has it. So on
2026-11-02 and 2026-11-09 the sync stopped before porting anything, and 123
upstream commits piled up. Work like this instead:

- **Your own branch in a worktree.** Run
  `bazel run //tools/worktree -- <assigned branch>-sync` (it starts from
  `origin/main`), `cd` into the path it prints, and do every step below there.
  `<assigned branch>` is the one the session put the main checkout on
  (`git branch --show-current` there). Extend that name rather than inventing
  one: a cloud session's git access is scoped to its assigned branch, and a name
  that extends it is known to push. Outside a session, any
  `claude/atrium-sync-<YYYYMMDD>`. This branch is the one to commit to, push and
  open the pull request from, and this file is your permission to push it
  instead of the branch the session assigned. Do not stop to ask. Driving an
  open batch pull request (step 1) means working on its branch instead:
  `bazel run //tools/worktree -- <its branch>`.
- **Commit and push through the targets**:
  `bazel run //tools/git:commit -- -F <message file> --all` and
  `bazel run //tools/git:push`, from inside the worktree.
- **Identity.** Where agent keys exist (`tools/sync-env-secrets/agent-keys/` in
  the main checkout), pass `--agent <your name>` to commit and push, and use
  `bazel run //tools/agent-app -- pr-create --agent <your name>` and `pr-enqueue`
  for the pull request. A cloud session has no keys and no `GH_TOKEN`, and
  agent-app then refuses. There, leave `--agent` off: the commit carries the
  session's own git identity and the push uses the session's GitHub access.
  Open the pull request, turn on auto-merge and read checks and job logs with
  the session's GitHub tools. Never mint another agent's token, and never merge
  past the merge queue.
- **Disk.** The worktree builds in an output root of its own, a few GB on top of
  the main checkout's. If a build fails with "No space left on device", run
  `bazel run //tools/bazel-cache:gc -- --execute` (without `--execute` it only
  lists what it would delete). Never `rm -r` a Bazel cache.

## Steps

1. Start from the latest `origin/main`. If an open pull request already ports an
   upstream batch (its title contains "port upstream batch"), drive that one to
   merged before starting another. A cloud session's checkout holds only recent
   history, and `track_upstream` needs all of it to find where this copy left
   upstream, so in a fresh session run `git fetch --unshallow origin` first
   (the 2026-11-16 sync needed it).
2. Run `bazel run //apps/desktop/vitruvian-atrium:track_upstream -- status`. If nothing
   is untriaged or pending, stop and report "caught up at" the upstream commit.
3. Run `triage` and choose this batch: the oldest pending commits, about 15
   (step 4). Commit the ledger on its own, with the batch pull request's title
   and description as its message:
   `feat(vitruvian-atrium): port upstream batch <n>, <summary>`, numbered after
   the last merged batch, then a body saying how many commits were triaged and
   listing the commits this batch ports. In a cloud session
   `agent-pr-open.yaml` titles the pull request after the branch's **oldest**
   commit, and the session cannot edit it afterwards. On 2026-12-07 a
   `chore(...): triage ...` first commit titled batch 48 (#5983) `chore`. The
   squash would then have left all 13 fixes out of the release notes. Push
   nothing until this commit is first on the branch.
4. Port the pending commits oldest first, one commit in this fork per upstream
   commit. Keep a pull request to about 15 ports, and land them one at a time.
   That limit is per pull request, not per run: a run keeps porting batches
   until nothing is pending (step 8).
   For each upstream commit:
   - run `port <sha>` and read its `report.md`;
   - resolve the conflicts against the refactored code;
   - commit in the format `UPSTREAM.md` gives, with an "Adapted to this fork:"
     paragraph naming every way the port differs from upstream, and every
     upstream check left out and why.
5. Before every push, run
   `bazel test //apps/desktop/vitruvian-atrium:source_lints_test //apps/desktop/vitruvian-atrium:sources_in_sync_test //apps/desktop/vitruvian-atrium:upstream_test`
   and check its exit status. Piping it through `tail` hides a failure. Linux has
   no Swift compiler, so read the diff again against the rules below.
6. Open the pull request. Where agent keys exist, use `pr-create` with the
   step 3 title and a body holding a table of each upstream commit, what changes
   for Vitruvian Atrium and how it was ported, then a test plan. A cloud session
   pushes instead, and `agent-pr-open.yaml` opens the pull request from the
   commits. Then push a commit that sets the ported ledger rows to `ported`
   with the pull request's number (`check-ledger` must pass). Auto-merge is
   armed by `pr-enqueue`, or in a cloud session by `agent-pr-automerge.yaml`.
   **Then subscribe to the pull request's activity** (in Claude Code, the
   `subscribe_pr_activity` tool), so that CI results wake the session. Opening
   the pull request is the middle of the run, not its end.
7. Drive it to green and merged. The Linux checks in step 5 compile no Swift,
   so passing them is not evidence that the port builds. The first job that
   compiles it is **`vitruvian-atrium-macos`** (Presubmit); CI's `macos-build`
   and `build-macos` compile it too. Until one has passed on your latest commit,
   the port is unverified, and the run is not done.
   - **Failed:** read the job's log with
     `bazel run //tools/agent-app -- read api repos/VitruvianSoftware/vitruvian-core/actions/jobs/<job id>/logs`
     (this works in a cloud session). Find the lines matching
     `\.swift:[0-9]+:[0-9]+: error`, `FAILED` or `failed to build`, fix them, run
     the Linux checks again, push, and wait for the next result. Swift reports
     only the first module that fails, so a fix can reveal errors in the
     modules after it: expect more than one round.
   - **Cancelled with no steps run** (the job waited for an `xcode-27` runner
     and never got one, as on 2026-12-07): this is neither a pass nor a failure
     of the port. Re-run it with `run-rerun <run id> --failed`. A cloud session
     cannot, because that command needs wren's token and the session's proxy
     refuses it. Notify the maintainer at once, naming the run, and keep the
     subscription: the re-run's result wakes the session, and the work goes on
     from there. Never push an empty or cosmetic commit to restart CI.
   - **Cancelled because your own push replaced the commit:** not a failure.
   - Never skip or disable a test. If a port cannot be made green after a few
     honest attempts, revert that port's commit (its ledger row back to
     `pending`, with why in the commit), so the rest of the batch can land.
     Report it.
8. After it merges, run `bazel run //tools/pipeline-status -- <sha>` for the
   squashed commit, then `status` again. If anything is untriaged or pending,
   go back to step 3 (or 4) and port the next batch. Stop only when nothing is
   left. Start each batch from the latest `main`, after the previous batch's
   pull request has merged: never stack a batch branch on another unmerged
   one. A stacked branch has to merge `main` back in file by file once the
   one below it squashes, and there is no target for `git merge-file`, so
   each of those merges is resolved by hand and can silently revert a fix.
9. Report the pull requests merged, the upstream commit the fork is now caught up
   with, anything skipped or left pending and why, and anything a maintainer must
   decide. Report a batch as done only once it has merged and
   `pipeline-status` is green. Until then, state where it stands, and say
   plainly whether its Swift has compiled. While a blocker only the maintainer
   can clear (a re-run, a title) is open, the report is a notification, and the
   session keeps its subscription to see the batch through.

## What earlier syncs learned

- Core, Services, UI, the app and the tests are separate Swift 6 modules.
  Anything another module or a test uses must be `package`: new types, their
  members, static helpers and initializers. Write out a `package init`, because
  a memberwise initializer never leaves its module.
- A stored static or global of a type that is not `Sendable` does not compile in
  Swift 6; make it computed. A closure handed to `MainActor.assumeIsolated` must
  not capture a value that is not `Sendable`: copy what it needs into a local
  first. Work off the main thread must not read main-actor state.
  Code that is not in a view type but hands an `NSEvent` to an `NSView`
  (an extension of a Services struct, say) needs `@MainActor`, or Swift 6
  reports "sending 'event' risks causing data races".
  A completion closure a port adds that crosses queues, such as one called
  back from Notification Center and then hopped to the main queue, must be
  typed `@MainActor @Sendable`. Otherwise Swift 6 reports "sending
  'completion' risks causing data races" (`Notifier.post`, batch 48).
- The self-test runs the app's launch path, so a crash there usually means new
  code that runs at launch.
- A new preference goes in `Core/DefaultsKey.swift`, `Core/Preferences.swift`
  and `Core/Defaults.swift`, registered with `Preferences.x.defaultValue`. Views
  read it with `@AppStorage(Preferences.x)` and services with
  `defaults[Preferences.x]`.
- Tests are behavioural: none reads source text, and none runs a generated copy
  (`Tests/generate_sources.py` is retired). When the code under test is private,
  move the rule into a `package` function or value the test can call, as
  `URLCleaning.StoredRules`, `URLCleaning.markupAddsOnlyFormatting` and
  `ClipboardSourceWindow` were. Otherwise leave the check out and say why in the
  commit.
- A new format string or SF Symbol goes in `Tests/SourceNames.swift`;
  `source_lints_test` names the ones missing.
- The product, and so the commit scope, is `vitruvian-atrium` (since #4631).
  `release-scope` fails a `feat` or `fix` whose scope does not name it, so
  write `feat(vitruvian-atrium): ...`, not `feat(vitruvian): ...`.
- `mutation_fixtures_test` fails when a port changes a line that a check in
  `bazel/src/mutation_checks/mutations.rs` quotes; update the quote. Upstream
  mutation checks go in that file, and `mutations_count` follows the count.
- Upstream's brand, domains and services never come in
  ([`TRADEMARKS.md`](../TRADEMARKS.md)). Upstream's files keep upstream's
  copyright notice. Reverse-DNS names use `com.vitruviansoftware.vitruvian`.
