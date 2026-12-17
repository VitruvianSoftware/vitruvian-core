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

//! Rust tests must not change the process environment.
//!
//! Rust runs a crate's tests as threads of one process, and environment
//! variables belong to the process. A test that calls `std::env::set_var` or
//! `remove_var` changes them under every other test running at that moment:
//! `sync_secrets_lib_test` failed 9 runs in 200 this way. Tests hand the code
//! its environment instead (a lookup function or map), or set variables on the
//! child process they start (`Command::env`, `Link::spawn_with_env`).
//!
//! Test code here means a file under a `tests/` folder, a file whose name ends
//! in `_test.rs` and that holds a `#[test]` (some are programs a test target
//! runs, one process each), or anything after the first `#[cfg(test)]`.
//! Program code is not checked: a one-thread command-line tool that copies a
//! shell script's `export` or `cd` is not racing anyone.

use std::fs;

use crate::Context;

const GROUP: &str = "RUSTTESTENV";

/// Test helpers that do change the environment, because every test in their
/// binary takes one process-wide lock first and the old values go back before
/// it is released. Each needs that reason, checked by hand.
const SERIALISED: &[&str] = &[
    // Every test takes `shared()` or `exclusive()`; `EnvGuard` restores the
    // old values and is only used under `exclusive()`.
    "tools/agent-guard/tests/common.rs",
    // About 46 tests drive the daemon end to end, and it finds its files from
    // HOME. `with_isolated_home` holds ENV_LOCK for writing and restores the
    // old values; the two other tests that reach an environment read hold it
    // for reading (audited 2026-12-16, all 164 tests).
    "apps/mcp/vitruvian-roborock-mcp/rust_src/lib.rs",
];

/// Copies of other repositories and text that is not built.
pub(super) const NOT_BUILT: &[&str] =
    &["docs/", "third_party/", "tools/pipeline/unitfile/testdata/"];

pub fn check_test_env(ctx: &Context) {
    let mut failed = false;
    let mut scanned = 0usize;
    let mut files = ctx.files.discover(&ctx.root, "*.rs");
    files.sort();
    for path in &files {
        let rel = ctx.rel(path);
        if NOT_BUILT.iter().any(|p| rel.starts_with(p)) || SERIALISED.contains(&rel.as_str()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        scanned += 1;
        for line in changes_in_tests(&rel, &text) {
            failed = true;
            ctx.emit_fail(
                GROUP,
                &format!("{rel}:{line}"),
                "a test changes the process environment",
                "an injected environment, or Command::env on the child",
                "Rust runs tests as threads of one process, so this races every other test in the binary",
                "pass the test's variables in (a lookup function or map) instead of std::env::set_var/remove_var",
            );
        }
    }
    if !failed {
        ctx.emit_ok(
            GROUP,
            "Rust tests",
            &format!("{scanned} Rust files"),
            "no test changes the process environment",
            "",
        );
    }
}

pub(super) fn is_test_file(rel: &str, text: &str) -> bool {
    rel.contains("/tests/")
        || rel.starts_with("tests/")
        || (rel.ends_with("_test.rs") && text.contains("#[test]"))
}

/// 1-based line numbers of environment changes in test code.
fn changes_in_tests(rel: &str, text: &str) -> Vec<usize> {
    let mut in_tests = is_test_file(rel, text);
    let mut lines = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let code = line.trim_start();
        if code.starts_with("#[cfg(test)]") {
            in_tests = true;
        }
        if !in_tests || code.starts_with("//") {
            continue;
        }
        if calls(code, "set_var(") || calls(code, "remove_var(") {
            lines.push(i + 1);
        }
    }
    lines
}

/// `name` called as a function (`env::set_var(`, `set_var(`), not as a
/// method on something else (`guard.set_var(`) or inside a longer name.
fn calls(code: &str, name: &str) -> bool {
    let code = code.split("//").next().unwrap_or(code);
    let mut rest = code;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().next_back();
        let ok = match before {
            None => true,
            Some(c) => !(c.is_alphanumeric() || c == '_' || c == '.' || c == '"'),
        };
        if ok {
            return true;
        }
        rest = &rest[at + name.len()..];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(files: &[(&str, &str)]) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "conformance-rusttestenv-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        for (rel, body) in files {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        dir
    }

    fn run(files: &[(&str, &str)]) -> (u32, u32, String) {
        let dir = repo(files);
        let ctx = Context::for_root(dir.to_str().unwrap());
        check_test_env(&ctx);
        let out = (
            ctx.ok_count.get(),
            ctx.fail_count.get(),
            ctx.rows.get(GROUP),
        );
        let _ = fs::remove_dir_all(&dir);
        out
    }

    // Built from pieces, so this file has no such call of its own.
    fn set() -> String {
        ["std::env::set", "_var(\"K\", \"v\");"].concat()
    }
    fn remove() -> String {
        ["env::remove", "_var(\"K\");"].concat()
    }

    #[test]
    fn program_code_and_injected_tests_pass() {
        let program = format!("fn main() {{\n    {}\n}}\n", set());
        let lib = format!(
            "pub fn cd() {{ {} }}\n\n#[cfg(test)]\nmod tests {{\n    // {}\n    fn t() {{ run_with_env(&args, &fake_env(&[])); guard.set_var(1); }}\n}}\n",
            set(),
            set()
        );
        let serialised = format!("pub fn set() {{ {} }}\n", set());
        let (ok, fail, rows) = run(&[
            ("tools/a/src/main.rs", &program),
            ("tools/a/src/lib.rs", &lib),
            ("tools/agent-guard/tests/common.rs", &serialised),
            ("docs/example_test.rs", &set()),
        ]);
        assert_eq!((ok, fail), (1, 0), "{rows}");
    }

    #[test]
    fn tests_that_change_the_environment_fail() {
        let in_module = format!(
            "pub fn f() {{}}\n\n#[cfg(test)]\nmod tests {{\n    fn t() {{\n        {}\n    }}\n}}\n",
            set()
        );
        let (_, fail, rows) = run(&[
            ("apps/a/src/lib.rs", &in_module),
            (
                "apps/b/tests/common.rs",
                &format!("fn h() {{ {} }}\n", remove()),
            ),
            (
                "tools/c/src/sessions_test.rs",
                &format!(
                    "use std::env::{0};\n#[test]\nfn t() {{ {0}(\"K\", \"v\"); }}\n",
                    ["set", "_var"].concat()
                ),
            ),
            // A program a test target runs: no #[test], one process.
            (
                "tools/c/src/runner_test.rs",
                &format!("fn main() {{ {} }}\n", set()),
            ),
        ]);
        assert_eq!(fail, 3, "{rows}");
        assert!(rows.contains("apps/a/src/lib.rs:6"), "{rows}");
        assert!(rows.contains("apps/b/tests/common.rs:1"), "{rows}");
        assert!(rows.contains("tools/c/src/sessions_test.rs:3"), "{rows}");
        assert!(!rows.contains("runner_test.rs"), "{rows}");
    }

    #[test]
    fn calls_matches_only_the_function() {
        let f = ["set", "_var("].concat();
        let line = |text: &str| text.replace("F(", &f);
        assert!(calls(&line("std::env::F(k, v);"), &f));
        assert!(calls(&line("F(k, v);"), &f));
        assert!(!calls(&line("guard.F(k, v);"), &f));
        assert!(!calls(&line("unF(k);"), &f));
        assert!(!calls(&line("let s = \"F(\";"), &f));
        assert!(!calls(&line("x(); // env::F(k, v)"), &f));
    }
}
