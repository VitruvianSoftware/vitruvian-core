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

//! Black-box tests for //tools/ci:queue_runner_watch: each decision the
//! watcher makes, with a fake gh that answers the canary's state and the
//! variable's value and logs every call. Runs the REAL binary, as the
//! queue-runner-watch workflow does. Ported case for case from the former
//! queue-runner-watch_test.sh.

use ci_testkit::{bin, read, write_exe, Output, Run, TempDir};

const FAKE_GH: &str = r#"#!/usr/bin/env bash
echo "$*" >>"$FAKE_DIR/calls"
case "$*" in
  *"/jobs"*) if [ "${FAKE_NOJOB:-}" = 1 ]; then :; else echo "$FAKE_CANARY"; fi ;;
  # The real gh prints the API's error body on STDOUT for a 404, then exits 1.
  *"/variables/QUEUE_RUNNER_FALLBACK"*"--jq"*)
    if [ "$FAKE_VAR" = missing ]; then
      echo '{"message":"Not Found","documentation_url":"https://docs.github.com/rest/actions/variables#get-a-repository-variable","status":"404"}'
      exit 1
    fi
    echo "$FAKE_VAR" ;;
esac
"#;

struct Watch {
    dir: TempDir,
}

struct Ran {
    out: Output,
    calls: String,
}

impl Ran {
    fn wrote(&self, needle: &str) -> bool {
        self.calls.contains(needle)
    }
    fn no_write(&self) -> bool {
        !self.calls.lines().any(|l| {
            (l.contains("-X PATCH ") || l.contains("-X POST "))
                && l.contains("repos/o/r/actions/variables")
        })
    }
    fn why(&self) -> String {
        format!(
            "rc={} out={:?} calls={:?}",
            self.out.code,
            self.out.all(),
            self.calls
        )
    }
}

impl Watch {
    fn new() -> Watch {
        let dir = TempDir::new();
        write_exe(dir.join("gh"), FAKE_GH);
        Watch { dir }
    }

    /// The shell suite's run <canary state> <variable value> [nojob].
    fn run(&self, canary: &str, var: &str, nojob: bool) -> Ran {
        let _ = std::fs::remove_file(self.dir.join("calls"));
        let out = Run::new(&bin("BIN"))
            .env("FAKE_DIR", self.dir.path())
            .env("FAKE_CANARY", canary)
            .env("FAKE_VAR", var)
            .env("FAKE_NOJOB", if nojob { "1" } else { "" })
            .env("GH_BIN", self.dir.join("gh"))
            .env("REPO", "o/r")
            .env("RUN_ID", "7")
            .env("WAIT_SECONDS", "0")
            .env_remove("CANARY_JOB")
            .go();
        Ran {
            out,
            calls: read(self.dir.join("calls")),
        }
    }
}

const PATCH: &str = "-X PATCH repos/o/r/actions/variables/QUEUE_RUNNER_FALLBACK -f value=";

// == healthy canary ==

#[test]
fn a_canary_that_is_running_clears_the_fallback() {
    let r = Watch::new().run("in_progress ", "on", false);
    assert!(
        r.out.code == 0 && r.wrote(&format!("{PATCH}off")),
        "{}",
        r.why()
    );
}

#[test]
fn a_canary_that_finished_clears_the_fallback() {
    let r = Watch::new().run("completed success", "on", false);
    assert!(r.wrote("-f value=off"), "{}", r.why());
}

#[test]
fn already_off_writes_nothing() {
    let r = Watch::new().run("in_progress ", "off", false);
    assert!(r.out.code == 0 && r.no_write(), "{}", r.why());
}

// == unhealthy canary ==

#[test]
fn a_canary_nobody_took_sets_the_fallback_warns_and_is_cancelled() {
    let r = Watch::new().run("queued ", "off", false);
    assert!(
        r.out.code == 0
            && r.wrote(&format!("{PATCH}on"))
            && r.wrote("-X POST repos/o/r/actions/runs/7/cancel")
            && r.out.all().contains("::warning::"),
        "{}",
        r.why()
    );
}

#[test]
fn a_canary_that_failed_sets_the_fallback_with_nothing_to_cancel() {
    let r = Watch::new().run("completed failure", "off", false);
    assert!(r.wrote("-f value=on") && !r.wrote("/cancel"), "{}", r.why());
}

#[test]
fn a_canary_waiting_for_approval_or_capacity_sets_the_fallback() {
    let r = Watch::new().run("waiting ", "off", false);
    assert!(r.wrote("-f value=on"), "{}", r.why());
}

#[test]
fn already_on_is_not_rewritten_but_the_stuck_canary_is_still_cancelled() {
    let r = Watch::new().run("queued ", "on", false);
    assert!(
        r.out.code == 0 && r.no_write() && r.wrote("/cancel"),
        "{}",
        r.why()
    );
}

// == first run: the variable does not exist yet ==

#[test]
fn a_missing_variable_is_created_as_on() {
    let r = Watch::new().run("queued ", "missing", false);
    assert!(
        r.wrote("-X POST repos/o/r/actions/variables -f name=QUEUE_RUNNER_FALLBACK -f value=on"),
        "{}",
        r.why()
    );
}

#[test]
fn a_missing_variable_is_created_as_off_when_the_canary_runs() {
    let r = Watch::new().run("in_progress ", "missing", false);
    assert!(
        r.wrote("-X POST repos/o/r/actions/variables -f name=QUEUE_RUNNER_FALLBACK -f value=off"),
        "{}",
        r.why()
    );
}

// == cannot decide ==

#[test]
fn no_canary_job_in_the_run_fails_and_changes_nothing() {
    let r = Watch::new().run("", "on", true);
    assert!(r.out.code != 0 && r.no_write(), "{}", r.why());
    assert!(
        r.out.stderr.contains("no job named 'canary' in run 7"),
        "{}",
        r.why()
    );
}

#[test]
fn repo_and_run_id_are_required() {
    let w = Watch::new();
    for missing in ["REPO", "RUN_ID"] {
        let o = Run::new(&bin("BIN"))
            .env("FAKE_DIR", w.dir.path())
            .env("GH_BIN", w.dir.join("gh"))
            .env("REPO", "o/r")
            .env("RUN_ID", "7")
            .env("WAIT_SECONDS", "0")
            .env_remove(missing)
            .go();
        assert_ne!(o.code, 0, "ran without {missing}: {o:?}");
        assert_eq!(read(w.dir.join("calls")), "", "called gh without {missing}");
    }
}

// == the real --jq filter ==
//
// The fake gh above answers the canary's state directly, so it never runs the
// filter the watcher sends. This one does: it pipes a GitHub-shaped jobs
// response through the watcher's OWN --jq expression with Bazel's jq. A filter
// jq cannot parse prints nothing, which the watcher reads as "no job named
// canary" -- the merge-queue failure on run 41371376294.

const JQ_GH: &str = r#"#!/usr/bin/env bash
echo "$*" >>"$FAKE_DIR/calls"
case "$*" in
  *"/jobs"*)
    expr="" prev=""
    for a in "$@"; do [ "$prev" = --jq ] && expr="$a"; prev="$a"; done
    [ -n "$expr" ] || { echo "fake gh: no --jq" >&2; exit 98; }
    printf '%s' "$FAKE_JSON" | "$JQ" -r "$expr" ;;
  *"/variables/QUEUE_RUNNER_FALLBACK"*"--jq"*) echo on ;;
esac
"#;

/// Bazel's jq (from $JQ_BIN, an exec path the runfiles tree spells `../`).
fn jq() -> std::path::PathBuf {
    let raw = std::env::var("JQ_BIN").expect("JQ_BIN is set by BUILD");
    let rel = match raw.strip_prefix("external/") {
        Some(rest) => format!("../{rest}"),
        None => raw,
    };
    std::fs::canonicalize(&rel).unwrap_or_else(|e| panic!("JQ_BIN={rel}: {e}"))
}

fn run_real_filter(json: &str) -> Ran {
    let dir = TempDir::new();
    write_exe(dir.join("gh"), JQ_GH);
    let out = Run::new(&bin("BIN"))
        .env("FAKE_DIR", dir.path())
        .env("FAKE_JSON", json)
        .env("JQ", jq())
        .env("GH_BIN", dir.join("gh"))
        .env("REPO", "o/r")
        .env("RUN_ID", "7")
        .env("WAIT_SECONDS", "0")
        .env_remove("CANARY_JOB")
        .go();
    Ran {
        out,
        calls: read(dir.join("calls")),
    }
}

#[test]
fn the_real_filter_reads_a_finished_canary_from_the_jobs_api() {
    let r = run_real_filter(
        r#"{"total_count":2,"jobs":[
             {"name":"other","status":"completed","conclusion":"failure"},
             {"name":"canary","status":"completed","conclusion":"success"}]}"#,
    );
    assert!(
        r.out.code == 0
            && r.out.stdout.contains("the canary completed (success)")
            && r.wrote(&format!("{PATCH}off")),
        "{}",
        r.why()
    );
}

#[test]
fn the_real_filter_reads_a_null_conclusion_as_empty() {
    let r = run_real_filter(
        r#"{"total_count":1,"jobs":[
             {"name":"canary","status":"in_progress","conclusion":null}]}"#,
    );
    assert!(
        r.out.code == 0 && r.out.stdout.contains("the canary in_progress: homelab"),
        "{}",
        r.why()
    );
}

#[test]
fn polls_until_a_queued_canary_starts_under_burst_load() {
    let dir = TempDir::new();
    write_exe(
        dir.join("gh"),
        r#"#!/usr/bin/env bash
echo "$*" >>"$FAKE_DIR/calls"
case "$*" in
  *"/jobs"*)
    if [ ! -f "$FAKE_DIR/polled_once" ]; then
      : >"$FAKE_DIR/polled_once"
      echo "queued "
    else
      echo "in_progress "
    fi ;;
  *"/variables/QUEUE_RUNNER_FALLBACK"*"--jq"*) echo "on" ;;
esac
"#,
    );
    let out = Run::new(&bin("BIN"))
        .env("FAKE_DIR", dir.path())
        .env("GH_BIN", dir.join("gh"))
        .env("REPO", "o/r")
        .env("RUN_ID", "7")
        .env("WAIT_SECONDS", "2")
        .env("POLL_SECONDS", "1")
        .env_remove("CANARY_JOB")
        .go();
    let r = Ran {
        out,
        calls: read(dir.join("calls")),
    };
    assert!(
        r.out.code == 0 && r.wrote(&format!("{PATCH}off")) && !r.wrote("/cancel"),
        "{}",
        r.why()
    );
}

#[test]
fn cancels_orphaned_merge_group_runs_whose_queue_branch_is_gone() {
    let dir = TempDir::new();
    write_exe(
        dir.join("gh"),
        r#"#!/usr/bin/env bash
echo "$*" >>"$FAKE_DIR/calls"
case "$*" in
  *"/actions/runs?event=merge_group&status=in_progress"*)
    printf '101 gh-readonly-queue/main/pr-1-dead\n102 gh-readonly-queue/main/pr-2-live\n7 gh-readonly-queue/main/pr-7-self\n' ;;
  *"/actions/runs?event=merge_group&status=queued"*)
    printf '103 gh-readonly-queue/main/pr-3-dead\n' ;;
  *"/git/matching-refs/heads/gh-readonly-queue/main/"*)
    printf 'refs/heads/gh-readonly-queue/main/pr-2-live\nrefs/heads/gh-readonly-queue/main/pr-7-self\n' ;;
  *"/jobs"*)
    echo "in_progress " ;;
  *"/variables/QUEUE_RUNNER_FALLBACK"*"--jq"*)
    echo "off" ;;
esac
"#,
    );
    let out = Run::new(&bin("BIN"))
        .env("FAKE_DIR", dir.path())
        .env("GH_BIN", dir.join("gh"))
        .env("REPO", "o/r")
        .env("RUN_ID", "7")
        .env("WAIT_SECONDS", "0")
        .env_remove("CANARY_JOB")
        .go();
    let r = Ran {
        out,
        calls: read(dir.join("calls")),
    };
    assert!(
        r.out.code == 0
            && r.wrote("-X POST repos/o/r/actions/runs/101/cancel")
            && r.wrote("-X POST repos/o/r/actions/runs/103/cancel")
            && !r.wrote("runs/102/cancel")
            && !r.wrote("runs/7/cancel")
            && r.out
                .stdout
                .contains("cancelled orphaned merge_group run 101"),
        "{}",
        r.why()
    );
}

#[test]
fn a_queued_canary_keeps_fallback_off_when_live_merge_group_runs_are_in_progress() {
    let dir = TempDir::new();
    write_exe(
        dir.join("gh"),
        r#"#!/usr/bin/env bash
echo "$*" >>"$FAKE_DIR/calls"
case "$*" in
  *"/actions/runs?event=merge_group&status=in_progress"*)
    printf '202 gh-readonly-queue/main/pr-2-live\n' ;;
  *"/actions/runs?event=merge_group&status=queued"*)
    ;;
  *"/git/matching-refs/heads/gh-readonly-queue/main/"*)
    printf 'refs/heads/gh-readonly-queue/main/pr-2-live\n' ;;
  *"/jobs"*)
    echo "queued " ;;
  *"/variables/QUEUE_RUNNER_FALLBACK"*"--jq"*)
    echo "off" ;;
esac
"#,
    );
    let out = Run::new(&bin("BIN"))
        .env("FAKE_DIR", dir.path())
        .env("GH_BIN", dir.join("gh"))
        .env("REPO", "o/r")
        .env("RUN_ID", "7")
        .env("WAIT_SECONDS", "0")
        .env_remove("CANARY_JOB")
        .go();
    let r = Ran {
        out,
        calls: read(dir.join("calls")),
    };
    assert!(
        r.out.code == 0
            && r.no_write()
            && !r.wrote("/cancel")
            && r.out
                .stdout
                .contains("merge_group runs are in_progress: homelab runners are busy"),
        "{}",
        r.why()
    );
}

// == burst deduplication (`dedup` subcommand) ==

// 2026-01-01T00:10:00Z
const TEST_NOW: &str = "1767226200";

const DEDUP_GH: &str = r#"#!/usr/bin/env bash
echo "$*" >>"$FAKE_DIR/calls"
case "$*" in
  *"/workflows/queue-runner-watch.yaml/runs"*)
    if [ "${FAKE_RUNS_FAIL:-}" = 1 ]; then
      exit 1
    fi
    printf '%s' "${FAKE_RUNS:-}" ;;
  *"/actions/runs/"*"/jobs"*)
    run_id=""
    for a in "$@"; do
      case "$a" in
        *actions/runs/*/jobs*)
          run_id="${a##*actions/runs/}"
          run_id="${run_id%%/jobs*}" ;;
      esac
    done
    case "$run_id" in
      10) printf '%s' "${FAKE_JOBS_10:-}" ;;
      11) printf '%s' "${FAKE_JOBS_11:-}" ;;
      6)  printf '%s' "${FAKE_JOBS_6:-}" ;;
      8)  printf '%s' "${FAKE_JOBS_8:-}" ;;
      *)  printf '%s' "${FAKE_JOBS_DEFAULT:-}" ;;
    esac ;;
esac
"#;

fn run_dedup(
    runs: &str,
    jobs_10: &str,
    jobs_11: &str,
    extra_env: &[(&str, &str)],
) -> (Output, String, String) {
    let dir = TempDir::new();
    write_exe(dir.join("gh"), DEDUP_GH);
    let gho = dir.join("gho");
    let mut cmd = Run::new(&bin("BIN"))
        .arg("dedup")
        .env("FAKE_DIR", dir.path())
        .env("FAKE_RUNS", runs)
        .env("FAKE_JOBS_10", jobs_10)
        .env("FAKE_JOBS_11", jobs_11)
        .env("GH_BIN", dir.join("gh"))
        .env("REPO", "o/r")
        .env("RUN_ID", "7")
        .env("EVENT_NAME", "merge_group")
        .env("DEDUP_WINDOW_SECONDS", "360")
        .env("IN_PROGRESS_WINDOW_SECONDS", "720")
        .env("NOW_EPOCH", TEST_NOW)
        .env("GITHUB_OUTPUT", &gho)
        .env_remove("CANARY_JOB");
    for (k, v) in extra_env {
        cmd = cmd.env(k, v);
    }
    let out = cmd.go();
    (out, read(&gho), read(dir.join("calls")))
}

#[test]
fn dedup_skips_when_recent_canary_succeeded_within_window() {
    let runs = "10\tcompleted\tsuccess\t2026-01-01T00:07:30Z\t2026-01-01T00:08:00Z\n";
    let (out, gho, _) = run_dedup(runs, "completed\tsuccess\n", "", &[]);
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=false\n", "{}", out.all());
}

#[test]
fn dedup_runs_when_recent_success_exceeds_window() {
    let runs = "10\tcompleted\tsuccess\t2026-01-01T00:02:00Z\t2026-01-01T00:03:20Z\n";
    let (out, gho, _) = run_dedup(runs, "completed\tsuccess\n", "", &[]);
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=true\n", "{}", out.all());
}

#[test]
fn dedup_ignores_skipped_runs_so_outage_detection_never_chains() {
    // Run 11 finished 30s ago as `completed/success`, but its `canary` job was `skipped`.
    // Run 10 finished 10 minutes ago (outside the 360s window). Must NOT skip!
    let runs = "\
11\tcompleted\tsuccess\t2026-01-01T00:09:20Z\t2026-01-01T00:09:30Z
10\tcompleted\tsuccess\t2025-12-31T23:59:30Z\t2026-01-01T00:00:00Z
";
    let (out, gho, _) = run_dedup(runs, "completed\tsuccess\n", "completed\tskipped\n", &[]);
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=true\n", "{}", out.all());
}

#[test]
fn dedup_ignores_failed_or_cancelled_runs_so_outage_detection_keeps_running() {
    let runs = "\
11\tcompleted\tfailure\t2026-01-01T00:09:00Z\t2026-01-01T00:09:30Z
10\tcompleted\tcancelled\t2026-01-01T00:08:00Z\t2026-01-01T00:08:30Z
";
    let (out, gho, _) = run_dedup(runs, "", "", &[]);
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=true\n", "{}", out.all());
}

#[test]
fn dedup_skips_when_active_canary_is_already_queued_or_running() {
    for jstate in ["queued\t\n", "in_progress\t\n"] {
        let runs = "10\tin_progress\t\t2026-01-01T00:08:00Z\t2026-01-01T00:08:00Z\n";
        let (out, gho, _) = run_dedup(runs, jstate, "", &[]);
        assert_eq!(out.code, 0, "{jstate}: {}", out.all());
        assert_eq!(gho, "run=false\n", "{jstate}: {}", out.all());
    }
}

#[test]
fn dedup_ignores_stale_in_progress_run_past_window() {
    let runs = "10\tin_progress\t\t2025-12-31T23:55:00Z\t2025-12-31T23:55:00Z\n";
    let (out, gho, _) = run_dedup(runs, "queued\t\n", "", &[]);
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=true\n", "{}", out.all());
}

#[test]
fn dedup_tie_breaks_simultaneous_in_flight_runs_by_run_id() {
    // Run 6 (< 7) is in_progress without a canary job yet -> run 7 yields.
    let runs_older = "6\tin_progress\t\t2026-01-01T00:09:55Z\t2026-01-01T00:09:55Z\n";
    let (out, gho, _) = run_dedup(runs_older, "", "", &[("FAKE_JOBS_6", "")]);
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=false\n", "{}", out.all());

    // Run 8 (> 7) is in_progress without a canary job yet -> run 7 proceeds.
    let runs_newer = "8\tin_progress\t\t2026-01-01T00:09:55Z\t2026-01-01T00:09:55Z\n";
    let (out, gho, _) = run_dedup(runs_newer, "", "", &[("FAKE_JOBS_8", "")]);
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=true\n", "{}", out.all());
}

#[test]
fn dedup_always_runs_on_workflow_dispatch() {
    let runs = "10\tcompleted\tsuccess\t2026-01-01T00:09:30Z\t2026-01-01T00:09:50Z\n";
    let (out, gho, calls) = run_dedup(
        runs,
        "completed\tsuccess\n",
        "",
        &[("EVENT_NAME", "workflow_dispatch")],
    );
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=true\n", "{}", out.all());
    assert_eq!(calls, "", "workflow_dispatch must not even query gh");
}

#[test]
fn dedup_fails_safe_when_gh_api_errors() {
    let (out, gho, _) = run_dedup("", "", "", &[("FAKE_RUNS_FAIL", "1")]);
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(gho, "run=true\n", "{}", out.all());
}

#[test]
fn dedup_real_jq_filters_parse_github_shaped_runs_and_jobs() {
    let dir = TempDir::new();
    write_exe(
        dir.join("gh"),
        r#"#!/usr/bin/env bash
expr="" prev=""
for a in "$@"; do [ "$prev" = --jq ] && expr="$a"; prev="$a"; done
[ -n "$expr" ] || { echo "fake gh: no --jq" >&2; exit 98; }
case "$*" in
  *"/workflows/queue-runner-watch.yaml/runs"*) printf '%s' "$FAKE_RUNS_JSON" | "$JQ" -r "$expr" ;;
  *"/actions/runs/"*"/jobs"*) printf '%s' "$FAKE_JOBS_JSON" | "$JQ" -r "$expr" ;;
esac
"#,
    );
    let gho = dir.join("gho");
    let runs_json = r#"{"total_count":2,"workflow_runs":[
        {"id":7,"status":"in_progress","conclusion":null,"created_at":"2026-01-01T00:10:00Z","updated_at":"2026-01-01T00:10:00Z"},
        {"id":10,"status":"completed","conclusion":"success","created_at":"2026-01-01T00:08:00Z","updated_at":"2026-01-01T00:08:30Z"}
    ]}"#;
    let jobs_json = r#"{"total_count":2,"jobs":[
        {"name":"dedup","status":"completed","conclusion":"success"},
        {"name":"canary","status":"completed","conclusion":"success"}
    ]}"#;
    let out = Run::new(&bin("BIN"))
        .arg("dedup")
        .env("JQ", jq())
        .env("FAKE_RUNS_JSON", runs_json)
        .env("FAKE_JOBS_JSON", jobs_json)
        .env("GH_BIN", dir.join("gh"))
        .env("REPO", "o/r")
        .env("RUN_ID", "7")
        .env("EVENT_NAME", "merge_group")
        .env("DEDUP_WINDOW_SECONDS", "360")
        .env("NOW_EPOCH", TEST_NOW)
        .env("GITHUB_OUTPUT", &gho)
        .env_remove("CANARY_JOB")
        .go();
    assert_eq!(out.code, 0, "{}", out.all());
    assert_eq!(read(&gho), "run=false\n", "{}", out.all());
}
