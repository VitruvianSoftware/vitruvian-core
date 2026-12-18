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

/// The team that owns `label`: the first `owner:` in the `catalog-info.yaml`
/// nearest above its package, under `root` (the checkout of main the
/// workflows run in). As a line for an issue body.
pub fn owner_line(root: &std::path::Path, label: &str) -> String {
    let pkg = label
        .strip_prefix("//")
        .map(|l| l.split(':').next().unwrap_or(""))
        .unwrap_or("");
    let mut dir = pkg.to_string();
    loop {
        let rel = if dir.is_empty() {
            "catalog-info.yaml".to_string()
        } else {
            format!("{dir}/catalog-info.yaml")
        };
        if let Ok(text) = std::fs::read_to_string(root.join(&rel)) {
            if let Some(owner) = text.lines().find_map(|l| {
                let v = l.trim_start().strip_prefix("owner:")?.trim();
                let v = v.trim_matches(|c| c == '"' || c == '\'');
                (!v.is_empty()).then(|| v.to_string())
            }) {
                return format!(
                    "- Owner: `{owner}` (from `{rel}`); take the issue and assign yourself\n"
                );
            }
        }
        match dir.rfind('/') {
            Some(i) => dir.truncate(i),
            None if !dir.is_empty() => dir.clear(),
            None => break,
        }
    }
    format!("- Owner: no `catalog-info.yaml` above `{pkg}` names one; take the issue and assign yourself\n")
}

/// The body of a new issue for `label`.
pub fn issue_body(
    label: &str,
    seen: &[Seen],
    ctx: &Context,
    deadline: &str,
    owner: &str,
) -> String {
    format!(
        "{marker}\n`{label}` failed and then passed on its retry, on the same code, in a merge-queue run: Bazel marked it FLAKY.\n\n{where_}{owner}\n\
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
                &issue_body(
                    label,
                    seen,
                    &ctx,
                    &deadline,
                    &owner_line(std::path::Path::new("."), label),
                ),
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
    owner: &str,
) -> String {
    format!(
        "{marker}\n`{label}` is quarantined (Bazel tag `quarantine`), so no merge waits on it, but it had no open issue: this one tracks it.\n\n\
         - Nightly quarantine run, {date} ([run]({run_url})): {words}.\n{owner}\n\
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
                &nightly_issue_body(
                    o,
                    &run_id,
                    &run_url,
                    &date,
                    &deadline,
                    &owner_line(std::path::Path::new("."), &o.label),
                ),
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

// --- weekly: the flake rate ---------------------------------------------------

/// The standing issue each weekly report is a comment on.
pub const WEEKLY_TITLE: &str = "Flaky tests: weekly report";

/// What marks a weekly report as posted, by the date it covers to.
pub fn weekly_marker(date: &str) -> String {
    format!("<!-- flaky-record weekly={date} -->")
}

/// Days from 1970-01-01 to (y, m, d) (Howard Hinnant's days_from_civil).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Unix seconds of a GitHub timestamp, "2026-12-18T09:32:07Z".
pub fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let num = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    if s.len() < 19 || s.as_bytes()[4] != b'-' || s.as_bytes()[10] != b'T' {
        return None;
    }
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, se) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    Some(days_from_civil(y, mo as u32, d as u32) * 86_400 + h * 3600 + mi * 60 + se)
}

/// One record the recorder left: a flake from a queue run, or a nightly
/// result of a quarantined test, on the issue of `label`.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub issue: u64,
    pub label: String,
    pub at: i64,
    pub nightly: bool,
}

/// A flaky-test issue as the report needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct FlakyIssue {
    pub number: u64,
    pub label: String,
    pub open: bool,
    pub created: i64,
}

/// What the weekly report says, worked out from the issues and their marks.
#[derive(Debug, PartialEq)]
pub struct Week {
    pub flakes: usize,
    pub flakes_before: usize,
    pub runs: u64,
    pub runs_before: u64,
    /// Tests that flaked this week, most flakes first: (label, issue, count).
    pub flaky_tests: Vec<(String, u64, usize)>,
    /// Issues with a nightly result this week: the quarantined tests.
    pub quarantined: Vec<(String, u64)>,
    /// Open issues older than 14 days.
    pub overdue: Vec<(String, u64)>,
    pub open: usize,
}

/// Flakes per 100 runs, to one decimal; 0 when there were no runs.
pub fn per_100(flakes: usize, runs: u64) -> f64 {
    if runs == 0 {
        0.0
    } else {
        (flakes as f64 * 1000.0 / runs as f64).round() / 10.0
    }
}

/// The week to `now` (and the one before it) from the issues and marks.
pub fn week(now: i64, issues: &[FlakyIssue], marks: &[Mark], runs: u64, runs_before: u64) -> Week {
    let week = 7 * 86_400;
    let this = |t: i64| t > now - week && t <= now;
    let before = |t: i64| t > now - 2 * week && t <= now - week;
    let mut counts: Vec<(String, u64, usize)> = Vec::new();
    let mut quarantined: Vec<(String, u64)> = Vec::new();
    let mut flakes_before = 0;
    for m in marks {
        if m.nightly {
            if this(m.at) && !quarantined.iter().any(|(_, n)| *n == m.issue) {
                quarantined.push((m.label.clone(), m.issue));
            }
        } else if this(m.at) {
            match counts.iter_mut().find(|(_, n, _)| *n == m.issue) {
                Some(c) => c.2 += 1,
                None => counts.push((m.label.clone(), m.issue, 1)),
            }
        } else if before(m.at) {
            flakes_before += 1;
        }
    }
    counts.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    quarantined.sort();
    let mut overdue: Vec<(String, u64)> = issues
        .iter()
        .filter(|i| i.open && i.created <= now - 14 * 86_400)
        .map(|i| (i.label.clone(), i.number))
        .collect();
    overdue.sort();
    Week {
        flakes: counts.iter().map(|c| c.2).sum(),
        flakes_before,
        runs,
        runs_before,
        flaky_tests: counts,
        quarantined,
        overdue,
        open: issues.iter().filter(|i| i.open).count(),
    }
}

/// Whether the report should sound an alarm: the rate rose, or an issue is
/// past its deadline.
pub fn alarming(w: &Week) -> bool {
    per_100(w.flakes, w.runs) > per_100(w.flakes_before, w.runs_before) || !w.overdue.is_empty()
}

/// The weekly comment.
pub fn weekly_comment(w: &Week, date: &str, run_url: &str) -> String {
    let rate = per_100(w.flakes, w.runs);
    let before = per_100(w.flakes_before, w.runs_before);
    let mut s = weekly_marker(date);
    s.push('\n');
    let mut alarms = Vec::new();
    if rate > before {
        alarms.push(format!("rising, up from {before} per 100 the week before"));
    }
    if !w.overdue.is_empty() {
        alarms.push(format!("{} past the 14-day deadline", w.overdue.len()));
    }
    if alarms.is_empty() {
        s.push_str(&format!(
            "## Week to {date}: {} flake(s) in {} merge-queue test runs, {rate} per 100 (the week before: {before})\n\n",
            w.flakes, w.runs
        ));
    } else {
        s.push_str(&format!(
            "## ⚠ Week to {date}: {} flake(s) in {} merge-queue test runs, {rate} per 100: {}\n\n",
            w.flakes,
            w.runs,
            alarms.join("; ")
        ));
    }
    let list = |items: &[(String, u64)]| -> String {
        items
            .iter()
            .map(|(l, n)| format!("`{l}` (#{n})"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if w.flaky_tests.is_empty() {
        s.push_str("- No test flaked in the merge queue this week.\n");
    } else {
        s.push_str(&format!("- Tests that flaked: {}\n", w.flaky_tests.len()));
        for (l, n, c) in w.flaky_tests.iter().take(10) {
            s.push_str(&format!("  - `{l}` (#{n}): {c}\n"));
        }
    }
    s.push_str(&format!(
        "- Quarantined (ran in the nightly quarantine run this week): {}{}\n",
        w.quarantined.len(),
        if w.quarantined.is_empty() {
            String::new()
        } else {
            format!(": {}", list(&w.quarantined))
        }
    ));
    s.push_str(&format!(
        "- Open flaky-test issues: {}; past their 14-day deadline: {}{}\n",
        w.open,
        w.overdue.len(),
        if w.overdue.is_empty() {
            String::new()
        } else {
            format!(": {}", list(&w.overdue))
        }
    ));
    s.push_str(&format!(
        "\nRate: flakes recorded by `//tools/ci:flaky_record` per 100 CI and Presubmit merge-queue runs. [This report's run]({run_url}).\n"
    ));
    s
}

/// The number of `workflow`'s merge-queue runs created in [from, to).
fn queue_runs(repo: &str, workflow: &str, from: i64, to: i64) -> Result<u64, String> {
    let iso = |t: i64| {
        let (y, m, d) = civil(t.div_euclid(86_400));
        let r = t.rem_euclid(86_400);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
            r / 3600,
            r % 3600 / 60,
            r % 60
        )
    };
    let out = gh(&[
        "api",
        &format!(
            "repos/{repo}/actions/workflows/{workflow}/runs?event=merge_group&created={}..{}&per_page=1",
            iso(from),
            iso(to - 1)
        ),
        "--jq",
        ".total_count",
    ])?;
    out.trim()
        .parse()
        .map_err(|_| format!("unexpected run count for {workflow}: {out}"))
}

/// `flaky_record weekly`: post the week's flake rate on the standing
/// "Flaky tests: weekly report" issue (opened if missing). Exits 1 when it
/// cannot read what it counts or cannot post.
pub fn run_weekly() -> i32 {
    let Some(repo) = env("REPO") else {
        eprintln!("REPO must be set");
        return 1;
    };
    let run_url = env("RUN_URL").unwrap_or_default();
    let now = env("FLAKY_RECORD_NOW")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        });
    let date = date_after(now, 0);
    let result = (|| -> Result<String, String> {
        // Every flaky-test issue, open or closed: a closed one may hold this
        // week's flakes.
        let listed = gh(&[
            "issue",
            "list",
            "-R",
            &repo,
            "--state",
            "all",
            "--search",
            "\"Flaky test:\" in:title",
            "--limit",
            "1000",
            "--json",
            "number,title,state,createdAt",
            "--jq",
            r#".[] | "\(.number)\t\(.state)\t\(.createdAt)\t\(.title)""#,
        ])?;
        let mut issues = Vec::new();
        for l in listed.lines() {
            let f: Vec<&str> = l.splitn(4, '\t').collect();
            let [n, state, created, title] = f[..] else {
                continue;
            };
            let Some(label) = title.strip_prefix("Flaky test: ") else {
                continue;
            };
            let (Ok(number), Some(created)) = (n.parse(), parse_time(created)) else {
                continue;
            };
            issues.push(FlakyIssue {
                number,
                label: label.to_string(),
                open: state == "OPEN",
                created,
            });
        }
        // The recorder's marks on them over the last two weeks: the issue
        // body (its first flake) and each comment.
        let since = now - 14 * 86_400;
        let mut marks = Vec::new();
        for i in &issues {
            let mut add = |at: i64, first_line: &str| {
                let nightly = first_line.contains("<!-- flaky-record nightly=");
                if nightly || first_line.contains("<!-- flaky-record run=") {
                    marks.push(Mark {
                        issue: i.number,
                        label: i.label.clone(),
                        at,
                        nightly,
                    });
                }
            };
            if i.created > since {
                let first = gh(&[
                    "api",
                    &format!("repos/{repo}/issues/{}", i.number),
                    "--jq",
                    r#".body // "" | split("\n")[0]"#,
                ])?;
                add(i.created, first.trim());
            }
            let comments = gh(&[
                "api",
                "--paginate",
                &format!("repos/{repo}/issues/{}/comments?per_page=100", i.number),
                "--jq",
                r#".[] | "\(.created_at)\t\(.body | split("\n")[0])""#,
            ])?;
            for c in comments.lines() {
                let Some((at, first)) = c.split_once('\t') else {
                    continue;
                };
                if let Some(at) = parse_time(at).filter(|t| *t > since) {
                    add(at, first);
                }
            }
        }
        let week_s = 7 * 86_400;
        let mut runs = 0;
        let mut runs_before = 0;
        for wf in ["ci.yaml", "presubmit.yaml"] {
            runs += queue_runs(&repo, wf, now - week_s, now)?;
            runs_before += queue_runs(&repo, wf, now - 2 * week_s, now - week_s)?;
        }
        let w = week(now, &issues, &marks, runs, runs_before);
        let body = weekly_comment(&w, &date, &run_url);
        summary(&body);
        // Post it on the standing issue, once per date.
        let mark = weekly_marker(&date);
        match open_issue(&repo, WEEKLY_TITLE)? {
            Some(n) if recorded(&repo, n, &mark)? => Ok(format!("already posted on #{n}")),
            Some(n) => gh(&["issue", "comment", &n.to_string(), "-R", &repo, "--body", &body])
                .map(|_| format!("posted on #{n}{}", if alarming(&w) { " (⚠)" } else { "" })),
            None => gh(&[
                "issue", "create", "-R", &repo, "--title", WEEKLY_TITLE, "--body",
                &format!("Each week `//tools/ci:flaky_record weekly` adds the merge queue's flake rate here (`flaky-weekly.yaml`, docs/engineering/flaky-tests.md). Subscribe to this issue to hear when it rises.\n\n{body}"),
            ])
            .map(|url| format!("opened {}", url.trim())),
        }
    })();
    match result {
        Ok(what) => {
            println!("flaky-record: weekly report for {date}: {what}");
            0
        }
        Err(e) => {
            eprintln!("flaky-record: weekly report for {date} not posted: {e}");
            1
        }
    }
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
        let b = issue_body("//a:b", &seen, &ctx, "2027-01-01", "- Owner: `t`\n");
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
            "- Owner: `t`\n",
        );
        assert!(b.contains("- Owner: `t`\n"), "{b}");
        assert!(
            b.starts_with("<!-- flaky-record nightly=77 -->\n`//a:b` is quarantined"),
            "{b}"
        );
        assert!(b.contains("by **2027-01-02**"), "{b}");
        assert_ne!(nightly_marker("77"), marker("77"));
    }

    #[test]
    fn the_owner_comes_from_the_nearest_catalog_file_above_the_package() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::var_os("TEST_TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let root = base.join(format!(
            "flaky-owner-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let write = |rel: &str, body: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        };
        write(
            "apps/x/catalog-info.yaml",
            "kind: Component\nspec:\n  type: service\n  owner: \"tabula-team\"\n",
        );
        write("catalog-info.yaml", "spec:\n  owner: platform-team\n");
        write("apps/y/catalog-info.yaml", "spec:\n  type: library\n");
        assert_eq!(
            owner_line(&root, "//apps/x/deep/pkg:t_test"),
            "- Owner: `tabula-team` (from `apps/x/catalog-info.yaml`); take the issue and assign yourself\n"
        );
        // A catalog file with no owner is passed over for the next one up.
        assert_eq!(
            owner_line(&root, "//apps/y:t_test"),
            "- Owner: `platform-team` (from `catalog-info.yaml`); take the issue and assign yourself\n"
        );
        std::fs::remove_file(root.join("catalog-info.yaml")).unwrap();
        assert!(owner_line(&root, "//tools/ci:t")
            .starts_with("- Owner: no `catalog-info.yaml` above `tools/ci`"));
        assert!(
            owner_line(&root, "@ext//a:b").starts_with("- Owner: no `catalog-info.yaml` above ``")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn github_times_and_calendar_days_agree() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-12-18T06:00:00Z"), Some(1_797_573_600));
        assert_eq!(parse_time("2000-02-29T00:00:00Z"), Some(951_782_400));
        assert_eq!(parse_time("not a time"), None);
        for days in [-1000, 0, 11_016, 20_805, 30_000] {
            let (y, m, d) = civil(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    fn mark(issue: u64, label: &str, days_ago: i64, nightly: bool) -> Mark {
        Mark {
            issue,
            label: label.into(),
            at: NOW - days_ago * 86_400 + 60,
            nightly,
        }
    }
    const NOW: i64 = 1_797_573_600; // 2026-12-18T06:00:00Z

    #[test]
    fn the_week_counts_flakes_quarantine_and_overdue_issues() {
        let issues = vec![
            FlakyIssue {
                number: 1,
                label: "//a:x".into(),
                open: true,
                created: NOW - 20 * 86_400,
            },
            FlakyIssue {
                number: 2,
                label: "//a:y".into(),
                open: true,
                created: NOW - 3 * 86_400,
            },
            FlakyIssue {
                number: 3,
                label: "//a:z".into(),
                open: false,
                created: NOW - 30 * 86_400,
            },
        ];
        let marks = vec![
            mark(2, "//a:y", 3, false),
            mark(2, "//a:y", 1, false),
            mark(1, "//a:x", 2, false),
            mark(1, "//a:x", 9, false), // the week before
            mark(1, "//a:x", 1, true),  // a nightly result: quarantined
            mark(1, "//a:x", 0, true),
            mark(3, "//a:z", 20, false), // older than two weeks
        ];
        let w = week(NOW, &issues, &marks, 200, 250);
        assert_eq!(w.flakes, 3);
        assert_eq!(w.flakes_before, 1);
        assert_eq!(
            w.flaky_tests,
            vec![("//a:y".into(), 2, 2), ("//a:x".into(), 1, 1)]
        );
        assert_eq!(w.quarantined, vec![("//a:x".into(), 1)]);
        assert_eq!(w.overdue, vec![("//a:x".into(), 1)]);
        assert_eq!(w.open, 2);
        assert_eq!(
            (
                per_100(w.flakes, w.runs),
                per_100(w.flakes_before, w.runs_before)
            ),
            (1.5, 0.4)
        );
        assert!(alarming(&w));
        let c = weekly_comment(&w, "2026-12-18", "https://example/runs/5");
        assert!(c.starts_with("<!-- flaky-record weekly=2026-12-18 -->\n## ⚠ Week to 2026-12-18: 3 flake(s) in 200 merge-queue test runs, 1.5 per 100: rising, up from 0.4 per 100 the week before; 1 past the 14-day deadline\n"), "{c}");
        assert!(c.contains("  - `//a:y` (#2): 2\n"), "{c}");
        assert!(
            c.contains(
                "Quarantined (ran in the nightly quarantine run this week): 1: `//a:x` (#1)"
            ),
            "{c}"
        );
        assert!(
            c.contains("past their 14-day deadline: 1: `//a:x` (#1)"),
            "{c}"
        );
    }

    #[test]
    fn an_overdue_issue_sounds_the_alarm_even_in_a_falling_week() {
        let issues = vec![FlakyIssue {
            number: 4,
            label: "//a:old".into(),
            open: true,
            created: NOW - 15 * 86_400,
        }];
        let w = week(NOW, &issues, &[mark(4, "//a:old", 9, false)], 100, 100);
        assert_eq!((w.flakes, w.flakes_before), (0, 1));
        assert!(alarming(&w));
        let c = weekly_comment(&w, "2026-12-18", "u");
        assert!(
            c.contains("\n## ⚠ Week to 2026-12-18: 0 flake(s) in 100 merge-queue test runs, 0 per 100: 1 past the 14-day deadline\n"),
            "{c}"
        );
        // 13 days old is not past it.
        let fresh = vec![FlakyIssue {
            created: NOW - 13 * 86_400,
            ..issues[0].clone()
        }];
        assert!(!alarming(&week(NOW, &fresh, &[], 100, 100)));
    }

    #[test]
    fn a_quiet_week_sounds_no_alarm() {
        let w = week(NOW, &[], &[mark(1, "//a:x", 9, false)], 100, 100);
        assert_eq!((w.flakes, w.flakes_before), (0, 1));
        assert!(!alarming(&w));
        let c = weekly_comment(&w, "2026-12-18", "u");
        assert!(c.contains("\n## Week to 2026-12-18: 0 flake(s) in 100 merge-queue test runs, 0 per 100 (the week before: 1)\n"), "{c}");
        assert!(
            c.contains("- No test flaked in the merge queue this week.\n"),
            "{c}"
        );
        assert_eq!(per_100(3, 0), 0.0);
    }
}
