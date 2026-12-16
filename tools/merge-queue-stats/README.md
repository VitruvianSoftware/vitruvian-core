# Merge Queue Stats

## Overview
How `main`'s merge queue is doing over a window of days, and how long a merged
change then takes to reach users, and what all of it costs in workflow runs
and runner time. Four reports, all Markdown on stdout:

| Report | Answers | Reads |
|---|---|---|
| default | Queue time, ejections by GitHub's own reason, failed push runs on `main`, reverts | GraphQL and REST |
| `--flow` | Where each pull request's time went, who filled the queue, and **why** the queue ejected the ones it did | REST only, so it also runs where GraphQL is closed (a cloud agent session) |
| `--releases` | How long a merged change takes to become installable, for each product, and which step of the release took the time | REST only |
| `--runners` | Workflow runs per merged pull request, how long a job waits for a runner, and runner time and its list price per merge | REST only |

```sh
bazel run //tools/merge-queue-stats -- --since 2026-12-02 --flow
bazel run //tools/merge-queue-stats -- --since 2026-12-02 --releases
bazel run //tools/merge-queue-stats -- --since 2026-12-02 --until 2026-12-16 --runners
bazel run //tools/merge-queue-stats -- --since 2026-12-02 --until 2026-12-09
```

`--since` and `--until` are UTC dates or datetimes; `--until` defaults to now.
The token comes from `GH_TOKEN`, `GITHUB_TOKEN` or `gh auth token`, and only
needs to read the repository.

## The `--flow` report
For pull requests merged in the window:

- **Opened to merged**, split into opened to first queued (review and the
  pull request's own checks), first queued to merged (with every retry), last
  queued to merged, and the checks on the attempt that merged. Median and p90.
- **Merged on the first attempt.**
- **Who filled the queue**, told from the branch name: people and agents;
  release, catalog and image bookkeeping (`release-please--`, `image-updates/`,
  `catalog/`, `auto/`); dependency bots (`renovate/`, `dependabot/`).

For queue entries started in the window:

- **Ejection rate**, and who took entries out by hand.
- **Merge groups built** and **merge-queue workflow runs** per merged pull
  request: what one landing costs in rebuilt groups and runs.
- **Ejections by cause**, each split by who opened the pull request, then one
  row per ejection with its evidence and what became of it.

### How a cause is decided
REST does not say why the queue removed a pull request, so the cause is
inferred from the last merge group GitHub built for that entry. Each ejection
prints its evidence so the call can be checked.

Three things about GitHub's data shape the reading:

- **Only jobs that ended before the ejection count**, whatever their run
  says. The ejection cancels what is still in flight, so the run that holds
  the cause usually reads as cancelled, and the jobs it cancelled while they
  waited for a runner must not read as "no runner".
- **Every attempt of a re-run run is read.** A failed run started again
  afterwards reads as a success, with the failed attempt behind it.
- **A pull request closed while queued is a withdrawal**, not an ejection,
  although the removal is the queue bot's. It counts under "took out".

In order:

| Evidence | Cause |
|---|---|
| A job failed in a build, test or check step, and the pull request later merged with no new commit | flaky |
| The same, but it took a new commit, and that job had passed on the pull request's own run | clash with other changes |
| The same, but that job had not run, or was failing, on the pull request's own run | real bug the PR's own run missed |
| A job was cancelled before any runner took it, lost its runner, timed out, or failed in a set-up step | infrastructure |
| No check ran at all | clash (GitHub could not build the merge commit) |
| Nothing failed, and the entry waited as long as the queue allows | infrastructure |
| Anything else, including a failure nobody retried | unknown |

"No check ran" is the weakest evidence of the six. On this repository it is
nearly always a real conflict: two bookkeeping pull requests that edit the
same file (catalog bumps), where the second is regenerated and then merges.

Jobs that only report another job's result (`gate/all-required-passed`,
`build-macos`) never count as the failure. That list is `GATES` in
`src/flow.rs`; keep it in step with `GATES` in `tools/ci/src/queue_requeue/lib.rs`.

### Cost
About one request per pull request touched in the window, plus one per 100
merge-queue runs and a few per ejection: roughly 130 requests and 90 seconds
for a day of 100 merges. A workflow's own `GITHUB_TOKEN` allows 1,000 an hour.

## The `--releases` report
`--flow` ends when a pull request merges. This report starts there, and
follows each release published in the window to the moment a user could
install it.

A product reaches users by one of three routes, told from the data:

| Route | Which products | Installable when |
|---|---|---|
| tool catalog | The tools `catalog/sources.json` lists | A signed-catalog pull request (`auto/catalog-publish`) that lists the version, or a later one, has merged, and the website holding it has been exported (`copybara-export-site-vitruviansoftware-dev`) |
| release files | Any other product with a file on one of its releases in the window (Atrium, whose own updater reads the release) | The last file is attached to the release |
| the release itself | A product that attached no file to any release in the window (the SDK) | The release is published |

For each route and each product:

- **Change merged to installable**, for each change the release notes name.
  Median and p90, nearest rank.
- **Release PR merged to installable**: the pipeline's own time, with the wait
  for the release pull request left out.
- **Where the time goes**: the median of each step, measured from the step
  before it. Release PR merged (from the last change to merge), release
  published, files attached, catalog PR opened, catalog PR merged, signed
  catalog merged, website exported.
- **Releases the catalog skipped**: the next release came out before this
  one's catalog pull request merged, so the catalog went straight to the later
  version and the change shipped in that one.
- **Slowest releases**, each with its longest step, and the releases that are
  **not installable yet**.

### How a release is followed
Only what GitHub recorded is used:

- **Its changes** are the pull requests its release notes name: the last link
  on each line, since a revert's line names the reverted pull request first.
  So a change is a commit of a kind release-please lists (`feat`, `fix`).
- **Its release pull request** is the merged one on release-please's branch
  for the component whose title names the version. A release without one is
  left out and counted: `vitruvian-v…` repeats each Atrium release under the
  name older Macs look for.
- **Whether a signed catalog lists it** is read from the website's copy of the
  catalog at that pull request's merge commit, not inferred from timing.
- **A release from before its tool was in the catalog** is left out and
  counted. A person lists a tool the first time, and that wait is not the
  pipeline's. The test: the first signed catalog after the release does not
  hold the tool at all.
- **The export** is the first to finish among the runs that carry the merge: a
  run for the merge's own commit, or one started at the merge or after it.
  The queue can merge several pull requests in one push, and the run for the
  last commit can finish before the run for an earlier one.

### What it does not see
- The website's own build and deploy, which run in the repository the website
  is exported to. A catalog release is installable a few minutes after the
  time this report gives.
- The build of a tool whose files come from a mirror repository (Vitruvian
  Code, Vitruvian GitHub). It is inside the "catalog PR opened" step.
- Vitruvian Remote's Android update feed, a second pull request
  (`auto/remote-update-feed`) signed by the same publish step. The report
  follows Remote's Mac extension only.
- Commits release-please does not list. A `chore` or `docs` change ships with
  the next release and is not timed.

### Cost
One request per 100 pull requests touched in the window, per 100 releases and
per 100 export runs, plus one per signed catalog: about 120 requests and 40
seconds for two weeks.

## The `--runners` report
`--flow` times a pull request. This report counts what its landing sets in
motion: every workflow run, the runners its jobs wait for, and the minutes
they spend there. The targets these figures are held to are in
[the CI/CD approach](../../docs/engineering/ci-cd-approach.md#5-targets-for-the-merge-queue).

It gives three readings, each on its own evidence:

- **Workflow runs** are counted, not sampled: every run created in the window,
  by what started it and by workflow, with how many ended as skipped (a run
  whose every job was skipped started no job and used no runner). Per merged
  pull request, and per merge by people and agents (the `--flow` rule for who
  opened a pull request).
- **One queue entry** and **runner wait in the queue** come from every job of
  100 of the window's merge groups, picked at random: runs and jobs per group,
  how many groups ask for a Mac, and for each kind of runner the median and
  p90 wait.
- **Runner wait across every run**, and **runner time**, come from the jobs of
  about 500 runs. Runner time is given by kind of runner and by what started
  the run, per merge, and at GitHub's list price.

### How a job is read
- **A wait** runs from GitHub creating the job to a runner starting it. GitHub
  creates a job once the jobs it `needs` are done, so time blocked on another
  job is not wait. Time held by a `concurrency` group or an environment's
  approval is, because GitHub does not tell them apart.
- **The runner** is told from the job's `runs-on` labels: Mac for a label that
  holds `mac` or `xcode`, Windows for `windows`, Linux otherwise; hosted for
  one of GitHub's images (`ubuntu-`, `macos-`, `xcode-`, `windows-`) with no
  `self-hosted` label beside it, the repository's own otherwise.
- **A job cancelled before any runner took it** has no runner group. GitHub
  gives its start as its creation, so read like any other job it would show
  no wait and a long run that never happened. It is in no wait and no runner
  time. Most are cancelled the moment GitHub creates them, with their run; the
  ones cancelled after more than five minutes are counted beside the waits. A
  kind of runner with many of those is slower than its waits say.
- **A skipped job** asked for no runner. Nor did a check that GitHub lists as a
  job (no labels, no runner group, a conclusion other than cancelled).
- **A re-run run** is read as its last attempt only.

### How the sample is drawn
A random sample of runs is far too loose for runner time: half the runs are
skipped in a second, and a handful of workflows hold nearly all the minutes.
So the report lists every run first, and uses what the list already says:

- Runs that ended as skipped are set aside. They used no runner.
- The rest are grouped by workflow and by what started them. The pairs that
  hold 95% of the window's wall-clock time get a stratum each; the small ones
  are pooled by what started them. A run counts for at most two hours of
  wall-clock, so one parked on an approval does not own the sample.
- Each stratum is read in proportion to its wall-clock time, at least three
  runs, or whole if it has fewer.
- Each figure is the stratum's mean times its size, added up. The **±** beside
  it is the range the real figure is in 19 times in 20.
- A p90 has no such formula. **p90 likely between** is where it falls 9 times
  in 10 when the sample is drawn again from itself, 1,000 times. Whole merge
  groups and whole runs are redrawn, since their jobs wait together.

The picks are seeded from the repository and the window, so the same question
reads the same runs and prints the same figures. `--groups N` and `--sample N`
read more and narrow every range. The Mac p90 in the queue is the loosest
figure: few jobs ask for a Mac, and the ones in a slow hour all wait together.
A queue range is also narrowed for the share of the window's merge groups that
were read. `--groups` at or above the number built reads them all, and the
queue figures are then the window's own, with no range.

### What it does not see
- What held a job before it started. A wait behind a `concurrency` group looks
  the same as a wait for a runner.
- Runner time of earlier attempts of a re-run run.
- What a self-hosted minute costs. Only GitHub's hosted runners have a list
  price ($0.006 a minute on Linux, $0.062 on Mac, $0.010 on Windows, for the
  standard sizes, read on 16 December 2026). A public repository is not
  charged it: the figure is what the same use costs on a private one.
- Larger hosted runners. A job on one is priced as the standard size.

### Cost
One request per 100 runs created in the window, one per sampled run and one
per run of a sampled merge group: about 2,200 requests for two weeks of 4,800
runs a day. They go six at a time, which takes about seven minutes. The report
ends by saying how many it made.

GitHub allows a token 5,000 requests an hour (15,000 in some organizations)
and counts everything that token does, so a large read can leave the token's
other users refused until the hour is up. A run therefore makes 4,000 requests
at most. One that would need more stops before it reads any job and says how
many it would take; `--requests N` allows it. Reading every merge group of two
weeks takes about 11,000.

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for tools/merge-queue-stats/src.
