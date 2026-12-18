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

//! queue-runner-watch — is the homelab runner pool taking jobs? If not, send the
//! merge queue's jobs back to GitHub-hosted runners until it is.
//!
//! Runs in the queue-runner-watch workflow, which starts a one-step "canary" job
//! on the homelab runners and this tool on a hosted runner. After WAIT seconds
//! the canary must be running or done: a canary still queued means no homelab
//! runner took it (cluster down, power, network, controller), and a failed one
//! means runners start but cannot run a job. Either way the repository variable
//! QUEUE_RUNNER_FALLBACK is set to "on", which every routed workflow reads
//! (spec §4): jobs then run on GitHub-hosted runners. A canary that runs flips
//! it back to "off". The variable only changes when the answer does.
//!
//! Mode 1 (default, no args): runs in the `watch` job alongside `canary`.
//! Mode 2 (`dedup` arg): runs in the `dedup` preflight job before `canary` and
//! `watch` so burst triggers (multiple `merge_group` or `push` commits within
//! DEDUP_WINDOW_SECONDS) skip redundant canaries while preserving full outage
//! detection (skipped/failed/cancelled runs never suppress a new canary).
//!
//! Spec: docs/superpowers/specs/2026-10-19-queue-runners-on-homelab-design.md
//!
//! Env: REPO, RUN_ID (this workflow run), CANARY_JOB (job name, default
//! "canary"), WAIT_SECONDS (default 600), POLL_SECONDS (default 15),
//! EVENT_NAME, DEDUP_WINDOW_SECONDS (default 360), IN_PROGRESS_WINDOW_SECONDS
//! (default 720), NOW_EPOCH (tests), GH_TOKEN, GH_BIN (tests).

use shell_compat::{capture, cat, env, env_or, err, out, status, subst};
use std::process::Command;

const DEFAULT_DEDUP_WINDOW_SECS: u64 = 360;
const DEFAULT_IN_PROGRESS_WINDOW_SECS: u64 = 720;

fn parse_u64_ascii(b: &[u8]) -> Option<u64> {
    std::str::from_utf8(b).ok()?.parse::<u64>().ok()
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Parses a GitHub UTC ISO-8601 timestamp (`YYYY-MM-DDTHH:MM:SSZ`, optional
/// fractional seconds, or `+00:00`) into Unix epoch seconds.
fn parse_iso8601_utc(ts: &[u8]) -> Option<u64> {
    if ts.len() < 20 {
        return None;
    }
    if ts[4] != b'-' || ts[7] != b'-' || ts[10] != b'T' || ts[13] != b':' || ts[16] != b':' {
        return None;
    }
    let y = parse_u64_ascii(&ts[0..4])? as i64;
    let m = parse_u64_ascii(&ts[5..7])? as i64;
    let d = parse_u64_ascii(&ts[8..10])? as i64;
    let hh = parse_u64_ascii(&ts[11..13])? as i64;
    let mm = parse_u64_ascii(&ts[14..16])? as i64;
    let ss = parse_u64_ascii(&ts[17..19])? as i64;
    if !(1970..=9999).contains(&y)
        || !(1..=12).contains(&m)
        || !(1..=31).contains(&d)
        || !(0..=23).contains(&hh)
        || !(0..=59).contains(&mm)
        || !(0..=60).contains(&ss)
    {
        return None;
    }
    let mut rest = &ts[19..];
    if let Some(after_dot) = rest.strip_prefix(b".") {
        let digits = after_dot.iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        rest = &after_dot[digits..];
    }
    if rest != b"Z" && rest != b"+00:00" {
        return None;
    }
    let days = days_from_civil(y, m, d);
    let secs = days * 86400 + hh * 3600 + mm * 60 + ss;
    u64::try_from(secs).ok()
}

fn now_epoch_secs() -> u64 {
    if let Some(v) = env("NOW_EPOCH").filter(|v| !v.is_empty()) {
        if let Some(n) = parse_u64_ascii(&v) {
            return n;
        }
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn emit_dedup_decision(run_canary: bool, reason: &[u8]) -> i32 {
    let val = if run_canary {
        b"true".as_slice()
    } else {
        b"false".as_slice()
    };
    out(&cat(&[
        b"queue-runner-watch: dedup run=",
        val,
        b" (",
        reason,
        b")\n",
    ]));
    if let Some(gh_output) = env("GITHUB_OUTPUT") {
        if !gh_output.is_empty() {
            let _ = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(shell_compat::path(&gh_output))
                .and_then(|mut f| {
                    use std::io::Write;
                    f.write_all(&cat(&[b"run=", val, b"\n"]))
                });
        }
    }
    0
}

/// Queries the status and conclusion of `job` in workflow run `run_id`.
/// Returns `None` if the API call failed, `Some((b"", b""))` if the run has
/// no job named `job` yet, or `Some((status, conclusion))`.
fn query_canary_job_state(
    gh: &[u8],
    repo: &[u8],
    run_id: &[u8],
    job: &[u8],
) -> Option<(Vec<u8>, Vec<u8>)> {
    let jq_expr = cat(&[
        b".jobs[] | select(.name == \"",
        job,
        br#"") | "\(.status)\t\(.conclusion // "")""#,
    ]);
    let r = capture(
        104,
        Command::new(shell_compat::os(gh))
            .arg("api")
            .arg(shell_compat::os(&cat(&[
                b"repos/",
                repo,
                b"/actions/runs/",
                run_id,
                b"/jobs",
            ])))
            .arg("--jq")
            .arg(shell_compat::os(&jq_expr)),
    );
    if !r.ok() {
        return None;
    }
    let text = subst(r.stdout);
    let first = text.split(|&c| c == b'\n').next().unwrap_or(&[]);
    if first.is_empty() {
        return Some((Vec::new(), Vec::new()));
    }
    let mut parts = first.splitn(2, |&c| c == b'\t');
    let st = parts.next().unwrap_or(&[]).to_vec();
    let conc = parts.next().unwrap_or(&[]).to_vec();
    Some((st, conc))
}

fn run_dedup() -> i32 {
    let gh = env_or("GH_BIN", b"gh");
    let repo = match env("REPO") {
        Some(v) if !v.is_empty() => v,
        _ => {
            err(b"REPO is required\n");
            return 2;
        }
    };
    let run_id = match env("RUN_ID") {
        Some(v) if !v.is_empty() => v,
        _ => {
            err(b"RUN_ID is required\n");
            return 2;
        }
    };
    if env("EVENT_NAME").as_deref() == Some(b"workflow_dispatch".as_slice()) {
        return emit_dedup_decision(true, b"workflow_dispatch always runs");
    }

    let job = env_or("CANARY_JOB", b"canary");
    let dedup_window_secs = env("DEDUP_WINDOW_SECONDS")
        .as_deref()
        .and_then(parse_u64_ascii)
        .unwrap_or(DEFAULT_DEDUP_WINDOW_SECS);
    let in_progress_window_secs = env("IN_PROGRESS_WINDOW_SECONDS")
        .as_deref()
        .and_then(parse_u64_ascii)
        .unwrap_or(DEFAULT_IN_PROGRESS_WINDOW_SECS);
    let now = now_epoch_secs();
    let own_id_num = parse_u64_ascii(&run_id);

    let r = capture(
        149,
        Command::new(shell_compat::os(&gh))
            .arg("api")
            .arg(shell_compat::os(&cat(&[
                b"repos/",
                &repo,
                b"/actions/workflows/queue-runner-watch.yaml/runs?per_page=30",
            ])))
            .arg("--jq")
            .arg(
                r#".workflow_runs[] | "\(.id)\t\(.status)\t\(.conclusion // "")\t\(.created_at)\t\(.updated_at)""#,
            ),
    );
    if !r.ok() {
        return emit_dedup_decision(true, b"failed to list workflow runs; running canary");
    }

    let text = subst(r.stdout);
    for line in text.split(|&c| c == b'\n') {
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&[u8]> = line.splitn(5, |&c| c == b'\t').collect();
        if fields.len() < 5 {
            continue;
        }
        let cand_id = fields[0];
        let st = fields[1];
        let conc = fields[2];
        let created_at = fields[3];
        let updated_at = fields[4];

        if cand_id == run_id.as_slice() {
            continue;
        }
        let Some(created_ts) = parse_iso8601_utc(created_at) else {
            continue;
        };
        let updated_ts = parse_iso8601_utc(updated_at).unwrap_or(created_ts);
        let age_created = now.saturating_sub(created_ts);
        let age_updated = now.saturating_sub(updated_ts);

        if st == b"completed" {
            // Failed or cancelled runs never prove health, so they never suppress a canary.
            if conc != b"success" || age_updated > dedup_window_secs {
                continue;
            }
            // A run that was itself skipped by dedup finishes `completed/success` with
            // `canary` skipped; ignore it so skipped runs cannot chain indefinitely.
            if let Some((j_st, j_conc)) = query_canary_job_state(&gh, &repo, cand_id, &job) {
                if j_st == b"completed" && j_conc == b"success" {
                    let age_str = age_updated.to_string();
                    return emit_dedup_decision(
                        false,
                        &cat(&[
                            b"recent canary run ",
                            cand_id,
                            b" succeeded ",
                            age_str.as_bytes(),
                            b"s ago",
                        ]),
                    );
                }
            }
        } else if matches!(st, b"in_progress" | b"queued" | b"waiting" | b"pending") {
            if age_created > in_progress_window_secs {
                continue;
            }
            let Some((j_st, j_conc)) = query_canary_job_state(&gh, &repo, cand_id, &job) else {
                continue;
            };
            if j_st == b"queued"
                || j_st == b"in_progress"
                || j_st == b"waiting"
                || (j_st == b"completed" && j_conc == b"success")
            {
                return emit_dedup_decision(
                    false,
                    &cat(&[b"active canary run ", cand_id, b" has canary ", &j_st]),
                );
            }
            if j_st == b"completed" {
                continue;
            }
            // No canary job yet: the candidate is still in `dedup` or queued before it.
            // Tie-break by numeric run id so simultaneous burst runs yield to the oldest
            // run instead of both skipping or both running.
            let cand_id_num = parse_u64_ascii(cand_id);
            if age_created <= dedup_window_secs
                && matches!((cand_id_num, own_id_num), (Some(c), Some(o)) if c < o)
            {
                return emit_dedup_decision(
                    false,
                    &cat(&[b"earlier run ", cand_id, b" is already in flight"]),
                );
            }
        }
    }

    emit_dedup_decision(true, b"no recent or active canary within window")
}

/// Cancel any `in_progress` or `queued` `merge_group` workflow runs whose
/// `gh-readonly-queue/main/...` branch ref has already been deleted on GitHub
/// (because the queue entry merged or was evicted). Without this, evicted
/// queue runs remain queued/running on self-hosted `vitruvian-queue` runners
/// and starve subsequent merge-queue and canary jobs.
fn cancel_orphaned_merge_group_runs(gh: &[u8], repo: &[u8], own_run_id: &[u8]) {
    let mut candidates: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for st in [b"in_progress".as_slice(), b"queued".as_slice()] {
        let r = capture(
            42,
            Command::new(shell_compat::os(gh))
                .arg("api")
                .arg(shell_compat::os(&cat(&[
                    b"repos/",
                    repo,
                    b"/actions/runs?event=merge_group&status=",
                    st,
                    b"&per_page=100",
                ])))
                .arg("--jq")
                .arg(r#".workflow_runs[] | "\(.id) \(.head_branch // "")""#),
        );
        if !r.ok() {
            return;
        }
        let text = subst(r.stdout);
        for line in text.split(|&c| c == b'\n') {
            if line.is_empty() {
                continue;
            }
            if let Some(sp) = line.iter().position(|&c| c == b' ') {
                let id = &line[..sp];
                let branch = &line[sp + 1..];
                if id != own_run_id && branch.starts_with(b"gh-readonly-queue/main/") {
                    candidates.push((id.to_vec(), branch.to_vec()));
                }
            }
        }
    }
    if candidates.is_empty() {
        return;
    }

    let refs_r = capture(
        45,
        Command::new(shell_compat::os(gh))
            .arg("api")
            .arg(shell_compat::os(&cat(&[
                b"repos/",
                repo,
                b"/git/matching-refs/heads/gh-readonly-queue/main/",
            ])))
            .arg("--jq")
            .arg(".[].ref"),
    );
    if !refs_r.ok() {
        return;
    }
    let refs_text = subst(refs_r.stdout);
    let live_refs: Vec<&[u8]> = refs_text
        .split(|&c| c == b'\n')
        .filter(|l| !l.is_empty())
        .collect();

    for (id, branch) in candidates {
        let full_ref = cat(&[b"refs/heads/", &branch]);
        if !live_refs.iter().any(|&r| r == full_ref.as_slice()) {
            let _ = status(
                47,
                Command::new(shell_compat::os(gh))
                    .arg("api")
                    .arg("-X")
                    .arg("POST")
                    .arg(shell_compat::os(&cat(&[
                        b"repos/",
                        repo,
                        b"/actions/runs/",
                        &id,
                        b"/cancel",
                    ])))
                    .stdout(std::process::Stdio::null()),
                true,
            );
            out(&cat(&[
                b"queue-runner-watch: cancelled orphaned merge_group run ",
                &id,
                b" (",
                &branch,
                b")\n",
            ]));
        }
    }
}

/// Returns true if any other `merge_group` workflow run on a live
/// `gh-readonly-queue/main/...` ref is currently `in_progress` (and cancels any
/// newly-orphaned `in_progress` runs whose queue ref disappeared while the
/// watcher was waiting). When `QUEUE_RUNNER_FALLBACK` is not `"on"`, a live
/// `in_progress` `merge_group` run proves the homelab runner pool is actively
/// executing the merge-queue batch rather than dead, so a canary still queued
/// behind the batch must not flip `QUEUE_RUNNER_FALLBACK` to `"on"`.
fn has_live_in_progress_merge_group_run(gh: &[u8], repo: &[u8], own_run_id: &[u8]) -> bool {
    let r = capture(
        52,
        Command::new(shell_compat::os(gh))
            .arg("api")
            .arg(shell_compat::os(&cat(&[
                b"repos/",
                repo,
                b"/actions/runs?event=merge_group&status=in_progress&per_page=100",
            ])))
            .arg("--jq")
            .arg(r#".workflow_runs[] | "\(.id) \(.head_branch // "")""#),
    );
    if !r.ok() {
        return false;
    }
    let text = subst(r.stdout);
    let mut candidates: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for line in text.split(|&c| c == b'\n') {
        if line.is_empty() {
            continue;
        }
        if let Some(sp) = line.iter().position(|&c| c == b' ') {
            let id = &line[..sp];
            let branch = &line[sp + 1..];
            if id != own_run_id && branch.starts_with(b"gh-readonly-queue/main/") {
                candidates.push((id.to_vec(), branch.to_vec()));
            }
        }
    }
    if candidates.is_empty() {
        return false;
    }

    let refs_r = capture(
        55,
        Command::new(shell_compat::os(gh))
            .arg("api")
            .arg(shell_compat::os(&cat(&[
                b"repos/",
                repo,
                b"/git/matching-refs/heads/gh-readonly-queue/main/",
            ])))
            .arg("--jq")
            .arg(".[].ref"),
    );
    if !refs_r.ok() {
        return false;
    }
    let refs_text = subst(refs_r.stdout);
    let live_refs: Vec<&[u8]> = refs_text
        .split(|&c| c == b'\n')
        .filter(|l| !l.is_empty())
        .collect();

    let mut any_live = false;
    for (id, branch) in candidates {
        let full_ref = cat(&[b"refs/heads/", &branch]);
        if live_refs.iter().any(|&r| r == full_ref.as_slice()) {
            any_live = true;
        } else {
            let _ = status(
                57,
                Command::new(shell_compat::os(gh))
                    .arg("api")
                    .arg("-X")
                    .arg("POST")
                    .arg(shell_compat::os(&cat(&[
                        b"repos/",
                        repo,
                        b"/actions/runs/",
                        &id,
                        b"/cancel",
                    ])))
                    .stdout(std::process::Stdio::null()),
                true,
            );
            out(&cat(&[
                b"queue-runner-watch: cancelled orphaned merge_group run ",
                &id,
                b" (",
                &branch,
                b")\n",
            ]));
        }
    }
    any_live
}

pub fn run(args: &[Vec<u8>]) -> i32 {
    if args.first().map(|a| a.as_slice()) == Some(b"dedup") {
        return run_dedup();
    }
    let gh = env_or("GH_BIN", b"gh");
    let repo = match env("REPO") {
        Some(v) if !v.is_empty() => v,
        _ => {
            err(b"REPO is required\n");
            return 2;
        }
    };
    let run_id = match env("RUN_ID") {
        Some(v) if !v.is_empty() => v,
        _ => {
            err(b"RUN_ID is required\n");
            return 2;
        }
    };
    let job = env_or("CANARY_JOB", b"canary");
    let wait_s = env_or("WAIT_SECONDS", b"600");
    let poll_s = env_or("POLL_SECONDS", b"15");
    let var_name = b"QUEUE_RUNNER_FALLBACK";

    cancel_orphaned_merge_group_runs(&gh, &repo, &run_id);

    let wait_secs: u64 = std::str::from_utf8(&wait_s)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(600);
    let poll_secs: u64 = std::str::from_utf8(&poll_s)
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(15);

    // Poll canary job state until it starts/completes or WAIT_SECONDS elapses.
    let jq_expr = cat(&[
        b".jobs[] | select(.name == \"",
        &job,
        // jq receives `"\(.status) \(.conclusion // "")"`: inside a `\( )`
        // interpolation the inner quotes stay bare. `\"` there is a jq syntax
        // error, gh prints nothing and the watcher sees no canary job.
        br#"") | "\(.status) \(.conclusion // "")""#,
    ]);
    let mut elapsed: u64 = 0;
    let state = loop {
        let step = poll_secs.min(wait_secs.saturating_sub(elapsed));
        if step > 0 {
            std::thread::sleep(std::time::Duration::from_secs(step));
            elapsed += step;
        }
        let r = capture(
            48,
            Command::new(shell_compat::os(&gh))
                .arg("api")
                .arg(shell_compat::os(&cat(&[
                    b"repos/",
                    &repo,
                    b"/actions/runs/",
                    &run_id,
                    b"/jobs",
                ])))
                .arg("--jq")
                .arg(shell_compat::os(&jq_expr)),
        );
        let s = subst(r.stdout);
        let space = s.iter().position(|&c| c == b' ').unwrap_or(s.len());
        let st = &s[..space];
        if st == b"in_progress" || st == b"completed" || elapsed >= wait_secs {
            break s;
        }
    };
    if state.is_empty() {
        err(&cat(&[
            b"queue-runner-watch: no job named '",
            &job,
            b"' in run ",
            &run_id,
            b"\n",
        ]));
        return 1;
    }

    let space = state.iter().position(|&c| c == b' ').unwrap_or(state.len());
    let status_val = &state[..space];
    let conclusion = if space < state.len() {
        &state[space + 1..]
    } else {
        &[][..]
    };

    // Read current variable
    let current_r = capture(
        66,
        Command::new(shell_compat::os(&gh))
            .arg("api")
            .arg(shell_compat::os(&cat(&[
                b"repos/",
                &repo,
                b"/actions/variables/",
                var_name,
            ])))
            .arg("--jq")
            .arg(".value"),
    );
    let current = if current_r.ok() {
        let v = subst(current_r.stdout);
        if v == b"on" || v == b"off" {
            v
        } else {
            b"missing".to_vec()
        }
    } else {
        b"missing".to_vec()
    };

    let (want, why);
    if status_val == b"in_progress" || (status_val == b"completed" && conclusion == b"success") {
        want = b"off".as_slice();
        let mut msg = cat(&[b"the canary ", status_val]);
        if !conclusion.is_empty() {
            msg.extend_from_slice(b" (");
            msg.extend_from_slice(conclusion);
            msg.extend_from_slice(b")");
        }
        msg.extend_from_slice(b": homelab runners are taking jobs");
        why = msg;
    } else if status_val != b"completed"
        && current != b"on"
        && has_live_in_progress_merge_group_run(&gh, &repo, &run_id)
    {
        want = b"off".as_slice();
        let mut msg = cat(&[b"the canary is '", status_val]);
        if !conclusion.is_empty() {
            msg.extend_from_slice(b" / ");
            msg.extend_from_slice(conclusion);
        }
        msg.extend_from_slice(b"' after ");
        msg.extend_from_slice(&wait_s);
        msg.extend_from_slice(b"s, but merge_group runs are in_progress: homelab runners are busy");
        why = msg;
    } else {
        want = b"on".as_slice();
        let mut msg = cat(&[b"the canary is '", status_val]);
        if !conclusion.is_empty() {
            msg.extend_from_slice(b" / ");
            msg.extend_from_slice(conclusion);
        }
        msg.extend_from_slice(b"' after ");
        msg.extend_from_slice(&wait_s);
        msg.extend_from_slice(b"s: homelab runners are not taking jobs");
        why = msg;
    }

    out(&cat(&[
        b"queue-runner-watch: ",
        &why,
        b"; ",
        var_name,
        b" is '",
        &current,
        b"', want '",
        want,
        b"'\n",
    ]));

    if current != want {
        if current == b"missing" {
            let _ = status(
                75,
                Command::new(shell_compat::os(&gh))
                    .arg("api")
                    .arg("-X")
                    .arg("POST")
                    .arg(shell_compat::os(&cat(&[
                        b"repos/",
                        &repo,
                        b"/actions/variables",
                    ])))
                    .arg("-f")
                    .arg(shell_compat::os(&cat(&[b"name=", var_name])))
                    .arg("-f")
                    .arg(shell_compat::os(&cat(&[b"value=", want])))
                    .stdout(std::process::Stdio::null()),
                false,
            );
        } else {
            let _ = status(
                77,
                Command::new(shell_compat::os(&gh))
                    .arg("api")
                    .arg("-X")
                    .arg("PATCH")
                    .arg(shell_compat::os(&cat(&[
                        b"repos/",
                        &repo,
                        b"/actions/variables/",
                        var_name,
                    ])))
                    .arg("-f")
                    .arg(shell_compat::os(&cat(&[b"value=", want])))
                    .stdout(std::process::Stdio::null()),
                false,
            );
        }
        if want == b"on" {
            out(&cat(&[
                b"::warning::queue jobs fall back to GitHub-hosted runners: ",
                &why,
                b"\n",
            ]));
        } else {
            out(b"queue jobs return to the homelab runners\n");
        }
    }

    // Cancel a queued canary nobody picked up
    if want == b"on" && status_val != b"completed" && status_val != b"in_progress" {
        let _ = status(
            89,
            Command::new(shell_compat::os(&gh))
                .arg("api")
                .arg("-X")
                .arg("POST")
                .arg(shell_compat::os(&cat(&[
                    b"repos/",
                    &repo,
                    b"/actions/runs/",
                    &run_id,
                    b"/cancel",
                ])))
                .stdout(std::process::Stdio::null()),
            true,
        );
    }

    0
}
