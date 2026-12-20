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

//! CHECK REMOTEFALLBACK: a remote-execution fault runs the action on the
//! runner instead of failing the lane, and the run says when that happened.
//!
//! On 2026-12-17, 02:21-02:31 UTC, BuildBuddy refused uploads of action inputs
//! ("UNAUTHENTICATED: User not found: incorrect key signing method: HS256")
//! and every lane with one uncached action went red (Exit 34), because
//! `:remote` had no `--remote_local_fallback`. With it, Bazel runs the action
//! locally, and says nothing at all, so the fallback needs an alarm too. Three
//! pieces, each checked here:
//!
//! 1. tools/remote.bazelrc: `common:remote --remote_local_fallback`, and no
//!    `:remote` line turning it back off.
//! 2. .github/actions/setup-bazel: `common:remote --remote_grpc_log=` pointed
//!    at `bazel-remote-grpc.log`, the file the report reads.
//! 3. Every workflow job that builds with `--config=remote` (in its own text,
//!    or through the affected-targets binary, which passes it itself) has a
//!    `./.github/actions/remote-fallback-report` step after it, with
//!    `always()` or `!cancelled()` so a red build is reported too.

use std::fs;

use crate::Context;

const GROUP: &str = "remotefallback";
const RC: &str = "tools/remote.bazelrc";
const SETUP: &str = ".github/actions/setup-bazel/action.yml";
const REPORT_ACTION: &str = ".github/actions/remote-fallback-report/action.yml";
const REPORT_USES: &str = "uses: ./.github/actions/remote-fallback-report";
const FALLBACK_LINE: &str = "common:remote --remote_local_fallback";

fn code_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// Why tools/remote.bazelrc does not fall back, or None when it does.
pub(crate) fn bazelrc_problem(rc: &str) -> Option<String> {
    let scoped = |l: &str| {
        ["common:remote ", "build:remote ", "test:remote "]
            .iter()
            .any(|p| l.starts_with(p))
    };
    let mut on = false;
    for l in code_lines(rc).filter(|l| scoped(l)) {
        for flag in l.split_whitespace().skip(1) {
            match flag {
                "--remote_local_fallback"
                | "--remote_local_fallback=true"
                | "--remote_local_fallback=1"
                | "--remote_local_fallback=yes" => on = true,
                "--noremote_local_fallback"
                | "--remote_local_fallback=false"
                | "--remote_local_fallback=0"
                | "--remote_local_fallback=no" => on = false,
                _ => {}
            }
        }
    }
    if on {
        None
    } else {
        Some(format!(
            "no `{FALLBACK_LINE}` in effect: one refused or unreachable remote call fails the whole lane (2026-12-17, Exit 34)"
        ))
    }
}

/// Why setup-bazel does not log remote gRPC calls where the report looks, or
/// None when it does.
pub(crate) fn setup_problem(action: &str) -> Option<String> {
    let logs = code_lines(action).any(|l| {
        l.contains("common:remote --remote_grpc_log=") && l.contains("bazel-remote-grpc.log")
    });
    if logs {
        None
    } else {
        Some(
            "setup-bazel no longer writes `common:remote --remote_grpc_log=$RUNNER_TEMP/bazel-remote-grpc.log`, so remote-fallback-report has nothing to read and every fallback goes unseen"
                .to_string(),
        )
    }
}

/// One step of a job: its lines, comments dropped.
#[derive(Debug, Default)]
struct Step {
    text: String,
}

#[derive(Debug, Default)]
struct Job {
    id: String,
    line: usize,
    steps: Vec<Step>,
}

fn indent(l: &str) -> usize {
    l.len() - l.trim_start_matches(' ').len()
}

/// The jobs of a workflow and their steps. Enough YAML for this repo's
/// workflows: top-level `jobs:`, job ids at one indent, `steps:` lists.
fn jobs(content: &str) -> Vec<Job> {
    let mut out: Vec<Job> = Vec::new();
    let mut in_jobs = false;
    let mut job_indent: Option<usize> = None;
    let mut steps_indent: Option<usize> = None; // indent of the `steps:` key
    let mut item_indent: Option<usize> = None; // indent of its `- ` items
    for (n, raw) in content.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        if ind == 0 {
            in_jobs = line.starts_with("jobs:") && line["jobs:".len()..].trim().is_empty();
            job_indent = None;
            steps_indent = None;
            item_indent = None;
            continue;
        }
        if !in_jobs {
            continue;
        }
        let ji = *job_indent.get_or_insert(ind);
        if ind == ji {
            out.push(Job {
                id: t.trim_end_matches(':').to_string(),
                line: n + 1,
                steps: Vec::new(),
            });
            steps_indent = None;
            item_indent = None;
            continue;
        }
        let Some(job) = out.last_mut() else { continue };
        if t == "steps:" {
            steps_indent = Some(ind);
            item_indent = None;
            continue;
        }
        let Some(si) = steps_indent else { continue };
        if ind <= si {
            steps_indent = None;
            item_indent = None;
            continue;
        }
        if t.starts_with("- ") || t == "-" {
            let ii = *item_indent.get_or_insert(ind);
            if ind == ii {
                job.steps.push(Step::default());
            }
        }
        if let Some(step) = job.steps.last_mut() {
            step.text.push_str(t);
            step.text.push('\n');
        }
    }
    out
}

/// Does this step run a Bazel build with `--config=remote`?
fn builds_remotely(step: &Step) -> bool {
    let t = &step.text;
    let mut rest = t.as_str();
    while let Some(at) = rest.find("--config=remote") {
        let after = &rest[at + "--config=remote".len()..];
        let next = after.chars().next();
        if !matches!(next, Some(c) if c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return true;
        }
        rest = after;
    }
    // tools/ci/src/affected_targets passes --config=remote itself.
    t.lines().any(|l| {
        let l = l.trim_start_matches("- ").trim();
        l.starts_with("run:") && l.trim_end().ends_with("/affected-targets")
    })
}

fn reports(step: &Step) -> bool {
    let t = &step.text;
    let uses = t
        .lines()
        .any(|l| l.trim_start_matches("- ").trim() == REPORT_USES);
    let runs_after_failure = t.lines().any(|l| {
        let l = l.trim_start_matches("- ").trim();
        l.starts_with("if:") && (l.contains("always()") || l.contains("!cancelled()"))
    });
    uses && runs_after_failure
}

/// For each job that builds remotely but reports no fallback after its last
/// remote build: (job id, line, why).
pub(crate) fn workflow_problems(content: &str) -> Vec<(String, usize, String)> {
    let mut problems = Vec::new();
    for job in jobs(content) {
        let Some(last) = job.steps.iter().rposition(builds_remotely) else {
            continue;
        };
        if !job.steps[last + 1..].iter().any(reports) {
            let has_report = job.steps.iter().any(|s| {
                s.text
                    .lines()
                    .any(|l| l.trim_start_matches("- ").trim() == REPORT_USES)
            });
            let why = if has_report {
                "its remote-fallback-report step comes before its last --config=remote build, or lacks `if: always()`/`!cancelled()`"
            } else {
                "builds with --config=remote but never runs remote-fallback-report, so a fallback to the runner goes unseen"
            };
            problems.push((job.id.clone(), job.line, why.to_string()));
        }
    }
    problems
}

pub fn check_remote_fallback(ctx: &Context) {
    let read = |rel: &str| fs::read_to_string(format!("{}/{}", ctx.root, rel));

    match read(RC) {
        Err(_) => ctx.emit_fail(
            GROUP, RC, "missing", FALLBACK_LINE,
            "the committed RBE config is gone",
            "restore tools/remote.bazelrc (bazel run //tools/remote:setup writes a fresh one)",
        ),
        Ok(rc) => match bazelrc_problem(&rc) {
            None => ctx.emit_ok(GROUP, RC, FALLBACK_LINE, FALLBACK_LINE,
                "a refused or unreachable remote call runs the action on the runner instead of failing the lane"),
            Some(why) => ctx.emit_fail(GROUP, RC, "no fallback", FALLBACK_LINE, &why,
                &format!("add `{FALLBACK_LINE}` to {RC} (and the template in tools/remote/src/main.rs)")),
        },
    }

    let want_log = "common:remote --remote_grpc_log=$RUNNER_TEMP/bazel-remote-grpc.log";
    match read(SETUP) {
        Err(_) => ctx.emit_fail(GROUP, SETUP, "missing", want_log,
            "the shared setup action is gone, so nothing turns on the gRPC log the fallback report reads",
            "restore the composite, or move this check to wherever CI's bazelrc is now written"),
        Ok(a) => match setup_problem(&a) {
            None => ctx.emit_ok(GROUP, SETUP, want_log, want_log,
                "every --config=remote build in CI records its remote calls for remote-fallback-report"),
            Some(why) => ctx.emit_fail(GROUP, SETUP, "not logged", want_log, &why,
                "write the line into ~/.bazelrc in setup-bazel, as the step 'Log remote gRPC calls for the fallback report' does"),
        },
    }

    if read(REPORT_ACTION).is_err() {
        ctx.emit_fail(
            GROUP,
            REPORT_ACTION,
            "missing",
            "present",
            "the composite that reports remote fallbacks is gone",
            "restore .github/actions/remote-fallback-report",
        );
    }

    let dir = format!("{}/.github/workflows", ctx.root);
    let Ok(entries) = fs::read_dir(&dir) else {
        ctx.emit_fail(
            GROUP,
            ".github/workflows",
            "unreadable",
            "readable",
            "cannot list the workflows",
            "check the checkout",
        );
        return;
    };
    let mut files: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".yaml") || n.ends_with(".yml"))
        .collect();
    files.sort();
    let mut jobs_checked = 0;
    for name in files {
        let rel = format!(".github/workflows/{name}");
        let Ok(content) = read(&rel) else { continue };
        let remote_jobs = jobs(&content)
            .iter()
            .filter(|j| j.steps.iter().any(builds_remotely))
            .count();
        if remote_jobs == 0 {
            continue;
        }
        jobs_checked += remote_jobs;
        let problems = workflow_problems(&content);
        if problems.is_empty() {
            ctx.emit_ok(
                GROUP,
                &rel,
                &format!("{remote_jobs} remote job(s) report"),
                "reported",
                "each --config=remote job runs remote-fallback-report after its builds",
            );
        }
        for (job, line, why) in problems {
            ctx.emit_fail(GROUP, &format!("{rel}:{line}"), &job, "reported", &why,
                "add `- name: Report remote execution fallbacks` / `if: always()` / `uses: ./.github/actions/remote-fallback-report` after the job's last --config=remote build (presubmit.yaml: edit tools/pipeline/gen/src/render.rs and regenerate)");
        }
    }
    if jobs_checked == 0 {
        ctx.emit_fail(GROUP, ".github/workflows", "0 remote jobs", "at least one",
            "found no job that builds with --config=remote: the parser or the workflow layout changed, so this check guards nothing",
            "fix the parser in tools/conformance/src/checks/remote_fallback.rs");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_committed_rc_shape_passes_and_its_absence_fails() {
        assert_eq!(bazelrc_problem("common:remote --remote_executor=grpcs://x\ncommon:remote --remote_local_fallback\n"), None);
        assert!(bazelrc_problem("common:remote --remote_executor=grpcs://x\n").is_some());
        // A commented-out line does not count.
        assert!(bazelrc_problem("# common:remote --remote_local_fallback\n").is_some());
        // The last word wins, as in Bazel.
        assert!(bazelrc_problem(
            "common:remote --remote_local_fallback\nbuild:remote --noremote_local_fallback\n"
        )
        .is_some());
        // Another config's fallback is not :remote's.
        assert!(bazelrc_problem("common:ci --remote_local_fallback\n").is_some());
    }

    #[test]
    fn setup_bazel_must_log_where_the_report_reads() {
        assert_eq!(setup_problem("      run: printf '\\ncommon:remote --remote_grpc_log=%s\\n' \"${RUNNER_TEMP}/bazel-remote-grpc.log\" >> \"${HOME}/.bazelrc\"\n"), None);
        assert!(
            setup_problem("# common:remote --remote_grpc_log=x/bazel-remote-grpc.log\n").is_some()
        );
        assert!(setup_problem("common --announce_rc\n").is_some());
    }

    const OK: &str = "\
on: push
jobs:
  build:
    runs-on: ubuntu-26.04
    steps:
      - uses: actions/checkout@x
      - name: Build
        run: |
          # --config=remotecache-ci is not remote execution
          bazel test --config=remote //...
      - name: Report remote execution fallbacks
        if: always()
        uses: ./.github/actions/remote-fallback-report
  cache-only:
    runs-on: ubuntu-26.04
    steps:
      - run: bazel build --config=remotecache-ci //...
  docs:
    steps:
      # mentions --config=remote only in a comment
      - run: echo hi
";

    #[test]
    fn a_remote_job_with_a_report_after_it_passes_and_others_need_none() {
        assert!(
            workflow_problems(OK).is_empty(),
            "{:?}",
            workflow_problems(OK)
        );
    }

    #[test]
    fn a_remote_job_without_a_report_fails() {
        let bad = OK.replace(
            "      - name: Report remote execution fallbacks\n        if: always()\n        uses: ./.github/actions/remote-fallback-report\n",
            "",
        );
        let p = workflow_problems(&bad);
        assert_eq!(p.len(), 1, "{p:?}");
        assert_eq!(p[0].0, "build");
        assert!(
            p[0].2.contains("never runs remote-fallback-report"),
            "{}",
            p[0].2
        );
    }

    #[test]
    fn a_report_that_skips_red_builds_or_comes_first_fails() {
        let no_always = OK.replace("        if: always()\n", "");
        assert_eq!(workflow_problems(&no_always).len(), 1);
        let before = "\
jobs:
  build:
    steps:
      - name: Report remote execution fallbacks
        if: always()
        uses: ./.github/actions/remote-fallback-report
      - run: bazel build --config=remote //...
";
        let p = workflow_problems(before);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].2.contains("comes before"), "{}", p[0].2);
    }

    #[test]
    fn the_affected_targets_binary_counts_as_a_remote_build() {
        let wf = "\
jobs:
  build-test:
    steps:
      - name: Build + test affected targets (PR)
        run: ${{ runner.temp }}/affected-targets
";
        assert_eq!(workflow_problems(wf).len(), 1);
        let wf_ok = format!("{wf}      - name: Report\n        if: always()\n        uses: ./.github/actions/remote-fallback-report\n");
        assert!(workflow_problems(&wf_ok).is_empty());
    }

    #[test]
    fn the_real_workflows_all_report() {
        // //:workflow_files is this test's data, so the real tree is here.
        let Ok(entries) = fs::read_dir(".github/workflows") else {
            return;
        };
        let mut remote_jobs = 0;
        for e in entries.flatten() {
            let p = e.path();
            if !matches!(p.extension().and_then(|x| x.to_str()), Some("yaml" | "yml")) {
                continue;
            }
            let content = fs::read_to_string(&p).unwrap();
            remote_jobs += jobs(&content)
                .iter()
                .filter(|j| j.steps.iter().any(builds_remotely))
                .count();
            let problems = workflow_problems(&content);
            assert!(problems.is_empty(), "{}: {problems:?}", p.display());
        }
        assert!(
            remote_jobs >= 40,
            "found only {remote_jobs} --config=remote jobs: the parser lost them"
        );
    }
}
