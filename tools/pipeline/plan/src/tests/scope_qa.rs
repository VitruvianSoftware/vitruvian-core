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

//! QA cases for scope_widening (stale-map widening scope): the fail-safes
//! the change claims, and the holes QA found (board, ci-planner-scope-widening).

use super::*;

/// A Courier entry behind a Wand BUILD bump, as plan_queue_entry_reaching
/// sets it up, with `prepare` run on the checkout before planning; returns
/// the files planned and the log line.
fn plan_wand_bump_with(tag: &str, prepare: impl Fn(&Path, &str, &str)) -> (Vec<String>, String) {
    let (d, map_commit, base, head) =
        queue_git_repo(tag, &[], &[("apps/wand/BUILD", &wand_version_bump())]);
    let root = d.to_str().unwrap().to_string();
    let map_path = d.join("rdeps-map.json");
    fs::write(
        &map_path,
        format!(r#"{{"schema":1,"commit":"{map_commit}"}}"#),
    )
    .unwrap();
    let ctx = Ctx::background();
    let diff = DiffOptions {
        repo_root: root.clone(),
        base: base.clone(),
        head: head.clone(),
        event: "merge_group".to_string(),
        ..Default::default()
    };
    let (own, own_base) = match git::extract_changed_files(&ctx, &diff) {
        (Ok(f), rev) => (f, rev),
        (Err(e), _) => panic!("diff: {e}"),
    };
    prepare(&d, &base, &head);
    // A query that says nothing in apps/wand reaches the change: only a
    // fail-safe can keep apps/wand/BUILD.
    let (files, _, _, why) = crate::cli::plan_against_older_map(
        &ctx,
        &Mock::reaching(&[]),
        &diff,
        map_path.to_str().unwrap(),
        9,
        own,
        own_base,
    );
    (files, why)
}

fn git_in(d: &Path, args: &[&str]) {
    let mut c = Cmd::new("git", args);
    c.dir = d.to_str().unwrap().to_string();
    let (r, out) = exec::run(&c, &Ctx::background());
    assert!(
        r.is_ok(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn qa_the_control_case_drops_the_bump() {
    // Same setup, clean tree at the head: the bump is left out. Without this
    // the fail-safe cases below would prove nothing.
    let (files, why) = plan_wand_bump_with("qa-scope-control", |_, _, _| {});
    assert_eq!(files, v(&["apps/courier/Inbox.swift"]), "{why}");
}

#[test]
fn qa_a_working_tree_not_at_the_head_keeps_the_widening() {
    let (files, why) = plan_wand_bump_with("qa-scope-nothead", |d, base, _| {
        git_in(d, &["checkout", "--quiet", "--detach", base]);
    });
    assert_eq!(
        files,
        v(&["apps/courier/Inbox.swift", "apps/wand/BUILD"]),
        "{why}"
    );
    assert!(why.contains("the working tree is not at the head"), "{why}");
}

#[test]
fn qa_a_dirty_working_tree_keeps_the_widening() {
    // At the head, but with an uncommitted BUILD edit: bazel query reads the
    // edit, not the head, so its answer is not about the graph being planned.
    let (files, why) = plan_wand_bump_with("qa-scope-dirty", |d, _, _| {
        write(
            d,
            "apps/wand/BUILD",
            &(wand_version_bump() + "# local edit\n"),
        );
    });
    assert_eq!(
        files,
        v(&["apps/courier/Inbox.swift", "apps/wand/BUILD"]),
        "a working tree with uncommitted BUILD edits must keep the widening: {why}"
    );
}

#[test]
fn qa_own_files_in_no_package_keep_the_widening() {
    let d = tmp("qa-scope-nopkg");
    write(&d, "apps/a/BUILD", "");
    let root = d.to_str().unwrap();
    let files = v(&["apps/a/BUILD"]);
    // Both own files resolve to no package: one in a directory with no BUILD
    // file up to the root, one at the root that is not a BUILD file.
    for own in [v(&["loose/dir/x.txt"]), v(&["notes.txt"])] {
        let s = scope_widening(&Mock::reaching(&[]), root, files.clone(), &files, &own);
        assert_eq!(s.files, files, "{own:?}: {}", s.note);
        assert!(s.note.contains("in no package"), "{}", s.note);
    }
}

#[test]
fn qa_a_scoped_toolchain_change_counts_its_users_as_the_change() {
    // The change bumps the Kotlin toolchain and touches apps/own. The engine
    // plans the toolchain's users (scoped_toolchain_packages) as changed, but
    // scope_widening asks only whether apps/a reaches apps/own. apps/a gained
    // an edge to a Kotlin user (apps/mobile/remote) since the map, so a test
    // reaching apps/a in the map now reaches a package this change affects
    // only through that new edge: apps/a must stay.
    let d = kotlin_repo("qa-scope-kotlin");
    write(&d, "apps/a/BUILD", "");
    write(&d, "apps/own/BUILD", "");
    let root = d.to_str().unwrap();
    let files = v(&["apps/a/BUILD"]);
    let own = v(&["apps/own/x.go", "tools/toolchains/kotlin/BUILD"]);
    let s = scope_widening(
        &Mock::reaching(&[("apps/a", "apps/mobile/remote")]),
        root,
        files.clone(),
        &files,
        &own,
    );
    assert_eq!(
        s.files, files,
        "a package reaching a scoped toolchain's user must stay: {}",
        s.note
    );
}
