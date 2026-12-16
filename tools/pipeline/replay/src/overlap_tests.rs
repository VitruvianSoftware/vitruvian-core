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
use crate::tests::{map, repo, v};

fn change(id: &str, files: &[&str], reach: Reach) -> Change {
    Change {
        id: id.to_string(),
        subject: format!("fix: {id}"),
        files: v(files),
        reach,
    }
}

fn targets(packages: &[&str], tests: &[&str], units: &[&str]) -> Reach {
    Reach::Targets {
        packages: v(packages),
        tests: v(tests),
        units: v(units),
    }
}

/// A change to one file that reaches the given packages.
fn touching(id: &str, file: &str, packages: &[&str]) -> Change {
    change(id, &[file], targets(packages, &[], &[]))
}

fn links(changes: &[Change]) -> Links {
    Links::new(&changes.iter().collect::<Vec<_>>())
}

#[test]
fn reach_is_the_planners_answer() {
    let d = repo("reach");
    let (root, m) = (d.to_str().unwrap(), map());
    assert_eq!(
        reach(root, &m, &v(&["suite/core/lib.rs"])),
        targets(
            &["//suite/core:all"],
            &[
                "//suite/android:android_test",
                "//suite/desktop:desktop_test"
            ],
            &["suite-android", "suite-macos"],
        )
    );
    assert_eq!(
        reach(root, &m, &v(&["suite/android/Main.kt"])),
        targets(
            &["//suite/android:all"],
            &["//suite/android:android_test"],
            &["suite-android"],
        )
    );
    assert_eq!(reach(root, &m, &v(&["docs/guide.md"])), Reach::Nothing);
    // No package owns it: nothing in Bazel sees the change.
    assert_eq!(reach(root, &m, &v(&["catalog/tools.json"])), Reach::Nothing);
    assert_eq!(
        reach(root, &m, &v(&["MODULE.bazel"])),
        Reach::Everything("root build/toolchain config changed: MODULE.bazel".to_string())
    );
}

#[test]
fn a_package_the_map_does_not_know_is_unplaced_not_guessed() {
    let d = repo("unplaced");
    std::fs::create_dir_all(d.join("suite/brand_new")).unwrap();
    std::fs::write(d.join("suite/brand_new/BUILD"), "").unwrap();
    let r = reach(d.to_str().unwrap(), &map(), &v(&["suite/brand_new/x.rs"]));
    assert!(matches!(r, Reach::Unplaced(_)), "{r:?}");
}

#[test]
fn two_changes_meet_through_a_test_that_depends_on_both() {
    let d = repo("meet");
    let (root, m) = (d.to_str().unwrap(), map());
    let at = |file: &str| change(file, &[file], reach(root, &m, &v(&[file])));
    // Different files and packages, but the core change reaches android's test.
    let l = links(&[at("suite/android/Main.kt"), at("suite/core/lib.rs")]);
    assert_eq!(
        l.get(0, 1),
        Shared {
            file: false,
            package: false,
            target: true,
            unit: true
        }
    );
    // Android and desktop reach different tests; both wake the unit declared
    // in the package above them.
    let l = links(&[at("suite/android/Main.kt"), at("suite/desktop/App.swift")]);
    assert_eq!(
        l.get(0, 1),
        Shared {
            file: false,
            package: false,
            target: false,
            unit: true
        }
    );
    assert!(!l.get(0, 1).linked(By::Reach));
}

#[test]
fn a_shared_test_links_by_reach_but_not_by_change() {
    let l = links(&[
        change("x", &["x/one"], targets(&["//x:all"], &["//z:z_test"], &[])),
        change("y", &["y/one"], targets(&["//y:all"], &["//z:z_test"], &[])),
        change("y2", &["y/two"], targets(&["//y:all"], &[], &[])),
    ]);
    assert!(l.get(0, 1).linked(By::Reach));
    assert!(!l.get(0, 1).linked(By::Change));
    // The same package links under both.
    assert_eq!(
        l.get(1, 2),
        Shared {
            file: false,
            package: true,
            target: true,
            unit: false
        }
    );
    assert!(l.get(1, 2).linked(By::Reach) && l.get(1, 2).linked(By::Change));
}

#[test]
fn the_same_file_links_two_changes_that_reach_no_target() {
    let l = links(&[
        change("a", &["catalog/tools.json"], Reach::Nothing),
        change("b", &["README.md", "catalog/tools.json"], Reach::Nothing),
        change("c", &["README.txt"], Reach::Nothing),
    ]);
    assert_eq!(
        l.get(0, 1),
        Shared {
            file: true,
            package: false,
            target: false,
            unit: false
        }
    );
    assert!(l.get(1, 0).linked(By::Reach) && l.get(1, 0).linked(By::Change));
    assert_eq!(l.get(0, 2), Shared::default());
}

#[test]
fn a_change_that_reaches_everything_meets_all_but_those_that_reach_nothing() {
    let l = links(&[
        change("all", &["MODULE.bazel"], Reach::Everything("root".into())),
        change("app", &["a/x.rs"], targets(&["//a:all"], &[], &["a-unit"])),
        change("lib", &["b/x.rs"], targets(&["//b:all"], &[], &[])),
        change("doc", &["docs/x.md"], Reach::Nothing),
        change("bzl", &[".bazelrc"], Reach::Everything("root".into())),
    ]);
    // Root configuration is in no package, so it is no shared package.
    let both = Shared {
        file: false,
        package: false,
        target: true,
        unit: true,
    };
    assert_eq!(l.get(0, 1), both);
    // No unit runs for the library, so no job is shared.
    assert_eq!(
        l.get(0, 2),
        Shared {
            file: false,
            package: false,
            target: true,
            unit: false
        }
    );
    assert!(l.get(0, 2).linked(By::Reach) && !l.get(0, 2).linked(By::Change));
    assert_eq!(l.get(0, 3), Shared::default());
    assert_eq!(l.get(0, 4), both);
}

#[test]
fn an_unplaced_change_is_left_out() {
    let l = links(&[
        touching("a", "a/x", &["//a:all"]),
        change("new", &["a/x"], Reach::Unplaced("live".into())),
        touching("b", "b/x", &["//b:all"]),
    ]);
    assert_eq!(l.len(), 2);
    assert_eq!(l.get(0, 1), Shared::default());
}

#[test]
fn pairs_counts_only_changes_close_enough_together() {
    // The first and last share a package, three merges apart.
    let l = links(&[
        touching("a1", "a/one", &["//a:all"]),
        touching("x", "x/x", &["//x:all"]),
        touching("y", "y/y", &["//y:all"]),
        touching("a2", "a/two", &["//a:all"]),
    ]);
    let none = |compared| Pairs {
        compared,
        ..Pairs::default()
    };
    assert_eq!(pairs(&l, Some(2)), none(3));
    assert_eq!(pairs(&l, Some(3)), none(5));
    let one = Pairs {
        compared: 6,
        file: 0,
        package: 1,
        target: 1,
        unit: 0,
        linked: 1,
    };
    assert_eq!(pairs(&l, Some(4)), one);
    assert_eq!(pairs(&l, None), one);
    assert_eq!(pairs(&l, Some(99)), one);
}

#[test]
fn groups_join_changes_linked_through_another() {
    // a and b share a file, b and c a package; a and c share nothing.
    let l = links(&[
        change("a", &["shared.json"], Reach::Nothing),
        change(
            "b",
            &["shared.json", "c/x"],
            targets(&["//c:all"], &[], &[]),
        ),
        touching("c", "c/y", &["//c:all"]),
        touching("d", "d/x", &["//d:all"]),
    ]);
    for by in [By::Reach, By::Change] {
        assert_eq!(groups(&l, &[0, 1, 2, 3], by), vec![3, 1]);
        // Without b in the queue, a and c are apart.
        assert_eq!(groups(&l, &[0, 2, 3], by), vec![1, 1, 1]);
        assert_eq!(groups(&l, &[3, 1], by), vec![1, 1]);
    }
}

/// Four changes to four packages that one test depends on.
fn under_one_test() -> Vec<Change> {
    (0..4)
        .map(|i| {
            change(
                &format!("c{i}"),
                &[&format!("p{i}/x")],
                targets(&[&format!("//p{i}:all")], &["//z:z_test"], &[]),
            )
        })
        .collect()
}

#[test]
fn groups_by_change_ignore_a_test_that_depends_on_both() {
    let l = links(&under_one_test());
    assert_eq!(groups(&l, &[0, 1, 2, 3], By::Reach), vec![4]);
    assert_eq!(groups(&l, &[0, 1, 2, 3], By::Change), vec![1, 1, 1, 1]);
}

#[test]
fn spread_looks_at_every_run_of_that_many_in_a_row() {
    let l = links(&[
        touching("a1", "a/1", &["//a:all"]),
        touching("a2", "a/2", &["//a:all"]),
        touching("b1", "b/1", &["//b:all"]),
        touching("b2", "b/2", &["//b:all"]),
    ]);
    // Runs of two: (a1 a2) one group, (a2 b1) two groups, (b1 b2) one group.
    assert_eq!(
        spread(&l, 2, By::Reach),
        Some(Spread {
            sets: 3,
            groups_median: 1,
            largest_median: 2,
            largest_p90: 2,
        })
    );
    assert_eq!(
        spread(&l, 4, By::Reach),
        Some(Spread {
            sets: 1,
            groups_median: 2,
            largest_median: 2,
            largest_p90: 2,
        })
    );
    assert_eq!(spread(&l, 5, By::Reach), None);
    assert_eq!(spread(&l, 0, By::Reach), None);

    let l = links(&under_one_test());
    assert_eq!(
        spread(&l, 3, By::Reach),
        Some(Spread {
            sets: 2,
            groups_median: 1,
            largest_median: 3,
            largest_p90: 3,
        })
    );
    assert_eq!(
        spread(&l, 3, By::Change),
        Some(Spread {
            sets: 2,
            groups_median: 3,
            largest_median: 1,
            largest_p90: 1,
        })
    );
}

#[test]
fn rank_is_the_nearest_rank() {
    assert_eq!(rank(&mut [5, 1, 3], 0.5), 3);
    assert_eq!(rank(&mut [4, 1, 3, 2], 0.5), 2);
    assert_eq!(rank(&mut [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 0.9), 9);
    assert_eq!(rank(&mut [7], 0.9), 7);
}

#[test]
fn pr_number_reads_what_github_appends() {
    assert_eq!(pr_number("fix(x): y (#123)"), Some(123));
    assert_eq!(pr_number("fix(x): y (#123)\n"), Some(123));
    assert_eq!(pr_number("fix: follow up to (#12) again (#345)"), Some(345));
    assert_eq!(pr_number("fix: mentions (#12) in the middle"), None);
    assert_eq!(pr_number("fix: no number"), None);
    assert_eq!(pr_number("fix: (#abc)"), None);
}

#[test]
fn branches_say_who_opened_each_pull_request() {
    let k = parse_branches(
        "12\tclaude/fix-x\n13\tcatalog/bump-speaker\n14\trenovate/helm\n\nnot a row\nx\ty\n",
    );
    assert_eq!(k.len(), 3);
    assert_eq!(k[&12], Author::People);
    assert_eq!(k[&13], Author::Bookkeeping);
    assert_eq!(k[&14], Author::Dependencies);
}

#[test]
fn queue_lengths_are_numbers_of_two_or_more() {
    assert_eq!(parse_queued("3,10, 30"), Some(vec![3, 10, 30]));
    assert_eq!(parse_queued("2"), Some(vec![2]));
    assert_eq!(parse_queued("3,1"), None);
    assert_eq!(parse_queued("3,x"), None);
    assert_eq!(parse_queued("3,,4"), None);
    assert_eq!(parse_queued(""), None);
}

#[test]
fn most_shared_counts_a_change_once_and_drops_what_only_one_has() {
    let c = [
        change("a", &["hot.json", "hot.json", "a"], Reach::Nothing),
        change("b", &["hot.json", "warm"], Reach::Nothing),
        change("c", &["warm", "hot.json"], Reach::Nothing),
        change("d", &["also"], Reach::Nothing),
        change("e", &["also"], Reach::Nothing),
    ];
    let refs: Vec<&Change> = c.iter().collect();
    let files = |c: &Change| c.files.clone();
    assert_eq!(
        most_shared(&refs, files, 10),
        vec![
            ("hot.json".to_string(), 3),
            ("also".to_string(), 2),
            ("warm".to_string(), 2)
        ]
    );
    assert_eq!(
        most_shared(&refs, files, 1),
        vec![("hot.json".to_string(), 3)]
    );
}

#[test]
fn a_reason_is_cut_to_its_area() {
    assert_eq!(
        reason_kind("core toolchain directory changed: tools/git/src/push.rs"),
        "core toolchain directory changed: tools/git"
    );
    assert_eq!(
        reason_kind("core toolchain directory changed: tools/BUILD"),
        "core toolchain directory changed: tools/BUILD"
    );
    assert_eq!(
        reason_kind("root build/toolchain config changed: MODULE.bazel"),
        "root build/toolchain config changed: MODULE.bazel"
    );
    assert_eq!(reason_kind("no colon here"), "no colon here");
}

#[test]
fn numbers_read_easily() {
    assert_eq!(count(0), "0");
    assert_eq!(count(999), "999");
    assert_eq!(count(1000), "1,000");
    assert_eq!(count(432915), "432,915");
    assert_eq!(count(1234567), "1,234,567");
    assert_eq!(share(1, 3), "33.3%");
    assert_eq!(share(0, 0), "-");
}

fn sample() -> Vec<Change> {
    let named = |n: u64, file: &str, reach: Reach| Change {
        id: format!("c{n}"),
        subject: format!("fix: change {n} (#{n})"),
        files: v(&[file]),
        reach,
    };
    let everything =
        |file: &str| Reach::Everything(format!("core toolchain directory changed: {file}"));
    vec![
        named(1, "x/one", targets(&["//x:all"], &["//z:z_test"], &[])),
        named(2, "y/one", targets(&["//y:all"], &["//z:z_test"], &[])),
        named(3, "a/one", targets(&["//a:all"], &[], &["a-unit"])),
        named(4, "catalog/tools.json", Reach::Nothing),
        named(5, "a/two", targets(&["//a:all"], &[], &["a-unit"])),
        named(6, "catalog/tools.json", Reach::Nothing),
        named(7, "b/x", Reach::Unplaced("live".into())),
        named(8, "tools/git/x.rs", everything("tools/git/x.rs")),
        named(9, "tools/git/y.rs", everything("tools/git/y.rs")),
    ]
}

fn report_of(changes: &[Change], kinds: Option<&HashMap<u64, Author>>, queued: &[usize]) -> String {
    report(&Input {
        changes,
        kinds,
        queued,
        from: "2026-12-01",
        to: "2026-12-02",
        map_commit: "abc1234",
    })
}

#[test]
fn the_report_counts_reach_pairs_and_what_is_shared() {
    let r = report_of(&sample(), None, &[2, 50]);
    assert!(
        r.starts_with("# Pull request overlap: 9 merges to main, 2026-12-01 to 2026-12-02\n"),
        "{r}"
    );
    for want in [
        "dependency map for abc1234",
        "## All: 9 pull requests",
        "| Some Bazel targets | 4 | 44.4% |",
        "| No Bazel target (documentation, files no package owns) | 2 | 22.2% |",
        "| Every target (root or toolchain configuration) | 2 | 22.2% |",
        "(left out below) | 1 | 11.1% |",
        // Eight placed changes, 28 pairs. One pair shares a file (4-6) and
        // one a package (3-5). Eleven share a target: 3-5, 1-2 through a
        // test, each of 8 and 9 with 1, 2, 3 and 5, and 8-9. Six share a
        // unit: 3-5, 8 and 9 with each of them, and 8-9.
        "| at any time in the period | 28 | 3.6% | 3.6% | 39.3% | 42.9% | 21.4% |",
        // Of the seven pairs next to each other, 1-2 share a test and 8-9
        // everything.
        "| in the same 2 merges in a row | 7 | 0.0% | 0.0% | 28.6% | 28.6% | 14.3% |",
        "| `catalog/tools.json` | 2 | 22.2% |",
        "| `//z:z_test` | 2 | 22.2% |",
        "| `a-unit` | 2 | 22.2% |",
        "| `core toolchain directory changed: tools/git` | 2 | 22.2% |",
    ] {
        assert!(r.contains(want), "missing {want:?} in:\n{r}");
    }
    // A queue longer than the period is not reported.
    assert!(!r.contains("same 50 merges"), "{r}");
    assert!(!r.contains("| 50 |"), "{r}");
    assert!(!r.contains("People and agents only"), "{r}");
}

#[test]
fn the_report_gives_the_groups_under_both_rules() {
    let r = report_of(&under_one_test(), None, &[4]);
    let (_, rest) = r.split_once("as the planner sees reach").expect(&r);
    let (by_reach, by_change) = rest.split_once("Linked only by").expect(&r);
    // One test depends on all four: one group by reach, four by change.
    assert!(by_reach.contains("| 4 | 1 | 4 | 4 |"), "{by_reach}");
    assert!(by_change.contains("| 4 | 4 | 1 | 1 |"), "{by_change}");
}

#[test]
fn the_report_sets_people_apart_when_branches_are_given() {
    let kinds = parse_branches(
        "3\tclaude/a\n4\tcatalog/bump-a\n5\tagent/wren/b\n6\tcatalog/bump-b\n7\tclaude/new\n8\trenovate/x\n9\trelease-please--branches--main\n1\timage-updates/buzz\n",
    );
    let r = report_of(&sample(), Some(&kinds), &[2]);
    for want in [
        "| people and agents | 3 | 33.3% |",
        "| bookkeeping | 4 | 44.4% |",
        "| dependency bots | 1 | 11.1% |",
        "| branch name not given | 1 | 11.1% |",
    ] {
        assert!(r.contains(want), "missing {want:?} in:\n{r}");
    }
    let people = r
        .split("## People and agents only: 3 pull requests")
        .nth(1)
        .expect(&r);
    // 3 and 5 are the two placed ones, and they change the same package.
    assert!(
        people.contains(
            "| at any time in the period | 1 | 0.0% | 100.0% | 100.0% | 100.0% | 100.0% |"
        ),
        "{people}"
    );
    assert!(
        people.contains("(left out below) | 1 | 33.3% |"),
        "{people}"
    );
    assert!(!people.contains("catalog/tools.json"), "{people}");
}

#[test]
fn a_section_with_one_placed_change_stops_at_its_reach() {
    let r = report_of(&[touching("only", "a/x", &["//a:all"])], None, &[3]);
    assert!(r.contains("## All: 1 pull request\n"), "{r}");
    assert!(!r.contains("How often two overlap"), "{r}");
}
