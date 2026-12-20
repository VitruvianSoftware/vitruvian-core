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

//! Black-box tests for //tools/ci:remote_fallback_report, against REAL gRPC
//! logs written by Bazel 9.3.2 (`--remote_grpc_log`) while a fake BuildBuddy
//! refused calls the way the real one did on 2026-12-17. The fixtures are
//! whole entries copied out of those logs, untouched:
//!
//! - uploads_refused: cache reads worked, uploads of action inputs got
//!   `UNAUTHENTICATED: User not found: incorrect key signing method: HS256`
//!   (the exact 2026-12-17 fault; Bazel fell back and the build passed).
//! - endpoint_unreachable: nothing listening, GetCapabilities got UNAVAILABLE.
//! - healthy: only OK, cache-miss (NOT_FOUND) and self-cancelled calls, as a
//!   working build makes. It must stay silent: an alarm that fires on healthy
//!   runs gets ignored.

use ci_testkit::{bin, read, write, Run, TempDir};

fn fixture(name: &str) -> String {
    let dir = std::env::var("TESTDATA").expect("TESTDATA not set");
    format!("{dir}/{name}.grpclog")
}

fn report(name: &str) -> (ci_testkit::Output, String) {
    let tmp = TempDir::new();
    let summary = tmp.join("summary.md");
    write(&summary, "");
    let o = Run::new(&bin("BIN"))
        .arg(fixture(name))
        .env("GITHUB_STEP_SUMMARY", &summary)
        .go();
    let s = read(&summary);
    (o, s)
}

fn warnings(stdout: &str) -> Vec<&str> {
    stdout
        .lines()
        .filter(|l| l.starts_with("::warning "))
        .collect()
}

#[test]
fn the_2026_12_17_fault_leaves_one_warning_naming_the_refusal() {
    let (o, summary) = report("uploads_refused");
    assert_eq!(o.code, 0, "an alarm, never a gate: {o:?}");
    let w = warnings(&o.stdout);
    assert_eq!(w.len(), 1, "exactly one annotation: {}", o.stdout);
    let w = w[0];
    assert!(
        w.starts_with("::warning title=Remote execution failed; actions ran on the runner::"),
        "{w}"
    );
    assert!(w.contains("UNAUTHENTICATED on ByteStream/Write"), "{w}");
    assert!(w.contains("incorrect key signing method: HS256"), "{w}");
    assert!(w.contains("ran them on this runner instead"), "{w}");
    // Self-cancelled calls and cache misses are not failures.
    assert!(!w.contains("CANCELLED") && !w.contains("NOT_FOUND"), "{w}");
    assert!(
        summary.contains("### Remote execution fell back to this runner"),
        "{summary}"
    );
    assert!(
        summary.contains("| UNAUTHENTICATED | `ByteStream/Write` |"),
        "{summary}"
    );
}

#[test]
fn an_unreachable_endpoint_is_reported_too() {
    let (o, summary) = report("endpoint_unreachable");
    assert_eq!(o.code, 0, "{o:?}");
    let w = warnings(&o.stdout);
    assert_eq!(w.len(), 1, "{}", o.stdout);
    assert!(w[0].contains("6 of 6 remote calls failed"), "{}", w[0]);
    assert!(
        w[0].contains("UNAVAILABLE on Capabilities/GetCapabilities"),
        "{}",
        w[0]
    );
    assert!(summary.contains("Connection refused"), "{summary}");
}

#[test]
fn a_refused_execute_is_reported() {
    let (o, _) = report("execute_refused");
    assert_eq!(o.code, 0, "{o:?}");
    let w = warnings(&o.stdout);
    assert_eq!(w.len(), 1, "{}", o.stdout);
    assert!(
        w[0].contains("UNAUTHENTICATED on Execution/Execute"),
        "{}",
        w[0]
    );
}

#[test]
fn several_logs_from_one_job_are_added_up_in_one_warning() {
    // A full sweep runs `bazel build` then `bazel test`, each with its own log.
    let tmp = TempDir::new();
    let o = Run::new(&bin("BIN"))
        .args([
            fixture("uploads_refused"),
            fixture("healthy"),
            fixture("endpoint_unreachable"),
            tmp.join("never-written.log").display().to_string(),
        ])
        .env_remove("GITHUB_STEP_SUMMARY")
        .go();
    assert_eq!(o.code, 0, "{o:?}");
    let w = warnings(&o.stdout);
    assert_eq!(
        w.len(),
        1,
        "one warning for the job, not one per log: {}",
        o.stdout
    );
    assert!(
        w[0].contains("UNAUTHENTICATED on ByteStream/Write"),
        "{}",
        w[0]
    );
    assert!(
        w[0].contains("UNAVAILABLE on Capabilities/GetCapabilities"),
        "{}",
        w[0]
    );
}

#[test]
fn a_healthy_build_stays_silent() {
    let (o, summary) = report("healthy");
    assert_eq!(o.code, 0, "{o:?}");
    assert!(
        warnings(&o.stdout).is_empty(),
        "a healthy log raised an alarm: {}",
        o.stdout
    );
    assert!(o.stdout.contains(", 0 failed"), "{}", o.stdout);
    assert!(
        summary.is_empty(),
        "wrote a summary for a healthy build: {summary}"
    );
}

#[test]
fn no_log_means_no_remote_build_and_says_so() {
    let tmp = TempDir::new();
    let o = Run::new(&bin("BIN"))
        .arg(tmp.join("bazel-remote-grpc.log"))
        .env_remove("GITHUB_STEP_SUMMARY")
        .go();
    assert_eq!(o.code, 0, "{o:?}");
    assert!(warnings(&o.stdout).is_empty(), "{}", o.stdout);
    assert!(
        o.stdout.contains("no --config=remote build ran here"),
        "{}",
        o.stdout
    );
}

#[test]
fn a_log_cut_off_mid_entry_still_reports_what_it_holds() {
    // Bazel killed by the job timeout can leave half an entry at the end.
    let whole = std::fs::read(fixture("uploads_refused")).unwrap();
    let tmp = TempDir::new();
    let cut = tmp.join("cut.grpclog");
    write(&cut, &whole[..whole.len() - 7]);
    let o = Run::new(&bin("BIN"))
        .arg(&cut)
        .env_remove("GITHUB_STEP_SUMMARY")
        .go();
    assert_eq!(o.code, 0, "{o:?}");
    assert!(o.stdout.contains("last entry cut short"), "{}", o.stdout);
    assert_eq!(warnings(&o.stdout).len(), 1, "{}", o.stdout);
}

#[test]
fn garbage_is_a_visible_warning_not_a_silent_pass() {
    let tmp = TempDir::new();
    let junk = tmp.join("junk.grpclog");
    // A valid length prefix (3) followed by a field with wire type 7, which
    // protobuf does not have.
    write(&junk, [3u8, 0x0f, 0x01, 0x02]);
    let o = Run::new(&bin("BIN"))
        .arg(&junk)
        .env_remove("GITHUB_STEP_SUMMARY")
        .go();
    assert_eq!(o.code, 0, "{o:?}");
    let w = warnings(&o.stdout);
    assert_eq!(w.len(), 1, "{}", o.stdout);
    assert!(w[0].contains("could not read the gRPC log"), "{}", w[0]);
}

#[test]
fn annotation_text_is_escaped_for_workflow_commands() {
    assert_eq!(
        remote_fallback_report::escape_data("50% done\nnext"),
        "50%25 done%0Anext"
    );
    assert_eq!(
        remote_fallback_report::escape_property("a: b, c"),
        "a%3A b%2C c"
    );
}
