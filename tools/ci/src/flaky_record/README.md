# Flaky Record

## Overview
Files every Bazel test that flaked in a merge-queue run, so that a retry that passes is recorded rather than passed silently ([flaky-tests.md](../../../../docs/engineering/flaky-tests.md)).

In the merge queue a failing Bazel test runs once more (`--flaky_test_attempts=2`, added by `//tools/ci:affected_targets` in CI's build-test and by every generated Presubmit unit). A test that fails and then passes on the same code passes the run, and Bazel's summary marks it `FLAKY, failed in 1 out of 2`.

Run by `.github/workflows/flaky-record.yaml` after each CI or Presubmit merge-queue run. It lists every job of the run, every attempt, reads each job's log, and for each test Bazel marked FLAKY:

- opens an issue titled `Flaky test: <label>`, naming the job and run it flaked in, the queued pull request and a deadline 14 days out to fix or delete it; or
- when an open issue has exactly that title, adds a comment naming the new run.

The issue body and each comment carry a hidden `<!-- flaky-record run=<run id> -->` marker; a run the issue already records posts nothing, so recording a run twice is harmless. A job log that cannot be read is a `::warning` and the other jobs are still recorded. The tool exits 1 when it cannot list the run's jobs or cannot post what it found, so a failed recording shows as a red run. It writes a job summary of what it did.

## Interface
- `[lib.rs:run]`. Environment: `REPO`, `RUN_ID`, and optionally `RUN_URL`, `WORKFLOW` (the run's workflow name), `HEAD_BRANCH` (`gh-readonly-queue/main/pr-<n>-<sha>`, for the pull request number), `GITHUB_STEP_SUMMARY`, and `FLAKY_RECORD_NOW` (unix seconds, for tests). Needs `gh` with a token that can read the run's logs and write issues.
- `[lib.rs:flakes]` reads Bazel's FLAKY lines from a GitHub job log (timestamps and terminal escapes removed).

## Verification
- Run: `bazel test //tools/ci:flaky_record_lib_test //tools/ci:flaky_record_test`
- `flaky_record_test` also fails when `flaky-record.yaml` stops watching CI and Presubmit, or Presubmit stops retrying.
