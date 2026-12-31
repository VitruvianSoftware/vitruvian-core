# GitHub Actions workflows

Reference for the non-obvious automation in this directory. For CI/CD
*terminology*, see [`../CI_DEFINITIONS.md`](../CI_DEFINITIONS.md).

## Merge automation

`main` is protected by a **merge queue** (ruleset `merge-queue`, managed as code
in `infrastructure/pulumi/platform/repo-config`): every PR merges through the
queue once the required status checks pass on the queued (speculative) merge
commit. The robots below feed bot-authored PRs into that queue so they don't
sit waiting on a human.

> ℹ️ The merge-queue ruleset can also require a code-owner review, but that is
> gated off by default (`requireCodeOwnerReview` in `repo-config`) because a
> solo repo has no second reviewer — and, critically, a ruleset **bypass actor's
> bypass applies only to a *direct* merge, never to auto-merge *into* the queue**,
> so a required review would leave every bot PR stuck `REVIEW_REQUIRED` forever.
> Flip the toggle on once there is a second reviewer.

### `agent-pr-open.yaml` — open the PR for an agent's pushed branch

**What it does:** on a push to `agent/<name>/<topic>` (with `<name>` in
`tools/agent-app/agents.tsv`) or `claude/<topic>`, opens a PR into `main` if
the branch has commits `main` lacks and no PR yet. The title is the oldest new
commit's subject, and the description is the commit message(s), then who it
was opened for.

**Why it exists:** a cloud session can push but holds no GitHub App key, so
`//tools/agent-app pr-create` cannot run there, and agent-guard refuses raw
`gh api` writes. The push is the trigger instead, and the session never holds a
key.

**How it is limited:**
- The token is `vitruvian-copybara-sync`'s, narrowed to `pull-requests: write`.
  It can open a PR but cannot push or merge, so the App's ruleset bypass is out
  of reach.
- It never opens a second PR while one is open, and never reopens one a person
  closed unmerged: to try again, push to a new branch.
- The logic is `//tools/ci:agent_pr_open`, and `//tools/ci:agent_pr_open_test`
  pins it, including the trigger and the token narrowing.

**Who the PR is from:** the sync App's bot, not `ipv1337`, so James can approve
it, including protected-path PRs the agent-guard ruleset holds for him.

### `agent-pr-automerge.yaml` — auto-merge cloud-session agent PRs

**What it does:** when `agent-pr-open.yaml` finishes successfully on an
`agent/**` or `claude/**` branch, arms auto-merge (`--squash --auto`) on the
bot-authored PR so it enters the merge queue once required checks pass.

**Why it is a separate `workflow_run` workflow:** `agent-pr-open.yaml` checks
out and builds code from the pushed branch, so its token stays narrowed to
`pull-requests: write`. `agent-pr-automerge.yaml` runs in the default-branch
(`main`) context only, never executes branch code, respects `do-not-automerge`,
`dev-deploy-red`, `beta-not-built`, and draft state, and only arms auto-merge
into the merge queue (which never exercises a ruleset bypass — protected-path
PRs still wait for James's approval).

### `queue-requeue.yaml` — retry after an infrastructure failure, never a failed test

**What it does:** when a run ends red, decides whether the infrastructure or the
change was the reason. It says infrastructure only on proof: a job GitHub never
started, a machine that went away while a job ran, a failed code fetch from
GitHub, an Android emulator that did not boot, a download that failed on the
network, or Bazel's exit code 34 (the remote build service). A failed test,
build or check, or a failure it does not recognise, is left alone.

- **Merge queue** (`requeue`): waits for every queue run on the trial commit to
  finish, then puts the PR back in the queue. It leaves the PR out if any job
  failed for another reason, the PR moved, is held or a draft, or was already
  re-queued twice for that head. It comments on the PR before each re-queue; the
  comment is the counter.
- **Pull request** (`rerun`): re-runs the run's failed jobs once, if the PR is
  open and the run is still the newest on its head. Not after a job was stopped
  by its time limit.

Logic: `//tools/ci:queue_requeue`.

**Why:** none of these say anything about the change, yet each needed a person:
the queue dropped PRs this way (#5827 sat out for two and a half hours), and from
12 to 26 December 2026 failed jobs on pull requests were re-run by hand 34 times,
the red runs having waited 14.5 hours in all. A retry skips no check: the same checks run again
and must pass. `workflows:` must list every workflow with a `merge_group`
trigger, and `//tools/ci:queue_requeue_test` fails when one is missing.

### `flaky-record.yaml` — file every test that flaked in the merge queue

**What it does:** in the merge queue a failing Bazel test runs once more
(`--flaky_test_attempts=2`, in CI's build-test and every Presubmit unit). A
test that fails and then passes on the same code passes the run, and Bazel
marks it `FLAKY`. After each CI or Presubmit merge-queue run, this reads the
run's job logs and opens one issue per flaky test, titled `Flaky test:
<label>`, with a 14-day deadline to fix or delete it, or comments on the open
one. A marker names the run, so a run is never recorded twice. Logic:
`//tools/ci:flaky_record`.

**Why:** a retry that passes must not pass silently
([flaky-tests.md](../../docs/engineering/flaky-tests.md)). It runs from `main`
on `workflow_run` and only writes issues; it changes no run.
`//tools/ci:flaky_record_test` fails when `workflows:` and the retry drift apart.

### `flaky-weekly.yaml` — the merge queue's weekly flake rate

**What it does:** every Monday, `//tools/ci:flaky_record weekly` counts the
flakes the recorder filed over the last seven days, per 100 CI and Presubmit
merge-queue runs, against the week before, and comments on the standing
`Flaky tests: weekly report` issue, with the tests that flaked, the
quarantined ones and the issues past their 14-day deadline. The heading starts
with ⚠ when the rate rose or a deadline passed.

**Why:** flakiness is tracked as a rate, not noticed by chance
([flaky-tests.md](../../docs/engineering/flaky-tests.md)). It only reads runs
and writes that issue.

### `image-update-pr-automerge.yaml` — auto-merge image digest bump PRs

**What it does:** on every bot-authored PR from an `image-updates/*` branch
(argocd-image-updater's write-back, opened by the `image-updates-*-pr.yaml`
workflows), enables auto-merge as the `vitruvian-copybara-sync` App so the
digest bump merges through the queue on green CI. Merging rolls the image out
via ArgoCD. Label a PR `do-not-automerge` (or draft it) to hold it.

### `release-pr-automerge.yaml` — auto-merge release-please PRs

**What it does:** on every bot-authored `release-please--*` PR, enables
auto-merge (as the `vitruvian-copybara-sync` App) so the PR flows through the
merge queue on green CI with **no human step**.

**Why it exists:** release-please only *creates/updates* its release PRs —
nothing else enables auto-merge, so without this robot every release PR sits
open indefinitely (and a maintainer has to merge each by hand).

**How it works:** `pull_request`-triggered. A GitHub **App** installation token
(unlike the default `GITHUB_TOKEN`) *does* trigger downstream workflows, and
secrets are available because `release-please--*` branches are in-repo (not a
fork or Dependabot PR — which is why `dependabot-auto-merge.yaml` must use
`workflow_run` instead). The job runs `gh pr merge --squash --auto`; the merge
queue does the rest.

#### ⚠️ Holding a release PR

By default **every** `release-please--*` PR auto-merges on green CI — including
**deploy-triggering** phase releases (e.g. `gcp-*`, `org-folders`) and
**breaking majors** that need a coordinated cut. To hold one for a maintainer to
handle deliberately, do **either**:

- add the **`do-not-automerge`** label, **or**
- leave the PR a **draft**.

The workflow skips both. To release a held PR back into the auto-merge flow,
**remove the label** (and mark it ready if it was a draft) — the `unlabeled` /
`ready_for_review` events re-trigger the workflow.

The automated gates hold with labels of their own, never with yours:
`release-beta-gate` uses **`beta-not-built`** and `release-hold` uses
**`dev-deploy-red`**. Each clears only its own label when its condition is
green again, and leaves auto-merge off while your `do-not-automerge` is on.
(Before 2026-10-13 they shared your label, and a green beta cleared a hold a
person had just placed on the 3.43.0 release.) A hold must also turn auto-merge
off: `gh pr merge <n> --disable-auto`; the label alone does not stop a merge
that was already armed.

### `release-scope.yaml` — a pull request says which products it releases

**What it does:** fails a pull request that would make release-please release a
product the pull request does not name. Required in the merge queue (context
`release-scope`).

**Why it exists:** release-please proposes a release of a product whenever a
`feat` or `fix` commit on `main` changes a file in that product's folder, and
`main` is squash-merged, so one pull request is one commit. A pull request for
one product that also changes a file in another's folder releases both, and the
second release has nothing in it: the same code published again under a new
version, or an update offered to every user that changes nothing. It happened
three times on 13 October 2026 (#3193, #3211, #3217).

**How it decides:** by release-please's own rules, with the products read from
the `release-please-config.json` files (the code of `//tools/release-scope`
says which rule comes from which file of release-please's source). A pull
request releases a product when what it lands as has a releasing type (`feat`,
`fix`, `perf`, `revert`, a `!`, a `BREAKING CHANGE` footer) and it changes a
file in the product's folder that is not under one of its `exclude-paths`. It
names a product when the scope is the product's `component` or `package-name`,
or an alias in `tools/release-scope/aliases.json` (`desktop` means `vitruvian-atrium`).

**What a pull request lands as:** with more than one commit, its title. With
**one commit, that commit's message**, not the title: that is how GitHub
squashes here. So a one-commit pull request is fixed by changing the commit
(or pushing a second one), not by retitling.

**When it fails**, the log names the product, the files, and three ways out:

1. Split it: the other product's files go in a pull request of their own.
2. If nothing a user gets changes, use a type that does not release: `chore`,
   `ci`, `test`, `docs`, `refactor`, `build`, `style`.
3. If it truly changes each product, say so on a line of its own in the pull
   request's description:

   ```text
   Releases: vitruvian-sdk, vitruvian-github
   ```

   The names are components, as in each `release-please-config.json`.

It runs again when the title or description is edited and when commits are
pushed. release-please's own pull requests and the dependency bots' are left
alone.

### `dependabot-auto-merge.yaml` — auto-merge Dependabot minor/patch PRs

The same idea for Dependabot's grouped `*-minor-patch` PRs, but triggered on
`workflow_run` after CI completes (Dependabot PRs run with restricted secrets on
`pull_request`, so it waits for CI in the default-branch context, then enables
auto-merge as the App). **Major** bumps are never auto-merged — they land as a
single PR for deliberate review.

### `catalog-publish.yaml` and `site-sync-downloads.yaml` — website PRs arm themselves

Each opens or updates one PR that writes into the website (the signed tool
catalog; the downloads list). After pushing, the same step arms auto-merge on
that PR, as the App, at the commit it just pushed (`--match-head-commit`), so
the queue merges it on green CI. Before 2026-10-18 nothing armed them, and they
sat open for hours with green checks.

`//tools/ci:site_pr_automerge` does the arming, tested by
`//tools/ci:site_pr_automerge_test`. Before each push it takes the PR out of
the merge queue if it is queued (GitHub refuses a push to a queued PR's branch,
and turning auto-merge off does not dequeue it), then turns auto-merge off, and
arms again only at the new commit. It does not arm a PR labelled
`do-not-automerge` or `needs-human`, or a draft; it never adds or removes those
labels. A failed arm fails the step, with a warning in the job summary.

### `catalog-await-release.yaml` — await mirror tool release zips

**What it does:** triggers on pushes to `main` touching a mirror-released tool's
`.release-please-manifest.json` (currently Vitruvian Code and Vitruvian
GitHub, matching `releaseManifest` in `catalog/sources.json`), polls the
corresponding mirror GitHub release via `bazel run //catalog:bump -- await`
until every expected zip and `.sha256` sidecar is uploaded, and then starts
`catalog-bump.yaml` on `main`.

**Why it exists:** mirror repositories cannot trigger workflows here without
storing a token for `vitruvian-core`, and GitHub drops many hourly
`catalog-bump` cron runs when busy. Polling from this repository avoids storing
cross-repo tokens in mirrors. On timeout, the job fails red and
`catalog-bump.yaml`'s hourly schedule remains the fallback.

## Required checks

### `ci.yaml` `lints` — seven small checks on one checkout

`license-check`, `lint-naming`, `dupcheck`, `gitops-validate`,
`migration-safety`, `actionlint` and `osv-scan` run as steps of one job,
`lints`, which checks out the repository once. They used to be seven jobs,
each checking out the 410 MB tree for a few seconds of work. On the homelab
light pool those checkouts were 88 of a median 98 seconds per job, and they
started together and shared the homelab's link to GitHub, so they slowed one
another and the heavy Bazel jobs' checkouts (measured on 18 Dec 2026).

Each check keeps its required-check name as a small gate job that needs
`lints`. A gate is skipped, which GitHub counts as passing, unless `lints`
did not succeed and that check's own steps did not pass; then it runs and
fails, naming the check. A green `lints` therefore starts no gate at all,
and a red one turns red exactly the checks that failed. Every lint runs
even when another fails. The `lints` job summary has a table of all seven
results, and its log has the findings.

On a pull request each lint runs only when the `changes` job saw a file it
reads; the merge queue and `main` run all of them. `//tools/ci:lints_gate_test`
holds the wiring, and runs the verdict step's script as written.

### `ci.yaml` `build-test` also runs `conformance-check`

`//tools/conformance:check` and `macos_paths --check` run as steps of
`build-test`, which already checks out the repository and sets up Bazel. They
used to be a workflow of their own, `conformance-check.yaml`, whose job took a
median 168 s on the heavy queue pool, 102 s of it building these two binaries
and 33 s checking out, for about 10 s of checking (25 queue entries, 20 Dec
2026). The heavy pool is the queue's scarcest runner, so this frees one of its
jobs per queue entry.

The steps have `continue-on-error`, so a conformance failure never turns
`build-test` red. They run before the tests, and a `conformance-check` gate
job reports their result under the required check's name: it is skipped (a
pass) when they passed, and fails when they did not, or when `build-test`
ended before it could tell. On a pull request they have their own changed-
paths gate, narrower than `build-test`'s: only docs and markdown skip them. A
release-bot PR skips `build-test`, and so `conformance-check`, on the PR; the
merge queue runs both in full. `//tools/ci:lints_gate_test` holds the wiring.

## Scheduled checks

### `delivery-drift.yaml` — did every app ship what is on `main`?

Hourly, it asks each delivery unit whether the last commit it delivered still
covers everything on `main` that affects it (`//tools/ci:delivery_drift`). A
skipped delivery looks green in the runs list, so this is the check that can
see one.

**Read its verdict from the `delivery-drift verdict` check run** on the commit
it checked, not from the run's colour:

| Check run | Means | What to do |
|---|---|---|
| success | At least one unit was checked and none is behind. Units it skipped are named in the summary. | Nothing. |
| **neutral** | **Nothing was checked.** Every unit was skipped: no app's workflow had a finished run to judge against, or each was parked on an approval. Not a pass. | Nothing for one. Several in a row means the check is blind: look at why in the summary. |
| failure | A unit is behind `main` (DRIFT), its state is UNKNOWN (a failed API read is never a pass), or the check did not finish. | Read the summary and the job log. |

It never waits for deliveries to finish. Each app's delivery workflow starts
on every push, so on a busy day one is nearly always running. Instead, each
unit is judged up to the newest commit its app's workflow has **finished** a
run for; newer commits are still being delivered, and a later check judges
them. A run cancelled by a newer push is passed over (the newer run carries
its commits). A run that finished with a failure still counts, so a failed
delivery is reported. A run parked on an approval leaves its units not
checked. In the runs list a neutral verdict still shows as a green run,
because Actions has no neutral run; the run page carries a "nothing checked"
notice.

### `claude-cli-pin.yaml` — keep the plugin tests' Claude Code CLI current

Weekly (Tuesdays 14:23 UTC, plus `workflow_dispatch`), runs
`bazel run //tools/claude-cli-pin:update`, which moves
`tools/testinfra/claude_cli.bzl` to npm's latest `@anthropic-ai/claude-code`
and its four platform `sha512` checksums. When the pin changes, it mints the
sync App token and opens or updates `chore(testinfra): bump the Claude Code CLI
to <version>` on `chore/claude-cli-pin`; the required `build-test` check runs
the orchestrator plugin tests on the new CLI. See
[`tools/claude-cli-pin/README.md`](../../tools/claude-cli-pin/README.md).

### `model-prices.yaml` — keep orchestrator model prices current

Weekly (Mondays 13:41 UTC, plus `workflow_dispatch`), runs
`bazel run //tools/model-prices:update` against OpenRouter's public
`/api/v1/models` catalog followed by `bazel run //tools/agent-roster -- --write`.
When any price changes within the `--max-change` bound (default 50%), it mints
the sync App token and opens or updates `chore(agents): refresh model prices` on
`chore/model-prices` with the `old → new` table in the pull request body. See
[`tools/model-prices/README.md`](../../tools/model-prices/README.md).

### `*-upstream-watch.yaml` — daily upstream tracking issues

Daily read-only scheduled workflows that run each tracked component's `:track_upstream`
binary (`status --markdown --previous-body ...`) and maintain **one** GitHub tracking
issue per upstream repository (created when `behind + drift > 0`, refreshed daily,
commented only on new upstream landings, and closed automatically when caught up).
See the central registry [`docs/guides/upstream-sync.md`](../../docs/guides/upstream-sync.md):

- `vitruvian-atrium-upstream-watch.yaml` (`//apps/desktop/vitruvian-atrium:track_upstream`)
- `gods-eye-view-upstream-watch.yaml` (`//apps/web/gods-eye-view:track_upstream`)
- `vitruvian-hub-upstream-watch.yaml` (`//apps/extensions/atrium/vitruvian-hub:track_upstream`)
- `vitruvian-scribe-upstream-watch.yaml` (`//apps/extensions/atrium/vitruvian-scribe:track_upstream`)
- `vitruvian-pilot-upstream-watch.yaml` (`//apps/extensions/atrium/vitruvian-pilot:track_upstream`)
- `tinkerglass-upstream-watch.yaml` (`//apps/embedded/tinkerglass:track_upstream`)
