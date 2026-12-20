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

//! //tools/ci:go_test_with_retry_test. Runs the REAL binary over a scratch
//! tree of Go modules with a fake `go` and a fake `sleep` first on PATH. The
//! former go-test-with-retry_test.sh covered only the transient-error
//! classifier, whose cases live on in //tools/ci:transient_lib_test; this
//! suite covers what it never did: which modules run, that only a transport
//! failure is retried (10s then 20s), and the exit status of the module that
//! failed.

use ci_testkit::{bin, read, write, write_exe, Output, Run, TempDir};
use std::path::Path;

/// A fake `go`: logs `<module dir>` per call (and `<GOMAXPROCS or unset>|<args>`
/// to `$FAKE_LOG/go_env`), then follows the script in
/// `$FAKE_GO_PLAN/<module basename>`: one line per attempt, `<rc> <message>`;
/// the last line repeats. No plan file means pass.
///
/// With `$FAKE_GO_BARRIER` set, each call first drops a marker named for its
/// module in that directory, then waits (up to 5s, on the real sleep) for
/// `$FAKE_GO_BARRIER_N` markers: it only gets past when that many modules are
/// running at the same time, and exits 9 otherwise.
const FAKE_GO: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$PWD" >> "$FAKE_LOG/go"
printf '%s|%s\n' "${GOMAXPROCS-unset}" "$*" >> "$FAKE_LOG/go_env"
if [ -n "$FAKE_GO_BARRIER" ]; then
  : > "$FAKE_GO_BARRIER/$(basename "$PWD")"
  met=
  for _ in $(seq 1 50); do
    if [ "$(ls "$FAKE_GO_BARRIER" | wc -l | tr -d ' ')" -ge "$FAKE_GO_BARRIER_N" ]; then met=1; break; fi
    /bin/sleep 0.1
  done
  [ -n "$met" ] || { echo "barrier: no other module ran alongside $(basename "$PWD")"; exit 9; }
fi
plan="$FAKE_GO_PLAN/$(basename "$PWD")"
[ -f "$plan" ] || { echo "ok  $(basename "$PWD")"; exit 0; }
n=$(grep -c . "$FAKE_LOG/go")
mine=$(grep -c "/$(basename "$PWD")\$" "$FAKE_LOG/go")
line=$(sed -n "${mine}p" "$plan"); [ -n "$line" ] || line=$(tail -n 1 "$plan")
rc=${line%% *}; msg=${line#* }
echo "$msg" >&2
exit "$rc"
"#;

struct Tree {
    dir: TempDir,
}

impl Tree {
    fn new() -> Tree {
        let dir = TempDir::new();
        write_exe(dir.join("fakes/go"), FAKE_GO);
        write_exe(
            dir.join("fakes/sleep"),
            "#!/usr/bin/env bash\nprintf '%s\\n' \"$1\" >> \"$FAKE_LOG/sleep\"\n",
        );
        std::fs::create_dir_all(dir.join("log")).unwrap();
        std::fs::create_dir_all(dir.join("plan")).unwrap();
        Tree { dir }
    }
    fn root(&self) -> std::path::PathBuf {
        self.dir.join("root")
    }
    /// A module at `rel` (under the root), with or without a _test.go.
    fn module(&self, rel: &str, with_tests: bool) {
        write(self.root().join(rel).join("go.mod"), "module x\n");
        if with_tests {
            write(self.root().join(rel).join("x_test.go"), "package x\n");
        }
    }
    fn plan(&self, module: &str, lines: &str) {
        write(self.dir.join("plan").join(module), lines);
    }
    fn run(&self) -> Output {
        self.run_args(&[])
    }
    fn run_args(&self, args: &[&str]) -> Output {
        self.run_env(args, &[])
    }
    /// Runs with `GO_TEST_JOBS` cleared unless `envs` sets it.
    fn run_env(&self, args: &[&str], envs: &[(&str, &str)]) -> Output {
        std::fs::create_dir_all(self.root()).unwrap();
        let mut run = Run::new(&bin("BIN"))
            .args(args)
            .cwd(self.root())
            .path_first(&self.dir.join("fakes"))
            .env("FAKE_LOG", self.dir.join("log"))
            .env("FAKE_GO_PLAN", self.dir.join("plan"))
            .env_remove("GO_TEST_JOBS")
            .env_remove("GOMAXPROCS");
        for (k, v) in envs {
            run = run.env(k, v);
        }
        run.go_within(std::time::Duration::from_secs(60))
            .expect("go-test-with-retry hung")
    }
    /// A fresh barrier directory that `n` concurrent fake `go` calls must meet in.
    fn barrier(&self, n: usize) -> Vec<(String, String)> {
        let b = self.dir.join("barrier");
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        vec![
            ("FAKE_GO_BARRIER".into(), b.display().to_string()),
            ("FAKE_GO_BARRIER_N".into(), n.to_string()),
        ]
    }
    fn go_calls(&self) -> Vec<String> {
        let root = std::fs::canonicalize(self.root()).unwrap();
        read(self.dir.join("log/go"))
            .lines()
            .map(|l| {
                Path::new(l)
                    .strip_prefix(&root)
                    .unwrap_or(Path::new(l))
                    .display()
                    .to_string()
            })
            .collect()
    }
    /// One `<GOMAXPROCS or unset>|<go args>` line per go call.
    fn go_envs(&self) -> Vec<String> {
        read(self.dir.join("log/go_env"))
            .lines()
            .map(str::to_string)
            .collect()
    }
    fn sleeps(&self) -> String {
        read(self.dir.join("log/sleep"))
    }
}

const TRANSIENT: &str = "http2: stream error: stream ID 5; INTERNAL_ERROR";

#[test]
fn runs_only_modules_with_tests_in_sorted_order() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/b", true);
    t.module("infrastructure/pulumi/a", true);
    t.module("infrastructure/pulumi/no-tests", false);
    t.module("infrastructure/pulumi/a/vendor/dep", true);
    t.module("apps/x/y/infra", true);
    t.module("apps/x/y/infra/stack", true);
    t.module("apps/x/.hidden/infra", true);
    t.module("apps/.hidden/y/infra", true);
    t.module("apps/x/infra", true);
    t.module("apps/x/y/z/infra", true);
    t.module("app/infra", true);
    let o = t.run_args(&["--jobs", "1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        t.go_calls(),
        vec![
            "apps/x/y/infra",
            "apps/x/y/infra/stack",
            "infrastructure/pulumi/a",
            "infrastructure/pulumi/b"
        ],
        "apps/*/*/infra and infrastructure/pulumi, sorted; no vendor, no test-less \
         module, no dot-dir, no top-level */infra (#4178), nothing too shallow or deep"
    );
    assert!(o.stdout.contains("::group::go test apps/x/y/infra\n"));
    assert!(
        o.stdout.ends_with("ran go test in 4 IaC module(s)\n"),
        "{}",
        o.stdout
    );
    assert_eq!(t.sleeps(), "");
}

#[test]
fn no_modules_is_a_pass() {
    let t = Tree::new();
    let o = t.run();
    assert_eq!(o.code, 0);
    assert_eq!(o.stdout, "ran go test in 0 IaC module(s)\n");
}

#[test]
fn a_real_failure_is_not_retried_and_keeps_gos_status() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.plan("a", "3 --- FAIL: TestFoo (0.00s)\n");
    let o = t.run();
    assert_eq!(o.code, 3, "{}", o.all());
    assert_eq!(t.go_calls().len(), 1, "a deterministic failure runs once");
    assert_eq!(t.sleeps(), "");
    assert!(!o.stderr.contains("::warning::"));
}

#[test]
fn go_output_reaches_stdout_both_streams() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.plan("a", "1 boom on stderr\n");
    let o = t.run();
    assert!(
        o.stdout.contains("boom on stderr"),
        "2>&1 | tee: {}",
        o.stdout
    );
}

#[test]
fn a_transient_failure_is_retried_after_10s() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.plan("a", &format!("1 {TRANSIENT}\n0 ok\n"));
    let o = t.run();
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(t.go_calls().len(), 2);
    assert_eq!(t.sleeps(), "10\n");
    assert!(
        o.stderr.contains(
            "::warning::go test in infrastructure/pulumi/a hit a transient network error (attempt 1/3) -- retrying in 10s"
        ),
        "{}",
        o.stderr
    );
}

#[test]
fn three_transient_failures_give_up_with_the_last_status() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.plan(
        "a",
        &format!("1 {TRANSIENT}\n1 {TRANSIENT}\n7 {TRANSIENT}\n"),
    );
    let o = t.run();
    assert_eq!(o.code, 7, "{}", o.all());
    assert_eq!(t.go_calls().len(), 3, "three attempts, no more");
    assert_eq!(t.sleeps(), "10\n20\n");
}

#[test]
fn a_transient_then_real_failure_stops_there() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.plan(
        "a",
        &format!("1 {TRANSIENT}\n4 ./foo.go:10:2: undefined: bar\n"),
    );
    let o = t.run();
    assert_eq!(o.code, 4);
    assert_eq!(t.go_calls().len(), 2);
    assert_eq!(t.sleeps(), "10\n");
}

#[test]
fn the_first_failing_module_ends_the_run() {
    // set -e in the script: the failing module's status, and no later module.
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.module("infrastructure/pulumi/b", true);
    t.plan("a", "2 FAIL\n");
    let o = t.run_args(&["--jobs", "1"]);
    assert_eq!(o.code, 2);
    assert_eq!(t.go_calls(), vec!["infrastructure/pulumi/a"]);
    assert!(!o.stdout.contains("ran go test in"));
}

#[test]
fn root_searches_only_the_named_tree() {
    // example-build: `--root packages/pulumi/examples` (#4205). Every module
    // with tests under it, at any depth, and nothing from the IaC set.
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.module("apps/x/y/infra", true);
    t.module("packages/pulumi/examples/go-foundation/1-org/modules", true);
    t.module(
        "packages/pulumi/examples/go-foundation/1-org/envs/shared",
        false,
    );
    t.module(
        "packages/pulumi/examples/ts-foundation/helpers/iam-validate",
        true,
    );
    t.module(
        "packages/pulumi/examples/ts-foundation/node_modules/dep",
        true,
    );
    t.module("packages/pulumi/examples/go-foundation/vendor/dep", true);
    let o = t.run_args(&["--jobs", "1", "--root", "packages/pulumi/examples"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        t.go_calls(),
        vec![
            "packages/pulumi/examples/go-foundation/1-org/modules",
            "packages/pulumi/examples/ts-foundation/helpers/iam-validate"
        ],
        "only the root; no test-less module, no vendor, no node_modules"
    );
    assert!(
        o.stdout.ends_with("ran go test in 2 module(s)\n"),
        "{}",
        o.stdout
    );
}

#[test]
fn a_missing_root_is_an_error() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    let o = t.run_args(&["--root", "packages/pulumi/examples"]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.stderr.contains("is not a directory"), "{}", o.stderr);
    assert_eq!(read(t.dir.join("log/go")), "", "no go run");
}

#[test]
fn a_root_with_no_tests_is_an_error_not_a_green() {
    let t = Tree::new();
    t.module("packages/pulumi/examples/a", false);
    let o = t.run_args(&["--root", "packages/pulumi/examples"]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(
        o.stderr.contains("refusing to report green"),
        "{}",
        o.stderr
    );
}

#[test]
fn an_unknown_argument_is_a_usage_error() {
    let t = Tree::new();
    let o = t.run_args(&["--bogus"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("usage:"), "{}", o.stderr);
}

fn pairs(v: &[(String, String)]) -> Vec<(&str, &str)> {
    v.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}

#[test]
fn parallel_default_prints_groups_in_sorted_order() {
    let t = Tree::new();
    for m in ["d", "b", "a", "c"] {
        t.module(&format!("infrastructure/pulumi/{m}"), true);
    }
    let o = t.run();
    assert_eq!(o.code, 0, "{}", o.all());
    let mut calls = t.go_calls();
    calls.sort();
    assert_eq!(
        calls,
        vec![
            "infrastructure/pulumi/a",
            "infrastructure/pulumi/b",
            "infrastructure/pulumi/c",
            "infrastructure/pulumi/d"
        ]
    );
    let expected: String = ["a", "b", "c", "d"]
        .iter()
        .map(|m| format!("::group::go test infrastructure/pulumi/{m}\nok  {m}\n::endgroup::\n"))
        .collect::<String>()
        + "ran go test in 4 IaC module(s)\n";
    assert_eq!(
        o.stdout, expected,
        "each module's output inside its own group, sorted"
    );
}

#[test]
fn parallel_executes_modules_concurrently() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.module("infrastructure/pulumi/b", true);
    let barrier = t.barrier(2);

    let o = t.run_env(&["--jobs", "2"], &pairs(&barrier));
    assert_eq!(o.code, 0, "both modules met at the barrier: {}", o.all());
    assert!(
        o.stdout.ends_with("ran go test in 2 IaC module(s)\n"),
        "{}",
        o.stdout
    );

    // The same barrier with one job never meets: proof the check can fail.
    let barrier = t.barrier(2);
    let o = t.run_env(&["--jobs", "1"], &pairs(&barrier));
    assert_eq!(o.code, 9, "a sequential run cannot overlap: {}", o.all());
    assert!(
        o.stdout.contains("barrier: no other module"),
        "{}",
        o.stdout
    );
}

#[test]
fn parallel_failure_returns_failing_status_and_omits_summary() {
    // Both modules are forced to run together; the status is the first
    // failure in sorted order (a), not whichever finished first.
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.module("infrastructure/pulumi/b", true);
    t.plan("a", "3 FAIL in a\n");
    t.plan("b", "5 FAIL in b\n");
    let barrier = t.barrier(2);
    let o = t.run_env(&["--jobs", "2"], &pairs(&barrier));
    assert_eq!(o.code, 3, "{}", o.all());
    assert!(!o.stdout.contains("ran go test in"), "{}", o.stdout);
    assert!(
        o.stdout.contains(
            "::group::go test infrastructure/pulumi/a\nFAIL in a\n::endgroup::\n\
             ::group::go test infrastructure/pulumi/b\nFAIL in b\n::endgroup::\n"
        ),
        "{}",
        o.stdout
    );

    // A failure with a passing sibling still fails the run.
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.module("infrastructure/pulumi/b", true);
    t.plan("b", "4 FAIL in b\n");
    let o = t.run_args(&["--jobs", "2"]);
    assert_eq!(o.code, 4, "{}", o.all());
    assert!(!o.stdout.contains("ran go test in"), "{}", o.stdout);
}

#[test]
fn invalid_jobs_flag_and_env_are_usage_errors() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.module("infrastructure/pulumi/b", true);
    let bad: &[(&[&str], &[(&str, &str)])] = &[
        (&["--jobs", "0"], &[]),
        (&["--jobs=abc"], &[]),
        (&["--jobs="], &[]),
        (&["-j", "-1"], &[]),
        (&["--jobs"], &[]),
        (&["-j"], &[]),
        (&[], &[("GO_TEST_JOBS", "0")]),
        (&[], &[("GO_TEST_JOBS", "nope")]),
    ];
    for (args, envs) in bad {
        let o = t.run_env(args, envs);
        assert_eq!(o.code, 2, "{args:?} {envs:?}: {}", o.all());
        assert!(
            o.stderr
                .contains("usage: go_test_with_retry [--jobs <n>] [--root <dir>]..."),
            "{args:?} {envs:?}: {}",
            o.stderr
        );
    }
    assert_eq!(read(t.dir.join("log/go")), "", "no go run on a usage error");

    // Valid forms, and the flag overriding a bad or different env value.
    let good: &[(&[&str], &[(&str, &str)])] = &[
        (&["--jobs=2"], &[]),
        (&["-j", "3"], &[]),
        (&[], &[("GO_TEST_JOBS", "")]),
        (&[], &[("GO_TEST_JOBS", "2")]),
        (&["--jobs", "2"], &[("GO_TEST_JOBS", "0")]),
        (&["--jobs", "2"], &[("GO_TEST_JOBS", "1")]),
    ];
    for (args, envs) in good {
        let o = t.run_env(args, envs);
        assert_eq!(o.code, 0, "{args:?} {envs:?}: {}", o.all());
        assert!(
            o.stdout.ends_with("ran go test in 2 IaC module(s)\n"),
            "{}",
            o.stdout
        );
    }

    // `--jobs 2` beats GO_TEST_JOBS=1: the two modules really overlap.
    let barrier = t.barrier(2);
    let mut envs = pairs(&barrier);
    envs.push(("GO_TEST_JOBS", "1"));
    let o = t.run_env(&["--jobs", "2"], &envs);
    assert_eq!(
        o.code,
        0,
        "the flag must win over GO_TEST_JOBS=1: {}",
        o.all()
    );
}

/// Progress lines this tool wrote to stderr, in the order they appeared.
fn progress_lines(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter(|l| l.starts_with("[go_test_with_retry] "))
        .collect()
}

#[test]
fn parallel_bounds_go_procs_and_reports_progress() {
    // The OOM fix: each parallel go gets `-p n` and GOMAXPROCS=n, n being its
    // share of the CPUs, so 2 workers never start a linker per CPU each.
    let t = Tree::new();
    for m in ["c", "a", "b"] {
        t.module(&format!("infrastructure/pulumi/{m}"), true);
    }
    let o = t.run_args(&["--jobs", "2"]);
    assert_eq!(o.code, 0, "{}", o.all());

    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    let n = (cpus / 2).max(1);
    let envs = t.go_envs();
    assert_eq!(envs.len(), 3, "{envs:?}");
    for e in &envs {
        assert_eq!(e, &format!("{n}|test -p {n} ./..."), "{envs:?}");
    }

    // Live progress on stderr: one line per module, counting 1..3.
    let progress = progress_lines(&o.stderr);
    assert_eq!(progress.len(), 3, "{}", o.stderr);
    let mut seen: Vec<&str> = Vec::new();
    for (k, line) in progress.iter().enumerate() {
        let prefix = format!("[go_test_with_retry] {}/3 infrastructure/pulumi/", k + 1);
        assert!(line.starts_with(&prefix), "{line}");
        let rest = &line[prefix.len()..];
        let (module, tail) = rest.split_once(' ').unwrap();
        assert!(tail.starts_with("(ok, ") && tail.ends_with("s)"), "{line}");
        seen.push(module);
    }
    seen.sort();
    assert_eq!(seen, vec!["a", "b", "c"], "{}", o.stderr);

    // Stdout keeps the sorted groups and nothing else.
    let expected: String = ["a", "b", "c"]
        .iter()
        .map(|m| format!("::group::go test infrastructure/pulumi/{m}\nok  {m}\n::endgroup::\n"))
        .collect::<String>()
        + "ran go test in 3 IaC module(s)\n";
    assert_eq!(o.stdout, expected);
}

#[test]
fn parallel_progress_reports_a_failing_modules_exit() {
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.module("infrastructure/pulumi/b", true);
    t.plan("a", "3 FAIL in a\n");
    let barrier = t.barrier(2);
    let o = t.run_env(&["--jobs", "2"], &pairs(&barrier));
    assert_eq!(o.code, 3, "{}", o.all());
    let progress = progress_lines(&o.stderr);
    assert_eq!(progress.len(), 2, "{}", o.stderr);
    assert!(
        progress
            .iter()
            .any(|l| l.contains(" infrastructure/pulumi/a (exit 3, ")),
        "{}",
        o.stderr
    );
    assert!(
        progress
            .iter()
            .any(|l| l.contains(" infrastructure/pulumi/b (ok, ")),
        "{}",
        o.stderr
    );
}

#[test]
fn sequential_leaves_go_defaults_and_prints_no_progress() {
    // --jobs 1 (and a single module) keep plain `go test ./...` with the
    // caller's environment: no -p, no GOMAXPROCS, no progress lines.
    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    t.module("infrastructure/pulumi/b", true);
    let o = t.run_args(&["--jobs", "1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(t.go_envs(), vec!["unset|test ./...", "unset|test ./..."]);
    assert!(progress_lines(&o.stderr).is_empty(), "{}", o.stderr);

    let t = Tree::new();
    t.module("infrastructure/pulumi/a", true);
    let o = t.run_args(&["--jobs", "4"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(t.go_envs(), vec!["unset|test ./..."]);
    assert!(progress_lines(&o.stderr).is_empty(), "{}", o.stderr);
}

/// The env block of ci.yaml's go-test-infra job: the lines indented under its
/// job-level `env:`, up to the next job-level key.
fn go_test_infra_env() -> Vec<String> {
    let ci = std::fs::read_to_string(".github/workflows/ci.yaml").expect("ci.yaml");
    let lines: Vec<&str> = ci.lines().collect();
    let start = lines
        .iter()
        .position(|l| *l == "  go-test-infra:")
        .expect("ci.yaml: no go-test-infra job");
    let env = lines[start + 1..]
        .iter()
        .take_while(|l| l.is_empty() || l.starts_with("    "))
        .position(|l| *l == "    env:")
        .expect("go-test-infra: no job-level env");
    lines[start + 1 + env + 1..]
        .iter()
        .take_while(|l| l.starts_with("      "))
        .map(|l| l.trim().to_string())
        .collect()
}

/// This tool runs two modules at once on a 16 GB runner, and several IaC
/// modules each compile one package that needs ~7.6 GB with no limit: two of
/// those together shut the runner down mid-step (#7018, three times). The job
/// caps every Go process it starts with a soft memory limit, which holds that
/// compile near 5.4 GB. Dropping or raising the cap brings the failure back.
#[test]
fn go_test_infra_caps_the_memory_of_every_go_process() {
    let env = go_test_infra_env();
    assert!(
        env.iter().any(|l| l == "GOMEMLIMIT: 3GiB"),
        "go-test-infra must set GOMEMLIMIT: 3GiB for the whole job, both test steps included; its env is {env:?}"
    );
}
