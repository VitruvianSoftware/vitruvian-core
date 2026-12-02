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

//! Black-box tests for //tools/ci:agent_pr_open, which opens the PR for an
//! agent's pushed branch (.github/workflows/agent-pr-open.yaml). Runs the
//! REAL binary in a real git repo with a fake `gh` on PATH (hermetic: no
//! network, no token), plus checks on the workflow that runs it.

use ci_testkit::{
    assert_has, assert_lacks, bin, commit_file, git, git_init, read, write_exe, Output, Run,
    TempDir,
};

/// Logs each call's argv, one argument a line, then a `--` line, to
/// $GH_STUB_DIR/log. Answers: FAKE_LIST_RC / FAKE_LIST_OUT for the PR lookup
/// (`gh api repos/.../pulls?...`), FAKE_CREATE_RC for the POST.
const FAKE_GH: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$@" -- >> "$GH_STUB_DIR/log"
case "$*" in
  "api -X POST "*)
    [ "${FAKE_CREATE_RC:-0}" = 0 ] || { echo "gh: HTTP 422 (Validation Failed)" >&2; exit "$FAKE_CREATE_RC"; }
    echo "https://github.com/owner/repo/pull/77" ;;
  "api repos/"*"/pulls?"*)
    [ "${FAKE_LIST_RC:-0}" = 0 ] || { echo "gh: HTTP 502" >&2; exit "$FAKE_LIST_RC"; }
    printf '%s' "${FAKE_LIST_OUT:-}" ;;
  *) echo "unexpected fake gh invocation: $*" >&2; exit 99 ;;
esac
"#;

struct Case {
    dir: TempDir,
}

impl Case {
    /// A repo whose origin/main is `init`, with `msgs` committed on top.
    fn new(msgs: &[&str]) -> Case {
        let dir = TempDir::new();
        write_exe(dir.join("bin/gh"), FAKE_GH);
        let repo = dir.join("repo");
        git_init(&repo);
        git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        for (i, m) in msgs.iter().enumerate() {
            commit_file(&repo, &format!("f{i}"), "x", m);
        }
        Case { dir }
    }

    fn run(&self, branch: &str, extra: &[(&str, &str)]) -> Output {
        let _ = std::fs::remove_file(self.dir.join("log"));
        let roster = std::env::current_dir()
            .unwrap()
            .join("tools/agent-app/agents.tsv");
        let mut r = Run::new(&bin("BIN"))
            .path_first(&self.dir.join("bin"))
            .cwd(self.dir.join("repo"))
            .env("GH_STUB_DIR", self.dir.path())
            .env("GH_TOKEN", "x")
            .env("REPO", "owner/repo")
            .env("BRANCH", branch)
            .env("AGENTS_TSV", &roster)
            .env_remove("BASE")
            .env_remove("FAKE_LIST_RC")
            .env_remove("FAKE_LIST_OUT")
            .env_remove("FAKE_CREATE_RC");
        for (k, v) in extra {
            r = r.env(k, v);
        }
        r.go()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("log")).unwrap_or_default()
    }
}

#[test]
fn a_new_agent_branch_gets_a_pr_with_its_commit_as_title_and_body() {
    let c =
        Case::new(&["fix(x): repair the thing\n\nBecause it broke.\n\nCo-Authored-By: Y <y@y>"]);
    let o = c.run("agent/wren/repair", &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_has(
        &o.stdout,
        "opened https://github.com/owner/repo/pull/77",
        "reports the PR",
    );
    let log = c.log();
    assert_has(
        &log,
        "repos/owner/repo/pulls?head=owner:agent/wren/repair&state=all&per_page=100",
        "looks the branch up first",
    );
    assert_has(
        &log,
        "-X\nPOST\nrepos/owner/repo/pulls\n",
        "then opens it by REST",
    );
    assert_has(
        &log,
        "title=fix(x): repair the thing\n",
        "title is the subject",
    );
    assert_has(
        &log,
        "head=agent/wren/repair\n-f\nbase=main\n",
        "head and base",
    );
    assert_has(
        &log,
        "body=Because it broke.\n\nCo-Authored-By: Y <y@y>\n\n---\n",
        "body is the message",
    );
    assert_has(
        &log,
        "for agent `wren` after a push to `agent/wren/repair`",
        "says who it is for",
    );
}

#[test]
fn a_claude_session_branch_with_several_commits_lists_them() {
    let c = Case::new(&["fix(a): first", "test(a): second"]);
    let o = c.run("claude/fervent-rubin-7j1g0k", &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = c.log();
    assert_has(&log, "title=fix(a): first\n", "oldest subject is the title");
    assert_has(
        &log,
        "This branch has 2 commits:\n\n- fix(a): first\n- test(a): second\n",
        "lists both",
    );
    assert_has(
        &log,
        "for a Claude Code cloud session",
        "says who it is for",
    );
}

#[test]
fn a_title_starting_with_at_is_sent_raw_not_read_as_a_file() {
    let c = Case::new(&["@etc/passwd is not a file to read"]);
    let o = c.run("claude/at", &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_has(
        &c.log(),
        "-f\ntitle=@etc/passwd is not a file to read\n",
        "raw field",
    );
    assert_lacks(&c.log(), "-F\n", "never -F");
}

#[test]
fn branches_that_are_not_agent_branches_are_left_alone() {
    let c = Case::new(&["fix(x): y"]);
    for b in [
        "main",
        "fix/thing",
        "agent/nobody/x",
        "agent/wren",
        "image-updates/backstage",
    ] {
        let o = c.run(b, &[]);
        assert_eq!(o.code, 0, "{b}: {}", o.all());
        assert_has(&o.stdout, "nothing to do", b);
        assert_eq!(c.log(), "", "{b}: called gh");
    }
}

#[test]
fn a_branch_with_nothing_new_opens_nothing() {
    let c = Case::new(&[]);
    let o = c.run("claude/fervent-rubin-7j1g0k", &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_has(&o.stdout, "has no commits that main lacks", "says why");
    assert_eq!(c.log(), "", "called gh");
}

#[test]
fn an_open_pr_or_one_a_person_closed_stops_a_new_one() {
    let c = Case::new(&["fix(x): y"]);
    let o = c.run("claude/x", &[("FAKE_LIST_OUT", "41\topen\t\n")]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_has(&o.stdout, "PR #41 is already open", "open");
    let o = c.run("claude/x", &[("FAKE_LIST_OUT", "40\tclosed\t\n")]);
    assert_has(
        &o.stdout,
        "PR #40 for 'claude/x' was closed without merging",
        "closed",
    );
    assert_lacks(&c.log(), "POST", "never opens a second");
}

#[test]
fn a_merged_pr_does_not_stop_a_new_one_for_new_commits() {
    let c = Case::new(&["fix(x): next round"]);
    let o = c.run(
        "claude/x",
        &[("FAKE_LIST_OUT", "39\tclosed\t2026-12-01T00:00:00Z\n")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_has(&c.log(), "POST", "opens a new PR");
}

#[test]
fn a_failed_lookup_or_create_fails_the_run() {
    let c = Case::new(&["fix(x): y"]);
    let o = c.run("claude/x", &[("FAKE_LIST_RC", "1")]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert_lacks(&c.log(), "POST", "no create after a failed lookup");
    let o = c.run("claude/x", &[("FAKE_CREATE_RC", "1")]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert_has(&o.stderr, "could not open the PR", "says so");
}

// --- the workflow ---------------------------------------------------------------

fn workflow() -> String {
    read(
        std::env::current_dir()
            .unwrap()
            .join(".github/workflows/agent-pr-open.yaml"),
    )
}

#[test]
fn the_workflow_runs_only_on_agent_branch_pushes() {
    let y = workflow();
    assert_has(
        &y,
        "on:\n  push:\n    branches:\n      - \"agent/**\"\n      - \"claude/**\"\n",
        "trigger",
    );
    assert_lacks(&y, "pull_request", "never on pull_request");
}

#[test]
fn the_workflow_token_can_open_prs_and_nothing_else() {
    // The sync App bypasses the merge-queue ruleset; a token narrowed to
    // pull-requests cannot push or merge, so that bypass is out of reach.
    let y = workflow();
    assert_has(
        &y,
        "uses: ./.github/actions/mint-sync-app-token",
        "the shared mint",
    );
    assert_has(&y, "permission-pull-requests: write", "narrowed");
    assert_has(
        &y,
        "permissions:\n  contents: read\n",
        "GITHUB_TOKEN read-only",
    );
    assert_has(
        &y,
        "persist-credentials: false",
        "no token left in .git/config",
    );
}

fn automerge_workflow() -> String {
    read(
        std::env::current_dir()
            .unwrap()
            .join(".github/workflows/agent-pr-automerge.yaml"),
    )
}

#[test]
fn the_automerge_workflow_runs_only_via_workflow_run_from_main() {
    // Must use workflow_run (default-branch context) so an agent branch cannot
    // edit the workflow to steal SYNC_APP_PRIVATE_KEY on pull_request.
    let y = automerge_workflow();
    assert_has(
        &y,
        "on:\n  workflow_run:\n    workflows: [\"Agent PR open\"]\n    types: [completed]\n",
        "workflow_run trigger",
    );
    assert_lacks(&y, "pull_request:", "never triggered on pull_request");
    assert_has(
        &y,
        "permissions:\n  contents: read\n",
        "GITHUB_TOKEN read-only",
    );
    assert_has(
        &y,
        "persist-credentials: false",
        "no token left in .git/config",
    );
}

#[test]
fn the_automerge_workflow_respects_holds_and_only_arms_queue_automerge() {
    let y = automerge_workflow();
    assert_has(
        &y,
        "uses: ./.github/actions/mint-sync-app-token",
        "shared mint",
    );
    assert_has(&y, "owner: VitruvianSoftware", "scoped owner");
    assert_has(&y, "repositories: vitruvian-core", "scoped repo");
    assert_has(&y, "do-not-automerge", "respects do-not-automerge");
    assert_has(&y, "dev-deploy-red", "respects dev-deploy-red");
    assert_has(&y, "beta-not-built", "respects beta-not-built");
    assert_has(&y, "is_bot", "bot-authored guard");
    assert_has(
        &y,
        "gh pr merge \"$num\" -R \"$REPO\" --squash --auto",
        "queue auto-merge",
    );
    assert_lacks(&y, "--admin", "never bypasses merge queue");
}
