# CI/CD Approach and Tooling

This document outlines the philosophy, tools, and scripts that power our CI/CD pipelines in the `vitruvian-core` monorepo.

## 1. Philosophy: Smart CI with Safety Nets

In a large monorepo, running `bazel test //...` and deploying every application on every single commit is slow and expensive. We use **Smart CI**—graph-based analysis to determine the exact subset of targets affected by a code change.

However, graph analysis introduces risk: if the tool fails or misinterprets a change, it could silently skip a critical test or deployment. To prevent this, our pipeline enforces strict **Safety Invariants**:
*   **Fail-Open Deployments**: If our CI tooling fails to determine what changed, we assume *everything* changed and deploy the application. A redundant deploy is an idempotent blue-green no-op; a silently skipped deploy is a production incident.
*   **Fail-Closed Testing**: If CI tooling fails to determine what tests to run, we fall back to a full `bazel test //...` sweep.
*   **Global-Impact Guards**: Any change to fundamental build configurations (like `MODULE.bazel`, `.bazelrc`, or `tools/`) bypasses graph analysis and forces a full test sweep and deployment.
*   **Nightly Full Sweep**: A scheduled job runs `bazel test //...` every night. This acts as a backstop, ensuring that any edge-case miss by our Smart CI tooling is caught within 24 hours.

## 2. Tooling: `target-determinator` vs. `bazel-diff`

To calculate affected targets, we use **[`target-determinator`](https://github.com/bazel-contrib/target-determinator)** (maintained by Bazel Contrib). 

### Why `target-determinator`?
*   It uses Bazel's `cquery` (configured query), meaning it accurately understands our build flags and `select()` statements when determining what changed.
*   It maintains a local cache of the graph to speed up subsequent runs.

### What about `bazel-diff`?
`bazel-diff` (originally by Tinder) is another industry-standard tool. It uses Bazel's standard `query` (which is less configuration-aware but often faster and avoids command-line limits). While `bazel-diff` is an excellent tool for massive scale, we use `target-determinator` because its `cquery` approach is more accurate for our configured builds, and our wrapper scripts mitigate its fragility (such as crashing on broken commits) via our fail-open safety nets.

## 3. The Core Scripts

Our CI/CD pipelines do not invoke `target-determinator` directly. Instead, they call custom Bash scripts that enforce our safety invariants and global-impact guards. These scripts live in `tools/ci/`:

### `//tools/ci:affected_targets`
*   **Purpose:** Determines which tests to run on PRs (`pull_request`) and merge queues (`merge_group`).
*   **How it works:**
    1. Computes the merge-base of the PR.
    2. Checks if any "global-impact" files (e.g., `MODULE.bazel`) changed. If so, it falls back to a full `//...` sweep.
    3. Runs `target-determinator` to get the exact list of affected targets.
    4. If `target-determinator` errors, it logs a degraded warning and falls back to a full `//...` sweep.
    5. Builds the affected targets and tests them using `--build_tests_only`.

### `//tools/ci:deploy_affected`
*   **Purpose:** Determines whether to deploy an application (e.g., Vitruvian Tabs) when a commit lands on `main`.
*   **How it works:**
    1. Takes a list of the application's deployable artifacts (e.g., `//apps/suites/vitruvian-tabs/api:image_push`) via the `DEPLOY_TARGETS` environment variable.
    2. Checks if any non-graph files (like the Pulumi program or the workflow file itself) changed. If so, returns `affected=true`.
    3. Checks the global-impact guard. If triggered, returns `affected=true`.
    4. Runs `target-determinator` over *only* the `DEPLOY_TARGETS` universe. 
    5. If `target-determinator` errors, it logs a degraded warning and returns `affected=true` (Fail-Open).
    6. If the deploy targets are in the affected list, the application deploys.

### The `target-determinator` pin
*   **Purpose:** The exact version and checksum of `target-determinator`, and its checksum-verified download, live in the deploy gate (`TD_VERSION`/`TD_SHA256` in `tools/ci/src/deploy_affected/lib.rs`), its only user.

## 4. CI/CD Terminology

For a quick reference of terms like *Presubmit*, *RBE*, *Blue-green deploy*, and *Quarantine lanes*, see our [CI Definitions](../../.github/CI_DEFINITIONS.md) document.

## 5. Targets for the merge queue

Sections 1 to 3 say how CI decides what to run. This section says how well the path from a ready pull request to `main` has to perform, in numbers, so that a change to the pipeline is judged by a measurement. The targets were set on 16 December 2026. They are sized for 100 developers working with agents and landing about 2,500 pull requests a day between them; the repository lands about 63 a day today.

| Measure | Today | After phase 1 | After phase 2 | End state |
|---|---|---|---|---|
| Queue run time, p90 | 30.9 min (median 11.6) | 5 min | 5 min at five times today's load | 5 min at 2,500 merges a day |
| Ejection rate | 10.1% (104 of 1,025) | 1%, held for 14 days | 0.5% | 0.5% |
| Runner wait, Linux, p90 | 6.3 min in the queue, about 11.4 on pull request runs | 5 min | 2 min at five times today's load | 2 min |
| Runner wait, Mac, p90 | 21.4 min in the queue (median 3.4) | 15 min | 5 min | 5 min |
| Workflow runs per landed pull request | 76 | 40 | 40 | 20 |
| Cost per developer merge | $0 paid; about $6.87 at list price; about 490 runner-minutes | 325 runner-minutes | $1.00, everything included | $0.50 |

"Today" is the two weeks from 2 to 16 December 2026, in which 883 pull requests merged, 345 of them opened by people and agents.

The phases are stages of the work, not dates:

*   **Phase 1, a fast and boring queue.** A queue run is mostly cache hits, and almost never fails for a reason the pull request's own run could have caught.
*   **Phase 2, elastic capacity.** Runners, Macs and remote execution grow with load, and the queue no longer depends on the homelab.
*   **End state.** 2,500 merges a day, held for five working days.

Two more figures decide whether phase 1 is done, because they are why a queue run is slow today:

| Measure | Today | After phase 1 |
|---|---|---|
| Jobs that take a runner, per queue entry | 25 at the median, 34 at p90 | 3 on Linux, plus Mac jobs only when a Mac is needed |
| Queue entries that ask for a Mac | 51% | under 30% |

### What each measure means

*   **Queue run time** is the checks on the attempt that merged: from the first workflow run of that merge group starting to the last one ending. Median and p90, nearest rank.
*   **Ejection rate** is the entries the queue itself dropped, divided by the entries started. Entries a person or a bot took out do not count.
*   **Runner wait** is, for each job a runner took, the time from GitHub creating the job to a runner starting it. Skipped jobs are left out. So are jobs cancelled before any runner took them: the ones cancelled after more than five minutes are counted beside the waits, and a kind of runner with many of them is slower than its waits say.
*   **Workflow runs per landed pull request** is every workflow run created in the window, whatever started it, divided by the pull requests merged.
*   **A developer merge** is a merged pull request that a person or an agent opened, as against release, catalog and image bookkeeping and the dependency bots. Bookkeeping exists to serve developer merges, so its cost lands on them.
*   **Cost per developer merge** is what the window's runners, remote execution and Mac capacity cost, divided by developer merges. Nothing is billed today, so until something is it is read two ways: as the minutes jobs spent on runners, and as GitHub's list price for the hosted ones.

### How to read them

Every figure comes from `//tools/merge-queue-stats`, over any window:

```sh
bazel run //tools/merge-queue-stats -- --since 2026-12-02 --until 2026-12-16 --flow
bazel run //tools/merge-queue-stats -- --since 2026-12-02 --until 2026-12-16 --runners
```

| Measure | Report | Where in it |
|---|---|---|
| Queue run time | `--flow` | "Checks on the attempt that merged" |
| Ejection rate | `--flow` | "Queue entries started" |
| Runner wait | `--runners` | "Runner wait in the queue", and the `pull_request` rows of "Runner wait, every run" |
| Workflow runs per landed pull request | `--runners` | "Workflow runs", per merged pull request |
| Cost per developer merge | `--runners` | "Runner time", per merge by people and agents |
| Jobs per queue entry, entries that ask for a Mac | `--runners` | "One queue entry" |

`--runners` counts workflow runs exactly, and reads runner waits and runner time from a sample, each with the range it is likely to sit in. As written above it reads 100 merge groups and about 500 runs, in about 2,200 requests to GitHub.

Between two readings, the **Queue targets** row of the *CI pipelines* Grafana dashboard draws the trend, from the events GitHub sends for every run and job, with the phase 1 target as a red line. It shows runner wait in the queue for Linux and for Mac, workflow runs per closed pull request, and jobs per queue entry by type of runner. It also shows two near relatives of a measure, which are not the measure: the run time of the slowest workflow in the queue (an entry takes at least that long), and runner minutes per closed pull request (every pull request, not only a developer's). It cannot show the ejection rate or cost per developer merge. The reports are the reading that decides whether a target is met.

The figures in this section were read with `--groups 2000 --sample 2000 --requests 12000` added. That reads every merge group of the window, so the queue figures are the window's own and not an estimate, and it puts runner time within about 7%. It also makes about 11,000 requests, most of what GitHub allows one token in an hour, so run it when nothing else needs that token. [The tool's README](../../tools/merge-queue-stats/README.md) says how each report decides what it counts.

### What the baseline shows

*   **Nearly half of all workflow runs do nothing.** 31,037 of the 66,959 runs ended as skipped. `Queue requeue` alone starts 20 times for each landed pull request (17,961 runs, 17,893 of them skipped), because it wakes on every finished run of eight workflows. With `notify-ci-issues` and `Dependabot auto-merge`, which also wake when another workflow finishes, that is 28 skipped runs of the 76 per landed pull request.
*   **Queue jobs wait longer than they run.** The jobs of the window's 1,101 merge groups waited 71,229 minutes for a runner and ran for 59,789: 1.19 minutes of waiting for each minute of work.
*   **The homelab runners are the Linux bottleneck in the queue.** A job waits 9.6 minutes for one at p90, against 5.0 for one of GitHub's hosted Linux runners. A queue entry starts 10 homelab jobs on average, and the pool holds 8 runners at most (`maxRunners` in `gitops/argocd/platform/actions-runners/applicationset.yaml`).
*   **A Mac is the scarcest runner.** 51% of queue entries ask for one. A Mac job waits 3.4 minutes at the median and 21.4 at p90. Beside the 1,393 Mac jobs that got a runner, 173 were cancelled after waiting more than five minutes without one.
*   **Runners cost nothing today**, because the repository is public and the Linux queue pool is the homelab. The same hosted use at GitHub's list price would be about $2,370 for the two weeks, 71% of it for Mac minutes. At 2,500 developer merges a day over 22 working days, today's habits would cost about $380,000 a month.

### Limits

*   Remote execution is not visible from GitHub, so cost per developer merge covers runners only today.
*   A runner wait includes time a job was held by a `concurrency` group or by an environment's approval. GitHub does not tell that apart from waiting for a runner.
*   Runner time, its list price and the waits outside the queue are read from a sample. The report prints the range beside each.
*   The window is two weeks at about 63 merges a day. The phase 2 targets are stated at five times that load, and cannot be checked until a replay or real load reaches it.
