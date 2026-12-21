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

use super::*;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn v(s: &[&str]) -> Vec<String> {
    s.iter().map(|x| x.to_string()).collect()
}

const SUITE_BUILD: &str = r#"
pipeline_unit(
    name = "suite-macos",
    runner = "xcode-27",
    test_targets = ["//suite/desktop:desktop_test"],
)

pipeline_unit(
    name = "suite-android",
    test_targets = ["//suite/android:android_test"],
)
"#;

pub(crate) fn repo(tag: &str) -> PathBuf {
    let base = std::env::var("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let d = base.join(format!("replay-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    let w = |rel: &str, c: &str| {
        let p: &Path = &d.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, c).unwrap();
    };
    w("suite/BUILD", SUITE_BUILD);
    for pkg in ["suite/android", "suite/core", "suite/desktop"] {
        w(&format!("{pkg}/BUILD"), "");
    }
    d
}

pub(crate) fn map() -> RdepsMap {
    let mut tests = BTreeMap::new();
    tests.insert(
        "suite/android".to_string(),
        v(&["//suite/android:android_test"]),
    );
    tests.insert(
        "suite/core".to_string(),
        v(&[
            "//suite/android:android_test",
            "//suite/desktop:desktop_test",
        ]),
    );
    tests.insert(
        "suite/desktop".to_string(),
        v(&["//suite/desktop:desktop_test"]),
    );
    let mut up = BTreeMap::new();
    up.insert(
        "suite-macos".to_string(),
        v(&["suite/core", "suite/desktop"]),
    );
    RdepsMap {
        schema: plan::RDEPS_MAP_SCHEMA,
        commit: "abc".into(),
        packages: Some(v(&[
            "suite",
            "suite/android",
            "suite/core",
            "suite/desktop",
        ])),
        tests: Some(tests),
        unit_packages: Some(up),
        files: None,
        unit_files: None,
        go_deps_reach: None,
    }
}

#[test]
fn an_android_only_change_wakes_the_mac_unit_only_under_the_old_rule() {
    let d = repo("android");
    let o = replay_one(d.to_str().unwrap(), &map(), v(&["suite/android/Main.kt"]));
    assert_eq!(
        o,
        Outcome::Planned {
            old: v(&["suite-macos"]),
            new: vec![],
            reached: BTreeMap::new(),
        }
    );
}

#[test]
fn shared_code_wakes_the_mac_unit_under_both_rules() {
    let d = repo("core");
    let o = replay_one(d.to_str().unwrap(), &map(), v(&["suite/core/lib.rs"]));
    assert_eq!(
        o,
        Outcome::Planned {
            old: v(&["suite-macos"]),
            new: v(&["suite-macos"]),
            reached: BTreeMap::new(),
        }
    );
}

#[test]
fn a_package_the_mac_units_targets_reach_outside_its_own_wakes_it_only_under_the_new_rule() {
    // The Mac app links a library outside suite/. Its own tests are manual, so
    // the map's tests name none of them for shared/kit and the old rule (an
    // affected test under suite/) sleeps through the change. The new rule
    // follows what the unit's targets reach, and the outcome says which
    // package that was.
    let d = repo("kit");
    fs::create_dir_all(d.join("shared/kit")).unwrap();
    fs::write(d.join("shared/kit/BUILD"), "").unwrap();
    let mut m = map();
    m.packages.as_mut().unwrap().push("shared/kit".to_string());
    m.tests
        .as_mut()
        .unwrap()
        .insert("shared/kit".to_string(), v(&["//shared/kit:kit_test"]));
    m.unit_packages
        .as_mut()
        .unwrap()
        .get_mut("suite-macos")
        .unwrap()
        .push("shared/kit".to_string());
    let o = replay_one(d.to_str().unwrap(), &m, v(&["shared/kit/Kit.swift"]));
    assert_eq!(
        o,
        Outcome::Planned {
            old: vec![],
            new: v(&["suite-macos"]),
            reached: BTreeMap::from([("suite-macos".to_string(), v(&["shared/kit"]))]),
        }
    );
}

#[test]
fn a_package_the_map_does_not_know_is_skipped_not_guessed() {
    let d = repo("unknown");
    fs::create_dir_all(d.join("suite/brand_new")).unwrap();
    fs::write(d.join("suite/brand_new/BUILD"), "").unwrap();
    let o = replay_one(d.to_str().unwrap(), &map(), v(&["suite/brand_new/x.rs"]));
    assert!(matches!(o, Outcome::Skipped(_)), "{o:?}");
}

#[test]
fn a_global_change_is_skipped() {
    let d = repo("global");
    let o = replay_one(d.to_str().unwrap(), &map(), v(&["MODULE.bazel"]));
    assert!(matches!(o, Outcome::Skipped(_)), "{o:?}");
}

fn planned(old: &[&str], new: &[&str], reached: &[(&str, &[&str])]) -> Outcome {
    Outcome::Planned {
        old: v(old),
        new: v(new),
        reached: reached.iter().map(|(u, p)| (u.to_string(), v(p))).collect(),
    }
}

#[test]
fn tally_counts_each_rule() {
    let r = vec![
        ("a".to_string(), planned(&["x", "y"], &["x"], &[])),
        ("b".to_string(), planned(&["x"], &["x"], &[])),
        ("c".to_string(), Outcome::Skipped("live".into())),
    ];
    let t = tally(&r);
    assert_eq!((t.planned, t.skipped), (2, 1));
    assert_eq!(t.per_unit["x"], (2, 2));
    assert_eq!(t.per_unit["y"], (1, 0));
    // "y" in commit a: only the old rule woke it.
    assert_eq!(t.old_only, 1);
    assert!(t.new_only.is_empty());
    let out = render(&t);
    assert!(out.contains("the new rule did not 1 time(s)"), "{out}");
    assert!(!out.contains("WARNING"), "{out}");
    assert!(!out.contains("reaches"), "{out}");
}

#[test]
fn a_wake_only_the_new_rule_makes_is_reported_with_the_package_reached() {
    // Expected, not a fault: the unit's targets reach a changed package the
    // old rule did not follow. The report names it and does not warn.
    let r = vec![
        (
            "c1".to_string(),
            planned(&[], &["code-macos"], &[("code-macos", &["packages/sdk"])]),
        ),
        (
            "c2".to_string(),
            planned(
                &["tools-macos"],
                &["code-macos", "tools-macos"],
                &[("code-macos", &["", "packages/sdk"])],
            ),
        ),
    ];
    let t = tally(&r);
    assert_eq!(
        t.new_only,
        vec![
            NewOnly {
                commit: "c1".into(),
                unit: "code-macos".into(),
                reached: v(&["packages/sdk"]),
            },
            NewOnly {
                commit: "c2".into(),
                unit: "code-macos".into(),
                reached: v(&["", "packages/sdk"]),
            },
        ]
    );
    assert_eq!(t.old_only, 0);
    let out = render(&t);
    assert!(!out.contains("WARNING"), "{out}");
    assert!(!out.contains("the new rule did not"), "{out}");
    assert!(out.contains("the old rule did not 2 time(s)"), "{out}");
    // Per unit and package, most commits first; a commit that changed two
    // reached packages counts under both.
    let sdk = format!("{:<34}{:>8}  packages/sdk\n", "code-macos", 2);
    let root = format!("{:<34}{:>8}  (the root package)\n", "code-macos", 1);
    assert!(out.contains(&format!("{sdk}{root}")), "{out}");
    assert!(
        out.contains("  c1: code-macos reaches packages/sdk\n"),
        "{out}"
    );
    assert!(
        out.contains("  c2: code-macos reaches (the root package), packages/sdk\n"),
        "{out}"
    );
}

#[test]
fn a_wake_only_the_new_rule_makes_with_nothing_reached_is_a_warning() {
    // The new rule wakes a Mac unit for its own packages (the old rule does
    // too) or for a package its targets reach. A wake that is neither is a
    // planner bug, and the only case the report warns about.
    let r = vec![
        (
            "c1".to_string(),
            planned(&[], &["u"], &[("u", &["packages/sdk"])]),
        ),
        ("c2".to_string(), planned(&[], &["u"], &[("u", &[])])),
        // Nothing recorded for the unit at all reads the same way.
        ("c3".to_string(), planned(&[], &["w"], &[])),
    ];
    let out = render(&tally(&r));
    let warning = &out[out.find("WARNING").expect("a warning")..];
    assert!(warning.contains("a bug to look at"), "{out}");
    assert!(warning.contains("  c2: u\n"), "{out}");
    assert!(warning.contains("  c3: w\n"), "{out}");
    assert!(!warning.contains("c1"), "{out}");
    assert!(out.contains("the old rule did not 1 time(s)"), "{out}");
}

#[test]
fn parse_files_drops_blank_lines() {
    assert_eq!(parse_files("a/b\n\n c \n"), v(&["a/b", "c"]));
}

#[test]
fn per_file_map_without_its_fields_keeps_only_the_mac_reach() {
    let mut up = std::collections::BTreeMap::new();
    up.insert("mac-unit".to_string(), v(&["a"]));
    up.insert("linux-unit".to_string(), v(&["b"]));
    let mut uf = std::collections::BTreeMap::new();
    uf.insert("mac-unit".to_string(), v(&["a/f.swift"]));
    let m = RdepsMap {
        schema: plan::RDEPS_MAP_SCHEMA,
        commit: "abc".into(),
        packages: Some(v(&["a", "b"])),
        tests: Some(Default::default()),
        unit_packages: Some(up),
        files: Some(v(&["a/f.swift"])),
        unit_files: Some(uf),
        go_deps_reach: None,
    };
    let mac: std::collections::BTreeSet<String> = ["mac-unit".to_string()].into_iter().collect();
    let o = per_file::without_per_file(&m, &mac);
    assert_eq!(o.files, None);
    assert_eq!(o.unit_files, None);
    assert_eq!(
        o.unit_packages.unwrap().keys().cloned().collect::<Vec<_>>(),
        v(&["mac-unit"])
    );
}

#[test]
fn per_file_tally_counts_both_rules_and_lists_new_only_wakes() {
    use per_file::Outcome::*;
    let mac: std::collections::BTreeSet<String> = ["m".to_string()].into_iter().collect();
    let results = vec![
        (
            "c1".to_string(),
            Planned {
                old: v(&["m", "x"]),
                new: v(&["x"]),
            },
        ),
        (
            "c2".to_string(),
            Planned {
                old: v(&["x"]),
                new: v(&[]),
            },
        ),
        (
            "c3".to_string(),
            Planned {
                old: v(&[]),
                new: v(&["y"]),
            },
        ),
        ("c4".to_string(), Skipped("touches everything".into())),
    ];
    let t = per_file::tally(&results, &mac);
    assert_eq!((t.planned, t.skipped), (3, 1));
    assert_eq!((t.old_wakes, t.new_wakes), (3, 2));
    assert_eq!((t.old_mac, t.new_mac), (1, 0));
    assert_eq!((t.old_none, t.new_none), (1, 1));
    assert_eq!(t.only_new, vec![("c3".to_string(), "y".to_string())]);
    assert!(per_file::render(&t).contains("c3 y"));
}
