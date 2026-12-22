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

//! A quarantined test is tracked, and never one that guards a release.
//!
//! A flaky Bazel test can be quarantined while it is fixed: the tag
//! `"quarantine"` keeps it out of every `bazel test` except the nightly
//! `--config=quarantine` run (.bazelrc, docs/engineering/flaky-tests.md).
//! Quarantine is a short stay, not a way out, so every `"quarantine"` tag in
//! a BUILD file must:
//!
//! 1. name its tracking issue: a `#<number>` in a comment on the tag's line or
//!    the line above (the issue `//tools/ci:flaky_record` opened, titled
//!    `Flaky test: <label>`);
//! 2. not be on a test that guards signing, notarizing, release packaging,
//!    security or migration safety. Those are fixed, never left to flake (the
//!    rule decided on 2026-11-13). A test counts as one when its package is
//!    under [`NEVER_PACKAGES`] or a word of its label is in [`NEVER_WORDS`];
//! 3. not be on an e2e suite. Those quarantine one spec inside the Playwright
//!    suite (`@quarantine`), and `--config=quarantine` leaves them out.
//!
//! It reads BUILD text, so a tag passed in through a variable or added by a
//! macro is not seen; review catches those.
//!
//! It also holds the mechanism in `.bazelrc`: every `--test_tag_filters`
//! value that only excludes tags must exclude `quarantine` too (a value
//! replaces the default rather than adding to it, so one that forgets it lets
//! every quarantined test back into a blocking run), and the
//! `test:quarantine` config that runs them nightly must exist.

use std::fs;

use super::rust_test_env::NOT_BUILT;
use crate::Context;

const GROUP: &str = "QUARANTINE";

/// Packages whose tests are never quarantined, whatever their names.
pub const NEVER_PACKAGES: &[&str] = &[
    "tools/agent-guard",
    "tools/apple-signing",
    "tools/github-security",
    "tools/license",
    "tools/osv-scan",
    "tools/registry-trust",
    "tools/release",
    "tools/release-scope",
    "tools/secret-scan",
];

/// Words that, anywhere in a test's label, mark it as one never quarantined.
/// Whole words only (split on anything not a letter or digit), so "design"
/// is not "sign".
pub const NEVER_WORDS: &[&str] = &[
    "sign",
    "signing",
    "signed",
    "signature",
    "codesign",
    "notarize",
    "notarizing",
    "notarization",
    "notary",
    "release",
    "releases",
    "releasing",
    "security",
    "secure",
    "secret",
    "secrets",
    "migration",
    "migrations",
    "migrate",
];

/// One `"quarantine"` tag found in a BUILD file.
#[derive(Debug, PartialEq)]
pub struct Tagged {
    /// 1-based line of the tag.
    pub line: usize,
    /// `//pkg:name`, or `None` when the enclosing rule has no plain name.
    pub label: Option<String>,
    /// Whether a `#<number>` comment is on the tag's line or the line above.
    pub cites_issue: bool,
    /// Whether the same rule is also tagged `"e2e"`.
    pub e2e: bool,
}

fn has_issue_ref(line: &str) -> bool {
    let b = line.as_bytes();
    b.windows(2).any(|w| w[0] == b'#' && w[1].is_ascii_digit())
}

/// The `"quarantine"` tags in one BUILD file of package `pkg`.
pub fn tagged(pkg: &str, text: &str) -> Vec<Tagged> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let code = line.split('#').next().unwrap_or("");
        if !code.contains("\"quarantine\"") {
            continue;
        }
        // The rule around it: from the last line that opens a call at
        // column 0 to the first `)` at column 0 after it.
        let start = (0..=i).rev().find(|&j| opens_rule(lines[j]));
        let end = start.and_then(|s| (s..lines.len()).find(|&j| lines[j].starts_with(')')));
        let block: &[&str] = match (start, end) {
            (Some(s), Some(e)) if e >= i => &lines[s..=e],
            _ => &lines[i..=i],
        };
        let label = block
            .iter()
            .find_map(|l| name_of(l))
            .map(|n| format!("//{pkg}:{n}"));
        let e2e = block
            .iter()
            .any(|l| l.split('#').next().unwrap_or("").contains("\"e2e\""));
        let cites_issue = has_issue_ref(line) || (i > 0 && has_issue_ref(lines[i - 1]));
        out.push(Tagged {
            line: i + 1,
            label,
            cites_issue,
            e2e,
        });
    }
    out
}

pub(super) fn opens_rule(line: &str) -> bool {
    let Some(paren) = line.find('(') else {
        return false;
    };
    let head = &line[..paren];
    !head.is_empty()
        && head
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// `name = "x"` on this line, as `x`.
pub(super) fn name_of(line: &str) -> Option<String> {
    let t = line.trim_start();
    let rest = t
        .strip_prefix("name")?
        .trim_start()
        .strip_prefix('=')?
        .trim_start();
    let rest = rest.strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// Why `label` may never be quarantined, if it may not.
pub fn never_reason(pkg: &str, label: &str) -> Option<String> {
    if let Some(p) = NEVER_PACKAGES
        .iter()
        .find(|p| pkg == **p || pkg.starts_with(&format!("{p}/")))
    {
        return Some(format!("its package is under {p}"));
    }
    label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .find(|w| NEVER_WORDS.contains(&w.as_str()))
        .map(|w| format!("its label has the word \"{w}\""))
}

/// What is wrong with the `--test_tag_filters` lines of a `.bazelrc`: each
/// exclude-only value must hold `-quarantine`, and a `test:quarantine` line
/// must select `quarantine`.
pub fn bazelrc_problems(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut has_quarantine_config = false;
    for (i, line) in text.lines().enumerate() {
        let code = line.split('#').next().unwrap_or("").trim();
        let Some(at) = code.find("--test_tag_filters=") else {
            continue;
        };
        let value = code[at + "--test_tag_filters=".len()..]
            .split_whitespace()
            .next()
            .unwrap_or("");
        let tags: Vec<&str> = value.split(',').filter(|t| !t.is_empty()).collect();
        if code.starts_with("test:quarantine ") && tags.contains(&"quarantine") {
            has_quarantine_config = true;
        }
        if !tags.is_empty()
            && tags.iter().all(|t| t.starts_with('-'))
            && !tags.contains(&"-quarantine")
        {
            problems.push(format!(
                "line {}: --test_tag_filters={value} leaves quarantined tests in",
                i + 1
            ));
        }
    }
    if !has_quarantine_config {
        problems.push("no `test:quarantine --test_tag_filters=quarantine...` config: quarantined tests would run nowhere".into());
    }
    problems
}

pub fn check_quarantine(ctx: &Context) {
    let bazelrc = format!("{}/.bazelrc", ctx.root);
    let mut failed = false;
    if let Ok(text) = fs::read_to_string(&bazelrc) {
        for p in bazelrc_problems(&text) {
            failed = true;
            ctx.emit_fail(
                GROUP,
                ".bazelrc",
                &p,
                "every exclude-only --test_tag_filters holds -quarantine; test:quarantine selects quarantine",
                "a filter value replaces the default, so one without -quarantine lets quarantined tests block merges again",
                "add -quarantine to that value (and keep test:quarantine), as .bazelrc's quarantine comment says",
            );
        }
    }
    let mut files = ctx.files.discover(&ctx.root, "BUILD");
    files.extend(ctx.files.discover(&ctx.root, "BUILD.bazel"));
    files.sort();
    let mut quarantined: Vec<String> = Vec::new();
    for path in &files {
        let rel = ctx.rel(path);
        if NOT_BUILT.iter().any(|p| rel.starts_with(p)) {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        if !text.contains("\"quarantine\"") {
            continue;
        }
        let pkg = rel.rsplit_once('/').map_or("", |(d, _)| d);
        for t in tagged(pkg, &text) {
            let at = format!("{rel}:{}", t.line);
            let label = t.label.clone().unwrap_or_else(|| at.clone());
            quarantined.push(label.clone());
            if !t.cites_issue {
                failed = true;
                ctx.emit_fail(
                    GROUP,
                    &at,
                    &format!("{label} is quarantined with no tracking issue"),
                    "a comment naming its issue (#N) on the tag's line or the line above",
                    "a quarantine nobody tracks becomes a test nobody runs",
                    "cite the test's \"Flaky test:\" issue, e.g. tags = [\"quarantine\"],  # #1234",
                );
            }
            if let Some(why) = never_reason(pkg, &label) {
                failed = true;
                ctx.emit_fail(
                    GROUP,
                    &at,
                    &format!("{label} is quarantined, and {why}"),
                    "no quarantine for a test that guards signing, notarizing, release packaging, security or migration safety",
                    "those tests are fixed, never left to flake (docs/engineering/flaky-tests.md)",
                    "remove the tag and fix the test, or delete it",
                );
            }
            if t.e2e {
                failed = true;
                ctx.emit_fail(
                    GROUP,
                    &at,
                    &format!("{label} is tagged both e2e and quarantine"),
                    "an e2e suite quarantines one spec, not the whole target",
                    "--config=quarantine leaves e2e targets out, so this one would run nowhere",
                    "remove the tag and quarantine the spec (@quarantine; docs/engineering/flaky-tests.md)",
                );
            }
        }
    }
    if !failed {
        let found = if quarantined.is_empty() {
            "no test quarantined".to_string()
        } else {
            format!(
                "{} quarantined: {}",
                quarantined.len(),
                quarantined.join(", ")
            )
        };
        ctx.emit_ok(
            GROUP,
            "BUILD files",
            &found,
            "each names its issue; none guards a release; no e2e suite",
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
            "conformance-quarantine-{}-{}",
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
        check_quarantine(&ctx);
        let out = (
            ctx.ok_count.get(),
            ctx.fail_count.get(),
            ctx.rows.get(GROUP),
        );
        let _ = fs::remove_dir_all(&dir);
        out
    }

    fn rule(name: &str, tags: &str) -> String {
        format!("sh_test(\n    name = \"{name}\",\n    srcs = [\"t.sh\"],\n{tags}\n)\n")
    }

    #[test]
    fn a_quarantined_test_that_cites_its_issue_passes() {
        let one_line = rule(
            "a_test",
            "    tags = [\"quarantine\"],  # #6912 flakes under load",
        );
        let above = rule(
            "b_test",
            "    tags = [\n        \"exclusive\",\n        # Flaky: #6913\n        \"quarantine\",\n    ],",
        );
        let (ok, fail, rows) = run(&[("apps/x/BUILD", &one_line), ("apps/y/BUILD.bazel", &above)]);
        assert_eq!((ok, fail), (1, 0), "{rows}");
        assert!(
            rows.contains("2 quarantined: //apps/x:a_test, //apps/y:b_test"),
            "{rows}"
        );
    }

    #[test]
    fn a_quarantine_without_an_issue_fails() {
        let b = rule("a_test", "    tags = [\"quarantine\"],  # flaky, see chat");
        let (ok, fail, rows) = run(&[("apps/x/BUILD", &b)]);
        assert_eq!((ok, fail), (0, 1), "{rows}");
        assert!(rows.contains("apps/x/BUILD:4"), "{rows}");
        assert!(
            rows.contains("//apps/x:a_test is quarantined with no tracking issue"),
            "{rows}"
        );
    }

    #[test]
    fn tests_that_guard_a_release_are_never_quarantined() {
        let tag = "    tags = [\"quarantine\"],  # #1";
        for (path, name) in [
            ("tools/secret-scan/BUILD", "scan_test"),
            ("tools/release/sub/BUILD", "x_test"),
            ("apps/desktop/a/macos/BUILD", "codesign_test"),
            ("apps/b/BUILD", "release_notes_test"),
            ("tools/ci/BUILD", "migration_safety_test"),
            ("apps/c/BUILD", "notarize_check"),
            ("apps/d/BUILD", "Security_test"),
        ] {
            let (ok, fail, rows) = run(&[(path, &rule(name, tag))]);
            assert_eq!((ok, fail), (0, 1), "{path} {name}: {rows}");
            assert!(rows.contains("is quarantined, and its"), "{rows}");
        }
        // Whole words only: "design" is not "sign", "secretary" not "secret".
        for name in [
            "design_system_test",
            "secretary_test",
            "released_artifacts_test_x",
        ] {
            let (ok, fail, rows) = run(&[("apps/e/BUILD", &rule(name, tag))]);
            assert_eq!((ok, fail), (1, 0), "{name}: {rows}");
        }
    }

    #[test]
    fn an_e2e_suite_is_not_quarantined_as_a_whole() {
        let b = rule(
            "e2e",
            "    tags = [\n        \"e2e\",\n        \"quarantine\",  # #5\n    ],",
        );
        let (ok, fail, rows) = run(&[("apps/suites/s/BUILD", &b)]);
        assert_eq!((ok, fail), (0, 1), "{rows}");
        assert!(rows.contains("tagged both e2e and quarantine"), "{rows}");
    }

    #[test]
    fn only_the_exact_tag_in_code_counts() {
        let near = rule("a_test", "    tags = [\"no-quarantine\", \"quarantined\"],");
        let comment = "# tags = [\"quarantine\"] would quarantine it\n".to_string()
            + &rule("b_test", "    tags = [\"exclusive\"],");
        let (ok, fail, rows) = run(&[
            ("apps/x/BUILD", &near),
            ("apps/y/BUILD", &comment),
            // Not built: docs and test data.
            (
                "docs/x/BUILD",
                &rule("c_test", "    tags = [\"quarantine\"],"),
            ),
        ]);
        assert_eq!((ok, fail), (1, 0), "{rows}");
        assert!(rows.contains("no test quarantined"), "{rows}");
    }

    #[test]
    fn every_exclude_only_filter_in_bazelrc_leaves_quarantine_out() {
        let good = "test --test_tag_filters=-e2e,-quarantine\ntest:e2e --test_tag_filters=e2e\n\
                    test:quarantine --test_tag_filters=quarantine,-e2e\n\
                    test:skip-go-module-cache --test_tag_filters=-e2e,-quarantine,-go-module-cache\n\
                    # test --test_tag_filters=-e2e  (a comment)\n";
        assert!(
            bazelrc_problems(good).is_empty(),
            "{:?}",
            bazelrc_problems(good)
        );
        let forgot = good.replace("-e2e,-quarantine,-go-module-cache", "-e2e,-go-module-cache");
        let p = bazelrc_problems(&forgot);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].starts_with("line 4: --test_tag_filters=-e2e,-go-module-cache"),
            "{p:?}"
        );
        let no_config = good.replace("test:quarantine --test_tag_filters=quarantine,-e2e\n", "");
        assert_eq!(bazelrc_problems(&no_config).len(), 1);
        // The repo's own .bazelrc, through the whole check.
        let (ok, fail, rows) = run(&[(".bazelrc", &forgot)]);
        assert_eq!((ok, fail), (0, 1), "{rows}");
    }

    #[test]
    fn labels_come_from_the_enclosing_rule() {
        let text = "load(\"//x:defs.bzl\", \"t\")\n\nsh_test(\n    name = \"first\",\n)\n\nsh_test(\n    srcs = [\"a\"],\n    name = \"second\",\n    tags = [\"quarantine\"],  # #9\n)\n";
        let got = tagged("pkg/sub", text);
        assert_eq!(
            got,
            vec![Tagged {
                line: 10,
                label: Some("//pkg/sub:second".into()),
                cites_issue: true,
                e2e: false,
            }]
        );
        assert_eq!(
            never_reason("tools/release-scope", "//tools/release-scope:x"),
            Some("its package is under tools/release-scope".into())
        );
    }
}
