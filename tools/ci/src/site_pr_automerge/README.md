# Site Pr Automerge

## Overview
`//tools/ci:site_pr_automerge` handles auto-merge on the website pull requests
that workflows open from a fixed branch and force-push on every run:
catalog-publish (`auto/catalog-publish`), site-sync-downloads and
vitruvian-remote-release's update feed.

- `disarm --branch <b>` runs **before** the push. It turns auto-merge off on the
  open PR from `<b>`, so an arming made for an older commit cannot carry the new
  one. If that PR is **in the merge queue**, it takes it out first. GitHub
  refuses any push to a branch whose PR is queued (GH006), and turning auto-merge
  off does not dequeue it. A queued PR also reports auto-merge as off, so before
  this check the step saw nothing to do, and the push failed. That left the
  website a release behind on 2026-12-03 (catalog-publish run 47247019648). The
  queued commit signs an older `main` than the one being pushed, so the push
  replaces it.
- `arm --branch <b> --sha <sha>` runs **after** the push. It arms squash
  auto-merge at exactly `<sha>`. It does nothing if the PR is held
  (`do-not-automerge`, `needs-human`) or is a draft, and it does not arm if
  someone pushed after this run. Straight after a force push GitHub still
  reports the PR's old head for a second or two, so `arm` re-reads until the
  head is `<sha>` (up to thirty times, one second apart) before it concludes
  anything. Reading once refused every catalog-publish run on 2026-12-17/18
  (run 50260178386) and left #6791 unarmed for a day.

## Interface
- `[lib.rs:run]`: `disarm` / `arm`, exit 0 on success, 1 on a GitHub failure,
  2 on bad arguments.

## Invariants
- A PR outside the merge queue is never dequeued.
- After dequeuing, `disarm` re-reads the PR until GitHub reports it out of the
  queue (ten tries, one second apart). If it is still queued, or the dequeue
  fails (for example because it is merging right now), `disarm` exits 1 instead
  of letting the push fail. Re-run the workflow once the PR has merged.
- `arm` never arms a commit this run did not push, and never arms a held PR.
- `arm` acts on nothing until the head matches or the wait runs out: a stale
  read can still show the arming `disarm` removed. If the head is still another
  commit after the wait, it turns auto-merge off if on and **exits 1**, so the
  run goes red. It used to exit 0 with a warning, which nobody saw.
- If the head moves after `arm` saw it match, `--match-head-commit` makes
  GitHub refuse the arming, and `arm` exits 1.

## Side Effects
- `gh pr list`, `gh api graphql` (the PR's queue state; the
  `dequeuePullRequest` mutation), `gh pr merge --disable-auto`,
  `gh pr merge --squash --auto --match-head-commit`.
- Appends a line for each change to `$GITHUB_STEP_SUMMARY`.

## Verification
- Run: `bazel test //tools/ci:site_pr_automerge_test` (a fake `gh`, no network).
