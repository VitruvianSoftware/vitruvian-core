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

//! A test on a Mac runner shares its result, or says why it cannot.
//!
//! GitHub runs five of this organization's Mac jobs at once, so a Mac unit
//! that repeats a test on unchanged inputs is minutes nobody else can have.
//! The Mac units read and write the remote cache, so a passed test normally
//! costs nothing the second time. A few tags turn that off, and one of them
//! does it by surprise: `no-remote` reads like "not on the Linux workers" but
//! also means "never cached". `swift_template_test` ran 65 to 90 seconds in
//! every mac-tools run that way, a quarter of the job (2026-12-21).
//!
//! So a test that a Mac `pipeline_unit` names may carry one of
//! [`UNSHARED_TAGS`] only with a comment that starts `uncached:` and gives the
//! reason, on the tag's line or in the comment right above it. A test that
//! only must not run on the Linux workers is tagged `no-remote-exec`.
//!
//! It reads BUILD text, so a tag passed in through a variable or added by a
//! macro is not seen; review catches those.

use std::fs;

use super::quarantine::{name_of, opens_rule};
use crate::Context;

const GROUP: &str = "MACCACHE";

/// Tags that keep a test's result out of the remote cache.
pub const UNSHARED_TAGS: &[&str] = &[
    "external",
    "local",
    "no-cache",
    "no-remote",
    "no-remote-cache",
    "no-remote-cache-upload",
];

/// Whether jobs with this `runs-on` label run on a Mac.
fn is_mac(runner: &str) -> bool {
    runner.starts_with("xcode-") || runner.starts_with("macos-")
}

/// A tag in [`UNSHARED_TAGS`] on one rule: its 1-based line, the tag, and
/// whether a comment gives the reason.
#[derive(Debug, PartialEq)]
pub struct Unshared {
    pub line: usize,
    pub tag: &'static str,
    pub explained: bool,
}

/// The rule named `name` in a BUILD file: its first and last line index.
fn rule_lines(lines: &[&str], name: &str) -> Option<(usize, usize)> {
    let mut start = None;
    for (i, line) in lines.iter().enumerate() {
        if opens_rule(line) {
            start = Some(i);
        }
        // Rules' own attributes sit four spaces in; a nested dict's do not.
        if line.starts_with("    name") && name_of(line).as_deref() == Some(name) {
            let s = start?;
            let e = (i..lines.len()).find(|&j| lines[j].starts_with(')'))?;
            return Some((s, e));
        }
    }
    None
}

fn explains(comment: &str) -> bool {
    comment
        .split_once("uncached:")
        .is_some_and(|(_, why)| !why.trim().is_empty())
}

/// The tags on the rule `name` that keep its result out of the shared cache.
pub fn unshared(text: &str, name: &str) -> Vec<Unshared> {
    let lines: Vec<&str> = text.lines().collect();
    let Some((start, end)) = rule_lines(&lines, name) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in start..=end {
        let (code, comment) = lines[i].split_once('#').unwrap_or((lines[i], ""));
        for tag in UNSHARED_TAGS {
            if !code.contains(&format!("\"{tag}\"")) {
                continue;
            }
            // The comment block that ends on the line above the tag.
            let above = (start..i)
                .rev()
                .map(|j| lines[j].trim_start())
                .take_while(|l| l.starts_with('#'))
                .any(explains);
            out.push(Unshared {
                line: i + 1,
                tag,
                explained: explains(comment) || above,
            });
        }
    }
    out
}

pub fn check_mac_cache(ctx: &Context) {
    let units = match unitfile::discover(&ctx.root) {
        Ok(u) => u,
        Err(e) => {
            ctx.emit_fail(
                GROUP,
                "BUILD files",
                &e,
                "every pipeline_unit can be read",
                "this check reads the tests a Mac unit names",
                "write the unit's attributes out in the call",
            );
            return;
        }
    };
    let mut failed = false;
    let mut tests = 0;
    let mut explained: Vec<String> = Vec::new();
    for unit in units.iter().filter(|u| is_mac(&u.runner)) {
        for label in &unit.test_targets {
            let Some((pkg, name)) = label.strip_prefix("//").and_then(|l| l.split_once(':')) else {
                continue;
            };
            let found = ["BUILD.bazel", "BUILD"].iter().find_map(|f| {
                let rel = format!("{pkg}/{f}");
                let text = fs::read_to_string(format!("{}/{rel}", ctx.root)).ok()?;
                Some((rel, text))
            });
            let Some((rel, text)) = found else { continue };
            tests += 1;
            for t in unshared(&text, name) {
                if t.explained {
                    explained.push(label.clone());
                    continue;
                }
                failed = true;
                ctx.emit_fail(
                    GROUP,
                    &format!("{rel}:{}", t.line),
                    &format!("{label} runs in the Mac unit {} and is tagged \"{}\", so it repeats on every run", unit.name, t.tag),
                    "no tag that keeps its result out of the remote cache, or a comment that starts \"uncached:\" and says why",
                    "GitHub runs five of our Mac jobs at once; a test repeated on unchanged inputs holds one for nothing",
                    "to only keep it off the Linux workers, tag it \"no-remote-exec\" and declare everything it reads (//:.xcode-version for the Mac's own Swift)",
                );
            }
        }
    }
    if !failed {
        let kept = if explained.is_empty() {
            String::new()
        } else {
            format!("; uncached for a stated reason: {}", explained.join(", "))
        };
        ctx.emit_ok(
            GROUP,
            "BUILD files",
            &format!("{tests} Mac unit targets{kept}"),
            "each test on a Mac runner shares its result, or says why not",
            "",
        );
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
            "conformance-mac-cache-{}-{}",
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
        check_mac_cache(&ctx);
        let out = (
            ctx.ok_count.get(),
            ctx.fail_count.get(),
            ctx.rows.get(GROUP),
        );
        let _ = fs::remove_dir_all(&dir);
        out
    }

    fn test_rule(name: &str, tags: &str) -> String {
        format!(
            "rust_test(\n    name = \"{name}\",\n    srcs = [\"t.rs\"],\n    tags = [\n{tags}    ],\n)\n\n"
        )
    }

    fn unit(runner: &str, targets: &str) -> String {
        format!(
            "pipeline_unit(\n    name = \"u\",\n    runner = \"{runner}\",\n    test_targets = [{targets}],\n)\n"
        )
    }

    #[test]
    fn a_mac_test_that_never_shares_its_result_fails() {
        for tag in UNSHARED_TAGS {
            let b = test_rule("ok_test", "        \"no-remote-exec\",\n")
                + &test_rule(
                    "slow_test",
                    &format!("        \"manual\",\n        \"{tag}\",\n"),
                )
                + &unit("xcode-27", "\":ok_test\", \":slow_test\"");
            let (ok, fail, rows) = run(&[("packages/a/BUILD", &b)]);
            assert_eq!((ok, fail), (0, 1), "{tag}: {rows}");
            assert!(rows.contains("//packages/a:slow_test"), "{rows}");
            assert!(rows.contains("packages/a/BUILD:14"), "{rows}");
        }
    }

    #[test]
    fn a_target_in_another_package_is_read_there() {
        let (ok, fail, rows) = run(&[
            ("packages/a/BUILD", &unit("macos-27", "\"//apps/b:t\"")),
            (
                "apps/b/BUILD.bazel",
                &test_rule("t", "        \"no-remote\",\n"),
            ),
        ]);
        assert_eq!((ok, fail), (0, 1), "{rows}");
        assert!(rows.contains("apps/b/BUILD.bazel:5"), "{rows}");
    }

    #[test]
    fn a_stated_reason_passes_and_is_listed() {
        for tags in [
            "        \"local\",  # uncached: downloads the newest kit\n",
            "        # uncached: downloads the newest kit, so a stored pass\n        # could hide a break.\n        \"local\",\n",
        ] {
            let b = test_rule("t", tags) + &unit("xcode-27", "\":t\"");
            let (ok, fail, rows) = run(&[("packages/a/BUILD", &b)]);
            assert_eq!((ok, fail), (1, 0), "{rows}");
            assert!(
                rows.contains("uncached for a stated reason: //packages/a:t"),
                "{rows}"
            );
        }
        // The word alone is no reason, and another tag's reason is not this one's.
        for tags in [
            "        \"local\",  # uncached:\n",
            "        \"exclusive\",  # uncached: not about this tag\n        \"local\",\n",
        ] {
            let b = test_rule("t", tags) + &unit("xcode-27", "\":t\"");
            let (ok, fail, rows) = run(&[("packages/a/BUILD", &b)]);
            assert_eq!((ok, fail), (0, 1), "{tags}: {rows}");
        }
    }

    #[test]
    fn linux_units_and_tests_no_mac_unit_names_are_left_alone() {
        let b = test_rule("t", "        \"no-remote\",\n")
            + &test_rule("other", "        \"local\",\n")
            + &unit("ubuntu-26.04", "\":t\"");
        let (ok, fail, rows) = run(&[("packages/a/BUILD", &b)]);
        assert_eq!((ok, fail), (1, 0), "{rows}");
        assert!(rows.contains("0 Mac unit targets"), "{rows}");
    }

    #[test]
    fn a_unit_that_cannot_be_read_fails() {
        let (ok, fail, _) = run(&[("packages/a/BUILD", "pipeline_unit(name = NAME)\n")]);
        assert_eq!((ok, fail), (0, 1));
    }
}
