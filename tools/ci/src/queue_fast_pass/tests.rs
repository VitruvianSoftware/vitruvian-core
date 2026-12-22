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

//! Black-box tests for //tools/ci:queue_fast_pass (#2841, #3418). A real git
//! repository supplies the tree hash and a fake `gh` plays GitHub, answering
//! from JSON files the test writes. Runs the REAL binary, with jq from the
//! Bazel toolchain on PATH as the runner has it. The point of most cases is
//! that doubt is always a miss. Ported case for case from the former
//! queue-fast-pass_test.sh.

use ci_testkit::{
    bin, git, names_job, read, verdict_fail_open, workflow_job_text, workflow_jobs, write,
    write_exe, Output, Run, TempDir,
};
use std::path::{Path, PathBuf};

/// `gh api <path>` prints $GH_STUB_DIR/<path with / ? & = turned into _>, or
/// fails when that file is absent. Every path asked for goes to `calls`.
const FAKE_GH: &str = r#"#!/usr/bin/env bash
[ "$1" = api ] || exit 64
echo "$2" >>"$GH_STUB_DIR/calls"
f="$GH_STUB_DIR/$(printf '%s' "$2" | tr '/?&=' '____')"
[ -f "$f" ] || exit 1
cat "$f"
"#;

fn key(path: &str) -> String {
    path.chars()
        .map(|c| if "/?&=".contains(c) { '_' } else { c })
        .collect()
}

/// The directory holding jq from the Bazel toolchain (JQ_BIN is an execpath:
/// external/<repo>/jq, which sits at ../<repo>/jq from the runfiles root).
fn jq_dir() -> PathBuf {
    let jq = std::env::var("JQ_BIN").expect("JQ_BIN (the BUILD file passes the jq toolchain)");
    let jq = match jq.strip_prefix("external/") {
        Some(rest) => format!("../{rest}"),
        None => jq,
    };
    let jq = std::fs::canonicalize(&jq).unwrap_or_else(|e| panic!("jq at {jq}: {e}"));
    jq.parent().unwrap().to_path_buf()
}

struct Gh {
    _dir: TempDir,
    repo: PathBuf,
    bin: PathBuf,
    api: PathBuf,
}

impl Gh {
    /// A repo with one commit (`f` = one) and an empty fake GitHub.
    fn new() -> Gh {
        let dir = TempDir::new();
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "."]);
        write(repo.join("f"), "one\n");
        git(&repo, &["add", "f"]);
        git(&repo, &["commit", "-q", "-m", "c1"]);
        let bin = dir.join("bin");
        write_exe(bin.join("gh"), FAKE_GH);
        let api = dir.join("api");
        std::fs::create_dir_all(&api).unwrap();
        Gh {
            repo,
            bin,
            api,
            _dir: dir,
        }
    }

    /// A second commit (`f` = two), as the shell suite made before its
    /// "different tree" and `queued` cases.
    fn second_commit(&self) {
        write(self.repo.join("f"), "two\n");
        git(&self.repo, &["commit", "-q", "-am", "c2"]);
    }

    fn tree(&self) -> String {
        git(&self.repo, &["rev-parse", "HEAD^{tree}"])
    }

    fn marker(&self) -> String {
        format!("passed-presubmit-{}", self.tree())
    }

    fn reply(&self, path: &str, body: &str) {
        write(self.api.join(key(path)), body);
    }

    fn calls(&self) -> String {
        read(self.api.join("calls"))
    }

    fn artifacts(&self, body: &str) {
        let path = format!(
            "repos/o/r/actions/artifacts?name={}&per_page=30",
            self.marker()
        );
        self.reply(&path, body);
    }

    fn run_json(&self, id: u64, body: &str) {
        self.reply(&format!("repos/o/r/actions/runs/{id}"), body);
    }

    fn artifact(&self, id: u64, run: u64, head_repo_id: u64, expired: bool) -> String {
        format!(
            r#"{{"name":"{}","expired":{},"created_at":"2026-10-09T0{}:00:00Z","workflow_run":{{"id":{},"repository_id":7,"head_repository_id":{}}}}}"#,
            self.marker(),
            expired,
            id,
            run,
            head_repo_id
        )
    }

    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        self.run_in(&self.repo, args, env)
    }

    fn run_in(&self, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
        let path = format!(
            "{}:{}:{}",
            self.bin.display(),
            jq_dir().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut r = Run::new(&bin("BIN"))
            .cwd(dir)
            .args(args)
            .env("PATH", path)
            .env("GH_STUB_DIR", &self.api)
            .env("GITHUB_REPOSITORY", "o/r")
            .env("WORKFLOW_PATH", ".github/workflows/presubmit.yaml")
            .env_remove("PUSH_BEFORE")
            .env_remove("FORCED_PUSH")
            .env_remove("CACHE_KEY_REGEX")
            .env_remove("MAC_CACHE_KEY_REGEX")
            .env_remove("MAC_CACHE_SEED_PREFIX")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        for (k, v) in env {
            r = r.env(k, v);
        }
        r.go()
    }

    fn reset(&self) {
        let _ = std::fs::remove_dir_all(&self.api);
        std::fs::create_dir_all(&self.api).unwrap();
    }
}

fn good_run(id: u64, event: &str, conclusion: &str, repo: &str, path: &str) -> String {
    format!(
        r#"{{"id":{id},"event":"{event}","conclusion":{c},"head_repository":{{"full_name":"{repo}"}},"path":"{path}"}}"#,
        // "json-null" is GitHub's real null for a run still in progress; the
        // shell suite's "null" was the quoted string, kept for parity.
        c = if conclusion == "json-null" {
            "null".to_string()
        } else {
            format!("\"{conclusion}\"")
        }
    )
}

fn good(id: u64) -> String {
    good_run(
        id,
        "pull_request",
        "success",
        "o/r",
        ".github/workflows/presubmit.yaml",
    )
}

fn said(o: &Output, line: &str) -> bool {
    o.stdout.lines().any(|l| l == line)
}

#[track_caller]
fn assert_miss(o: &Output, what: &str) {
    assert!(
        o.code == 0 && said(o, "verdict=miss") && said(o, "run="),
        "{what}: got {o:?}"
    );
}

// --- tree

#[test]
fn tree_prints_the_tree_hash_and_marker_and_asks_github_nothing() {
    let g = Gh::new();
    let o = g.run(&["tree"], &[]);
    assert_eq!(o.code, 0, "{o:?}");
    assert!(said(&o, &format!("tree={}", g.tree())), "{o:?}");
    assert!(said(&o, &format!("marker={}", g.marker())), "{o:?}");
    assert!(
        !o.stdout.contains("verdict="),
        "tree printed a verdict: {o:?}"
    );
    assert_eq!(g.calls(), "", "tree called gh");
}

// --- lookup: hit

#[test]
fn a_passed_pull_request_run_on_the_same_tree_is_a_hit() {
    let g = Gh::new();
    g.artifacts(&format!(
        r#"{{"artifacts":[{}]}}"#,
        g.artifact(1, 100, 7, false)
    ));
    g.run_json(100, &good(100));
    let o = g.run(&["lookup", "presubmit"], &[]);
    assert!(
        o.code == 0 && said(&o, "verdict=hit") && said(&o, "run=100"),
        "{o:?}"
    );
}

#[test]
fn lookup_writes_the_same_lines_to_github_output() {
    let g = Gh::new();
    g.artifacts(&format!(
        r#"{{"artifacts":[{}]}}"#,
        g.artifact(1, 100, 7, false)
    ));
    g.run_json(100, &good(100));
    let gho = g.repo.parent().unwrap().join("gho");
    write(&gho, "");
    g.run(
        &["lookup", "presubmit"],
        &[("GITHUB_OUTPUT", &gho.display().to_string())],
    );
    let got = read(&gho);
    assert!(
        got.lines().any(|l| l == "verdict=hit")
            && got.lines().any(|l| l == format!("tree={}", g.tree())),
        "GITHUB_OUTPUT: {got:?}"
    );
}

#[test]
fn a_newer_failed_run_does_not_hide_an_older_passed_one() {
    let g = Gh::new();
    g.artifacts(&format!(
        r#"{{"artifacts":[{},{}]}}"#,
        g.artifact(1, 100, 7, false),
        g.artifact(2, 200, 7, false)
    ));
    g.run_json(100, &good(100));
    g.run_json(
        200,
        &good_run(
            200,
            "pull_request",
            "failure",
            "o/r",
            ".github/workflows/presubmit.yaml",
        ),
    );
    let o = g.run(&["lookup", "presubmit"], &[]);
    assert!(said(&o, "verdict=hit") && said(&o, "run=100"), "{o:?}");
}

// --- lookup: doubt is a miss

#[test]
fn lookup_misses_when_github_is_unreachable() {
    let g = Gh::new();
    assert_miss(&g.run(&["lookup", "presubmit"], &[]), "GitHub unreachable");
}

#[test]
fn lookup_misses_on_an_empty_or_unreadable_artifact_list() {
    let g = Gh::new();
    g.artifacts(r#"{"artifacts":[]}"#);
    assert_miss(
        &g.run(&["lookup", "presubmit"], &[]),
        "no marker for this tree",
    );
    g.reset();
    g.artifacts("not json");
    assert_miss(
        &g.run(&["lookup", "presubmit"], &[]),
        "unreadable artifact list",
    );
}

#[test]
fn lookup_misses_on_an_expired_or_forked_marker() {
    let g = Gh::new();
    g.artifacts(&format!(
        r#"{{"artifacts":[{}]}}"#,
        g.artifact(1, 100, 7, true)
    ));
    g.run_json(100, &good(100));
    assert_miss(&g.run(&["lookup", "presubmit"], &[]), "marker has expired");
    g.reset();
    g.artifacts(&format!(
        r#"{{"artifacts":[{}]}}"#,
        g.artifact(1, 100, 99, false)
    ));
    g.run_json(100, &good(100));
    assert_miss(
        &g.run(&["lookup", "presubmit"], &[]),
        "marker was uploaded by a fork's run",
    );
}

#[test]
fn lookup_misses_when_the_run_behind_the_marker_cannot_be_read() {
    let g = Gh::new();
    g.artifacts(&format!(
        r#"{{"artifacts":[{}]}}"#,
        g.artifact(1, 100, 7, false)
    ));
    assert_miss(
        &g.run(&["lookup", "presubmit"], &[]),
        "the run cannot be read",
    );
}

#[test]
fn lookup_misses_unless_the_run_is_a_successful_pull_request_run() {
    for (event, conclusion) in [
        ("merge_group", "success"),
        ("push", "success"),
        ("pull_request", "failure"),
        ("pull_request", "cancelled"),
        ("pull_request", "null"),
        ("pull_request", "json-null"),
    ] {
        let g = Gh::new();
        g.artifacts(&format!(
            r#"{{"artifacts":[{}]}}"#,
            g.artifact(1, 100, 7, false)
        ));
        g.run_json(
            100,
            &good_run(
                100,
                event,
                conclusion,
                "o/r",
                ".github/workflows/presubmit.yaml",
            ),
        );
        assert_miss(
            &g.run(&["lookup", "presubmit"], &[]),
            &format!("run is '{event} {conclusion}'"),
        );
    }
}

#[test]
fn lookup_misses_on_a_forked_run_or_another_workflow() {
    let g = Gh::new();
    g.artifacts(&format!(
        r#"{{"artifacts":[{}]}}"#,
        g.artifact(1, 100, 7, false)
    ));
    g.run_json(
        100,
        &good_run(
            100,
            "pull_request",
            "success",
            "someone/fork",
            ".github/workflows/presubmit.yaml",
        ),
    );
    assert_miss(
        &g.run(&["lookup", "presubmit"], &[]),
        "run's head repository is a fork",
    );
    g.run_json(
        100,
        &good_run(
            100,
            "pull_request",
            "success",
            "o/r",
            ".github/workflows/other.yaml",
        ),
    );
    assert_miss(
        &g.run(&["lookup", "presubmit"], &[]),
        "run is of a different workflow",
    );
}

#[test]
fn an_artifact_with_a_different_name_in_the_reply_is_ignored() {
    let g = Gh::new();
    let other = g
        .artifact(1, 100, 7, false)
        .replace(&g.marker(), &format!("{}x", g.marker()));
    g.artifacts(&format!(r#"{{"artifacts":[{other}]}}"#));
    g.run_json(100, &good(100));
    assert_miss(
        &g.run(&["lookup", "presubmit"], &[]),
        "artifact with a different name",
    );
}

// --- lookup: a different tree does not match

#[test]
fn after_the_files_change_the_old_marker_is_not_found() {
    let g = Gh::new();
    let old = g.artifact(1, 100, 7, false);
    let old_marker = g.marker();
    g.second_commit();
    // The reply is filed under the OLD tree's marker query.
    g.reply(
        &format!("repos/o/r/actions/artifacts?name={old_marker}&per_page=30"),
        &format!(r#"{{"artifacts":[{old}]}}"#),
    );
    g.run_json(100, &good(100));
    assert_miss(
        &g.run(&["lookup", "presubmit"], &[]),
        "the old marker after the files change",
    );
    assert!(
        g.calls()
            .contains(&format!("passed-presubmit-{}", g.tree())),
        "it did not ask for the new tree's marker: {}",
        g.calls()
    );
}

// --- queued: a push to main the merge queue already passed

struct Queued {
    g: Gh,
    before: String,
    head: String,
}

impl Queued {
    /// HEAD is c2; c1 is main before the push. The queue squash-merges, so
    /// the commit that lands has the tree its merge_group run tested.
    fn new() -> Queued {
        let g = Gh::new();
        g.second_commit();
        let before = git(&g.repo, &["rev-parse", "HEAD~1"]);
        let head = git(&g.repo, &["rev-parse", "HEAD"]);
        Queued { g, before, head }
    }

    fn changed(&self, files: &[&str]) {
        let list: Vec<String> = files
            .iter()
            .map(|f| format!(r#"{{"filename":"{f}"}}"#))
            .collect();
        self.compare(&format!(r#"{{"files":[{}]}}"#, list.join(",")));
    }

    fn compare(&self, body: &str) {
        self.g.reply(
            &format!("repos/o/r/compare/{}...{}", self.before, self.head),
            body,
        );
    }

    fn queue_runs(&self, runs: &str) {
        self.g.reply(
            "repos/o/r/actions/workflows/presubmit.yaml/runs?event=merge_group&status=success&per_page=30",
            &format!(r#"{{"workflow_runs":[{runs}]}}"#),
        );
    }

    fn queue_run(
        id: u64,
        tree: &str,
        event: &str,
        conclusion: &str,
        repo: &str,
        path: &str,
    ) -> String {
        let c = if conclusion == "json-null" {
            "null".to_string()
        } else {
            format!("\"{conclusion}\"")
        };
        format!(
            r#"{{"id":{id},"event":"{event}","conclusion":{c},"head_repository":{{"full_name":"{repo}"}},"path":"{path}","head_commit":{{"tree_id":"{tree}"}}}}"#
        )
    }

    fn matching(&self, id: u64) -> String {
        Self::queue_run(
            id,
            &self.g.tree(),
            "merge_group",
            "success",
            "o/r",
            ".github/workflows/presubmit.yaml",
        )
    }

    fn run(&self, env: &[(&str, &str)]) -> Output {
        let mut all: Vec<(&str, &str)> =
            vec![("PUSH_BEFORE", &self.before), ("FORCED_PUSH", "false")];
        all.extend_from_slice(env);
        self.g.run(&["queued"], &all)
    }
}

const OTHER_TREE: &str = "0000000000000000000000000000000000000001";

#[test]
fn a_green_merge_group_run_on_the_same_tree_skips_the_re_test() {
    let q = Queued::new();
    q.changed(&["apps/web/page.ts"]);
    q.queue_runs(&q.matching(300));
    let o = q.run(&[]);
    assert!(
        o.code == 0 && said(&o, "verdict=hit") && said(&o, "run=300"),
        "{o:?}"
    );
}

#[test]
fn a_newer_queue_run_on_other_code_does_not_hide_the_matching_one() {
    let q = Queued::new();
    q.changed(&["apps/web/page.ts"]);
    let other = Queued::queue_run(
        301,
        OTHER_TREE,
        "merge_group",
        "success",
        "o/r",
        ".github/workflows/presubmit.yaml",
    );
    q.queue_runs(&format!("{other},{}", q.matching(300)));
    let o = q.run(&[]);
    assert!(said(&o, "verdict=hit") && said(&o, "run=300"), "{o:?}");
}

#[test]
fn it_asks_about_the_calling_workflow_and_a_presubmit_run_does_not_count_for_ci() {
    let q = Queued::new();
    q.changed(&["apps/web/page.ts"]);
    q.queue_runs(&q.matching(300));
    let o = q.run(&[("WORKFLOW_PATH", ".github/workflows/ci.yaml")]);
    assert!(said(&o, "verdict=miss"), "{o:?}");
    assert!(
        q.g.calls().contains("workflows/ci.yaml/runs"),
        "asked: {}",
        q.g.calls()
    );
}

// --- queued: anything else runs everything

#[test]
fn queued_misses_with_no_queue_run_or_a_run_on_other_code() {
    let q = Queued::new();
    q.changed(&["apps/web/page.ts"]);
    q.queue_runs("");
    assert_miss(&q.run(&[]), "no merge queue run at all (a direct push)");
    q.queue_runs(&Queued::queue_run(
        300,
        OTHER_TREE,
        "merge_group",
        "success",
        "o/r",
        ".github/workflows/presubmit.yaml",
    ));
    assert_miss(&q.run(&[]), "the queue tested different code");
}

#[test]
fn queued_misses_unless_the_matching_run_is_a_successful_merge_group_run() {
    for (event, conclusion) in [
        ("push", "success"),
        ("pull_request", "success"),
        ("merge_group", "failure"),
        ("merge_group", "cancelled"),
        ("merge_group", "null"),
        ("merge_group", "json-null"),
    ] {
        let q = Queued::new();
        q.changed(&["apps/web/page.ts"]);
        q.queue_runs(&Queued::queue_run(
            300,
            &q.g.tree(),
            event,
            conclusion,
            "o/r",
            ".github/workflows/presubmit.yaml",
        ));
        assert_miss(
            &q.run(&[]),
            &format!("the matching run is '{event} {conclusion}'"),
        );
    }
}

#[test]
fn queued_misses_on_a_forked_run_or_another_workflow() {
    let q = Queued::new();
    q.changed(&["apps/web/page.ts"]);
    q.queue_runs(&Queued::queue_run(
        300,
        &q.g.tree(),
        "merge_group",
        "success",
        "someone/fork",
        ".github/workflows/presubmit.yaml",
    ));
    assert_miss(&q.run(&[]), "the matching run came from a fork");
    q.queue_runs(&Queued::queue_run(
        300,
        &q.g.tree(),
        "merge_group",
        "success",
        "o/r",
        ".github/workflows/other.yaml",
    ));
    assert_miss(&q.run(&[]), "the matching run is of another workflow");
}

#[test]
fn queued_misses_when_github_cannot_answer() {
    let q = Queued::new();
    q.changed(&["apps/web/page.ts"]);
    assert_miss(&q.run(&[]), "the queue runs cannot be listed");
    q.g.reset();
    q.queue_runs(&q.matching(300));
    assert_miss(&q.run(&[]), "the changed files cannot be listed");
}

// --- queued: pushes whose files the compare answer does not list whole

/// `n` changed files named `<stem><i>`, as GitHub lists them.
fn file_list(stem: &str, n: usize) -> String {
    (0..n)
        .map(|i| format!(r#"{{"filename":"{stem}{i}"}}"#))
        .collect::<Vec<_>>()
        .join(",")
}

impl Queued {
    /// A compare answer cut short at 300 files, for a push of `shas`.
    fn long_compare(&self, shas: &[&str], total_commits: usize) {
        let commits: Vec<String> = shas.iter().map(|s| format!(r#"{{"sha":"{s}"}}"#)).collect();
        self.compare(&format!(
            r#"{{"total_commits":{total_commits},"commits":[{}],"files":[{}]}}"#,
            commits.join(","),
            file_list("x", 300)
        ));
    }

    fn commit_page(&self, sha: &str, page: usize, files: &str) {
        self.g.reply(
            &format!("repos/o/r/commits/{sha}?per_page=100&page={page}"),
            &format!(r#"{{"sha":"{sha}","files":[{files}]}}"#),
        );
    }
}

/// An upstream sync changes hundreds of files. The queue passed this exact
/// tree, so main must not run it all again (four times on 2026-12-21).
#[test]
fn a_push_of_300_or_more_files_is_read_commit_by_commit() {
    let q = Queued::new();
    q.queue_runs(&q.matching(300));
    let (one, two) = (q.before.clone(), q.head.clone());
    q.long_compare(&[&one, &two], 2);
    q.commit_page(&one, 1, &file_list("a", 100));
    q.commit_page(&one, 2, &file_list("b", 100));
    q.commit_page(&one, 3, &file_list("c", 30));
    q.commit_page(&two, 1, &file_list("d", 80));
    let o = q.run(&[]);
    assert!(
        said(&o, "verdict=hit") && said(&o, "run=300"),
        "{o:?}\nasked: {}",
        q.g.calls()
    );

    // A cache key's file on the last page of the last commit still counts.
    q.commit_page(
        &two,
        1,
        &format!(r#"{},{{"filename":"MODULE.bazel"}}"#, file_list("d", 80)),
    );
    assert_hit_cache_key(&q.run(&[]), "MODULE.bazel in a long push");
    // And so does one on a full middle page, whose last file it is.
    q.commit_page(&two, 1, &file_list("d", 80));
    q.commit_page(
        &one,
        2,
        &format!(r#"{},{{"filename":"go.sum"}}"#, file_list("b", 99)),
    );
    assert_hit_cache_key(&q.run(&[]), "go.sum on a middle page");
}

#[test]
fn a_long_push_that_cannot_be_listed_whole_is_a_miss() {
    let q = Queued::new();
    q.queue_runs(&q.matching(300));
    let head = q.head.clone();

    q.long_compare(&[&head], 1);
    assert_miss(&q.run(&[]), "the commit's files cannot be read");

    q.commit_page(&head, 1, &file_list("a", 100));
    assert_miss(&q.run(&[]), "the second page cannot be read");

    q.g.reply(
        &format!("repos/o/r/commits/{head}?per_page=100&page=2"),
        r#"{"message":"Server Error"}"#,
    );
    assert_miss(&q.run(&[]), "the second page is not a commit");

    q.commit_page(&head, 2, "");
    assert!(said(&q.run(&[]), "verdict=hit"), "both pages are there");

    q.long_compare(&[&head], 2);
    assert_miss(&q.run(&[]), "the push holds a commit the answer leaves out");

    q.long_compare(&[], 0);
    assert_miss(&q.run(&[]), "300 files and no commit");

    // GitHub stops at 3,000 files of a commit: a full last page is a doubt.
    q.long_compare(&[&head], 1);
    for page in 1..=30 {
        q.commit_page(&head, page, &file_list("a", 100));
    }
    assert_miss(&q.run(&[]), "a commit of 3,000 files or more");
    q.commit_page(&head, 30, &file_list("a", 99));
    assert!(
        said(&q.run(&[]), "verdict=hit"),
        "2,999 files are all listed"
    );
}

/// Two syncs of one upstream version: the second lands with nothing left to
/// change.
#[test]
fn a_push_that_changed_no_file_is_a_hit() {
    let q = Queued::new();
    q.queue_runs(&q.matching(300));
    q.changed(&[]);
    let o = q.run(&[]);
    assert!(said(&o, "verdict=hit") && said(&o, "run=300"), "{o:?}");

    // An answer with no file list at all is not "no files".
    for body in ["{}", r#"{"files":null}"#, r#"{"message":"Not Found"}"#] {
        q.compare(body);
        assert_miss(&q.run(&[]), body);
    }
}

// --- queued: a main-only cache key moved (hit-cache-key)

#[track_caller]
fn assert_hit_cache_key(o: &Output, what: &str) {
    assert!(
        o.code == 0
            && said(o, "verdict=hit-cache-key")
            && said(o, "skip_mac=true")
            && said(o, "run=300"),
        "{what}: got {o:?}"
    );
}

#[track_caller]
fn assert_no_mac_skip(o: &Output, what: &str) {
    assert!(
        !o.stdout.contains("skip_mac="),
        "{what}: printed skip_mac: {o:?}"
    );
}

/// The tree matches and the push moved a key of a cache Presubmit or CI saves
/// on main: those jobs still run (it is not "hit"), the macOS ones do not.
#[test]
fn a_tree_match_that_moved_a_main_only_cache_key_skips_only_the_mac_jobs() {
    for f in [
        "MODULE.bazel",
        "go.mod",
        "go.sum",
        "apps/cli/vitruvian-devx/go.mod",
        "apps/cli/vitruvian-devx/go.sum",
        "apps/cli/vitruvian-devx/.golangci.yml",
        "apps/web/oauth-user-inspector/infra/app/go.sum",
        "infrastructure/pulumi/platform/dev-local/go.sum",
        "packages/pulumi/examples/foundation/go.sum",
    ] {
        let q = Queued::new();
        q.changed(&["docs/a.md", f]);
        q.queue_runs(&q.matching(300));
        let o = q.run(&[]);
        assert_hit_cache_key(&o, &format!("the push changed {f}"));
        assert!(o.stdout.contains(f), "the reason does not name {f}: {o:?}");
    }
}

/// The 8:20 PM push of 2026-12-17 (Presubmit run 50223943610) moved only
/// MODULE.bazel.lock among these. Each file here keys no cache that Presubmit
/// or CI saves: MODULE.bazel.lock and .bazelversion only the repository cache,
/// go.work(.sum) and the other go.sum files only the bazel-gomod cache, both
/// saved by bazel-repo-cache.yaml alone, on its own push trigger; .bazelrc
/// and .xcode-version no key at all. A tree match is a plain hit.
#[test]
fn files_no_main_only_cache_of_these_workflows_is_keyed_on_do_not_stop_a_hit() {
    for f in [
        "MODULE.bazel.lock",
        ".bazelversion",
        ".bazelrc",
        ".xcode-version",
        "go.work",
        "go.work.sum",
        "apps/desktop/vitruvian-courier/engine/go.sum",
        "apps/mcp/vitruvian-tesla-mcp/go.mod",
        "packages/vitruvian-sdk/samples/hello-go/go.mod",
        "tools/crates/hub/Cargo.toml",
    ] {
        let q = Queued::new();
        q.changed(&["docs/a.md", f]);
        q.queue_runs(&q.matching(300));
        let o = q.run(&[]);
        assert!(
            said(&o, "verdict=hit") && said(&o, "run=300"),
            "the push changed {f}: {o:?}"
        );
        assert_no_mac_skip(&o, f);
    }
}

/// The tree comes first: a cache key that moved never turns a run on other
/// code, or no run at all, into anything but a miss.
#[test]
fn a_moved_cache_key_without_a_tree_match_is_a_plain_miss() {
    let q = Queued::new();
    q.changed(&["MODULE.bazel", "MODULE.bazel.lock"]);
    q.queue_runs(&Queued::queue_run(
        300,
        OTHER_TREE,
        "merge_group",
        "success",
        "o/r",
        ".github/workflows/presubmit.yaml",
    ));
    let o = q.run(&[]);
    assert_miss(&o, "the queue tested different code");
    assert_no_mac_skip(&o, "tree mismatch");
    q.queue_runs("");
    let o = q.run(&[]);
    assert_miss(&o, "no queue run at all");
    assert_no_mac_skip(&o, "no queue run");
}

/// A tree match whose changed files cannot be read is a miss, never a skip.
#[test]
fn a_tree_match_whose_changed_files_cannot_be_read_is_a_miss() {
    let q = Queued::new();
    q.queue_runs(&q.matching(300));
    let o = q.run(&[]);
    assert_miss(&o, "no compare answer");
    assert_no_mac_skip(&o, "no compare answer");
    q.compare("not json");
    let o = q.run(&[]);
    assert_miss(&o, "a compare answer that is not JSON");
    assert_no_mac_skip(&o, "bad compare answer");
}

#[test]
fn cache_key_regex_still_overrides_the_list() {
    let q = Queued::new();
    q.changed(&["docs/a.md", "MODULE.bazel.lock"]);
    q.queue_runs(&q.matching(300));
    let o = q.run(&[("CACHE_KEY_REGEX", "^MODULE\\.bazel\\.lock$")]);
    assert_hit_cache_key(&o, "MODULE.bazel.lock named by CACHE_KEY_REGEX");
}

// --- queued: a macOS job's own main-only cache (mac_cache)

/// The values ci.yaml passes for vitruvian-speaker's SwiftPM cache.
const MAC_KEYS: &str = "^(\\.xcode-version|apps/desktop/vitruvian-speaker/(Package\\.swift|Sources/)|packages/(colab-gpu|macos-permissions|macos-test-support)/(Package\\.swift|Sources/))";
const SEED: &str = "speaker-swiftpm-v1-";
const CACHES: &str = "repos/o/r/actions/caches?key=speaker-swiftpm-v1-&per_page=1";

#[track_caller]
fn assert_mac_cache(o: &Output, verdict: &str, what: &str) {
    assert!(
        o.code == 0
            && said(o, &format!("verdict={verdict}"))
            && said(o, "mac_cache=true")
            && said(o, "run=300"),
        "{what}: got {o:?}"
    );
    assert_no_mac_skip(o, what);
}

#[track_caller]
fn assert_no_mac_cache(o: &Output, what: &str) {
    assert!(
        !o.stdout.contains("mac_cache="),
        "{what}: printed mac_cache: {o:?}"
    );
}

/// A Linux key moved and the macOS cache is fine: hit-cache-key with
/// skip_mac=true, exactly as before, even with both macOS variables set.
#[test]
fn a_linux_cache_key_alone_still_skips_the_mac_jobs() {
    let q = Queued::new();
    q.changed(&["docs/a.md", "MODULE.bazel"]);
    q.queue_runs(&q.matching(300));
    q.g.reply(CACHES, r#"{"total_count":1,"actions_caches":[]}"#);
    let o = q.run(&[
        ("MAC_CACHE_KEY_REGEX", MAC_KEYS),
        ("MAC_CACHE_SEED_PREFIX", SEED),
    ]);
    assert_hit_cache_key(&o, "MODULE.bazel with a speaker cache on main");
    assert_no_mac_cache(&o, "linux key only");
}

/// Only a macOS key moved: hit-mac-cache-key (Linux jobs skip), mac_cache=true,
/// no skip_mac. Each file the speaker-swiftpm key hashes counts.
#[test]
fn a_moved_mac_cache_key_runs_only_the_mac_job() {
    for f in [
        ".xcode-version",
        "apps/desktop/vitruvian-speaker/Package.swift",
        "apps/desktop/vitruvian-speaker/Sources/App/main.swift",
        "packages/colab-gpu/Package.swift",
        "packages/macos-permissions/Sources/MacPermissions/X.swift",
        "packages/macos-test-support/Sources/T.swift",
    ] {
        let q = Queued::new();
        q.changed(&["docs/a.md", f]);
        q.queue_runs(&q.matching(300));
        let o = q.run(&[("MAC_CACHE_KEY_REGEX", MAC_KEYS)]);
        assert_mac_cache(&o, "hit-mac-cache-key", f);
        assert!(o.stdout.contains(f), "the reason does not name {f}: {o:?}");
    }
    // Files the key does not hash are a plain hit.
    for f in [
        "apps/desktop/vitruvian-speaker/Tests/T.swift",
        "apps/desktop/vitruvian-speaker/README.md",
        "packages/colab-gpu/Tests/T.swift",
    ] {
        let q = Queued::new();
        q.changed(&[f]);
        q.queue_runs(&q.matching(300));
        let o = q.run(&[("MAC_CACHE_KEY_REGEX", MAC_KEYS)]);
        assert!(said(&o, "verdict=hit"), "{f}: {o:?}");
        assert_no_mac_skip(&o, f);
        assert_no_mac_cache(&o, f);
    }
}

/// Both moved: the Linux jobs and the macOS job all run (hit-cache-key, but
/// mac_cache=true and no skip_mac).
#[test]
fn moved_linux_and_mac_cache_keys_run_both() {
    let q = Queued::new();
    q.changed(&["MODULE.bazel", ".xcode-version"]);
    q.queue_runs(&q.matching(300));
    let o = q.run(&[("MAC_CACHE_KEY_REGEX", MAC_KEYS)]);
    assert_mac_cache(&o, "hit-cache-key", "MODULE.bazel and .xcode-version");
}

/// No speaker-swiftpm cache on main yet: the macOS job runs to seed it, on a
/// plain hit (hit-mac-cache-key) and on a Linux key move (hit-cache-key).
#[test]
fn an_empty_mac_cache_on_main_runs_the_mac_job_to_seed_it() {
    let q = Queued::new();
    q.changed(&["docs/a.md"]);
    q.queue_runs(&q.matching(300));
    q.g.reply(CACHES, r#"{"total_count":0,"actions_caches":[]}"#);
    let env = [
        ("MAC_CACHE_KEY_REGEX", MAC_KEYS),
        ("MAC_CACHE_SEED_PREFIX", SEED),
    ];
    let o = q.run(&env);
    assert_mac_cache(&o, "hit-mac-cache-key", "docs push, empty cache");
    assert!(
        q.g.calls().contains(CACHES),
        "did not list caches: {}",
        q.g.calls()
    );

    q.changed(&["docs/a.md", "go.sum"]);
    let o = q.run(&env);
    assert_mac_cache(&o, "hit-cache-key", "go.sum push, empty cache");
}

/// A cache already on main: a plain hit, as before.
#[test]
fn a_seeded_mac_cache_leaves_a_plain_hit() {
    let q = Queued::new();
    q.changed(&["docs/a.md"]);
    q.queue_runs(&q.matching(300));
    q.g.reply(
        CACHES,
        r#"{"total_count":1,"actions_caches":[{"key":"speaker-swiftpm-v1-x"}]}"#,
    );
    let o = q.run(&[
        ("MAC_CACHE_KEY_REGEX", MAC_KEYS),
        ("MAC_CACHE_SEED_PREFIX", SEED),
    ]);
    assert!(said(&o, "verdict=hit") && said(&o, "run=300"), "{o:?}");
    assert_no_mac_skip(&o, "seeded");
    assert_no_mac_cache(&o, "seeded");
}

/// A cache listing that fails or reads oddly never claims a macOS runner: a
/// plain hit (or hit-cache-key with skip_mac when a Linux key moved).
#[test]
fn a_cache_listing_that_fails_never_runs_the_mac_job() {
    for body in [
        None,
        Some("not json"),
        Some("{}"),
        Some(r#"{"total_count":"0"}"#),
        Some(r#"{"total_count":null}"#),
    ] {
        let q = Queued::new();
        q.changed(&["docs/a.md"]);
        q.queue_runs(&q.matching(300));
        if let Some(b) = body {
            q.g.reply(CACHES, b);
        }
        let env = [
            ("MAC_CACHE_KEY_REGEX", MAC_KEYS),
            ("MAC_CACHE_SEED_PREFIX", SEED),
        ];
        let o = q.run(&env);
        assert!(said(&o, "verdict=hit"), "cache reply {body:?}: {o:?}");
        assert_no_mac_cache(&o, &format!("cache reply {body:?}"));
        assert_no_mac_skip(&o, &format!("cache reply {body:?}"));

        q.changed(&["docs/a.md", "MODULE.bazel"]);
        let o = q.run(&env);
        assert_hit_cache_key(&o, &format!("MODULE.bazel, cache reply {body:?}"));
        assert_no_mac_cache(&o, &format!("MODULE.bazel, cache reply {body:?}"));
    }
}

/// A prefix that is not a plain key prefix is never put in the query.
#[test]
fn a_bad_seed_prefix_is_ignored() {
    let q = Queued::new();
    q.changed(&["docs/a.md"]);
    q.queue_runs(&q.matching(300));
    let o = q.run(&[("MAC_CACHE_SEED_PREFIX", "x&key=y")]);
    assert!(said(&o, "verdict=hit"), "{o:?}");
    assert_no_mac_cache(&o, "bad prefix");
    assert!(
        !q.g.calls().contains("actions/caches"),
        "asked anyway: {}",
        q.g.calls()
    );
}

/// Unset (or empty) macOS variables change nothing and ask GitHub nothing
/// more: a speaker file is a plain hit, a Linux key is hit-cache-key with
/// skip_mac=true.
#[test]
fn unset_mac_variables_keep_the_old_answers() {
    for env in [
        vec![],
        vec![("MAC_CACHE_KEY_REGEX", ""), ("MAC_CACHE_SEED_PREFIX", "")],
    ] {
        let q = Queued::new();
        q.changed(&[
            ".xcode-version",
            "apps/desktop/vitruvian-speaker/Package.swift",
        ]);
        q.queue_runs(&q.matching(300));
        let o = q.run(&env);
        assert!(said(&o, "verdict=hit"), "{env:?}: {o:?}");
        assert_no_mac_cache(&o, "unset");
        assert_no_mac_skip(&o, "unset");
        q.changed(&["MODULE.bazel"]);
        let o = q.run(&env);
        assert_hit_cache_key(&o, "unset, MODULE.bazel");
        assert_no_mac_cache(&o, "unset, MODULE.bazel");
        assert!(!q.g.calls().contains("actions/caches"), "{}", q.g.calls());
    }
}

/// A macOS key without a tree match is still a plain miss.
#[test]
fn a_moved_mac_cache_key_without_a_tree_match_is_a_plain_miss() {
    let q = Queued::new();
    q.changed(&[".xcode-version"]);
    q.queue_runs("");
    q.g.reply(CACHES, r#"{"total_count":0}"#);
    let o = q.run(&[
        ("MAC_CACHE_KEY_REGEX", MAC_KEYS),
        ("MAC_CACHE_SEED_PREFIX", SEED),
    ]);
    assert_miss(&o, "no queue run");
    assert_no_mac_cache(&o, "no queue run");
    assert!(!q.g.calls().contains("actions/caches"), "{}", q.g.calls());
}

/// ci.yaml passes the macOS key files and seed prefix, turns mac_cache into
/// an output that is true only for mac_cache=true, and only detect-macos and
/// macos-build read it, macos-build only on a push.
#[test]
fn ci_yaml_runs_macos_build_on_mac_cache() {
    let ci = std::fs::read_to_string(".github/workflows/ci.yaml").unwrap();
    let q = workflow_job_text(&ci, "queued");
    assert!(
        q.contains("\n      mac_cache: ${{ steps.lookup.outputs.mac_cache == 'true' }}\n"),
        "queued's mac_cache output must be exactly mac_cache == 'true':\n{q}"
    );
    assert!(
        q.contains("MAC_CACHE_SEED_PREFIX: speaker-swiftpm-v1-\n"),
        "{q}"
    );
    assert!(q.contains("MAC_CACHE_KEY_REGEX: '"), "{q}");
    let mac = std::fs::read_to_string(".github/workflows/_macos-build.yaml").unwrap();
    let mb = workflow_job_text(&mac, "macos-build");
    assert!(
        mb.contains("key: speaker-swiftpm-v1-"),
        "macos-build no longer saves speaker-swiftpm-v1-; update MAC_CACHE_SEED_PREFIX"
    );
    let mut bad = Vec::new();
    for j in workflow_jobs(&ci) {
        let reads = j.cond.contains("mac_cache");
        match j.id.as_str() {
            "detect-macos" => {
                if !j.cond.contains("needs.queued.outputs.mac_cache == 'true'") {
                    bad.push("detect-macos does not run on mac_cache".to_string());
                }
            }
            "macos-build" => {
                if !j.cond.contains(
                    "(github.event_name == 'push' && needs.queued.outputs.mac_cache == 'true')",
                ) {
                    bad.push("macos-build does not run on mac_cache for a push".to_string());
                }
            }
            _ if reads => bad.push(format!("{} reads mac_cache", j.id)),
            _ => {}
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn queued_misses_on_a_forced_push_or_no_usable_before_commit() {
    let q = Queued::new();
    q.changed(&["apps/web/page.ts"]);
    q.queue_runs(&q.matching(300));
    assert_miss(&q.run(&[("FORCED_PUSH", "true")]), "a forced push");
    assert_miss(
        &q.run(&[("PUSH_BEFORE", "0000000000000000000000000000000000000000")]),
        "main was just created (before is all zeros)",
    );
    assert_miss(&q.run(&[("PUSH_BEFORE", "")]), "no before commit");
}

#[test]
fn queued_refuses_a_workflow_path_that_is_not_a_workflow_file() {
    let q = Queued::new();
    q.changed(&["apps/web/page.ts"]);
    q.queue_runs(&q.matching(300));
    let o = q.run(&[("WORKFLOW_PATH", "../../etc/passwd")]);
    assert!(said(&o, "verdict=miss"), "{o:?}");
    assert!(
        !q.g.calls().contains("actions/workflows"),
        "asked GitHub anyway: {}",
        q.g.calls()
    );
}

// --- queued: ci.yaml waits on the lookup the safe way

/// Every job in CI must skip on a hit and must still run when the lookup job
/// itself is skipped, which it is on every pull request and in the queue. A
/// job that needs `queued` without !cancelled() or always() would be skipped
/// there too, and GitHub counts a skipped required check as passing: that
/// change would never be tested. (A job that forgets the hit check only
/// wastes a run.)
#[test]
fn every_ci_yaml_job_skips_on_a_hit_and_runs_when_the_lookup_is_skipped() {
    let ci = std::fs::read_to_string(".github/workflows/ci.yaml").unwrap();
    let mut count = 0;
    let mut bad = Vec::new();
    for j in workflow_jobs(&ci) {
        if j.id == "queued" {
            continue;
        }
        count += 1;
        let mut why = Vec::new();
        if !names_job(&j.needs, "queued") {
            why.push("does not need queued");
        }
        if !j.cond.contains("needs.queued.outputs.hit != 'true'") {
            why.push("does not skip on a hit");
        }
        if !(j.cond.contains("!cancelled()") || j.cond.contains("always()")) {
            why.push("would be skipped whenever queued is skipped");
        }
        if !why.is_empty() {
            bad.push(format!("ci.yaml job {}: {}", j.id, why.join("; ")));
        }
    }
    assert!(
        count >= 10,
        "read only {count} ci.yaml jobs; the parser is out of date"
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// --- the macOS jobs skip on skip_mac, and only they do

fn is_mac_job(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with("runs-on: xcode") || l.starts_with("runs-on: macos")
    })
}

/// Every macOS unit in Presubmit is off exactly when a successful plan says
/// skip_mac == 'true', and no Linux unit reads it, so the Linux units that save
/// main-only caches still run on hit-cache-key. The plan job's output is true
/// only for skip_mac=true, so an empty or broken lookup runs every macOS unit.
#[test]
fn presubmit_skips_mac_units_and_only_them_on_skip_mac() {
    let p = std::fs::read_to_string(".github/workflows/presubmit.yaml").unwrap();
    let plan = workflow_job_text(&p, "plan");
    assert!(
        plan.contains("\n      skip_mac: ${{ steps.queued.outputs.skip_mac == 'true' }}\n"),
        "plan's skip_mac output must be exactly skip_mac == 'true':\n{plan}"
    );
    let clause = "!(needs.plan.result == 'success' && needs.plan.outputs.skip_mac == 'true')";
    let (mut mac, mut linux) = (0, 0);
    let mut bad = Vec::new();
    for j in workflow_jobs(&p) {
        if !j.id.starts_with("unit-") {
            continue;
        }
        let text = workflow_job_text(&p, &j.id);
        if is_mac_job(&text) {
            mac += 1;
            if !j.cond.contains(clause) {
                bad.push(format!("{} (macOS) does not skip on skip_mac", j.id));
            }
        } else {
            linux += 1;
            if j.cond.contains("skip_mac") {
                bad.push(format!("{} (Linux) reads skip_mac", j.id));
            }
        }
    }
    assert!(
        mac >= 5 && linux >= 10,
        "read {mac} macOS and {linux} Linux units"
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// In CI only macos-build reads mac_skip, and queued sets it true only for
/// skip_mac=true.
#[test]
fn ci_yaml_skips_only_macos_build_on_mac_skip() {
    let ci = std::fs::read_to_string(".github/workflows/ci.yaml").unwrap();
    let q = workflow_job_text(&ci, "queued");
    assert!(
        q.contains("\n      mac_skip: ${{ steps.lookup.outputs.skip_mac == 'true' }}\n"),
        "queued's mac_skip output must be exactly skip_mac == 'true':\n{q}"
    );
    let mut bad = Vec::new();
    let mut seen = false;
    for j in workflow_jobs(&ci) {
        let reads = j.cond.contains("needs.queued.outputs.mac_skip != 'true'");
        if j.id == "macos-build" {
            seen = true;
            if !reads {
                bad.push("macos-build does not skip on mac_skip".to_string());
            }
        } else if j.cond.contains("mac_skip") {
            bad.push(format!("{} reads mac_skip", j.id));
        }
    }
    assert!(seen, "no macos-build job in ci.yaml");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// --- bad input

#[test]
fn outside_a_git_repository_it_misses_and_exits_0() {
    let g = Gh::new();
    let outside = TempDir::new();
    let o = g.run_in(outside.path(), &["lookup", "presubmit"], &[]);
    assert!(
        o.code == 0 && said(&o, "verdict=miss") && said(&o, "tree="),
        "{o:?}"
    );
}

#[test]
fn it_refuses_a_check_name_that_is_not_a_plain_slug() {
    let o = Gh::new().run(&["lookup", "bad name;rm"], &[]);
    assert_eq!(o.code, 2, "accepted a bad check name: {o:?}");
}

#[test]
fn it_refuses_an_unknown_mode() {
    let o = Gh::new().run(&["nonsense"], &[]);
    assert_eq!(o.code, 2, "accepted an unknown mode: {o:?}");
}

// --- an empty verdict always means the full run ---------------------------
//
// The lookup's build step is continue-on-error, so a failed build leaves the
// verdict empty, as does a failed lookup. Each comparison has to name "hit"
// the right way round or "" turns into a skip (#4173 review: `hit: ... !=
// 'miss'` went unnoticed).

#[test]
fn ci_yaml_skips_only_on_an_explicit_hit() {
    let ci = std::fs::read_to_string(".github/workflows/ci.yaml").unwrap();
    let q = workflow_job_text(&ci, "queued");
    // hit-mac-cache-key is a hit for the Linux jobs (only macos-build reads
    // mac_cache); both are named exactly, so an empty verdict is still false.
    let hit_line = "hit: ${{ steps.lookup.outputs.verdict == 'hit' || steps.lookup.outputs.verdict == 'hit-mac-cache-key' }}";
    assert!(
        q.contains(&format!("\n      {hit_line}\n")),
        "queued's hit output must be exactly verdict == 'hit' || == 'hit-mac-cache-key':\n{q}"
    );
    // verdict_fail_open knows only 'hit'; the second comparison on that one
    // line is checked exactly above, and is the only one it may flag.
    let bad: Vec<String> = verdict_fail_open(&ci, "lookup", "hit")
        .into_iter()
        .filter(|b| !(b.ends_with(hit_line) && b.contains("other than 'hit'")))
        .collect();
    assert!(bad.is_empty(), "ci.yaml:\n{}", bad.join("\n"));
}

#[test]
fn presubmit_skips_only_on_an_explicit_hit() {
    let p = std::fs::read_to_string(".github/workflows/presubmit.yaml").unwrap();
    for step in ["queued", "fastpass"] {
        let bad = verdict_fail_open(&p, step, "hit");
        assert!(
            bad.is_empty(),
            "presubmit.yaml ({step}):\n{}",
            bad.join("\n")
        );
    }
    assert!(
        p.contains("if [ \"$QUEUED\" = \"hit\" ]; then"),
        "the planner no longer plans nothing for an explicit queued hit"
    );
    assert!(
        p.contains("if [ \"$FASTPASS\" = \"hit\" ]; then"),
        "the planner no longer plans nothing for an explicit fastpass hit"
    );
}

#[test]
fn tidy_check_yaml_skips_only_on_an_explicit_hit_and_runs_when_queued_skips() {
    let tidy = std::fs::read_to_string(".github/workflows/tidy-check.yaml").unwrap();
    let q = workflow_job_text(&tidy, "queued");
    assert!(
        q.contains("\n      hit: ${{ steps.lookup.outputs.verdict == 'hit' }}\n"),
        "queued's hit output must be exactly verdict == 'hit':\n{q}"
    );
    let bad = verdict_fail_open(&tidy, "lookup", "hit");
    assert!(bad.is_empty(), "tidy-check.yaml:\n{}", bad.join("\n"));

    let jobs = workflow_jobs(&tidy);
    let check = jobs
        .iter()
        .find(|j| j.id == "tidy-check")
        .expect("tidy-check job");
    assert!(
        names_job(&check.needs, "queued"),
        "tidy-check does not need queued: {:?}",
        check.needs
    );
    assert!(
        check.cond.contains("needs.queued.outputs.hit != 'true'"),
        "tidy-check does not skip on a hit: {}",
        check.cond
    );
    assert!(
        check.cond.contains("!cancelled()") || check.cond.contains("always()"),
        "tidy-check would be skipped when queued is skipped: {}",
        check.cond
    );
}
