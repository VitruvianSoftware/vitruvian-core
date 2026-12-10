# Queue Requeue

## Overview
Puts a pull request back in the merge queue when the queue dropped it only because GitHub never started one of its jobs. Such a job ends `cancelled` with no runner and no steps, and GitHub annotates it "The job was not acquired by Runner of type hosted even after multiple attempts". The summary gate fails for it, and the queue drops the PR. On 2026-12-03 and 2026-12-04 this happened four times (#5751, #5827, and #5811 twice), each time to a Mac job, with every job that ran green; #5827 sat out of the queue for two and a half hours before someone re-queued it.

Run by `.github/workflows/queue-requeue.yaml` after a merge-queue run fails. It waits for every merge-queue run on the same trial commit to finish, then re-queues (`gh pr merge --squash --auto`) only when:

- at least one job carries GitHub's "not acquired" annotation;
- no job failed for another reason (the summary gates `gate/all-required-passed` and `build-macos` are ignored, since they fail whenever a job they wait on did not pass; cancelled jobs are ignored, since the queue cancels the rest of a dropped group);
- the PR is open, unchanged since the queue took it (its head commit first reached GitHub, by its earliest check suite, before the first queue run on the trial commit started), not a draft, not held (`do-not-automerge`, `dev-deploy-red`, `beta-not-built`) and not already in the queue (auto-merge being armed does not stop it: a drop leaves it armed, and `gh pr merge --auto` on an armed PR puts it back);
- it has been re-queued fewer than `MAX_REQUEUES` (default 2) times for that head commit, counted from this tool's own PR comments.

The queue branch name does not carry the PR head: in `gh-readonly-queue/main/pr-<n>-<sha>`, `<sha>` is the commit on main the trial sits on, shared by every PR queued on that base (a squash trial commit's only parent is that same commit). The first version compared it with the PR head, so it judged every PR "changed" and re-queued nothing in its first 29 runs (#5920). Whether the PR changed is now read from two things: when its head commit first reached GitHub (the earliest check suite on that exact commit, on GitHub's own clock; the commit's own date is set by its author, and GraphQL's `pushedDate` is deprecated and no longer supported), and its last force-push (suites belong to a commit, not a push, so a PR reset to an older commit after queuing is caught by the force-push, not the suites). Either at or after the first queue run's start means the PR changed. No readable time means a warning, never a re-queue.

Before each re-queue it posts a PR comment naming the job GitHub never started; the comment carries a hidden `<!-- queue-requeue:<head sha> -->` marker that is the counter. No comment, no re-queue, so the cap always holds. Two runs for the same PR can judge at once (the workflow's concurrency group is the queue branch, which names main's commit, not the PR), so after commenting it counts again and stops if the cap was passed. Comment bodies are fetched as `@json` lines and counted in Rust (`count_marked`), so the counting is unit-tested rather than left to a jq filter. Re-queuing skips no check: the queue tests the PR again from scratch. The tool always exits 0 once its environment is set; anything unexpected is a `::warning`.

## Interface
- `[lib.rs:run]`. Environment: `REPO`, `HEAD_BRANCH` (the `gh-readonly-queue/main/pr-<n>-<base sha>` branch; only the PR number is used), `HEAD_SHA` (the trial commit), and optionally `MAX_REQUEUES` (2), `WAIT_SECONDS` (900), `POLL_SECONDS` (30). Needs `gh` with a token that can arm auto-merge and comment.

## Verification
- Run: `bazel test //tools/ci:queue_requeue_lib_test //tools/ci:queue_requeue_test`
- `queue_requeue_test` also fails when `queue-requeue.yaml` does not watch every workflow with a `merge_group` trigger.
