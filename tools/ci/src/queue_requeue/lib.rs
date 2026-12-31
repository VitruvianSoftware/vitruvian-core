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

//! queue-requeue — retry CI after a failure of the infrastructure, never after
//! a failure of the change.
//!
//! GitHub sometimes gives a job no machine, takes one away while a job runs, or
//! cannot serve the code; a download can fail on the network; the remote build
//! service can be down. None of that says anything about the change, yet the
//! job ends red. In the merge queue the PR is then dropped, and someone has to
//! queue it again by hand (#5827 sat out for two and a half hours). On a pull
//! request someone has to re-run the jobs by hand: 34 times from 12 to 26
//! December 2026, the red runs having waited 14.5 hours in all.
//!
//! What counts is decided in `infra.rs`, on positive evidence only: a failed
//! test, build or check is never retried, and neither is a failure nobody has
//! recognised yet.
//!
//! Run from `.github/workflows/queue-requeue.yaml`, in one of two ways:
//!
//! - EVENT=pull_request: re-run the failed jobs of one pull-request run, once
//!   (`pr_run.rs`).
//! - EVENT=merge_group (`requeue`, the rest of this comment): a retry inside
//!   the run would be too late, since the queue drops the PR at the first red
//!   job. So wait for every merge-queue run on the same trial commit to
//!   finish, then put the PR back in the queue only when:
//!
//! - at least one job failed because of the infrastructure, and
//! - no job failed for any other reason. The summary gates (`GATES`) are not
//!   counted: they fail whenever a job they wait on did not pass, so their
//!   failure says nothing on its own. Cancelled jobs are ignored: the queue
//!   cancels the rest of a group when it drops it, often before the gate has
//!   failed, so the workflow also judges runs that ended `cancelled`.
//!
//! and the PR is still open, unchanged since the queue took it (its head
//! commit first reached GitHub before the first queue run on the trial commit
//! started), not a draft, not held and not already queued, and has been
//! re-queued fewer than MAX_REQUEUES times for that head commit (counted from
//! this tool's own PR comments).
//!
//! The queue branch `gh-readonly-queue/main/pr-<n>-<sha>` does NOT name the PR
//! head: `<sha>` is the commit on main the trial sits on, shared by every PR
//! queued on that base, and a squash trial commit's only parent is that same
//! commit. The first version compared it with the PR head, so it judged every
//! PR "changed" and in 29 runs from 2026-12-05 to 2026-12-09 re-queued none
//! (#5920). Whether the PR changed is read from two things instead:
//!
//! - when its head commit first reached GitHub: the earliest check suite on
//!   that exact commit, made on GitHub's own clock when the commit was first
//!   pushed. The commit's own date would not do (its author sets it), and
//!   GraphQL's `pushedDate` is deprecated and no longer supported.
//! - its last force-push. Suites belong to a commit, not a push, so a PR
//!   reset to an older commit after it was queued would look unchanged by the
//!   first check alone; the reset is a force-push, and one at or after the
//!   queue run starts means the PR changed.
//! Auto-merge being armed is no reason to stop: a drop leaves it armed (the
//! PR timelines show no auto_merge_disabled), and `gh pr merge --auto` on an
//! armed PR puts it back in the queue, as `pr-enqueue` did for #5811.
//!
//! Re-queuing skips nothing: the queue builds and tests the PR again from
//! scratch. A wrong re-queue costs one more queue run, which the cap bounds.
//! The tool never fails its job: anything unexpected is a `::warning`.

pub mod infra;
pub mod pr_run;

use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Jobs whose only purpose is to fail when a job they wait on did not pass.
/// Their failure is ignored; the jobs they summarize are judged one by one.
/// Matched by job name: `gate/all-required-passed` (presubmit.yaml) and
/// `build-macos` (ci.yaml, which only reflects `macos-build`). A real job given
/// one of these names would be exempt too, so keep the names unique.
pub const GATES: &[&str] = &["gate/all-required-passed", "build-macos"];

/// Labels that hold a PR out of the queue, as `pr-enqueue` and
/// agent-pr-automerge.yaml honour them. Keep in step with HOLD_LABEL in
/// tools/ci/src/release_hold/lib.rs and the label in
/// tools/ci/src/release_beta_gate/lib.rs.
pub const HOLD_LABELS: &[&str] = &["do-not-automerge", "dev-deploy-red", "beta-not-built"];

/// Hidden marker in this tool's PR comments, followed by the head commit.
pub const MARKER: &str = "<!-- queue-requeue:";

/// `gh-readonly-queue/<branch>/pr-<number>-<base sha>` -> (number, base sha).
/// The sha is the commit on main the trial sits on, not the PR head.
pub fn parse_queue_branch(branch: &str) -> Option<(u64, String)> {
    let rest = branch.strip_prefix("gh-readonly-queue/")?;
    let tail = &rest[rest.rfind('/')? + 1..];
    let tail = tail.strip_prefix("pr-")?;
    let (num, sha) = tail.split_once('-')?;
    let n: u64 = num.parse().ok()?;
    if sha.len() != 40 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some((n, sha.to_ascii_lowercase()))
}

/// One job of a run, as `gh api .../jobs` lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub conclusion: String,
    pub runner: String,
    /// The first step that failed, or empty when none did.
    pub step: String,
}

/// How one job counts toward the verdict.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Passed, skipped, neutral, or a gate that only reflects other jobs.
    Fine,
    /// Cancelled while it ran: by the queue, a person or its own time limit.
    Stopped,
    /// Cancelled with no runner: look at its annotations to know whether
    /// GitHub failed to start it.
    MaybeUnacquired,
    /// Failed: look for evidence that the infrastructure was the reason.
    Failed,
    /// Ended in a way nothing excuses (`timed_out`, `startup_failure`, ...).
    Broken,
}

pub fn classify(job: &Job) -> Kind {
    match job.conclusion.as_str() {
        "success" | "skipped" | "neutral" => Kind::Fine,
        "cancelled" if job.runner.is_empty() => Kind::MaybeUnacquired,
        "cancelled" => Kind::Stopped,
        "failure" if GATES.contains(&job.name.as_str()) => Kind::Fine,
        "failure" => Kind::Failed,
        _ => Kind::Broken,
    }
}

/// `id \t conclusion \t runner \t first failed step \t name` rows -> jobs. Malformed rows are
/// returned as errors so the caller can refuse to judge.
pub fn parse_jobs(text: &str) -> Result<Vec<Job>, String> {
    let mut jobs = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.splitn(5, '\t').collect();
        if f.len() != 5 || f[0].is_empty() {
            return Err(format!("unreadable job row: {line}"));
        }
        jobs.push(Job {
            id: f[0].to_string(),
            conclusion: f[1].to_string(),
            runner: f[2].to_string(),
            step: f[3].to_string(),
            name: f[4].to_string(),
        });
    }
    Ok(jobs)
}

/// The PR as GraphQL reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pr {
    pub state: String,
    pub head: String,
    /// When the PR was last force-pushed (UTC), or empty if never.
    pub forced: String,
    pub draft: bool,
    pub queued: bool,
    pub labels: Vec<String>,
}

/// `state \t head \t last force-push \t draft \t queued \t label,label` -> Pr.
/// The force-push time is empty when there was none, else a UTC time.
pub fn parse_pr(row: &str) -> Option<Pr> {
    let f: Vec<&str> = row.trim_end_matches('\n').splitn(6, '\t').collect();
    if f.len() != 6 || f[0].is_empty() || f[1].is_empty() || !(f[2].is_empty() || is_utc(f[2])) {
        return None;
    }
    let flag = |s: &str| match s {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    };
    Some(Pr {
        state: f[0].to_string(),
        head: f[1].to_ascii_lowercase(),
        forced: f[2].to_string(),
        draft: flag(f[3])?,
        queued: flag(f[4])?,
        labels: f[5]
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
    })
}

/// `YYYY-MM-DDTHH:MM:SSZ`, the one shape GitHub gives both times in. In this
/// shape string order is time order, so `refuse` compares them as strings.
pub fn is_utc(t: &str) -> bool {
    let b = t.as_bytes();
    let shape = b.len() == 20
        && b.iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            10 => c == b'T',
            13 | 16 => c == b':',
            19 => c == b'Z',
            _ => c.is_ascii_digit(),
        });
    if !shape {
        return false;
    }
    let n = |a: usize| (b[a] - b'0') as u32 * 10 + (b[a + 1] - b'0') as u32;
    let (year, month, day) = (n(0) * 100 + n(2), n(5), n(8));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day) && n(11) < 24 && n(14) < 60 && n(17) < 61
}

/// The earliest of one UTC time per line, or None when there is none or any
/// line is not a UTC time (the caller then refuses to judge).
pub fn earliest(lines: &str) -> Option<String> {
    let times: Vec<&str> = lines
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if times.is_empty() || !times.iter().all(|t| is_utc(t)) {
        return None;
    }
    times.into_iter().min().map(str::to_string)
}

/// Why a PR must be left alone, or None when it may be re-queued. `pushed_at`
/// is when the head commit first reached GitHub; `queued_at` is when the first
/// queue run on the trial commit started. A head that arrived the same second
/// is refused: it may have come after the queue took the PR.
pub fn refuse(
    pr: &Pr,
    pushed_at: &str,
    queued_at: &str,
    done: usize,
    max: usize,
) -> Option<String> {
    if pr.state != "OPEN" {
        return Some(format!("is {}", pr.state.to_ascii_lowercase()));
    }
    if !pr.forced.is_empty() && pr.forced.as_str() >= queued_at {
        return Some(format!(
            "has new commits (force-pushed at {}, not before the queue run started at {queued_at})",
            pr.forced
        ));
    }
    if pushed_at >= queued_at {
        return Some(format!(
            "has new commits (head {} reached GitHub at {pushed_at}, not before the queue run started at {queued_at})",
            short(&pr.head)
        ));
    }
    if pr.draft {
        return Some("is a draft".into());
    }
    if let Some(l) = pr.labels.iter().find(|l| HOLD_LABELS.contains(&l.as_str())) {
        return Some(format!("is held ({l})"));
    }
    if pr.queued {
        return Some("is already in the merge queue".into());
    }
    if done >= max {
        return Some(format!(
            "was already re-queued {done} time(s) for {}; the limit is {max}",
            short(&pr.head)
        ));
    }
    None
}

/// How many of `bodies` (one JSON-encoded comment body per line, as jq's
/// `@json` prints them) carry the marker for `head`. A marker for another head
/// does not count: a push starts the count again.
pub fn count_marked(bodies: &str, head: &str) -> usize {
    let mark = format!("{MARKER}{head} -->");
    bodies.lines().filter(|l| l.contains(&mark)).count()
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(8)]
}

fn notice(msg: &str) {
    println!("{msg}");
}

fn warn(msg: &str) -> i32 {
    println!("::warning title=PR not put back in the merge queue::{msg}");
    0
}

/// What the jobs of one or more finished runs add up to.
#[derive(Debug, Default)]
pub struct Judged {
    /// The first job with a failure that is not the infrastructure's. Judging
    /// stops there.
    pub real: Option<String>,
    /// `run / job (what went wrong)`, one per infrastructure failure.
    pub infra: Vec<String>,
    /// `run / job`, one per job cancelled while it ran.
    pub stopped: Vec<String>,
}

/// Judge every job of the latest attempt of run `id`, adding to `out`. An
/// error means something could not be read, so nothing may be decided.
fn judge_run(repo: &str, id: &str, run: &str, out: &mut Judged) -> Result<(), String> {
    let text = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/actions/runs/{id}/jobs?filter=latest&per_page=100"),
        "--jq",
        r#".jobs[] | "\(.id)\t\(.conclusion // "")\t\(.runner_name // "")\t\([.steps[]? | select(.conclusion == "failure") | .name][0] // "")\t\(.name)""#,
    ])
    .map_err(|e| format!("could not list jobs of run {id}: {e}"))?;
    let annotations = |job: &Job| {
        gh(&[
            "api",
            &format!("repos/{repo}/check-runs/{}/annotations", job.id),
            "--jq",
            ".[].message",
        ])
        .map_err(|e| format!("could not read annotations of {}: {e}", job.name))
    };
    for job in parse_jobs(&text)? {
        let name = format!("{run} / {}", job.name);
        let why = match classify(&job) {
            Kind::Fine => continue,
            Kind::Stopped => {
                out.stopped.push(name);
                continue;
            }
            Kind::MaybeUnacquired => match infra::annotated(&annotations(&job)?) {
                Some(why) => Some(why),
                None => continue,
            },
            Kind::Broken => None,
            Kind::Failed => match infra::preparation(&job.step) {
                Some(why) => Some(why),
                // No failed step: the machine may have gone before it could
                // report one, and then its log may be gone too.
                None => match job
                    .step
                    .is_empty()
                    .then(|| annotations(&job))
                    .transpose()?
                    .and_then(|a| infra::annotated(&a))
                {
                    Some(why) => Some(why),
                    None => infra::logged(
                        &gh(&["api", &format!("repos/{repo}/actions/jobs/{}/logs", job.id)])
                            .map_err(|e| format!("could not read the log of {}: {e}", job.name))?,
                    ),
                },
            },
        };
        match why {
            Some(why) => out.infra.push(format!("{name} ({why})")),
            None => {
                out.real = Some(format!("{name} ended {}", job.conclusion));
                return Ok(());
            }
        }
    }
    Ok(())
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn env_num(name: &str, default: u64) -> u64 {
    env(name).and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// Run `gh` and return stdout, or stdout+stderr as the error.
fn gh(args: &[&str]) -> Result<String, String> {
    match Command::new("gh").args(args).output() {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
        Ok(o) => Err(format!(
            "gh {}: {}{}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
        .trim_end()
        .to_string()),
        Err(e) => Err(format!("cannot run gh: {e}")),
    }
}

pub fn run() -> i32 {
    match env("EVENT").as_deref() {
        Some("merge_group") => requeue(),
        Some("pull_request") => pr_run::run(),
        _ => {
            eprintln!("EVENT must be set to merge_group or pull_request");
            1
        }
    }
}

/// Put a dropped PR back in the merge queue.
fn requeue() -> i32 {
    let (repo, branch, sha) = match (env("REPO"), env("HEAD_BRANCH"), env("HEAD_SHA")) {
        (Some(r), Some(b), Some(s)) => (r, b, s),
        _ => {
            eprintln!("REPO, HEAD_BRANCH and HEAD_SHA must be set");
            return 1;
        }
    };
    let max = env_num("MAX_REQUEUES", 2) as usize;
    let wait = Duration::from_secs(env_num("WAIT_SECONDS", 900));
    let poll = Duration::from_secs(env_num("POLL_SECONDS", 30));

    let Some((pr_num, _base)) = parse_queue_branch(&branch) else {
        notice(&format!(
            "{branch} is not a merge-queue branch; nothing to do."
        ));
        return 0;
    };
    let pr = pr_num.to_string();

    // 1. Wait until every merge-queue run on the trial commit has finished,
    //    so a real failure in a sibling workflow is seen before judging.
    let runs_path =
        format!("repos/{repo}/actions/runs?head_sha={sha}&event=merge_group&per_page=100");
    let deadline = Instant::now() + wait;
    let runs = loop {
        let text = match gh(&[
            "api",
            "--paginate",
            &runs_path,
            "--jq",
            r#".workflow_runs[] | "\(.id)\t\(.status)\t\(.conclusion // "")\t\(.created_at)\t\(.name)""#,
        ]) {
            Ok(t) => t,
            Err(e) => return warn(&format!("#{pr}: could not list the queue runs: {e}")),
        };
        let rows: Vec<Vec<String>> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.splitn(5, '\t').map(str::to_string).collect())
            .collect();
        if rows.iter().any(|r| r.len() != 5 || !is_utc(&r[3])) {
            return warn(&format!("#{pr}: unreadable queue run list: {text}"));
        }
        if rows.iter().all(|r| r[1] == "completed") {
            break rows;
        }
        if Instant::now() >= deadline {
            return warn(&format!(
                "#{pr}: queue runs on {} still running after {}s",
                short(&sha),
                wait.as_secs()
            ));
        }
        sleep(poll);
    };

    // 2. Judge every job of every run that did not pass.
    let mut judged = Judged::default();
    for run in runs
        .iter()
        .filter(|r| !matches!(r[2].as_str(), "success" | "skipped" | "neutral"))
    {
        if let Err(e) = judge_run(&repo, &run[0], &run[4], &mut judged) {
            return warn(&format!("#{pr}: {e}"));
        }
        if let Some(real) = &judged.real {
            notice(&format!(
                "#{pr}: {real}: a real failure, so the PR stays out of the queue."
            ));
            return 0;
        }
    }
    // The queue took the PR when its first run on the trial commit started.
    let queued_at = runs.iter().map(|r| r[3].clone()).min().unwrap_or_default();
    if judged.infra.is_empty() {
        notice(&format!(
            "#{pr}: no job failed because of the infrastructure; nothing to do."
        ));
        return 0;
    }

    // 3. Is the PR still the one that was queued, and free to re-queue?
    let (owner, name) = repo.split_once('/').unwrap_or((&repo, ""));
    let query = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){state headRefOid timelineItems(itemTypes:[HEAD_REF_FORCE_PUSHED_EVENT],last:1){nodes{... on HeadRefForcePushedEvent{createdAt}}} isDraft isInMergeQueue labels(first:50){nodes{name}}}}}";
    let row = match gh(&[
        "api",
        "graphql",
        "-f",
        &format!("owner={owner}"),
        "-f",
        &format!("name={name}"),
        "-F",
        &format!("number={pr}"),
        "-f",
        &format!("query={query}"),
        "--jq",
        r#".data.repository.pullRequest | "\(.state)\t\(.headRefOid)\t\(.timelineItems.nodes[0].createdAt // "")\t\(.isDraft)\t\(.isInMergeQueue)\t\([.labels.nodes[].name] | join(","))""#,
    ]) {
        Ok(t) => t,
        Err(e) => return warn(&format!("#{pr}: could not read the PR: {e}")),
    };
    let Some(state) = parse_pr(&row) else {
        return warn(&format!("#{pr}: unreadable PR row: {row}"));
    };
    // When the head reached GitHub: the earliest check suite on that exact
    // commit (GitHub makes one per push, on its own clock).
    let suites = match gh(&[
        "api",
        "--paginate",
        &format!(
            "repos/{repo}/commits/{}/check-suites?per_page=100",
            state.head
        ),
        "--jq",
        ".check_suites[].created_at",
    ]) {
        Ok(t) => t,
        Err(e) => {
            return warn(&format!(
                "#{pr}: could not read when its head was pushed: {e}"
            ))
        }
    };
    let Some(pushed_at) = earliest(&suites) else {
        return warn(&format!(
            "#{pr}: no readable check-suite time on head {}, so it cannot tell whether the PR changed",
            short(&state.head)
        ));
    };
    // One JSON-encoded body per line, so a multi-line body stays one line and
    // the counting is ours (count_marked), not a jq filter.
    let done = match gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{pr}/comments?per_page=100"),
        "--jq",
        ".[].body | @json",
    ]) {
        Ok(t) => count_marked(&t, &state.head),
        Err(e) => return warn(&format!("#{pr}: could not count earlier re-queues: {e}")),
    };
    if let Some(why) = refuse(&state, &pushed_at, &queued_at, done, max) {
        notice(&format!("#{pr} {why}; leaving it as it is."));
        return 0;
    }

    // 4. Comment first, then re-queue. The comment is the counter, so a
    //    re-queue that could not be counted must not happen: it would repeat
    //    on every drop. A comment whose re-queue then fails uses up an attempt.
    let attempt = done + 1;
    let pr_head = &state.head;
    let mark = format!("{MARKER}{pr_head} -->");
    let body = format!(
        "Trying to put this back in the merge queue automatically (re-queue {attempt} of {max} for {}). \
         If it is not in the queue in a few minutes, the attempt failed: queue it again by hand.\n\n\
         The queue dropped this PR because of the build infrastructure, not the change: {}. \
         No test, build or check reported a failure. The queue tests the PR again from scratch.\n\n{mark}",
        short(pr_head),
        judged.infra.join(", ")
    );
    if let Err(e) = gh(&["pr", "comment", &pr, "-R", &repo, "--body", &body]) {
        return warn(&format!(
            "#{pr}: could not post the comment that counts re-queues, so it was not re-queued: {e}"
        ));
    }
    // Two judges for one PR can run at once: the workflow's concurrency group
    // is the queue branch, which names main's commit, not the PR. Count again
    // after commenting, and stop if the comments now pass the cap. That keeps
    // the cap, but it does not promise that one judge goes ahead: if both
    // comment before either re-counts, both see the cap passed and both stop,
    // so the PR stays out of the queue until someone queues it by hand. When
    // both comments stay within the cap, both re-queue and the drop uses up
    // two attempts.
    match gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{pr}/comments?per_page=100"),
        "--jq",
        ".[].body | @json",
    ]) {
        Ok(t) if count_marked(&t, pr_head) > max => {
            notice(&format!(
                "#{pr}: another run commented at the same time and the limit of {max} is passed, so this one stops. \
                 If the PR is not back in the queue, queue it by hand."
            ));
            return 0;
        }
        Ok(_) => {}
        Err(e) => {
            return warn(&format!(
                "#{pr}: could not re-count re-queues after commenting: {e}"
            ))
        }
    }
    if let Err(e) = gh(&["pr", "merge", &pr, "-R", &repo, "--squash", "--auto"]) {
        return warn(&format!("#{pr}: could not put it back in the queue: {e}"));
    }
    notice(&format!(
        "#{pr} put back in the merge queue (re-queue {attempt} of {max}) after an infrastructure failure: {}",
        judged.infra.join(", ")
    ));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(conclusion: &str, runner: &str, name: &str) -> Job {
        Job {
            id: "1".into(),
            name: name.into(),
            conclusion: conclusion.into(),
            runner: runner.into(),
            step: String::new(),
        }
    }

    #[test]
    fn queue_branch() {
        let sha = "45da753de3d8e3f2917156ce9fe76ab2c1b20f95";
        assert_eq!(
            parse_queue_branch(&format!("gh-readonly-queue/main/pr-5811-{sha}")),
            Some((5811, sha.to_string()))
        );
        assert_eq!(parse_queue_branch("main"), None);
        assert_eq!(parse_queue_branch("gh-readonly-queue/main/pr-x-abc"), None);
        assert_eq!(parse_queue_branch("gh-readonly-queue/main/pr-12-abc"), None);
        assert_eq!(
            parse_queue_branch(&format!("feature/gh-readonly-queue/main/pr-1-{sha}")),
            None
        );
    }

    #[test]
    fn kinds() {
        assert_eq!(classify(&job("success", "r", "a")), Kind::Fine);
        assert_eq!(classify(&job("skipped", "", "a")), Kind::Fine);
        assert_eq!(classify(&job("cancelled", "", "a")), Kind::MaybeUnacquired);
        assert_eq!(classify(&job("cancelled", "r1", "a")), Kind::Stopped);
        assert_eq!(
            classify(&job("failure", "r", "gate/all-required-passed")),
            Kind::Fine
        );
        assert_eq!(classify(&job("failure", "r", "build-macos")), Kind::Fine);
        assert_eq!(
            classify(&job("failure", "r", "vitruvian-sdk")),
            Kind::Failed
        );
        assert_eq!(classify(&job("timed_out", "r", "a")), Kind::Broken);
        assert_eq!(classify(&job("startup_failure", "", "a")), Kind::Broken);
        // A gate that timed out is not a summary of others: it is a failure.
        assert_eq!(
            classify(&job("timed_out", "r", "build-macos")),
            Kind::Broken
        );
    }

    #[test]
    fn jobs_rows() {
        let j = parse_jobs("1\tcancelled\t\t\tmac / x\n2\tfailure\tGitHub Actions 9\tTest\tb\n")
            .unwrap();
        assert_eq!(j.len(), 2);
        assert_eq!(j[0].runner, "");
        assert_eq!(j[0].name, "mac / x");
        assert_eq!((j[0].step.as_str(), j[1].step.as_str()), ("", "Test"));
        assert!(parse_jobs("1\tcancelled\n").is_err());
        assert!(parse_jobs("1\tcancelled\t\tmac / x\n").is_err());
    }

    fn pr() -> Pr {
        parse_pr("OPEN\tABC\t\tfalse\tfalse\tci,area/x\n").unwrap()
    }

    #[test]
    fn pr_rows() {
        let p = pr();
        assert_eq!(p.head, "abc");
        assert_eq!(p.labels, vec!["ci", "area/x"]);
        assert!(parse_pr("OPEN\tabc\t\tmaybe\tfalse\t").is_none());
        assert!(parse_pr("OPEN\tabc\t\tfalse").is_none());
        assert!(parse_pr("OPEN\tabc\tnull\tfalse\tfalse\t").is_none());
        assert_eq!(
            parse_pr("OPEN\tabc\t\tfalse\tfalse\t")
                .unwrap()
                .labels
                .len(),
            0
        );
    }

    #[test]
    fn utc_times() {
        assert!(is_utc("2026-12-07T23:21:10Z"));
        assert!(!is_utc("2026-12-07T23:21:10+00:00"));
        assert!(!is_utc("2026-12-07T23:21:10.5Z"));
        assert!(!is_utc(""));
        assert!(!is_utc("null"));
        assert!(!is_utc("2026-99-99T99:99:99Z"));
        assert!(!is_utc("2026-12-00T10:00:00Z"));
        assert!(!is_utc("2026-12-07T24:00:00Z"));
        assert!(!is_utc("2026-02-31T10:00:00Z"));
        assert!(!is_utc("2026-02-29T10:00:00Z"));
        assert!(is_utc("2028-02-29T10:00:00Z"));
        assert!(!is_utc("2100-02-29T10:00:00Z"));
    }

    #[test]
    fn earliest_time() {
        assert_eq!(
            earliest("2026-12-07T21:10:40Z\n2026-12-07T21:10:20Z\n\n"),
            Some("2026-12-07T21:10:20Z".into())
        );
        assert_eq!(earliest(""), None);
        assert_eq!(earliest("2026-12-07T21:10:20Z\nnull\n"), None);
    }

    #[test]
    fn counts_only_this_heads_markers() {
        // What `.[].body | @json` prints: one JSON string per comment.
        let bodies = concat!(
            "\"Putting this back...\\n\\n<!-- queue-requeue:abc -->\"\n",
            "\"<!-- queue-requeue:def -->\"\n",
            "\"LGTM\"\n",
            "\"<!-- queue-requeue:abcd -->\"\n",
            "\"quoting <!-- queue-requeue:abc --> again\"\n",
        );
        assert_eq!(count_marked(bodies, "abc"), 2);
        assert_eq!(count_marked(bodies, "def"), 1);
        assert_eq!(count_marked("", "abc"), 0);
    }

    #[test]
    fn refusals() {
        let (pu, q) = ("2026-12-07T21:10:20Z", "2026-12-07T23:21:10Z");
        assert_eq!(refuse(&pr(), pu, q, 0, 2), None);
        assert_eq!(refuse(&pr(), pu, q, 1, 2), None);
        assert!(refuse(&pr(), pu, q, 2, 2).unwrap().contains("limit is 2"));
        // Pushed after, or the same second as, the queue run: refused.
        assert!(refuse(&pr(), "2026-12-07T23:21:11Z", q, 0, 2)
            .unwrap()
            .contains("new commits"));
        assert!(refuse(&pr(), q, q, 0, 2).unwrap().contains("new commits"));
        // Reset to an older commit after queuing: old suites, but a force-push.
        let mut p = pr();
        p.forced = q.into();
        assert!(refuse(&p, pu, q, 0, 2).unwrap().contains("force-pushed"));
        p.forced = "2026-12-07T20:00:00Z".into();
        assert_eq!(refuse(&p, pu, q, 0, 2), None);
        let mut p = pr();
        p.state = "MERGED".into();
        assert_eq!(refuse(&p, pu, q, 0, 2).unwrap(), "is merged");
        for l in HOLD_LABELS {
            let mut p = pr();
            p.labels.push(l.to_string());
            assert!(refuse(&p, pu, q, 0, 2).unwrap().contains(l));
        }
        let mut p = pr();
        p.queued = true;
        assert!(refuse(&p, pu, q, 0, 2).is_some());
        let mut p = pr();
        p.draft = true;
        assert!(refuse(&p, pu, q, 0, 2).is_some());
    }
}
