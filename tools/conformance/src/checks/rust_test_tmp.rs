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

//! Rust tests must not share a fixed folder in the system temp dir.
//!
//! `std::env::temp_dir().join("launch_test_manifest")` names the same folder
//! for every copy of the test that runs at once: Bazel's `--runs_per_test`
//! starts several processes, and a crate's tests run as threads of one
//! process. One copy deletes or rewrites the files another is reading:
//! `rlocation_via_manifest` failed 4 runs in 50 this way, and
//! `extract_protocol_from_json_content` 6 in 50. A test takes a folder of its
//! own instead: `TEST_TMPDIR` where Bazel sets it, plus the process id and a
//! per-call counter.
//!
//! The check looks for `env::temp_dir()` (or a bare `temp_dir()` the file
//! imports from `std::env`) followed straight away by `.join("...")` or
//! `.join(format!("..."))` with nothing filled in. It cannot follow the temp
//! dir through a variable (`let base = temp_dir(); base.join("x")`). Test code
//! is decided as in `rust_test_env`: a file under `tests/`, a `*_test.rs` file
//! that holds a `#[test]`, or anything after the first `#[cfg(test)]`.

use std::fs;

use crate::Context;

const GROUP: &str = "RUSTTESTTMP";

/// Copies of other repositories and text that is not built.
const NOT_BUILT: &[&str] = &["docs/", "third_party/", "tools/pipeline/unitfile/testdata/"];

pub fn check_test_temp_dirs(ctx: &Context) {
    let mut failed = false;
    let mut scanned = 0usize;
    let mut files = ctx.files.discover(&ctx.root, "*.rs");
    files.sort();
    for path in &files {
        let rel = ctx.rel(path);
        if NOT_BUILT.iter().any(|p| rel.starts_with(p)) {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        scanned += 1;
        for line in fixed_temp_dirs_in_tests(&rel, &text) {
            failed = true;
            ctx.emit_fail(
                GROUP,
                &format!("{rel}:{line}"),
                "a test uses a fixed folder name in the system temp dir",
                "a folder of the test's own: TEST_TMPDIR, the process id and a counter",
                "copies of the test that run at once (--runs_per_test, test threads) delete each other's files",
                "build the name from TEST_TMPDIR (else temp_dir()), std::process::id() and an AtomicUsize counter",
            );
        }
    }
    if !failed {
        ctx.emit_ok(
            GROUP,
            "Rust tests",
            &format!("{scanned} Rust files"),
            "no test uses a fixed folder name in the system temp dir",
            "",
        );
    }
}

fn is_test_file(rel: &str, text: &str) -> bool {
    rel.contains("/tests/")
        || rel.starts_with("tests/")
        || (rel.ends_with("_test.rs") && text.contains("#[test]"))
}

/// Whether a bare `temp_dir()` in this file is `std::env::temp_dir`: imported
/// from `std::env`, and not shadowed by a helper of the file's own.
fn bare_call_is_std(text: &str) -> bool {
    let imported = text.lines().any(|line| {
        let code = line.trim_start();
        code.starts_with("use std::env::temp_dir")
            || (code.starts_with("use std::env::{") && code.contains("temp_dir"))
    });
    imported && !text.contains("fn temp_dir(")
}

/// 1-based line numbers where test code joins a fixed name onto the temp dir.
fn fixed_temp_dirs_in_tests(rel: &str, text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let bare_is_std = bare_call_is_std(text);
    let mut in_tests = is_test_file(rel, text);
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let code = line.trim_start();
        if code.starts_with("#[cfg(test)]") {
            in_tests = true;
        }
        if !in_tests || code.starts_with("//") {
            continue;
        }
        let code = code.split("//").next().unwrap_or(code);
        let mut from = 0;
        while let Some(at) = code[from..].find("temp_dir()") {
            let start = from + at;
            from = start + "temp_dir()".len();
            if !is_std_call(&code[..start], bare_is_std) {
                continue;
            }
            // The call and the two lines after it, without spaces, so a
            // `.join(` that rustfmt moved to the next line still counts.
            let mut rest: String = code[from..].to_string();
            for next in lines.iter().skip(i + 1).take(2) {
                rest.push_str(next);
            }
            let rest: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
            if joins_fixed_name(&rest) {
                found.push(i + 1);
                break;
            }
        }
    }
    found
}

/// The text before `temp_dir()` makes it `std::env::temp_dir`: written
/// `env::temp_dir()`, or bare where the file imports it.
fn is_std_call(before: &str, bare_is_std: bool) -> bool {
    if before.ends_with("env::") {
        return true;
    }
    match before.chars().next_back() {
        None => bare_is_std,
        Some(c) => bare_is_std && !(c.is_alphanumeric() || c == '_' || c == '.' || c == ':'),
    }
}

/// `rest` (spaces removed) starts with `.join("...")` or
/// `.join(format!("..."))` that fills nothing in.
fn joins_fixed_name(rest: &str) -> bool {
    if rest.starts_with(".join(\"") {
        return true;
    }
    let Some(lit) = rest.strip_prefix(".join(format!(\"") else {
        return false;
    };
    match lit.find('"') {
        Some(end) => !lit[..end].contains('{') && lit[end + 1..].starts_with("))"),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(files: &[(&str, &str)]) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("TEST_TMPDIR")
            .filter(|dir| !dir.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "conformance-rusttesttmp-{}-{}",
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
        check_test_temp_dirs(&ctx);
        let out = (
            ctx.ok_count.get(),
            ctx.fail_count.get(),
            ctx.rows.get(GROUP),
        );
        let _ = fs::remove_dir_all(&dir);
        out
    }

    // Built from pieces, so this file has no such call of its own.
    fn tmp() -> String {
        ["std::env::temp", "_dir()"].concat()
    }

    fn in_tests(body: &str) -> String {
        format!("pub fn f() {{}}\n\n#[cfg(test)]\nmod tests {{\n    fn t() {{\n        {body}\n    }}\n}}\n")
    }

    #[test]
    fn unique_names_and_program_code_pass() {
        let t = tmp();
        let program = format!("fn main() {{ let d = {t}.join(\"cache\"); }}\n");
        let unique = in_tests(&format!(
            "let d = {t}.join(format!(\"x-{{}}-{{n}}\", std::process::id()));"
        ));
        let helper = in_tests(&format!("let d = make_temp_dir(&{t}, \"x\").unwrap();"));
        let own_helper = format!(
            "#[cfg(test)]\nmod tests {{\n    use std::env::{{self, temp{}}};\n    fn temp_dir() -> PathBuf {{ unique() }}\n    fn t() {{ let d = temp_dir().join(\"f\"); }}\n}}\n",
            "_dir"
        );
        let comment = in_tests(&format!("// {t}.join(\"x\")"));
        let (ok, fail, rows) = run(&[
            ("tools/a/src/main.rs", &program),
            ("tools/a/src/lib.rs", &unique),
            ("tools/b/src/lib.rs", &helper),
            ("tools/c/src/lib.rs", &own_helper),
            ("tools/d/src/lib.rs", &comment),
            (
                "docs/example_test.rs",
                &format!("#[test]\nfn t() {{ {t}.join(\"x\"); }}\n"),
            ),
        ]);
        assert_eq!((ok, fail), (1, 0), "{rows}");
    }

    #[test]
    fn fixed_names_in_tests_fail() {
        let t = tmp();
        let wrapped = format!(
            "#[cfg(test)]\nmod tests {{\n    fn t() {{\n        let d = {t}\n            .join(\n                \"wrapped\",\n            );\n    }}\n}}\n"
        );
        let bare = format!(
            "#[cfg(test)]\nmod tests {{\n    use std::env::temp{};\n    fn t() {{ let d = temp_dir().join(\"bare\"); }}\n}}\n",
            "_dir"
        );
        let (_, fail, rows) = run(&[
            (
                "apps/a/src/lib.rs",
                &in_tests(&format!("let d = {t}.join(\"x\");")),
            ),
            (
                "apps/b/src/lib.rs",
                &in_tests(&format!("let d = {t}.join(format!(\"y\"));")),
            ),
            ("apps/c/src/lib.rs", &wrapped),
            ("apps/d/src/lib.rs", &bare),
            (
                "apps/e/tests/common.rs",
                &format!("fn h() {{ {t}.join(\"z\"); }}\n"),
            ),
            (
                "apps/f/src/version_test.rs",
                &format!("#[test]\nfn t() {{ {t}.join(\"v\"); }}\n"),
            ),
        ]);
        assert_eq!(fail, 6, "{rows}");
        assert!(rows.contains("apps/a/src/lib.rs:6"), "{rows}");
        assert!(rows.contains("apps/b/src/lib.rs:6"), "{rows}");
        assert!(rows.contains("apps/c/src/lib.rs:4"), "{rows}");
        assert!(rows.contains("apps/d/src/lib.rs:4"), "{rows}");
        assert!(rows.contains("apps/e/tests/common.rs:1"), "{rows}");
        assert!(rows.contains("apps/f/src/version_test.rs:2"), "{rows}");
    }

    #[test]
    fn joins_fixed_name_reads_the_argument() {
        assert!(joins_fixed_name(".join(\"a\");"));
        assert!(joins_fixed_name(".join(format!(\"a\"));"));
        assert!(!joins_fixed_name(
            ".join(format!(\"a-{}\",std::process::id()));"
        ));
        assert!(!joins_fixed_name(".join(name);"));
        assert!(!joins_fixed_name(";"));
    }
}
