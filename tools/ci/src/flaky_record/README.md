# Flaky Record

## Overview
Files every Bazel test that flaked in a merge-queue run, so that a retry that passes is recorded rather than passed silently ([flaky-tests.md](../../../../docs/engineering/flaky-tests.md)).

In the merge queue a failing Bazel test runs once more (`--flaky_test_attempts=2`, added by `//tools/ci:affected_targets` in CI's build-test and by every generated Presubmit unit). A test that fails and then passes on the same code passes the run, and Bazel's summary marks it `FLAKY, failed in 1 out of 2`.

Run by `.github/workflows/flaky-record.yaml` after each CI or Presubmit merge-queue run. It lists every job of the run, every attempt, reads each job's log, and for each test Bazel marked FLAKY:

- opens an issue titled `Flaky test: <label>`, naming the job and run it flaked in, the queued pull request and a deadline 14 days out to fix or delete it; or
- when an open issue has exactly that title, adds a comment naming the new run.

The issue body and each comment carry a hidden `<!-- flaky-record run=<run id> -->` marker; a run the issue already records posts nothing, so recording a run twice is harmless. Job logs are fetched with `gh api --allow-escape-sequences`: Bazel colours its output, and without the flag `gh` refuses any response holding a terminal escape. (The first version did not pass it, and for its first 13 queue runs read none of the logs with Bazel output while the runs stayed green.) A log that cannot be read is a `::warning`, the other logs are still read and recorded, and the run then exits 1. It also exits 1 when it cannot list the run's jobs or cannot post what it found, so a recording that missed something always shows as a red run. It writes a job summary of what it did.

### `nightly`: the quarantined tests

`flaky_record nightly` reads the log of the nightly `bazel test --config=quarantine //...` run (`periodic-full-sweep.yaml`; the tests tagged `quarantine`, five runs each, never from the cache). For each test in Bazel's summary it posts the result in words ("passed all 5 runs", "failed 2 of 5 runs", "did not run") on the open `Flaky test: <label>` issue, or opens that issue when there is none. A hidden `<!-- flaky-record nightly=<run id> -->` marker keeps one post per run. A log that says no test target was found means nothing is quarantined (exit 0); a log with no result otherwise exits 1, as does a post that fails. Environment: `REPO`, `RUN_ID`, `LOG` (the log file), optionally `RUN_URL`, `GITHUB_STEP_SUMMARY` and `FLAKY_RECORD_NOW`.

## Interface
- `[lib.rs:run]`. Environment: `REPO`, `RUN_ID`, and optionally `RUN_URL`, `WORKFLOW` (the run's workflow name), `HEAD_BRANCH` (`gh-readonly-queue/main/pr-<n>-<sha>`, for the pull request number), `GITHUB_STEP_SUMMARY`, and `FLAKY_RECORD_NOW` (unix seconds, for tests). Needs `gh` with a token that can read the run's logs and write issues.
- `[lib.rs:flakes]` reads Bazel's FLAKY lines from a GitHub job log (timestamps and terminal escapes removed).
- `[lib.rs:run_nightly]`, `[lib.rs:outcomes]`: the nightly mode and its reading of each test's result.

## Verification
- Run: `bazel test //tools/ci:flaky_record_lib_test //tools/ci:flaky_record_test`
- `flaky_record_test` also fails when `flaky-record.yaml` stops watching CI and Presubmit, or Presubmit stops retrying.
