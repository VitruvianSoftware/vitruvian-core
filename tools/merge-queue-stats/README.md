# Merge Queue Stats

## Overview
How `main`'s merge queue is doing over a window of days. Two reports, both
Markdown on stdout:

| Report | Answers | Reads |
|---|---|---|
| default | Queue time, ejections by GitHub's own reason, failed push runs on `main`, reverts | GraphQL and REST |
| `--flow` | Where each pull request's time went, who filled the queue, and **why** the queue ejected the ones it did | REST only, so it also runs where GraphQL is closed (a cloud agent session) |

```sh
bazel run //tools/merge-queue-stats -- --since 2026-12-02 --flow
bazel run //tools/merge-queue-stats -- --since 2026-12-02 --until 2026-12-09
```

`--since` and `--until` are UTC dates or datetimes; `--until` defaults to now.
The token comes from `GH_TOKEN`, `GITHUB_TOKEN` or `gh auth token`, and only
needs to read the repository.

## The `--flow` report
For pull requests merged in the window:

- **Opened to merged**, split into opened to first queued (review and the
  pull request's own checks), first queued to merged (with every retry), last
  queued to merged, and the checks on the attempt that merged. Median and p90.
- **Merged on the first attempt.**
- **Who filled the queue**, told from the branch name: people and agents;
  release, catalog and image bookkeeping (`release-please--`, `image-updates/`,
  `catalog/`, `auto/`); dependency bots (`renovate/`, `dependabot/`).

For queue entries started in the window:

- **Ejection rate**, and who took entries out by hand.
- **Merge groups built** and **merge-queue workflow runs** per merged pull
  request: what one landing costs in rebuilt groups and runs.
- **Ejections by cause**, each split by who opened the pull request, then one
  row per ejection with its evidence and what became of it.

### How a cause is decided
REST does not say why the queue removed a pull request, so the cause is
inferred from the last merge group GitHub built for that entry. Each ejection
prints its evidence so the call can be checked.

Three things about GitHub's data shape the reading:

- **Only jobs that ended before the ejection count**, whatever their run
  says. The ejection cancels what is still in flight, so the run that holds
  the cause usually reads as cancelled, and the jobs it cancelled while they
  waited for a runner must not read as "no runner".
- **Every attempt of a re-run run is read.** A failed run started again
  afterwards reads as a success, with the failed attempt behind it.
- **A pull request closed while queued is a withdrawal**, not an ejection,
  although the removal is the queue bot's. It counts under "took out".

In order:

| Evidence | Cause |
|---|---|
| A job failed in a build, test or check step, and the pull request later merged with no new commit | flaky |
| The same, but it took a new commit, and that job had passed on the pull request's own run | clash with other changes |
| The same, but that job had not run, or was failing, on the pull request's own run | real bug the PR's own run missed |
| A job was cancelled before any runner took it, lost its runner, timed out, or failed in a set-up step | infrastructure |
| No check ran at all | clash (GitHub could not build the merge commit) |
| Nothing failed, and the entry waited as long as the queue allows | infrastructure |
| Anything else, including a failure nobody retried | unknown |

"No check ran" is the weakest evidence of the six. On this repository it is
nearly always a real conflict: two bookkeeping pull requests that edit the
same file (catalog bumps), where the second is regenerated and then merges.

Jobs that only report another job's result (`gate/all-required-passed`,
`build-macos`) never count as the failure. That list is `GATES` in
`src/flow.rs`; keep it in step with `GATES` in `tools/ci/src/queue_requeue/lib.rs`.

### Cost
About one request per pull request touched in the window, plus one per 100
merge-queue runs and a few per ejection: roughly 130 requests and 90 seconds
for a day of 100 merges. A workflow's own `GITHUB_TOKEN` allows 1,000 an hour.

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for tools/merge-queue-stats/src.
