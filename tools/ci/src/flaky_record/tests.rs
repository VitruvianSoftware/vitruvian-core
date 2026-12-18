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

//! Black-box tests: the real flaky_record binary against a fake `gh` that
//! answers from fixture files and logs every call (never the real GitHub).
//! Also checks that flaky-record.yaml watches the workflows whose merge-queue
//! test runs retry a failing test.

use ci_testkit::{assert_has, assert_lacks, bin, read, write, write_exe, Output, Run, TempDir};

const FAKE_GH: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$*" >> "${FAKE_GH_LOG}"
answer() {
  if [ -f "${FX}/$1.rc" ]; then echo "gh: HTTP 502" >&2; exit 1; fi
  [ -f "${FX}/$1" ] && cat "${FX}/$1"
  exit 0
}
case "$1" in
  issue)
    case "$2" in
      list)
        case "$*" in
          *"weekly report"*) answer weekly_issues ;;
        esac
        answer issues ;;
      create)
        # gh issue create -R REPO --title T --body B
        printf '%s' "$8" > "${FX}/created.body"; printf '%s' "$6" > "${FX}/created.title"
        answer create ;;
      comment)
        # gh issue comment N -R REPO --body B
        printf '%s' "$7" > "${FX}/commented.body"; printf '%s' "$3" > "${FX}/commented.n"
        answer comment ;;
    esac
    ;;
  api)
    path=""; allow=""
    for a in "$@"; do
      case "$a" in
        repos/*) [ -z "$path" ] && path="$a" ;;
        --allow-escape-sequences) allow=1 ;;
      esac
    done
    case "$path" in
      */actions/runs/*/jobs*) answer jobs ;;
      */actions/jobs/*/logs)
        id="${path#*/actions/jobs/}"; id="${id%%/*}"
        # As the runner's gh does: a response holding a terminal escape (Bazel's
        # colours) is refused unless the caller allows it.
        if [ -z "$allow" ] && [ -f "${FX}/log.$id" ] && grep -q $'\x1b' "${FX}/log.$id"; then
          echo "gh api: the response contains terminal escape sequences; pass --allow-escape-sequences to output it anyway" >&2
          exit 1
        fi
        answer "log.$id" ;;
      */actions/workflows/*/runs*)
        wf="${path#*/actions/workflows/}"; answer "count.${wf%%/*}" ;;
      */issues/*/comments*)
        n="${path#*/issues/}"; n="${n%%/*}"
        [ -f "${FX}/comments.$n" ] && answer "comments.$n"
        answer comments ;;
      */issues/*)
        n="${path#*/issues/}"
        [ -f "${FX}/issue.$n" ] && answer "issue.$n"
        answer issue ;;
    esac
    echo "unexpected fake gh api path: $path" >&2; exit 99
    ;;
esac
echo "unexpected fake gh invocation: $*" >&2; exit 99
"#;

/// Bazel's summary as a GitHub job log serves it.
fn log_with(lines: &[&str]) -> String {
    let mut s = String::from(
        "2026-12-18T01:08:40.0000000Z \u{1b}[32mINFO: \u{1b}[0mFound 3 test targets...\n",
    );
    for l in lines {
        s.push_str("2026-12-18T01:08:47.2000000Z ");
        s.push_str(l);
        s.push('\n');
    }
    s
}

const FLAKY_LINE: &str = "//tools/gitops:prom_query_test                 \u{1b}[35mFLAKY\u{1b}[0m, failed in 1 out of 2 in 0.4s";

struct Fr {
    dir: TempDir,
}

struct Ran {
    o: Output,
    log: String,
}

impl Ran {
    fn show(&self) -> String {
        format!(
            "exit {}\n--- stdout\n{}--- stderr\n{}--- gh log\n{}",
            self.o.code, self.o.stdout, self.o.stderr, self.log
        )
    }
    fn calls(&self, prefix: &str) -> usize {
        self.log.lines().filter(|l| l.starts_with(prefix)).count()
    }
}

impl Fr {
    /// A run with two jobs: one log shows a flake, the other does not.
    fn new() -> Fr {
        let dir = TempDir::new();
        write_exe(dir.join("bin/gh"), FAKE_GH);
        let f = Fr { dir };
        f.fx(
            "jobs",
            "11\thttps://github.com/o/r/actions/runs/42/job/11\tunit-gitops\n\
             12\thttps://github.com/o/r/actions/runs/42/job/12\tbuild-test\n",
        );
        f.fx(
            "log.11",
            &log_with(&[FLAKY_LINE, "//a:b    \u{1b}[32mPASSED\u{1b}[0m in 1.0s"]),
        );
        f.fx("log.12", &log_with(&["//c:d    PASSED in 2.0s"]));
        f.fx("create", "https://github.com/o/r/issues/900\n");
        f
    }
    fn fx(&self, name: &str, body: &str) {
        write(self.dir.join(format!("fx/{name}")), body);
    }
    fn fail(&self, name: &str) {
        write(self.dir.join(format!("fx/{name}.rc")), "1");
    }
    fn fx_read(&self, name: &str) -> String {
        read(self.dir.join(format!("fx/{name}")))
    }
    fn has(&self, name: &str) -> bool {
        self.dir.join(format!("fx/{name}")).exists()
    }
    fn go(&self) -> Ran {
        let log = self.dir.join("gh.log");
        write(&log, "");
        let summary = self.dir.join("summary.md");
        let o = Run::new(&bin("BIN"))
            .path_first(&self.dir.join("bin"))
            .env("FAKE_GH_LOG", &log)
            .env("FX", self.dir.join("fx"))
            .env("REPO", "o/r")
            .env("RUN_ID", "42")
            .env("RUN_URL", "https://github.com/o/r/actions/runs/42")
            .env("WORKFLOW", "Presubmit")
            .env("HEAD_BRANCH", "gh-readonly-queue/main/pr-6819-0f98bfe54a")
            .env("FLAKY_RECORD_NOW", "1797573600")
            .env("GITHUB_STEP_SUMMARY", &summary)
            .go();
        Ran { o, log: read(&log) }
    }
    /// `flaky_record weekly`.
    fn go_weekly(&self) -> Ran {
        let log = self.dir.join("gh.log");
        write(&log, "");
        let o = Run::new(&bin("BIN"))
            .arg("weekly")
            .path_first(&self.dir.join("bin"))
            .env("FAKE_GH_LOG", &log)
            .env("FX", self.dir.join("fx"))
            .env("REPO", "o/r")
            .env("RUN_URL", "https://github.com/o/r/actions/runs/88")
            .env("FLAKY_RECORD_NOW", "1797573600")
            .env("GITHUB_STEP_SUMMARY", self.dir.join("summary.md"))
            .go();
        Ran { o, log: read(&log) }
    }
    /// `flaky_record nightly` over the given `bazel test --config=quarantine`
    /// output.
    fn go_nightly(&self, bazel_log: &str) -> Ran {
        let log = self.dir.join("gh.log");
        write(&log, "");
        let bazel = self.dir.join("quarantine.log");
        write(&bazel, bazel_log);
        let o = Run::new(&bin("BIN"))
            .arg("nightly")
            .path_first(&self.dir.join("bin"))
            .env("FAKE_GH_LOG", &log)
            .env("FX", self.dir.join("fx"))
            .env("REPO", "o/r")
            .env("RUN_ID", "77")
            .env("RUN_URL", "https://github.com/o/r/actions/runs/77")
            .env("LOG", &bazel)
            .env("FLAKY_RECORD_NOW", "1797573600")
            .env("GITHUB_STEP_SUMMARY", self.dir.join("summary.md"))
            .go();
        Ran { o, log: read(&log) }
    }
}

#[test]
fn a_first_flake_files_an_issue_naming_the_test_the_run_and_the_deadline() {
    let f = Fr::new();
    let r = f.go();
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_eq!(
        f.fx_read("created.title"),
        "Flaky test: //tools/gitops:prom_query_test",
        "{}",
        r.show()
    );
    let body = f.fx_read("created.body");
    assert_has(&body, "<!-- flaky-record run=42 -->", "the marker");
    assert_has(&body, "[unit-gitops](https://github.com/o/r/actions/runs/42/job/11) in [Presubmit run](https://github.com/o/r/actions/runs/42): failed in 1 out of 2", "where it flaked");
    assert_has(&body, "Queued pull request: #6819", "the pull request");
    assert_has(&body, "- Owner: ", "the owner line");
    assert_has(&body, "by **2027-01-01** (14 days)", "the deadline");
    assert_eq!(r.calls("issue create"), 1, "{}", r.show());
    assert_eq!(r.calls("issue comment"), 0, "{}", r.show());
    // Both job logs were read; only the flaky test is filed.
    assert_eq!(
        r.calls("api --allow-escape-sequences repos/o/r/actions/jobs/"),
        2,
        "{}",
        r.show()
    );
    assert_lacks(&body, "//a:b", "a test that passed");
    assert_has(
        &read(f.dir.join("summary.md")),
        "`//tools/gitops:prom_query_test`: filed https://github.com/o/r/issues/900",
        "the job summary",
    );
}

#[test]
fn a_test_with_an_open_issue_gets_a_comment_not_a_second_issue() {
    let f = Fr::new();
    // The search returns a near miss and the exact title; only the exact one counts.
    f.fx(
        "issues",
        "5\tFlaky test: //tools/gitops:prom_query_test_extra\n7\tFlaky test: //tools/gitops:prom_query_test\n",
    );
    f.fx("issue", "<!-- flaky-record run=41 -->\nolder run");
    f.fx("comments", "<!-- flaky-record run=40 -->\n");
    let r = f.go();
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_eq!(r.calls("issue create"), 0, "{}", r.show());
    assert_eq!(f.fx_read("commented.n"), "7", "{}", r.show());
    let c = f.fx_read("commented.body");
    assert_has(&c, "<!-- flaky-record run=42 -->", "the marker");
    assert_has(&c, "flaked again", "the comment");
}

#[test]
fn a_run_already_recorded_posts_nothing() {
    for (issue, comments) in [
        ("<!-- flaky-record run=42 -->\nfiled from this run", ""),
        (
            "filed earlier",
            "<!-- flaky-record run=41 -->\n<!-- flaky-record run=42 -->\n",
        ),
    ] {
        let f = Fr::new();
        f.fx("issues", "7\tFlaky test: //tools/gitops:prom_query_test\n");
        f.fx("issue", issue);
        f.fx("comments", comments);
        let r = f.go();
        assert_eq!(r.o.code, 0, "{}", r.show());
        assert_eq!(
            r.calls("issue create") + r.calls("issue comment"),
            0,
            "{}",
            r.show()
        );
        assert_has(
            &r.o.stdout,
            "already recorded on #7",
            "why nothing was posted",
        );
    }
}

#[test]
fn a_run_without_flakes_posts_nothing() {
    let f = Fr::new();
    f.fx(
        "log.11",
        &log_with(&[
            "//a:b    \u{1b}[32mPASSED\u{1b}[0m in 1.0s",
            "//e:f    FAILED in 2 out of 2 in 1.0s",
        ]),
    );
    let r = f.go();
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_eq!(r.calls("issue "), 0, "{}", r.show());
    assert_has(
        &r.o.stdout,
        "no test flaked in run 42 (2 job log(s) read, 0 unread)",
        "the verdict",
    );
    assert!(!f.has("created.body"));
}

/// Every log is read, coloured ones included: the logs are fetched so that
/// gh prints Bazel's terminal escapes rather than refusing the response.
/// (The first version did not ask, and read none of the logs with Bazel
/// output in them while its runs stayed green.)
#[test]
fn coloured_logs_are_read() {
    let f = Fr::new();
    let r = f.go();
    assert_eq!(r.o.code, 0, "{}", r.show());
    let fetches: Vec<&str> = r
        .log
        .lines()
        .filter(|l| l.contains("/actions/jobs/"))
        .collect();
    assert_eq!(fetches.len(), 2, "{}", r.show());
    for l in fetches {
        assert!(
            l.starts_with("api --allow-escape-sequences repos/o/r/actions/jobs/"),
            "{l}"
        );
    }
    assert_lacks(&r.o.stdout, "cannot read", "an unread log");
    assert_eq!(r.calls("issue create"), 1, "{}", r.show());
}

/// A log that cannot be read turns the run red, after the other logs are
/// still read and their flakes recorded: a recording that missed something
/// never looks like "no test flaked".
#[test]
fn an_unread_log_turns_the_run_red_and_the_rest_is_still_recorded() {
    let f = Fr::new();
    f.fail("log.12");
    let r = f.go();
    assert_eq!(r.o.code, 1, "{}", r.show());
    assert_has(
        &r.o.stdout,
        "::warning title=flaky-record::cannot read the log of job \"build-test\" (12)",
        "the unread log",
    );
    assert_has(
        &r.o.stderr,
        "1 job log(s) of run 42 could not be read",
        "why the run is red",
    );
    assert_eq!(r.calls("issue create"), 1, "{}", r.show());

    let f = Fr::new();
    f.fx("log.11", &log_with(&["//a:b    PASSED in 1.0s"]));
    f.fail("log.12");
    let r = f.go();
    assert_eq!(r.o.code, 1, "{}", r.show());
    assert_has(
        &r.o.stdout,
        "no test flaked in run 42 (1 job log(s) read, 1 unread)",
        "the verdict",
    );
    assert_eq!(r.calls("issue "), 0, "{}", r.show());
}

#[test]
fn a_recording_that_fails_turns_the_run_red() {
    let f = Fr::new();
    f.fail("create");
    let r = f.go();
    assert_eq!(r.o.code, 1, "{}", r.show());
    assert_has(
        &r.o.stderr,
        "//tools/gitops:prom_query_test: could not record it",
        "the failure",
    );

    let f = Fr::new();
    f.fail("jobs");
    let r = f.go();
    assert_eq!(r.o.code, 1, "{}", r.show());
    assert_has(&r.o.stderr, "cannot list the jobs of run 42", "the failure");
}

/// The recorder watches exactly the workflows whose merge-queue test runs
/// retry a failing test: CI (build-test, via affected_targets) and Presubmit
/// (every generated unit).
fn workflows_dir() -> std::path::PathBuf {
    let root = std::env::var("TEST_SRCDIR").expect("TEST_SRCDIR (run under bazel test)");
    let ws = std::env::var("TEST_WORKSPACE").unwrap_or_else(|_| "_main".into());
    std::path::Path::new(&root)
        .join(ws)
        .join(".github/workflows")
}

#[test]
fn the_workflow_watches_the_runs_that_retry() {
    let wf = read(workflows_dir().join("flaky-record.yaml"));
    assert_has(
        &wf,
        "    workflows: [\"CI\", \"Presubmit\"]\n",
        "the watched workflows",
    );
    assert_has(
        &wf,
        "github.event.workflow_run.event == 'merge_group'",
        "merge-queue runs only",
    );
    assert_has(&wf, "tool: flaky_record", "the tool it builds");
    let presubmit = read(workflows_dir().join("presubmit.yaml"));
    assert_has(
        &presubmit,
        "test_flags=(--flaky_test_attempts=2)",
        "Presubmit retries",
    );
    assert_has(&presubmit, "name: Presubmit\n", "the workflow name");
}

// --- nightly: the quarantined tests ------------------------------------------

/// What `bazel test --config=quarantine //...` prints for two quarantined
/// tests run five times each, as the step log holds it.
const NIGHTLY: &str = "(06:40:00) INFO: Found 2 test targets...\n\
    //a:fixed_test           \u{1b}[32mPASSED\u{1b}[0m in 0.4s\n\
      Stats over 5 runs: max = 0.4s, min = 0.1s, avg = 0.2s, dev = 0.1s\n\
    //a:still_test           \u{1b}[31mFAILED\u{1b}[0m in 2 out of 5 in 3.0s\n\
    Executed 2 out of 2 tests: 1 test passes and 1 fails locally.\n";

#[test]
fn each_quarantined_tests_result_goes_on_its_issue() {
    let f = Fr::new();
    f.fx(
        "issues",
        "8\tFlaky test: //a:fixed_test\n9\tFlaky test: //a:still_test\n",
    );
    let r = f.go_nightly(NIGHTLY);
    assert_eq!(r.o.code, 0, "{}", r.show());
    // The fake keeps the last comment; both were posted, one per test.
    assert_eq!(r.calls("issue comment"), 2, "{}", r.show());
    assert_eq!(r.calls("issue create"), 0, "{}", r.show());
    assert!(
        r.log.contains("issue comment 8 -R o/r --body"),
        "{}",
        r.show()
    );
    assert_eq!(f.fx_read("commented.n"), "9", "{}", r.show());
    let c = f.fx_read("commented.body");
    assert_has(&c, "<!-- flaky-record nightly=77 -->", "the nightly marker");
    assert_has(
        &c,
        "Nightly quarantine run, 2026-12-18 ([run](https://github.com/o/r/actions/runs/77)): `//a:still_test` failed 2 of 5 runs.",
        "the result",
    );
    assert_has(
        &r.o.stdout,
        "//a:fixed_test: passed all 5 runs; posted on #8",
        "the other result",
    );
}

#[test]
fn a_quarantined_test_without_an_issue_gets_one() {
    let f = Fr::new();
    let r = f.go_nightly(NIGHTLY);
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_eq!(r.calls("issue create"), 2, "{}", r.show());
    let b = f.fx_read("created.body");
    assert_has(&b, "`//a:still_test` is quarantined", "why it was filed");
    assert_has(&b, "failed 2 of 5 runs", "the result");
    assert_has(&b, "by **2027-01-01**", "the deadline");
}

#[test]
fn a_nightly_run_already_posted_posts_nothing() {
    let f = Fr::new();
    f.fx(
        "issues",
        "9\tFlaky test: //a:still_test\n8\tFlaky test: //a:fixed_test\n",
    );
    f.fx("issue", "filed earlier");
    // A merge-queue run's marker is not this nightly run's.
    f.fx(
        "comments",
        "<!-- flaky-record run=77 -->\n<!-- flaky-record nightly=77 -->\n",
    );
    let r = f.go_nightly(NIGHTLY);
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_eq!(
        r.calls("issue comment") + r.calls("issue create"),
        0,
        "{}",
        r.show()
    );
    assert_has(&r.o.stdout, "already posted on #", "why nothing was posted");
}

#[test]
fn nothing_quarantined_is_green_and_a_log_without_results_is_red() {
    let f = Fr::new();
    let r =
        f.go_nightly("(06:40:00) ERROR: No test targets were found, yet testing was requested\n");
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_has(&r.o.stdout, "nothing is quarantined", "the verdict");
    assert_eq!(r.calls("issue "), 0, "{}", r.show());

    let f = Fr::new();
    let r = f.go_nightly("(06:40:00) ERROR: //a:BUILD: analysis of target failed\n");
    assert_eq!(r.o.code, 1, "{}", r.show());
    assert_has(&r.o.stderr, "holds no test result", "why the run is red");

    let f = Fr::new();
    f.fail("create");
    let r = f.go_nightly(NIGHTLY);
    assert_eq!(r.o.code, 1, "{}", r.show());
    assert_has(&r.o.stderr, "could not post its result", "the failure");
}

/// The nightly sweep runs the quarantined tests and posts their results,
/// and neither step can fail the sweep or file its P0 issue.
#[test]
fn the_sweep_runs_and_reports_the_quarantined_tests() {
    let wf = read(workflows_dir().join("periodic-full-sweep.yaml"));
    assert_has(&wf, "--config=quarantine //...", "the quarantine run");
    assert_has(&wf, "tool: flaky_record", "the tool it builds");
    assert_has(&wf, "\"$TOOL\" nightly", "the nightly mode");
    let steps: Vec<&str> = wf.split("\n      - name: ").collect();
    for name in [
        "Run the quarantined tests",
        "Post each quarantined test's result",
    ] {
        let step = steps
            .iter()
            .find(|s| s.starts_with(name))
            .unwrap_or_else(|| panic!("no step {name:?}"));
        assert_has(step, "continue-on-error: true", name);
        assert_has(step, "if: ${{ !cancelled() }}", name);
    }
}

// --- weekly: the flake rate ---------------------------------------------------

/// Two flaky-test issues, their recorder marks over the last two weeks
/// (NOW is 2026-12-18T06:00:00Z), and 100 + 100 queue runs per window.
fn weekly_case() -> Fr {
    let f = Fr::new();
    f.fx(
        "issues",
        "11\tOPEN\t2026-11-20T10:00:00Z\tFlaky test: //a:x\n\
         12\tOPEN\t2026-12-15T10:00:00Z\tFlaky test: //a:y\n\
         13\tCLOSED\t2026-12-01T10:00:00Z\tsomething else\n",
    );
    f.fx("issue.12", "<!-- flaky-record run=500 -->");
    f.fx(
        "comments.11",
        "2026-12-17T08:00:00Z\t<!-- flaky-record run=501 -->\n\
         2026-12-17T07:00:00Z\t<!-- flaky-record nightly=502 -->\n\
         2026-12-08T07:00:00Z\t<!-- flaky-record run=400 -->\n\
         2026-12-16T07:00:00Z\tA person's comment\n",
    );
    f.fx(
        "comments.12",
        "2026-12-16T09:00:00Z\t<!-- flaky-record run=503 -->\n",
    );
    f.fx("count.ci.yaml", "100\n");
    f.fx("count.presubmit.yaml", "100\n");
    f.fx("weekly_issues", "50\tFlaky tests: weekly report\n");
    f.fx("issue.50", "Each week ...");
    f
}

#[test]
fn the_weekly_report_goes_on_the_standing_issue() {
    let f = weekly_case();
    let r = f.go_weekly();
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_eq!(f.fx_read("commented.n"), "50", "{}", r.show());
    let c = f.fx_read("commented.body");
    // 3 flakes (#12's body and comment, #11's run=501) in 200 runs; the week
    // before, 1 (run=400) in 200: rising. #11 is 28 days old and open: overdue.
    assert_has(
        &c,
        "## ⚠ Week to 2026-12-18: 3 flake(s) in 200 merge-queue test runs, 1.5 per 100: rising, up from 0.5 per 100 the week before; 1 past the 14-day deadline",
        "the headline",
    );
    assert_has(&c, "  - `//a:y` (#12): 2\n", "the most flaky test");
    assert_has(
        &c,
        "Quarantined (ran in the nightly quarantine run this week): 1: `//a:x` (#11)",
        "the quarantined test",
    );
    assert_has(
        &c,
        "Open flaky-test issues: 2; past their 14-day deadline: 1: `//a:x` (#11)",
        "the overdue issue",
    );
    assert_has(&c, "<!-- flaky-record weekly=2026-12-18 -->", "the marker");
    // Both workflows' run counts were asked for, for both weeks.
    assert_eq!(r.calls("api repos/o/r/actions/workflows/ci.yaml/runs?event=merge_group&created=2026-12-11T06:00:00Z..2026-12-18T05:59:59Z"), 1, "{}", r.show());
    assert_eq!(r.calls("api repos/o/r/actions/workflows/presubmit.yaml/runs?event=merge_group&created=2026-12-04T06:00:00Z..2026-12-11T05:59:59Z"), 1, "{}", r.show());
}

#[test]
fn without_a_standing_issue_the_report_opens_one_and_posts_once() {
    let f = weekly_case();
    f.fx("weekly_issues", "");
    let r = f.go_weekly();
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_eq!(
        f.fx_read("created.title"),
        "Flaky tests: weekly report",
        "{}",
        r.show()
    );
    assert_has(
        &f.fx_read("created.body"),
        "Subscribe to this issue",
        "what it is for",
    );

    let f = weekly_case();
    f.fx(
        "comments.50",
        "2026-12-18T06:05:00Z\t<!-- flaky-record weekly=2026-12-18 -->\n",
    );
    let r = f.go_weekly();
    assert_eq!(r.o.code, 0, "{}", r.show());
    assert_eq!(
        r.calls("issue comment") + r.calls("issue create"),
        0,
        "{}",
        r.show()
    );
    assert_has(
        &r.o.stdout,
        "already posted on #50",
        "why nothing was posted",
    );
}

#[test]
fn a_weekly_report_it_cannot_count_is_red() {
    let f = weekly_case();
    f.fail("count.ci.yaml");
    let r = f.go_weekly();
    assert_eq!(r.o.code, 1, "{}", r.show());
    assert_has(
        &r.o.stderr,
        "weekly report for 2026-12-18 not posted",
        "the failure",
    );
    assert_eq!(
        r.calls("issue comment") + r.calls("issue create"),
        0,
        "{}",
        r.show()
    );
}

/// The weekly report runs on a schedule, by hand too, and runs this tool's
/// weekly mode.
#[test]
fn the_weekly_workflow_runs_the_weekly_report() {
    let wf = read(workflows_dir().join("flaky-weekly.yaml"));
    assert_has(&wf, "  schedule:\n", "a schedule");
    assert_has(&wf, "  workflow_dispatch:\n", "a manual run");
    assert_has(&wf, "tool: flaky_record", "the tool it builds");
    assert_has(&wf, "run: '\"$TOOL\" weekly'", "the weekly mode");
    assert_has(&wf, "      issues: write\n", "the issue it writes");
}
