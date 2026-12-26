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

//! Did a job fail because of the infrastructure, or because of the change?
//!
//! A job counts as an infrastructure failure only on positive evidence, taken
//! from the failures of 5-26 December 2026 (87 in the merge queue, 219 on pull
//! requests). No evidence means a real failure, and so does any sign that a
//! test, a build or a check reported a problem (`judged`), whatever else the
//! log says. So a failing test is never retried, and a new kind of
//! infrastructure failure stays out until someone adds it here.
//!
//! The evidence, by where it is found:
//!
//! - the first failed step only prepares the machine (`preparation`): fetching
//!   the code from GitHub, or booting an empty Android emulator. Neither looks
//!   at the change. Later failed steps are consequences;
//! - the machine went away: GitHub says so in an annotation, or the runner says
//!   it was shut down in the job's log;
//! - Bazel says so in the log: exit code 34 is its own "remote environment
//!   issue", and a repository download can fail on the network. A download that
//!   fails any other way (404, wrong checksum) is the change's.

/// GitHub's annotation on a job it could not give a runner.
pub const NOT_ACQUIRED: &str = "was not acquired by Runner";

/// GitHub's annotation on a job whose runner stopped answering.
const LOST: &str = "lost communication with the server";

/// The runner's own line when its machine is taken away or runs out of memory.
const SHUT_DOWN: &str = "##[error]The runner has received a shutdown signal";

/// Bazel's exit code for a remote environment issue, as the runner prints it.
const REMOTE: &str = "##[error]Process completed with exit code 34.";

/// How a network failure ends a Bazel download error, after the URL.
const NETWORK: &[&str] = &[
    "Unknown host",
    "timed out",
    "Connection reset",
    "Connection refused",
    "Premature EOF",
    "terminated the handshake",
    "GET returned 429",
    "GET returned 5",
];

/// What went wrong when the first failed step only prepares the machine.
pub fn preparation(step: &str) -> Option<&'static str> {
    let s = step.to_ascii_lowercase();
    if s.starts_with("run actions/checkout@")
        || s.starts_with("run ./.github/actions/fetch-history")
    {
        return Some("it could not fetch the code from GitHub");
    }
    (s == "boot an android emulator").then_some("its Android emulator did not start")
}

/// What GitHub's annotations on the job say about its machine.
pub fn annotated(annotations: &str) -> Option<&'static str> {
    if annotations.contains(NOT_ACQUIRED) {
        return Some("GitHub never started it: it got no machine");
    }
    annotations
        .contains(LOST)
        .then_some("its machine stopped answering GitHub")
}

/// What the job's log says, or None when nothing in it proves an
/// infrastructure failure or anything in it reports a problem in the change.
pub fn logged(log: &str) -> Option<&'static str> {
    let mut found = None;
    for raw in log.lines() {
        let line = clean(raw);
        if judged(&line) {
            return None;
        }
        found = found.or_else(|| evidence(&line));
    }
    found
}

fn evidence(line: &str) -> Option<&'static str> {
    if line.starts_with(SHUT_DOWN) {
        return Some("its machine was shut down while it ran");
    }
    if line == REMOTE {
        return Some("the remote build service failed");
    }
    let (_, download) = line
        .split_once("ERROR: ")?
        .1
        .split_once("Error downloading [")?;
    // Past the URL list, so nothing in a URL can look like a network failure.
    let (_, why) = download.split_once(']')?;
    NETWORK
        .iter()
        .any(|n| why.contains(n))
        .then_some("a download failed on the network")
}

/// A test, a build action or a check of the change reported a problem.
fn judged(line: &str) -> bool {
    let t = line.trim_start();
    // Bazel's test summary and its per-test line, then a build action: only
    // `(Exit 34)` is the remote service's.
    line.contains(" FAILED in ")
        || line.contains(" TIMEOUT in ")
        || line.contains("FAIL: //")
        || (line.contains(" failed: (") && !line.contains(" failed: (Exit 34)"))
        // `go test`.
        || t.starts_with("--- FAIL: ")
        || t.starts_with("FAIL\t")
}

/// One log line without GitHub's leading timestamp and without colours.
fn clean(raw: &str) -> String {
    let line = match raw.split_once(' ') {
        Some((stamp, rest)) if stamp.len() > 20 && stamp.ends_with('Z') && stamp.contains('T') => {
            rest
        }
        _ => raw,
    };
    let mut out = String::with_capacity(line.len());
    let mut chars = line.trim_end().chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            while chars.next().is_some_and(|c| !c.is_ascii_alphabetic()) {}
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real lines, from the jobs named beside them.
    const SHUTDOWN_LOG: &str = "2026-12-18T09:20:11.1234567Z ##[error]Process completed with exit code 143.\n\
        2026-12-18T09:20:11.2234567Z ##[error]The runner has received a shutdown signal. This can happen when the runner service is stopped, or a manually started runner is canceled.\n"; // go-test-infra, 155023797185
    const DNS_LOG: &str = "2026-12-17T04:00:52.0000000Z (04:00:52) \u{1b}[31m\u{1b}[1mERROR: \u{1b}[0mno such package '@@aspect_rules_swc++swc+swc_darwin-arm64//': java.io.IOException: Error downloading [https://github.com/swc-project/swc/releases/download/v1.7.40/swc-darwin-arm64] to /Users/runner/.bazel/external/x/swc-darwin-arm64: Unknown host: github.com\n\
        2026-12-17T04:00:53.0000000Z ##[error]Process completed with exit code 1.\n"; // vitruvian-code-macos, 154010045129
    const REMOTE_LOG: &str = "2026-12-17T02:22:17.0000000Z (02:22:17) ERROR: /home/runner/work/x/BUILD:67:10: Testing //apps/mcp/vitruvian-roborock-mcp:vitruvian_roborock_mcp_test failed: (Exit 34): io.grpc.StatusRuntimeException: UNAUTHENTICATED: User not found\n\
        2026-12-17T02:22:18.0000000Z ##[error]Process completed with exit code 34.\n"; // build-test, 153983502583

    #[test]
    fn steps_that_only_prepare_the_machine() {
        let sha = "3d3c42e5aac5ba805825da76410c181273ba90b1";
        assert!(preparation(&format!("Run actions/checkout@{sha}")).is_some());
        assert!(preparation("Run ./.github/actions/fetch-history").is_some());
        assert!(preparation("Boot an Android emulator").is_some());
        for step in [
            "",
            "Build + test affected targets (PR)",
            "LLVM cache tripwire",
            "Build & Test Unit vitruvian-wand-android-launch",
            "Run ./.github/actions/bazel-repo-cache-warm",
            "Install Chromium for the test",
            "Check what actions/checkout@v7 fetched",
        ] {
            assert_eq!(preparation(step), None, "{step}");
        }
    }

    #[test]
    fn annotations() {
        assert!(annotated(
            "The job was not acquired by Runner of type hosted even after multiple attempts"
        )
        .is_some());
        assert!(annotated("The hosted runner: GitHub Actions 5 lost communication with the server. Anything in your workflow").is_some());
        assert_eq!(annotated("Process completed with exit code 1."), None);
        assert_eq!(annotated(""), None);
    }

    #[test]
    fn evidence_in_the_log() {
        assert!(logged(SHUTDOWN_LOG).unwrap().contains("shut down"));
        assert!(logged(DNS_LOG).unwrap().contains("download"));
        assert!(logged(REMOTE_LOG).unwrap().contains("remote build"));
        assert_eq!(logged(""), None);
        assert_eq!(
            logged("##[error]Process completed with exit code 1.\n"),
            None
        );
        assert_eq!(
            logged("##[error]Process completed with exit code 143.\n"),
            None
        );
        assert_eq!(
            logged("##[error]Process completed with exit code 340.\n"),
            None
        );
    }

    /// Whatever else went wrong, a test, build or check that reported a
    /// problem is the change's, before or after the evidence.
    #[test]
    fn a_reported_problem_always_wins() {
        for bad in [
            "//tools/ci:queue_requeue_test                  FAILED in 1.2s",
            "//tools/ci:queue_requeue_test    \u{1b}[31m\u{1b}[1mFAILED\u{1b}[0m in 3 out of 3 in 1.2s",
            "//a:b                                  TIMEOUT in 60.0s",
            "(02:22:17) FAIL: //a:b (Exit 1) (see /x/test.log)",
            "(02:22:17) ERROR: /x/BUILD:1:1: Compiling Rust bin a (1 file) failed: (Exit 1): rustc failed",
            "(02:22:17) ERROR: /x/BUILD:1:1: SwiftCompile a failed: (Aborted): worker failed",
            "    --- FAIL: TestX (0.00s)",
            "FAIL\tgithub.com/x/y\t0.1s",
        ] {
            for log in [SHUTDOWN_LOG, DNS_LOG, REMOTE_LOG] {
                assert_eq!(logged(&format!("{bad}\n{log}")), None, "before: {bad}");
                assert_eq!(logged(&format!("{log}{bad}\n")), None, "after: {bad}");
            }
        }
    }

    #[test]
    fn only_a_network_failure_excuses_a_download() {
        let log = |why: &str| {
            format!("ERROR: no such package '@@x//': java.io.IOException: Error downloading [https://x.dev/timed out/Unknown host] to /x/y: {why}\n")
        };
        for why in [
            "Unknown host: x.dev",
            "Connect timed out",
            "Read timed out",
            "Connection reset",
            "Connection refused",
            "GET returned 503 Service Unavailable",
            "GET returned 429 Too Many Requests",
            "Premature EOF",
            "Remote host terminated the handshake",
        ] {
            assert!(logged(&log(why)).is_some(), "{why}");
        }
        for why in [
            "GET returned 404 Not Found",
            "Checksum was abc but wanted def",
            "GET returned 403 Forbidden",
        ] {
            assert_eq!(logged(&log(why)), None, "{why}");
        }
        // A warning about an attempt Bazel then retried is no failure.
        assert_eq!(
            logged(&log("Unknown host: x.dev").replace("ERROR: ", "WARNING: ")),
            None
        );
    }

    /// A test that prints the runner's words is not the runner.
    #[test]
    fn quoted_evidence_does_not_count() {
        assert_eq!(
            logged("stdout: ##[error]The runner has received a shutdown signal.\n"),
            None
        );
        assert_eq!(
            logged("got ##[error]Process completed with exit code 34.\n"),
            None
        );
    }
}
