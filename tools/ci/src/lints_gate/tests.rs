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

//! Holds the wiring of ci.yaml's `lints` job and its seven gate jobs.
//!
//! The seven small lint checks run as steps of one `lints` job, and each
//! required check keeps its name as a gate job that runs, and fails, only when
//! its lint did not pass. A gate that is skipped reports as passing, so the
//! property that matters is "a lint that fails turns its gate red". These tests
//! pin each link of that chain:
//!
//! - every gate job's `if:` is the exact expression the design rests on;
//! - every gate reads its own output of `lints`, and fails when it runs;
//! - `lints` maps each output to the verdict step's output of the same name;
//! - every step of `lints` (but the checkout and the verdict) is counted by
//!   exactly one lint in the verdict, so a new step cannot escape it;
//! - every step of `lints` runs after another lint's failure (`!cancelled()`);
//! - `lints` starts whenever any of its steps would run;
//! - the verdict script, run as written, gives each lint the right result.
//!
//! conformance-check follows the same pattern from inside build-test: its
//! steps there never fail build-test (continue-on-error), never skip one
//! another, run before the tests, and have Bazel set up for them; a verdict
//! step counts them all, and a gate job turns anything but `success` red.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

const CI: &str = ".github/workflows/ci.yaml";

/// (required check, verdict env var), in the order the verdict reports them.
const LINTS: &[(&str, &str)] = &[
    ("license-check", "LICENSE_CHECK"),
    ("lint-naming", "LINT_NAMING"),
    ("dupcheck", "DUPCHECK"),
    ("gitops-validate", "GITOPS_VALIDATE"),
    ("migration-safety", "MIGRATION_SAFETY"),
    ("actionlint", "ACTIONLINT"),
    ("osv-scan", "OSV_SCAN"),
];

fn ci() -> String {
    std::fs::read_to_string(CI).unwrap_or_else(|e| panic!("{CI}: {e}"))
}

/// The lines of top-level job `name`: its key line and everything indented
/// under it, up to the next job key.
fn job(text: &str, name: &str) -> Vec<String> {
    let key = format!("  {name}:");
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| *l == key)
        .unwrap_or_else(|| panic!("{CI}: no job {name}"));
    let mut out = vec![lines[start].to_string()];
    for l in &lines[start + 1..] {
        if !l.is_empty() && !l.starts_with("   ") && !l.starts_with("  #") {
            break;
        }
        out.push(l.to_string());
    }
    // Comments that open the NEXT job belong to it, not to this one.
    while out
        .last()
        .is_some_and(|l| l.is_empty() || l.starts_with("  #"))
    {
        out.pop();
    }
    out
}

/// The value of the first `<indent>key: ` line of `lines`.
fn value(lines: &[String], indent: usize, key: &str) -> Option<String> {
    let want = format!("{}{key}: ", " ".repeat(indent));
    lines
        .iter()
        .find_map(|l| l.strip_prefix(&want).map(str::to_string))
}

/// The steps of a job: each a list of its lines, from its `- ` line.
fn steps(job: &[String]) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut inside = false;
    for l in job {
        if l == "    steps:" {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        if l.starts_with("      - ") {
            out.push(vec![l.to_string()]);
        } else if let Some(s) = out.last_mut() {
            s.push(l.to_string());
        }
    }
    out
}

fn step_value(step: &[String], key: &str) -> Option<String> {
    step.iter().find_map(|l| {
        let t = l.trim_start().trim_start_matches("- ");
        t.strip_prefix(&format!("{key}: ")).map(str::to_string)
    })
}

fn gate_if(name: &str) -> String {
    format!(
        "${{{{ !cancelled() && needs.queued.outputs.hit != 'true' && needs.lints.result != 'success' && needs.lints.result != 'skipped' && needs.lints.outputs.{name} != 'success' }}}}"
    )
}

#[test]
fn every_gate_runs_only_when_its_lint_did_not_pass_and_then_fails() {
    let text = ci();
    for (name, _) in LINTS {
        let j = job(&text, name);
        assert_eq!(
            value(&j, 4, "needs").as_deref(),
            Some("[queued, lints]"),
            "{name}: needs"
        );
        assert_eq!(value(&j, 4, "if"), Some(gate_if(name)), "{name}: if");
        let body = j.join("\n");
        assert!(
            body.contains(&format!("RESULT: ${{{{ needs.lints.outputs.{name} }}}}")),
            "{name}: the gate must report its own lint's output\n{body}"
        );
        assert!(
            body.lines().any(|l| l.trim() == "exit 1"),
            "{name}: a gate that runs must fail\n{body}"
        );
        // A gate checks nothing itself: no checkout, no action.
        assert!(
            !body.contains("uses:"),
            "{name}: a gate must not check out\n{body}"
        );
    }
}

#[test]
fn every_lints_output_is_the_verdict_output_of_the_same_name() {
    let text = ci();
    let j = job(&text, "lints");
    let start = j
        .iter()
        .position(|l| l == "    outputs:")
        .expect("lints: outputs");
    let outputs: Vec<&String> = j[start + 1..]
        .iter()
        .take_while(|l| l.starts_with("      "))
        .collect();
    let want: Vec<String> = LINTS
        .iter()
        .map(|(n, _)| format!("      {n}: ${{{{ steps.verdict.outputs.{n} }}}}"))
        .collect();
    let got: Vec<String> = outputs.iter().map(|l| l.to_string()).collect();
    assert_eq!(got, want, "lints: outputs");
}

#[test]
fn every_step_is_counted_by_exactly_one_lint_in_the_verdict() {
    let text = ci();
    let j = job(&text, "lints");
    let all = steps(&j);
    let ids: BTreeSet<String> = all
        .iter()
        .filter_map(|s| step_value(s, "id"))
        .filter(|id| id != "clone" && id != "checkout" && id != "verdict")
        .collect();
    let verdict = all
        .iter()
        .find(|s| step_value(s, "id").as_deref() == Some("verdict"))
        .expect("lints: no verdict step");
    assert_eq!(
        step_value(verdict, "if").as_deref(),
        Some("${{ always() }}")
    );
    assert_eq!(
        step_value(verdict, "CHECKOUT").as_deref(),
        Some("\"s=${{ steps.clone.outcome }} s=${{ steps.checkout.outcome }}\""),
        // The clone's own outcome too: when it fails, the history step
        // (id checkout) is skipped, and a skipped step reads as passing.
        "the clone's and the history fetch's outcomes count for every lint"
    );
    let mut counted: Vec<String> = Vec::new();
    for (name, var) in LINTS {
        let v = step_value(verdict, var).unwrap_or_else(|| panic!("verdict: no {var} ({name})"));
        let v = v.trim_matches('"');
        // Each word is `s=${{ steps.<id>.outcome }}`, one space apart.
        let words = v
            .strip_prefix("s=")
            .unwrap_or_else(|| panic!("verdict {var}: {v:?} does not start with s="));
        for word in words.split(" s=") {
            let id = word
                .strip_prefix("${{ steps.")
                .and_then(|w| w.strip_suffix(".outcome }}"))
                .unwrap_or_else(|| panic!("verdict {var}: {word:?} is not s=<outcome>"));
            counted.push(id.to_string());
        }
    }
    let unique: BTreeSet<String> = counted.iter().cloned().collect();
    assert_eq!(
        unique.len(),
        counted.len(),
        "a step is counted twice: {counted:?}"
    );
    assert_eq!(
        unique, ids,
        "every step of lints is counted by one lint, and only those"
    );
    // A step with no id cannot be counted, so only the explainer may lack one.
    for s in &all {
        if step_value(s, "id").is_none() {
            let name = step_value(s, "name").unwrap_or_default();
            assert!(
                name.contains("explain how to resolve"),
                "lints: a step without an id escapes the verdict: {s:?}"
            );
        }
    }
}

#[test]
fn every_step_runs_after_another_lints_failure() {
    let text = ci();
    let j = job(&text, "lints");
    for s in steps(&j) {
        // The setup: the clone, then the history fetch (fetch-history).
        if matches!(step_value(&s, "id").as_deref(), Some("clone" | "checkout")) {
            continue;
        }
        let cond = step_value(&s, "if").unwrap_or_else(|| panic!("lints: step without if: {s:?}"));
        assert!(
            cond.starts_with("${{ !cancelled() && ") || cond == "${{ always() }}",
            "lints: a step that does not start with !cancelled() is skipped by another lint's failure: {cond}"
        );
    }
}

#[test]
fn lints_starts_whenever_one_of_its_steps_would_run() {
    let text = ci();
    let j = job(&text, "lints");
    let job_if = value(&j, 4, "if").expect("lints: if");
    for needle in [
        "!cancelled()",
        "needs.queued.outputs.hit != 'true'",
        "github.event_name == 'pull_request'",
        "github.event_name == 'merge_group'",
        "needs.changes.result != 'success'",
    ] {
        assert!(
            job_if.contains(needle),
            "lints: if lacks {needle}: {job_if}"
        );
    }
    for s in steps(&j) {
        let Some(cond) = step_value(&s, "if") else {
            continue;
        };
        let mut rest = cond.as_str();
        while let Some(i) = rest.find("needs.changes.outputs.") {
            let tail = &rest[i..];
            let end = tail
                .find(" != 'false'")
                .expect("a changes output is compared to 'false'");
            let gate = &tail[..end + " != 'false'".len()];
            assert!(
                job_if.contains(gate),
                "lints: if lacks {gate}, which a step runs on"
            );
            rest = &tail[end..];
        }
    }
}

/// The verdict step's script, as written.
fn verdict_script() -> String {
    let text = ci();
    let j = job(&text, "lints");
    let all = steps(&j);
    let verdict = all
        .iter()
        .find(|s| step_value(s, "id").as_deref() == Some("verdict"))
        .expect("lints: no verdict step");
    let start = verdict
        .iter()
        .position(|l| l.trim() == "run: |")
        .expect("verdict: run block");
    let indent = verdict[start + 1].len() - verdict[start + 1].trim_start().len();
    verdict[start + 1..]
        .iter()
        .take_while(|l| l.is_empty() || l.len() - l.trim_start().len() >= indent)
        .map(|l| l.get(indent..).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn tmp(name: &str) -> PathBuf {
    let base = std::env::var("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let d = base.join(format!("lints-gate-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Run the verdict with every step `success` except the overrides, and return
/// what it wrote to $GITHUB_OUTPUT.
fn verdict(case: &str, overrides: &[(&str, &str)]) -> Vec<(String, String)> {
    let script = verdict_script();
    let d = tmp(case);
    let (out, summary) = (d.join("output"), d.join("summary"));
    let mut cmd = Command::new("/bin/bash");
    cmd.arg("-eo").arg("pipefail").arg("-c").arg(&script);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GITHUB_OUTPUT", &out)
        .env("GITHUB_STEP_SUMMARY", &summary);
    let words = |var: &str, n: usize| -> String {
        if let Some((_, v)) = overrides.iter().find(|(k, _)| *k == var) {
            return v.to_string();
        }
        vec!["s=success"; n].join(" ")
    };
    cmd.env("CHECKOUT", words("CHECKOUT", 1));
    for (_, var) in LINTS {
        cmd.env(var, words(var, 2));
    }
    let o = cmd.output().unwrap();
    assert!(
        o.status.success(),
        "verdict {case} failed:\n{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    std::fs::read_to_string(&out)
        .unwrap()
        .lines()
        .map(|l| {
            let (k, v) = l.split_once('=').expect("key=value");
            (k.to_string(), v.to_string())
        })
        .collect()
}

fn results(fail: &[&str]) -> Vec<(String, String)> {
    LINTS
        .iter()
        .map(|(n, _)| {
            let r = if fail.contains(n) {
                "failure"
            } else {
                "success"
            };
            (n.to_string(), r.to_string())
        })
        .collect()
}

#[test]
fn the_verdict_passes_lints_whose_steps_passed_or_were_skipped() {
    assert_eq!(verdict("all-pass", &[]), results(&[]));
    assert_eq!(
        verdict(
            "skipped",
            &[(
                "LICENSE_CHECK",
                "s=success s=skipped s=skipped s=skipped s=skipped"
            )]
        ),
        results(&[])
    );
}

#[test]
fn the_verdict_fails_only_the_lint_whose_step_failed() {
    assert_eq!(
        verdict(
            "one-fails",
            &[("GITOPS_VALIDATE", "s=success s=success s=success s=failure")]
        ),
        results(&["gitops-validate"])
    );
    assert_eq!(
        verdict(
            "two-fail",
            &[
                ("DUPCHECK", "s=failure"),
                ("ACTIONLINT", "s=success s=skipped s=failure")
            ]
        ),
        results(&["dupcheck", "actionlint"])
    );
}

#[test]
fn the_verdict_fails_a_cancelled_or_unknown_step() {
    assert_eq!(
        verdict("cancelled", &[("OSV_SCAN", "s=success s=cancelled")]),
        results(&["osv-scan"])
    );
    // An outcome GitHub left empty is not a pass.
    assert_eq!(
        verdict("empty", &[("LINT_NAMING", "s= s=success")]),
        results(&["lint-naming"])
    );
}

#[test]
fn the_verdict_fails_every_lint_when_the_checkout_did_not_succeed() {
    let all: Vec<&str> = LINTS.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        verdict("no-checkout", &[("CHECKOUT", "s=failure")]),
        results(&all)
    );
    assert_eq!(
        verdict("checkout-empty", &[("CHECKOUT", "s=")]),
        results(&all)
    );
}

// --- conformance-check: steps of build-test, reported by its own gate job ---

/// The steps of build-test that belong to conformance-check, in file order.
fn conformance_steps() -> Vec<Vec<String>> {
    let text = ci();
    steps(&job(&text, "build-test"))
        .into_iter()
        .filter(|s| {
            step_value(s, "name")
                .is_some_and(|n| n.trim_matches('"').starts_with("conformance-check: "))
        })
        .collect()
}

#[test]
fn the_conformance_gate_runs_only_when_its_result_is_not_success_and_then_fails() {
    let text = ci();
    let j = job(&text, "conformance-check");
    assert_eq!(
        value(&j, 4, "needs").as_deref(),
        Some("[queued, build-test]"),
        "conformance-check: needs"
    );
    assert_eq!(
        value(&j, 4, "if").as_deref(),
        Some("${{ !cancelled() && needs.queued.outputs.hit != 'true' && needs.build-test.result != 'skipped' && needs.build-test.outputs.conformance != 'success' }}"),
        "conformance-check: if"
    );
    let body = j.join("\n");
    assert!(
        body.contains("RESULT: ${{ needs.build-test.outputs.conformance }}"),
        "{body}"
    );
    assert!(body.lines().any(|l| l.trim() == "exit 1"), "{body}");
    assert!(
        !body.contains("uses:"),
        "the gate must not check out\n{body}"
    );
    let bt = job(&text, "build-test");
    assert!(
        bt.iter()
            .any(|l| l == "      conformance: ${{ steps.conformance-verdict.outputs.result }}"),
        "build-test must output the conformance verdict"
    );
}

#[test]
fn conformance_failures_never_fail_build_test_and_never_skip_one_another() {
    let all = conformance_steps();
    let ids: Vec<String> = all.iter().filter_map(|s| step_value(s, "id")).collect();
    assert_eq!(
        ids,
        [
            "conformance-gate",
            "conformance-build",
            "conformance-pins",
            "conformance-macos",
            "conformance-verdict"
        ],
        "the conformance steps of build-test"
    );
    for s in &all {
        let id = step_value(s, "id").unwrap();
        if id == "conformance-gate" || id == "conformance-verdict" {
            continue;
        }
        assert_eq!(
            step_value(s, "continue-on-error").as_deref(),
            Some("true"),
            "{id}: a conformance failure must turn conformance-check red, not build-test"
        );
        let cond = step_value(s, "if").unwrap_or_default();
        assert!(cond.starts_with("${{ !cancelled() && "), "{id}: {cond}");
    }
    let verdict = all.last().unwrap();
    assert_eq!(
        step_value(verdict, "if").as_deref(),
        Some("${{ always() }}")
    );
    assert_eq!(
        step_value(verdict, "OUTCOMES").as_deref(),
        Some("\"s=${{ steps.conformance-build.outcome }} s=${{ steps.conformance-pins.outcome }} s=${{ steps.conformance-macos.outcome }}\""),
        "the verdict counts every conformance step"
    );
}

#[test]
fn conformance_runs_before_the_tests_and_bazel_is_set_up_for_it() {
    let text = ci();
    let all = steps(&job(&text, "build-test"));
    let pos = |pred: &dyn Fn(&Vec<String>) -> bool| all.iter().position(|s| pred(s)).unwrap();
    let verdict = pos(&|s| step_value(s, "id").as_deref() == Some("conformance-verdict"));
    let tests = pos(&|s| {
        step_value(s, "name").is_some_and(|n| n.starts_with("Build + test affected targets"))
    });
    assert!(verdict < tests, "conformance must run before the tests");
    // Every setup step it needs runs when either gate saw a relevant change.
    let either = "github.event_name == 'merge_group' || steps.gate.outputs.relevant != 'false' || steps.conformance-gate.outputs.relevant != 'false'";
    for name in [
        "Free up runner disk space",
        "Set up Bazel",
        "Restore the extracted LLVM toolchain",
    ] {
        let s = &all[pos(&|s| step_value(s, "name").as_deref() == Some(name))];
        assert_eq!(step_value(s, "if").as_deref(), Some(either), "{name}");
    }
}

/// The conformance verdict script, run as written.
fn conformance_verdict(outcomes: &str) -> String {
    let all = conformance_steps();
    let v = all.last().unwrap();
    let start = v.iter().position(|l| l.trim() == "run: |").unwrap();
    let indent = v[start + 1].len() - v[start + 1].trim_start().len();
    let script = v[start + 1..]
        .iter()
        .take_while(|l| l.is_empty() || l.len() - l.trim_start().len() >= indent)
        .map(|l| l.get(indent..).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let d = tmp(&format!("conf-{n}"));
    let out = d.join("output");
    let o = Command::new("/bin/bash")
        .arg("-eo")
        .arg("pipefail")
        .arg("-c")
        .arg(&script)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GITHUB_OUTPUT", &out)
        .env("OUTCOMES", outcomes)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    std::fs::read_to_string(&out).unwrap().trim().to_string()
}

#[test]
fn the_conformance_verdict_passes_only_passed_or_skipped_steps() {
    assert_eq!(
        conformance_verdict("s=success s=success s=success"),
        "result=success"
    );
    assert_eq!(
        conformance_verdict("s=skipped s=skipped s=skipped"),
        "result=success"
    );
    assert_eq!(
        conformance_verdict("s=success s=failure s=success"),
        "result=failure"
    );
    assert_eq!(
        conformance_verdict("s=failure s=skipped s=skipped"),
        "result=failure"
    );
    assert_eq!(
        conformance_verdict("s=success s=cancelled s=success"),
        "result=failure"
    );
    assert_eq!(
        conformance_verdict("s=success s= s=success"),
        "result=failure"
    );
}
