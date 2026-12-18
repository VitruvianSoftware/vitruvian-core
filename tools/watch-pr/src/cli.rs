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

//! watch-pr.sh's `main`, phase for phase: resolve the PR, watch its checks,
//! watch it merge, then watch main's post-merge runs through
//! pipeline-status.

use crate::arith::{self, Vars};
use crate::checks::parse_checks_json;
use crate::post_merge::{
    self, judge, Decision, ToolErrors, EXIT_TIMEOUT, POST_MERGE_GRACE, TOOL_ERROR_RETRIES,
};
use crate::queue::{self, Verdict};
use crate::sh::{
    self, capture, capture_merged, capture_or_echo, die, env_or, info, job_id, now, ok, on_path,
    prefix, read_fields, run_ids, test_cmp, warn,
};
use std::collections::HashMap;

pub const USAGE: &str = "watch-pr — Autonomous PR CI check, merge queue, and post-merge watchdog.

Usage:
  bazel run //tools/watch-pr -- <pr-number|branch|sha> [options]

Arguments:
  <pr-number>         Pull request number (e.g. 2857 or #2857)
  <branch>            Branch name associated with an open or merged PR
  <sha>               Commit SHA associated with a PR

Options:
  --timeout <sec>     Max duration in seconds before giving up (default: 2700)
  --interval <sec>    Seconds between polling status queries (default: 15)
  --skip-post-merge   Exit once merged on main without waiting for post-merge pipeline
  --help, -h          Print this help message

Exit codes:
  0: Success (all checks passed, merged, post-merge green)
  1: Check or workflow failure (diagnostic logs printed)
  2: Timeout reached
  3: Invalid argument or configuration error
  4: Could not build or run pipeline-status (CI state unknown, not a failure)
";

const PIPELINE_SCRIPT: &str = "tools/pipeline-status/pipeline-status.sh";

/// The script's shell variables that `$(( ))` and `eval` can see.
struct Shell {
    vars: HashMap<String, String>,
}

impl Shell {
    fn var(&self, name: &str) -> String {
        self.vars.get(name).cloned().unwrap_or_default()
    }

    fn set(&mut self, name: &str, value: &str) {
        self.vars.insert(name.to_string(), value.to_string());
    }
}

impl Vars for Shell {
    fn get(&self, name: &str) -> Option<String> {
        self.vars
            .get(name)
            .cloned()
            .or_else(|| std::env::var(name).ok())
    }
}

/// Split one line of shell into words, honouring '...', "..." and \.
fn shell_words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '#' if !in_word => break,
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(ch) => word.push(ch),
                        None => return None,
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(ch @ ('$' | '`' | '"' | '\\')) => word.push(ch),
                            Some(ch) => {
                                word.push('\\');
                                word.push(ch);
                            }
                            None => return None,
                        },
                        Some('$') | Some('`') => return None,
                        Some(ch) => word.push(ch),
                        None => return None,
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(ch) = chars.next() {
                    word.push(ch);
                }
            }
            '$' | '`' | ';' | '&' | '|' | '<' | '>' | '(' | ')' => return None,
            ch => {
                in_word = true;
                word.push(ch);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    Some(words)
}

fn is_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `eval "$(bazel run //tools/agent-app -- env <agent>)"`: agent-app prints
/// `export NAME=value` lines, which this applies. Lines that are anything
/// else are not run (this is not a shell).
fn apply_exports(text: &str, shell: &mut Shell) {
    for a in parse_exports(text, &|name| std::env::var_os(name).is_some()) {
        if a.to_env {
            std::env::set_var(&a.name, &a.value);
        }
        shell.set(&a.name, &a.value);
    }
}

/// One `NAME=value` that [`apply_exports`] carries out.
#[derive(Debug, PartialEq)]
struct Assignment {
    name: String,
    value: String,
    /// Whether the process environment changes too: bash updates the
    /// environment for `export`, and for a variable that is already in it.
    to_env: bool,
}

/// What [`apply_exports`] does with `text`, worked out without changing
/// anything. `in_env` says whether a variable is already in the process
/// environment; tests pass their own, because Rust runs a crate's tests as
/// threads of one process and real environment changes would reach every
/// other test running at the same time.
fn parse_exports(text: &str, in_env: &dyn Fn(&str) -> bool) -> Vec<Assignment> {
    let mut done = Vec::new();
    // Names this text has already put in the environment.
    let mut exported: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some(words) = shell_words(line) else {
            continue;
        };
        let (export, assignments) = match words.first().map(String::as_str) {
            Some("export") => (true, &words[1..]),
            _ => (false, &words[..]),
        };
        if assignments.is_empty() {
            continue;
        }
        let parsed: Option<Vec<(String, String)>> = assignments
            .iter()
            .map(|w| {
                let (name, value) = w.split_once('=')?;
                is_name(name).then(|| (name.to_string(), value.to_string()))
            })
            .collect();
        let Some(parsed) = parsed else { continue };
        for (name, value) in parsed {
            let to_env = export || in_env(&name) || exported.contains(&name);
            if to_env && !exported.contains(&name) {
                exported.push(name.clone());
            }
            done.push(Assignment {
                name,
                value,
                to_env,
            });
        }
    }
    done
}

fn last_squash_on_main(pr: &str) -> String {
    let log = capture(
        "git",
        &[
            "log",
            "--fixed-strings",
            "--grep",
            &format!("(#{pr})"),
            "--format=%H%x09%s",
            "origin/main",
        ],
    )
    .out;
    squash_commit_in_log(&log, pr)
}

/// Picks PR #`pr`'s squash commit out of `git log --format=%H%x09%s` lines,
/// newest first. GitHub ends a squash commit's subject with " (#N)", so only a
/// subject ending that way counts: `--grep` also matches the body, and a later
/// commit that merely mentions "(#N)" there is not #N's merge.
fn squash_commit_in_log(log: &str, pr: &str) -> String {
    let suffix = format!(" (#{pr})");
    log.lines()
        .filter_map(|line| line.split_once('\t'))
        .find(|(_, subject)| subject.trim_end().ends_with(&suffix))
        .map(|(sha, _)| sha.to_string())
        .unwrap_or_default()
}

fn fetch_main() {
    sh::run_quiet("git", &["fetch", "origin", "main", "-q"]);
}

/// `$(echo "$json" | grep -o '"key":"[^"]*"' | cut -d'"' -f4 || true)`.
fn field(json: &str, key: &str) -> String {
    sh::subst_text(sh::json_field_values(json, key).0.join("\n").as_bytes())
}

fn pr_view(pr: &str, repo: &str) -> String {
    capture(
        "gh",
        &[
            "pr",
            "view",
            pr,
            "--repo",
            repo,
            "--json",
            "state,mergeStateStatus,mergeCommit",
        ],
    )
    .out
}

/// Consecutive unreadable polls of the queue phase before giving up. A
/// failed read is never shown as a state (it once printed "QUEUED", which
/// GitHub has no such value for, for an hour after the PR left the queue).
const MAX_READ_FAILURES: u32 = 5;

/// Re-mint the agent token this long after minting it: they last an hour.
const TOKEN_REFRESH_SECS: i64 = 45 * 60;

/// The PR's queue state from GitHub, or why it could not be read.
fn queue_status(pr: &str, repo: &str) -> Result<queue::Status, String> {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    let got = capture_merged(
        "gh",
        &[
            "api",
            "graphql",
            "-f",
            &format!("query={}", queue::QUERY),
            "-F",
            &format!("owner={owner}"),
            "-F",
            &format!("name={name}"),
            "-F",
            &format!("number={pr}"),
        ],
    );
    if got.status != 0 {
        let first = got.out.lines().next().unwrap_or("").trim();
        return Err(format!("gh api graphql exited {}: {first}", got.status));
    }
    queue::parse(&got.out)
}

/// The token watch-pr minted for itself (as scout), so it can mint a new
/// one before the hour runs out. None when the caller brought its own.
struct MintedToken {
    at: i64,
}

fn mint_token(shell: &mut Shell) -> bool {
    let exports = capture("bazel", &["run", "//tools/agent-app", "--", "env", "scout"]).out;
    apply_exports(&exports, shell);
    !exports.is_empty()
}

/// Re-mint our own token when it is old, or when `force` (a read failed).
fn refresh_token(minted: &mut Option<MintedToken>, shell: &mut Shell, force: bool) {
    let Some(token) = minted.as_mut() else { return };
    let t = now();
    if !force && t - token.at < TOKEN_REFRESH_SECS {
        return;
    }
    if mint_token(shell) {
        info("Minted a fresh GitHub token (agent tokens last an hour).");
        token.at = t;
    } else {
        warn("Could not mint a fresh GitHub token.");
    }
}

/// Run watch-pr with `args` (no program name); the exit status.
pub fn run(script: &str, args: &[String]) -> i32 {
    let mut shell = Shell {
        vars: HashMap::new(),
    };
    shell.set(
        "REPO",
        &env_or("WATCH_PR_REPO", "VitruvianSoftware/vitruvian-core"),
    );
    shell.set("TIMEOUT", &env_or("WATCH_PR_TIMEOUT", "2700"));
    shell.set("INTERVAL", &env_or("WATCH_PR_INTERVAL", "15"));
    shell.set(
        "SKIP_POST_MERGE",
        &env_or("WATCH_PR_SKIP_POST_MERGE", "false"),
    );

    let mut target = String::new();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => {
                sh::out_text(USAGE);
                return 0;
            }
            "--timeout" | "--interval" => {
                let Some(value) = args.get(i + 1) else {
                    let line = if arg == "--timeout" { 128 } else { 132 };
                    sh::err_text(&format!("{script}: line {line}: $2: unbound variable\n"));
                    return 1;
                };
                let name = if arg == "--timeout" {
                    "TIMEOUT"
                } else {
                    "INTERVAL"
                };
                shell.set(name, value);
                i += 2;
            }
            "--skip-post-merge" => {
                shell.set("SKIP_POST_MERGE", "true");
                i += 1;
            }
            _ if arg.starts_with('-') => {
                die(&format!("Unknown option: {arg}"));
                sh::out_text(USAGE);
                return 3;
            }
            _ => {
                if target.is_empty() {
                    target = arg.to_string();
                    i += 1;
                } else {
                    die(&format!("Unexpected extra argument: {arg}"));
                    return 3;
                }
            }
        }
    }

    if target.is_empty() {
        die("Missing target pull request number, branch, or commit SHA.");
        sh::out_text(USAGE);
        return 3;
    }
    shell.set("target", &target);

    let workspace = match std::env::var("BUILD_WORKSPACE_DIRECTORY") {
        Ok(dir) if !dir.is_empty() => dir,
        _ => capture_or_echo("git", &["rev-parse", "--show-toplevel"], "."),
    };
    if !sh::cd(&workspace, script, 162) {
        die("Cannot find a repository workspace to run in.");
        return 3;
    }

    if !on_path("gh") {
        die("gh CLI not found on PATH");
        return 3;
    }

    let mut minted = None;
    if std::env::var("GH_TOKEN")
        .map(|t| t.is_empty())
        .unwrap_or(true)
        && sh::is_file("tools/agent-app/BUILD")
        && on_path("bazel")
    {
        mint_token(&mut shell);
        minted = Some(MintedToken { at: now() });
        target = shell.var("target");
    }

    let repo = shell.var("REPO");
    let mut pr = if let Some(rest) = target.strip_prefix('#') {
        rest.to_string()
    } else if target.bytes().any(|b| !b.is_ascii_digit()) {
        let mut pr = capture(
            "gh",
            &[
                "pr",
                "list",
                "--repo",
                &repo,
                "--head",
                &target,
                "--state",
                "all",
                "--json",
                "number,createdAt",
                "-q",
                "sort_by(.createdAt)|last|.number",
            ],
        )
        .out;
        if pr.is_empty() || pr == "null" {
            pr = capture(
                "gh",
                &[
                    "api",
                    &format!("repos/{repo}/commits/{target}/pulls"),
                    "-q",
                    "sort_by(.created_at)|last|.number",
                ],
            )
            .out;
        }
        pr
    } else {
        target.clone()
    };

    if pr.is_empty() || pr == "null" {
        let on_main = last_squash_on_main(&target);
        if on_main.is_empty() {
            die(&format!(
                "Could not resolve '{target}' to a valid pull request in {repo}."
            ));
            return 3;
        }
        shell.set("commit_on_main", &on_main);
        pr = target.clone();
    }
    shell.set("pr", &pr);

    let timeout = shell.var("TIMEOUT");
    let interval = shell.var("INTERVAL");
    info(&format!(
        "Starting autonomous watchdog for PR #{pr} in {repo} (timeout: {timeout}s, interval: {interval}s)..."
    ));

    let start_time = now();
    shell.set("start_time", &start_time.to_string());
    let deadline = match arith::variable("TIMEOUT", &shell) {
        Ok(t) => start_time.wrapping_add(t),
        Err(e) => {
            sh::err_text(&format!("{script}: line 209: {}\n", e.message));
            return e.status;
        }
    };

    // ── Phase 1: Watch PR CI Checks ──────────────────────────────────────────
    let mut pr_merged = false;
    loop {
        let now = now();
        if now >= deadline {
            die(&format!(
                "Watchdog timed out after {timeout}s waiting for PR #{pr}."
            ));
            return EXIT_TIMEOUT;
        }
        let elapsed = now - start_time;
        refresh_token(&mut minted, &mut shell, false);

        if field(&pr_view(&pr, &repo), "state") == "MERGED" {
            ok(&format!("PR #{pr} has already merged into main!"));
            pr_merged = true;
            break;
        }

        let checks_json = capture(
            "gh",
            &[
                "pr",
                "checks",
                &pr,
                "--repo",
                &repo,
                "--json",
                "name,state,bucket,workflow,link",
            ],
        )
        .out;

        if checks_json.is_empty() || checks_json == "[]" || checks_json == "null" {
            let local_match = last_squash_on_main(&pr);
            if !local_match.is_empty() {
                ok(&format!(
                    "PR #{pr} squashed commit {} already detected on origin/main!",
                    prefix(&local_match, 8)
                ));
                pr_merged = true;
                break;
            }
            warn(&format!(
                "Waiting for PR #{pr} checks to be registered by GitHub Actions... ({elapsed}s elapsed)"
            ));
            sh::sleep(&interval);
            continue;
        }

        let parsed = parse_checks_json(&checks_json);
        sh::err_text(&parsed.stderr);
        let parsed_output = sh::subst_text(parsed.stdout.as_bytes());
        let stats_line = parsed_output.split('\n').next().unwrap_or("");
        let fields = read_fields(stats_line, ':', 4);
        let (p, s, pend, f) = (&fields[0], &fields[1], &fields[2], &fields[3]);

        if test_cmp(f, "-gt", "0", script, 263) {
            die(&format!(
                "Check failure detected on PR #{pr}: {f} failing check(s)!"
            ));
            for line in parsed_output.split('\n') {
                if !line.starts_with("FAILED_ITEM:") {
                    continue;
                }
                let item = read_fields(line, '|', 3);
                let name = item[0].strip_prefix("FAILED_ITEM:").unwrap_or(&item[0]);
                let (workflow, link) = (&item[1], &item[2]);
                die(&format!("  - {name} ({workflow}): {link}"));
                let run_id = run_ids(link);
                let job = job_id(link);
                if !job.is_empty() {
                    // The failed job's own log, from the API: `gh run view`
                    // refuses every log of a run (even a finished job's)
                    // while any other job in it is still running.
                    info(&format!("Fetching failure logs for job {job}:"));
                    // Job logs hold the build's colour codes: gh refuses to
                    // print them without the flag, and they are stripped here.
                    let got = sh::capture_merged(
                        "gh",
                        &[
                            "api",
                            "--allow-escape-sequences",
                            &format!("repos/{repo}/actions/jobs/{job}/logs"),
                        ],
                    );
                    sh::out_text(&sh::failure_lines(&sh::strip_escapes(&got.out), 40));
                } else if !run_id.is_empty() {
                    info(&format!("Fetching failure logs for run {run_id}:"));
                    sh::run_tail(
                        "gh",
                        &["run", "view", &run_id, "--repo", &repo, "--log-failed"],
                        25,
                    );
                }
            }
            return 1;
        }

        if test_cmp(pend, "-eq", "0", script, 279) && test_cmp(p, "-gt", "0", script, 279) {
            ok(&format!(
                "All PR #{pr} checks PASSED ({p} passed, {s} skipped) in {elapsed}s!"
            ));
            break;
        }

        warn(&format!(
            "PR #{pr} checks in progress: {p} passed, {s} skipped, {pend} pending, 0 failed ({elapsed}s elapsed)"
        ));
        sh::sleep(&interval);
    }

    // ── Phase 2: Watch Merge Queue / Squash Merge into main ──────────────────
    if !pr_merged {
        info(&format!(
            "Monitoring merge queue / squash merge for PR #{pr} into main..."
        ));
        let mut read_failures = 0;
        loop {
            let now = now();
            if now >= deadline {
                die(&format!(
                    "Watchdog timed out after {timeout}s waiting for PR #{pr} to merge."
                ));
                return 2;
            }
            let elapsed = now - start_time;

            fetch_main();
            let local_match = last_squash_on_main(&pr);
            if !local_match.is_empty() {
                ok(&format!(
                    "PR #{pr} squashed commit {} detected on origin/main!",
                    prefix(&local_match, 8)
                ));
                break;
            }

            refresh_token(&mut minted, &mut shell, false);
            let status = match queue_status(&pr, &repo) {
                Ok(status) => {
                    read_failures = 0;
                    status
                }
                Err(why) => {
                    read_failures += 1;
                    if read_failures >= MAX_READ_FAILURES {
                        die(&format!(
                            "Could not read PR #{pr}'s merge-queue state from GitHub {read_failures} times in a row; giving up rather than guessing. Last error: {why}"
                        ));
                        return 1;
                    }
                    warn(&format!(
                        "Could not read PR #{pr}'s merge-queue state ({read_failures}/{MAX_READ_FAILURES}): {why}"
                    ));
                    refresh_token(&mut minted, &mut shell, true);
                    sh::sleep(&interval);
                    continue;
                }
            };
            let merge = if status.merge_state.is_empty() {
                "unknown".to_string()
            } else {
                status.merge_state.clone()
            };
            match status.verdict {
                Verdict::Merged => {
                    ok(&format!("PR #{pr} is marked MERGED in GitHub!"));
                    break;
                }
                Verdict::Closed => {
                    die(&format!("PR #{pr} was closed without being merged!"));
                    return 1;
                }
                Verdict::Removed { reason, at } => {
                    die(&format!(
                        "PR #{pr} was removed from the merge queue at {at} (reason: {reason}) and is not queued now. Fix the cause and enqueue it again."
                    ));
                    return 1;
                }
                Verdict::Queued { state, position } => info(&format!(
                    "PR #{pr} is in the merge queue (position {position}, {state}; mergeStateStatus: {merge}). Waiting for squash merge...{} ({elapsed}s elapsed)",
                    queue::wait_hint(position, &state)
                )),
                Verdict::Merging => info(&format!(
                    "PR #{pr} left the merge queue as merged; waiting for GitHub to mark it MERGED... ({elapsed}s elapsed)"
                )),
                Verdict::AutoMergeArmed => info(&format!(
                    "PR #{pr} is not in the merge queue yet; auto-merge is armed (mergeStateStatus: {merge}). Waiting... ({elapsed}s elapsed)"
                )),
                Verdict::NotQueued => warn(&format!(
                    "PR #{pr} is OPEN but not in the merge queue and auto-merge is not armed (mergeStateStatus: {merge}). Waiting for it to be enqueued... ({elapsed}s elapsed)"
                )),
            }
            sh::sleep(&interval);
        }
    }

    // ── Phase 3: Verify Landed & Post-Merge Pipeline Status ──────────────────
    if shell.var("SKIP_POST_MERGE") == "true" {
        ok(&format!(
            "PR #{pr} has merged into main! (Skipping post-merge pipeline check as requested)."
        ));
        return 0;
    }

    let mut squashed = capture(
        "gh",
        &[
            "pr",
            "view",
            &pr,
            "--repo",
            &repo,
            "--json",
            "mergeCommit",
            "-q",
            ".mergeCommit.oid // empty",
        ],
    )
    .out;
    if squashed.is_empty() {
        fetch_main();
        squashed = last_squash_on_main(&pr);
    }
    if squashed.is_empty() {
        die(&format!(
            "Could not resolve squashed commit SHA for PR #{pr}."
        ));
        return 3;
    }
    let short = prefix(&squashed, 8);

    ok(&format!(
        "PR #{pr} resolved to squashed commit {short} on main."
    ));
    info(&format!(
        "Monitoring post-merge push workflows on main for commit {short}..."
    ));

    let post_merge_start = now();
    let mut said_batched = false;
    // One forced re-mint per run of failed reads: a failure a new token does
    // not fix (a permissions error, an outage) must not re-mint every poll.
    let mut reminted_for_failure = false;
    let mut tool_errors = ToolErrors::default();
    loop {
        let now = now();
        if now >= deadline {
            die(&format!(
                "Watchdog timed out after {timeout}s waiting for post-merge pipeline on commit {short}."
            ));
            return EXIT_TIMEOUT;
        }
        let elapsed = now - start_time;
        // pipeline-status reads GitHub with our token, so it must stay fresh
        // here too: on 2026-11-16 it expired an hour into this phase and every
        // later poll failed (PR #4953 sat "waiting" for four hours).
        refresh_token(&mut minted, &mut shell, false);

        // Like the script: the checkout's own pipeline-status.sh when there is
        // one, else `bazel run //tools/pipeline-status` (now the Rust port).
        let status = if sh::is_file(PIPELINE_SCRIPT) {
            capture_merged("bash", &[PIPELINE_SCRIPT, &squashed])
        } else if on_path("bazel") {
            capture_merged(
                "bazel",
                &["run", "//tools/pipeline-status", "--", &squashed],
            )
        } else {
            warn("Neither pipeline-status.sh nor bazel available; skipping post-merge pipeline check.");
            return 0;
        };

        let post_elapsed = now - post_merge_start;
        let report = post_merge::read_report(&status.out);
        // A batched merge is judged by the tip of the push that landed it;
        // say so once, so the verdict is not read as the commit's own runs.
        if let Some(note) = &report.batched {
            if !said_batched {
                info(note);
                said_batched = true;
            }
        }
        if report.no_verdict.is_none() {
            reminted_for_failure = false;
        }
        let decision = judge(status.status, post_elapsed, &report);
        match decision {
            Decision::Green => {
                ok(&format!(
                    "All post-merge push workflows for commit {short} are GREEN!"
                ));
                for line in status.out.split('\n') {
                    if line.contains('✓') || line.contains("passed") {
                        sh::out_text(&format!("{line}\n"));
                    }
                }
                ok(&format!(
                    "PR #{pr} successfully watched from submission to green post-merge pipeline on main! (Total time: {elapsed}s)"
                ));
            }
            Decision::Failed => {
                die(&format!(
                    "Post-merge pipeline FAILED on main for commit {short}!"
                ));
                sh::err_text(&format!("{}\n", status.out));
            }
            Decision::InProgress => {
                warn(&format!(
                    "Post-merge push workflows are currently IN PROGRESS / QUEUED... ({elapsed}s elapsed)"
                ));
                sh::sleep(&interval);
            }
            Decision::AwaitRegistration | Decision::NoRunsStillWaiting
                if report.no_verdict.is_some() =>
            {
                // No verdict is not "no runs": say why. A failed GitHub read
                // is most often our token expiring, so re-mint it now.
                let why = report.no_verdict.as_deref().unwrap_or_default();
                warn(&format!(
                    "No verdict yet for {short}: {why} ({post_elapsed}s since landing, {elapsed}s elapsed)"
                ));
                if report.read_failed && !reminted_for_failure {
                    refresh_token(&mut minted, &mut shell, true);
                    reminted_for_failure = true;
                } else if !report.read_failed {
                    reminted_for_failure = false;
                }
                sh::sleep(&interval);
            }
            Decision::AwaitRegistration => {
                info(&format!(
                    "Waiting for GitHub Actions to register push workflows for {short}... ({post_elapsed}s/{POST_MERGE_GRACE}s grace period)"
                ));
                sh::sleep(&interval);
            }
            Decision::NoRunsStillWaiting => {
                // Never green on zero runs: a push to main always starts
                // workflows, so none after the grace period means they have
                // not registered (or the API is lagging). Keep waiting; the
                // deadline above ends the loop with a timeout, not a pass.
                warn(&format!(
                    "No push workflow runs registered for {short} after {post_elapsed}s; still waiting ({elapsed}s elapsed)..."
                ));
                sh::sleep(&interval);
            }
            Decision::ToolError => {
                // Bazel's exit code, not pipeline-status': say nothing about CI.
                let why = report.tool_failure.as_deref().unwrap_or_default();
                warn(&format!(
                    "Could not run //tools/pipeline-status (attempt {}/{TOOL_ERROR_RETRIES}): {why}",
                    tool_errors.consecutive + 1
                ));
                if tool_errors.consecutive + 1 < TOOL_ERROR_RETRIES {
                    sh::sleep(&interval);
                }
            }
            Decision::Unexpected(rc) => {
                warn(&format!(
                    "Unexpected pipeline-status return code ({rc}; attempt {}/{TOOL_ERROR_RETRIES}). Retrying in {interval}s...",
                    tool_errors.consecutive + 1
                ));
                if tool_errors.consecutive + 1 < TOOL_ERROR_RETRIES {
                    sh::sleep(&interval);
                }
            }
        }
        // The exit code comes from the decision alone: only Green is 0, Failed
        // is 1, and every waiting state keeps polling.
        if let Some(code) = decision.exit_code() {
            return code;
        }
        if let Some(code) = tool_errors.record(&decision) {
            die(&format!(
                "Could not build or run //tools/pipeline-status {TOOL_ERROR_RETRIES} times in a row, so the post-merge state of {short} is UNKNOWN (this is not a CI failure). Fix the local Bazel setup (e.g. `bazel fetch --force --repo=@@<repo>` for a missing external repo), then run `bazel run //tools/pipeline-status -- {short}`."
            ));
            sh::err_text(&format!("{}\n", status.out));
            return code;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WATCH_PR_SH_HEADER: &str = r#"#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
#
# SPDX-License-Identifier: MIT
#
# watch-pr — Autonomous, robust monitoring of GitHub Actions CI checks,
# merge queue ingestion, squash landing, and post-merge pipeline health.
#
# Usage:
#   bazel run //tools/watch-pr -- <pr-number|branch|sha> [options]
#
# Options:
#   --timeout <sec>      Max time to wait before timing out (default: 2700 / 45m).
#   --interval <sec>     Polling interval between checks (default: 15).
#   --skip-post-merge    Exit immediately after landing on main, skipping post-merge pipeline.
#   --help, -h           Show this help message.
#
# Exit codes:
#   0: Successfully verified: PR checks passed, landed on main, and post-merge workflows green.
#   1: Failure detected in CI checks, merge queue, or post-merge workflows (diagnostics printed).
#   2: Timeout reached.
#   3: Invalid argument or configuration error.
#   4: Could not build or run pipeline-status (CI state unknown, not a failure).
set -uo pipefail

REPO="${WATCH_PR_REPO:-VitruvianSoftware/vitruvian-core}"
TIMEOUT="${WATCH_PR_TIMEOUT:-2700}"
INTERVAL="${WATCH_PR_INTERVAL:-15}"
SKIP_POST_MERGE="${WATCH_PR_SKIP_POST_MERGE:-false}"

info() { printf '\033[36m[%s] →\033[0m %s\n' "$(date +%H:%M:%S)" "$*"; }
ok()   { printf '\033[32m[%s] ✓\033[0m %s\n' "$(date +%H:%M:%S)" "$*"; }
warn() { printf '\033[33m[%s] ⏳\033[0m %s\n' "$(date +%H:%M:%S)" "$*"; }
die()  { printf '\033[31m[%s] ✗\033[0m %s\n' "$(date +%H:%M:%S)" "$*" >&2; }

usage() {
  cat <<'EOF'
watch-pr — Autonomous PR CI check, merge queue, and post-merge watchdog.

Usage:
  bazel run //tools/watch-pr -- <pr-number|branch|sha> [options]

Arguments:
  <pr-number>         Pull request number (e.g. 2857 or #2857)
  <branch>            Branch name associated with an open or merged PR
  <sha>               Commit SHA associated with a PR

Options:
  --timeout <sec>     Max duration in seconds before giving up (default: 2700)
  --interval <sec>    Seconds between polling status queries (default: 15)
  --skip-post-merge   Exit once merged on main without waiting for post-merge pipeline
  --help, -h          Print this help message

Exit codes:
  0: Success (all checks passed, merged, post-merge green)
  1: Check or workflow failure (diagnostic logs printed)
  2: Timeout reached
  3: Invalid argument or configuration error
  4: Could not build or run pipeline-status (CI state unknown, not a failure)
EOF
}
"#;

    #[test]
    fn usage_matches_the_script() {
        let start =
            WATCH_PR_SH_HEADER.find("cat <<'EOF'\n").expect("heredoc") + "cat <<'EOF'\n".len();
        let end = WATCH_PR_SH_HEADER[start..].find("\nEOF\n").expect("EOF") + start + 1;
        assert_eq!(&WATCH_PR_SH_HEADER[start..end], USAGE);
    }

    #[test]
    fn agent_app_exports() {
        let set = |name: &str, value: &str, to_env: bool| Assignment {
            name: name.to_string(),
            value: value.to_string(),
            to_env,
        };
        assert_eq!(
            parse_exports(
                "export WATCH_PR_TEST_TOKEN=ghs_abc\nexport WATCH_PR_TEST_NAME='scout[bot]'\nnot a line\n",
                &|_| false,
            ),
            [
                set("WATCH_PR_TEST_TOKEN", "ghs_abc", true),
                set("WATCH_PR_TEST_NAME", "scout[bot]", true),
            ]
        );
        // A plain assignment reaches the environment only for a variable
        // already there, or one an earlier line exported.
        assert_eq!(
            parse_exports("A=1\nB=2\nexport C=3\nC=4\n", &|name| name == "B"),
            [
                set("A", "1", false),
                set("B", "2", true),
                set("C", "3", true),
                set("C", "4", true),
            ]
        );
        assert_eq!(
            shell_words(r#"a "b c" 'd e' f\ g"#).unwrap(),
            ["a", "b c", "d e", "f g"]
        );
        assert!(shell_words("echo $(id)").is_none());
    }

    /// A commit that only mentions "(#N)" in its body is not #N's squash
    /// commit. On 2026-12-18 #6946's body said "(#6945)", and watching #6945
    /// reported it merged while it still sat in the merge queue.
    #[test]
    fn squash_commit_matches_the_subject_suffix_only() {
        // `git log --grep` hits, newest first: #6946 mentions #6945 in its
        // body, so it comes back too, with a subject that ends in its own number.
        let log = "2ca06be6aaaa\tchore(vitruvian-scribe): share dictation (#6946)\n\
                   d3724c5fbbbb\tfeat(vitruvian-pilot): push-to-talk (#6945)\n";
        assert_eq!(squash_commit_in_log(log, "6945"), "d3724c5fbbbb");
        assert_eq!(squash_commit_in_log(log, "6946"), "2ca06be6aaaa");

        // Only the body mentions it: not merged.
        let body_only = "2ca06be6aaaa\tchore(vitruvian-scribe): share dictation (#6946)\n";
        assert_eq!(squash_commit_in_log(body_only, "6945"), "");

        // A longer number that ends in the same digits is a different PR, and
        // a revert that quotes the title is not the merge either.
        let lookalikes = "aaaa\tfix: thing (#16945)\n\
                          bbbb\tRevert \"feat: x (#6945)\"\n\
                          cccc\tfix: (#6945) mentioned mid-subject\n";
        assert_eq!(squash_commit_in_log(lookalikes, "6945"), "");

        // Trailing whitespace on the subject is tolerated; no output is no match.
        assert_eq!(
            squash_commit_in_log("dddd\tfeat: y (#6945)  \n", "6945"),
            "dddd"
        );
        assert_eq!(squash_commit_in_log("", "6945"), "");
    }
}
