# Replay

## Overview
Plans recent main commits (each one a squashed pull request) through the presubmit
planner with the dependency map, without running Bazel, to answer two questions
without waiting for a week of traffic:

- **Mac units** (the default): does the planner wake fewer Mac units than it used to?
  Each commit is planned twice: with the map as it is (the rule from #4815) and with
  the map's `unit_packages` removed (the rule before it).
- **Overlap** (`--overlap`): how often do pull requests that would wait in the merge
  queue together touch the same files, Bazel targets or CI units? That decides whether
  a queue that checks unrelated pull requests side by side would pay off, and what
  stands in its way.

## Usage
```sh
# 1. fetch the map for a recent main commit (for the Mac report it must carry unit_packages)
git fetch origin main
bazel run --run_under="cd $PWD &&" //tools/ci:rdeps_map_ref -- fetch /tmp/map.json $(git rev-parse origin/main)
# 2. Mac units: replay the last 300 commits
bazel run //tools/pipeline/replay -- --map /tmp/map.json --commits 300
# 3. overlap: the last 1,000 merges
bazel run //tools/pipeline/replay -- --overlap --map /tmp/map.json --commits 1000
```

Run it from a checkout at the map's commit, or name one with `--repo-root`. A shallow
clone holds few commits: deepen it first (`git fetch --shallow-since=<date> origin main`).

To set people and agents apart from the bots, list each pull request's branch
(number, tab, branch; 100 a page, newest first) and pass the file:

```sh
for p in 1 2 3 4 5 6 7 8 9 10 11 12; do
  bazel run //tools/agent-app -- read api "repos/{owner}/{repo}/pulls?state=closed&base=main&sort=created&direction=desc&per_page=100&page=$p" --jq '.[] | "\(.number)\t\(.head.ref)"'
done > /tmp/branches.tsv
bazel run //tools/pipeline/replay -- --overlap --map /tmp/map.json --commits 1000 --branches /tmp/branches.tsv
```

`--queued 3,10,30,100` sets how many pull requests waiting together to look at.

## What the overlap report says
For all pull requests, and for people and agents only when `--branches` is given:

- **What a pull request reaches**: some Bazel targets, none (documentation, files no
  package owns), every target (root or toolchain configuration), or not placed.
- **How often two overlap**, for pairs that merged within so many merges of each other
  and for any two in the period: the same file, the same changed package, the same
  Bazel target (a package either changes, a test that depends on a package of each, or
  anything when one reaches every target), and the same CI unit.
- **How many could be checked side by side**: pull requests waiting together fall into
  groups, linked directly or through others. Two tables bracket the answer:
  - linked by file or target as the planner sees reach today. The planner knows reach
    per package and sends root and toolchain configuration everywhere, so a finer
    dependency graph would give fewer links than this;
  - linked by file or changed package only. No dependency graph could give fewer.
- **What they share**: the files, tests and CI units most pull requests have in common,
  and why the ones that reach every target do. These are what to split or narrow.

Who opened a pull request is told from its branch name, by the same rule as
`//tools/merge-queue-stats -- --flow`.

## Invariants
- Live Bazel queries are refused: a commit whose plan needs one is counted as skipped
  (Mac report) or not placed (overlap), never guessed.
- Mac report: the new rule is meant to be narrower. If it ever wakes a unit the old rule
  did not, the report says so.
- Overlap: a commit that is not placed is left out of every comparison, and the report
  says how many there were.

## Limits
- Files are mapped to packages with the current checkout and the current map, so files
  added or moved since the commit are approximated (they usually show up as skipped or
  not placed).
- The Mac report counts wakes, not minutes: multiply by each unit's median job time to
  get minutes.
- Overlap models "waiting together" as merges in a row. At today's volume few pull
  requests really wait together; the report says what a busier queue would hold if the
  mix of work stayed the same.
- The map lists no manual tests (every Swift test is one), so two pull requests that
  meet only in a Mac test show up under "same CI unit", not "same Bazel target".
- Groups join up as more wait together: with enough in the queue, most land in one
  group under any rule. Read the group tables at the queue length you expect.

## Verification
- `bazel test //tools/pipeline/replay:replay_test`
