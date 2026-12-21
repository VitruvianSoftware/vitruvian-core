# Replay

## Overview
Plans recent main commits (each one a squashed pull request) through the presubmit
planner with the dependency map, without running Bazel, to answer two questions
without waiting for a week of traffic:

- **Mac units** (the default): which Mac units does the planner wake, against what it
  used to wake? Each commit is planned twice: with the map as it is (the rule from #4815:
  a Mac unit wakes when a changed package is one of its own or one its own targets reach)
  and with the map's `unit_packages` removed (the rule before it: a Mac unit wakes when
  something under its own packages changed or a test there is affected).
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
# 3. per-file selection against the per-package rule (a map with files and unit_files)
bazel run //tools/pipeline/replay -- --per-file --map /tmp/map.json --commits 300
# 4. overlap: the last 1,000 merges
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

## What the Mac report says
How many commits wake each Mac unit under the old rule and under the new one, then the
wakes only one of them makes. Neither rule wakes a subset of what the other does, so a
unit's count can go either way:

- **Only the old rule** (counted): something under the unit's own packages changed, or a
  test there was affected, and the unit's targets reach none of the changed packages. An
  Android-only change in a suite woke the suite's Mac unit this way. These are the wakes
  #4815 saves.
- **Only the new rule** (listed, with the package): a changed package is one the unit's
  own targets reach from outside the unit's own packages, such as a shared Swift package
  an app links. The old rule went by the tests the map lists, and the map lists no manual
  test (every Swift test is manual). So it saw such a package only when some other test
  under the unit's packages happened to depend on it too; otherwise a change there did
  not wake the unit. These wakes are what the rule is for, not a fault.
- **A warning**, only when the new rule wakes a unit and no changed package is one its
  targets reach. The planner's rule does not allow that, so it is a bug to look at.

The table of units and reached packages shows which dependencies cost the most wakes.
Reach is per package, as it is everywhere in the map: a unit that uses one file of a
package wakes for any change in that package. To see what a unit uses in a package:

```sh
bazel query 'deps(set(<the unit's test_targets>)) intersect //<package>:*'
```

Measured on 17 December 2026 over the 999 commits ending at `dba4b6d862`, of which 931
could be planned: 357 wakes under the old rule, 403 under the new; 20 only the old rule
made and 66 only the new one. Of the 66, checked against `bazel query` at that commit, 47
changed a source file the unit's targets build from, 8 changed only a BUILD or `.bzl` file
of a package they reach, and 11 changed only other files of such a package. Nine of those
11 are `mac-tools`, which uses one file of `apps/desktop/vitruvian-atrium` (`Info.plist`,
read by Scribe's `minos_test`) and so wakes for any change to the Atrium app: 27 of the
66, 15 of them with `Info.plist` itself changed.

`mac-tools` no longer reaches that package. Each extension's `minos_test` now takes the
app's oldest macOS from `catalog::bump::APP_OLDEST_MACOS`, which `//catalog:catalog_test`
holds equal to `Info.plist`. Replayed over the same commits without that reach, `mac-tools`
wakes 234 times under the new rule, not 260.

## What the per-file report says

`--per-file` plans each commit twice: with the map as it is, and with its
per-file fields removed (`files`, `unit_files`, and `unit_packages` cut back to
macOS units, as maps were before). It counts every unit each plan wakes, macOS
units among them, and the commits that wake none, then lists the units whose
count changed. Per-file selection should only ever wake fewer units; a wake only
it makes is listed at the end, by commit and unit, to be checked. The map must
carry `files` and `unit_files` (built with this planner's `--emit-rdeps-map`).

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
- Mac report: the two rules are compared, not ranked. Every wake only the new rule makes
  is listed with the changed package the unit's targets reach. One with no such package is
  a warning, never dropped.
- Overlap: a commit that is not placed is left out of every comparison, and the report
  says how many there were.

## Limits
- Files are mapped to packages with the current checkout and the current map, so files
  added or moved since the commit are approximated (they usually show up as skipped or
  not placed).
- The Mac report counts wakes, not minutes: multiply by each unit's median job time to
  get minutes.
- The Mac report knows packages, not files: it says a commit changed a package a unit's
  targets reach, not that it changed a file they use.
- Overlap models "waiting together" as merges in a row. At today's volume few pull
  requests really wait together; the report says what a busier queue would hold if the
  mix of work stayed the same.
- The map lists no manual tests (every Swift test is one), so two pull requests that
  meet only in a Mac test show up under "same CI unit", not "same Bazel target".
- Groups join up as more wait together: with enough in the queue, most land in one
  group under any rule. Read the group tables at the queue length you expect.

## Verification
- `bazel test //tools/pipeline/replay:replay_test`
