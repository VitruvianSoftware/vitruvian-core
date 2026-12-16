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

//! PR flow: where a pull request's time goes on its way through main's merge
//! queue, and why the queue ejected the ones it did.
//!
//! Everything here reads GitHub's REST JSON (pull list, issue timeline,
//! workflow runs, jobs, check runs), never GraphQL, so the report also runs
//! where GraphQL is closed, such as a cloud agent session.
//!
//! The causes are inferred, not read: REST does not say why the queue removed
//! a pull request. Each ejection therefore prints its evidence, so a person
//! can check the call. The rules, in order:
//!
//! 1. A job failed in a build, test or check step. If the pull request later
//!    merged with no new commit, the failure was not the change's: **flaky**.
//!    If it took a new commit, it **needed a change**, and the same job's
//!    result on the pull request's own run splits that into a **clash with
//!    other changes** (it had passed there) or a **real bug the PR's own run
//!    missed** (it had not run there, or was failing).
//! 2. A job was cancelled before any runner took it, died with no failed
//!    step, timed out, or failed in a set-up step: **infrastructure**.
//! 3. No check ran at all: GitHub could not build the merge commit, so a
//!    **clash** (merge conflict) is the likely reason.
//! 4. Nothing failed but the entry waited as long as the queue allows:
//!    **infrastructure** (checks never reported).
//! 5. Anything else is **unknown**.
//!
//! Only jobs that ended before the ejection count, whatever their run says.
//! The ejection cancels what is still in flight, so the run that holds the
//! cause often reads as cancelled, and the jobs it cancelled while they
//! waited must not read as "no runner". A run started again afterwards reads
//! as a success with the failed attempt behind it, so every attempt is read.

use crate::json::Value;
use crate::pystr;
use crate::pytime;
use crate::stats::{minutes, percentile};

/// Who removes a pull request when the queue itself does it (REST login; the
/// GraphQL login has no `[bot]`).
pub const QUEUE_BOT: &str = "github-merge-queue";

/// Jobs that fail only because a job they wait on did not pass. Keep in step
/// with GATES in tools/ci/src/queue_requeue/lib.rs.
pub const GATES: &[&str] = &["gate/all-required-passed", "build-macos"];

/// A removal this close to the merge is the merge, not an ejection.
pub const MERGE_SLACK: i64 = 60;

/// How far GitHub's clocks may disagree between a queue event and a run.
pub const CLOCK_SLACK: i64 = 5;

/// Minutes the queue waits for an entry's checks before it drops the entry:
/// CheckResponseTimeoutMinutes in
/// infrastructure/pulumi/platform/repo-config/main.go.
pub const QUEUE_LIMIT_MIN: i64 = 90;

/// An ISO time from GitHub as seconds since the epoch.
pub fn secs(text: &str) -> Option<i64> {
    if text.is_empty() {
        return None;
    }
    let p = pytime::fromisoformat(&text.replace('Z', "+00:00")).ok()?;
    Some((p.wall - p.offset.unwrap_or(0)) / 1_000_000)
}

pub(crate) fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn text2<'a>(v: &'a Value, outer: &str, key: &str) -> &'a str {
    v.get(outer)
        .and_then(|x| x.get(key))
        .and_then(Value::as_str)
        .unwrap_or("")
}

pub(crate) fn num(v: &Value, key: &str) -> Option<u64> {
    match v.get(key)? {
        Value::Int(s) => s.parse().ok(),
        _ => None,
    }
}

// ---------------------------------------------------------------- pulls

#[derive(Clone, Debug, PartialEq)]
pub struct Pull {
    pub number: u64,
    pub created: i64,
    pub merged: Option<i64>,
    pub closed: bool,
    pub updated: i64,
    pub head_ref: String,
}

/// One item of `GET /repos/{repo}/pulls`.
pub fn parse_pull(v: &Value) -> Option<Pull> {
    Some(Pull {
        number: num(v, "number")?,
        created: secs(text(v, "created_at"))?,
        merged: secs(text(v, "merged_at")),
        closed: text(v, "state") == "closed",
        updated: secs(text(v, "updated_at")).unwrap_or(0),
        head_ref: text2(v, "head", "ref").to_string(),
    })
}

/// Who opened a pull request, told from its branch name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    /// A person or an agent working for one.
    People,
    /// Release, catalog, downloads and image-digest pull requests that bots
    /// open after a merge.
    Bookkeeping,
    /// Renovate and Dependabot.
    Dependencies,
}

impl Author {
    pub const ALL: [Author; 3] = [Author::People, Author::Bookkeeping, Author::Dependencies];

    pub fn words(&self) -> &'static str {
        match self {
            Author::People => "people and agents",
            Author::Bookkeeping => "bookkeeping",
            Author::Dependencies => "dependency bots",
        }
    }
}

pub fn author(head_ref: &str) -> Author {
    const BOOKKEEPING: &[&str] = &["release-please--", "image-updates/", "catalog/", "auto/"];
    const DEPENDENCIES: &[&str] = &["renovate/", "dependabot/"];
    if BOOKKEEPING.iter().any(|p| head_ref.starts_with(p)) {
        Author::Bookkeeping
    } else if DEPENDENCIES.iter().any(|p| head_ref.starts_with(p)) {
        Author::Dependencies
    } else {
        Author::People
    }
}

// --------------------------------------------------------------- events

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Added(i64),
    Removed {
        at: i64,
        by_queue: bool,
        actor: String,
    },
    Commit {
        at: i64,
        sha: String,
    },
    ForcePush(i64),
    /// Closed, merged or not; the name is who closed it.
    Closed {
        at: i64,
        actor: String,
    },
}

/// The events this report reads from `GET /repos/{repo}/issues/{n}/timeline`,
/// in the order GitHub gives them.
pub fn parse_events(timeline: &[Value]) -> Vec<Event> {
    let mut out = Vec::new();
    for e in timeline {
        let at = secs(text(e, "created_at"));
        match (text(e, "event"), at) {
            ("added_to_merge_queue", Some(at)) => out.push(Event::Added(at)),
            ("removed_from_merge_queue", Some(at)) => {
                let actor = text2(e, "actor", "login").to_string();
                out.push(Event::Removed {
                    at,
                    by_queue: actor.trim_end_matches("[bot]") == QUEUE_BOT,
                    actor,
                });
            }
            ("head_ref_force_pushed", Some(at)) => out.push(Event::ForcePush(at)),
            ("closed", Some(at)) => out.push(Event::Closed {
                at,
                actor: text2(e, "actor", "login").to_string(),
            }),
            ("committed", _) => {
                if let Some(at) = secs(text2(e, "committer", "date")) {
                    out.push(Event::Commit {
                        at,
                        sha: text(e, "sha").to_string(),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

// -------------------------------------------------------------- entries

/// How one trip through the queue ended.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Merged,
    /// The queue removed it: a check failed, timed out, or could not start.
    Ejected,
    /// A person or a bot took it out, or closed the pull request while it
    /// was queued; the name is who.
    TakenOut(String),
    /// Still queued when the data was read.
    Open,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub added: i64,
    pub ended: Option<i64>,
    pub end: End,
}

/// A pull request's trips through the queue, oldest first.
pub fn entries(pull: &Pull, events: &[Event]) -> Vec<Entry> {
    // Closing a queued pull request makes the queue drop it, and the removal
    // is then the queue bot's, at the same moment: a withdrawal, not a check
    // that failed.
    let closed_by = |at: i64| {
        events.iter().find_map(|e| match e {
            Event::Closed { at: c, actor } if (c - at).abs() <= CLOCK_SLACK => Some(actor.clone()),
            _ => None,
        })
    };
    let mut out: Vec<Entry> = Vec::new();
    for e in events {
        match e {
            Event::Added(t) => out.push(Entry {
                added: *t,
                ended: None,
                end: End::Open,
            }),
            Event::Removed {
                at,
                by_queue,
                actor,
            } => {
                let Some(last) = out.last_mut() else { continue };
                if last.ended.is_some() {
                    continue;
                }
                last.ended = Some(*at);
                last.end = match (pull.merged, closed_by(*at)) {
                    (Some(m), _) if (m - at).abs() <= MERGE_SLACK => End::Merged,
                    (_, Some(who)) => End::TakenOut(who),
                    _ if *by_queue => End::Ejected,
                    _ => End::TakenOut(actor.clone()),
                };
            }
            _ => {}
        }
    }
    // Merged with the removal event missing or not yet written.
    if let (Some(m), Some(last)) = (pull.merged, out.last_mut()) {
        if last.ended.is_none() && last.added <= m {
            last.ended = Some(m);
            last.end = End::Merged;
        }
    }
    out
}

/// What became of a pull request after one of its entries ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct After {
    pub merged: bool,
    pub closed: bool,
    /// A commit dated after the entry began, or a force-push after it ended.
    pub changed: bool,
}

pub fn after(pull: &Pull, events: &[Event], entry: &Entry) -> After {
    let ended = entry.ended.unwrap_or(entry.added);
    After {
        merged: pull.merged.is_some(),
        closed: pull.closed,
        changed: events.iter().any(|e| match e {
            Event::Commit { at, .. } => *at > entry.added,
            Event::ForcePush(at) => *at > ended,
            _ => false,
        }),
    }
}

impl After {
    pub fn words(&self) -> &'static str {
        match (self.merged, self.changed, self.closed) {
            (true, false, _) => "merged unchanged",
            (true, true, _) => "merged after a change",
            (false, _, true) => "closed unmerged",
            (false, true, false) => "open, changed since",
            (false, false, false) => "open, not retried",
        }
    }
}

/// The pull request's head commit when the entry began, if the timeline can
/// still tell: a later force-push rewrites the commits it lists.
pub fn head_at(events: &[Event], entry: &Entry) -> Option<String> {
    if events
        .iter()
        .any(|e| matches!(e, Event::ForcePush(at) if *at > entry.added))
    {
        return None;
    }
    events
        .iter()
        .filter_map(|e| match e {
            Event::Commit { at, sha } if *at <= entry.added && !sha.is_empty() => Some(sha.clone()),
            _ => None,
        })
        .last()
}

// ----------------------------------------------------------------- runs

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: u64,
    pub workflow: String,
    pub pr: u64,
    pub branch: String,
    pub conclusion: String,
    pub created: i64,
    pub updated: i64,
    pub url: String,
    /// How many times the run has been started; its conclusion and times are
    /// the last attempt's.
    pub attempt: u64,
}

/// `gh-readonly-queue/main/pr-<number>-<base sha>` -> the number.
pub fn queue_branch(branch: &str) -> Option<u64> {
    let rest = branch.strip_prefix("gh-readonly-queue/main/pr-")?;
    let (n, sha) = rest.split_once('-')?;
    if sha.is_empty() {
        return None;
    }
    n.parse().ok()
}

/// One item of `GET /repos/{repo}/actions/runs?event=merge_group`.
pub fn parse_run(v: &Value) -> Option<Run> {
    let branch = text(v, "head_branch");
    let created = secs(text(v, "created_at"))?;
    Some(Run {
        id: num(v, "id")?,
        workflow: text(v, "name").to_string(),
        pr: queue_branch(branch)?,
        branch: branch.to_string(),
        conclusion: text(v, "conclusion").to_string(),
        created,
        updated: secs(text(v, "updated_at")).unwrap_or(created),
        url: text(v, "html_url").to_string(),
        attempt: num(v, "run_attempt").unwrap_or(1),
    })
}

/// The runs of the last merge group GitHub built for `entries[i]`, out of
/// the pull request's `runs`. The queue builds a new group, on a new branch,
/// each time an entry ahead is ejected; only the last one decides what happens
/// to this entry.
///
/// A run belongs to the last entry that began before it was created. An
/// ejected pull request is often queued again within seconds, so the end of
/// an entry cannot be the boundary with any slack: the next entry's runs
/// would count as this one's.
pub fn last_group<'a>(runs: &[&'a Run], entries: &[Entry], i: usize) -> Vec<&'a Run> {
    let Some(entry) = entries.get(i) else {
        return Vec::new();
    };
    let from = entry.added - CLOCK_SLACK;
    let mut to = entry.ended.map_or(i64::MAX, |t| t + CLOCK_SLACK + 1);
    if let Some(next) = entries.get(i + 1) {
        to = to.min(next.added - CLOCK_SLACK);
    }
    let mine: Vec<&Run> = runs
        .iter()
        .copied()
        .filter(|r| r.created >= from && r.created < to)
        .collect();
    let Some(latest) = mine.iter().max_by_key(|r| (r.created, r.id)) else {
        return Vec::new();
    };
    mine.iter()
        .copied()
        .filter(|r| r.branch == latest.branch)
        .collect()
}

/// Minutes from a group's first run starting to its last run ending.
pub fn group_minutes(group: &[&Run]) -> Option<f64> {
    let first = group.iter().map(|r| r.created).min()?;
    let last = group.iter().map(|r| r.updated).max()?;
    Some((last - first) as f64 / 60.0)
}

// ----------------------------------------------------------------- jobs

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Job {
    pub name: String,
    pub conclusion: String,
    pub runner: String,
    pub failed_steps: Vec<String>,
    /// None while the job is still running.
    pub completed: Option<i64>,
}

/// The `jobs` of `GET /repos/{repo}/actions/runs/{id}/jobs`.
pub fn parse_jobs(jobs: &[Value]) -> Vec<Job> {
    jobs.iter()
        .map(|j| Job {
            name: text(j, "name").to_string(),
            conclusion: text(j, "conclusion").to_string(),
            runner: text(j, "runner_name").to_string(),
            failed_steps: j
                .get("steps")
                .and_then(Value::as_arr)
                .unwrap_or(&[])
                .iter()
                .filter(|s| text(s, "conclusion") == "failure")
                .map(|s| text(s, "name").to_string())
                .collect(),
            completed: secs(text(j, "completed_at")),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Passed, skipped, a gate, or cancelled while running.
    Fine,
    /// Failed in a build, test or check step.
    Work,
    /// Cancelled before any runner took it.
    NoRunner,
    /// Failed in a step that prepares the machine.
    Setup,
    /// Failed with no failed step: the runner went away under it.
    Died,
    TimedOut,
}

/// A step that prepares the machine, not one that judges the change.
pub fn setup_step(name: &str) -> bool {
    let n = name.to_lowercase();
    const STARTS: &[&str] = &[
        "set up ", "setup ", "post ", "free up ", "restore ", "install ",
    ];
    const HAS: &[&str] = &["checkout", "cache", "download", "tunnel", "toolchain"];
    STARTS.iter().any(|p| n.starts_with(p)) || HAS.iter().any(|p| n.contains(p))
}

pub fn kind(job: &Job) -> Kind {
    match job.conclusion.as_str() {
        "failure" if GATES.contains(&job.name.as_str()) => Kind::Fine,
        "failure" if job.failed_steps.is_empty() => Kind::Died,
        "failure" if job.failed_steps.iter().all(|s| setup_step(s)) => Kind::Setup,
        "failure" => Kind::Work,
        "timed_out" => Kind::TimedOut,
        "cancelled" if job.runner.is_empty() => Kind::NoRunner,
        _ => Kind::Fine,
    }
}

// --------------------------------------------------------------- causes

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Infrastructure,
    Flaky,
    Clash,
    RealBug,
    /// Took a new commit, and the pull request's own run could not be read.
    NeededChange,
    Unknown,
}

impl Cause {
    pub const ALL: [Cause; 6] = [
        Cause::Infrastructure,
        Cause::Flaky,
        Cause::Clash,
        Cause::RealBug,
        Cause::NeededChange,
        Cause::Unknown,
    ];

    pub fn words(&self) -> &'static str {
        match self {
            Cause::Infrastructure => "infrastructure",
            Cause::Flaky => "flaky (passed later with no change)",
            Cause::Clash => "clash with other changes",
            Cause::RealBug => "real bug the PR's own run missed",
            Cause::NeededChange => "needed a change, cause unclear",
            Cause::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub cause: Cause,
    pub evidence: String,
    /// The job to look up on the pull request's own run, to split "needed a
    /// change" into a clash or a missed bug (see `refine`).
    pub check: Option<String>,
}

fn names(jobs: &[&Job]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for j in jobs {
        if !seen.contains(&j.name.as_str()) {
            seen.push(&j.name);
        }
    }
    seen.join(", ")
}

/// Why the queue ejected an entry. `group` is the entry's last merge group,
/// `jobs` the jobs of that group's runs, every attempt of them, `limit_min`
/// how long the queue waits for checks before it gives up.
pub fn classify(
    entry: &Entry,
    group: &[&Run],
    jobs: &[Job],
    then: After,
    limit_min: i64,
) -> Verdict {
    let ended = entry.ended.unwrap_or(entry.added);
    // The cause ended before the ejection: the job fails, the gate that
    // waits on it reports, and only then does the queue act.
    let jobs: Vec<&Job> = jobs
        .iter()
        .filter(|j| j.completed.is_some_and(|at| at < ended))
        .collect();
    let of = |k: Kind| -> Vec<&Job> { jobs.iter().copied().filter(|j| kind(j) == k).collect() };
    let verdict = |cause, evidence: String| Verdict {
        cause,
        evidence,
        check: None,
    };
    let work = of(Kind::Work);
    if let Some(j) = work.first() {
        let step = j.failed_steps.first().map(String::as_str).unwrap_or("");
        let evidence = format!("{} failed in \"{}\"", j.name, step);
        return if then.merged && !then.changed {
            verdict(Cause::Flaky, evidence)
        } else if then.changed {
            Verdict {
                cause: Cause::NeededChange,
                evidence,
                check: Some(j.name.clone()),
            }
        } else {
            verdict(Cause::Unknown, format!("{}, not retried", evidence))
        };
    }
    for (k, what) in [
        (Kind::NoRunner, "no runner for"),
        (Kind::Died, "runner lost under"),
        (Kind::TimedOut, "job timed out:"),
        (Kind::Setup, "set-up failed in"),
    ] {
        let hit = of(k);
        if !hit.is_empty() {
            return verdict(Cause::Infrastructure, format!("{} {}", what, names(&hit)));
        }
    }
    if group.is_empty() {
        return verdict(
            Cause::Clash,
            "no check ran; merge conflict likely".to_string(),
        );
    }
    let waited = (ended - entry.added) / 60;
    if waited >= limit_min - 5 {
        return verdict(
            Cause::Infrastructure,
            format!("checks did not report in {} min", waited),
        );
    }
    verdict(
        Cause::Unknown,
        "no job had failed when the queue ejected it".to_string(),
    )
}

/// The attempts of a run whose jobs could explain an ejection (at most
/// `most`, oldest first): every attempt of a run that was started again, and
/// the one attempt of any run that did not pass. That includes a cancelled
/// run: the ejection cancels what is still in flight, so the run holding the
/// job that caused it usually reads as cancelled, not failed.
pub fn attempts_to_read(run: &Run, most: u64) -> Vec<u64> {
    if run.attempt > 1 {
        (1..=run.attempt.min(most)).collect()
    } else if run.conclusion == "success" || run.conclusion == "skipped" {
        Vec::new()
    } else {
        vec![1]
    }
}

/// Split "needed a change" by how the same job ended on the pull request's
/// own run (`conclusions` of the check runs with that name on its head
/// commit). Passing there and failing in the queue means the failure came
/// with what else had merged.
pub fn refine(v: Verdict, conclusions: &[String]) -> Verdict {
    if v.cause != Cause::NeededChange {
        return v;
    }
    let (cause, note) = if conclusions.iter().any(|c| c == "success") {
        (Cause::Clash, "passed on the PR's own run")
    } else if conclusions.iter().any(|c| c == "failure") {
        (Cause::RealBug, "was failing on the PR's own run")
    } else {
        (Cause::RealBug, "did not run on the PR's own run")
    };
    Verdict {
        cause,
        evidence: format!("{}; {}", v.evidence, note),
        check: None,
    }
}

// --------------------------------------------------------------- report

#[derive(Clone, Debug, PartialEq)]
pub struct Ejection {
    pub pr: u64,
    pub author: Author,
    pub at: i64,
    pub verdict: Verdict,
    pub then: After,
}

/// Everything the report prints, gathered.
pub struct Flow<'a> {
    pub repo: &'a str,
    pub since: i64,
    pub until: i64,
    /// Every pull request read, with its queue entries.
    pub pulls: &'a [(Pull, Vec<Entry>)],
    pub ejections: &'a [Ejection],
    /// Merge-queue workflow runs; the report counts those created in the window.
    pub runs: &'a [Run],
    /// Minutes of checks on the attempt that merged, one per merged pull request.
    pub check_minutes: &'a [f64],
}

fn share(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "\u{2013}".into();
    }
    format!(
        "{}%",
        pystr::format_fixed(100.0 * part as f64 / whole as f64, 1)
    )
}

fn spread(values: &[f64]) -> String {
    format!(
        "median {}, p90 {}",
        minutes(percentile(values, 0.5)),
        minutes(percentile(values, 0.9))
    )
}

/// `report`: the Markdown `--flow` prints.
pub fn report(f: &Flow) -> String {
    let inside = |t: i64| f.since <= t && t < f.until;
    let stamp = |t: i64| pytime::format(t * 1_000_000, "%Y-%m-%d %H:%M");
    let days = ((f.until - f.since) as f64 / 86400.0).max(1e-9);
    let mins = |from: i64, to: i64| (to - from) as f64 / 60.0;

    let (mut total, mut before, mut around, mut last) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut first_try, mut past_queue) = (0usize, 0usize);
    let mut by_author = [0usize; 3];
    for (pull, entries) in f.pulls {
        let Some(merged) = pull.merged.filter(|m| inside(*m)) else {
            continue;
        };
        let queued: Vec<&Entry> = entries.iter().filter(|e| e.added <= merged).collect();
        let (Some(first), Some(final_)) = (queued.first(), queued.last()) else {
            past_queue += 1;
            continue;
        };
        total.push(mins(pull.created, merged));
        before.push(mins(pull.created, first.added));
        around.push(mins(first.added, merged));
        last.push(mins(final_.added, merged));
        if queued.len() == 1 {
            first_try += 1;
        }
        by_author[match author(&pull.head_ref) {
            Author::People => 0,
            Author::Bookkeeping => 1,
            Author::Dependencies => 2,
        }] += 1;
    }
    let merged = total.len();

    let started: Vec<&Entry> = f
        .pulls
        .iter()
        .flat_map(|(_, es)| es.iter())
        .filter(|e| inside(e.added))
        .collect();
    let count = |want: fn(&End) -> bool| started.iter().filter(|e| want(&e.end)).count();
    let ejected = count(|e| *e == End::Ejected);
    let taken_out = count(|e| matches!(e, End::TakenOut(_)));

    let mut takers: Vec<(&str, usize)> = Vec::new();
    for e in &started {
        if let End::TakenOut(who) = &e.end {
            match takers.iter_mut().find(|(name, _)| name == who) {
                Some((_, n)) => *n += 1,
                None => takers.push((who, 1)),
            }
        }
    }
    takers.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let taken_by = if takers.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = takers
            .iter()
            .map(|(who, n)| format!("{} {}", who, n))
            .collect();
        format!(" ({})", list.join(", "))
    };

    let runs: Vec<&Run> = f.runs.iter().filter(|r| inside(r.created)).collect();
    let cancelled = runs.iter().filter(|r| r.conclusion == "cancelled").count();
    let mut groups: Vec<&str> = runs.iter().map(|r| r.branch.as_str()).collect();
    groups.sort_unstable();
    groups.dedup();
    let per_merged = |n: usize| {
        if merged == 0 {
            "\u{2013}".to_string()
        } else {
            pystr::format_fixed(n as f64 / merged as f64, 1)
        }
    };

    let mut lines = vec![
        format!(
            "### PR flow, {}, {} to {} UTC",
            f.repo,
            stamp(f.since),
            stamp(f.until)
        ),
        String::new(),
        "| Merged through the queue | |".into(),
        "|---|---|".into(),
        format!(
            "| Pull requests | {} ({}/day) |",
            merged,
            pystr::format_fixed(merged as f64 / days, 1)
        ),
        format!("| Opened \u{2192} merged | {} |", spread(&total)),
        format!("| Opened \u{2192} first queued | {} |", spread(&before)),
        format!(
            "| First queued \u{2192} merged (with retries) | {} |",
            spread(&around)
        ),
        format!("| Last queued \u{2192} merged | {} |", spread(&last)),
        format!(
            "| Checks on the attempt that merged | {} |",
            spread(f.check_minutes)
        ),
        format!(
            "| Merged on the first attempt | {} of {} ({}) |",
            first_try,
            merged,
            share(first_try, merged)
        ),
        String::new(),
        format!("**Who filled the queue:** {} merged pull request(s)", merged),
        String::new(),
        format!(
            "- people and agents: {} ({})",
            by_author[0],
            share(by_author[0], merged)
        ),
        format!(
            "- release, catalog and image bookkeeping: {} ({})",
            by_author[1],
            share(by_author[1], merged)
        ),
        format!(
            "- dependency bots: {} ({})",
            by_author[2],
            share(by_author[2], merged)
        ),
        String::new(),
        format!(
            "**Queue entries started:** {}, of which the queue ejected {} ({}) and a person or bot took out {}{}",
            started.len(),
            ejected,
            share(ejected, started.len()),
            taken_out,
            taken_by
        ),
        String::new(),
        format!(
            "**Merge groups built:** {} ({} per merged pull request)",
            groups.len(),
            per_merged(groups.len())
        ),
        String::new(),
        format!(
            "**Merge-queue workflow runs:** {} ({} per merged pull request), {} cancelled ({})",
            runs.len(),
            per_merged(runs.len()),
            cancelled,
            share(cancelled, runs.len())
        ),
        String::new(),
        format!("**Merged past the queue:** {}", past_queue),
        String::new(),
        format!("**Ejections by cause:** {}", f.ejections.len()),
        String::new(),
    ];
    if f.ejections.is_empty() {
        lines.push("- none".into());
    }
    for cause in Cause::ALL {
        let n = f
            .ejections
            .iter()
            .filter(|e| e.verdict.cause == cause)
            .count();
        if n > 0 {
            let who: Vec<String> = Author::ALL
                .iter()
                .map(|a| {
                    let of = f
                        .ejections
                        .iter()
                        .filter(|e| e.verdict.cause == cause && e.author == *a)
                        .count();
                    format!("{} {}", a.words(), of)
                })
                .collect();
            lines.push(format!(
                "- {}: {} ({}); {}",
                cause.words(),
                n,
                share(n, f.ejections.len()),
                who.join(", ")
            ));
        }
    }
    if !f.ejections.is_empty() {
        lines.push(String::new());
        lines.push("| PR | Opened by | Ejected (UTC) | Cause | Evidence | Then |".into());
        lines.push("|---|---|---|---|---|---|".into());
        let mut rows: Vec<&Ejection> = f.ejections.iter().collect();
        rows.sort_by_key(|e| (e.at, e.pr));
        for e in rows {
            lines.push(format!(
                "| #{} | {} | {} | {} | {} | {} |",
                e.pr,
                e.author.words(),
                stamp(e.at),
                e.verdict.cause.words(),
                e.verdict.evidence.replace('|', "/"),
                e.then.words()
            ));
        }
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    //! The timelines are the shapes of real pull requests on this repository
    //! in December 2026, named in each test.
    use super::*;
    use crate::json::loads;

    fn t(clock: &str) -> i64 {
        secs(&format!("2026-12-14T{}Z", clock)).unwrap()
    }

    fn timeline(text: &str) -> Vec<Event> {
        parse_events(loads(text).unwrap().as_arr().unwrap())
    }

    fn pull(number: u64, merged: Option<&str>, head_ref: &str) -> Pull {
        Pull {
            number,
            created: t("16:00:00"),
            merged: merged.map(t),
            closed: merged.is_some(),
            updated: t("23:00:00"),
            head_ref: head_ref.into(),
        }
    }

    fn run(id: u64, pr: u64, base: &str, conclusion: &str, from: &str, to: &str) -> Run {
        Run {
            id,
            workflow: "CI".into(),
            pr,
            branch: format!("gh-readonly-queue/main/pr-{}-{}", pr, base),
            conclusion: conclusion.into(),
            created: t(from),
            updated: t(to),
            url: String::new(),
            attempt: 1,
        }
    }

    fn job(name: &str, conclusion: &str, runner: &str, failed_steps: &[&str]) -> Job {
        Job {
            name: name.into(),
            conclusion: conclusion.into(),
            runner: runner.into(),
            failed_steps: failed_steps.iter().map(|s| s.to_string()).collect(),
            completed: Some(0),
        }
    }

    fn at(mut j: Job, clock: &str) -> Job {
        j.completed = Some(t(clock));
        j
    }

    /// #6537: ejected three times while no Mac runner came, then merged, with
    /// one commit from before the first entry.
    const NO_RUNNER: &str = r#"[
      {"event":"committed","sha":"aaa111","committer":{"date":"2026-12-14T19:30:00Z"}},
      {"event":"labeled","created_at":"2026-12-14T19:31:00Z"},
      {"event":"added_to_merge_queue","created_at":"2026-12-14T19:35:47Z","actor":{"login":"wren-agent[bot]"}},
      {"event":"removed_from_merge_queue","created_at":"2026-12-14T19:51:42Z","actor":{"login":"github-merge-queue[bot]"}},
      {"event":"added_to_merge_queue","created_at":"2026-12-14T19:53:11Z","actor":{"login":"wren-agent[bot]"}},
      {"event":"removed_from_merge_queue","created_at":"2026-12-14T20:09:17Z","actor":{"login":"github-merge-queue[bot]"}},
      {"event":"added_to_merge_queue","created_at":"2026-12-14T20:10:48Z","actor":{"login":"wren-agent[bot]"}},
      {"event":"removed_from_merge_queue","created_at":"2026-12-14T20:27:04Z","actor":{"login":"github-merge-queue[bot]"}},
      {"event":"added_to_merge_queue","created_at":"2026-12-14T20:39:17Z","actor":{"login":"wren-agent[bot]"}},
      {"event":"removed_from_merge_queue","created_at":"2026-12-14T21:06:07Z","actor":{"login":"github-merge-queue[bot]"}},
      {"event":"merged","created_at":"2026-12-14T21:06:07Z"}
    ]"#;

    #[test]
    fn times_branches_and_authors() {
        assert_eq!(secs("1970-01-01T00:01:00Z"), Some(60));
        assert_eq!(secs(""), None);
        assert_eq!(
            queue_branch("gh-readonly-queue/main/pr-6537-0a1b2c3d"),
            Some(6537)
        );
        assert_eq!(queue_branch("gh-readonly-queue/main/pr-6537-"), None);
        assert_eq!(queue_branch("gh-readonly-queue/release/pr-6537-0a1b"), None);
        assert_eq!(queue_branch("claude/some-topic"), None);
        assert_eq!(
            author("release-please--branches--main--components--vitruvian-atrium"),
            Author::Bookkeeping
        );
        assert_eq!(author("image-updates/vitruvian-tabs"), Author::Bookkeeping);
        assert_eq!(author("auto/catalog-publish"), Author::Bookkeeping);
        assert_eq!(author("renovate/helm-charts"), Author::Dependencies);
        assert_eq!(author("claude/some-topic"), Author::People);
        assert_eq!(author("fix/catalog/typo"), Author::People);
    }

    #[test]
    fn a_removal_at_the_merge_is_the_merge_and_the_rest_are_ejections() {
        let p = pull(6537, Some("21:06:07"), "release-please--x");
        let events = timeline(NO_RUNNER);
        let es = entries(&p, &events);
        let ends: Vec<&End> = es.iter().map(|e| &e.end).collect();
        assert_eq!(
            ends,
            [&End::Ejected, &End::Ejected, &End::Ejected, &End::Merged]
        );
        assert_eq!(es[0].added, t("19:35:47"));
        assert_eq!(es[0].ended, Some(t("19:51:42")));
        assert_eq!(es[3].ended, Some(t("21:06:07")));
        let then = after(&p, &events, &es[0]);
        assert_eq!(then.words(), "merged unchanged");
        assert_eq!(head_at(&events, &es[0]).as_deref(), Some("aaa111"));
    }

    #[test]
    fn a_job_no_runner_took_is_infrastructure_not_its_gate() {
        let p = pull(6537, Some("21:06:07"), "release-please--x");
        let events = timeline(NO_RUNNER);
        let es = entries(&p, &events);
        let r = run(1, 6537, "base1", "failure", "19:35:50", "19:51:40");
        let jobs = [
            job("macos-build", "cancelled", "", &[]),
            job(
                "build-macos",
                "failure",
                "ubuntu-1",
                &["Reflect the macOS build result"],
            ),
            job("build-test", "success", "vitruvian-queue-runner-1", &[]),
        ];
        assert_eq!(last_group(&[&r], &es, 0), [&r]);
        assert!(last_group(&[&r], &es, 1).is_empty());
        let v = classify(&es[0], &[&r], &jobs, after(&p, &events, &es[0]), 90);
        assert_eq!(v.cause, Cause::Infrastructure);
        assert_eq!(v.evidence, "no runner for macos-build");
        assert_eq!(v.check, None);
    }

    #[test]
    fn a_test_failure_that_merged_unchanged_is_flaky() {
        // #6647: build-test failed, and the next try merged the same commit.
        let p = pull(6647, Some("19:00:26"), "fix/some-topic");
        let events = timeline(
            r#"[
          {"event":"committed","sha":"bbb222","committer":{"date":"2026-12-14T16:40:00Z"}},
          {"event":"added_to_merge_queue","created_at":"2026-12-14T16:50:41Z"},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T17:19:59Z","actor":{"login":"github-merge-queue[bot]"}},
          {"event":"added_to_merge_queue","created_at":"2026-12-14T18:40:00Z"},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T19:00:26Z","actor":{"login":"github-merge-queue[bot]"}}
        ]"#,
        );
        let es = entries(&p, &events);
        assert_eq!(es[0].end, End::Ejected);
        assert_eq!(es[1].end, End::Merged);
        let r = run(2, 6647, "base1", "failure", "16:50:45", "17:19:50");
        let jobs = [job(
            "build-test",
            "failure",
            "vitruvian-queue-runner-5jsnh",
            &["Build + test affected targets (merge queue)"],
        )];
        let v = classify(&es[0], &[&r], &jobs, after(&p, &events, &es[0]), 90);
        assert_eq!(v.cause, Cause::Flaky);
        assert_eq!(
            v.evidence,
            "build-test failed in \"Build + test affected targets (merge queue)\""
        );
        // Asking how the job did on the pull request's own run changes nothing.
        assert_eq!(refine(v.clone(), &["success".to_string()]), v);
    }

    #[test]
    fn a_failure_that_took_a_new_commit_is_split_by_the_pull_requests_own_run() {
        let p = pull(7001, Some("19:00:00"), "feat/x");
        let events = timeline(
            r#"[
          {"event":"committed","sha":"ccc333","committer":{"date":"2026-12-14T16:40:00Z"}},
          {"event":"added_to_merge_queue","created_at":"2026-12-14T16:50:00Z"},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T17:20:00Z","actor":{"login":"github-merge-queue[bot]"}},
          {"event":"committed","sha":"ddd444","committer":{"date":"2026-12-14T17:45:00Z"}},
          {"event":"added_to_merge_queue","created_at":"2026-12-14T18:30:00Z"},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T19:00:00Z","actor":{"login":"github-merge-queue[bot]"}}
        ]"#,
        );
        let es = entries(&p, &events);
        let then = after(&p, &events, &es[0]);
        assert_eq!(then.words(), "merged after a change");
        // The head when the entry began, not the commit that fixed it.
        assert_eq!(head_at(&events, &es[0]).as_deref(), Some("ccc333"));
        let r = run(3, 7001, "base1", "failure", "16:50:05", "17:19:00");
        let jobs = [job("build-test", "failure", "r1", &["Build + test"])];
        let v = classify(&es[0], &[&r], &jobs, then, 90);
        assert_eq!(v.cause, Cause::NeededChange);
        assert_eq!(v.check.as_deref(), Some("build-test"));

        let clash = refine(v.clone(), &["success".to_string()]);
        assert_eq!(clash.cause, Cause::Clash);
        assert!(clash.evidence.ends_with("; passed on the PR's own run"));
        let bug = refine(v.clone(), &[]);
        assert_eq!(bug.cause, Cause::RealBug);
        assert!(bug.evidence.ends_with("; did not run on the PR's own run"));
        let red = refine(v, &["failure".to_string(), "cancelled".to_string()]);
        assert_eq!(red.cause, Cause::RealBug);
        assert!(red.evidence.ends_with("; was failing on the PR's own run"));
    }

    #[test]
    fn a_later_force_push_hides_the_head_and_counts_as_a_change() {
        let p = pull(7002, None, "feat/y");
        let events = timeline(
            r#"[
          {"event":"committed","sha":"eee555","committer":{"date":"2026-12-14T16:40:00Z"}},
          {"event":"added_to_merge_queue","created_at":"2026-12-14T16:50:00Z"},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T17:20:00Z","actor":{"login":"github-merge-queue[bot]"}},
          {"event":"head_ref_force_pushed","created_at":"2026-12-14T17:30:00Z"}
        ]"#,
        );
        let es = entries(&p, &events);
        assert_eq!(head_at(&events, &es[0]), None);
        assert_eq!(after(&p, &events, &es[0]).words(), "open, changed since");
    }

    #[test]
    fn who_took_it_out_and_what_is_still_queued() {
        let p = pull(7003, None, "feat/z");
        let events = timeline(
            r#"[
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T16:00:00Z","actor":{"login":"github-merge-queue[bot]"}},
          {"event":"added_to_merge_queue","created_at":"2026-12-14T16:50:00Z"},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T16:55:00Z","actor":{"login":"octocat"}},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T16:56:00Z","actor":{"login":"github-merge-queue[bot]"}},
          {"event":"added_to_merge_queue","created_at":"2026-12-14T17:10:00Z"}
        ]"#,
        );
        let es = entries(&p, &events);
        assert_eq!(es.len(), 2);
        assert_eq!(es[0].end, End::TakenOut("octocat".into()));
        assert_eq!(es[0].ended, Some(t("16:55:00")));
        assert_eq!(es[1].end, End::Open);
        assert_eq!(es[1].ended, None);
        // Merged, with the removal event not written yet.
        let merged = pull(7003, Some("17:40:00"), "feat/z");
        assert_eq!(entries(&merged, &events)[1].end, End::Merged);
    }

    #[test]
    fn closing_a_queued_pull_request_is_not_an_ejection() {
        // #6130: ejected twice, regenerated, queued again, then closed by the
        // bot that opened it; the queue bot's removal carries the same time.
        let p = pull(6130, None, "catalog/bump-x");
        let events = timeline(
            r#"[
          {"event":"added_to_merge_queue","created_at":"2026-12-14T21:12:03Z"},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T22:28:15Z","actor":{"login":"github-merge-queue[bot]"}},
          {"event":"head_ref_force_pushed","created_at":"2026-12-14T22:43:24Z"},
          {"event":"added_to_merge_queue","created_at":"2026-12-14T23:13:48Z"},
          {"event":"closed","created_at":"2026-12-14T23:20:22Z","actor":{"login":"vitruvian-copybara-sync[bot]"}},
          {"event":"removed_from_merge_queue","created_at":"2026-12-14T23:20:22Z","actor":{"login":"github-merge-queue[bot]"}}
        ]"#,
        );
        let es = entries(&p, &events);
        assert_eq!(es[0].end, End::Ejected);
        assert_eq!(
            es[1].end,
            End::TakenOut("vitruvian-copybara-sync[bot]".into())
        );
        // The close that every merge writes does not turn a merge into one.
        let merged = pull(6130, Some("23:20:22"), "catalog/bump-x");
        assert_eq!(entries(&merged, &events)[1].end, End::Merged);
    }

    #[test]
    fn only_the_last_merge_group_of_an_entry_counts() {
        let entry = |from: &str, to: &str, end: End| Entry {
            added: t(from),
            ended: Some(t(to)),
            end,
        };
        let es = [
            entry("16:19:50", "16:40:10", End::Ejected),
            entry("17:00:00", "17:40:00", End::Ejected),
            entry("17:49:50", "18:10:10", End::Merged),
        ];
        let runs = [
            run(9, 7004, "before", "failure", "16:20:00", "16:40:00"),
            run(10, 7004, "old", "cancelled", "17:00:05", "17:12:00"),
            run(11, 7004, "old", "cancelled", "17:00:06", "17:12:00"),
            run(12, 7004, "new", "failure", "17:12:30", "17:39:00"),
            run(13, 7004, "new", "success", "17:12:31", "17:30:00"),
            run(14, 7004, "next", "success", "17:50:00", "18:10:00"),
        ];
        let all: Vec<&Run> = runs.iter().collect();
        let ids = |i| -> Vec<u64> { last_group(&all, &es, i).iter().map(|r| r.id).collect() };
        assert_eq!(ids(0), [9]);
        assert_eq!(ids(1), [12, 13]);
        assert_eq!(ids(2), [14]);
        assert!(ids(3).is_empty());
        assert_eq!(group_minutes(&last_group(&all, &es, 1)), Some(26.5));
        assert!(last_group(&[], &es, 1).is_empty());
    }

    #[test]
    fn a_pull_request_queued_again_at_once_keeps_its_runs_apart() {
        // #6647: ejected at 02:21:05, queued again 17 seconds later, and the
        // new group's runs began 19 seconds after that.
        let es = [
            Entry {
                added: t("02:14:34"),
                ended: Some(t("02:21:05")),
                end: End::Ejected,
            },
            Entry {
                added: t("02:21:22"),
                ended: Some(t("02:28:19")),
                end: End::Merged,
            },
        ];
        let runs = [
            run(
                49699792671,
                6647,
                "93cd0b3",
                "failure",
                "02:14:53",
                "02:20:34",
            ),
            run(
                49699792679,
                6647,
                "93cd0b3",
                "success",
                "02:14:53",
                "02:21:21",
            ),
            run(
                49700820993,
                6647,
                "f903939",
                "success",
                "02:21:41",
                "02:25:24",
            ),
            run(
                49700820945,
                6647,
                "f903939",
                "success",
                "02:21:41",
                "02:26:55",
            ),
        ];
        let all: Vec<&Run> = runs.iter().collect();
        let first = last_group(&all, &es, 0);
        assert_eq!(first.len(), 2);
        assert!(first.iter().any(|r| r.conclusion == "failure"));
        let second = last_group(&all, &es, 1);
        assert_eq!(second.len(), 2);
        assert!(second.iter().all(|r| r.branch.ends_with("f903939")));
    }

    #[test]
    fn job_kinds() {
        let k = |j: Job| kind(&j);
        assert_eq!(k(job("unit", "failure", "r1", &["Run tests"])), Kind::Work);
        assert_eq!(k(job("unit", "failure", "r1", &[])), Kind::Died);
        assert_eq!(
            k(job(
                "unit",
                "failure",
                "r1",
                &["Set up Bazel", "Post Checkout"]
            )),
            Kind::Setup
        );
        assert_eq!(
            k(job(
                "unit",
                "failure",
                "r1",
                &["Restore cache", "Run tests"]
            )),
            Kind::Work
        );
        assert_eq!(k(job("unit", "timed_out", "r1", &[])), Kind::TimedOut);
        assert_eq!(k(job("mac-tools", "cancelled", "", &[])), Kind::NoRunner);
        assert_eq!(k(job("unit", "cancelled", "r1", &[])), Kind::Fine);
        assert_eq!(
            k(job(
                "gate/all-required-passed",
                "failure",
                "r1",
                &["Evaluate Monorepo Gate Verdict"]
            )),
            Kind::Fine
        );
        assert_eq!(k(job("unit", "success", "r1", &[])), Kind::Fine);
        assert_eq!(k(job("unit", "skipped", "", &[])), Kind::Fine);
    }

    #[test]
    fn ejections_with_no_failed_job() {
        let short = Entry {
            added: t("17:00:00"),
            ended: Some(t("17:01:00")),
            end: End::Ejected,
        };
        let long = Entry {
            added: t("17:00:00"),
            ended: Some(t("18:30:30")),
            end: End::Ejected,
        };
        let then = After {
            merged: false,
            closed: false,
            changed: false,
        };
        let none = classify(&short, &[], &[], then, 90);
        assert_eq!(none.cause, Cause::Clash);
        assert_eq!(none.evidence, "no check ran; merge conflict likely");

        let ok = run(20, 7005, "b", "cancelled", "17:00:10", "18:30:00");
        let waited = classify(&long, &[&ok], &[], then, 90);
        assert_eq!(waited.cause, Cause::Infrastructure);
        assert_eq!(waited.evidence, "checks did not report in 90 min");
        let quiet = classify(&short, &[&ok], &[], then, 90);
        assert_eq!(quiet.cause, Cause::Unknown);
        assert_eq!(
            quiet.evidence,
            "no job had failed when the queue ejected it"
        );

        // A real failure nobody retried is not called flaky or a bug.
        let bad = run(21, 7005, "b", "failure", "17:00:10", "17:00:50");
        let jobs = [job("unit", "failure", "r1", &["Run tests"])];
        let left = classify(&short, &[&bad], &jobs, then, 90);
        assert_eq!(left.cause, Cause::Unknown);
        assert_eq!(left.evidence, "unit failed in \"Run tests\", not retried");

        // A work failure outranks a runner that never came in the same group.
        let both = [
            job("mac-tools", "cancelled", "", &[]),
            job("unit", "failure", "r1", &["Run tests"]),
        ];
        let merged = After {
            merged: true,
            closed: true,
            changed: false,
        };
        assert_eq!(
            classify(&short, &[&bad], &both, merged, 90).cause,
            Cause::Flaky
        );
    }

    #[test]
    fn only_what_ended_before_the_ejection_can_be_its_cause() {
        // #5715: a set-up step failed, the gate reported, the queue ejected
        // it at 18:49:51, and an hour later the run was started again and
        // passed, so the run itself reads as a success on its second attempt.
        let e = Entry {
            added: t("18:22:03"),
            ended: Some(t("18:49:51")),
            end: End::Ejected,
        };
        let mut rerun = run(
            46940122005,
            5715,
            "360e922",
            "success",
            "18:26:34",
            "19:56:34",
        );
        rerun.attempt = 2;
        assert_eq!(attempts_to_read(&rerun, 4), [1, 2]);
        let then = After {
            merged: true,
            closed: true,
            changed: false,
        };
        let jobs = [
            at(
                job(
                    "vitruvian-tabs-shared",
                    "failure",
                    "vitruvian-queue-runner-rbwqf",
                    &["Set up Bazel", "LLVM cache tripwire"],
                ),
                "18:41:46",
            ),
            at(
                job(
                    "gate/all-required-passed",
                    "failure",
                    "r",
                    &["Evaluate Monorepo Gate Verdict"],
                ),
                "18:49:28",
            ),
            // Cancelled by the ejection while it waited for a Mac.
            at(job("mac-tools", "cancelled", "", &[]), "18:49:51"),
            // The second attempt, long after.
            at(
                job("vitruvian-tabs-shared", "success", "r", &[]),
                "19:55:00",
            ),
            at(job("unit", "failure", "r", &["Run tests"]), "19:56:00"),
            // Still running when it was read.
            Job {
                name: "slow".into(),
                conclusion: String::new(),
                ..Job::default()
            },
        ];
        let v = classify(&e, &[&rerun], &jobs, then, 90);
        assert_eq!(v.cause, Cause::Infrastructure);
        assert_eq!(v.evidence, "set-up failed in vitruvian-tabs-shared");

        // Which attempts are worth reading.
        let mut red = run(1, 5715, "b", "failure", "18:26:34", "18:49:29");
        assert_eq!(attempts_to_read(&red, 4), [1]);
        red.attempt = 9;
        assert_eq!(attempts_to_read(&red, 4), [1, 2, 3, 4]);
        let green = run(2, 5715, "b", "success", "18:26:34", "18:43:09");
        assert!(attempts_to_read(&green, 4).is_empty());
        let running = run(3, 5715, "b", "", "18:26:34", "18:43:09");
        assert_eq!(attempts_to_read(&running, 4), [1]);
    }

    #[test]
    fn the_run_holding_the_cause_reads_as_cancelled() {
        // #6330: no Mac came for macos-build, its gate failed at 19:03:00,
        // the queue ejected the entry at 19:03:27, and that cancelled the
        // rest of the run, so the run ended "cancelled", not "failure".
        let e = Entry {
            added: t("18:16:18"),
            ended: Some(t("19:03:27")),
            end: End::Ejected,
        };
        let ci = run(
            48618666390,
            6330,
            "c32ace8",
            "cancelled",
            "18:38:56",
            "19:04:10",
        );
        assert_eq!(attempts_to_read(&ci, 4), [1]);
        let jobs = [
            at(job("macos-build", "cancelled", "", &[]), "19:02:55"),
            at(
                job(
                    "build-macos",
                    "failure",
                    "r",
                    &["Reflect the macOS build result"],
                ),
                "19:03:00",
            ),
            at(job("go-test-infra", "cancelled", "r", &[]), "19:04:09"),
        ];
        let then = After {
            merged: true,
            closed: true,
            changed: false,
        };
        let v = classify(&e, &[&ci], &jobs, then, 90);
        assert_eq!(v.cause, Cause::Infrastructure);
        assert_eq!(v.evidence, "no runner for macos-build");
    }

    #[test]
    fn parses_what_github_sends() {
        let p = loads(
            r#"{"number":6658,"state":"closed","created_at":"2026-12-14T03:00:00Z",
                "updated_at":"2026-12-14T03:53:00Z","merged_at":"2026-12-14T03:52:59Z",
                "head":{"ref":"claude/some-topic"}}"#,
        )
        .unwrap();
        let p = parse_pull(&p).unwrap();
        assert_eq!((p.number, p.closed), (6658, true));
        assert_eq!(p.merged, Some(t("03:52:59")));
        assert_eq!(p.head_ref, "claude/some-topic");
        let open = loads(
            r#"{"number":1,"state":"open","created_at":"2026-12-14T03:00:00Z",
                "updated_at":"2026-12-14T03:53:00Z","merged_at":null,"head":{"ref":"x"}}"#,
        )
        .unwrap();
        assert_eq!(parse_pull(&open).unwrap().merged, None);

        let r = loads(
            r#"{"id":49699792671,"name":"CI","conclusion":"failure","run_attempt":2,
                "head_branch":"gh-readonly-queue/main/pr-6647-0123abcd",
                "created_at":"2026-12-14T03:00:00Z","updated_at":"2026-12-14T03:20:00Z",
                "html_url":"https://example.test/run"}"#,
        )
        .unwrap();
        let r = parse_run(&r).unwrap();
        assert_eq!((r.id, r.pr, r.attempt), (49699792671, 6647, 2));
        assert_eq!(r.conclusion, "failure");
        let push = loads(
            r#"{"id":1,"name":"CI","conclusion":"success","head_branch":"main",
                "created_at":"2026-12-14T03:00:00Z"}"#,
        )
        .unwrap();
        assert_eq!(parse_run(&push), None);

        let jobs = loads(
            r#"[{"name":"build-test","conclusion":"failure","runner_name":"vitruvian-queue-runner-5jsnh",
                 "completed_at":"2026-12-14T02:20:30Z",
                 "steps":[{"name":"Set up job","conclusion":"success"},
                          {"name":"Build + test affected targets (merge queue)","conclusion":"failure"},
                          {"name":"Post Checkout","conclusion":"skipped"}]},
                {"name":"mac-tools","conclusion":"cancelled","runner_name":null,"steps":[]}]"#,
        )
        .unwrap();
        let jobs = parse_jobs(jobs.as_arr().unwrap());
        assert_eq!(
            jobs[0].failed_steps,
            ["Build + test affected targets (merge queue)"]
        );
        assert_eq!(kind(&jobs[0]), Kind::Work);
        assert_eq!(jobs[0].completed, Some(t("02:20:30")));
        assert_eq!(kind(&jobs[1]), Kind::NoRunner);
        assert_eq!(jobs[1].completed, None);
    }

    #[test]
    fn the_report() {
        let slow = pull(6537, Some("21:06:07"), "release-please--x");
        let slow_entries = entries(&slow, &timeline(NO_RUNNER));
        // #6658: queued once and merged.
        let quick = pull(6658, Some("16:39:48"), "claude/some-topic");
        let quick_entries = vec![Entry {
            added: t("16:30:00"),
            ended: Some(t("16:39:48")),
            end: End::Merged,
        }];
        // Merged with no queue entry at all, and one merged before the window.
        let direct = pull(7010, Some("18:00:00"), "fix/direct");
        let mut early = pull(7011, Some("18:00:00"), "fix/early");
        early.merged = secs("2026-12-13T23:00:00Z");
        let held = vec![Entry {
            added: t("12:00:00"),
            ended: Some(t("12:01:00")),
            end: End::TakenOut("octocat".into()),
        }];
        let pulls = vec![
            (slow, slow_entries),
            (quick, quick_entries),
            (direct, Vec::new()),
            (early, Vec::new()),
            (pull(7012, None, "feat/held"), held),
        ];
        let then = After {
            merged: true,
            closed: true,
            changed: false,
        };
        let ejections: Vec<Ejection> = ["19:51:42", "20:09:17", "20:27:04"]
            .iter()
            .map(|at| Ejection {
                pr: 6537,
                author: Author::Bookkeeping,
                at: t(at),
                verdict: Verdict {
                    cause: Cause::Infrastructure,
                    evidence: "no runner for macos-build".into(),
                    check: None,
                },
                then,
            })
            .collect();
        let mut late = run(4, 6537, "b", "success", "20:39:20", "21:06:00");
        late.created = secs("2026-12-15T00:00:30Z").unwrap();
        let runs = [
            run(1, 6537, "a", "failure", "19:35:50", "19:51:40"),
            run(2, 6537, "a", "cancelled", "19:35:50", "19:51:40"),
            run(3, 6658, "c", "success", "16:30:05", "16:39:40"),
            late,
        ];
        let out = report(&Flow {
            repo: "o/r",
            since: secs("2026-12-14T00:00:00Z").unwrap(),
            until: secs("2026-12-15T00:00:00Z").unwrap(),
            pulls: &pulls,
            ejections: &ejections,
            runs: &runs,
            check_minutes: &[26.0, 10.0],
        });
        for line in [
            "### PR flow, o/r, 2026-12-14 00:00 to 2026-12-15 00:00 UTC",
            "| Pull requests | 2 (2.0/day) |",
            "| Merged on the first attempt | 1 of 2 (50.0%) |",
            "- people and agents: 1 (50.0%)",
            "- release, catalog and image bookkeeping: 1 (50.0%)",
            "- dependency bots: 0 (0.0%)",
            "**Queue entries started:** 6, of which the queue ejected 3 (50.0%) and a person or bot took out 1 (octocat 1)",
            "**Merge groups built:** 2 (1.0 per merged pull request)",
            "**Merge-queue workflow runs:** 3 (1.5 per merged pull request), 1 cancelled (33.3%)",
            "**Merged past the queue:** 1",
            "**Ejections by cause:** 3",
            "- infrastructure: 3 (100.0%); people and agents 0, bookkeeping 3, dependency bots 0",
            "| #6537 | bookkeeping | 2026-12-14 19:51 | infrastructure | no runner for macos-build | merged unchanged |",
        ] {
            assert!(out.contains(line), "missing {:?} in:\n{}", line, out);
        }
        for line in [
            "| Opened \u{2192} first queued | median 30.0 min, p90 215.8 min |",
            "| First queued \u{2192} merged (with retries) | median 9.8 min, p90 90.3 min |",
            "| Last queued \u{2192} merged | median 9.8 min, p90 26.8 min |",
            "| Checks on the attempt that merged | median 10.0 min, p90 26.0 min |",
        ] {
            assert!(out.contains(line), "missing {:?} in:\n{}", line, out);
        }
        assert!(!out.contains("flaky"), "{}", out);

        let empty = report(&Flow {
            repo: "o/r",
            since: 0,
            until: 86400,
            pulls: &[],
            ejections: &[],
            runs: &[],
            check_minutes: &[],
        });
        assert!(
            empty.contains("| Pull requests | 0 (0.0/day) |"),
            "{}",
            empty
        );
        assert!(
            empty.contains("**Ejections by cause:** 0\n\n- none\n"),
            "{}",
            empty
        );
    }
}
