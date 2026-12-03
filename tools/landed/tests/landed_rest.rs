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

//! landed resolves branches and PRs over REST, and never reads a failed gh
//! call as an answer.
//!
//! The real binary in a scratch git repository (main has the squash commit of
//! `feat`), against a fake gh that refuses every GraphQL command (`gh pr ...`,
//! as the Claude Code cloud proxy does) and answers REST paths from canned
//! JSON through Bazel's jq. Unknown paths fail with GitHub's error body on
//! stdout, as `gh api` does.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn runfile(var: &str) -> PathBuf {
    let rel = std::env::var(var).unwrap_or_else(|_| panic!("{var} is set by the BUILD rule"));
    std::env::current_dir().unwrap().join(rel)
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

struct World {
    repo: PathBuf,
    bin: PathBuf,
    feat_head: String,
    squash: String,
}

fn world(tag: &str) -> World {
    let root = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join(tag);
    let _ = std::fs::remove_dir_all(&root);
    let repo = root.join("repo");
    let bin = root.join("bin");
    let api = root.join("api");
    for d in [&repo, &bin, &api] {
        std::fs::create_dir_all(d).unwrap();
    }
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a"), "a\n").unwrap();
    git(&repo, &["add", "a"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    // feat: merged as a squash commit on main.
    git(&repo, &["checkout", "-q", "-b", "feat"]);
    std::fs::write(repo.join("f"), "feat\n").unwrap();
    git(&repo, &["add", "f"]);
    git(&repo, &["commit", "-q", "-m", "feat"]);
    let feat_head = git(&repo, &["rev-parse", "HEAD"]);
    // open: a PR still open, its change not on main.
    git(&repo, &["checkout", "-q", "-b", "open", "main"]);
    std::fs::write(repo.join("o"), "open\n").unwrap();
    git(&repo, &["add", "o"]);
    git(&repo, &["commit", "-q", "-m", "open"]);
    let open_head = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("f"), "feat\n").unwrap();
    git(&repo, &["add", "f"]);
    git(&repo, &["commit", "-q", "-m", "feat (#5)"]);
    let squash = git(&repo, &["rev-parse", "HEAD"]);

    // REST answers: merged PRs come back `closed` with merged_at set, open
    // PRs carry a test-merge merge_commit_sha that must not count.
    let merged = format!(
        r#"{{"number":5,"state":"closed","merged_at":"2026-12-01T00:00:00Z","merge_commit_sha":"{squash}","created_at":"2026-11-30T00:00:00Z","head":{{"sha":"{feat_head}"}}}}"#
    );
    let open = format!(
        r#"{{"number":6,"state":"open","merged_at":null,"merge_commit_sha":"{squash}","created_at":"2026-11-30T00:00:00Z","head":{{"sha":"{open_head}"}}}}"#
    );
    for (path, body) in [
        (
            "repos/o/r/pulls?head=o:feat&state=all&per_page=100",
            format!("[{merged}]"),
        ),
        (
            "repos/o/r/pulls?head=o:open&state=all&per_page=100",
            format!("[{open}]"),
        ),
        (
            "repos/o/r/pulls?head=o:never&state=all&per_page=100",
            "[]".to_string(),
        ),
        ("repos/o/r/pulls/5", merged.clone()),
        ("repos/o/r/pulls/6", open.clone()),
    ] {
        std::fs::write(api.join(path.replace('/', "_")), body).unwrap();
    }
    // JQ_BIN is an execpath, external/<repo>/jq: ../<repo>/jq from here.
    let jq = std::env::var("JQ_BIN").expect("JQ_BIN is set by the BUILD rule");
    let jq = match jq.strip_prefix("external/") {
        Some(rest) => format!("../{rest}"),
        None => jq,
    };
    let jq = std::fs::canonicalize(&jq).unwrap_or_else(|e| panic!("jq at {jq}: {e}"));
    let gh = bin.join("gh");
    std::fs::write(
        &gh,
        format!(
            r#"#!/usr/bin/env bash
exec 2>>'{log}'
echo "gh $*" >&2
if [ "$1" = pr ]; then
  echo 'HTTP 403: GitHub GraphQL is not available from Claude Code sessions (https://api.github.com/graphql)' >&2
  exit 1
fi
[ "$1" = api ] && [ "$3" = -q ] || {{ echo "fake gh: unexpected: $*" >&2; exit 2; }}
f='{api}'/"${{2//\//_}}"
if [ ! -f "$f" ]; then
  echo '{{"message":"No commit found for SHA: x","status":"422"}}'
  echo "gh: No commit found (HTTP 422)" >&2
  exit 1
fi
'{jq}' -r "$4" < "$f"
"#,
            api = api.display(),
            log = bin.join("gh.log").display(),
            jq = jq.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    World {
        repo,
        bin,
        feat_head,
        squash,
    }
}

fn landed(w: &World, args: &[&str]) -> (Output, String, String) {
    let path = format!(
        "{}:{}",
        w.bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let o = Command::new(runfile("LANDED_BIN"))
        .args(args)
        .env_clear()
        .env("PATH", path)
        .env("HOME", w.repo.parent().unwrap())
        .env("BUILD_WORKSPACE_DIRECTORY", &w.repo)
        .env("LANDED_REPO", "o/r")
        .env("LANDED_BASE", "main")
        .env("LANDED_NO_FETCH", "1")
        .output()
        .expect("landed starts");
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    let log = std::fs::read_to_string(w.bin.join("gh.log")).unwrap_or_default();
    let err = format!("{}\n[gh log]\n{log}", String::from_utf8_lossy(&o.stderr));
    (o, out, err)
}

#[test]
fn a_merged_branch_and_its_pr_number_resolve_over_rest() {
    let w = world("merged");
    let short = &w.squash[..8];
    for arg in ["feat", "5", "#5"] {
        let (o, out, err) = landed(&w, &[arg]);
        assert_eq!(o.status.code(), Some(0), "{arg}: out={out} err={err}");
        assert!(
            out.contains(&format!("PR #5 is on main as {short} (squashed).")),
            "{arg}: {out}"
        );
    }
    assert!(!w.feat_head.is_empty());
}

#[test]
fn an_open_pr_is_reported_open_not_merged() {
    let w = world("open");
    for arg in ["open", "6"] {
        let (o, _, err) = landed(&w, &[arg]);
        assert_eq!(o.status.code(), Some(1), "{arg}: {err}");
        assert!(err.contains("PR #6 is OPEN, not MERGED"), "{arg}: {err}");
    }
}

#[test]
fn a_failed_lookup_is_no_answer_not_a_pr_number() {
    let w = world("never");
    let (o, _, err) = landed(&w, &["never"]);
    assert_eq!(o.status.code(), Some(1), "{err}");
    assert!(
        err.contains("could not resolve 'never' to a pull request"),
        "{err}"
    );
    assert!(
        !err.contains("message"),
        "an error body was read as a PR: {err}"
    );
}

#[test]
fn branch_gate_reads_the_pr_over_rest() {
    let w = world("gate");
    // open's change is not on main, so the content check fails and the gate
    // asks GitHub about the branch's PR.
    let (o, _, err) = landed(&w, &["--branch", "open"]);
    assert_eq!(o.status.code(), Some(1), "{err}");
    assert!(err.contains("and PR #6 is OPEN."), "{err}");
}
