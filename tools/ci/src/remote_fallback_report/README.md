# Remote Fallback Report

## Overview
Says so on a CI run when remote execution failed and Bazel ran actions on the
runner instead. `tools/remote.bazelrc` sets `common:remote
--remote_local_fallback`, and Bazel falls back without printing anything; this
reads the gRPC log that `.github/actions/setup-bazel` turns on
(`$RUNNER_TEMP/bazel-remote-grpc.log`) and, when any remote call failed, leaves a
warning annotation and a job-summary table. Called by
`.github/actions/remote-fallback-report` after every `--config=remote` build.

## Interface
- `[lib.rs:parse]`: decode a `--remote_grpc_log` file (varint-delimited
  `LogEntry` protobufs; status is field 2, method name field 3).
- `[lib.rs:run]`: `remote_fallback_report <log>...`; always exits 0.

## Invariants
- A call fails unless its code is OK, CANCELLED (Bazel cancelling its own call)
  or NOT_FOUND (a cache miss).
- A healthy log prints no annotation ([tests.rs:a_healthy_build_stays_silent]).
- An unreadable log is a visible warning, never a silent pass.

## Side Effects
- Appends to `$GITHUB_STEP_SUMMARY` when a call failed.

## Verification
- Run: `bazel test //tools/ci:remote_fallback_report_test`
- The fixtures in `testdata/` are whole entries from real Bazel 9.3.2 logs,
  recorded against a fake BuildBuddy that refused calls the 2026-12-17 way.
