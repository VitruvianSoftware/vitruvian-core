# Queue Requeue

## Overview
Puts a pull request back in the merge queue when the queue dropped it only because GitHub never started one of its jobs. Such a job ends `cancelled` with no runner and no steps, and GitHub annotates it "The job was not acquired by Runner of type hosted even after multiple attempts". The summary gate fails for it, and the queue drops the PR. Between 2026-12-03 and 2026-12-04 this happened five times (#5751, #5827, and #5811 three times), each time to a Mac job, with every job that ran green.

Run by `.github/workflows/queue-requeue.yaml` after a merge-queue run fails. It waits for every merge-queue run on the same trial commit to finish, then re-queues (`gh pr merge --squash --auto`) only when:

- at least one job carries GitHub's "not acquired" annotation;
- no job failed for another reason (the summary gates `gate/all-required-passed` and `build-macos` are ignored, since they fail whenever a job they wait on did not pass; cancelled jobs are ignored, since the queue cancels the rest of a dropped group);
- the PR is open, still on the head commit that was queued, not a draft, not held (`do-not-automerge`, `dev-deploy-red`, `beta-not-built`) and not already queued or armed;
- it has been re-queued fewer than `MAX_REQUEUES` (default 2) times for that head commit, counted from this tool's own PR comments.

Each re-queue posts a PR comment naming the job GitHub never started; the comment carries a hidden `<!-- queue-requeue:<head sha> -->` marker that is the counter. Re-queuing skips no check: the queue tests the PR again from scratch. The tool always exits 0 once its environment is set; anything unexpected is a `::warning`.

## Interface
- `[lib.rs:run]`. Environment: `REPO`, `HEAD_BRANCH` (the `gh-readonly-queue/main/pr-<n>-<sha>` branch), `HEAD_SHA` (the trial commit), and optionally `MAX_REQUEUES` (2), `WAIT_SECONDS` (900), `POLL_SECONDS` (30). Needs `gh` with a token that can arm auto-merge and comment.

## Verification
- Run: `bazel test //tools/ci:queue_requeue_lib_test //tools/ci:queue_requeue_test`
- `queue_requeue_test` also fails when `queue-requeue.yaml` does not watch every workflow with a `merge_group` trigger.
