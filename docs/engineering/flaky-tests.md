# Flaky tests: quarantine + culprit-finding (#501)

With the merge queue batching up to 5 PRs (`ALLGREEN`), one flaky test fails
five unrelated PRs at once. This page defines the two mechanisms that keep
flakes from taxing everyone and breakages from going unattributed.

```mermaid
flowchart LR
    F["spec flakes in CI"] --> T["file tracking issue + tag the spec title with @quarantine"]
    T --> BL["blocking lanes skip it: e2e target has grep-invert baked in"]
    T --> NL["nightly lane runs ONLY quarantined specs: e2e_quarantine, 06:30 UTC"]
    NL -->|"14 consecutive green nights AND root cause fixed"| U["remove the tag, close the issue"]
    NL -->|still red| RC["keep root-causing on the tracking issue"]
    RC -->|"30 days with no activity"| ESC["escalate: fix it or delete the test"]
```

## Bazel tests in the merge queue: retried once, never passed silently

The rule, decided on 2026-11-13 (the
[Actions bottleneck RFC](../superpowers/specs/2026-11-13-github-actions-bottleneck-rfc.md),
"Maintainer answers"): flakiness is a measured, owned defect, not noise.

- **Retry once, in the queue only.** A merge-queue run reruns a failing Bazel
  test one time (`--flaky_test_attempts=2`, in CI's build-test through
  `//tools/ci:affected_targets` and in every generated Presubmit unit). A test
  that fails twice fails the run as before. Pull-request runs do not retry:
  a failure there stays red at once. The retry changes no cache key, so the
  queue still reuses the pull request's results.
- **Every flake is recorded.** A test that fails and then passes on the same
  code passes the run, and Bazel's summary marks it `FLAKY, failed in 1 out
  of 2`. After each CI or Presubmit merge-queue run, `flaky-record.yaml`
  (`//tools/ci:flaky_record`) reads the run's job logs and opens one issue per
  flaky test, titled `Flaky test: <label>`, or adds a comment to the open one.
  Search open issues for `Flaky test:` to see them all.
- **Fix it or delete it within 14 days.** The issue names the deadline and
  the owning team (from the nearest `catalog-info.yaml` above the test). Take
  the issue, assign yourself, and either fix the cause (most flakes here are
  timing: wait on events, not the clock) or delete the test. Bazel's
  `flaky = True` is a last resort, not a fix: it hides the test's next
  failure as well.
- **Never retried away:** a test that guards signing, notarizing, release
  packaging, security or migration safety is fixed, never left to flake.

- **The rate is watched weekly.** Every Monday `flaky-weekly.yaml`
  (`//tools/ci:flaky_record weekly`) comments on the standing issue
  `Flaky tests: weekly report`: flakes per 100 CI and Presubmit merge-queue
  runs against the week before, the tests that flaked, the ones quarantined,
  and the open issues past their deadline. When the rate rose or a deadline
  passed, the comment's heading starts with ⚠. Subscribe to that issue to be
  told.

## Quarantine (Bazel tests)

When a flaky test cannot be fixed at once, quarantine it: it then blocks no
merge, but still runs every night until it is fixed.

**To quarantine a test,** add the tag `"quarantine"` in its BUILD file, with a
comment naming its issue (the `Flaky test: <label>` issue the recorder
opened) on the same line or the line above:

```starlark
go_test(
    name = "store_test",
    ...
    tags = ["quarantine"],  # #6912: times out under load, see the issue
)
```

What that does (`.bazelrc`):

- **Every `bazel test` leaves it out**: local runs, pull requests, the merge
  queue and the nightly sweep, even where the test is named explicitly (a
  Presubmit unit). A change whose only test is quarantined runs nothing and
  passes (build-test and the units still build it).
- **It runs nightly, on its own**: `periodic-full-sweep.yaml` runs
  `bazel test --config=quarantine //...` after the sweep, five times per test
  and never from the cache, and `//tools/ci:flaky_record nightly` posts each
  result on the test's issue ("passed all 5 runs", "failed 2 of 5 runs"),
  opening one if there is none. Neither step can fail the sweep or file its
  breakage issue.
- **Conformance holds the rules** (`//tools/conformance`, group QUARANTINE):
  the tag cites an issue; it is never on a test that guards signing,
  notarizing, release packaging, security or migration safety (by package,
  such as `tools/agent-guard` or `tools/release`, or by a word in the label,
  such as `codesign` or `migration`); and it is never on an e2e target, which
  quarantines a spec instead (below).

**To release it,** remove the tag in the pull request that fixes the test.
The nightly results on the issue show whether the fix holds: a test that
passes all five runs night after night is ready. Still flaky by its deadline:
delete it.

## Quarantine (Playwright e2e specs)

The flaky unit in this repo's e2e suite is a *spec* inside one Bazel target
(`//apps/suites/vitruvian-tabs/extension:e2e`), so quarantine happens at the Playwright level, not
the Bazel tag level (tagging the whole target would drop the entire suite).

**To quarantine a spec:**

1. **File a tracking issue** describing the failure signature, evidence
   (run links), and current hypothesis. A quarantine without an issue is a
   silent coverage hole — the conformance of this rule is review, so put the
   issue number in the code comment.
2. Append ` @quarantine` to the spec title and add a `// QUARANTINED (#NNN)`
   comment above it.
3. That's it. The lanes split automatically via two Bazel targets in
   `apps/suites/vitruvian-tabs/extension/BUILD` (the grep filters are baked into `fixed_args`
   there — the service manager execs the Playwright binary directly, so a
   workflow-level `--test_arg` would silently never arrive):
   - **`//apps/suites/vitruvian-tabs/extension:e2e`** (blocking lanes, and any local run) carries
     `--grep-invert @quarantine` — the spec cannot fail unrelated changes.
   - **`//apps/suites/vitruvian-tabs/extension:e2e_quarantine`** (`manual`-tagged; run nightly by
     `vitruvian-tabs-e2e.yaml`'s `schedule:` by explicit label with
     `--nocache_test_results`) carries `--grep @quarantine
     --pass-with-no-tests`, so the spec keeps producing fresh signal and an
     empty register is a clean no-op.

**Exit criteria:** root cause fixed *and* 14 consecutive green nightly
quarantine runs → remove the tag and close the tracking issue. A quarantined
spec with no activity on its issue for 30 days should be escalated (fix it or
delete the test — permanent quarantine is deletion with extra steps).

**Current quarantine register:** search the tree for `@quarantine`; each hit
carries its issue number. (First entries: the two `sync-convergence.spec.ts`
LWW/reorder specs, [#512].)

## Culprit-finding (red nightly sweep)

`periodic-full-sweep.yaml` builds+tests all of `//...` nightly and files a P0
issue on red. Because merge-queue/postsubmit lanes are affected-scoped, a red
sweep means a breakage slipped past graph attribution — possibly landed by any
commit since the last green sweep, across a batch of merges.

`culprit-finder.yaml` (workflow_dispatch) bisects that range mechanically:

- **Inputs:** `good` (last green sweep's commit), `bad` (defaults to the red
  run's commit), `targets` (the failing target(s) from the sweep log).
- **Mechanism:** `git bisect run` driving `bazel test` on exactly the failing
  targets, with the BuildBuddy remote cache making midpoint builds cheap
  (`//tools/ci:bisect_culprit`).
- **Output:** the first-bad commit, posted as a comment on the breakage issue
  when an `issue` number is supplied.

Run it from the breakage issue the sweep filed — the issue body links the
failing run; the run log names the failing targets.

[#512]: https://github.com/VitruvianSoftware/vitruvian-core/issues/512
