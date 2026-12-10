// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Black-box tests for //tools/ci:queue_requeue, which puts a PR back in the
//! merge queue when the queue dropped it only because GitHub never started one
//! of its jobs. Runs the REAL binary with a fake `gh` (hermetic: no network,
//! no token). The job shapes are the ones #5811's three drops on 2026-12-04
//! actually had.

use ci_testkit::{assert_has, assert_lacks, bin, read, write, write_exe, Output, Run, TempDir};

const SHA: &str = "45da753de3d8e3f2917156ce9fe76ab2c1b20f95";
/// The commit on main the trial sits on: what the queue branch name carries.
/// It is NOT the PR head (#5920).
const BASE: &str = "443454151f85e7c1f1b6c2d0a9e3d7b4c5a6f701";
const TRIAL: &str = "0c584cdc28650c6e1c9161fc9fb28ce331268dbc";
const NOT_ACQUIRED: &str =
    "The job was not acquired by Runner of type hosted even after multiple attempts";

/// Answers from fixture files in $FX (already in the shape `--jq` would give)
/// and logs each call's `$*` to $FAKE_GH_LOG. `runs` may be a sequence:
/// runs.1, runs.2, ... are answered in turn, the last one repeating.
/// A `<name>.rc` fixture makes that call fail.
const FAKE_GH: &str = r#"#!/usr/bin/env bash
echo "$*" >> "${FAKE_GH_LOG}"
answer() {
  if [ -f "${FX}/$1.rc" ]; then echo "gh: HTTP 502" >&2; exit 1; fi
  [ -f "${FX}/$1" ] && cat "${FX}/$1"
  exit 0
}
case "$1" in
  pr)
    case "$2" in
      merge) answer merge ;;
      comment) printf '%s' "$7" > "${FX}/posted"; answer comment ;;
    esac
    ;;
  api)
    if [ "$2" = graphql ]; then answer pr; fi
    path="$2"; [ "$2" = --paginate ] && path="$3"
    case "$path" in
      *actions/runs\?head_sha=*)
        if [ -f "${FX}/runs.1" ]; then
          n=$(( $(cat "${FX}/runs.n" 2>/dev/null || echo 0) + 1 ))
          echo "$n" > "${FX}/runs.n"
          while [ ! -f "${FX}/runs.$n" ]; do n=$((n - 1)); done
          answer "runs.$n"
        fi
        answer runs ;;
      */actions/runs/*/jobs*) id="${path#*/actions/runs/}"; answer "jobs.${id%%/*}" ;;
      */check-runs/*/annotations) id="${path#*/check-runs/}"; answer "ann.${id%%/*}" ;;
      */issues/*/comments*)
        if [ -f "${FX}/comments.1" ]; then
          n=$(( $(cat "${FX}/comments.n" 2>/dev/null || echo 0) + 1 ))
          echo "$n" > "${FX}/comments.n"
          while [ ! -f "${FX}/comments.$n" ]; do n=$((n - 1)); done
          answer "comments.$n"
        fi
        answer comments ;;
      */commits/*/check-suites*) answer suites ;;
    esac
    echo "unexpected fake gh api path: $path" >&2; exit 99
    ;;
esac
echo "unexpected fake gh invocation: $*" >&2; exit 99
"#;

struct Rq {
    dir: TempDir,
    branch: String,
}

struct Ran {
    o: Output,
    log: String,
    posted: String,
}

impl Ran {
    fn show(&self) -> String {
        format!(
            "exit {}\n--- stdout\n{}--- stderr\n{}--- gh log\n{}",
            self.o.code, self.o.stdout, self.o.stderr, self.log
        )
    }
    fn requeued(&self) -> bool {
        self.log
            .lines()
            .any(|l| l == "pr merge 5811 -R owner/repo --squash --auto")
    }
    fn commented(&self) -> bool {
        self.log
            .lines()
            .any(|l| l.starts_with("pr comment 5811 -R owner/repo --body"))
    }
    fn yes(&self, cond: bool, what: &str) {
        assert!(cond, "{what}\n{}", self.show());
    }
    fn left_alone(&self, why: &str) {
        self.yes(self.o.code == 0, "always exits 0");
        self.yes(!self.requeued(), "must not re-queue");
        self.yes(!self.commented(), "must not comment");
        assert_has(&self.o.stdout, why, "the reason it was left alone");
    }
}

impl Rq {
    /// #5811's third drop: Presubmit failed because GitHub never started the
    /// courier engine Mac job; the gate failed for it; CI passed.
    fn presubmit_drop() -> Rq {
        let dir = TempDir::new();
        write_exe(dir.join("bin/gh"), FAKE_GH);
        let r = Rq {
            dir,
            branch: format!("gh-readonly-queue/main/pr-5811-{BASE}"),
        };
        r.fx(
            "runs",
            "100\tcompleted\tfailure\t2026-12-04T18:29:14Z\tPresubmit\n101\tcompleted\tsuccess\t2026-12-04T18:29:14Z\tCI\n",
        )
        .fx(
            "jobs.100",
            "7\tcancelled\t\tvitruvian-courier-engine-macos\n\
                 8\tfailure\tGitHub Actions 1000499555\tgate/all-required-passed\n\
                 9\tsuccess\tGitHub Actions 1000499000\tvitruvian-sdk\n\
                 6\tskipped\t\tvitruvian-tabs-web\n",
        )
        .fx("ann.7", NOT_ACQUIRED)
        .fx("pr", &format!("OPEN\t{SHA}\t\tfalse\tfalse\tci\n"))
        .fx("comments", "")
        // The head first reached GitHub before the 18:29:14 queue run.
        .fx("suites", "2026-12-04T17:00:05Z\n2026-12-04T17:00:00Z\n");
        r
    }

    fn fx(&self, name: &str, contents: &str) -> &Rq {
        write(self.dir.join("fx").join(name), contents);
        self
    }

    fn rm(&self, name: &str) -> &Rq {
        let _ = std::fs::remove_file(self.dir.join("fx").join(name));
        self
    }

    fn go(&self) -> Ran {
        self.go_with(&[])
    }

    fn go_with(&self, extra: &[(&str, &str)]) -> Ran {
        let log = self.dir.join("gh.log");
        write(&log, "");
        let mut run = Run::new(&bin("BIN"))
            .path_first(&self.dir.join("bin"))
            .env("FX", self.dir.join("fx"))
            .env("FAKE_GH_LOG", &log)
            .env("REPO", "owner/repo")
            .env("HEAD_BRANCH", &self.branch)
            .env("HEAD_SHA", TRIAL)
            .env("POLL_SECONDS", "0");
        for (k, v) in extra {
            run = run.env(k, v);
        }
        let o = run.go();
        let posted_path = self.dir.join("fx/posted");
        let posted = if posted_path.exists() {
            read(&posted_path)
        } else {
            String::new()
        };
        Ran {
            o,
            log: read(&log),
            posted,
        }
    }
}

#[test]
fn requeues_a_pr_github_never_started_a_job_for() {
    let r = Rq::presubmit_drop().go();
    r.yes(r.o.code == 0, "exits 0");
    r.yes(
        r.requeued(),
        "puts the PR back with gh pr merge --squash --auto",
    );
    r.yes(r.commented(), "says so on the PR");
    assert_has(
        &r.posted,
        "Presubmit / vitruvian-courier-engine-macos",
        "names the job",
    );
    assert_has(&r.posted, "re-queue 1 of 2", "counts the attempt");
    assert_has(
        &r.posted,
        "Trying to put this back",
        "does not claim success before it happens",
    );
    assert_has(
        &r.posted,
        "queue it again by hand",
        "says what to do if it failed",
    );
    assert_has(
        &r.posted,
        &format!("<!-- queue-requeue:{SHA} -->"),
        "carries the counter marker",
    );
    assert_has(
        &r.log,
        &format!("head_sha={TRIAL}&event=merge_group"),
        "looks up every run on the trial commit",
    );
    // Only failed runs are opened; CI passed.
    assert_lacks(&r.log, "runs/101/jobs", "a passing run is not opened");
    // Only the unstarted job's annotations are read.
    assert_lacks(
        &r.log,
        "check-runs/8/",
        "the gate's annotations are not needed",
    );
}

/// #5811's first drop: CI's macos-build never started, build-macos failed for
/// it, and the queue cancelled Presubmit (jobs with and without a runner).
#[test]
fn requeues_when_the_queue_cancelled_the_sibling_run() {
    let r = Rq::presubmit_drop();
    r.fx("runs", "100\tcompleted\tfailure\t2026-12-04T18:29:14Z\tCI\n101\tcompleted\tcancelled\t2026-12-04T18:29:14Z\tPresubmit\n")
        .fx(
            "jobs.100",
            "7\tcancelled\t\tmacos-build\n8\tfailure\tGitHub Actions 1\tbuild-macos\n",
        )
        .fx(
            "jobs.101",
            "20\tcancelled\tvitruvian-queue-abc\tvitruvian-sdk\n21\tcancelled\t\tgate/all-required-passed\n",
        );
    let ran = r.go();
    ran.yes(
        ran.requeued(),
        "a queue-cancelled sibling is not a real failure",
    );
    ran.yes(
        ran.log.contains("check-runs/21/annotations"),
        "a runner-less cancel is checked",
    );
}

#[test]
fn a_real_test_failure_keeps_it_out() {
    let r = Rq::presubmit_drop();
    r.fx(
        "jobs.100",
        "7\tcancelled\t\tvitruvian-courier-engine-macos\n\
         8\tfailure\tGitHub Actions 1\tgate/all-required-passed\n\
         9\tfailure\tGitHub Actions 2\tvitruvian-sdk\n",
    );
    r.go().left_alone("vitruvian-sdk ended failure");
}

#[test]
fn a_real_failure_in_another_workflow_keeps_it_out() {
    let r = Rq::presubmit_drop();
    r.fx(
        "runs",
        "100\tcompleted\tfailure\t2026-12-04T18:29:14Z\tPresubmit\n101\tcompleted\tfailure\t2026-12-04T18:29:14Z\tCI\n",
    )
    .fx("jobs.101", "30\tfailure\tGitHub Actions 3\tlicense-check\n");
    r.go().left_alone("CI / license-check ended failure");
}

#[test]
fn a_timed_out_job_keeps_it_out() {
    let r = Rq::presubmit_drop();
    r.fx(
        "jobs.100",
        "7\tcancelled\t\tx-macos\n9\ttimed_out\tGitHub Actions 2\tvitruvian-sdk\n",
    );
    r.go().left_alone("ended timed_out");
}

#[test]
fn a_cancel_without_githubs_note_is_not_a_runner_drop() {
    let r = Rq::presubmit_drop();
    r.fx("ann.7", "The operation was canceled.");
    r.go().left_alone("not a runner drop");
}

#[test]
fn stops_at_the_limit_for_the_same_head() {
    let r = Rq::presubmit_drop();
    // What `.[].body | @json` prints. Two markers for this head; one for an
    // older head, one near-miss and an ordinary comment do not count.
    r.fx(
        "comments",
        &format!(
            "\"Putting this back...\\n\\n<!-- queue-requeue:{SHA} -->\"\n\
             \"<!-- queue-requeue:1111111111111111111111111111111111111111 -->\"\n\
             \"LGTM\"\n\
             \"<!-- queue-requeue:{SHA}0 -->\"\n\
             \"again <!-- queue-requeue:{SHA} -->\"\n"
        ),
    );
    r.go().left_alone("re-queued 2 time(s)");
    // A higher limit lets a third through, counted from this head only.
    let ran = r.go_with(&[("MAX_REQUEUES", "3")]);
    ran.yes(ran.requeued(), "MAX_REQUEUES raises the cap");
    assert_has(
        &ran.posted,
        "re-queue 3 of 3",
        "counts this head's comments",
    );
    assert_has(
        &ran.log,
        ".[].body | @json",
        "reads every body for the count",
    );
}

/// A drop leaves auto-merge armed (no auto_merge_disabled in #5811's or
/// #5827's timeline), so whether it is armed must play no part: the tool does
/// not ask, and re-queues all the same.
#[test]
fn ignores_whether_auto_merge_is_armed() {
    let r = Rq::presubmit_drop();
    let ran = r.go();
    ran.yes(ran.requeued(), "armed is not a reason to stop");
    assert_lacks(
        &ran.log,
        "autoMergeRequest",
        "the PR query does not ask for it",
    );
}

/// The comment is the counter: without it the cap could never trip.
#[test]
fn no_comment_no_requeue() {
    let r = Rq::presubmit_drop();
    r.fx("comment.rc", "");
    let ran = r.go();
    ran.yes(ran.o.code == 0, "exits 0");
    ran.yes(
        !ran.requeued(),
        "never re-queues without the counting comment",
    );
    assert_has(&ran.o.stdout, "so it was not re-queued", "says why");
}

#[test]
fn comments_before_it_requeues() {
    let ran = Rq::presubmit_drop().go();
    let c = ran.log.find("pr comment 5811").expect("commented");
    let m = ran.log.find("pr merge 5811").expect("re-queued");
    ran.yes(c < m, "the counting comment comes first");
}

#[test]
fn leaves_a_pr_with_new_commits_alone() {
    let r = Rq::presubmit_drop();
    r.fx(
        "pr",
        "OPEN\t1111111111111111111111111111111111111111\t\tfalse\tfalse\t\n",
    )
    .fx("suites", "2026-12-04T19:00:00Z\n");
    let ran = r.go();
    ran.left_alone("has new commits");
    assert_has(
        &ran.log,
        "commits/1111111111111111111111111111111111111111/check-suites",
        "reads the push time of the PR's real head",
    );
}

/// #6014 on 2026-12-07, the case the first version never re-queued (#5920).
/// Its queue branch was `pr-6014-691e57f0...`: 691e57f0 is #6012's commit on
/// main, which #6011's queue branch carried too. The PR head was 7e3d00de,
/// first pushed (its earliest check suite) at 21:10:20, two hours before the
/// queue run started at 23:21. The PR had not changed, so it must go back in
/// the queue.
#[test]
fn the_branch_sha_is_mains_commit_not_the_pr_head() {
    let mut r = Rq::presubmit_drop();
    // #6014's numbers, under the PR number the fake gh answers for.
    r.branch = "gh-readonly-queue/main/pr-5811-691e57f04f6c06e0d6e8f0cfb7f5c5cbd2d9e3a1".into();
    r.fx(
        "runs",
        "100\tcompleted\tfailure\t2026-12-07T23:21:10Z\tPresubmit\n101\tcompleted\tsuccess\t2026-12-07T23:21:10Z\tCI\n",
    )
    .fx(
        "pr",
        "OPEN\t7e3d00de211ab02e6e37bf1ccdb404928b73a294\t\tfalse\tfalse\t\n",
    )
    .fx("suites", "2026-12-07T21:10:20Z\n");
    let ran = r.go();
    ran.yes(ran.requeued(), "an unchanged PR goes back in the queue");
    assert_has(
        &ran.posted,
        "<!-- queue-requeue:7e3d00de211ab02e6e37bf1ccdb404928b73a294 -->",
        "the counter is keyed on the PR head, not main's commit",
    );
    assert_lacks(&ran.posted, "691e57f0", "main's commit is not the PR's");
}

/// A PR reset to an older commit after it was queued: the old commit's
/// suites predate the queue run, but the reset was a force-push after it.
#[test]
fn leaves_a_pr_force_pushed_after_the_queue_run_alone() {
    let r = Rq::presubmit_drop();
    r.fx(
        "pr",
        &format!("OPEN\t{SHA}\t2026-12-04T18:40:00Z\tfalse\tfalse\t\n"),
    );
    r.go().left_alone("force-pushed at 2026-12-04T18:40:00Z");
}

#[test]
fn an_older_force_push_does_not_stop_it() {
    let r = Rq::presubmit_drop();
    r.fx(
        "pr",
        &format!("OPEN\t{SHA}\t2026-12-04T16:00:00Z\tfalse\tfalse\t\n"),
    );
    let ran = r.go();
    ran.yes(ran.requeued(), "a force-push before queuing is history");
}

/// A head pushed after the queue run started is not what the queue tested,
/// whatever date its commit carries (the author sets that one).
#[test]
fn leaves_a_pr_pushed_after_the_queue_run_alone() {
    let r = Rq::presubmit_drop();
    r.fx("suites", "2026-12-04T18:29:15Z\n");
    r.go().left_alone("has new commits");
}

/// The earliest run on the trial commit is when the queue took the PR.
#[test]
fn judges_against_the_earliest_queue_run() {
    let r = Rq::presubmit_drop();
    r.fx(
        "runs",
        "100\tcompleted\tfailure\t2026-12-04T18:29:14Z\tPresubmit\n101\tcompleted\tsuccess\t2026-12-04T16:00:00Z\tCI\n",
    );
    r.go().left_alone("has new commits");
}

#[test]
fn no_readable_push_time_warns() {
    for suites in ["", "null\n", "2026-12-04T17:00:00Z\nnull\n"] {
        let r = Rq::presubmit_drop();
        r.fx("suites", suites);
        let ran = r.go();
        ran.yes(!ran.requeued(), "no re-queue without a push time");
        assert_has(&ran.o.stdout, "no readable check-suite time", "says why");
    }
}

#[test]
fn an_unreadable_run_time_warns() {
    let r = Rq::presubmit_drop();
    r.fx(
        "runs",
        "100\tcompleted\tfailure\tnull\tPresubmit\n101\tcompleted\tsuccess\t2026-12-04T18:29:14Z\tCI\n",
    );
    let ran = r.go();
    ran.yes(!ran.requeued(), "no re-queue on a run time it cannot read");
    assert_has(&ran.o.stdout, "unreadable queue run list", "says why");
}

/// Exactly at the cap after the re-count (this run's own comment made it
/// so): still re-queues.
#[test]
fn reaching_the_cap_on_the_recount_still_requeues() {
    let r = Rq::presubmit_drop();
    r.rm("comments")
        .fx("comments.1", &format!("\"<!-- queue-requeue:{SHA} -->\"\n"))
        .fx(
            "comments.2",
            &format!("\"<!-- queue-requeue:{SHA} -->\"\n\"<!-- queue-requeue:{SHA} -->\"\n"),
        );
    let ran = r.go();
    ran.yes(ran.requeued(), "2 of 2 is within the cap");
    assert_has(
        &ran.posted,
        "re-queue 2 of 2",
        "counted from the first read",
    );
}

#[test]
fn a_failed_recount_warns_and_does_not_requeue() {
    let r = Rq::presubmit_drop();
    r.rm("comments")
        .fx("comments.1", "")
        // The fake walks numbered fixtures that exist, then checks `.rc`.
        .fx("comments.2", "")
        .fx("comments.2.rc", "");
    let ran = r.go();
    ran.yes(ran.commented(), "the comment went first");
    ran.yes(!ran.requeued(), "no re-queue it could not count");
    assert_has(&ran.o.stdout, "could not re-count", "says why");
}

/// Two judges for one PR at once (queue entries on different bases): this one
/// counted 1, then its comment and another judge's took the count past the
/// cap of 2, so it stops. The other judge sees the same count and stops too.
#[test]
fn a_concurrent_requeue_past_the_cap_stops() {
    let r = Rq::presubmit_drop();
    r.rm("comments")
        .fx("comments.1", &format!("\"<!-- queue-requeue:{SHA} -->\"\n"))
        .fx(
            "comments.2",
            &format!("\"<!-- queue-requeue:{SHA} -->\"\n").repeat(3),
        );
    let ran = r.go();
    ran.yes(ran.commented(), "it commented first");
    ran.yes(!ran.requeued(), "and stopped once the cap was passed");
    assert_has(&ran.o.stdout, "this one stops", "says why");
}

#[test]
fn leaves_held_draft_closed_and_queued_prs_alone() {
    for (row, why) in [
        (
            format!("OPEN\t{SHA}\t\tfalse\tfalse\tci,do-not-automerge\n"),
            "is held (do-not-automerge)",
        ),
        (
            format!("OPEN\t{SHA}\t\tfalse\tfalse\tdev-deploy-red\n"),
            "is held (dev-deploy-red)",
        ),
        (
            format!("OPEN\t{SHA}\t\tfalse\tfalse\tbeta-not-built\n"),
            "is held (beta-not-built)",
        ),
        (format!("OPEN\t{SHA}\t\ttrue\tfalse\t\n"), "is a draft"),
        (format!("CLOSED\t{SHA}\t\tfalse\tfalse\t\n"), "is closed"),
        (format!("MERGED\t{SHA}\t\tfalse\tfalse\t\n"), "is merged"),
        (
            format!("OPEN\t{SHA}\t\tfalse\ttrue\t\n"),
            "already in the merge queue",
        ),
    ] {
        let r = Rq::presubmit_drop();
        r.fx("pr", &row);
        r.go().left_alone(why);
    }
}

#[test]
fn waits_for_sibling_runs_to_finish() {
    let r = Rq::presubmit_drop();
    r.rm("runs")
        .fx(
            "runs.1",
            "100\tcompleted\tfailure\t2026-12-04T18:29:14Z\tPresubmit\n101\tin_progress\t\t2026-12-04T18:29:14Z\tCI\n",
        )
        .fx(
            "runs.2",
            "100\tcompleted\tfailure\t2026-12-04T18:29:14Z\tPresubmit\n101\tcompleted\tfailure\t2026-12-04T18:29:14Z\tCI\n",
        )
        .fx("jobs.101", "30\tfailure\tGitHub Actions 3\tlicense-check\n");
    let ran = r.go();
    ran.left_alone("CI / license-check ended failure");
    assert_eq!(
        ran.log.matches("head_sha=").count(),
        2,
        "polled until CI finished\n{}",
        ran.show()
    );
}

#[test]
fn gives_up_waiting_with_a_warning() {
    let r = Rq::presubmit_drop();
    r.fx(
        "runs",
        "100\tcompleted\tfailure\t2026-12-04T18:29:14Z\tPresubmit\n101\tqueued\t\t2026-12-04T18:29:14Z\tCI\n",
    );
    let ran = r.go_with(&[("WAIT_SECONDS", "0")]);
    ran.left_alone("still running after 0s");
    assert_has(
        &ran.o.stdout,
        "::warning title=PR not put back in the merge queue::",
        "warns",
    );
}

#[test]
fn a_failed_requeue_warns_after_counting() {
    let r = Rq::presubmit_drop();
    r.fx("merge.rc", "");
    let ran = r.go();
    ran.yes(ran.o.code == 0, "exits 0");
    ran.yes(
        ran.commented(),
        "the comment went first and uses up the attempt",
    );
    assert_has(
        &ran.o.stdout,
        "could not put it back in the queue",
        "says why",
    );
}

#[test]
fn api_errors_warn_and_change_nothing() {
    for broken in ["runs", "jobs.100", "ann.7", "pr", "comments", "suites"] {
        let r = Rq::presubmit_drop();
        r.fx(&format!("{broken}.rc"), "");
        let ran = r.go();
        ran.yes(ran.o.code == 0, &format!("{broken}: exits 0"));
        ran.yes(
            !ran.requeued(),
            &format!("{broken}: no re-queue on an API error"),
        );
        assert_has(
            &ran.o.stdout,
            "::warning title=PR not put back in the merge queue::",
            broken,
        );
    }
}

#[test]
fn ignores_branches_that_are_not_queue_branches() {
    let mut r = Rq::presubmit_drop();
    r.branch = "main".into();
    let ran = r.go();
    ran.yes(ran.o.code == 0, "exits 0");
    ran.yes(ran.log.is_empty(), "makes no gh call");
}

#[test]
fn requires_its_environment() {
    let r = Rq::presubmit_drop();
    let o = Run::new(&bin("BIN"))
        .path_first(&r.dir.join("bin"))
        .env_remove("REPO")
        .env_remove("HEAD_BRANCH")
        .env_remove("HEAD_SHA")
        .go();
    assert_eq!(o.code, 1, "{}", o.all());
    assert_has(&o.stderr, "must be set", "names what is missing");
}

// --- the workflow -------------------------------------------------------------

fn workflows_dir() -> std::path::PathBuf {
    let root = std::env::var("TEST_SRCDIR").expect("TEST_SRCDIR (run under bazel test)");
    let ws = std::env::var("TEST_WORKSPACE").unwrap_or_else(|_| "_main".into());
    std::path::Path::new(&root)
        .join(ws)
        .join(".github/workflows")
}

/// The workflow watches every workflow the merge queue runs: a new one that is
/// left out would be dropped for a runner GitHub never gave it, and stay out.
#[test]
fn the_workflow_watches_every_merge_queue_workflow() {
    let dir = workflows_dir();
    let own = std::fs::read_to_string(dir.join("queue-requeue.yaml"))
        .expect("queue-requeue.yaml (needs data = [\"//:workflow_files\"])");
    let line = own
        .lines()
        .find(|l| l.trim_start().starts_with("workflows:"))
        .expect("a workflows: list");
    let watched: Vec<String> = line
        .split_once('[')
        .and_then(|(_, r)| r.split_once(']'))
        .map(|(l, _)| l)
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut missing = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let n = p.file_name().unwrap().to_string_lossy().to_string();
        if !(n.ends_with(".yaml") || n.ends_with(".yml")) {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        if !text
            .lines()
            .any(|l| l == "  merge_group:" || l.starts_with("  merge_group: "))
        {
            continue;
        }
        let name = text
            .lines()
            .find_map(|l| l.strip_prefix("name: "))
            .map(|s| s.trim().trim_matches('"').to_string())
            .unwrap_or_else(|| panic!("{n}: no top-level name"));
        if !watched.contains(&name) {
            missing.push(format!("{name} ({n})"));
        }
    }
    assert!(
        missing.is_empty(),
        "queue-requeue.yaml does not watch these merge-queue workflows: {missing:?}"
    );
    for want in [
        "github.event.workflow_run.event == 'merge_group'",
        "github.event.workflow_run.conclusion == 'failure'",
        "HEAD_BRANCH: ${{ github.event.workflow_run.head_branch }}",
        "HEAD_SHA: ${{ github.event.workflow_run.head_sha }}",
        "tool: queue_requeue",
    ] {
        assert_has(&own, want, "queue-requeue.yaml wiring");
    }
}
