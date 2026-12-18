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

//! flaky-record — file every Bazel test that flaked in a merge-queue run.
//!
//! In the merge queue a failing Bazel test runs once more
//! (`--flaky_test_attempts=2`, added by //tools/ci:affected_targets and by
//! each generated Presubmit unit). A test that fails and then passes on the
//! same code passes the run, and Bazel's test summary marks it:
//!
//! ```text
//! //pkg:name_test    FLAKY, failed in 1 out of 2 in 3.1s
//! ```
//!
//! Passing is not the end of it: a flake is recorded, never passed silently
//! (docs/engineering/flaky-tests.md). Run from
//! `.github/workflows/flaky-record.yaml` after a CI or Presubmit merge-queue
//! run ends, this reads the log of every job of that run, every attempt, and
//! for each test Bazel marked FLAKY opens an issue titled
//! `Flaky test: <label>`, or comments on the open one with that title. The
//! issue and each comment carry a marker naming the run, so a second pass
//! over the same run posts nothing twice.
//!
//! A job log is fetched with `--allow-escape-sequences`: Bazel colours its
//! output, and without the flag `gh api` refuses any response holding a
//! terminal escape ("the response contains terminal escape sequences"). Until
//! that was known, every log with Bazel output in it went unread while the
//! runs stayed green (the first 13 queue runs, 2026-12-18).
//!
//! So a log that cannot be read turns the run red: the tool still records
//! what the other jobs show, then exits 1. It also exits 1 when it could not
//! list the run's jobs or could not post what it found. A recording that
//! missed something always shows as a red run.

use std::collections::BTreeMap;
use std::io::Write;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// The title of the one open issue a flaky test gets.
pub fn issue_title(label: &str) -> String {
    format!("Flaky test: {label}")
}

/// What marks a run as recorded on an issue or comment.
pub fn marker(run_id: &str) -> String {
    format!("<!-- flaky-record run={run_id} -->")
}

/// One test Bazel marked FLAKY in one job.
#[derive(Clone, Debug, PartialEq)]
pub struct Flake {
    pub label: String,
    /// "failed in N out of M": the failed attempts and all attempts.
    pub failed: u32,
    pub attempts: u32,
}

/// A GitHub log line without the timestamp GitHub puts in front of each line
/// and without terminal escapes (colour, cursor moves).
fn plain(line: &str) -> String {
    let mut s = line.trim_end_matches('\r');
    // "2026-12-18T01:07:03.1234567Z " (GitHub's prefix on every log line).
    if s.len() > 20 && s.as_bytes()[4] == b'-' && s.as_bytes()[10] == b'T' {
        if let Some(i) = s.find("Z ") {
            if i < 40 {
                s = &s[i + 2..];
            }
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // Parameters, then one final letter.
                for d in chars.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// The tests a job's log says Bazel marked FLAKY, in order, each once.
pub fn flakes(log: &str) -> Vec<Flake> {
    let mut found: Vec<Flake> = Vec::new();
    for line in log.lines() {
        let line = plain(line);
        let line = line.trim_start();
        if !(line.starts_with("//") || line.starts_with('@')) {
            continue;
        }
        let Some((label, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix("FLAKY, failed in ") else {
            continue;
        };
        let mut words = rest.split_whitespace();
        let failed = words.next().and_then(|w| w.parse::<u32>().ok());
        let out_of = (words.next(), words.next());
        let attempts = words.next().and_then(|w| w.parse::<u32>().ok());
        let (Some(failed), (Some("out"), Some("of")), Some(attempts)) = (failed, out_of, attempts)
        else {
            continue;
        };
        if !found.iter().any(|f| f.label == label) {
            found.push(Flake {
                label: label.to_string(),
                failed,
                attempts,
            });
        }
    }
    found
}

/// The pull request a merge-queue branch tests:
/// `gh-readonly-queue/main/pr-<n>-<sha>`.
pub fn queue_pr(branch: &str) -> Option<u64> {
    let rest = branch.strip_prefix("gh-readonly-queue/")?;
    let tail = rest.rsplit('/').next()?;
    let n = tail.strip_prefix("pr-")?.split('-').next()?;
    n.parse().ok()
}

/// (year, month, day) of a day counted from 1970-01-01 (Howard Hinnant's
/// civil_from_days).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// The date `days` days after the unix time `now`, as YYYY-MM-DD (UTC).
pub fn date_after(now: i64, days: i64) -> String {
    let (y, m, d) = civil(now.div_euclid(86_400) + days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Where one run's flakes came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub job: String,
    pub job_url: String,
    pub flake: Flake,
}

/// What every issue and comment names.
#[derive(Clone, Debug)]
pub struct Context {
    pub run_id: String,
    pub run_url: String,
    pub workflow: String,
    pub pr: Option<u64>,
}

fn where_seen(seen: &[Seen], ctx: &Context) -> String {
    let mut s = String::new();
    for x in seen {
        s.push_str(&format!(
            "- [{}]({}) in [{} run]({}): failed in {} out of {}\n",
            x.job, x.job_url, ctx.workflow, ctx.run_url, x.flake.failed, x.flake.attempts
        ));
    }
    if let Some(pr) = ctx.pr {
        s.push_str(&format!("- Queued pull request: #{pr}\n"));
    }
    s
}

/// The body of a new issue for `label`.
pub fn issue_body(label: &str, seen: &[Seen], ctx: &Context, deadline: &str) -> String {
    format!(
        "{marker}\n`{label}` failed and then passed on its retry, on the same code, in a merge-queue run: Bazel marked it FLAKY.\n\n{where_}\n\
         **What to do** ([flaky tests](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/docs/engineering/flaky-tests.md)): \
         find the cause and fix the test, or delete it, by **{deadline}** (14 days). \
         The queue retries it meanwhile, so it does not block merges, but a test that flakes can hide a real failure. \
         If it cannot be fixed at once, quarantine it: tag it `quarantine` with a comment naming this issue; it then runs only nightly, \
         with each result posted here. Each further flake is added below as a comment.\n\n\
         Filed by `//tools/ci:flaky_record`.\n",
        marker = marker(&ctx.run_id),
        where_ = where_seen(seen, ctx),
    )
}

/// The comment for one more run in which `label` flaked.
pub fn comment_body(label: &str, seen: &[Seen], ctx: &Context) -> String {
    format!(
        "{marker}\n`{label}` flaked again.\n\n{where_}",
        marker = marker(&ctx.run_id),
        where_ = where_seen(seen, ctx),
    )
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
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

fn warn(msg: &str) {
    println!("::warning title=flaky-record::{}", msg.replace('\n', " "));
}

fn summary(text: &str) {
    if let Some(p) = env("GITHUB_STEP_SUMMARY") {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
        {
            let _ = f.write_all(text.as_bytes());
        }
    }
}

/// The open issue titled exactly `title`, if there is one.
fn open_issue(repo: &str, title: &str) -> Result<Option<u64>, String> {
    let found = gh(&[
        "issue",
        "list",
        "-R",
        repo,
        "--state",
        "open",
        "--search",
        &format!("\"{title}\" in:title"),
        "--limit",
        "50",
        "--json",
        "number,title",
        "--jq",
        r#".[] | "\(.number)\t\(.title)""#,
    ])?;
    Ok(found.lines().find_map(|l| {
        let (n, t) = l.split_once('\t')?;
        (t == title).then(|| n.parse::<u64>().ok()).flatten()
    }))
}

/// Whether issue `n` already carries `mark`, in its body or a comment.
fn recorded(repo: &str, n: u64, mark: &str) -> Result<bool, String> {
    let body = gh(&[
        "api",
        &format!("repos/{repo}/issues/{n}"),
        "--jq",
        ".body // \"\"",
    ])?;
    if body.contains(mark) {
        return Ok(true);
    }
    let comments = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{n}/comments?per_page=100"),
        "--jq",
        ".[].body",
    ])?;
    Ok(comments.contains(mark))
}

pub fn run() -> i32 {
    let (Some(repo), Some(run_id)) = (env("REPO"), env("RUN_ID")) else {
        eprintln!("REPO and RUN_ID must be set");
        return 1;
    };
    let ctx = Context {
        run_url: env("RUN_URL")
            .unwrap_or_else(|| format!("https://github.com/{repo}/actions/runs/{run_id}")),
        workflow: env("WORKFLOW").unwrap_or_else(|| "merge-queue".to_string()),
        pr: env("HEAD_BRANCH").as_deref().and_then(queue_pr),
        run_id: run_id.clone(),
    };
    let now = env("FLAKY_RECORD_NOW")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        });

    // Every job of every attempt: a flake on an attempt that was later run
    // again is still a flake.
    let jobs = match gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/actions/runs/{run_id}/jobs?filter=all&per_page=100"),
        "--jq",
        r#".jobs[] | select(.conclusion != null and .conclusion != "skipped") | "\(.id)\t\(.html_url)\t\(.name)""#,
    ]) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot list the jobs of run {run_id}: {e}");
            return 1;
        }
    };

    let mut by_label: BTreeMap<String, Vec<Seen>> = BTreeMap::new();
    let mut read = 0;
    let mut unread = 0;
    for line in jobs.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(id), Some(url), Some(name)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let log = match gh(&[
            "api",
            "--allow-escape-sequences",
            &format!("repos/{repo}/actions/jobs/{id}/logs"),
        ]) {
            Ok(l) => l,
            Err(e) => {
                unread += 1;
                warn(&format!("cannot read the log of job \"{name}\" ({id}); its flakes, if any, are not recorded: {e}"));
                continue;
            }
        };
        read += 1;
        for f in flakes(&log) {
            by_label.entry(f.label.clone()).or_default().push(Seen {
                job: name.to_string(),
                job_url: url.to_string(),
                flake: f,
            });
        }
    }

    if unread > 0 {
        eprintln!("flaky-record: {unread} job log(s) of run {run_id} could not be read, so a flake in them is not recorded");
    }
    if by_label.is_empty() {
        println!("flaky-record: no test flaked in run {run_id} ({read} job log(s) read, {unread} unread)");
        return i32::from(unread > 0);
    }

    let deadline = date_after(now, 14);
    let mut failed = false;
    let mut report = format!(
        "### Flaky tests in this merge-queue run ({})\n\n",
        ctx.workflow
    );
    for (label, seen) in &by_label {
        let title = issue_title(label);
        let outcome = match open_issue(&repo, &title) {
            Err(e) => Err(e),
            Ok(Some(n)) => match recorded(&repo, n, &marker(&run_id)) {
                Err(e) => Err(e),
                Ok(true) => Ok(format!("already recorded on #{n}")),
                Ok(false) => gh(&[
                    "issue",
                    "comment",
                    &n.to_string(),
                    "-R",
                    &repo,
                    "--body",
                    &comment_body(label, seen, &ctx),
                ])
                .map(|_| format!("added to #{n}")),
            },
            Ok(None) => gh(&[
                "issue",
                "create",
                "-R",
                &repo,
                "--title",
                &title,
                "--body",
                &issue_body(label, seen, &ctx, &deadline),
            ])
            .map(|url| format!("filed {}", url.trim())),
        };
        match outcome {
            Ok(what) => {
                println!("flaky-record: {label}: {what}");
                report.push_str(&format!("- `{label}`: {what}\n"));
            }
            Err(e) => {
                failed = true;
                eprintln!("flaky-record: {label}: could not record it: {e}");
                report.push_str(&format!(
                    "- `{label}`: NOT recorded ({})\n",
                    e.replace('\n', " ")
                ));
            }
        }
    }
    summary(&report);
    i32::from(failed || unread > 0)
}

// --- nightly: the quarantined tests ------------------------------------------

/// What marks a nightly quarantine run as posted on an issue.
pub fn nightly_marker(run_id: &str) -> String {
    format!("<!-- flaky-record nightly={run_id} -->")
}

/// One test's result in Bazel's test summary.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub label: String,
    /// Bazel's word for it: PASSED, FAILED, TIMEOUT, NO STATUS, ...
    pub status: String,
    /// "in N out of M": the runs that did not pass, and all runs.
    pub failed: Option<u32>,
    pub runs: Option<u32>,
}

/// The per-test results in a `bazel test` log, each test once, in order.
/// A passing test's run count comes from the "Stats over N runs" line that
/// follows it (`--runs_per_test`).
pub fn outcomes(log: &str) -> Vec<Outcome> {
    let lines: Vec<String> = log.lines().map(plain).collect();
    let mut found: Vec<Outcome> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let line = line.trim_start();
        if !(line.starts_with("//") || line.starts_with('@')) {
            continue;
        }
        let Some((label, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim_start();
        let rest = rest.strip_prefix("(cached) ").unwrap_or(rest);
        // The status: the upper-case words before " in ", "," or the end.
        let end = rest
            .find(|c: char| !(c.is_ascii_uppercase() || c == ' '))
            .unwrap_or(rest.len());
        let mut status = rest[..end].trim().to_string();
        if let Some(s) = status.strip_suffix(" IN") {
            status = s.to_string();
        }
        if ![
            "PASSED",
            "FAILED",
            "FLAKY",
            "TIMEOUT",
            "NO STATUS",
            "INCOMPLETE",
            "REMOTE FAILURE",
        ]
        .iter()
        .any(|w| status.starts_with(w))
        {
            continue;
        }
        let (mut failed, mut runs) = (None, None);
        if let Some(at) = rest.find(" out of ") {
            let before: Vec<&str> = rest[..at].split_whitespace().collect();
            failed = before.last().and_then(|w| w.parse().ok());
            runs = rest[at + 8..]
                .split_whitespace()
                .next()
                .and_then(|w| w.parse().ok());
        }
        if runs.is_none() {
            if let Some(next) = lines.get(i + 1) {
                if let Some(at) = next.find("Stats over ") {
                    runs = next[at + 11..]
                        .split_whitespace()
                        .next()
                        .and_then(|w| w.parse().ok());
                }
            }
        }
        if !found.iter().any(|o| o.label == label) {
            found.push(Outcome {
                label: label.to_string(),
                status,
                failed,
                runs,
            });
        }
    }
    found
}

/// The result in words: "passed all 5 runs", "failed 2 of 5 runs", ...
pub fn in_words(o: &Outcome) -> String {
    let of = |n: Option<u32>, verb: &str| match (n, o.runs) {
        (Some(n), Some(r)) => format!("{verb} {n} of {r} runs"),
        _ => verb.to_string(),
    };
    match o.status.as_str() {
        "PASSED" => match o.runs {
            Some(r) if r > 1 => format!("passed all {r} runs"),
            _ => "passed".to_string(),
        },
        "FAILED" => of(o.failed, "failed"),
        "TIMEOUT" => of(o.failed, "timed out in"),
        "FLAKY" => of(o.failed, "was flaky, failed"),
        "NO STATUS" => "did not run (NO STATUS: the build stopped before it)".to_string(),
        s if s.starts_with("FAILED TO BUILD") => "failed to build".to_string(),
        s => format!("ended {s}"),
    }
}

/// The nightly comment on a quarantined test's open issue.
pub fn nightly_comment(o: &Outcome, run_id: &str, run_url: &str, date: &str) -> String {
    format!(
        "{}\nNightly quarantine run, {date} ([run]({run_url})): `{}` {}.\n",
        nightly_marker(run_id),
        o.label,
        in_words(o)
    )
}

/// The issue for a quarantined test that has no open "Flaky test:" issue.
pub fn nightly_issue_body(
    o: &Outcome,
    run_id: &str,
    run_url: &str,
    date: &str,
    deadline: &str,
) -> String {
    format!(
        "{marker}\n`{label}` is quarantined (Bazel tag `quarantine`), so no merge waits on it, but it had no open issue: this one tracks it.\n\n\
         Nightly quarantine run, {date} ([run]({run_url})): {words}.\n\n\
         **What to do** ([flaky tests](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/docs/engineering/flaky-tests.md)): \
         find the cause and fix the test, or delete it, by **{deadline}**; the fix removes the `quarantine` tag. \
         Each nightly run adds its result below.\n\n\
         Filed by `//tools/ci:flaky_record nightly`.\n",
        marker = nightly_marker(run_id),
        label = o.label,
        words = in_words(o),
    )
}

/// `flaky_record nightly`: post each quarantined test's result from the
/// nightly `bazel test --config=quarantine //...` log ($LOG) on the test's
/// "Flaky test:" issue, opening one when there is none. Exits 1 when the log
/// holds no result and does not say nothing is quarantined, or a post fails.
pub fn run_nightly() -> i32 {
    let (Some(repo), Some(run_id), Some(log_path)) = (env("REPO"), env("RUN_ID"), env("LOG"))
    else {
        eprintln!("REPO, RUN_ID and LOG must be set");
        return 1;
    };
    let run_url = env("RUN_URL")
        .unwrap_or_else(|| format!("https://github.com/{repo}/actions/runs/{run_id}"));
    let now = env("FLAKY_RECORD_NOW")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        });
    let log = match std::fs::read(&log_path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => {
            eprintln!("cannot read {log_path}: {e}");
            return 1;
        }
    };
    let results = outcomes(&log);
    if results.is_empty() {
        if plain_text(&log).contains("No test targets were found") {
            println!("flaky-record: nothing is quarantined");
            summary("### Quarantined tests\n\nNothing is quarantined.\n");
            return 0;
        }
        eprintln!("flaky-record: the quarantine run's log holds no test result; its build likely failed (see the step above)");
        return 1;
    }
    let date = date_after(now, 0);
    let deadline = date_after(now, 14);
    let mark = nightly_marker(&run_id);
    let mut failed = false;
    let mut report = format!("### Quarantined tests, nightly run {date}\n\n");
    for o in &results {
        let title = issue_title(&o.label);
        let outcome = match open_issue(&repo, &title) {
            Err(e) => Err(e),
            Ok(Some(n)) => match recorded(&repo, n, &mark) {
                Err(e) => Err(e),
                Ok(true) => Ok(format!("already posted on #{n}")),
                Ok(false) => gh(&[
                    "issue",
                    "comment",
                    &n.to_string(),
                    "-R",
                    &repo,
                    "--body",
                    &nightly_comment(o, &run_id, &run_url, &date),
                ])
                .map(|_| format!("posted on #{n}")),
            },
            Ok(None) => gh(&[
                "issue",
                "create",
                "-R",
                &repo,
                "--title",
                &title,
                "--body",
                &nightly_issue_body(o, &run_id, &run_url, &date, &deadline),
            ])
            .map(|url| format!("had no open issue; filed {}", url.trim())),
        };
        match outcome {
            Ok(what) => {
                println!("flaky-record: {}: {}; {what}", o.label, in_words(o));
                report.push_str(&format!("- `{}`: {}; {what}\n", o.label, in_words(o)));
            }
            Err(e) => {
                failed = true;
                eprintln!("flaky-record: {}: could not post its result: {e}", o.label);
                report.push_str(&format!(
                    "- `{}`: {}; NOT posted ({})\n",
                    o.label,
                    in_words(o),
                    e.replace('\n', " ")
                ));
            }
        }
    }
    summary(&report);
    i32::from(failed)
}

/// The whole log without timestamps and terminal escapes.
fn plain_text(log: &str) -> String {
    log.lines().map(plain).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bazels_flaky_lines_from_a_github_log() {
        // As GitHub serves it: a timestamp on each line, Bazel's colours and
        // cursor moves, the summary padded with spaces.
        let log = "2026-12-18T01:08:47.1234567Z \u{1b}[1A\u{1b}[K(01:08:47) \u{1b}[32mINFO: \u{1b}[0m23 processes: 13 remote cache hit.\n\
                   2026-12-18T01:08:47.2000000Z //tools/gitops:prom_query_test                       \u{1b}[35m\u{1b}[1mFLAKY\u{1b}[0m, failed in 1 out of 2 in 0.4s\n\
                   2026-12-18T01:08:47.2100000Z   Stats over 2 runs: max = 0.4s, min = 0.1s\n\
                   2026-12-18T01:08:47.2200000Z //apps/a:b_test                                     \u{1b}[32mPASSED\u{1b}[0m in 1.0s\n\
                   2026-12-18T01:08:47.2300000Z @@rules_x+//pkg:ext_test   FLAKY, failed in 2 out of 3 in 9.0s\n\
                   2026-12-18T01:08:47.2400000Z //tools/gitops:prom_query_test   FLAKY, failed in 1 out of 2 in 0.4s\n";
        assert_eq!(
            flakes(log),
            vec![
                Flake {
                    label: "//tools/gitops:prom_query_test".into(),
                    failed: 1,
                    attempts: 2
                },
                Flake {
                    label: "@@rules_x+//pkg:ext_test".into(),
                    failed: 2,
                    attempts: 3
                },
            ]
        );
    }

    #[test]
    fn other_lines_that_mention_flaky_are_not_flakes() {
        let log = "//a:b   FAILED in 2 out of 2 in 1.0s\n\
                   //a:c   PASSED in 1.0s\n\
                   echo '//a:d   FLAKY, failed in 1 out of 2'\n\
                   //a:e   FLAKY, failed in one out of two\n\
                   //a:f FLAKY\n\
                   INFO: //a:g FLAKY, failed in 1 out of 2 in 1s\n";
        assert!(flakes(log).is_empty(), "{:?}", flakes(log));
        // Without GitHub's prefix (a log read some other way) it still reads.
        assert_eq!(flakes("//x:y FLAKY, failed in 1 out of 2 in 1s").len(), 1);
    }

    #[test]
    fn queue_branches_name_their_pull_request() {
        assert_eq!(
            queue_pr("gh-readonly-queue/main/pr-6819-0f98bfe54a"),
            Some(6819)
        );
        assert_eq!(queue_pr("gh-readonly-queue/release/v2/pr-12-abc"), Some(12));
        assert_eq!(queue_pr("main"), None);
        assert_eq!(queue_pr("gh-readonly-queue/main/pr-x-abc"), None);
    }

    #[test]
    fn deadlines_are_calendar_dates() {
        assert_eq!(date_after(0, 0), "1970-01-01");
        // 2026-12-18T06:00:00Z plus 14 days crosses the year.
        assert_eq!(date_after(1_797_573_600, 14), "2027-01-01");
        // A leap day.
        assert_eq!(date_after(951_782_400, 0), "2000-02-29");
        assert_eq!(date_after(951_782_400, 1), "2000-03-01");
    }

    #[test]
    fn bodies_carry_the_marker_the_label_and_where_it_flaked() {
        let ctx = Context {
            run_id: "42".into(),
            run_url: "https://example/runs/42".into(),
            workflow: "Presubmit".into(),
            pr: Some(7),
        };
        let seen = vec![Seen {
            job: "unit-a".into(),
            job_url: "https://example/jobs/1".into(),
            flake: Flake {
                label: "//a:b".into(),
                failed: 1,
                attempts: 2,
            },
        }];
        let b = issue_body("//a:b", &seen, &ctx, "2027-01-01");
        assert!(b.starts_with("<!-- flaky-record run=42 -->\n"), "{b}");
        assert!(b.contains("`//a:b` failed and then passed"), "{b}");
        assert!(b.contains("- [unit-a](https://example/jobs/1) in [Presubmit run](https://example/runs/42): failed in 1 out of 2\n"), "{b}");
        assert!(b.contains("- Queued pull request: #7\n"), "{b}");
        assert!(b.contains("by **2027-01-01** (14 days)"), "{b}");
        let c = comment_body("//a:b", &seen, &ctx);
        assert!(
            c.starts_with("<!-- flaky-record run=42 -->\n`//a:b` flaked again."),
            "{c}"
        );
        assert!(!c.contains("2027"), "{c}");
        assert_eq!(issue_title("//a:b"), "Flaky test: //a:b");
    }

    #[test]
    fn reads_each_tests_result_from_a_nightly_log() {
        let log = "2026-12-19T06:40:01.0000000Z //a:pass_test                \u{1b}[32mPASSED\u{1b}[0m in 0.4s\n\
                   2026-12-19T06:40:01.1000000Z   Stats over 5 runs: max = 0.4s, min = 0.1s, avg = 0.2s, dev = 0.1s\n\
                   2026-12-19T06:40:01.2000000Z //a:fail_test                \u{1b}[31mFAILED\u{1b}[0m in 2 out of 5 in 3.0s\n\
                   2026-12-19T06:40:01.3000000Z //a:slow_test                TIMEOUT in 5 out of 5 in 300.0s\n\
                   2026-12-19T06:40:01.4000000Z //a:broken_test              NO STATUS\n\
                   2026-12-19T06:40:01.5000000Z //a:nobuild_test             FAILED TO BUILD\n\
                   2026-12-19T06:40:01.6000000Z //a:one_test                 FAILED in 1.0s\n\
                   2026-12-19T06:40:01.7000000Z //a:cached_test     (cached) PASSED in 0.1s\n\
                   2026-12-19T06:40:01.8000000Z Executed 6 out of 7 tests: 1 test passes and 5 fail locally.\n";
        let got: Vec<(String, String)> = outcomes(log)
            .iter()
            .map(|o| (o.label.clone(), in_words(o)))
            .collect();
        let want: Vec<(String, String)> = [
            ("//a:pass_test", "passed all 5 runs"),
            ("//a:fail_test", "failed 2 of 5 runs"),
            ("//a:slow_test", "timed out in 5 of 5 runs"),
            (
                "//a:broken_test",
                "did not run (NO STATUS: the build stopped before it)",
            ),
            ("//a:nobuild_test", "failed to build"),
            ("//a:one_test", "failed"),
            ("//a:cached_test", "passed"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn nightly_texts_carry_their_marker_and_result() {
        let o = Outcome {
            label: "//a:b".into(),
            status: "FAILED".into(),
            failed: Some(2),
            runs: Some(5),
        };
        let c = nightly_comment(&o, "77", "https://example/runs/77", "2026-12-19");
        assert_eq!(
            c,
            "<!-- flaky-record nightly=77 -->\nNightly quarantine run, 2026-12-19 ([run](https://example/runs/77)): `//a:b` failed 2 of 5 runs.\n"
        );
        let b = nightly_issue_body(
            &o,
            "77",
            "https://example/runs/77",
            "2026-12-19",
            "2027-01-02",
        );
        assert!(
            b.starts_with("<!-- flaky-record nightly=77 -->\n`//a:b` is quarantined"),
            "{b}"
        );
        assert!(b.contains("by **2027-01-02**"), "{b}");
        assert_ne!(nightly_marker("77"), marker("77"));
    }
}
