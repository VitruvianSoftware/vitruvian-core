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

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::Context;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn indent(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

fn strip(s: &str) -> &str {
    let s = s.trim_start_matches(|c: char| c == ' ' || c == '\t');
    let s = s.trim_end_matches(|c: char| c == ' ' || c == '\t' || c == '\r');
    s
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    if s.len() >= 2 {
        if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
            return &s[1..s.len() - 1];
        }
    }
    s
}

fn list_workflows(dir: &str) -> Vec<String> {
    let mut result = Vec::new();
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return result,
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".yaml") || name.ends_with(".yml") {
            result.push(entry.path().to_string_lossy().to_string());
        }
    }
    result.sort();
    result
}

// ---------------------------------------------------------------------------
// CHECK: merge-queue required-check name consistency
// ---------------------------------------------------------------------------

fn strip_go_comment(line: &str) -> String {
    let mut result = String::new();
    let mut in_quote = false;
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut i = 0;
    while i < len {
        let c = chars[i];
        if c == '"' {
            in_quote = !in_quote;
            result.push(c);
            i += 1;
            continue;
        }
        if !in_quote && c == '/' && i + 1 < len && chars[i + 1] == '/' {
            return result;
        }
        result.push(c);
        i += 1;
    }
    result
}

fn extract_required_checks(repo_config_main: &str) -> Vec<String> {
    let content = match fs::read_to_string(repo_config_main) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let mut grab = false;
    let mut checks = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.contains("checks = []string{") {
            grab = true;
        }
        if grab {
            let stripped = strip_go_comment(line);
            let mut rest = stripped.as_str();
            while let Some(start) = rest.find('"') {
                let after = &rest[start + 1..];
                if let Some(end) = after.find('"') {
                    checks.push(after[..end].to_string());
                    rest = &after[end + 1..];
                } else {
                    break;
                }
            }
            if stripped.contains('}') {
                break;
            }
        }
    }
    checks
}

struct ProducibleEntry {
    context: String,
    pr_paths: bool,
    pr_branches: bool,
}

fn extract_producible_contexts(workflows_dir: &str) -> Vec<ProducibleEntry> {
    let workflows = list_workflows(workflows_dir);
    let mut all_entries: Vec<ProducibleEntry> = Vec::new();

    for wf in &workflows {
        let content = match fs::read_to_string(wf) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let mut in_on = false;
        let mut has_mg = false;
        let mut in_pr = false;
        let mut pr_paths = false;
        let mut pr_branches = false;

        let mut in_jobs = false;
        let mut job_id = String::new();
        let mut job_name = String::new();
        let mut vals: Vec<String> = Vec::new();
        let mut collecting_block = false;

        let mut out: Vec<String> = Vec::new();

        let flush = |jid: &mut String,
                     jname: &mut String,
                     vs: &mut Vec<String>,
                     cb: &mut bool,
                     o: &mut Vec<String>| {
            if jid.is_empty() {
                return;
            }
            let display = if jname.is_empty() {
                jid.clone()
            } else {
                jname.clone()
            };
            if vs.is_empty() {
                o.push(display);
            } else {
                for v in vs.iter() {
                    o.push(format!("{} ({})", display, v));
                }
            }
            jid.clear();
            jname.clear();
            vs.clear();
            *cb = false;
        };

        for raw_line in content.lines() {
            let line = raw_line.trim_end_matches('\r');
            let ind = indent(line);
            let trimmed = strip(line);

            // Inline on: [...merge_group...]
            if line.starts_with("on:") && line.contains('[') && line.contains("merge_group") {
                has_mg = true;
            }

            // on: block start
            if line.starts_with("on:") && strip(&line["on:".len()..]).is_empty() {
                in_on = true;
                continue;
            }

            if in_on {
                if ind == 0 && !trimmed.is_empty() {
                    in_on = false;
                    in_pr = false;
                } else {
                    if trimmed.starts_with("merge_group:") || trimmed == "merge_group" {
                        has_mg = true;
                    }
                    if ind == 2 && trimmed.starts_with("pull_request:") {
                        in_pr = true;
                    } else if ind <= 2
                        && !trimmed.is_empty()
                        && !trimmed.starts_with("pull_request:")
                    {
                        if ind == 2 {
                            in_pr = false;
                        }
                    }
                    if in_pr && ind >= 4 {
                        if trimmed.starts_with("paths:") || trimmed.starts_with("paths-ignore:") {
                            pr_paths = true;
                        }
                        if trimmed.starts_with("branches:") {
                            pr_branches = true;
                        }
                    }
                }
            }

            // jobs: block
            if line.starts_with("jobs:") && strip(&line["jobs:".len()..]).is_empty() {
                in_jobs = true;
                continue;
            }

            if !in_jobs {
                continue;
            }

            if trimmed.starts_with('#') || trimmed.is_empty() {
                continue;
            }

            if ind == 0 && !trimmed.is_empty() && !trimmed.starts_with('#') {
                flush(
                    &mut job_id,
                    &mut job_name,
                    &mut vals,
                    &mut collecting_block,
                    &mut out,
                );
                in_jobs = false;
                continue;
            }

            // Job id at indent 2
            if ind == 2 && trimmed.ends_with(':') && !trimmed.starts_with('#') {
                flush(
                    &mut job_id,
                    &mut job_name,
                    &mut vals,
                    &mut collecting_block,
                    &mut out,
                );
                let id_part = trimmed.strip_suffix(':').unwrap_or(trimmed);
                let id_trimmed = id_part.trim();
                if !id_trimmed.contains(' ') {
                    job_id = id_trimmed.to_string();
                }
                continue;
            }

            if job_id.is_empty() {
                continue;
            }

            // name: at indent 4
            if ind == 4 && trimmed.starts_with("name:") {
                let val = trimmed.strip_prefix("name:").unwrap_or("").trim();
                job_name = unquote(val).to_string();
                continue;
            }

            // Inline matrix at indent 8: `key: [a, b, c]`
            if ind == 8 && trimmed.contains(": [") && trimmed.contains(']') {
                if !trimmed.starts_with("include:") && !trimmed.starts_with("exclude:") {
                    if let Some(bracket_start) = trimmed.find('[') {
                        if let Some(bracket_end) = trimmed.rfind(']') {
                            let inner = &trimmed[bracket_start + 1..bracket_end];
                            for item in inner.split(',') {
                                let v = unquote(item.trim());
                                if !v.is_empty() {
                                    vals.push(v.to_string());
                                }
                            }
                        }
                    }
                    continue;
                }
            }

            // Block matrix list start at indent 8
            if ind == 8
                && trimmed.ends_with(':')
                && !trimmed.starts_with("include:")
                && !trimmed.starts_with("exclude:")
            {
                collecting_block = true;
                continue;
            }

            if collecting_block {
                if ind >= 10 && trimmed.starts_with("- ") {
                    let v = unquote(trimmed.strip_prefix("- ").unwrap_or("").trim());
                    if !v.is_empty() {
                        vals.push(v.to_string());
                    }
                    continue;
                } else if !trimmed.is_empty() {
                    collecting_block = false;
                }
            }
        }

        flush(
            &mut job_id,
            &mut job_name,
            &mut vals,
            &mut collecting_block,
            &mut out,
        );

        if !has_mg {
            continue;
        }

        for ctx_name in &out {
            all_entries.push(ProducibleEntry {
                context: ctx_name.clone(),
                pr_paths,
                pr_branches,
            });
        }
    }

    // Deduplicate by context (LC_ALL=C sort -u)
    let mut seen = BTreeSet::new();
    all_entries.retain(|e| seen.insert(e.context.clone()));
    all_entries.sort_by(|a, b| a.context.as_bytes().cmp(b.context.as_bytes()));
    all_entries
}

fn strip_matrix_suffix(s: &str) -> String {
    if let Some(pos) = s.rfind(" (") {
        if s.ends_with(')') {
            return s[..pos].to_string();
        }
    }
    s.to_string()
}

pub fn check_merge_queue(ctx: &Context) {
    let repo_config = format!(
        "{}/infrastructure/pulumi/platform/repo-config/main.go",
        ctx.root
    );
    if !Path::new(&repo_config).is_file() || !Path::new(&ctx.workflows_dir).is_dir() {
        return;
    }

    let required = extract_required_checks(&repo_config);
    if required.is_empty() {
        return;
    }

    let entries = extract_producible_contexts(&ctx.workflows_dir);
    let producible: BTreeSet<String> = entries.iter().map(|e| e.context.clone()).collect();

    if producible.is_empty() {
        ctx.emit_fail(
            "mergeq",
            "(all)",
            "required",
            "MISSING",
            "extracted 0 merge_group check contexts from .github/workflows \u{2014} workflows or parser changed",
            "confirm ci.yaml and tidy-check.yaml still trigger on merge_group with the expected jobs",
        );
        return;
    }

    let bases: BTreeSet<String> = producible.iter().map(|c| strip_matrix_suffix(c)).collect();

    let prpaths_bases: BTreeSet<String> = entries
        .iter()
        .filter(|e| e.pr_paths)
        .map(|e| strip_matrix_suffix(&e.context))
        .collect();

    let prbranches_bases: BTreeSet<String> = entries
        .iter()
        .filter(|e| e.pr_branches)
        .map(|e| strip_matrix_suffix(&e.context))
        .collect();

    for rc in &required {
        if rc.is_empty() {
            continue;
        }
        if producible.contains(rc) {
            let rcbase = strip_matrix_suffix(rc);
            let mut hit = false;

            if prpaths_bases.contains(&rcbase) {
                ctx.emit_fail(
                    "mergeq", rc, "required", "PR-BLOCKED",
                    "workflow has a pull_request 'paths:' filter, so this required check does NOT report on PRs outside those paths \u{2014} wedging their mergeability",
                    "drop the workflow-level pull_request 'paths:' filter (gate the WORK via a step instead) so the check always reports",
                );
                hit = true;
            }
            if prbranches_bases.contains(&rcbase) {
                ctx.emit_fail(
                    "mergeq", rc, "required", "PR-RETARGET-BLOCKED",
                    "workflow has a pull_request 'branches:' filter, so this required check does NOT report on a PR whose base isn't in that list -- a stacked PR presents as fully green while this check silently never ran",
                    "drop the workflow-level pull_request 'branches:' filter so the check reports regardless of the PR's base",
                );
                hit = true;
            }
            if !hit {
                ctx.emit_ok(
                    "mergeq",
                    rc,
                    "required",
                    "producible",
                    "reports on merge_group + every PR",
                );
            }
        } else {
            let rcbase = strip_matrix_suffix(rc);
            if rcbase != *rc && bases.contains(&rcbase) {
                ctx.emit_warn(
                    "mergeq", rc, "required", "job ok",
                    &format!(
                        "job '{}' runs on merge_group but its matrix value is unconfirmed \u{2014} verify the matrix still emits this context",
                        rcbase
                    ),
                );
            } else {
                ctx.emit_fail(
                    "mergeq", rc, "required", "MISSING",
                    "no job produces this required check on the merge_group event \u{2014} the queue will wedge pending",
                    "align repo-config/main.go's required-check list or the workflow job name so they match",
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CHECK: postsubmit concurrency keying
// ---------------------------------------------------------------------------

pub fn check_postsubmit_concurrency(ctx: &Context) {
    if !Path::new(&ctx.workflows_dir).is_dir() {
        return;
    }

    let workflows = list_workflows(&ctx.workflows_dir);
    let mut found_any = 0u32;

    for wf in &workflows {
        let content = match fs::read_to_string(wf) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let wf_name = Path::new(wf)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let wf_rel = format!(".github/workflows/{}", wf_name);

        // Verification signature: push-to-main + merge_group
        let mut in_on = false;
        let mut has_mg = false;
        let mut in_push = false;
        let mut push_main = false;

        for raw_line in content.lines() {
            let line = raw_line.trim_end_matches('\r');
            let ind = indent(line);
            let trimmed = strip(line);

            if trimmed.starts_with('#') {
                if in_on {
                    continue;
                }
            }

            if line.starts_with("on:") && strip(&line["on:".len()..]).is_empty() {
                in_on = true;
                continue;
            }
            if in_on {
                if trimmed.starts_with('#') {
                    continue;
                }
                if ind == 0 && !trimmed.is_empty() {
                    in_on = false;
                    in_push = false;
                    continue;
                }
                if trimmed.starts_with("merge_group:") || trimmed == "merge_group" {
                    has_mg = true;
                }
                if trimmed.starts_with("push:") {
                    in_push = true;
                    continue;
                }
                if in_push && ind == 2 && !trimmed.is_empty() && !trimmed.starts_with("push:") {
                    // AWK: `in_on && in_push && /^  [A-Za-z_]/ { in_push=0 }`
                    if let Some(first) = trimmed.chars().next() {
                        if first.is_ascii_alphabetic() || first == '_' {
                            in_push = false;
                        }
                    }
                }
                if in_push && trimmed.contains("branches:") && trimmed.contains("main") {
                    push_main = true;
                }
            }
        }

        if !(has_mg && push_main) {
            continue;
        }
        found_any += 1;

        // Extract top-level concurrency group
        let mut in_conc = false;
        let mut group_text = String::new();

        for raw_line in content.lines() {
            let line = raw_line.trim_end_matches('\r');
            let ind = indent(line);
            let trimmed = strip(line);

            if line.starts_with("concurrency:") && strip(&line["concurrency:".len()..]).is_empty() {
                in_conc = true;
                continue;
            }
            if in_conc {
                if ind == 0 && !trimmed.is_empty() {
                    in_conc = false;
                    continue;
                }
                if trimmed.starts_with("group:") {
                    group_text = trimmed
                        .strip_prefix("group:")
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    break;
                }
            }
        }

        if group_text.is_empty() {
            ctx.emit_ok(
                "concur",
                &wf_rel,
                "none",
                "per-commit",
                "no concurrency group \u{2014} every push/merge_group run keeps its verdict",
            );
            continue;
        }

        let has_ref = group_text.contains("github.ref");
        let has_sha = group_text.contains("github.sha");

        if has_ref {
            if has_sha {
                ctx.emit_ok(
                    "concur",
                    &wf_rel,
                    "ref+sha",
                    "per-commit",
                    "PR lane supersedes by ref; push/merge_group key on sha",
                );
            } else {
                ctx.emit_fail(
                    "concur", &wf_rel, "ref-only", "per-commit",
                    "every push-to-main run shares one group \u{2014} a merge burst evicts the middle commits' PENDING runs, landing them with no verdict",
                    "key non-PR events on the commit: group: ${{ github.workflow }}-${{ github.event_name }}-${{ github.event_name == 'pull_request' && github.ref || github.sha }}",
                );
            }
        } else if has_sha {
            ctx.emit_ok(
                "concur",
                &wf_rel,
                "sha",
                "per-commit",
                "keyed on the commit \u{2014} no cross-commit eviction",
            );
        } else {
            ctx.emit_fail(
                "concur", &wf_rel, "constant", "per-commit",
                "a constant group serializes every run into one lane \u{2014} queued runs get evicted by newer ones",
                "key non-PR events on the commit (add ${{ github.sha }} to the group)",
            );
        }
    }

    if found_any == 0 {
        ctx.emit_fail(
            "concur",
            ".github/workflows",
            "0 matched",
            ">=1",
            "no workflow matched the push-to-main + merge_group signature \u{2014} the parser or the workflow layout changed",
            "confirm ci.yaml still triggers on both 'push: branches: [main]' and 'merge_group:'",
        );
    }
}

// ---------------------------------------------------------------------------
// CHECK: job timeouts (#209)
// ---------------------------------------------------------------------------

struct JobInfo {
    id: String,
    has_timeout: bool,
    is_call: bool,
}

fn parse_workflow_jobs(content: &str) -> Vec<JobInfo> {
    let mut result = Vec::new();
    let mut in_jobs = false;
    let mut job_indent: i32 = -1;
    let mut key_indent: i32 = -1;
    let mut job_id = String::new();
    let mut has_timeout = false;
    let mut is_call = false;

    let flush =
        |id: &mut String, to: &mut bool, call: &mut bool, ki: &mut i32, out: &mut Vec<JobInfo>| {
            if !id.is_empty() {
                out.push(JobInfo {
                    id: id.clone(),
                    has_timeout: *to,
                    is_call: *call,
                });
            }
            id.clear();
            *to = false;
            *call = false;
            *ki = -1;
        };

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        let ind = indent(line);
        let trimmed = strip(line);

        if line.starts_with("jobs:") && strip(&line["jobs:".len()..]).is_empty() {
            in_jobs = true;
            continue;
        }

        if !in_jobs {
            continue;
        }

        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }

        if ind == 0 {
            flush(
                &mut job_id,
                &mut has_timeout,
                &mut is_call,
                &mut key_indent,
                &mut result,
            );
            in_jobs = false;
            continue;
        }

        if job_indent < 0 {
            job_indent = ind as i32;
        }

        // Job id: bare "<name>:" at the discovered job-id indent
        if ind == job_indent as usize {
            let is_job_id = trimmed.ends_with(':') && !trimmed.starts_with('#') && {
                let before_colon = trimmed.trim_end_matches(':');
                before_colon
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
            };
            if is_job_id {
                flush(
                    &mut job_id,
                    &mut has_timeout,
                    &mut is_call,
                    &mut key_indent,
                    &mut result,
                );
                job_id = trimmed.strip_suffix(':').unwrap_or(trimmed).to_string();
                continue;
            }
        }

        if job_id.is_empty() {
            continue;
        }

        if key_indent < 0 && (ind as i32) > job_indent {
            key_indent = ind as i32;
        }

        if ind == key_indent as usize {
            if trimmed.starts_with("timeout-minutes:") {
                has_timeout = true;
            }
            if trimmed.starts_with("uses:") {
                is_call = true;
            }
        }
    }

    flush(
        &mut job_id,
        &mut has_timeout,
        &mut is_call,
        &mut key_indent,
        &mut result,
    );
    result
}

pub fn check_job_timeouts(ctx: &Context) {
    if !Path::new(&ctx.workflows_dir).is_dir() {
        return;
    }

    let workflows = list_workflows(&ctx.workflows_dir);
    let mut seen_jobs: u32 = 0;
    let mut missing: Vec<(String, String)> = Vec::new();

    for wf in &workflows {
        let content = match fs::read_to_string(wf) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let wf_name = Path::new(wf)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let wf_rel = format!(".github/workflows/{}", wf_name);
        let jobs = parse_workflow_jobs(&content);

        for job in &jobs {
            seen_jobs += 1;
            if job.is_call {
                continue;
            }
            if !job.has_timeout {
                missing.push((wf_rel.clone(), job.id.clone()));
            }
        }
    }

    if !missing.is_empty() {
        for (wfr, jid) in &missing {
            ctx.emit_fail(
                "timeout", wfr, jid, "timeout-minutes",
                "job has no timeout-minutes \u{2014} it inherits GitHub's 360-minute default, so a hung step burns a runner for 6h",
                &format!("add a 'timeout-minutes:' to the '{}' job sized to its normal runtime plus headroom", jid),
            );
        }
    }

    if seen_jobs == 0 {
        ctx.emit_fail(
            "timeout",
            ".github/workflows",
            "0 jobs",
            ">=1",
            "no workflow jobs parsed \u{2014} the parser or the workflow layout changed",
            "confirm .github/workflows/*.yaml still declare jobs under a top-level 'jobs:' key",
        );
    } else if missing.is_empty() {
        ctx.emit_ok(
            "timeout",
            ".github/workflows",
            &format!("{} jobs", seen_jobs),
            "all bounded",
            "every non-delegating job declares timeout-minutes",
        );
    }
}

// ---------------------------------------------------------------------------
// CHECK: scheduled full-sweep backstop
// ---------------------------------------------------------------------------

pub fn check_sweep_backstop(ctx: &Context) {
    let sweep = format!("{}/periodic-full-sweep.yaml", ctx.workflows_dir);
    let sweep_rel = ".github/workflows/periodic-full-sweep.yaml";

    if !Path::new(&sweep).is_file() {
        ctx.emit_fail(
            "sweep", sweep_rel, "missing", "scheduled //... sweep",
            "ci.yaml merge_group/push lanes are affected-scoped but the whole-graph backstop workflow is gone",
            "restore periodic-full-sweep.yaml (scheduled full bazel build+test //...) or revert the lanes to unconditional full sweeps",
        );
        return;
    }

    let content = match fs::read_to_string(&sweep) {
        Ok(c) => c,
        Err(_) => return,
    };

    let mut ok = true;

    let has_schedule = content.lines().any(|l| {
        let t = strip(l);
        t.starts_with("schedule:")
    });
    let has_cron = content.lines().any(|l| {
        let t = strip(l);
        t.starts_with("- cron:") || t.starts_with("-cron:")
    });

    if !has_schedule || !has_cron {
        ctx.emit_fail(
            "sweep", sweep_rel, "no schedule", "cron schedule",
            "the backstop workflow exists but has no schedule/cron trigger \u{2014} it would never run on its own",
            "restore the schedule: cron trigger (nightly) in periodic-full-sweep.yaml",
        );
        ok = false;
    }

    let has_build_all = content
        .lines()
        .any(|l| l.contains("bazel") && l.contains("build") && l.contains("//..."));
    let has_test_all = content
        .lines()
        .any(|l| l.contains("bazel") && l.contains("test") && l.contains("//..."));

    if !has_build_all || !has_test_all {
        ctx.emit_fail(
            "sweep",
            sweep_rel,
            "narrowed",
            "build+test //...",
            "the backstop workflow no longer builds AND tests the whole //... graph",
            "keep both 'bazel build //...' and 'bazel test //...' in periodic-full-sweep.yaml",
        );
        ok = false;
    }

    if ok {
        ctx.emit_ok(
            "sweep", sweep_rel, "scheduled", "build+test //...",
            "whole-graph backstop present \u{2014} affected-scoped merge_group/push lanes are covered",
        );
    }
}

// ---------------------------------------------------------------------------
// CHECK: Bazel repository cache saves only in bazel-repo-cache.yaml;
//        setup-bazel and other workflows restore only; LLVM saves on hosted main
// ---------------------------------------------------------------------------
//
// Only `.github/workflows/bazel-repo-cache.yaml` (and its composite
// `.github/actions/bazel-repo-cache-warm/action.yml`) may save the Bazel
// repository cache. `.github/actions/setup-bazel/action.yml` is strictly
// restore-only (`cache-save: false`, `repository-cache: false`) so no partial
// job (e.g. Copybara export), PR branch, merge-queue ref, or slow self-hosted
// runner ever poisons or evicts the shared repository cache.

/// The guard the LLVM cache composite must carry: main only, GitHub-hosted only.
pub(crate) fn cache_save_expr_guarded(expr: &str) -> bool {
    let e: String = expr.split_whitespace().collect::<Vec<_>>().join(" ");
    e.contains("github.ref == 'refs/heads/main'")
        && e.contains("runner.environment == 'github-hosted'")
        && !e.contains("||")
}

/// The value of the first non-comment line starting with `key:` (e.g.
/// `cache-save:` or `MAY_SAVE:`), or None when there is none.
pub(crate) fn yaml_value_of(content: &str, key: &str) -> Option<String> {
    let prefix = format!("{}:", key);
    content
        .lines()
        .map(strip)
        .filter(|l| !l.starts_with('#'))
        .find(|l| l.starts_with(&prefix))
        .map(|l| l[prefix.len()..].trim().to_string())
}

/// True when a non-comment line in `content` uses setup-bazel directly.
pub(crate) fn uses_setup_bazel_directly(content: &str) -> bool {
    content
        .lines()
        .map(strip)
        .any(|l| !l.starts_with('#') && l.contains("bazel-contrib/setup-bazel@"))
}

/// The guard on `setup-bazel/action.yml`'s `actions/cache/restore` step:
/// every GitHub-hosted job (including main) restores the `full-` entry;
/// self-hosted queue runners mount their persistent `vitruvian-queue-cache`
/// PVC instead of downloading over WAN.
pub(crate) fn repo_restore_step_guarded(expr: &str) -> bool {
    let norm: String = expr.split_whitespace().collect::<Vec<_>>().join(" ");
    let bare = norm.trim_start_matches("${{").trim_end_matches("}}").trim();
    bare == "runner.environment == 'github-hosted'"
}

fn has_full_repo_hash_key(key: &str) -> bool {
    key.contains("-repository-full-")
        && key.contains("hashFiles('MODULE.bazel', 'MODULE.bazel.lock', '.bazelversion')")
}

fn is_bazel_repo_cache_path(path_val: &str) -> bool {
    let lower = path_val.to_ascii_lowercase();
    lower.contains("bazel-repo")
        || lower.contains("bazel_repo")
        || lower.contains("repo-cache")
        || lower.contains("repo_cache")
        || path_val.contains("env.REPO")
        || path_val.contains("$REPO")
        || path_val.contains("${REPO}")
        || lower.contains("bazel-gomod")
        || lower.contains("bazel_gomod")
        || lower.contains("gomod_path")
        || path_val.contains("env.GOMOD")
        || path_val.contains("$GOMOD")
        || path_val.contains("${GOMOD}")
        || lower.contains("ci-debs")
        || lower.contains("ci_debs")
        || path_val.contains("env.DEBS_DIR")
        || path_val.contains("$DEBS_DIR")
        || path_val.contains("${DEBS_DIR}")
}

/// True when any step uses `actions/cache@` or `actions/cache/save@` with a Bazel
/// repository cache `path:`. Restores (`actions/cache/restore@`) and saves of
/// unrelated paths (e.g. LLVM, PlatformIO, pipeline-rdeps-map) return false.
pub(crate) fn saves_bazel_repo_cache(content: &str) -> bool {
    const STEP_KEYS: &[&str] = &[
        "name:",
        "id:",
        "if:",
        "uses:",
        "run:",
        "with:",
        "env:",
        "shell:",
        "continue-on-error:",
        "working-directory:",
        "timeout-minutes:",
    ];
    let (mut step_has_save, mut step_has_repo_path, mut path_block_indent) = (false, false, None);
    for raw in content.lines() {
        let line = raw.trim_end_matches('\r');
        let s = strip(line);
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        if let Some(p_ind) = path_block_indent {
            if ind > p_ind {
                step_has_repo_path |= is_bazel_repo_cache_path(s);
                continue;
            }
            path_block_indent = None;
        }
        let kv = match s.strip_prefix("- ") {
            Some(rest) if STEP_KEYS.iter().any(|p| rest.starts_with(p)) => {
                if step_has_save && step_has_repo_path {
                    return true;
                }
                step_has_save = false;
                step_has_repo_path = false;
                rest
            }
            Some(rest) => rest,
            None => s,
        };
        if let Some(v) = kv.strip_prefix("uses:") {
            let u = v.split('#').next().unwrap_or("").trim();
            step_has_save |=
                u.starts_with("actions/cache@") || u.starts_with("actions/cache/save@");
        } else if let Some(v) = kv.strip_prefix("path:") {
            let val = v.split('#').next().unwrap_or("").trim();
            if val == "|" || val == ">" || val.is_empty() {
                path_block_indent = Some(ind);
            } else {
                step_has_repo_path |= is_bazel_repo_cache_path(val);
            }
        }
    }
    step_has_save && step_has_repo_path
}

/// Plain-line check: no cache write from a non-main ref in workflows or composites.
pub(crate) fn non_main_cache_write_problems(c: &str) -> Vec<(&'static str, &'static str)> {
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace('"', "'")
    };
    let is_main = |e: &str| {
        let n = norm(e);
        n.contains("github.ref == 'refs/heads/main'") && !n.contains("||")
    };
    let bad_trig = |s: &str| {
        s.contains("pull_request") || s.contains("merge_group") || s.contains("workflow_call")
    };
    let (mut probs, mut has_on, mut non_main, mut in_on, mut in_jobs) =
        (Vec::new(), false, false, false, false);
    let (mut ji, mut j_ok, mut si, mut uses, mut s_ok, mut cache, mut ct, mut blk) = (
        None,
        false,
        None,
        String::new(),
        false,
        String::new(),
        String::new(),
        None::<(usize, bool)>,
    );
    let flush = |u: &mut String,
                 s_ok: &mut bool,
                 j_ok: bool,
                 cache: &mut String,
                 ct: &mut String,
                 p: &mut Vec<(&'static str, &'static str)>| {
        if !u.is_empty() {
            let (g, nct) = (*s_ok || j_ok, norm(ct));
            let ct_ok = matches!((nct.find("github.ref == 'refs/heads/main'"), nct.find("type=gha")), (Some(m), Some(t)) if m < t && !nct[m..t].contains("||"));
            if nct.contains("type=gha") && !g && !ct_ok {
                p.push(("cache-to: type=gha", "refs/heads/main guard"));
            }
            if (u.starts_with("actions/cache@") || u.starts_with("actions/cache/save@")) && !g {
                p.push(("actions/cache save", "refs/heads/main guard"));
            }
            if u.starts_with("actions/setup-node@") && !cache.is_empty() && !g {
                p.push(("setup-node cache on", "package-manager-cache: false"));
            }
            // An unset cache (setup-go defaults to true) is caught by raw_setup_go_problems.
            if u.starts_with("actions/setup-go@") && cache == "true" && !g {
                p.push(("setup-go cache: true", "cache: false"));
            }
        }
        u.clear();
        *s_ok = false;
        cache.clear();
        ct.clear();
    };
    for raw in c.lines() {
        let (s, ind) = (strip(raw), indent(raw));
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if let Some((bi, is_ct)) = blk {
            if ind > bi {
                if is_ct {
                    ct.push(' ');
                    ct.push_str(s);
                }
                continue;
            }
            blk = None;
        }
        if ind == 0 {
            flush(&mut uses, &mut s_ok, j_ok, &mut cache, &mut ct, &mut probs);
            si = None;
            j_ok = false;
            in_jobs = s == "jobs:";
            let head = s.split('#').next().unwrap_or("").trim();
            in_on = head == "on:";
            if let Some(r) = head.strip_prefix("on:") {
                has_on = true;
                non_main |= bad_trig(r);
            }
            continue;
        }
        if in_on && ind == 2 {
            non_main |= bad_trig(s.split([':', ' ']).next().unwrap_or(""));
        }
        if in_jobs {
            if ji.is_none() {
                ji = Some(ind);
            }
            if Some(ind) == ji && s.ends_with(':') {
                flush(&mut uses, &mut s_ok, j_ok, &mut cache, &mut ct, &mut probs);
                si = None;
                j_ok = false;
                continue;
            }
            if ji.is_some_and(|j| ind == j + 2) && s.starts_with("if:") {
                j_ok = is_main(&s[3..]);
                continue;
            }
        }
        let kv = if let Some(r) = s.strip_prefix("- ") {
            let k = r.split(':').next().unwrap_or("");
            if r.contains(':') && " name id if uses run with env shell continue-on-error working-directory timeout-minutes ".contains(&format!(" {k} ")) && (si.is_none() || si == Some(ind)) {
                flush(&mut uses, &mut s_ok, j_ok, &mut cache, &mut ct, &mut probs); si = Some(ind); r
            } else { continue; }
        } else if si.is_some() {
            s
        } else {
            continue;
        };
        let val = |k: &str| {
            kv.strip_prefix(k)
                .map(|v| v.split(" #").next().unwrap_or("").trim())
        };
        if let Some(v) = kv.strip_prefix("uses:") {
            uses = v.split('#').next().unwrap_or("").trim().into();
        } else if let Some(v) = val("if:") {
            s_ok = is_main(v);
        } else if let Some(v) = kv.strip_prefix("cache:") {
            cache = unquote(v.split('#').next().unwrap_or("").trim()).into();
        } else if let Some(v) = val("cache-to:") {
            if matches!(v, "|" | ">" | "") {
                blk = Some((ind, true));
            } else {
                ct = v.into();
            }
        } else if let Some(v) = kv.strip_prefix("run:") {
            if matches!(v.trim(), "|" | ">" | "") {
                blk = Some((ind, false));
            }
        }
    }
    flush(&mut uses, &mut s_ok, j_ok, &mut cache, &mut ct, &mut probs);
    if has_on && !non_main {
        Vec::new()
    } else {
        probs
    }
}

/// Plain-line check: every `uses: actions/setup-go@` step must set
/// `cache: false` in its `with:` block (defaults to true in v7).
pub(crate) fn raw_setup_go_problems(content: &str) -> Vec<(usize, String)> {
    const STEP_KEYS: &[&str] = &[
        "name:",
        "id:",
        "if:",
        "uses:",
        "run:",
        "with:",
        "env:",
        "shell:",
        "continue-on-error:",
        "working-directory:",
        "timeout-minutes:",
    ];
    let mut problems = Vec::new();
    let mut step_indent: Option<usize> = None;
    let mut with_indent: Option<usize> = None;
    let mut block_indent: Option<usize> = None;
    let mut uses_line: Option<usize> = None;
    let mut cache_val: Option<String> = None;

    let flush =
        |u_line: &mut Option<usize>, c_val: &mut Option<String>, out: &mut Vec<(usize, String)>| {
            if let Some(line_no) = u_line.take() {
                if c_val.as_deref() != Some("false") {
                    let found = c_val
                        .as_deref()
                        .map(|v| format!("cache: {v}"))
                        .unwrap_or_else(|| "cache: unset (true)".to_string());
                    out.push((line_no, found));
                }
            }
            *c_val = None;
        };

    for (idx, raw) in content.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim_end_matches('\r');
        let s = strip(line);
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        if let Some(bi) = block_indent {
            if ind > bi {
                continue;
            }
            block_indent = None;
        }
        if let Some(si) = step_indent {
            if ind < si {
                flush(&mut uses_line, &mut cache_val, &mut problems);
                step_indent = None;
                with_indent = None;
            } else if ind == si {
                flush(&mut uses_line, &mut cache_val, &mut problems);
                with_indent = None;
                if !s.starts_with("- ") {
                    step_indent = None;
                }
            } else if with_indent.is_some_and(|wi| ind <= wi) {
                with_indent = None;
            }
        }
        if let Some(rest) = s.strip_prefix("- ") {
            if STEP_KEYS.iter().any(|k| rest.starts_with(k))
                && (step_indent.is_none() || step_indent == Some(ind))
            {
                step_indent = Some(ind);
                with_indent = None;
                if let Some(v) = rest.strip_prefix("uses:") {
                    let val = unquote(v.split('#').next().unwrap_or("").trim());
                    if val.starts_with("actions/setup-go@") {
                        uses_line = Some(line_no);
                    }
                } else if rest.starts_with("with:") {
                    with_indent = Some(ind + 2);
                } else if let Some(v) = rest.strip_prefix("run:") {
                    let t = v.trim();
                    if t.is_empty() || t.starts_with('|') || t.starts_with('>') {
                        block_indent = Some(ind + 2);
                    }
                }
                continue;
            }
        }
        if let Some(si) = step_indent {
            if ind == si + 2 {
                if let Some(v) = s.strip_prefix("uses:") {
                    let val = unquote(v.split('#').next().unwrap_or("").trim());
                    if val.starts_with("actions/setup-go@") {
                        uses_line = Some(line_no);
                    }
                } else if s.starts_with("with:") {
                    with_indent = Some(ind);
                } else if let Some(v) = s.strip_prefix("run:") {
                    let t = v.trim();
                    if t.is_empty() || t.starts_with('|') || t.starts_with('>') {
                        block_indent = Some(ind);
                    }
                }
            } else if with_indent.is_some_and(|wi| ind > wi) {
                if let Some(v) = s.strip_prefix("cache:") {
                    let val = unquote(v.split('#').next().unwrap_or("").trim());
                    cache_val = Some(val.to_string());
                } else if let Some((_, rhs)) = s.split_once(':') {
                    let t = rhs.split('#').next().unwrap_or("").trim();
                    if t.starts_with('|') || t.starts_with('>') {
                        block_indent = Some(ind);
                    }
                }
            }
        }
    }
    flush(&mut uses_line, &mut cache_val, &mut problems);
    problems
}

fn is_go_cache_path(path_val: &str) -> bool {
    let lower = path_val.to_ascii_lowercase();
    lower.contains("gomodcache")
        || lower.contains("gocache")
        || lower.contains("/go/pkg/mod")
        || lower.contains("/go-build")
        || lower.contains("go-cache")
}

fn go_save_if_guarded(expr: &str) -> bool {
    let norm = expr
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('"', "'");
    let bare = norm.trim_start_matches("${{").trim_end_matches("}}").trim();
    bare.contains("github.ref == 'refs/heads/main'") && !bare.contains("||")
}

/// Validate that any `actions/cache@` or `actions/cache/save@` step caching a
/// Go path is guarded by `github.ref == 'refs/heads/main'`. Whether
/// `actions/setup-go` itself caches is `raw_setup_go_problems`' job (it reports
/// the line and exempts the main-only composite), so it is not repeated here.
pub(crate) fn go_cache_save_problems(content: &str) -> Vec<(String, String, String)> {
    const STEP_KEYS: &[&str] = &[
        "name:",
        "id:",
        "if:",
        "uses:",
        "run:",
        "with:",
        "env:",
        "shell:",
        "continue-on-error:",
        "working-directory:",
        "timeout-minutes:",
    ];
    #[derive(Default)]
    struct Step {
        uses: String,
        if_expr: Option<String>,
        has_go_path: bool,
        active: bool,
    }
    let flush = |step: &mut Step, problems: &mut Vec<(String, String, String)>| {
        if !step.active {
            return;
        }
        if (step.uses.starts_with("actions/cache@") || step.uses.starts_with("actions/cache/save@"))
            && step.has_go_path
            && !step.if_expr.as_deref().is_some_and(go_save_if_guarded)
        {
            let found = step
                .if_expr
                .as_deref()
                .map(|v| format!("if: {v}"))
                .unwrap_or_else(|| "no if:".to_string());
            problems.push((
                found,
                "if: github.ref == 'refs/heads/main'".to_string(),
                "Go cache save step is not restricted to refs/heads/main".to_string(),
            ));
        }
        *step = Step::default();
    };

    let mut problems = Vec::new();
    let mut step = Step::default();
    let mut step_indent: Option<usize> = None;
    let mut with_indent: Option<usize> = None;
    let mut block_indent: Option<(usize, bool)> = None; // (indent, is_path_block)

    for raw in content.lines() {
        let line = raw.trim_end_matches('\r');
        let s = strip(line);
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        if let Some((b_ind, is_path)) = block_indent {
            if ind > b_ind {
                if is_path {
                    step.has_go_path |= is_go_cache_path(s);
                }
                continue;
            }
            block_indent = None;
        }
        if let Some(si) = step_indent {
            if ind < si {
                flush(&mut step, &mut problems);
                step_indent = None;
                with_indent = None;
            }
        }
        if let Some(wi) = with_indent {
            if ind <= wi {
                with_indent = None;
            }
        }
        if let Some(rest) = s.strip_prefix("- ") {
            if STEP_KEYS.iter().any(|p| rest.starts_with(p))
                && (step_indent.is_none() || step_indent == Some(ind))
            {
                flush(&mut step, &mut problems);
                step_indent = Some(ind);
                with_indent = None;
                step.active = true;
                let kv = rest;
                if let Some(v) = kv.strip_prefix("uses:") {
                    step.uses = v.split('#').next().unwrap_or("").trim().to_string();
                } else if let Some(v) = kv.strip_prefix("if:") {
                    step.if_expr = Some(v.split(" #").next().unwrap_or("").trim().to_string());
                } else if kv.starts_with("with:") {
                    with_indent = Some(ind);
                } else if let Some(v) = kv.strip_prefix("run:") {
                    let val = v.trim();
                    if val == "|" || val == ">" || val.is_empty() {
                        block_indent = Some((ind + 2, false));
                    }
                }
                continue;
            }
        }
        if !step.active {
            continue;
        }
        let si = step_indent.unwrap_or(0);
        if ind == si + 2 {
            if let Some(v) = s.strip_prefix("uses:") {
                step.uses = v.split('#').next().unwrap_or("").trim().to_string();
            } else if let Some(v) = s.strip_prefix("if:") {
                step.if_expr = Some(v.split(" #").next().unwrap_or("").trim().to_string());
            } else if s.starts_with("with:") {
                with_indent = Some(ind);
            } else if let Some(v) = s.strip_prefix("run:") {
                let val = v.trim();
                if val == "|" || val == ">" || val.is_empty() {
                    block_indent = Some((ind, false));
                }
            }
        } else if let Some(wi) = with_indent {
            if ind > wi {
                if let Some(v) = s.strip_prefix("path:") {
                    let val = v.split('#').next().unwrap_or("").trim();
                    if val == "|" || val == ">" || val.is_empty() {
                        block_indent = Some((ind, true));
                    } else {
                        step.has_go_path |= is_go_cache_path(val);
                    }
                }
            }
        }
    }
    flush(&mut step, &mut problems);
    problems
}

#[derive(Default, Clone)]
struct CacheStepInfo {
    uses: String,
    if_expr: Option<String>,
    path: Option<String>,
    key: Option<String>,
    restore_keys: Vec<String>,
    segment_timeout: Option<String>,
    run_text: String,
}

fn parse_composite_cache_steps(content: &str) -> Vec<CacheStepInfo> {
    const STEP_KEYS: &[&str] = &[
        "name:",
        "id:",
        "if:",
        "uses:",
        "run:",
        "with:",
        "env:",
        "shell:",
        "continue-on-error:",
        "working-directory:",
        "timeout-minutes:",
    ];
    let mut steps = Vec::new();
    let mut cur: Option<CacheStepInfo> = None;
    let mut step_indent: Option<usize> = None;
    let mut section: Option<(&'static str, usize)> = None; // ("with"|"env"|"run", indent)
    let mut sub_block: Option<(&'static str, usize)> = None; // ("restore-keys"|"path", indent)

    for raw in content.lines() {
        let line = raw.trim_end_matches('\r');
        let s = strip(line);
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let ind = indent(line);

        if let Some((kind, bind)) = sub_block {
            if ind > bind {
                if let Some(ref mut st) = cur {
                    if kind == "restore-keys" {
                        st.restore_keys.push(s.to_string());
                    } else if kind == "path" && st.path.is_none() {
                        st.path = Some(s.to_string());
                    }
                }
                continue;
            }
            sub_block = None;
        }

        if let Some((sec, sind)) = section {
            if ind <= sind && !(step_indent == Some(ind) && s.starts_with("- ")) {
                section = None;
            } else if sec == "run" && ind > sind {
                if let Some(ref mut st) = cur {
                    if !st.run_text.is_empty() {
                        st.run_text.push('\n');
                    }
                    st.run_text.push_str(s);
                }
                continue;
            }
        }

        if let Some(si) = step_indent {
            if ind < si {
                if let Some(st) = cur.take() {
                    steps.push(st);
                }
                step_indent = None;
                section = None;
            }
        }

        if let Some(rest) = s.strip_prefix("- ") {
            if STEP_KEYS.iter().any(|k| rest.starts_with(k))
                && (step_indent.is_none() || step_indent == Some(ind))
            {
                if let Some(st) = cur.take() {
                    steps.push(st);
                }
                step_indent = Some(ind);
                section = None;
                let mut st = CacheStepInfo::default();
                if let Some(v) = rest.strip_prefix("uses:") {
                    st.uses = v.split('#').next().unwrap_or("").trim().to_string();
                } else if let Some(v) = rest.strip_prefix("if:") {
                    st.if_expr = Some(v.split(" #").next().unwrap_or("").trim().to_string());
                } else if rest.starts_with("with:") {
                    section = Some(("with", ind));
                } else if rest.starts_with("env:") {
                    section = Some(("env", ind));
                } else if let Some(v) = rest.strip_prefix("run:") {
                    let t = v.trim();
                    if t == "|" || t == ">" || t.is_empty() {
                        section = Some(("run", ind));
                    } else {
                        st.run_text = t.to_string();
                    }
                }
                cur = Some(st);
                continue;
            }
        }

        let Some(ref mut st) = cur else { continue };
        let Some(si) = step_indent else { continue };
        if ind == si + 2 {
            if let Some(v) = s.strip_prefix("uses:") {
                st.uses = v.split('#').next().unwrap_or("").trim().to_string();
            } else if let Some(v) = s.strip_prefix("if:") {
                st.if_expr = Some(v.split(" #").next().unwrap_or("").trim().to_string());
            } else if s.starts_with("with:") {
                section = Some(("with", ind));
            } else if s.starts_with("env:") {
                section = Some(("env", ind));
            } else if let Some(v) = s.strip_prefix("run:") {
                let t = v.trim();
                if t == "|" || t == ">" || t.is_empty() {
                    section = Some(("run", ind));
                } else {
                    st.run_text = t.to_string();
                }
            }
        } else if let Some((sec, sind)) = section {
            if ind > sind {
                if sec == "with" {
                    if let Some(v) = s.strip_prefix("path:") {
                        let val = v.split('#').next().unwrap_or("").trim();
                        if val == "|" || val == ">" || val.is_empty() {
                            sub_block = Some(("path", ind));
                        } else {
                            st.path = Some(val.to_string());
                        }
                    } else if let Some(v) = s.strip_prefix("key:") {
                        st.key = Some(v.split(" #").next().unwrap_or("").trim().to_string());
                    } else if let Some(v) = s.strip_prefix("restore-keys:") {
                        let inline = v.trim();
                        if inline != "|" && inline != ">" && !inline.is_empty() {
                            st.restore_keys.push(inline.to_string());
                        } else {
                            sub_block = Some(("restore-keys", ind));
                        }
                    }
                } else if sec == "env" {
                    if let Some(v) = s.strip_prefix("SEGMENT_DOWNLOAD_TIMEOUT_MINS:") {
                        st.segment_timeout = Some(v.trim().to_string());
                    }
                }
            }
        }
    }
    if let Some(st) = cur {
        steps.push(st);
    }
    steps
}

fn check_segment_timeout(timeout_raw: Option<&str>, problems: &mut Vec<(String, String, String)>) {
    let parsed = timeout_raw.map(|v| {
        v.trim()
            .trim_matches('"')
            .trim_matches('\'')
            .parse::<u32>()
            .ok()
    });
    match parsed {
        Some(Some(minutes)) if (1..=5).contains(&minutes) => {}
        found => problems.push((
            format!(
                "SEGMENT_DOWNLOAD_TIMEOUT_MINS: {}",
                match found {
                    None => "unset (10)".to_string(),
                    Some(None) => "not a number".to_string(),
                    Some(Some(m)) => m.to_string(),
                }
            ),
            "SEGMENT_DOWNLOAD_TIMEOUT_MINS: 1 to 5".to_string(),
            "a stalled download would hold the restore past the 15-minute jobs' timeout before it gives up".to_string(),
        )),
    }
}

/// What is wrong with how `.github/actions/setup-bazel/action.yml` restores
/// the repository cache (restore-only), as (found, want, why) triples.
pub(crate) fn repository_restore_problems(content: &str) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    match yaml_value_of(content, "repository-cache") {
        Some(v) if v == "false" => {}
        found => problems.push((
            format!(
                "repository-cache: {}",
                found.as_deref().unwrap_or("unset (true)")
            ),
            "repository-cache: false".to_string(),
            "setup-bazel is restore-only; letting bazel-contrib/setup-bazel touch the repository cache restores legacy keys, saves partial caches, or hangs on stalled downloads".to_string(),
        )),
    }
    let lines: Vec<&str> = content
        .lines()
        .map(strip)
        .filter(|l| !l.starts_with('#'))
        .collect();
    let cache_saves: Vec<&str> = lines
        .iter()
        .filter_map(|l| l.strip_prefix("cache-save:").map(str::trim))
        .collect();
    if cache_saves.is_empty() {
        problems.push((
            "cache-save: unset (true)".to_string(),
            "cache-save: false".to_string(),
            "setup-bazel must never save caches; only .github/workflows/bazel-repo-cache.yaml may save the repository cache".to_string(),
        ));
    } else {
        for v in cache_saves {
            if v != "false" {
                problems.push((
                    format!("cache-save: {}", v),
                    "cache-save: false".to_string(),
                    "setup-bazel must never save caches; only .github/workflows/bazel-repo-cache.yaml may save the repository cache".to_string(),
                ));
            }
        }
    }
    let parsed_steps = parse_composite_cache_steps(content);
    let restore_steps: Vec<&CacheStepInfo> = parsed_steps
        .iter()
        .filter(|s| s.uses.starts_with("actions/cache/restore@"))
        .collect();
    let repo_step = restore_steps
        .iter()
        .copied()
        .find(|s| {
            s.key.as_deref().is_some_and(|k| k.contains("-repository-"))
                || s.path.as_deref().is_some_and(|p| {
                    p.contains("bazel-repo") || p.contains("repo-cache.outputs.path")
                })
        })
        .or_else(|| restore_steps.first().copied());

    match repo_step {
        None => {
            problems.push((
                "no actions/cache/restore step".to_string(),
                "actions/cache/restore of ~/.cache/bazel-repo".to_string(),
                "GitHub-hosted jobs would start with no repository cache at all".to_string(),
            ));
            check_segment_timeout(None, &mut problems);
        }
        Some(st) => {
            match st.if_expr.as_deref() {
                Some(if_expr) if repo_restore_step_guarded(if_expr) => {}
                found => problems.push((
                    format!("restore if: {}", found.unwrap_or("unset (always)")),
                    "restore if: ${{ runner.environment == 'github-hosted' }}".to_string(),
                    "actions/cache/restore must run on all GitHub-hosted jobs (including main) and skip self-hosted queue runners that mount the persistent vitruvian-queue-cache PVC".to_string(),
                )),
            }
            match st.key.as_deref() {
                Some(k) if has_full_repo_hash_key(k) => {}
                found => problems.push((
                    format!("restore key: {}", found.unwrap_or("unset")),
                    "setup-bazel-1-...-repository-full-${{ hashFiles('MODULE.bazel', 'MODULE.bazel.lock', '.bazelversion') }}".to_string(),
                    "setup-bazel must restore the verified `-repository-full-` key keyed on MODULE.bazel, MODULE.bazel.lock, and .bazelversion, never the old partial `-repository-` key".to_string(),
                )),
            }
            let rk_lines = &st.restore_keys;
            let rk_valid = rk_lines.len() == 2
                && rk_lines[0].ends_with("-repository-full-")
                && rk_lines[1].ends_with("-repository-")
                && !rk_lines[1].contains("-repository-full-")
                && rk_lines[0].strip_suffix("full-") == Some(rk_lines[1].as_str());
            if !rk_valid {
                problems.push((
                    format!("restore-keys: {:?}", rk_lines),
                    "[<platform>-repository-full-, <platform>-repository-]".to_string(),
                    "restore-keys must list the `-repository-full-` prefix first and the same-platform legacy `-repository-` fallback last so full entries always win".to_string(),
                ));
            }
            if st.path.as_deref().is_some_and(|p| p.contains("~/")) {
                problems.push((
                    "path: ~/...".to_string(),
                    "path: $HOME/.cache/bazel-repo, absolute, as bazel-repo-cache.yaml saves it".to_string(),
                    "an Actions cache entry's version is a hash of its path strings, so `~/` never matches what bazel-repo-cache.yaml saved: every restore misses".to_string(),
                ));
            }
            check_segment_timeout(st.segment_timeout.as_deref(), &mut problems);
        }
    }
    problems
}

pub(crate) fn gomod_restore_problems(content: &str) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    let parsed_steps = parse_composite_cache_steps(content);
    let gomod_step = parsed_steps.iter().find(|s| {
        s.uses.starts_with("actions/cache/restore@")
            && (s
                .key
                .as_deref()
                .is_some_and(|k| k.contains("bazel-gomod-1-"))
                || s.path
                    .as_deref()
                    .is_some_and(|p| p.contains("bazel-gomod") || p.contains("gomod_path")))
    });
    match gomod_step {
        None => problems.push((
            "no bazel-gomod actions/cache/restore step".to_string(),
            "actions/cache/restore of $HOME/.cache/bazel-gomod".to_string(),
            "GitHub-hosted jobs would download Go modules from proxy.golang.org on every run"
                .to_string(),
        )),
        Some(st) => {
            match st.if_expr.as_deref() {
                Some(if_expr) if repo_restore_step_guarded(if_expr) => {}
                found => problems.push((
                    format!("gomod restore if: {}", found.unwrap_or("unset (always)")),
                    "if: ${{ runner.environment == 'github-hosted' }}".to_string(),
                    "bazel-gomod restore must run only on GitHub-hosted runners".to_string(),
                )),
            }
            let key = st.key.as_deref().unwrap_or("");
            if !key.starts_with("bazel-gomod-1-") || !key.contains("hashFiles(") {
                problems.push((
                    format!("gomod key: {}", if key.is_empty() { "unset" } else { key }),
                    "bazel-gomod-1-<platform>-${{ hashFiles(...) }}".to_string(),
                    "gomod cache key must start with bazel-gomod-1- and hash go.work + go.sum files".to_string(),
                ));
            }
            let key_prefix = key.split("${{ hashFiles(").next().unwrap_or("");
            if st.restore_keys.len() != 1
                || !st.restore_keys[0].ends_with('-')
                || (!key_prefix.is_empty() && st.restore_keys[0] != key_prefix)
            {
                problems.push((
                    format!("gomod restore-keys: {:?}", st.restore_keys),
                    "[bazel-gomod-1-<platform>-]".to_string(),
                    "gomod restore-keys must list the exact same-platform bazel-gomod-1-<platform>- prefix".to_string(),
                ));
            }
            if st.path.as_deref().is_some_and(|p| p.contains("~/")) {
                problems.push((
                    "gomod path: ~/...".to_string(),
                    "path: $HOME/.cache/bazel-gomod".to_string(),
                    "an Actions cache entry's version hashes its path string, so `~/` would miss"
                        .to_string(),
                ));
            }
            check_segment_timeout(st.segment_timeout.as_deref(), &mut problems);
        }
    }
    let use_gomod_step = parsed_steps.iter().find(|s| {
        s.run_text.contains("GO_REPOSITORY_USE_HOST_MODCACHE=1")
            && s.run_text.contains("GOMODCACHE=")
    });
    match use_gomod_step {
        None => problems.push((
            "missing GO_REPOSITORY_USE_HOST_MODCACHE / GOMODCACHE bazelrc".to_string(),
            "common --repo_env=GO_REPOSITORY_USE_HOST_MODCACHE=1 + GOMODCACHE".to_string(),
            "gazelle go_repository will ignore the restored Go module cache without both repo_env flags".to_string(),
        )),
        Some(st) => {
            if !st.if_expr.as_deref().is_some_and(repo_restore_step_guarded) {
                problems.push((
                    format!(
                        "use gomod if: {}",
                        st.if_expr.as_deref().unwrap_or("unset (always)")
                    ),
                    "if: ${{ runner.environment == 'github-hosted' }}".to_string(),
                    "self-hosted runners use their persistent PVC repo contents cache rather than $HOME/.cache/bazel-gomod".to_string(),
                ));
            }
        }
    }
    problems
}

pub(crate) fn debs_restore_problems(content: &str) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    let parsed_steps = parse_composite_cache_steps(content);
    let debs_step = parsed_steps.iter().find(|s| {
        s.uses.starts_with("actions/cache/restore@")
            && (s.key.as_deref().is_some_and(|k| k.contains("ci-debs-1-"))
                || s.path.as_deref().is_some_and(|p| p.contains("ci-debs")))
    });
    match debs_step {
        None => problems.push((
            "no ci-debs actions/cache/restore step".to_string(),
            "actions/cache/restore of $HOME/.cache/ci-debs".to_string(),
            "Ubuntu 26.04 jobs would curl libicu74 and libxml2 .debs from Ubuntu mirrors on every run".to_string(),
        )),
        Some(st) => {
            let norm = st
                .if_expr
                .as_deref()
                .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ").replace('"', "'"))
                .unwrap_or_default();
            if !norm.contains("runner.os == 'Linux'")
                || !norm.contains("steps.ci-debs.outputs.needed == 'true'")
                || norm.contains("||")
            {
                problems.push((
                    format!("debs restore if: {}", st.if_expr.as_deref().unwrap_or("unset")),
                    "runner.os == 'Linux' && steps.ci-debs.outputs.needed == 'true'".to_string(),
                    "ci-debs restore must run only on Linux runners that lack libxml2.so.2".to_string(),
                ));
            }
            let key = st.key.as_deref().unwrap_or("");
            if !key.starts_with("ci-debs-1-linux-x64-") {
                problems.push((
                    format!("debs key: {}", if key.is_empty() { "unset" } else { key }),
                    "ci-debs-1-linux-x64-<sha256s>".to_string(),
                    "ci-debs restore key must use the ci-debs-1-linux-x64- prefix".to_string(),
                ));
            }
            if st.path.as_deref().is_some_and(|p| p.contains("~/")) {
                problems.push((
                    "debs path: ~/...".to_string(),
                    "path: $HOME/.cache/ci-debs".to_string(),
                    "an Actions cache entry's version hashes its path string, so `~/` would miss".to_string(),
                ));
            }
        }
    }
    problems
}

fn normalize_platform_token(s: &str) -> String {
    s.replace(
        "${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}",
        "<platform>",
    )
    .replace("${{ env.PLATFORM }}", "<platform>")
    .replace("${platform}", "<platform>")
}

/// How many non-comment `key:` lines in `content` contain `needle`.
fn key_lines_containing(content: &str, needle: &str) -> usize {
    content
        .lines()
        .map(strip)
        .filter(|s| !s.starts_with('#') && s.starts_with("key:") && s.contains(needle))
        .count()
}

/// The save side of the warm caches must use the restore side's key prefixes.
///
/// `.github/actions/bazel-repo-cache-keys/action.yml` is the one definition of
/// the repository and Go module keys: the warm composite looks them up and
/// saves them as `${{ env.REPO_KEY }}` / `${{ env.GOMOD_KEY }}` (read from that
/// action's outputs), and bazel-repo-cache.yaml's warm-macos-gate checks the
/// same outputs before it lets warm-macos-save take a Mac. The ci-debs key
/// stays in the warm composite.
pub(crate) fn warm_restore_prefix_problems(
    setup_bazel_yml: &str,
    keys_yml: &str,
    warm_yml: &str,
) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    let setup_norm = normalize_platform_token(setup_bazel_yml);
    let keys_norm = normalize_platform_token(keys_yml);
    let warm_norm = normalize_platform_token(warm_yml);
    let warm_uses_keys = warm_norm.lines().map(strip).any(|l| {
        !l.starts_with('#')
            && l.trim_start_matches("- ") == "uses: ./.github/actions/bazel-repo-cache-keys"
    });
    if !warm_uses_keys {
        problems.push((
            "bazel-repo-cache-warm does not use ./.github/actions/bazel-repo-cache-keys".to_string(),
            "uses: ./.github/actions/bazel-repo-cache-keys".to_string(),
            "the warm composite must read its repository and gomod keys from the one keys action the warm-macos gate also uses".to_string(),
        ));
    }
    for (prefix, output, env_key) in [
        (
            "setup-bazel-1-<platform>-repository-full-",
            "repo-key=",
            "${{ env.REPO_KEY }}",
        ),
        (
            "bazel-gomod-1-<platform>-",
            "gomod-key=",
            "${{ env.GOMOD_KEY }}",
        ),
    ] {
        let in_setup = key_lines_containing(&setup_norm, prefix) > 0;
        let keys_defs = keys_norm
            .lines()
            .map(strip)
            .filter(|l| !l.starts_with('#') && l.contains(&format!("{output}{prefix}")))
            .count();
        let warm_key_count = key_lines_containing(&warm_norm, env_key);
        if !in_setup || keys_defs != 1 || warm_key_count < 2 {
            problems.push((
                format!(
                    "{prefix} (setup={in_setup}, keys_action={keys_defs}, warm {env_key} keys={warm_key_count})"
                ),
                format!("{prefix} in setup-bazel restore, once as {output} in bazel-repo-cache-keys, and {env_key} on warm lookup+save"),
                "cache key prefixes drifted between bazel-repo-cache-keys/bazel-repo-cache-warm (save) and setup-bazel (restore)".to_string(),
            ));
        }
    }
    let prefix = "ci-debs-1-linux-x64-";
    let in_setup = key_lines_containing(&setup_norm, prefix) > 0;
    let warm_key_count = key_lines_containing(&warm_norm, prefix);
    if !in_setup || warm_key_count < 2 {
        problems.push((
            format!("{prefix} (setup={in_setup}, warm_keys={warm_key_count})"),
            format!("{prefix} in setup-bazel restore and warm lookup+save"),
            "cache key prefixes drifted between bazel-repo-cache-warm (save) and setup-bazel (restore)".to_string(),
        ));
    }
    problems
}

/// The warm and restore cache paths are pinned, because an Actions cache
/// entry's version is sha256("<path>|<compression>|1.0"): a path that changes
/// on one side only makes every restore miss, and the warm-macos gate
/// (bazel-repo-cache.yaml) compares the version bazel-repo-cache-keys computes
/// from its path. So setup-bazel restores from `$HOME/.cache/bazel-{repo,gomod}`,
/// the keys action defines the same paths and hashes exactly those into its
/// versions, and the warm composite saves from the keys action's paths.
pub(crate) fn warm_cache_path_problems(
    setup_bazel_yml: &str,
    keys_yml: &str,
    warm_yml: &str,
) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    let lines = |c: &str| -> Vec<String> {
        c.lines()
            .map(strip)
            .filter(|l| !l.starts_with('#'))
            .map(str::to_string)
            .collect()
    };
    let (setup_l, keys_l, warm_l) = (lines(setup_bazel_yml), lines(keys_yml), lines(warm_yml));
    let has = |ls: &[String], want: &str| ls.iter().any(|l| l == want);
    let count = |ls: &[String], want: &str| ls.iter().filter(|l| *l == want).count();
    let required: [(&str, &[String], &str); 18] = [
        (
            "setup-bazel",
            &setup_l,
            "echo \"path=${HOME}/.cache/bazel-repo\"",
        ),
        (
            "setup-bazel",
            &setup_l,
            "echo \"gomod_path=${HOME}/.cache/bazel-gomod\"",
        ),
        (
            "setup-bazel",
            &setup_l,
            "path: ${{ steps.repo-cache.outputs.path }}",
        ),
        (
            "setup-bazel",
            &setup_l,
            "path: ${{ steps.repo-cache.outputs.gomod_path }}",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "home=\"${HOME_INPUT:-$HOME}\"",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "repo_path=\"${home}/.cache/bazel-repo\"",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "gomod_path=\"${home}/.cache/bazel-gomod\"",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "CACHE_COMPRESSION: zstd-without-long",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "CACHE_VERSION_SALT: \"1.0\"",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "\"$1|${CACHE_COMPRESSION}|${CACHE_VERSION_SALT}\"",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "repo_version=\"$(cache_version \"$repo_path\")\"",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "gomod_version=\"$(cache_version \"$gomod_path\")\"",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "echo \"repo-path=${repo_path}\"",
        ),
        (
            "bazel-repo-cache-keys",
            &keys_l,
            "echo \"gomod-path=${gomod_path}\"",
        ),
        (
            "bazel-repo-cache-warm",
            &warm_l,
            "REPO_PATH_INPUT: ${{ steps.keys.outputs.repo-path }}",
        ),
        (
            "bazel-repo-cache-warm",
            &warm_l,
            "GOMOD_PATH_INPUT: ${{ steps.keys.outputs.gomod-path }}",
        ),
        ("bazel-repo-cache-warm", &warm_l, "REPO=\"${REPO_PATH}\""),
        ("bazel-repo-cache-warm", &warm_l, "GOMOD=\"${GOMOD_PATH}\""),
    ];
    for (file, ls, want) in required {
        if !has(ls, want) {
            problems.push((
                format!("{file}: missing `{want}`"),
                want.to_string(),
                "the warm and restore cache paths (and the version the warm-macos gate hashes from them) drifted".to_string(),
            ));
        }
    }
    // Every warm lookup and save of these two caches uses those paths.
    let warm_paths: Vec<&String> = warm_l
        .iter()
        .filter(|l| l.starts_with("path:"))
        .filter(|l| {
            l.contains("REPO")
                || l.contains("GOMOD")
                || l.contains("bazel-repo")
                || l.contains("bazel-gomod")
        })
        .collect();
    let bad: Vec<&&String> = warm_paths
        .iter()
        .filter(|l| l.as_str() != "path: ${{ env.REPO }}" && l.as_str() != "path: ${{ env.GOMOD }}")
        .collect();
    let (repo_n, gomod_n) = (
        count(&warm_l, "path: ${{ env.REPO }}"),
        count(&warm_l, "path: ${{ env.GOMOD }}"),
    );
    if !bad.is_empty() || repo_n < 2 || gomod_n < 2 {
        problems.push((
            format!("bazel-repo-cache-warm cache paths: other={bad:?} env.REPO={repo_n} env.GOMOD={gomod_n}"),
            "path: ${{ env.REPO }} / ${{ env.GOMOD }} on every lookup and save".to_string(),
            "warm must save from the paths the keys action hashes into the cache versions".to_string(),
        ));
    }
    problems
}

pub(crate) fn parse_go_work_use_dirs(go_work_content: &str) -> Vec<String> {
    let mut dirs = Vec::new();
    let mut in_use_block = false;
    for raw in go_work_content.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if in_use_block {
            if line == ")" {
                in_use_block = false;
                continue;
            }
            dirs.push(unquote(line).to_string());
            continue;
        }
        if let Some(rest) = line.strip_prefix("use") {
            let rest = rest.trim();
            if rest == "(" {
                in_use_block = true;
            } else if !rest.is_empty()
                && (line == "use" || line.starts_with("use ") || line.starts_with("use\t"))
            {
                dirs.push(unquote(rest).to_string());
            }
        }
    }
    dirs
}

fn extract_quoted_args_in_hash_files(line: &str) -> Option<Vec<String>> {
    let start = line.find("hashFiles(")?;
    let rest = &line[start + "hashFiles(".len()..];
    let end = rest.find(')')?;
    let inner = &rest[..end];
    let mut out = Vec::new();
    for part in inner.split(',') {
        let arg = unquote(part.trim());
        if !arg.is_empty() {
            out.push(arg.to_string());
        }
    }
    Some(out)
}

pub(crate) fn expected_gomod_hash_paths(go_work_content: &str) -> BTreeSet<String> {
    let mut expected: BTreeSet<String> = ["go.work".to_string(), "go.work.sum".to_string()]
        .into_iter()
        .collect();
    for dir in parse_go_work_use_dirs(go_work_content) {
        let clean = dir.trim_start_matches("./").trim_end_matches('/');
        if clean == "." || clean.is_empty() {
            expected.insert("go.sum".to_string());
        } else {
            expected.insert(format!("{clean}/go.sum"));
        }
    }
    expected
}

pub(crate) fn gomod_hash_files_problems(
    go_work_content: &str,
    setup_bazel_yml: &str,
    keys_yml: &str,
) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    let expected = expected_gomod_hash_paths(go_work_content);

    let setup_args = setup_bazel_yml
        .lines()
        .map(strip)
        .filter(|l| !l.starts_with('#'))
        .find(|l| l.contains("bazel-gomod-1-") && l.contains("hashFiles("))
        .and_then(extract_quoted_args_in_hash_files);
    let keys_args = keys_yml
        .lines()
        .map(strip)
        .filter(|l| !l.starts_with('#'))
        .find(|l| l.starts_with("GOMOD_HASH_INPUT:") && l.contains("hashFiles("))
        .and_then(extract_quoted_args_in_hash_files);

    for (label, found_opt) in [
        ("setup-bazel", &setup_args),
        ("bazel-repo-cache-keys", &keys_args),
    ] {
        match found_opt {
            None => problems.push((
                format!("{label}: missing gomod hashFiles(...)"),
                format!("{} paths matching go.work", expected.len()),
                "bazel-gomod key must hash go.work, go.work.sum, and every go.sum listed in go.work".to_string(),
            )),
            Some(args) => {
                let actual: BTreeSet<String> = args.iter().cloned().collect();
                let missing: Vec<&String> = expected.difference(&actual).collect();
                let extra: Vec<&String> = actual.difference(&expected).collect();
                if !missing.is_empty() || !extra.is_empty() {
                    problems.push((
                        format!("{label}: missing={missing:?} extra={extra:?}"),
                        "exact match with go.work use entries".to_string(),
                        "bazel-gomod hashFiles list drifted from go.work use modules".to_string(),
                    ));
                }
            }
        }
    }
    if let (Some(a), Some(b)) = (&setup_args, &keys_args) {
        if a != b {
            problems.push((
                "setup-bazel != bazel-repo-cache-keys hashFiles order/list".to_string(),
                "identical hashFiles(...) arguments".to_string(),
                "Actions hashFiles() hashes files in argument order, so setup-bazel and the keys action must list the exact same order".to_string(),
            ));
        }
    }
    problems
}

pub(crate) fn warm_workflow_gomod_paths_problems(
    go_work_content: &str,
    workflow_yml: &str,
) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    let expected = expected_gomod_hash_paths(go_work_content);
    for event in ["push", "pull_request"] {
        let (paths, has_ignore) = extract_event_paths(workflow_yml, event);
        if has_ignore {
            problems.push((
                format!("on.{event}.paths-ignore"),
                "paths: filter covering all go.work go.sum files".to_string(),
                "bazel-repo-cache.yaml must use paths: (not paths-ignore) so Go module updates trigger cache verification and saving".to_string(),
            ));
        }
        if paths.is_empty() {
            problems.push((
                format!("on.{event}.paths missing"),
                "paths: covering go.work, go.work.sum, and every go.sum".to_string(),
                format!("bazel-repo-cache.yaml on.{event}.paths is empty"),
            ));
            continue;
        }
        let missing: Vec<String> = expected
            .iter()
            .filter(|cand| !workflow_paths_match(&paths, cand))
            .cloned()
            .collect();
        if !missing.is_empty() {
            problems.push((
                format!("on.{event}.paths unmatched={missing:?}"),
                "matches every go.work / go.sum in bazel-gomod key".to_string(),
                format!(
                    "on.{event}.paths in bazel-repo-cache.yaml does not match all Go module files hashed by the gomod cache key"
                ),
            ));
        }
    }
    problems
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MacosBazelJob {
    job_id: String,
    uses_macos_app_config: bool,
    targets: Vec<String>,
}

fn join_shell_continuations(lines: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    for raw in lines {
        let line = raw.trim_end_matches('\r');
        if let Some(body) = line.trim_end().strip_suffix('\\') {
            buf.push_str(body);
            buf.push(' ');
            continue;
        }
        buf.push_str(line);
        out.push(std::mem::take(&mut buf));
    }
    if !buf.is_empty() {
        out.push(buf);
    }
    out
}

fn parse_macos_bazel_jobs(workflow_yml: &str) -> Vec<MacosBazelJob> {
    let mut in_jobs = false;
    let mut job_indent: Option<usize> = None;
    let mut current_id: Option<String> = None;
    let mut current_lines: Vec<String> = Vec::new();
    let mut raw_jobs: Vec<(String, Vec<String>)> = Vec::new();

    for raw in workflow_yml.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = strip(line);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        if ind == 0 {
            if let Some(id) = current_id.take() {
                raw_jobs.push((id, std::mem::take(&mut current_lines)));
            }
            in_jobs = trimmed == "jobs:";
            job_indent = None;
            continue;
        }
        if !in_jobs {
            continue;
        }
        if job_indent.is_none() {
            job_indent = Some(ind);
        }
        if Some(ind) == job_indent && trimmed.ends_with(':') {
            if let Some(id) = current_id.take() {
                raw_jobs.push((id, std::mem::take(&mut current_lines)));
            }
            current_id = Some(trimmed.trim_end_matches(':').to_string());
            continue;
        }
        if current_id.is_some() {
            current_lines.push(line.to_string());
        }
    }
    if let Some(id) = current_id.take() {
        raw_jobs.push((id, current_lines));
    }

    let mut units = Vec::new();
    for (job_id, lines) in raw_jobs {
        let runs_on = lines
            .iter()
            .find_map(|l| {
                let s = strip(l);
                s.strip_prefix("runs-on:")
                    .map(|v| strip_yaml_inline_comment(v.trim()).to_ascii_lowercase())
            })
            .unwrap_or_default();
        if !(runs_on.contains("xcode-") || runs_on.contains("macos-")) {
            continue;
        }

        let mut saw_macos_app = false;
        let mut saw_other_config = false;
        let mut targets = Vec::new();
        let mut seen_targets = BTreeSet::new();

        for logical in join_shell_continuations(&lines) {
            let trimmed = logical.trim_start();
            if trimmed.starts_with('#') {
                continue;
            }
            let code = strip_yaml_inline_comment(&logical);
            let mut rest = code;
            while let Some(pos) = rest.find("--config=") {
                let after = &rest[pos + "--config=".len()..];
                let val: String = after
                    .chars()
                    .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | ')'))
                    .collect();
                match val.as_str() {
                    "macos-app" => saw_macos_app = true,
                    "remotecache-ci" | "remote" | "" => {}
                    _ => saw_other_config = true,
                }
                rest = after;
            }
            for args in super::labels::bazel_command_args(code) {
                for label in super::labels::labels_in(&args) {
                    if seen_targets.insert(label.clone()) {
                        targets.push(label);
                    }
                }
            }
        }

        units.push(MacosBazelJob {
            job_id,
            uses_macos_app_config: saw_macos_app && !saw_other_config,
            targets,
        });
    }
    units
}

fn extract_job_targets(workflow_yml: &str, job_id: &str) -> Vec<String> {
    let mut in_jobs = false;
    let mut job_indent: Option<usize> = None;
    let mut in_target_job = false;
    let mut targets_indent: Option<usize> = None;
    let mut out = Vec::new();

    for raw in workflow_yml.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = strip(line);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        if ind == 0 {
            in_jobs = trimmed == "jobs:";
            job_indent = None;
            in_target_job = false;
            targets_indent = None;
            continue;
        }
        if !in_jobs {
            continue;
        }
        if job_indent.is_none() {
            job_indent = Some(ind);
        }
        if Some(ind) == job_indent {
            in_target_job = trimmed == format!("{job_id}:");
            targets_indent = None;
            continue;
        }
        if !in_target_job {
            continue;
        }
        if let Some(ti) = targets_indent {
            if ind > ti {
                for tok in strip_yaml_inline_comment(trimmed).split_whitespace() {
                    let clean = unquote(tok);
                    if clean.starts_with("//") {
                        out.push(clean.to_string());
                    }
                }
                continue;
            }
            targets_indent = None;
        }
        if let Some(rest) = trimmed.strip_prefix("targets:") {
            let v = strip_yaml_inline_comment(rest.trim());
            if v == "|" || v == ">" || v.is_empty() {
                targets_indent = Some(ind);
            } else {
                for tok in unquote(v).split_whitespace() {
                    let clean = unquote(tok);
                    if clean.starts_with("//") {
                        out.push(clean.to_string());
                    }
                }
            }
        }
    }
    out
}

/// The workflow with the steps of ci.yaml's `macos-build` job.
const MACOS_BUILD_WORKFLOW: &str = "_macos-build.yaml";

pub(crate) fn macos_warm_coverage_problems(
    presubmit_yml: &str,
    macos_build_yml: &str,
    warm_wf_yml: &str,
) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    let verify_targets = extract_job_targets(warm_wf_yml, "warm-macos-verify");
    let save_targets = extract_job_targets(warm_wf_yml, "warm-macos-save");

    if verify_targets.is_empty() || save_targets.is_empty() {
        problems.push((
            format!(
                "warm-macos-verify={} warm-macos-save={}",
                verify_targets.len(),
                save_targets.len()
            ),
            "non-empty targets in both warm-macos-verify and warm-macos-save".to_string(),
            "macOS warm jobs must declare targets to warm and offline-verify".to_string(),
        ));
        return problems;
    }
    if verify_targets != save_targets {
        problems.push((
            "warm-macos-verify != warm-macos-save targets".to_string(),
            "identical macOS warm targets".to_string(),
            "warm-macos-verify and warm-macos-save target lists drifted".to_string(),
        ));
    }

    let warm_set: BTreeSet<&str> = save_targets.iter().map(String::as_str).collect();
    for (workflow_name, workflow_yml) in [
        ("presubmit.yaml", presubmit_yml),
        (MACOS_BUILD_WORKFLOW, macos_build_yml),
    ] {
        for job in parse_macos_bazel_jobs(workflow_yml) {
            if !job.uses_macos_app_config || job.targets.is_empty() {
                continue;
            }
            let missing: Vec<&str> = job
                .targets
                .iter()
                .map(String::as_str)
                .filter(|t| !warm_set.contains(*t))
                .collect();
            if !missing.is_empty() {
                problems.push((
                    format!("{}:{} missing {:?}", workflow_name, job.job_id, missing),
                    "all --config=macos-app macOS job targets in warm-macos-{verify,save}"
                        .to_string(),
                    format!(
                        "macOS job {} in {} uses --config=macos-app but has targets absent from bazel-repo-cache.yaml darwin warm list",
                        job.job_id, workflow_name
                    ),
                ));
            }
        }
    }
    problems
}

/// The `uses:` and `if:` of every step in a composite action, in order.
fn composite_steps(content: &str) -> Vec<(String, Option<String>)> {
    let mut steps: Vec<(String, Option<String>)> = Vec::new();
    let mut step_indent: Option<usize> = None;
    for raw in content.lines() {
        let line = raw.trim_end_matches('\r');
        let s = strip(line);
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        if let Some(rest) = s.strip_prefix("- ") {
            if step_indent.is_none() || step_indent == Some(ind) {
                step_indent = Some(ind);
                steps.push((String::new(), None));
                apply_step_key(steps.last_mut().unwrap(), rest);
                continue;
            }
        }
        if let (Some(si), Some(last)) = (step_indent, steps.last_mut()) {
            if ind == si + 2 {
                apply_step_key(last, s);
            } else if ind <= si && !s.starts_with("- ") {
                step_indent = None;
            }
        }
    }
    steps
}

fn apply_step_key(step: &mut (String, Option<String>), kv: &str) {
    if let Some(v) = kv.strip_prefix("uses:") {
        step.0 = v.split('#').next().unwrap_or("").trim().to_string();
    } else if let Some(v) = kv.strip_prefix("if:") {
        step.1 = Some(v.split(" #").next().unwrap_or("").trim().to_string());
    }
}

/// (found, wanted, why) for each way the LLVM composite's restore steps stop
/// honouring the save decision. Empty when both branch on `readonly`.
pub(crate) fn llvm_restore_branch_problems(content: &str) -> Vec<(String, String, String)> {
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace('"', "'")
    };
    let mut problems = Vec::new();
    let steps = composite_steps(content);
    let checks: &[(&str, &str, &str)] = &[
        (
            "actions/cache@",
            "steps.mode.outputs.readonly != 'true'",
            "the read+write restore does not branch on the save decision, so it saves wherever its `if:` lets it run -- MAY_SAVE is computed and then ignored",
        ),
        (
            "actions/cache/restore@",
            "steps.mode.outputs.readonly == 'true' && runner.environment == 'github-hosted'",
            "the read-only restore must branch on the save decision (or a job barred from saving ends up with no restore, or with both) and run only on GitHub-hosted runners: a self-hosted queue runner keeps the extracted toolchain on its shared volume, so the 2.3 GB download is thrown away after a median 197 s on the home line (27 queue plan jobs, 2026-11-16)",
        ),
    ];
    for (uses, want, why) in checks {
        let matching: Vec<&(String, Option<String>)> =
            steps.iter().filter(|(u, _)| u.starts_with(uses)).collect();
        if matching.len() != 1 {
            problems.push((
                format!("{} {} step(s)", matching.len(), uses.trim_end_matches('@')),
                format!("exactly 1, if: {}", want),
                why.to_string(),
            ));
            continue;
        }
        let got = matching[0].1.as_deref().map(norm).unwrap_or_default();
        let got_bare = got
            .trim_start_matches("${{")
            .trim_end_matches("}}")
            .trim()
            .to_string();
        if got_bare != *want {
            problems.push((
                if got.is_empty() {
                    "no if:".to_string()
                } else {
                    format!("if: {}", got)
                },
                format!("if: {}", want),
                why.to_string(),
            ));
        }
    }
    let mode_reads_may_save = content.contains("$MAY_SAVE");
    if !mode_reads_may_save {
        problems.push((
            "MAY_SAVE unused".to_string(),
            "mode step reads $MAY_SAVE".to_string(),
            "the mode step no longer consults MAY_SAVE, so readonly no longer follows the main-and-GitHub-hosted guard".to_string(),
        ));
    }
    problems
}

/// The `path:` lines of `actions/cache` steps that name the runner's temp
/// folder. A cache is only found again under the same path, and that folder is
/// another one on the merge queue's runner: what `main` saves there, the queue
/// never restores. A path that reaches the step through an output or a variable
/// is not seen.
fn runner_temp_cache_lines(content: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut in_cache_step = false;
    let mut path_indent: Option<usize> = None;
    let raw: Vec<&str> = content.lines().collect();
    let lines: Vec<&str> = raw.iter().map(|l| strip(l)).collect();
    for (i, s) in lines.iter().enumerate() {
        if s.starts_with("- ") {
            // The step's `uses:` can come after its `name:`, `id:` and `if:`.
            in_cache_step = lines[i..]
                .iter()
                .enumerate()
                .take_while(|(j, l)| *j == 0 || !l.starts_with("- "))
                .any(|(_, l)| {
                    l.trim_start_matches("- ")
                        .starts_with("uses: actions/cache")
                });
        }
        if s.is_empty() {
            continue;
        }
        // The value is on the line of `path:` or on the deeper ones under it.
        if s.starts_with("path:") {
            path_indent = Some(indent(raw[i]));
        } else if path_indent.is_some_and(|p| indent(raw[i]) <= p) {
            path_indent = None;
        }
        let value = match s
            .strip_prefix("with: {")
            .and_then(|w| w.split_once("path:"))
        {
            // Up to the comma that ends the value, not one inside `${{ }}`.
            Some((_, rest)) => rest
                .match_indices(',')
                .map(|(at, _)| &rest[..at])
                .find(|v| v.matches("${{").count() == v.matches("}}").count())
                .unwrap_or(rest),
            None if path_indent.is_some() => s,
            None => "",
        };
        let temp = value.contains("runner.temp") || value.contains("RUNNER_TEMP");
        // Only the fallback for a map that is kept under a git ref.
        if in_cache_step && temp && !s.starts_with('#') && !s.contains("pipeline-rdeps-map.json") {
            found.push(i + 1);
        }
    }
    found
}

pub fn check_cache_save(ctx: &Context) {
    let actions_dir = format!("{}/.github/actions", ctx.root);
    let mut ok = true;

    // 1. setup-bazel/action.yml is restore-only (never saves; restores -repository-full-, gomod, and debs on hosted runners).
    let setup_rel = ".github/actions/setup-bazel/action.yml";
    let setup_content_opt =
        fs::read_to_string(format!("{}/setup-bazel/action.yml", actions_dir)).ok();
    match setup_content_opt.as_deref() {
        Some(content) => {
            for (found, want, why) in repository_restore_problems(content) {
                ctx.emit_fail(
                    "cachesave", setup_rel, &found, &want, &why,
                    "keep setup-bazel restore-only (cache-save: false, repository-cache: false) and restore -repository-full- on GitHub-hosted runners",
                );
                ok = false;
            }
            for (found, want, why) in gomod_restore_problems(content) {
                ctx.emit_fail(
                    "cachesave", setup_rel, &found, &want, &why,
                    "restore bazel-gomod-1- on GitHub-hosted runners only and wire GO_REPOSITORY_USE_HOST_MODCACHE=1 + GOMODCACHE",
                );
                ok = false;
            }
            for (found, want, why) in debs_restore_problems(content) {
                ctx.emit_fail(
                    "cachesave", setup_rel, &found, &want, &why,
                    "restore ci-debs-1-linux-x64- on Linux runners lacking libxml2.so.2 before installing it",
                );
                ok = false;
            }
            if saves_bazel_repo_cache(content) {
                ctx.emit_fail(
                    "cachesave",
                    setup_rel,
                    "actions/cache save of warm-owned cache",
                    "actions/cache/restore only",
                    "setup-bazel must never save bazel-repo, bazel-gomod, or ci-debs",
                    "remove actions/cache or actions/cache/save of bazel-repo/bazel-gomod/ci-debs",
                );
                ok = false;
            }
        }
        None => {
            ctx.emit_fail(
                "cachesave",
                setup_rel,
                "missing",
                "restore-only setup-bazel",
                "the shared setup-bazel composite is missing",
                "restore .github/actions/setup-bazel/action.yml",
            );
            ok = false;
        }
    }

    let warm_comp_rel = ".github/actions/bazel-repo-cache-warm/action.yml";
    let keys_rel = ".github/actions/bazel-repo-cache-keys/action.yml";
    let warm_content_opt =
        fs::read_to_string(format!("{}/bazel-repo-cache-warm/action.yml", actions_dir)).ok();
    let keys_content_opt =
        fs::read_to_string(format!("{}/bazel-repo-cache-keys/action.yml", actions_dir)).ok();
    if keys_content_opt.is_none() {
        ctx.emit_fail(
            "cachesave",
            keys_rel,
            "missing",
            "the one definition of the repository and gomod cache keys",
            "bazel-repo-cache-warm and the warm-macos gate read their keys from this action",
            "restore .github/actions/bazel-repo-cache-keys/action.yml",
        );
        ok = false;
    }
    if let (Some(setup_c), Some(keys_c), Some(warm_c)) = (
        setup_content_opt.as_deref(),
        keys_content_opt.as_deref(),
        warm_content_opt.as_deref(),
    ) {
        for (found, want, why) in warm_restore_prefix_problems(setup_c, keys_c, warm_c) {
            ctx.emit_fail(
                "cachesave",
                warm_comp_rel,
                &found,
                &want,
                &why,
                "align key prefixes between bazel-repo-cache-keys/action.yml (used by bazel-repo-cache-warm) and setup-bazel/action.yml",
            );
            ok = false;
        }
        for (found, want, why) in warm_cache_path_problems(setup_c, keys_c, warm_c) {
            ctx.emit_fail(
                "cachesave",
                keys_rel,
                &found,
                &want,
                &why,
                "keep $HOME/.cache/bazel-{repo,gomod} identical in setup-bazel, bazel-repo-cache-keys (paths and versions) and bazel-repo-cache-warm",
            );
            ok = false;
        }
        if let Ok(go_work_c) = fs::read_to_string(format!("{}/go.work", ctx.root)) {
            for (found, want, why) in gomod_hash_files_problems(&go_work_c, setup_c, keys_c) {
                ctx.emit_fail(
                    "cachesave",
                    keys_rel,
                    &found,
                    &want,
                    &why,
                    "keep bazel-gomod hashFiles(...) identical in setup-bazel and bazel-repo-cache-keys and matching go.work use entries",
                );
                ok = false;
            }
        }
    }

    // 1a. llvm-cache-restore/action.yml saves only on GitHub-hosted main.
    let llvm_rel = ".github/actions/llvm-cache-restore/action.yml";
    match fs::read_to_string(format!("{}/llvm-cache-restore/action.yml", actions_dir)) {
        Ok(content) => {
            match yaml_value_of(&content, "MAY_SAVE") {
                Some(v) if cache_save_expr_guarded(&v) => {}
                found => {
                    ctx.emit_fail(
                        "cachesave", llvm_rel, found.as_deref().unwrap_or("unset"),
                        "main && github-hosted",
                        "LLVM caches would be saved from merge-queue/PR refs or self-hosted runners",
                        "set 'MAY_SAVE: ${{ github.ref == 'refs/heads/main' && runner.environment == 'github-hosted' }}'",
                    );
                    ok = false;
                }
            }
            for problem in llvm_restore_branch_problems(&content) {
                ctx.emit_fail(
                    "cachesave", llvm_rel, &problem.0, &problem.1, &problem.2,
                    "branch both restore steps on steps.mode.outputs.readonly: `!= 'true'` on actions/cache, `== 'true'` on actions/cache/restore",
                );
                ok = false;
            }
        }
        Err(_) => {
            ctx.emit_fail(
                "cachesave", llvm_rel, "missing", "guarded save",
                "the shared LLVM cache composite is gone, so nothing bounds where its caches are saved",
                "restore .github/actions/llvm-cache-restore/action.yml",
            );
            ok = false;
        }
    }

    // 2. No other workflow or action bypasses setup-bazel or saves warm-owned caches.
    let warm_rel = ".github/workflows/bazel-repo-cache.yaml";
    if let Ok(warm_wf_c) = fs::read_to_string(format!("{}/{}", ctx.root, warm_rel)) {
        if let Ok(go_work_c) = fs::read_to_string(format!("{}/go.work", ctx.root)) {
            for (found, want, why) in warm_workflow_gomod_paths_problems(&go_work_c, &warm_wf_c) {
                ctx.emit_fail(
                    "cachesave",
                    warm_rel,
                    &found,
                    &want,
                    &why,
                    "cover go.work, go.work.sum, and every go.sum in bazel-repo-cache.yaml push and pull_request paths:",
                );
                ok = false;
            }
        }
        let presubmit_c =
            fs::read_to_string(format!("{}/.github/workflows/presubmit.yaml", ctx.root))
                .unwrap_or_default();
        let macos_c = fs::read_to_string(format!(
            "{}/.github/workflows/{MACOS_BUILD_WORKFLOW}",
            ctx.root
        ))
        .unwrap_or_default();
        if !presubmit_c.is_empty() || !macos_c.is_empty() {
            for (found, want, why) in
                macos_warm_coverage_problems(&presubmit_c, &macos_c, &warm_wf_c)
            {
                ctx.emit_fail(
                    "cachesave",
                    warm_rel,
                    &found,
                    &want,
                    &why,
                    "add the missing --config=macos-app targets to both warm-macos-verify and warm-macos-save in bazel-repo-cache.yaml",
                );
                ok = false;
            }
        }
    }
    let mut files = list_workflows(&ctx.workflows_dir);
    if let Ok(rd) = fs::read_dir(&actions_dir) {
        for entry in rd.flatten() {
            for f in ["action.yml", "action.yaml"] {
                let p = entry.path().join(f);
                if p.is_file() {
                    files.push(p.to_string_lossy().to_string());
                }
            }
        }
    }
    files.sort();
    for f in &files {
        let rel = ctx.rel(f);
        let content = match fs::read_to_string(f) {
            Ok(c) => c,
            Err(_) => continue,
        };
        if rel != ".github/actions/setup-go/action.yml" && rel != ".github/actions/pins/action.yml"
        {
            for (line, found) in raw_setup_go_problems(&content) {
                let loc = format!("{}:{}", rel, line);
                ctx.emit_fail(
                    "cachesave",
                    &loc,
                    &found,
                    "cache: false",
                    &format!(
                        "{} uses actions/setup-go without cache: false (defaults to true and writes Go cache from non-main refs)",
                        loc
                    ),
                    "set cache: false in with:, or use ./.github/actions/setup-go (the main-only composite)",
                );
                ok = false;
            }
        }
        for line in runner_temp_cache_lines(&content) {
            ctx.emit_fail(
                "cachesave",
                &format!("{rel}:{line}"),
                "a cache path under runner.temp",
                "a path in the checkout, or under $HOME",
                "that folder differs between GitHub's runners and the merge queue's, so the queue never finds the cache",
                "cache a folder in the checkout, such as .gitops-charts",
            );
            ok = false;
        }
        if rel == setup_rel || rel == warm_rel || rel == warm_comp_rel {
            continue;
        }
        if uses_setup_bazel_directly(&content) {
            ctx.emit_fail(
                "cachesave",
                &rel,
                "bazel-contrib/setup-bazel",
                "./.github/actions/setup-bazel",
                "calls setup-bazel directly instead of the restore-only composite action",
                "use './.github/actions/setup-bazel' instead",
            );
            ok = false;
        }
        if saves_bazel_repo_cache(&content) {
            ctx.emit_fail(
                "cachesave",
                &rel,
                "actions/cache save of bazel-repo",
                "only bazel-repo-cache.yaml / bazel-repo-cache-warm",
                "only bazel-repo-cache.yaml and its warm composite may save the Bazel repository cache",
                "remove actions/cache or actions/cache/save on the Bazel repo cache path; use actions/cache/restore",
            );
            ok = false;
        }
        if rel != ".github/actions/pins/action.yml"
            && rel != ".github/actions/llvm-cache-restore/action.yml"
        {
            for (found, want) in non_main_cache_write_problems(&content) {
                ctx.emit_fail(
                    "cachesave",
                    &rel,
                    found,
                    want,
                    "cache write runs on non-main ref",
                    "guard cache writes with github.ref == 'refs/heads/main' or use actions/cache/restore",
                );
                ok = false;
            }
        }
        if rel != ".github/actions/pins/action.yml" {
            for (found, want, why) in go_cache_save_problems(&content) {
                ctx.emit_fail(
                    "cachesave",
                    &rel,
                    &found,
                    &want,
                    &why,
                    "use ./.github/actions/setup-go, or guard the Go cache save with github.ref == 'refs/heads/main'",
                );
                ok = false;
            }
        }
    }

    if ok {
        ctx.emit_ok(
            "cachesave", ".github", "bazel-repo-cache.yaml only", "-repository-full-",
            "only bazel-repo-cache.yaml saves the Bazel repository cache; setup-bazel and all other workflows restore only",
        );
    }
}

// ---------------------------------------------------------------------------
// CHECK: CI Go module fetches fall back when proxy.golang.org fails
// ---------------------------------------------------------------------------
//
// gazelle's go_repository fetches every go.mod dependency with `go mod
// download` (its fetch_repo tool), outside Bazel's downloader, so Bazel's
// retry flags and the restored repository cache never cover it. On 2026-11-01
// a proxy.golang.org "TLS handshake timeout" failed the macOS vitruvian-courier units
// twice in the merge queue (#4187). setup-bazel now sets a GOPROXY list joined
// with `|`, which Go falls through on ANY error; Go's default joins with `,`,
// which falls through only on a 404/410 answer. This check keeps the pipe.

/// Why a GOPROXY value does not fall back on a network error, or None when
/// it does: two or more distinct entries, joined only with `|`.
pub(crate) fn goproxy_fallback_problem(value: &str) -> Option<String> {
    if value.contains(',') {
        return Some(
            "a ',' falls through only on a 404/410 answer, so a timeout still fails the fetch"
                .to_string(),
        );
    }
    let entries: Vec<&str> = value.split('|').map(str::trim).collect();
    if entries.iter().any(|e| e.is_empty() || *e == "off") {
        return Some("an empty or 'off' entry ends the list".to_string());
    }
    let distinct: BTreeSet<&str> = entries.iter().copied().collect();
    if distinct.len() < 2 {
        return Some(
            "needs a second, different entry: Go tries the same URL only once, so repeating it is not a retry"
                .to_string(),
        );
    }
    None
}

/// The value of the first `--repo_env=GOPROXY=` on a non-comment line.
pub(crate) fn repo_env_goproxy(content: &str) -> Option<String> {
    const FLAG: &str = "--repo_env=GOPROXY=";
    content
        .lines()
        .map(strip)
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| {
            let at = l.find(FLAG)?;
            let rest = &l[at + FLAG.len()..];
            Some(rest.split_whitespace().next().unwrap_or("").to_string())
        })
}

/// Extract the GOPROXY value written to `$GITHUB_ENV` on a non-comment line.
pub(crate) fn env_goproxy_export(content: &str) -> Option<String> {
    const FLAG: &str = "GOPROXY=";
    content
        .lines()
        .map(strip)
        .filter(|l| !l.starts_with('#') && l.contains("GITHUB_ENV"))
        .find_map(|l| {
            let at = l.find(FLAG)?;
            let rest = &l[at + FLAG.len()..];
            let token = rest.split_whitespace().next().unwrap_or("");
            Some(token.trim_matches('"').trim_matches('\'').to_string())
        })
}

pub(crate) fn setup_go_goproxy_problems(content: &str) -> Vec<(String, String, String)> {
    let want = "GOPROXY=https://proxy.golang.org|direct";
    let mut problems = Vec::new();
    match env_goproxy_export(content) {
        None => problems.push((
            "unset".to_string(),
            want.to_string(),
            "setup-go does not export a GOPROXY pipe fallback to GITHUB_ENV".to_string(),
        )),
        Some(v) => {
            if let Some(why) = goproxy_fallback_problem(&v) {
                problems.push((v, want.to_string(), why));
            }
        }
    }
    let preserves_caller = content.lines().map(strip).any(|l| {
        !l.starts_with('#') && (l.contains("${GOPROXY:-}") || l.contains("env.GOPROXY == ''"))
    });
    if !preserves_caller {
        problems.push((
            "unconditional GOPROXY overwrite".to_string(),
            "set only when caller GOPROXY is unset".to_string(),
            "setup-go must not clobber a caller-provided GOPROXY".to_string(),
        ));
    }
    problems
}

pub fn check_goproxy_fallback(ctx: &Context) {
    let rel = ".github/actions/setup-bazel/action.yml";
    match fs::read_to_string(format!("{}/{}", ctx.root, rel)) {
        Err(_) => ctx.emit_fail(
            "goproxy",
            rel,
            "missing",
            "--repo_env=GOPROXY=https://proxy.golang.org|direct",
            "the shared setup action is gone, so nothing sets the Go module fallback for CI",
            "restore the composite, or move this check to wherever CI's bazelrc is now written",
        ),
        Ok(content) => {
            let want = "--repo_env=GOPROXY=https://proxy.golang.org|direct";
            match repo_env_goproxy(&content) {
                None => ctx.emit_fail(
                    "goproxy", rel, "unset", want,
                    "Go's default GOPROXY (',' separated) fails a go_repository fetch on any proxy.golang.org timeout, ejecting the merge-queue head (#4187)",
                    &format!("add 'common {}' to the action's bazelrc", want),
                ),
                Some(v) => match goproxy_fallback_problem(&v) {
                    None => ctx.emit_ok(
                        "goproxy", rel, &v, want,
                        "go_repository fetches fall through to the next source on a proxy timeout; go.sum still pins the bytes",
                    ),
                    Some(why) => ctx.emit_fail(
                        "goproxy", rel, &v, want, &why,
                        &format!("set 'common {}'", want),
                    ),
                },
            }
        }
    }

    let setup_go_rel = ".github/actions/setup-go/action.yml";
    match fs::read_to_string(format!("{}/{}", ctx.root, setup_go_rel)) {
        Err(_) => ctx.emit_fail(
            "goproxy",
            setup_go_rel,
            "missing",
            "GOPROXY=https://proxy.golang.org|direct",
            "the shared setup-go composite is missing",
            "restore .github/actions/setup-go/action.yml",
        ),
        Ok(content) => {
            let probs = setup_go_goproxy_problems(&content);
            if probs.is_empty() {
                ctx.emit_ok(
                    "goproxy",
                    setup_go_rel,
                    "https://proxy.golang.org|direct",
                    "GOPROXY=https://proxy.golang.org|direct",
                    "non-Bazel Go jobs fall through to direct on proxy timeouts unless caller overrides GOPROXY",
                );
            } else {
                for (found, want, why) in probs {
                    ctx.emit_fail(
                        "goproxy",
                        setup_go_rel,
                        &found,
                        &want,
                        &why,
                        "export GOPROXY=https://proxy.golang.org|direct via GITHUB_ENV when unset",
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CHECK: CI gate list consistency
// ---------------------------------------------------------------------------

/// The `tools/` paths a gate's `^tools/(a/|b/|c$)` allowlist skips, as
/// `tools/a/` and `tools/c`. None when the file has no such pattern.
pub fn gate_tools_allowlist(content: &str) -> Option<Vec<String>> {
    let start = content.find("^tools/(")? + "^tools/(".len();
    let rest = &content[start..];
    let end = rest.find(')')?;
    Some(
        rest[..end]
            .split('|')
            .map(|alt| format!("tools/{}", alt.trim_end_matches('$')))
            .collect(),
    )
}

pub fn check_ci_gate_lists_match(ctx: &Context) {
    // The test gate decides "this change reaches everything" with the
    // presubmit planner's own rule (`plan::check_global_impact`), so the two
    // cannot drift; it used to keep a hand-written, shorter copy. The deploy
    // gate is built with plain rustc by the delivery workflows and keeps its
    // own `^tools/(...)` allowlist, which may skip less than the planner but
    // never more: every tools/ path it skips must be one the planner treats as
    // inert, or a change could deploy nothing that the planner says reaches
    // everything.
    let test_rel = "tools/ci/src/affected_targets/lib.rs";
    match fs::read_to_string(format!("{}/{test_rel}", ctx.root)) {
        Ok(c) if c.contains("plan::check_global_impact(") && !c.contains("^tools/(") => {
            ctx.emit_ok_uncounted(
                "gate",
                test_rel,
                "plan::check_global_impact",
                "the planner's global-impact rule",
                "the test gate uses the presubmit planner's global-impact rule",
            );
        }
        Ok(c) => ctx.emit_fail(
            "gate",
            test_rel,
            if c.contains("^tools/(") {
                "its own ^tools/(...) list"
            } else {
                "no shared rule"
            },
            "plan::check_global_impact",
            "the test gate must decide global impact with the presubmit planner's rule, or the planner and CI disagree about what a change can affect",
            "call plan::check_global_impact (//tools/pipeline/plan:pipeline_plan_lib) and drop any hand-written tools/ list",
        ),
        Err(_) => ctx.emit_fail(
            "gate",
            test_rel,
            "unreadable",
            "readable",
            "could not read the test gate - the guard cannot verify it",
            "restore the file",
        ),
    }

    let deploy_rel = "tools/ci/src/deploy_affected/lib.rs";
    let allow = fs::read_to_string(format!("{}/{deploy_rel}", ctx.root))
        .ok()
        .and_then(|c| gate_tools_allowlist(&c));
    let Some(allow) = allow else {
        ctx.emit_fail(
            "gate",
            deploy_rel,
            "pattern not found",
            "a ^tools/(...) allowlist",
            "could not locate the deploy gate's global-impact allowlist - the guard cannot verify it",
            "check the '^tools/(...)' pattern still exists in tools/ci/src/deploy_affected/lib.rs",
        );
        return;
    };
    let inert = plan::inert_tool_paths();
    let not_inert: Vec<&String> = allow.iter().filter(|p| !inert.contains(p)).collect();
    if not_inert.is_empty() {
        ctx.emit_ok_uncounted(
            "gate",
            deploy_rel,
            &format!("{} tools/ path(s) skipped", allow.len()),
            "each one inert to the planner",
            "the deploy gate skips no tools/ path the presubmit planner treats as reaching everything",
        );
    } else {
        let names: Vec<&str> = not_inert.iter().map(|s| s.as_str()).collect();
        ctx.emit_fail(
            "gate",
            deploy_rel,
            &names.join(", "),
            "only paths in the planner's inert list",
            "the deploy gate skips a tools/ path the presubmit planner treats as reaching everything",
            "drop it from the deploy gate's ^tools/(...) allowlist, or add it to INERT_TOOLS in tools/pipeline/plan/src/gates.rs if it really reaches no build",
        );
    }
}

#[cfg(test)]
mod gate_tests {
    use super::gate_tools_allowlist;

    #[test]
    fn reads_the_deploy_gate_allowlist() {
        let src = r#"grep_ere_invert(&t, b"^tools/(ci/|deploy/|repin$)");"#;
        assert_eq!(
            gate_tools_allowlist(src).unwrap(),
            vec!["tools/ci/", "tools/deploy/", "tools/repin"]
        );
        assert!(gate_tools_allowlist("no pattern").is_none());
    }

    #[test]
    fn an_allowlisted_path_must_be_inert_to_the_planner() {
        // The check's rule on a sample: an inert tool may be skipped, a
        // tools/ path the planner treats as global may not.
        let inert = plan::inert_tool_paths();
        let allow = gate_tools_allowlist(r#"b"^tools/(ci/|apple/|repin$)""#).unwrap();
        let bad: Vec<&String> = allow.iter().filter(|p| !inert.contains(p)).collect();
        assert_eq!(bad, vec!["tools/apple/"]);
    }
}

// ---------------------------------------------------------------------------
// CHECK: container image workflow triggers (*-image.yaml)
// ---------------------------------------------------------------------------
//
// Container-image workflows (e.g. vitruvian-slack-mcp-image.yaml) build with
// Docker/Cargo/pnpm rather than Bazel. Using a broad `<app>/**` path filter
// without negations causes Bazel BUILD edits, docs updates, or chart edits
// (e.g. #5095 removing a visibility line in apps/mcp/vitruvian-slack-mcp/BUILD)
// to publish new image digests and open spurious image-bump PRs (#5117).

/// Strip an unquoted trailing YAML comment (` # ...` or `#...` at start).
fn strip_yaml_inline_comment(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b'#' if !in_single && !in_double => {
                if i == 0 || bytes[i - 1].is_ascii_whitespace() {
                    return s[..i].trim_end();
                }
            }
            _ => {}
        }
        i += 1;
    }
    s.trim()
}

/// Extract `(paths, has_paths_ignore)` for `on.<event>` (`push` or `pull_request`).
pub(crate) fn extract_event_paths(content: &str, event: &str) -> (Vec<String>, bool) {
    let mut in_on = false;
    let mut event_indent: Option<usize> = None;
    let mut in_event = false;
    let mut paths_indent: Option<usize> = None;
    let mut has_paths_ignore = false;
    let mut out = Vec::new();
    let event_key = format!("{}:", event);

    for raw in content.lines() {
        let line = raw.trim_end_matches('\r');
        let ind = indent(line);
        let trimmed = strip(line);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if line.starts_with("on:") && strip(&line["on:".len()..]).is_empty() {
            in_on = true;
            continue;
        }
        if !in_on {
            continue;
        }
        if ind == 0 {
            break;
        }
        if event_indent.is_none() {
            event_indent = Some(ind);
        }
        if Some(ind) == event_indent {
            in_event = trimmed.starts_with(&event_key);
            paths_indent = None;
            continue;
        }
        if !in_event {
            continue;
        }
        if let Some(pi) = paths_indent {
            if ind > pi && trimmed.starts_with("- ") {
                let item = strip_yaml_inline_comment(trimmed.strip_prefix("- ").unwrap_or(""));
                let clean = unquote(item).to_string();
                if !clean.is_empty() {
                    out.push(clean);
                }
                continue;
            }
            if ind <= pi {
                paths_indent = None;
            }
        }
        if trimmed.starts_with("paths-ignore:") {
            has_paths_ignore = true;
        } else if trimmed.starts_with("paths:") {
            paths_indent = Some(ind);
        }
    }
    (out, has_paths_ignore)
}

fn seg_match(pat: &[u8], text: &[u8]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < text.len() {
        if pi < pat.len() && (pat[pi] == b'?' || pat[pi] == text[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == b'*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

fn match_segments(pat: &[&str], path: &[&str]) -> bool {
    if pat.is_empty() {
        return path.is_empty();
    }
    if pat[0] == "**" {
        if pat.len() == 1 {
            // Trailing `/**` matches one or more path segments underneath the directory.
            return !path.is_empty();
        }
        if match_segments(&pat[1..], path) {
            return true;
        }
        return !path.is_empty() && match_segments(pat, &path[1..]);
    }
    if path.is_empty() {
        return false;
    }
    seg_match(pat[0].as_bytes(), path[0].as_bytes()) && match_segments(&pat[1..], &path[1..])
}

/// Evaluate a GitHub Actions `paths:` filter list against a repo-relative path.
pub(crate) fn workflow_paths_match(patterns: &[String], candidate: &str) -> bool {
    let cand_segs: Vec<&str> = candidate.split('/').collect();
    let mut matched = false;
    for raw in patterns {
        let (is_neg, pat) = match raw.strip_prefix('!') {
            Some(p) => (true, p),
            None => (false, raw.as_str()),
        };
        let pat_segs: Vec<&str> = pat.split('/').collect();
        if match_segments(&pat_segs, &cand_segs) {
            matched = !is_neg;
        }
    }
    matched
}

fn derive_image_roots(patterns: &[String]) -> Vec<String> {
    let mut roots = BTreeSet::new();
    for p in patterns {
        if p.starts_with('!') || p.starts_with(".github/workflows/") {
            continue;
        }
        if let Some(dir) = p.strip_suffix("/**") {
            if !dir.is_empty() && !dir.contains('*') {
                roots.insert(dir.to_string());
            }
            continue;
        }
        for suffix in [
            "/Dockerfile",
            "/Cargo.toml",
            "/Cargo.lock",
            "/.dockerignore",
        ] {
            if let Some(dir) = p.strip_suffix(suffix) {
                if !dir.is_empty() && !dir.contains('*') {
                    roots.insert(dir.to_string());
                }
                break;
            }
        }
    }
    roots.into_iter().collect()
}

/// Validate a `*-image.yaml` workflow's `on.push.paths` and `on.pull_request.paths`.
/// Returns `(found, wanted, why)` triples; empty when clean.
pub(crate) fn image_workflow_problems(
    wf_rel: &str,
    content: &str,
) -> Vec<(String, String, String)> {
    let mut problems = Vec::new();
    let (push_paths, push_ignore) = extract_event_paths(content, "push");
    let (pr_paths, pr_ignore) = extract_event_paths(content, "pull_request");

    if push_ignore || pr_ignore {
        problems.push((
            "paths-ignore".to_string(),
            "paths: with ! exclusions".to_string(),
            "workflow uses paths-ignore alongside paths (rejected by actionlint or hides exclusions)".to_string(),
        ));
    }
    if push_paths.is_empty() || pr_paths.is_empty() {
        problems.push((
            format!("push={} pr={}", push_paths.len(), pr_paths.len()),
            "non-empty push.paths and pull_request.paths".to_string(),
            "image workflow runs unconditionally on every push or PR instead of scoping to image inputs".to_string(),
        ));
        return problems;
    }
    if push_paths != pr_paths {
        problems.push((
            "push != pull_request".to_string(),
            "identical paths:".to_string(),
            "push and pull_request paths lists diverged, so PR verification and main publishing trigger on different files".to_string(),
        ));
    }

    if !workflow_paths_match(&push_paths, wf_rel) {
        problems.push((
            format!("{} ignored", wf_rel),
            "matches self".to_string(),
            "workflow file itself does not match its paths filter, so changes to the image build never run".to_string(),
        ));
    }

    let roots = derive_image_roots(&push_paths);
    if roots.is_empty() {
        problems.push((
            "0 app/package roots".to_string(),
            ">=1 image root".to_string(),
            "no app/package root pattern found in push.paths".to_string(),
        ));
        return problems;
    }

    // Verify at least one real build/source path outside .github/workflows matches.
    let mut any_runtime_match = false;
    for p in &push_paths {
        if p.starts_with('!') || p.starts_with(".github/workflows/") {
            continue;
        }
        let probe = if let Some(prefix) = p.strip_suffix("/**") {
            format!("{}/src/main.rs", prefix)
        } else {
            p.clone()
        };
        if workflow_paths_match(&push_paths, &probe) {
            any_runtime_match = true;
            break;
        }
    }
    if !any_runtime_match {
        problems.push((
            "over-negated".to_string(),
            "matches source/Dockerfile".to_string(),
            "paths filter excludes every source and Dockerfile input".to_string(),
        ));
    }

    for root in &roots {
        let mut inert_candidates = vec![
            format!("{}/BUILD", root),
            format!("{}/BUILD.bazel", root),
            format!("{}/OWNERS", root),
            format!("{}/README.md", root),
        ];
        if !root.ends_with("/src") && !root.starts_with("tools/ci/src/") {
            inert_candidates.push(format!("{}/mkdocs.yml", root));
            inert_candidates.push(format!("{}/deploy/chart/Chart.yaml", root));
            inert_candidates.push(format!("{}/deploy/chart/values.yaml", root));
        }
        for cand in inert_candidates {
            if workflow_paths_match(&push_paths, &cand) {
                problems.push((
                    cand,
                    "ignored".to_string(),
                    "non-image file (Bazel BUILD, docs, OWNERS, or Helm chart) triggers an image rebuild and digest bump".to_string(),
                ));
            }
        }
    }

    problems
}

pub fn check_image_workflow_paths(ctx: &Context) {
    if !Path::new(&ctx.workflows_dir).is_dir() {
        return;
    }
    let mut count = 0u32;
    for wf in &list_workflows(&ctx.workflows_dir) {
        let wf_name = Path::new(wf)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        if !wf_name.ends_with("-image.yaml") {
            continue;
        }
        count += 1;
        let wf_rel = format!(".github/workflows/{}", wf_name);
        let Ok(content) = fs::read_to_string(wf) else {
            continue;
        };
        let problems = image_workflow_problems(&wf_rel, &content);
        if problems.is_empty() {
            ctx.emit_ok(
                "imgpaths",
                &wf_rel,
                "scoped",
                "push == PR, inert excluded",
                "triggers only on Docker/source inputs; BUILD, docs, OWNERS, and charts excluded",
            );
        } else {
            for (found, want, why) in problems {
                ctx.emit_fail(
                    "imgpaths",
                    &wf_rel,
                    &found,
                    &want,
                    &why,
                    &format!("scope push.paths and pull_request.paths identically in {} and exclude BUILD/OWNERS/docs/deploy", wf_rel),
                );
            }
        }
    }
    if count == 0 {
        ctx.emit_fail(
            "imgpaths",
            ".github/workflows",
            "0 matched",
            ">=1 *-image.yaml",
            "no *-image.yaml workflow found — the filename convention or workflow directory moved",
            "update check_image_workflow_paths in tools/conformance/src/checks/ci.rs",
        );
    }
}

// ---------------------------------------------------------------------------
// CHECK: bare rustc must not build a tool that links vitruvian-pycompat/-jq
// ---------------------------------------------------------------------------
//
// Incident #284: a workflow built a tool with plain `rustc` after the tool
// started using vitruvian_pycompat. Bare rustc does not know where that crate
// is, so the build failed only when the (rarely run) workflow next ran.
// packages/pycompat/vitruvian-pycompat/rustc-build.sh builds and links those
// crates; this check fails any raw `rustc` line in a workflow whose sources
// (the entry file and the modules it pulls in with `mod` / `#[path]`) use
// either crate.

/// The shared crates a bare rustc cannot resolve.
const PYCOMPAT_CRATES: &[&str] = &["vitruvian_pycompat", "vitruvian_jq"];

/// How deep and how wide the `mod` walk goes before giving up.
const MOD_WALK_MAX_DEPTH: usize = 32;
const MOD_WALK_MAX_FILES: usize = 512;

/// A shell line with its trailing `# comment` removed. A `#` only starts a
/// comment at the start of a word and outside quotes, as in bash.
fn strip_shell_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let (mut single, mut double) = (false, false);
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !double => single = !single,
            b'"' if !single => double = !double,
            b'#' if !single && !double && (i == 0 || bytes[i - 1].is_ascii_whitespace()) => {
                return &line[..i];
            }
            _ => {}
        }
    }
    line
}

/// The `.rs` sources one shell line compiles with a raw `rustc`, in order.
/// Empty when the line runs no rustc compile: `rustc --version`,
/// `command -v rustc`, `echo ... rustc ...`, or a rustc-build.sh call.
fn raw_rustc_sources(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    if line.contains("rustc-build.sh") {
        return out;
    }
    // Split into simple commands on the shell's list and pipe operators.
    let normalized = line
        .replace("&&", ";")
        .replace("||", ";")
        .replace(['|', '&', '(', ')'], ";");
    for segment in normalized.split(';') {
        let mut words = segment.split_whitespace().peekable();
        // Leading YAML (`- run:`) and shell prefixes (`FOO=bar`, `exec`, ...).
        while let Some(w) = words.peek() {
            let is_assignment = w.split_once('=').is_some_and(|(k, _)| {
                !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            });
            if *w == "-"
                || *w == "run:"
                || *w == "exec"
                || *w == "time"
                || *w == "env"
                || is_assignment
            {
                words.next();
            } else {
                break;
            }
        }
        let Some(cmd) = words.next() else { continue };
        let cmd = unquote(cmd);
        if cmd != "rustc" && !cmd.ends_with("/rustc") {
            continue;
        }
        let mut prev = "";
        for w in words {
            let w = unquote(w);
            if w.ends_with(".rs") && prev != "-o" {
                let p = w
                    .strip_prefix("$GITHUB_WORKSPACE/")
                    .or_else(|| w.strip_prefix("${GITHUB_WORKSPACE}/"))
                    .or_else(|| w.strip_prefix("./"))
                    .unwrap_or(w);
                out.push(p.to_string());
            }
            prev = w;
        }
    }
    out
}

/// Every raw rustc compile in a workflow: (1-based line, `.rs` source).
/// Comment lines are skipped and `\` continuations joined, so the line is
/// where the command starts.
fn workflow_raw_rustc_sources(content: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut start = 0;
    for (i, raw) in content.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        if buf.is_empty() {
            start = i + 1;
            if line.trim_start().starts_with('#') {
                continue;
            }
        }
        let line = strip_shell_comment(line);
        if let Some(body) = line.trim_end().strip_suffix('\\') {
            buf.push_str(body);
            buf.push(' ');
            continue;
        }
        buf.push_str(line);
        for src in raw_rustc_sources(&buf) {
            out.push((start, src));
        }
        buf.clear();
    }
    if !buf.is_empty() {
        for src in raw_rustc_sources(&buf) {
            out.push((start, src));
        }
    }
    out
}

/// Rust source with `//` comments (line, doc) removed, outside string literals.
fn strip_rust_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if in_str => i += 1,
            b'"' => in_str = !in_str,
            b'/' if !in_str && bytes.get(i + 1) == Some(&b'/') => return &line[..i],
            _ => {}
        }
        i += 1;
    }
    line
}

/// Whether `code` (comment-stripped) names one of PYCOMPAT_CRATES as a crate:
/// `use x`, `x::`, or `extern crate x`. Returns the crate it found.
fn uses_pycompat_crate(code: &str) -> Option<&'static str> {
    for &krate in PYCOMPAT_CRATES {
        let mut from = 0;
        while let Some(pos) = code[from..].find(krate) {
            let at = from + pos;
            let end = at + krate.len();
            from = end;
            let before = code[..at].chars().next_back();
            let after = code[end..].chars().next();
            let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
            if before.is_some_and(is_ident) || after.is_some_and(is_ident) {
                continue;
            }
            let head = code[..at].trim_end();
            if code[end..].starts_with("::")
                || head.ends_with("use")
                || head.ends_with("extern crate")
                || head.ends_with("use ::")
            {
                return Some(krate);
            }
        }
    }
    None
}

/// The out-of-line modules `content` declares: (name, `#[path]` value).
/// `mod x { ... }` is inline and pulls in no file.
fn declared_modules(content: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let mut pending_path: Option<String> = None;
    for raw in content.lines() {
        let line = strip_rust_line_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let mut rest = line;
        // Attributes, possibly several on one line before the `mod`.
        while rest.starts_with("#[") {
            let Some(close) = rest.find(']') else { break };
            let attr = &rest[2..close];
            if let Some(v) = attr.trim().strip_prefix("path") {
                let v = v.trim_start();
                if let Some(v) = v.strip_prefix('=') {
                    pending_path = Some(v.trim().trim_matches('"').to_string());
                }
            }
            rest = rest[close + 1..].trim_start();
        }
        if rest.is_empty() {
            continue;
        }
        let decl = rest
            .strip_prefix("pub(crate) ")
            .or_else(|| rest.strip_prefix("pub(super) "))
            .or_else(|| rest.strip_prefix("pub "))
            .unwrap_or(rest);
        if let Some(m) = decl.strip_prefix("mod ") {
            let m = m.trim();
            if let Some(name) = m.strip_suffix(';') {
                let name = name.trim();
                if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    out.push((name.to_string(), pending_path.take()));
                    continue;
                }
            }
        }
        pending_path = None;
    }
    out
}

/// `path` with `.` and `dir/..` folded away, without touching the disk.
fn lexical_normalize(path: &Path) -> std::path::PathBuf {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The first file, from `entry` and the modules it pulls in, that uses a
/// PYCOMPAT_CRATES crate: (repo-relative file, crate). Only files the crate
/// actually compiles are read, never the whole directory: a std-only binary
/// in src/bin/ is clean even when the sibling lib.rs uses pycompat.
fn traced_pycompat_use(root: &str, entry: &str) -> Option<(String, &'static str)> {
    use std::path::PathBuf;
    // (file, directory its child modules resolve from, depth)
    let entry_path = Path::new(root).join(entry);
    let entry_dir = entry_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let mut stack: Vec<(PathBuf, PathBuf, usize)> = vec![(entry_path, entry_dir, 0)];
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    while let Some((file, child_dir, depth)) = stack.pop() {
        if depth > MOD_WALK_MAX_DEPTH || seen.len() >= MOD_WALK_MAX_FILES {
            continue;
        }
        let key = fs::canonicalize(&file).unwrap_or_else(|_| file.clone());
        if !seen.insert(key) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let code: String = content
            .lines()
            .map(strip_rust_line_comment)
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(krate) = uses_pycompat_crate(&code) {
            let rel = file
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| file.to_string_lossy().to_string());
            return Some((rel, krate));
        }
        let file_dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        for (name, path_attr) in declared_modules(&content) {
            if let Some(p) = path_attr {
                // #[path] is relative to the declaring file's directory, and
                // the loaded file's own children resolve from its directory.
                let target = lexical_normalize(&file_dir.join(p));
                let dir = target.parent().map(Path::to_path_buf).unwrap_or_default();
                stack.push((target, dir, depth + 1));
                continue;
            }
            let flat = child_dir.join(format!("{name}.rs"));
            if flat.is_file() {
                stack.push((flat, child_dir.join(&name), depth + 1));
            } else {
                let nested = child_dir.join(&name).join("mod.rs");
                stack.push((nested, child_dir.join(&name), depth + 1));
            }
        }
    }
    None
}

pub fn check_rustc_pycompat(ctx: &Context) {
    let mut compiles = 0;
    let mut bad = 0;
    for wf in list_workflows(&ctx.workflows_dir) {
        let Ok(content) = fs::read_to_string(&wf) else {
            continue;
        };
        let wf_rel = crate::discover::rel(&ctx.root, &wf);
        for (line, src) in workflow_raw_rustc_sources(&content) {
            compiles += 1;
            // An unexpanded variable (${src}/lib.rs) cannot be resolved here.
            if src.contains('$') {
                continue;
            }
            if let Some((file, krate)) = traced_pycompat_use(&ctx.root, &src) {
                bad += 1;
                ctx.emit_fail(
                    "rustc_pycompat",
                    &format!("{wf_rel}:{line}"),
                    &format!("bare rustc {src}"),
                    "rustc-build.sh",
                    &format!(
                        "{file} uses {krate}, which a bare rustc cannot link (incident #284)"
                    ),
                    "build it with `bash packages/pycompat/vitruvian-pycompat/rustc-build.sh <out> <crate> <lib.rs> <main.rs>`",
                );
            }
        }
    }
    if bad == 0 {
        ctx.emit_ok(
            "rustc_pycompat",
            ".github/workflows",
            &format!("{compiles} raw rustc source(s)"),
            "std-only",
            "no bare rustc builds a tool that uses vitruvian_pycompat or vitruvian_jq",
        );
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_go_comment_preserves_quoted() {
        let line = r#"  "gate/all-required (Go)", // the gate check"#;
        let stripped = strip_go_comment(line);
        assert!(stripped.contains("gate/all-required (Go)"));
        assert!(!stripped.contains("the gate check"));
    }

    #[test]
    fn strip_go_comment_no_comment() {
        let line = r#"  "gate/check","#;
        assert_eq!(strip_go_comment(line), line);
    }

    #[test]
    fn strip_matrix_suffix_works() {
        assert_eq!(
            strip_matrix_suffix("gate/all-required (Go)"),
            "gate/all-required"
        );
        assert_eq!(
            strip_matrix_suffix("conformance-check"),
            "conformance-check"
        );
    }

    #[test]
    fn parse_workflow_jobs_basic() {
        let content = "\
name: CI
on: push

jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 30
    steps:
      - run: echo hello

  test:
    runs-on: ubuntu-latest
    steps:
      - run: echo test

  call-other:
    uses: ./.github/workflows/other.yaml
";
        let jobs = parse_workflow_jobs(content);
        assert_eq!(jobs.len(), 3);
        assert_eq!(jobs[0].id, "build");
        assert!(jobs[0].has_timeout);
        assert!(!jobs[0].is_call);
        assert_eq!(jobs[1].id, "test");
        assert!(!jobs[1].has_timeout);
        assert!(!jobs[1].is_call);
        assert_eq!(jobs[2].id, "call-other");
        assert!(!jobs[2].has_timeout);
        assert!(jobs[2].is_call);
    }

    #[test]
    fn parse_workflow_jobs_discovers_indent() {
        let content = "\
name: 4-space
on: push

jobs:
    build:
        runs-on: ubuntu-latest
        timeout-minutes: 10
        steps:
            - run: echo hi
    nobounds:
        runs-on: ubuntu-latest
        steps:
            - run: echo hi
";
        let jobs = parse_workflow_jobs(content);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].id, "build");
        assert!(jobs[0].has_timeout);
        assert_eq!(jobs[1].id, "nobounds");
        assert!(!jobs[1].has_timeout);
    }

    #[test]
    fn cache_save_guard_accepts_main_and_github_hosted() {
        assert!(cache_save_expr_guarded(
            "${{ github.ref == 'refs/heads/main' && runner.environment == 'github-hosted' }}"
        ));
        assert!(cache_save_expr_guarded(
            "${{ runner.environment == 'github-hosted'  &&  github.ref == 'refs/heads/main' }}"
        ));
    }

    #[test]
    fn cache_save_guard_rejects_the_incident_shapes() {
        // setup-bazel's default, which saved 5.7 GB from a merge-queue runner.
        assert!(!cache_save_expr_guarded("true"));
        // Main only is not enough: main pushes also run on the slow queue runners.
        assert!(!cache_save_expr_guarded(
            "${{ github.ref == 'refs/heads/main' }}"
        ));
        // Excluding merge_group alone still saves from PR refs and self-hosted runners.
        assert!(!cache_save_expr_guarded(
            "${{ github.event_name != 'merge_group' }}"
        ));
        // An `||` escape hatch re-opens every ref.
        assert!(!cache_save_expr_guarded(
            "${{ github.ref == 'refs/heads/main' && runner.environment == 'github-hosted' || github.event_name == 'merge_group' }}"
        ));
    }

    const SETUP_BAZEL_GOOD: &str = "\
runs:
  using: composite
  steps:
    - name: Restore the Bazel repository cache
      if: ${{ runner.environment == 'github-hosted' }}
      uses: actions/cache/restore@abc # v6
      env:
        SEGMENT_DOWNLOAD_TIMEOUT_MINS: \"4\"
      with:
        path: ${{ steps.repo-cache.outputs.path }}
        key: setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-full-${{ hashFiles('MODULE.bazel', 'MODULE.bazel.lock', '.bazelversion') }}
        restore-keys: |
          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-full-
          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-
    - uses: bazel-contrib/setup-bazel@abc # 0.19.2
      with:
        repository-cache: false
        cache-save: false
";

    #[test]
    fn repository_restore_accepts_the_bounded_restore() {
        assert_eq!(repository_restore_problems(SETUP_BAZEL_GOOD), Vec::new());
    }

    #[test]
    fn repository_restore_rejects_old_state_and_save_regressions() {
        let old_state = "\
runs:
  using: composite
  steps:
    - name: Restore the Bazel repository cache
      if: ${{ runner.environment == 'github-hosted' && github.ref != 'refs/heads/main' }}
      uses: actions/cache/restore@abc # v6
      env:
        SEGMENT_DOWNLOAD_TIMEOUT_MINS: \"4\"
      with:
        path: ${{ steps.repo-cache.outputs.path }}
        key: setup-bazel-1-linux-x64-repository-${{ hashFiles('MODULE.bazel', 'WORKSPACE.bazel', 'WORKSPACE.bzlmod', 'WORKSPACE') }}
        restore-keys: |
          setup-bazel-1-linux-x64-repository-
    - uses: bazel-contrib/setup-bazel@abc # 0.19.2
      with:
        repository-cache: ${{ github.ref == 'refs/heads/main' && runner.environment == 'github-hosted' }}
        cache-save: ${{ github.ref == 'refs/heads/main' && runner.environment == 'github-hosted' }}
";
        assert_eq!(repository_restore_problems(old_state).len(), 5);

        let swapped_rk = SETUP_BAZEL_GOOD.replace(
            "          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-full-\n          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-",
            "          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-\n          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-full-",
        );
        assert!(repository_restore_problems(&swapped_rk)
            .iter()
            .any(|p| p.0.starts_with("restore-keys:")));

        let missing_legacy_rk = SETUP_BAZEL_GOOD.replace(
            "          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-\n",
            "",
        );
        assert!(repository_restore_problems(&missing_legacy_rk)
            .iter()
            .any(|p| p.0.starts_with("restore-keys:")));

        let self_hosted_too = SETUP_BAZEL_GOOD.replace(
            "if: ${{ runner.environment == 'github-hosted' }}",
            "if: ${{ !(github.ref == 'refs/heads/main' && runner.environment == 'github-hosted') }}",
        );
        assert_eq!(
            repository_restore_problems(&self_hosted_too)[0].0,
            "restore if: ${{ !(github.ref == 'refs/heads/main' && runner.environment == 'github-hosted') }}"
        );

        let regain_save = SETUP_BAZEL_GOOD.replace("cache-save: false", "cache-save: true");
        assert_eq!(
            repository_restore_problems(&regain_save)[0].0,
            "cache-save: true"
        );
    }

    #[test]
    fn saves_bazel_repo_cache_checks_path_and_action() {
        assert!(saves_bazel_repo_cache(
            "- uses: actions/cache/save@abc\n  with:\n    path: ~/.cache/bazel-repo\n"
        ));
        assert!(saves_bazel_repo_cache(
            "- uses: actions/cache/save@abc\n  with:\n    path: ${{ env.REPO }}\n"
        ));
        assert!(saves_bazel_repo_cache("- uses: actions/cache@abc\n  with:\n    path: |\n      ${{ steps.repo-cache.outputs.path }}\n"));
        assert!(!saves_bazel_repo_cache(
            "- uses: actions/cache/restore@abc\n  with:\n    path: ~/.cache/bazel-repo\n"
        ));
        assert!(!saves_bazel_repo_cache("- uses: actions/cache@abc\n  with:\n    path: ~/.platformio\n- uses: actions/cache/save@abc\n  with:\n    path: ${{ runner.temp }}/pipeline-rdeps-map.json\n"));
    }

    #[test]
    fn repository_restore_rejects_the_incident_shape() {
        let incident = "\
    - uses: bazel-contrib/setup-bazel@abc # 0.19.1
      with:
        repository-cache: true
        cache-save: ${{ github.ref == 'refs/heads/main' && runner.environment == 'github-hosted' }}
";
        let found: Vec<String> = repository_restore_problems(incident)
            .into_iter()
            .map(|p| p.0)
            .collect();
        assert!(
            found.contains(&"repository-cache: true".to_string()),
            "{found:?}"
        );
        assert!(
            found.iter().any(|f| f.starts_with("cache-save:")),
            "{found:?}"
        );
        assert!(
            found.contains(&"no actions/cache/restore step".to_string()),
            "{found:?}"
        );
        assert!(
            found.contains(&"SEGMENT_DOWNLOAD_TIMEOUT_MINS: unset (10)".to_string()),
            "{found:?}"
        );
    }

    #[test]
    fn repository_restore_rejects_an_unbounded_or_slow_timeout() {
        let dropped =
            SETUP_BAZEL_GOOD.replace("        SEGMENT_DOWNLOAD_TIMEOUT_MINS: \"4\"\n", "");
        assert_eq!(repository_restore_problems(&dropped).len(), 1);
        let slow = SETUP_BAZEL_GOOD.replace("\"4\"", "\"12\"");
        assert_eq!(
            repository_restore_problems(&slow)[0].0,
            "SEGMENT_DOWNLOAD_TIMEOUT_MINS: 12"
        );
        let tilde = SETUP_BAZEL_GOOD.replace(
            "${{ steps.repo-cache.outputs.path }}",
            "~/.cache/bazel-repo",
        );
        assert_eq!(repository_restore_problems(&tilde)[0].0, "path: ~/...");
        let unguarded =
            SETUP_BAZEL_GOOD.replace("repository-cache: false", "repository-cache: true");
        assert_eq!(
            repository_restore_problems(&unguarded)[0].0,
            "repository-cache: true"
        );
    }

    const LLVM_GOOD: &str = "\
runs:
  using: composite
  steps:
    - name: Decide whether this job may save
      id: mode
      shell: bash
      env:
        MAY_SAVE: ${{ github.ref == 'refs/heads/main' && runner.environment == 'github-hosted' }}
      run: |
        if [ \"$MAY_SAVE\" != \"true\" ]; then echo readonly=true; fi

    - name: Restore the extracted LLVM toolchain
      id: restore-rw
      if: steps.mode.outputs.readonly != 'true'
      uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6
      with:
        path: x

    - name: Restore the extracted LLVM toolchain (read-only)
      id: restore-ro
      if: steps.mode.outputs.readonly == 'true' && runner.environment == 'github-hosted'
      uses: actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6
      with:
        path: x
";

    #[test]
    fn llvm_restore_branches_on_readonly() {
        assert!(
            llvm_restore_branch_problems(LLVM_GOOD).is_empty(),
            "{:?}",
            llvm_restore_branch_problems(LLVM_GOOD)
        );
    }

    #[test]
    fn llvm_restore_pointed_back_at_restore_only_fails() {
        // The gap aegis found: MAY_SAVE stays, the read+write step ignores it.
        let bad = LLVM_GOOD.replace(
            "if: steps.mode.outputs.readonly != 'true'",
            "if: inputs.restore-only != 'true'",
        );
        let p = llvm_restore_branch_problems(&bad);
        assert_eq!(p.len(), 1, "{:?}", p);
        assert!(p[0].0.contains("inputs.restore-only"));
    }

    #[test]
    fn llvm_readonly_step_must_branch_too() {
        let bad = LLVM_GOOD.replace(
            "      if: steps.mode.outputs.readonly == 'true' && runner.environment == 'github-hosted'\n",
            "",
        );
        let p = llvm_restore_branch_problems(&bad);
        assert_eq!(p.len(), 1, "{:?}", p);
        assert_eq!(p[0].0, "no if:");
    }

    #[test]
    fn llvm_readonly_restore_must_skip_self_hosted_runners() {
        // The download the queue runners threw away: 2.3 GB per job, unused.
        let bad = LLVM_GOOD.replace(
            "if: steps.mode.outputs.readonly == 'true' && runner.environment == 'github-hosted'",
            "if: steps.mode.outputs.readonly == 'true'",
        );
        let p = llvm_restore_branch_problems(&bad);
        assert_eq!(p.len(), 1, "{:?}", p);
        assert_eq!(p[0].0, "if: steps.mode.outputs.readonly == 'true'");
        assert!(p[0].2.contains("self-hosted"), "{:?}", p);
    }

    #[test]
    fn llvm_mode_must_read_may_save() {
        let bad = LLVM_GOOD.replace("\"$MAY_SAVE\"", "\"$OTHER\"");
        assert_eq!(llvm_restore_branch_problems(&bad).len(), 1);
    }

    #[test]
    fn yaml_value_of_skips_comments() {
        let content = "\
    # cache-save: true
    - uses: bazel-contrib/setup-bazel@abc # 0.19.1
      with:
        cache-save: ${{ github.ref == 'refs/heads/main' }}
";
        assert_eq!(
            yaml_value_of(content, "cache-save").as_deref(),
            Some("${{ github.ref == 'refs/heads/main' }}")
        );
        assert_eq!(yaml_value_of(content, "repository-cache"), None);
    }

    #[test]
    fn goproxy_pipe_list_is_accepted() {
        assert_eq!(
            goproxy_fallback_problem("https://proxy.golang.org|direct"),
            None
        );
        assert_eq!(
            goproxy_fallback_problem("https://proxy.golang.org|https://goproxy.example|direct"),
            None
        );
    }

    #[test]
    fn goproxy_shapes_that_do_not_fall_back_are_rejected() {
        // Go's default: a timeout on the proxy never reaches `direct`.
        assert!(goproxy_fallback_problem("https://proxy.golang.org,direct").is_some());
        // One source: nothing to fall back to.
        assert!(goproxy_fallback_problem("https://proxy.golang.org").is_some());
        // The same URL twice is tried once, so it is not a retry.
        assert!(
            goproxy_fallback_problem("https://proxy.golang.org|https://proxy.golang.org").is_some()
        );
        assert!(goproxy_fallback_problem("https://proxy.golang.org|off").is_some());
        assert!(goproxy_fallback_problem("https://proxy.golang.org|").is_some());
    }

    #[test]
    fn repo_env_goproxy_reads_the_bazelrc_line() {
        let content = "\
        bazelrc: |
          # common --repo_env=GOPROXY=https://commented.example
          common --show_timestamps
          common --repo_env=GOPROXY=https://proxy.golang.org|direct --other
";
        assert_eq!(
            repo_env_goproxy(content).as_deref(),
            Some("https://proxy.golang.org|direct")
        );
        assert_eq!(repo_env_goproxy("common --show_timestamps\n"), None);
    }

    #[test]
    fn direct_setup_bazel_use_is_detected() {
        assert!(uses_setup_bazel_directly(
            "      - uses: bazel-contrib/setup-bazel@104e3eea # 0.19.1\n"
        ));
        assert!(!uses_setup_bazel_directly(
            "      # bazel-contrib/setup-bazel@x is wrapped by ./.github/actions/setup-bazel\n      - uses: ./.github/actions/setup-bazel\n"
        ));
    }

    #[test]
    fn unquote_strips() {
        assert_eq!(unquote("\"hello\""), "hello");
        assert_eq!(unquote("'hello'"), "hello");
        assert_eq!(unquote("hello"), "hello");
    }

    #[test]
    fn extract_required_checks_basic() {
        let tmp = std::env::temp_dir().join(format!("rc_main_{}", std::process::id()));
        std::fs::write(
            &tmp,
            r#"
package main

var (
    checks = []string{
        "ci",                    // the ci check
        "tidy-check",
        "gate/all-required (Go)", // go check
    }
)
"#,
        )
        .unwrap();
        let checks = extract_required_checks(tmp.to_str().unwrap());
        assert_eq!(checks, vec!["ci", "tidy-check", "gate/all-required (Go)"]);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn extract_required_checks_strips_comments() {
        let tmp = std::env::temp_dir().join(format!("rc_comment_{}", std::process::id()));
        std::fs::write(
            &tmp,
            r#"
    checks = []string{
        "real", // this mentions "pending" which should NOT be extracted
    }
"#,
        )
        .unwrap();
        let checks = extract_required_checks(tmp.to_str().unwrap());
        assert_eq!(checks, vec!["real"]);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn workflow_paths_match_handles_wildcards_and_negations() {
        let pats: Vec<String> = [
            "apps/mcp/vitruvian-slack-mcp/Dockerfile",
            "apps/mcp/vitruvian-slack-mcp/.dockerignore",
            "apps/mcp/vitruvian-slack-mcp/rs/**",
            "!apps/mcp/vitruvian-slack-mcp/rs/**/BUILD",
            "!apps/mcp/vitruvian-slack-mcp/rs/**/BUILD.bazel",
            "!apps/mcp/vitruvian-slack-mcp/rs/**/OWNERS",
            "!apps/mcp/vitruvian-slack-mcp/rs/**/*.md",
            "!apps/mcp/vitruvian-slack-mcp/rs/rustfmt.toml",
            "packages/mcp-auth/Cargo.toml",
            "packages/mcp-auth/src/**",
            "!packages/mcp-auth/**/*.md",
            ".github/workflows/vitruvian-slack-mcp-image.yaml",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect();

        assert!(workflow_paths_match(
            &pats,
            "apps/mcp/vitruvian-slack-mcp/rs/src/lib.rs"
        ));
        assert!(workflow_paths_match(
            &pats,
            "apps/mcp/vitruvian-slack-mcp/Dockerfile"
        ));
        assert!(workflow_paths_match(&pats, "packages/mcp-auth/src/lib.rs"));
        assert!(workflow_paths_match(
            &pats,
            ".github/workflows/vitruvian-slack-mcp-image.yaml"
        ));

        assert!(!workflow_paths_match(
            &pats,
            "apps/mcp/vitruvian-slack-mcp/BUILD"
        ));
        assert!(!workflow_paths_match(&pats, "packages/mcp-auth/BUILD"));
        assert!(!workflow_paths_match(
            &pats,
            "apps/mcp/vitruvian-slack-mcp/deploy/chart/values.yaml"
        ));
        assert!(!workflow_paths_match(
            &pats,
            "apps/mcp/vitruvian-slack-mcp/README.md"
        ));
        assert!(!workflow_paths_match(
            &pats,
            "apps/mcp/vitruvian-slack-mcp/rs/README.md"
        ));
    }

    #[test]
    fn image_workflow_problems_rejects_unscoped_dir_glob() {
        let pre_fix = r#"
on:
  workflow_dispatch: {}
  push:
    branches: [main]
    paths:
      - 'apps/mcp/vitruvian-slack-mcp/**'
      - 'packages/mcp-auth/**'
      - '.github/workflows/vitruvian-slack-mcp-image.yaml'
  pull_request:
    paths:
      - 'apps/mcp/vitruvian-slack-mcp/**'
      - 'packages/mcp-auth/**'
      - '.github/workflows/vitruvian-slack-mcp-image.yaml'
"#;
        let probs =
            image_workflow_problems(".github/workflows/vitruvian-slack-mcp-image.yaml", pre_fix);
        let found: Vec<&str> = probs.iter().map(|p| p.0.as_str()).collect();
        assert!(
            found.contains(&"apps/mcp/vitruvian-slack-mcp/BUILD"),
            "{found:?}"
        );
        assert!(found.contains(&"packages/mcp-auth/BUILD"), "{found:?}");
        assert!(
            found.contains(&"apps/mcp/vitruvian-slack-mcp/deploy/chart/Chart.yaml"),
            "{found:?}"
        );
    }

    #[test]
    fn image_workflow_problems_rejects_push_pr_drift() {
        let drifted = r#"
on:
  push:
    branches: [main]
    paths:
      - 'tools/ci-runner/Dockerfile'
      - 'tools/ci-runner/src/**'
      - '!tools/ci-runner/**/*.md'
      - '.github/workflows/ci-runner-image.yaml'
  pull_request:
    paths:
      - 'tools/ci-runner/Dockerfile'
      - '.github/workflows/ci-runner-image.yaml'
"#;
        let probs = image_workflow_problems(".github/workflows/ci-runner-image.yaml", drifted);
        assert!(
            probs.iter().any(|p| p.0 == "push != pull_request"),
            "{probs:?}"
        );
    }

    #[test]
    fn image_workflow_problems_accepts_scoped_shapes() {
        let good_slack = r#"
on:
  workflow_dispatch: {}
  push:
    branches: [main]
    paths:
      - 'apps/mcp/vitruvian-slack-mcp/Dockerfile'
      - 'apps/mcp/vitruvian-slack-mcp/.dockerignore'
      - 'apps/mcp/vitruvian-slack-mcp/rs/**'
      - '!apps/mcp/vitruvian-slack-mcp/rs/**/BUILD'
      - '!apps/mcp/vitruvian-slack-mcp/rs/**/BUILD.bazel'
      - '!apps/mcp/vitruvian-slack-mcp/rs/**/OWNERS'
      - '!apps/mcp/vitruvian-slack-mcp/rs/deploy/**'
      - '!apps/mcp/vitruvian-slack-mcp/rs/mkdocs.yml'
      - '!apps/mcp/vitruvian-slack-mcp/rs/**/*.md'
      - 'packages/mcp-auth/Cargo.toml'
      - 'packages/mcp-auth/src/**'
      - '!packages/mcp-auth/**/BUILD'
      - '!packages/mcp-auth/**/BUILD.bazel'
      - '!packages/mcp-auth/**/OWNERS'
      - '!packages/mcp-auth/**/*.md'
      - '.github/workflows/vitruvian-slack-mcp-image.yaml'
  pull_request:
    paths:
      - 'apps/mcp/vitruvian-slack-mcp/Dockerfile'
      - 'apps/mcp/vitruvian-slack-mcp/.dockerignore'
      - 'apps/mcp/vitruvian-slack-mcp/rs/**'
      - '!apps/mcp/vitruvian-slack-mcp/rs/**/BUILD'
      - '!apps/mcp/vitruvian-slack-mcp/rs/**/BUILD.bazel'
      - '!apps/mcp/vitruvian-slack-mcp/rs/**/OWNERS'
      - '!apps/mcp/vitruvian-slack-mcp/rs/deploy/**'
      - '!apps/mcp/vitruvian-slack-mcp/rs/mkdocs.yml'
      - '!apps/mcp/vitruvian-slack-mcp/rs/**/*.md'
      - 'packages/mcp-auth/Cargo.toml'
      - 'packages/mcp-auth/src/**'
      - '!packages/mcp-auth/**/BUILD'
      - '!packages/mcp-auth/**/BUILD.bazel'
      - '!packages/mcp-auth/**/OWNERS'
      - '!packages/mcp-auth/**/*.md'
      - '.github/workflows/vitruvian-slack-mcp-image.yaml'
"#;
        assert_eq!(
            image_workflow_problems(
                ".github/workflows/vitruvian-slack-mcp-image.yaml",
                good_slack
            ),
            Vec::new()
        );
    }

    #[test]
    fn non_main_cache_write_problems_enforces_main_only_writes() {
        let bad = "on: [pull_request, push]\njobs:\n  b:\n    steps:\n      - uses: docker/build-push-action@a\n        with:\n          cache-to: type=gha,mode=max\n      - uses: actions/cache@a\n        with:\n          path: ~/.cache\n      - uses: actions/setup-node@a\n        with:\n          cache: pnpm\n      - uses: actions/setup-go@a\n        with:\n          cache: true\n";
        assert_eq!(non_main_cache_write_problems(bad).len(), 4);
        let good = "on:\n  pull_request:\n  push:\n    branches: [main]\njobs:\n  b:\n    steps:\n      - uses: docker/build-push-action@a\n        with:\n          cache-to: ${{ github.ref == 'refs/heads/main' && 'type=gha,mode=max' || '' }}\n      - if: github.ref == 'refs/heads/main'\n        uses: actions/cache/save@a\n      - uses: actions/cache/restore@a\n      - uses: actions/setup-node@a\n        with:\n          package-manager-cache: false\n      - uses: actions/setup-go@a\n        with:\n          cache: false\n  m:\n    if: ${{ github.event_name == 'push' && github.ref == 'refs/heads/main' }}\n    steps:\n      - uses: actions/cache@a\n";
        assert!(
            non_main_cache_write_problems(good).is_empty(),
            "{:?}",
            non_main_cache_write_problems(good)
        );
        let main_only = "on:\n  push:\n    branches: [main]\njobs:\n  b:\n    steps:\n      - uses: actions/cache@a\n";
        assert!(non_main_cache_write_problems(main_only).is_empty());
        let escape = "on: pull_request\njobs:\n  b:\n    steps:\n      - uses: docker/build-push-action@a\n        with:\n          cache-to: ${{ github.ref == 'refs/heads/main' && 'a' || 'type=gha' }}\n";
        assert_eq!(non_main_cache_write_problems(escape).len(), 1);
    }

    #[test]
    fn raw_setup_go_problems_enforces_cache_false() {
        let no_with = "\
jobs:
  b:
    steps:
      - uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7.1.0
";
        assert_eq!(
            raw_setup_go_problems(no_with),
            vec![(4, "cache: unset (true)".to_string())]
        );

        let with_no_cache = "\
jobs:
  b:
    steps:
      - name: Setup Go
        uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7.1.0
        with:
          go-version-file: go.mod
";
        assert_eq!(
            raw_setup_go_problems(with_no_cache),
            vec![(5, "cache: unset (true)".to_string())]
        );

        let four_space_no_cache = "\
jobs:
    b:
        steps:
            - uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7.1.0
              with:
                  go-version: \"1.26.10\"
";
        assert_eq!(
            raw_setup_go_problems(four_space_no_cache),
            vec![(4, "cache: unset (true)".to_string())]
        );

        let cache_false = "\
jobs:
  b:
    steps:
      - uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7.1.0
        with:
          go-version-file: go.mod
          cache: false
";
        assert_eq!(raw_setup_go_problems(cache_false), Vec::new());

        let four_space_quoted_false = "\
jobs:
    b:
        steps:
            - uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7.1.0
              with:
                  go-version: \"1.26.10\"
                  cache: 'false'
";
        assert_eq!(raw_setup_go_problems(four_space_quoted_false), Vec::new());

        let cache_true = "\
jobs:
  b:
    steps:
      - uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7.1.0
        with:
          go-version-file: go.mod
          cache: true
";
        assert_eq!(
            raw_setup_go_problems(cache_true),
            vec![(4, "cache: true".to_string())]
        );

        let ignored_comment_and_run = "\
jobs:
  b:
    steps:
      # - uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5
      - run: |
          cat <<'EOF'
          - uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5
          EOF
";
        assert_eq!(raw_setup_go_problems(ignored_comment_and_run), Vec::new());
    }

    #[test]
    fn a_cache_under_runner_temp_is_flagged() {
        let step = |uses: &str, path: &str| {
            format!(
                "steps:\n  - name: a\n    id: b\n    uses: {uses}\n    with:\n      path: {path}\n  - run: x\n"
            )
        };
        let temp = "${{ runner.temp }}/charts";
        for uses in [
            "actions/cache@abc",
            "actions/cache/restore@abc",
            "actions/cache/save@abc",
        ] {
            assert_eq!(runner_temp_cache_lines(&step(uses, temp)), [6], "{uses}");
        }
        let listed = "steps:\n  - uses: actions/cache@abc\n    with:\n      path: |\n        a\n        ${{ runner.temp }}/b\n";
        assert_eq!(runner_temp_cache_lines(listed), [6]);
        let one_line = |path: &str, key: &str| {
            format!("steps:\n  - uses: actions/cache@abc\n    with: {{ path: \"{path}\", key: {key} }}\n")
        };
        for path in [temp, "${{ format('{0}/x', runner.temp) }}"] {
            assert_eq!(runner_temp_cache_lines(&one_line(path, "k")), [3], "{path}");
        }
        for good in [
            "steps:\n  - uses: actions/cache@abc\n    with:\n      path: |\n        a\n\n        b\n      key: ${{ runner.temp }}\n    env:\n      T: ${{ runner.temp }}\n".to_string(),
            step("actions/cache@abc", ".charts"),
            step("actions/upload-artifact@abc", temp),
            one_line(".charts", temp),
            step(
                "actions/cache@abc",
                "${{ runner.temp }}/pipeline-rdeps-map.json",
            ),
            format!(
                "{}  - run: ls $RUNNER_TEMP\n",
                step("actions/cache@abc", ".charts")
            ),
        ] {
            assert_eq!(
                runner_temp_cache_lines(&good),
                Vec::<usize>::new(),
                "{good}"
            );
        }
    }

    #[test]
    fn check_cache_save_flags_raw_setup_go_and_exempts_composite_and_pins() {
        let root =
            std::env::temp_dir().join(format!("conformance_setup_go_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
        std::fs::create_dir_all(root.join(".github/actions/setup-go")).unwrap();
        std::fs::create_dir_all(root.join(".github/actions/pins")).unwrap();

        std::fs::write(
            root.join(".github/actions/setup-go/action.yml"),
            "runs:\n  using: composite\n  steps:\n    - uses: actions/setup-go@abc\n",
        )
        .unwrap();
        std::fs::write(
            root.join(".github/actions/pins/action.yml"),
            "runs:\n  using: composite\n  steps:\n    - uses: actions/setup-go@abc\n",
        )
        .unwrap();
        std::fs::write(
            root.join(".github/workflows/good.yaml"),
            "on: pull_request\njobs:\n  b:\n    steps:\n      - uses: actions/setup-go@abc\n        with:\n          cache: false\n",
        )
        .unwrap();
        std::fs::write(
            root.join(".github/workflows/bad.yaml"),
            "on: pull_request\njobs:\n  b:\n    steps:\n      - uses: actions/setup-go@abc\n",
        )
        .unwrap();

        let ctx = Context::for_root(root.to_str().unwrap());
        check_cache_save(&ctx);
        let rows = ctx.rows.get("CACHESAVE");
        assert!(rows.contains(".github/workflows/bad.yaml:5"), "{rows}");
        assert!(rows.contains("cache: false"), "{rows}");
        assert!(rows.contains("./.github/actions/setup-go"), "{rows}");
        assert!(!rows.contains("setup-go/action.yml"), "{rows}");
        assert!(!rows.contains("pins/action.yml"), "{rows}");
        assert!(!rows.contains("good.yaml"), "{rows}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn go_cache_save_problems_catches_unguarded_go_cache_saves() {
        let good = "\
runs:
  using: composite
  steps:
    - id: setup-go
      uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7.1.0
      with:
        go-version-file: go.mod
        cache: false
    - if: github.ref != 'refs/heads/main'
      uses: actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6
      with:
        path: |
          ${{ steps.cache-key.outputs.gomodcache }}
          ${{ steps.cache-key.outputs.gocache }}
    - if: github.ref == 'refs/heads/main' && steps.cache-key.outputs.key != ''
      uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6
      with:
        path: |
          ${{ steps.cache-key.outputs.gomodcache }}
          ${{ steps.cache-key.outputs.gocache }}
";
        assert_eq!(go_cache_save_problems(good), Vec::new());

        // setup-go's own cache setting belongs to raw_setup_go_problems; this
        // rule must not report it a second time.
        let unconfigured_setup_go = good.replace("        cache: false\n", "");
        assert_eq!(go_cache_save_problems(&unconfigured_setup_go), Vec::new());
        assert_eq!(raw_setup_go_problems(&unconfigured_setup_go).len(), 1);

        let cache_true = good.replace("cache: false", "cache: true");
        assert_eq!(go_cache_save_problems(&cache_true), Vec::new());
        assert_eq!(raw_setup_go_problems(&cache_true).len(), 1);

        let unguarded_save = good.replace("github.ref == 'refs/heads/main' && ", "");
        assert_eq!(go_cache_save_problems(&unguarded_save).len(), 1);

        let or_escape = good.replace(
            "github.ref == 'refs/heads/main' && steps.cache-key.outputs.key != ''",
            "github.ref == 'refs/heads/main' || github.event_name == 'pull_request'",
        );
        assert_eq!(go_cache_save_problems(&or_escape).len(), 1);

        let four_space = "\
        steps:
            - uses: actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7.1.0
              with:
                  go-version: \"1.26.10\"
                  cache: false
";
        assert_eq!(go_cache_save_problems(four_space), Vec::new());
    }

    #[test]
    fn saves_warm_owned_caches_catches_gomod_and_debs() {
        assert!(saves_bazel_repo_cache(
            "- uses: actions/cache/save@abc\n  with:\n    path: ~/.cache/bazel-gomod\n"
        ));
        assert!(saves_bazel_repo_cache(
            "- uses: actions/cache@abc\n  with:\n    path: ${{ env.GOMOD }}\n"
        ));
        assert!(saves_bazel_repo_cache(
            "- uses: actions/cache/save@abc\n  with:\n    path: ${{ env.DEBS_DIR }}\n"
        ));
        assert!(saves_bazel_repo_cache(
            "- uses: actions/cache@abc\n  with:\n    path: ~/.cache/ci-debs\n"
        ));
        assert!(!saves_bazel_repo_cache(
            "- uses: actions/cache/restore@abc\n  with:\n    path: ~/.cache/bazel-gomod\n"
        ));
        assert!(!saves_bazel_repo_cache(
            "- uses: actions/cache/restore@abc\n  with:\n    path: ~/.cache/ci-debs\n"
        ));
    }

    #[test]
    fn gomod_and_debs_restore_problems_enforce_guards_and_reject_broken() {
        let good = "\
runs:
  using: composite
  steps:
    - name: Restore LLVM linker .debs cache
      if: ${{ runner.os == 'Linux' && steps.ci-debs.outputs.needed == 'true' }}
      uses: actions/cache/restore@abc # v6
      with:
        path: ${{ steps.ci-debs.outputs.path }}
        key: ci-debs-1-linux-x64-${{ steps.ci-debs.outputs.sha_key }}
    - name: Restore the Bazel repository cache
      if: ${{ runner.environment == 'github-hosted' }}
      uses: actions/cache/restore@abc # v6
      env:
        SEGMENT_DOWNLOAD_TIMEOUT_MINS: \"4\"
      with:
        path: ${{ steps.repo-cache.outputs.path }}
        key: setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-full-${{ hashFiles('MODULE.bazel', 'MODULE.bazel.lock', '.bazelversion') }}
        restore-keys: |
          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-full-
          setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-
    - name: Restore the Bazel Go module cache
      if: ${{ runner.environment == 'github-hosted' }}
      uses: actions/cache/restore@abc # v6
      env:
        SEGMENT_DOWNLOAD_TIMEOUT_MINS: \"4\"
      with:
        path: ${{ steps.repo-cache.outputs.gomod_path }}
        key: bazel-gomod-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-${{ hashFiles('go.work', 'go.work.sum', 'go.sum') }}
        restore-keys: |
          bazel-gomod-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-
    - name: Use the restored Go module cache
      if: ${{ runner.environment == 'github-hosted' }}
      run: |
        printf 'common --repo_env=GO_REPOSITORY_USE_HOST_MODCACHE=1\\ncommon --repo_env=GOMODCACHE=%s\\n' x
    - uses: bazel-contrib/setup-bazel@abc # 0.19.2
      with:
        repository-cache: false
        cache-save: false
";
        assert_eq!(repository_restore_problems(good), Vec::new());
        assert_eq!(gomod_restore_problems(good), Vec::new());
        assert_eq!(debs_restore_problems(good), Vec::new());

        let unguarded_gomod = good.replace(
            "    - name: Restore the Bazel Go module cache\n      if: ${{ runner.environment == 'github-hosted' }}\n",
            "    - name: Restore the Bazel Go module cache\n",
        );
        assert!(!gomod_restore_problems(&unguarded_gomod).is_empty());

        let unguarded_debs_needed = good.replace(
            "runner.os == 'Linux' && steps.ci-debs.outputs.needed == 'true'",
            "runner.os == 'Linux'",
        );
        assert!(!debs_restore_problems(&unguarded_debs_needed).is_empty());

        let unguarded_debs_os = good.replace(
            "runner.os == 'Linux' && steps.ci-debs.outputs.needed == 'true'",
            "steps.ci-debs.outputs.needed == 'true'",
        );
        assert!(!debs_restore_problems(&unguarded_debs_os).is_empty());

        let missing_modcache_env = good.replace("GO_REPOSITORY_USE_HOST_MODCACHE=1", "OTHER=1");
        assert!(!gomod_restore_problems(&missing_modcache_env).is_empty());
    }

    #[test]
    fn warm_restore_prefix_and_gomod_hash_files_parity() {
        let go_work = "\
go 1.26.10

use (
\t.
\t./apps/cli/vitruvian-devx
\t// comment
\t./packages/vitruvian-sdk/go
)
";
        let setup_good = "\
        key: ci-debs-1-linux-x64-${{ steps.ci-debs.outputs.sha_key }}
        key: setup-bazel-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-repository-full-${{ hashFiles('MODULE.bazel', 'MODULE.bazel.lock', '.bazelversion') }}
        key: bazel-gomod-1-${{ runner.os == 'macOS' && 'darwin' || 'linux' }}-${{ runner.arch == 'ARM64' && 'arm64' || 'x64' }}-${{ hashFiles('go.work', 'go.work.sum', 'go.sum', 'apps/cli/vitruvian-devx/go.sum', 'packages/vitruvian-sdk/go/go.sum') }}
";
        let keys_good = "\
        GOMOD_HASH_INPUT: ${{ hashFiles('go.work', 'go.work.sum', 'go.sum', 'apps/cli/vitruvian-devx/go.sum', 'packages/vitruvian-sdk/go/go.sum') }}
          echo \"repo-key=setup-bazel-1-${platform}-repository-full-${LOCK_HASH_INPUT}\"
          echo \"gomod-key=bazel-gomod-1-${platform}-${GOMOD_HASH_INPUT}\"
";
        let warm_good = "\
      uses: ./.github/actions/bazel-repo-cache-keys
        key: ${{ env.REPO_KEY }}
        key: ${{ env.REPO_KEY }}
        key: ${{ env.GOMOD_KEY }}
        key: ${{ env.GOMOD_KEY }}
        key: ci-debs-1-linux-x64-${{ env.DEBS_SHA_KEY }}
        key: ci-debs-1-linux-x64-${{ env.DEBS_SHA_KEY }}
";
        assert_eq!(
            warm_restore_prefix_problems(setup_good, keys_good, warm_good),
            Vec::new()
        );
        assert_eq!(
            gomod_hash_files_problems(go_work, setup_good, keys_good),
            Vec::new()
        );

        let drifted_prefix = keys_good.replace("bazel-gomod-1-", "bazel-gomod-2-");
        assert!(!warm_restore_prefix_problems(setup_good, &drifted_prefix, warm_good).is_empty());

        // The warm composite must not compute its own keys any more.
        let own_keys = warm_good.replace(
            "${{ env.REPO_KEY }}",
            "setup-bazel-1-${{ env.PLATFORM }}-repository-full-${{ env.LOCK_HASH }}",
        );
        assert!(!warm_restore_prefix_problems(setup_good, keys_good, &own_keys).is_empty());
        let no_keys_action = warm_good.replace(
            "uses: ./.github/actions/bazel-repo-cache-keys",
            "uses: ./elsewhere",
        );
        assert!(!warm_restore_prefix_problems(setup_good, keys_good, &no_keys_action).is_empty());
        let debs_dropped = warm_good.replace("key: ci-debs-1-linux-x64-", "key: other-");
        assert!(!warm_restore_prefix_problems(setup_good, keys_good, &debs_dropped).is_empty());

        let missing_module = go_work.replace(
            "./packages/vitruvian-sdk/go",
            "./packages/vitruvian-sdk/go\n\t./extra/mod",
        );
        assert!(!gomod_hash_files_problems(&missing_module, setup_good, keys_good).is_empty());

        let drifted_order = keys_good.replace(
            "'apps/cli/vitruvian-devx/go.sum', 'packages/vitruvian-sdk/go/go.sum'",
            "'packages/vitruvian-sdk/go/go.sum', 'apps/cli/vitruvian-devx/go.sum'",
        );
        assert!(!gomod_hash_files_problems(go_work, setup_good, &drifted_order).is_empty());
    }

    #[test]
    fn warm_cache_paths_are_pinned_across_restore_keys_and_warm() {
        let setup = r#"
        run: |
          {
            echo "path=${HOME}/.cache/bazel-repo"
            echo "gomod_path=${HOME}/.cache/bazel-gomod"
          } >> "${GITHUB_OUTPUT}"
      with:
        path: ${{ steps.repo-cache.outputs.path }}
      with:
        path: ${{ steps.repo-cache.outputs.gomod_path }}
"#
        .to_string();
        let keys = r#"
        CACHE_COMPRESSION: zstd-without-long
        CACHE_VERSION_SALT: "1.0"
      run: |
        home="${HOME_INPUT:-$HOME}"
        repo_path="${home}/.cache/bazel-repo"
        gomod_path="${home}/.cache/bazel-gomod"
        cache_version() {
          python3 -c 'import hashlib, sys; print(hashlib.sha256(sys.argv[1].encode()).hexdigest())' \
            "$1|${CACHE_COMPRESSION}|${CACHE_VERSION_SALT}"
        }
        repo_version="$(cache_version "$repo_path")"
        gomod_version="$(cache_version "$gomod_path")"
          echo "repo-path=${repo_path}"
          echo "gomod-path=${gomod_path}"
"#
        .to_string();
        let warm = r#"
        REPO_PATH_INPUT: ${{ steps.keys.outputs.repo-path }}
        GOMOD_PATH_INPUT: ${{ steps.keys.outputs.gomod-path }}
        REPO="${REPO_PATH}"
        GOMOD="${GOMOD_PATH}"
        path: ${{ env.REPO }}
        path: ${{ env.REPO }}
        path: ${{ env.GOMOD }}
        path: ${{ env.GOMOD }}
        path: ${{ env.DEBS_DIR }}
"#
        .to_string();
        assert_eq!(warm_cache_path_problems(&setup, &keys, &warm), Vec::new());

        let cases = [
            (
                "setup",
                "${HOME}/.cache/bazel-repo\"",
                "${HOME}/.cache/bazel-repo2\"",
            ),
            (
                "setup",
                "${HOME}/.cache/bazel-gomod\"",
                "${HOME}/.cache/gomod\"",
            ),
            (
                "keys",
                "${home}/.cache/bazel-repo\"",
                "${home}/cache/bazel-repo\"",
            ),
            (
                "keys",
                "CACHE_COMPRESSION: zstd-without-long",
                "CACHE_COMPRESSION: gzip",
            ),
            (
                "keys",
                "CACHE_VERSION_SALT: \"1.0\"",
                "CACHE_VERSION_SALT: \"2.0\"",
            ),
            (
                "keys",
                "$(cache_version \"$repo_path\")",
                "$(cache_version \"/x\")",
            ),
            (
                "warm",
                "REPO=\"${REPO_PATH}\"",
                "REPO=\"${HOME}/.cache/bazel-repo\"",
            ),
            (
                "warm",
                "path: ${{ env.GOMOD }}",
                "path: ${{ env.HOME }}/.cache/bazel-gomod",
            ),
        ];
        for (which, from, to) in cases {
            let (mut s, mut k, mut w) = (setup.clone(), keys.clone(), warm.clone());
            let target = match which {
                "setup" => &mut s,
                "keys" => &mut k,
                _ => &mut w,
            };
            assert!(target.contains(from), "{which}: {from}");
            *target = target.replacen(from, to, 1);
            assert!(
                !warm_cache_path_problems(&s, &k, &w).is_empty(),
                "{which}: {from} -> {to} not caught"
            );
        }
    }

    #[test]
    fn setup_go_goproxy_problems_enforces_pipe_fallback_without_clobbering() {
        let good = "\
    - name: Default GOPROXY fallback on network errors
      shell: bash
      run: |
        if [ -z \"${GOPROXY:-}\" ]; then
          echo \"GOPROXY=https://proxy.golang.org|direct\" >> \"$GITHUB_ENV\"
        fi
";
        assert_eq!(setup_go_goproxy_problems(good), Vec::new());

        let missing = "    - uses: actions/setup-go@abc\n";
        assert!(!setup_go_goproxy_problems(missing).is_empty());

        let comma = good.replace("|direct", ",direct");
        assert!(!setup_go_goproxy_problems(&comma).is_empty());

        let clobber =
            "      run: echo \"GOPROXY=https://proxy.golang.org|direct\" >> \"$GITHUB_ENV\"\n";
        assert!(!setup_go_goproxy_problems(clobber).is_empty());
    }

    #[test]
    fn warm_workflow_gomod_paths_checks_glob_and_catches_missing_pulumi_glob() {
        let go_work = "\
go 1.26.10

use (
\t.
\t./apps/cli/vitruvian-devx
\t./packages/pulumi/library/go
\t./packages/pulumi/library/go/pkg/app
\t./packages/pulumi/library/go/pkg/iam
)
";
        let wf_good = "\
on:
  push:
    branches: [main]
    paths:
      - \"go.work\"
      - \"go.work.sum\"
      - \"go.sum\"
      - \"apps/cli/vitruvian-devx/go.sum\"
      - \"packages/pulumi/library/go/go.sum\"
      - \"packages/pulumi/library/go/pkg/*/go.sum\"
  pull_request:
    paths:
      - \"go.work\"
      - \"go.work.sum\"
      - \"go.sum\"
      - \"apps/cli/vitruvian-devx/go.sum\"
      - \"packages/pulumi/library/go/go.sum\"
      - \"packages/pulumi/library/go/pkg/*/go.sum\"
";
        assert_eq!(
            warm_workflow_gomod_paths_problems(go_work, wf_good),
            Vec::new()
        );

        let missing_pulumi_glob = wf_good.replacen(
            "      - \"packages/pulumi/library/go/pkg/*/go.sum\"\n",
            "",
            1,
        );
        let probs = warm_workflow_gomod_paths_problems(go_work, &missing_pulumi_glob);
        assert_eq!(probs.len(), 1);
        assert!(probs[0].0.contains("on.push.paths"), "{probs:?}");
        assert!(
            probs[0]
                .0
                .contains("packages/pulumi/library/go/pkg/app/go.sum"),
            "{probs:?}"
        );

        let extra_go_work = go_work.replace(
            "\t./packages/pulumi/library/go/pkg/iam\n",
            "\t./packages/pulumi/library/go/pkg/iam\n\t./apps/new/mod\n",
        );
        let probs_extra = warm_workflow_gomod_paths_problems(&extra_go_work, wf_good);
        assert_eq!(probs_extra.len(), 2);
    }

    #[test]
    fn macos_warm_coverage_checks_all_macos_app_units_and_skips_other_configs() {
        let presubmit = "\
jobs:
  unit-linux:
    runs-on: ubuntu-26.04
    steps:
      - run: bazel test //apps/linux:test
  unit-courier-app:
    runs-on: xcode-27
    steps:
      - run: |
          extra_flags=(--config=macos-app)
          cache_flags=(--config=remotecache-ci)
          bazel test \"${extra_flags[@]}\" \"${cache_flags[@]}\" //apps/desktop/vitruvian-courier/app:VitruvianCourierCoreTests //apps/desktop/vitruvian-courier/app:app_holds_engine_test || { rc=$?; if [ $rc -eq 4 ]; then bazel build \"${extra_flags[@]}\" \"${cache_flags[@]}\" //apps/desktop/vitruvian-courier/app:VitruvianCourierCoreTests //apps/desktop/vitruvian-courier/app:app_holds_engine_test; else exit $rc; fi; }
  unit-other-config:
    runs-on: macos-27
    steps:
      - run: |
          bazel test --config=custom-mac //apps/other:OtherTest
";
        let ci = "\
jobs:
  build-test:
    runs-on: ubuntu-26.04
    steps:
      - run: bazel build //tools/ci:affected_targets
  macos-build:
    runs-on: xcode-27
    steps:
      - run: |
          cache=(--config=remotecache-ci)
          bazel test \"${cache[@]}\" --config=macos-app //apps/desktop/vitruvian-code/macos:app_holds_node_test
          bazel run \"${cache[@]}\" //apps/desktop/vitruvian-speaker:publish -- --dry-run
  macos-other-config:
    runs-on: macos-27
    steps:
      - run: |
          bazel test --config=custom-mac //apps/other:OtherCiTest
";
        let warm_good = "\
jobs:
  warm-macos-verify:
    steps:
      - uses: ./.github/actions/bazel-repo-cache-warm
        with:
          bazel-flags: --config=macos-app
          targets: //apps/desktop/vitruvian-code/... //apps/desktop/vitruvian-code/macos:app_holds_node_test //apps/desktop/vitruvian-speaker:publish //apps/desktop/vitruvian-courier/app:VitruvianCourierCoreTests //apps/desktop/vitruvian-courier/app:app_holds_engine_test
  warm-macos-save:
    steps:
      - uses: ./.github/actions/bazel-repo-cache-warm
        with:
          bazel-flags: --config=macos-app
          targets: //apps/desktop/vitruvian-code/... //apps/desktop/vitruvian-code/macos:app_holds_node_test //apps/desktop/vitruvian-speaker:publish //apps/desktop/vitruvian-courier/app:VitruvianCourierCoreTests //apps/desktop/vitruvian-courier/app:app_holds_engine_test
";
        assert_eq!(
            macos_warm_coverage_problems(presubmit, ci, warm_good),
            Vec::new()
        );

        let missing_manual = warm_good.replace(
            "//apps/desktop/vitruvian-courier/app:VitruvianCourierCoreTests ",
            "//apps/desktop/vitruvian-courier/app/... ",
        );
        let probs = macos_warm_coverage_problems(presubmit, ci, &missing_manual);
        assert_eq!(probs.len(), 1);
        assert!(
            probs[0].0.contains("VitruvianCourierCoreTests"),
            "{probs:?}"
        );

        let missing_ci = warm_good.replace(
            "//apps/desktop/vitruvian-code/macos:app_holds_node_test ",
            "",
        );
        let probs_ci = macos_warm_coverage_problems(presubmit, ci, &missing_ci);
        assert_eq!(probs_ci.len(), 1);
        assert!(
            probs_ci[0].0.contains("_macos-build.yaml:macos-build"),
            "{probs_ci:?}"
        );
        assert!(
            probs_ci[0].0.contains("app_holds_node_test"),
            "{probs_ci:?}"
        );

        let drifted = warm_good.replacen(
            "//apps/desktop/vitruvian-courier/app:app_holds_engine_test",
            "",
            1,
        );
        let probs_drift = macos_warm_coverage_problems(presubmit, ci, &drifted);
        assert!(!probs_drift.is_empty());
    }

    /// A temp repo for the rustc_pycompat tests: `files` are (path, content).
    fn rustc_pycompat_tree(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("conformance_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, content) in files {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, content).unwrap();
        }
        std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
        root
    }

    /// A tool whose lib.rs reaches vitruvian_pycompat only through a `mod`
    /// and a `#[path]` module, plus a std-only bin next to a pycompat lib.rs
    /// (the tools/pulumi/src/bin/guarded_up.rs shape).
    const RUSTC_PYCOMPAT_SOURCES: &[(&str, &str)] = &[
        (
            "tools/tool/src/lib.rs",
            "// vitruvian_pycompat:: in a comment does not count\nmod helpers;\n",
        ),
        (
            "tools/tool/src/helpers.rs",
            "#[path = \"../shared/deep.rs\"]\nmod deep;\npub fn h() {}\n",
        ),
        (
            "tools/tool/shared/deep.rs",
            "use vitruvian_pycompat::pystr;\n",
        ),
        ("tools/tool/src/main.rs", "fn main() { tool::run(); }\n"),
        ("tools/jqtool/src/lib.rs", "pub mod q;\n"),
        (
            "tools/jqtool/src/q/mod.rs",
            "pub fn f() { let _ = vitruvian_jq::run; }\n",
        ),
        ("tools/pulumi/src/lib.rs", "use vitruvian_pycompat::json;\n"),
        ("tools/pulumi/src/guarded_up.rs", "pub fn run() {}\n"),
        (
            "tools/pulumi/src/bin/guarded_up.rs",
            "#[path = \"../guarded_up.rs\"]\nmod guarded_up;\nfn main() {}\n",
        ),
    ];

    #[test]
    fn raw_rustc_sources_ignores_non_compiles() {
        assert!(raw_rustc_sources("rustc --version").is_empty());
        assert!(raw_rustc_sources("rustc -vV").is_empty());
        assert!(raw_rustc_sources("if ! command -v rustc >/dev/null 2>&1; then").is_empty());
        assert!(raw_rustc_sources("echo \"::error::no rustc on this runner\"").is_empty());
        assert!(raw_rustc_sources(
            "bash packages/pycompat/vitruvian-pycompat/rustc-build.sh /tmp t a/lib.rs a/main.rs"
        )
        .is_empty());
        assert_eq!(
            raw_rustc_sources(
                "rustc --edition 2021 -O \"$GITHUB_WORKSPACE/tools/a/src/bin/x.rs\" -o \"$out/x.rs\" && echo ok"
            ),
            vec!["tools/a/src/bin/x.rs".to_string()]
        );
        assert_eq!(
            raw_rustc_sources("- run: rustc ${GITHUB_WORKSPACE}/tools/b/src/lib.rs"),
            vec!["tools/b/src/lib.rs".to_string()]
        );
    }

    #[test]
    fn workflow_raw_rustc_sources_joins_continuations_and_skips_comments() {
        let wf = "\
jobs:
  b:
    steps:
      - run: |
          # rustc --edition 2021 tools/commented/src/lib.rs
          rustc --edition 2021 -O \\
            \"$GITHUB_WORKSPACE/tools/tool/src/lib.rs\" \\
            -o out # rustc tools/inline/src/lib.rs
";
        assert_eq!(
            workflow_raw_rustc_sources(wf),
            vec![(6, "tools/tool/src/lib.rs".to_string())]
        );
    }

    #[test]
    fn declared_modules_reads_path_attributes_and_skips_inline() {
        let src = "#[allow(dead_code)]\n#[path = \"../a.rs\"]\nmod a;\npub mod b;\nmod tests {\n}\n// mod c;\n";
        assert_eq!(
            declared_modules(src),
            vec![
                ("a".to_string(), Some("../a.rs".to_string())),
                ("b".to_string(), None)
            ]
        );
    }

    #[test]
    fn check_rustc_pycompat_rejects_bare_rustc_on_pycompat_tool() {
        let root = rustc_pycompat_tree("rustc_pycompat_bad", RUSTC_PYCOMPAT_SOURCES);
        std::fs::write(
            root.join(".github/workflows/bad.yaml"),
            "jobs:\n  b:\n    steps:\n      - run: |\n          rustc --edition 2021 --crate-type lib --crate-name tool \\\n            tools/tool/src/lib.rs -o /tmp/libtool.rlib\n          rustc --edition 2021 \"$GITHUB_WORKSPACE/tools/jqtool/src/lib.rs\" -o /tmp/j\n",
        )
        .unwrap();
        let ctx = Context::for_root(root.to_str().unwrap());
        check_rustc_pycompat(&ctx);
        let rows = ctx.rows.get("RUSTC_PYCOMPAT");
        assert!(ctx.overall_fail.get(), "{rows}");
        assert!(rows.contains(".github/workflows/bad.yaml:5"), "{rows}");
        assert!(
            rows.contains("tools/tool/shared/deep.rs uses vitruvian_pycompat"),
            "{rows}"
        );
        assert!(rows.contains(".github/workflows/bad.yaml:7"), "{rows}");
        assert!(
            rows.contains("tools/jqtool/src/q/mod.rs uses vitruvian_jq"),
            "{rows}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn check_rustc_pycompat_allows_rustc_build_sh_and_std_only_tools() {
        let root = rustc_pycompat_tree("rustc_pycompat_good", RUSTC_PYCOMPAT_SOURCES);
        std::fs::write(
            root.join(".github/workflows/good.yaml"),
            "\
jobs:
  b:
    steps:
      - run: |
          # rustc --edition 2021 tools/tool/src/lib.rs
          rustc --version
          if ! command -v rustc >/dev/null 2>&1; then
            echo \"::error::no rustc for tools/tool/src/lib.rs\"
          fi
          bash packages/pycompat/vitruvian-pycompat/rustc-build.sh \"$RUNNER_TEMP\" tool \\
            tools/tool/src/lib.rs tools/tool/src/main.rs
          rustc --edition 2021 -O \\
            \"$GITHUB_WORKSPACE/tools/pulumi/src/bin/guarded_up.rs\" \\
            -o \"$RUNNER_TEMP/guarded-up\"
",
        )
        .unwrap();
        let ctx = Context::for_root(root.to_str().unwrap());
        check_rustc_pycompat(&ctx);
        let rows = ctx.rows.get("RUSTC_PYCOMPAT");
        assert!(!ctx.overall_fail.get(), "{rows}");
        assert!(rows.contains("1 raw rustc source(s)"), "{rows}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
