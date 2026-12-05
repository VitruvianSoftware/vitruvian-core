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

//! Black-box tests for //tools/ci:prune_agent_branches, which DELETES
//! branches on GitHub (.github/workflows/prune-agent-branches.yaml). Mostly
//! negative: an open PR, unlanded work, a fresh tip, an API error and a
//! branch that moves mid-check must all keep the branch. Runs the REAL binary
//! against a real bare "origin" repo with a fake gh and a fake landed.

use ci_testkit::{assert_has, assert_lacks, bin, git, read, write_exe, Output, Run, TempDir};
use std::path::PathBuf;

/// The fake gh. STUB_OPEN: branches with an open PR; STUB_PULLS_ERR=1: the
/// PR listing fails; STUB_DELETE_RC: exit code for every DELETE. Records each
/// DELETE path in $W/deleted (and really deletes the ref in the origin).
const FAKE_GH: &str = r#"#!/usr/bin/env bash
W="$STUB_DIR"
printf '%s\n' "$*" >>"$W/calls"
if [ "$1" = "api" ] && [ "$2" = "-X" ] && [ "$3" = "DELETE" ]; then
  [ -n "${STUB_DELETE_RC:-}" ] && { echo "gh: Forbidden (HTTP 403)" >&2; exit "$STUB_DELETE_RC"; }
  printf '%s\n' "$4" >>"$W/deleted"
  git -C "$ORIGIN" update-ref -d "refs/heads/${4#*/git/refs/heads/}"
  exit 0
fi
if [ "$1" = "api" ]; then
  [ "${STUB_PULLS_ERR:-}" = 1 ] && { echo "gh: Bad Gateway (HTTP 502)" >&2; exit 1; }
  b="${2##*:}"
  for o in ${STUB_OPEN//,/ }; do [ "$o" = "$b" ] && { echo 1; exit 0; }; done
  echo 0; exit 0
fi
echo "unexpected gh invocation: $*" >&2; exit 99
"#;

/// The fake landed: fetches the branch as the real one does, then passes it
/// if it is in STUB_LANDED. STUB_MOVE: after the fetch, move that branch on
/// origin, as a push during the check would.
const FAKE_LANDED: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$*" >>"$STUB_DIR/landed-calls"
b="$2"
git fetch -q origin "+refs/heads/$b:refs/remotes/origin/$b" || exit 1
if [ "${STUB_MOVE:-}" = "$b" ]; then
  git -C "$ORIGIN" update-ref "refs/heads/$b" "$(git -C "$ORIGIN" rev-parse main)"
fi
for l in ${STUB_LANDED//,/ }; do [ "$l" = "$b" ] && { echo "landed"; exit 0; }; done
printf '\033[31m✗\033[0m %s is NOT landed: 1 commit(s) not on origin/main\n' "$b" >&2
exit 1
"#;

struct World {
    dir: TempDir,
}

const OLD: &str = "2026-01-01T00:00:00Z";

impl World {
    /// origin (bare) with main and the given branches, each one commit on
    /// main dated `date`; a clone of it to run in.
    fn new(branches: &[(&str, &str)]) -> World {
        let dir = TempDir::new();
        let seed = dir.join("seed");
        ci_testkit::git_init(&seed);
        git(dir.path(), &["clone", "-q", "--bare", "seed", "origin"]);
        for (b, date) in branches {
            git(&seed, &["checkout", "-q", "-B", b, "main"]);
            ci_testkit::write(seed.join("f"), b);
            git(&seed, &["add", "f"]);
            let o = std::process::Command::new("git")
                .current_dir(&seed)
                .args([
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "user.name=t",
                    "commit",
                    "-q",
                    "-m",
                    b,
                ])
                .env("GIT_AUTHOR_DATE", date)
                .env("GIT_COMMITTER_DATE", date)
                .output()
                .unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            git(&seed, &["push", "-q", "../origin", &format!("{b}:{b}")]);
        }
        git(dir.path(), &["clone", "-q", "origin", "work"]);
        write_exe(dir.join("bin/gh"), FAKE_GH);
        write_exe(dir.join("bin/landed"), FAKE_LANDED);
        World { dir }
    }

    fn origin(&self) -> PathBuf {
        self.dir.join("origin")
    }

    fn run(&self, extra: &[(&str, &str)]) -> Output {
        let mut r = Run::new(&bin("BIN"))
            .cwd(self.dir.join("work"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.dir.join("bin").display()),
            )
            .env("STUB_DIR", self.dir.path())
            .env("ORIGIN", self.origin())
            .env("REPO", "o/r")
            .env("LANDED", self.dir.join("bin/landed"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env_remove("DRY_RUN")
            .env_remove("MIN_AGE_HOURS")
            .env_remove("GITHUB_STEP_SUMMARY");
        for (k, v) in extra {
            r = r.env(k, v);
        }
        r.go()
    }

    fn deleted(&self) -> String {
        read(self.dir.join("deleted"))
    }

    fn on_origin(&self, b: &str) -> bool {
        !git(&self.origin(), &["branch", "--list", b]).is_empty()
    }
}

#[test]
fn deletes_a_landed_old_branch_with_no_open_pr() {
    let w = World::new(&[("claude/done", OLD)]);
    let o = w.run(&[("STUB_LANDED", "claude/done")]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_has(
        &w.deleted(),
        "repos/o/r/git/refs/heads/claude/done",
        "the DELETE",
    );
    assert!(!w.on_origin("claude/done"));
    assert_has(&o.stdout, "deleted  claude/done", "reported");
}

#[test]
fn keeps_unlanded_work() {
    let w = World::new(&[("claude/wip", OLD)]);
    let o = w.run(&[("STUB_LANDED", "")]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(w.deleted(), "", "{}", o.all());
    assert_has(
        &o.stdout,
        "kept     claude/wip: not landed: claude/wip is NOT landed",
        "why",
    );
}

#[test]
fn keeps_a_branch_with_an_open_pr_without_asking_landed() {
    let w = World::new(&[("agent/wren/t", OLD)]);
    let o = w.run(&[
        ("STUB_LANDED", "agent/wren/t"),
        ("STUB_OPEN", "agent/wren/t"),
    ]);
    assert_eq!(w.deleted(), "", "{}", o.all());
    assert_has(&o.stdout, "open pull request", "why");
    assert_eq!(read(w.dir.join("landed-calls")), "", "landed ran");
}

#[test]
fn keeps_a_fresh_branch_even_if_landed() {
    // A branch just pushed from main, nothing on it yet, "lands" trivially.
    let now = format!(
        "@{} +0000",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    );
    let w = World::new(&[("claude/new", now.as_str())]);
    let o = w.run(&[("STUB_LANDED", "claude/new")]);
    assert_eq!(w.deleted(), "", "{}", o.all());
    assert_has(&o.stdout, "newer than the minimum age", "why");
}

#[test]
fn keeps_everything_when_prs_cannot_be_listed() {
    let w = World::new(&[("claude/done", OLD)]);
    let o = w.run(&[("STUB_LANDED", "claude/done"), ("STUB_PULLS_ERR", "1")]);
    assert_eq!(w.deleted(), "", "{}", o.all());
    assert_has(&o.stdout, "could not list its pull requests", "why");
}

#[test]
fn keeps_a_branch_that_moves_during_the_check() {
    let w = World::new(&[("claude/done", OLD)]);
    let o = w.run(&[("STUB_LANDED", "claude/done"), ("STUB_MOVE", "claude/done")]);
    assert_eq!(w.deleted(), "", "{}", o.all());
    assert!(w.on_origin("claude/done"));
    assert_has(&o.stdout, "moved", "why");
}

#[test]
fn dry_run_deletes_nothing() {
    let w = World::new(&[("claude/done", OLD)]);
    let o = w.run(&[("STUB_LANDED", "claude/done"), ("DRY_RUN", "1")]);
    assert_eq!(w.deleted(), "", "{}", o.all());
    assert!(w.on_origin("claude/done"));
    assert_has(&o.stdout, "would delete claude/done", "reported");
}

#[test]
fn never_touches_main_or_other_branches() {
    let w = World::new(&[("feature/x", OLD), ("claudex/y", OLD)]);
    let o = w.run(&[("STUB_LANDED", "main,feature/x,claudex/y")]);
    assert_eq!(w.deleted(), "", "{}", o.all());
    assert_lacks(
        &read(w.dir.join("landed-calls")),
        "feature/x",
        "not even checked",
    );
    assert_has(&o.stdout, "no agent branches", "nothing listed");
}

#[test]
fn a_refused_delete_fails_the_run() {
    let w = World::new(&[("claude/done", OLD)]);
    let o = w.run(&[("STUB_LANDED", "claude/done"), ("STUB_DELETE_RC", "1")]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert_has(&o.stdout, "FAILED   claude/done", "reported");
    assert!(w.on_origin("claude/done"));
}

#[test]
fn mixed_run_deletes_only_what_qualifies() {
    let w = World::new(&[("claude/a", OLD), ("claude/b", OLD), ("agent/wren/c", OLD)]);
    let o = w.run(&[
        ("STUB_LANDED", "claude/a,agent/wren/c"),
        ("STUB_OPEN", "agent/wren/c"),
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        w.deleted().trim(),
        "repos/o/r/git/refs/heads/claude/a",
        "{}",
        o.all()
    );
}
