# Queue Requeue

## Overview
Retries CI after a failure of the infrastructure, and never after a failure of the change. Run by `.github/workflows/queue-requeue.yaml` in one of two ways: after a merge-queue run it puts a dropped pull request back in the queue, and after a run on a pull request it re-runs the failed jobs once.

### What counts as infrastructure (`infra.rs`)
Only positive evidence counts. Anything else is a real failure, including a kind nobody has recognised yet.

| Evidence | Where it is read |
|---|---|
| GitHub never gave the job a machine | annotation "was not acquired by Runner" on a cancelled job with no runner |
| The machine went away | annotation "lost communication with the server", or the runner's "received a shutdown signal" in the log |
| The code could not be fetched | the first failed step is `actions/checkout` or `fetch-history` |
| The Android emulator did not boot | the first failed step is "Boot an Android emulator" (nothing is installed on it yet) |
| A Bazel download failed on the network | the log's download error ends in an unknown host, a time-out, a reset, a 429 or a 5xx (a 404 or a wrong checksum is the change's) |
| The remote build service failed | the step ended with Bazel's exit code 34 |

A log that reports a failed test, build action or check is a real failure whatever else it says. The list comes from the 306 failed jobs of 5 to 26 December 2026.

### On a pull request (`pr_run.rs`)
Re-runs the failed jobs of the run when at least one failed because of the infrastructure, none failed for another reason and none was stopped while it ran (its own time limit, or a person). The run must still be on its first attempt, the PR open, its head unchanged, and no newer run of the same workflow may exist on that commit: CI keeps one run per PR and cancels the older, so re-running an old run would cancel the newer one.

### In the merge queue (`lib.rs`)
A retry inside the run would be too late: the queue drops the PR at the first red job. On 2026-12-03 and 2026-12-04 that happened four times (#5751, #5827, and #5811 twice) because GitHub never started a Mac job; #5827 sat out of the queue for two and a half hours before someone re-queued it. So the tool waits for every merge-queue run on the same trial commit to finish, then re-queues (`gh pr merge --squash --auto`) only when:

- at least one job failed because of the infrastructure;
- no job failed for another reason (the summary gates `gate/all-required-passed` and `build-macos` are not counted, since they fail whenever a job they wait on did not pass; cancelled jobs are ignored, since the queue cancels the rest of a dropped group, often before the gate has failed, so a run that ended `cancelled` is judged too);
- the PR is open, unchanged since the queue took it (its head commit first reached GitHub, by its earliest check suite, before the first queue run on the trial commit started), not a draft, not held (`do-not-automerge`, `dev-deploy-red`, `beta-not-built`) and not already in the queue (auto-merge being armed does not stop it: a drop leaves it armed, and `gh pr merge --auto` on an armed PR puts it back);
- it has been re-queued fewer than `MAX_REQUEUES` (default 2) times for that head commit, counted from this tool's own PR comments.

The queue branch name does not carry the PR head: in `gh-readonly-queue/main/pr-<n>-<sha>`, `<sha>` is the commit on main the trial sits on, shared by every PR queued on that base (a squash trial commit's only parent is that same commit). The first version compared it with the PR head, so it judged every PR "changed" and re-queued nothing in its first 29 runs (#5920). Whether the PR changed is now read from two things: when its head commit first reached GitHub (the earliest check suite on that exact commit, on GitHub's own clock; the commit's own date is set by its author, and GraphQL's `pushedDate` is deprecated and no longer supported), and its last force-push (suites belong to a commit, not a push, so a PR reset to an older commit after queuing is caught by the force-push, not the suites). Either at or after the first queue run's start means the PR changed. No readable time means a warning, never a re-queue.

Before each re-queue it posts a PR comment naming each job and what went wrong; the comment carries a hidden `<!-- queue-requeue:<head sha> -->` marker that is the counter. No comment, no re-queue, so the cap always holds. Two runs for the same PR can judge at once (the workflow's concurrency group is the queue branch, which names main's commit, not the PR), so after commenting it counts again and stops if the cap was passed. Comment bodies are fetched as `@json` lines and counted in Rust (`count_marked`), so the counting is unit-tested rather than left to a jq filter. Re-queuing skips no check: the queue tests the PR again from scratch. The tool always exits 0 once its environment is set; anything unexpected is a `::warning`.

## Interface
- `[lib.rs:run]`. Environment: `EVENT` (`merge_group` or `pull_request`) and `REPO`.
- `EVENT=pull_request`: `RUN_ID`, and optionally `MAX_RERUNS` (1). Needs `gh` with a token that can re-run jobs.
- `EVENT=merge_group`: `HEAD_BRANCH` (the `gh-readonly-queue/main/pr-<n>-<base sha>` branch; only the PR number is used), `HEAD_SHA` (the trial commit), and optionally `MAX_REQUEUES` (2), `WAIT_SECONDS` (900), `POLL_SECONDS` (30). Needs `gh` with a token that can arm auto-merge and comment.

## Verification
- Run: `bazel test //tools/ci:queue_requeue_lib_test //tools/ci:queue_requeue_test`
- `queue_requeue_test` also fails when `queue-requeue.yaml` does not watch every workflow with a `merge_group` trigger.
