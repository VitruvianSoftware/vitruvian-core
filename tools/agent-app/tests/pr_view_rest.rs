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

//! `read pr view` falls back to REST when, and only when, GraphQL is refused.
//!
//! The real binary against a fake gh: `gh pr view` fails either with the
//! cloud proxy's GraphQL 403 or with some other error, and `gh api` answers
//! REST paths from canned JSON. Reads use GH_TOKEN (no agent key), so no
//! token is minted and nothing leaves the machine.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROXY_403: &str = "HTTP 403: GitHub GraphQL is not available from Claude Code sessions; use the REST API (gh api repos/{owner}/{repo}/...). (https://api.github.com/graphql)";

fn runfile(var: &str) -> PathBuf {
    let rel = std::env::var(var).unwrap_or_else(|_| panic!("{var} is set by the BUILD rule"));
    std::env::current_dir().unwrap().join(rel)
}

fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A gh whose `pr view` fails with `view_err`, and whose `api` answers the
/// paths below. Every call is recorded in gh.calls.
fn fake_gh(bin: &Path, view_err: &str) -> PathBuf {
    let gh = bin.join("gh");
    let calls = bin.join("gh.calls");
    let pr = r#"{"number":7,"title":"Fix it","body":"why","state":"open","merged_at":null,"mergeable":true,"mergeable_state":"blocked","draft":false,"html_url":"https://github.com/o/r/pull/7","user":{"login":"alice","type":"User"},"head":{"ref":"feat/x","sha":"s1","repo":{"full_name":"o/r"}},"base":{"ref":"main","repo":{"full_name":"o/r"}},"auto_merge":null,"labels":[],"requested_reviewers":[],"requested_teams":[],"additions":1,"deletions":2}"#;
    let reviews = r#"[{"user":{"login":"bob"},"state":"APPROVED"}]"#;
    let checks = r#"{"check_runs":[{"name":"build","status":"completed","conclusion":"failure"}]}"#;
    let script = format!(
        r#"#!/usr/bin/env bash
echo "$*" >> '{calls}'
if [ "$1 $2" = "pr view" ]; then echo '{view_err}' >&2; exit 1; fi
if [ "$1" = api ]; then
  path="${{@: -1}}"
  case "$path" in
    "repos/o/r/pulls/7") echo '{pr}' ;;
    "repos/o/r/pulls/7/reviews?per_page=100") echo '{reviews}' ;;
    "repos/o/r/commits/s1/check-runs?per_page=100") echo '{checks}' ;;
    "repos/o/r/pulls?head=o:feat/x&state=all&per_page=1") echo '[{{"number":7}}]' ;;
    "repos/o/r/pulls?head=o:gone&state=all&per_page=1") echo '[]' ;;
    *) echo "gh: Not Found (HTTP 404) $path" >&2; exit 1 ;;
  esac
  exit 0
fi
exit 3
"#,
        calls = calls.display()
    );
    std::fs::write(&gh, script).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    gh
}

fn run(tag: &str, view_err: &str, args: &[&str]) -> (Output, String) {
    let keys = scratch(&format!("{tag}-keys"));
    let home = scratch(&format!("{tag}-home"));
    let bin = scratch(&format!("{tag}-bin"));
    let gh = fake_gh(&bin, view_err);
    let o = Command::new(runfile("AGENT_APP_BIN"))
        .arg("read")
        .args(args)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("AGENT_REGISTRY", runfile("AGENT_REGISTRY_TSV"))
        .env("AGENT_KEY_DIR", &keys)
        .env("GH_BIN", &gh)
        .env("GH_TOKEN", "tok")
        .env("GITHUB_API_URL", "http://127.0.0.1:9")
        .output()
        .expect("agent-app starts");
    let calls = std::fs::read_to_string(bin.join("gh.calls")).unwrap_or_default();
    (o, calls)
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn refused_graphql_falls_back_to_rest_json() {
    let (o, calls) = run(
        "json",
        PROXY_403,
        &[
            "pr",
            "view",
            "7",
            "--repo",
            "o/r",
            "--json",
            "state,number,latestReviews,mergeable",
        ],
    );
    let (out, errs) = (text(&o.stdout), text(&o.stderr));
    assert_eq!(o.status.code(), Some(0), "stdout={out} stderr={errs}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON out");
    assert_eq!(v["number"], 7);
    assert_eq!(v["state"], "OPEN");
    assert_eq!(v["mergeable"], "MERGEABLE");
    assert_eq!(v["latestReviews"][0]["author"]["login"], "bob");
    assert!(errs.contains("showing the PR from the REST API"), "{errs}");
    assert!(calls.contains("repos/o/r/pulls/7/reviews"), "{calls}");
    assert!(
        !calls.contains("check-runs"),
        "fetched checks unasked: {calls}"
    );
}

#[test]
fn refused_graphql_falls_back_for_text_branch_and_url() {
    let (o, _) = run("text", PROXY_403, &["pr", "view", "feat/x", "-R", "o/r"]);
    let out = text(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(out.contains("title:\tFix it\n"), "{out}");
    assert!(out.contains("reviewers:\tbob (Approved)\n"), "{out}");
    assert!(out.contains("--\nwhy\n"), "{out}");

    let (o, _) = run(
        "url",
        PROXY_403,
        &[
            "pr",
            "view",
            "https://github.com/o/r/pull/7",
            "--json",
            "statusCheckRollup",
        ],
    );
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("JSON out");
    assert_eq!(v["statusCheckRollup"][0]["conclusion"], "FAILURE");

    let (o, _) = run("gone", PROXY_403, &["pr", "view", "gone", "-R", "o/r"]);
    assert_ne!(o.status.code(), Some(0));
    assert!(text(&o.stderr).contains("no pull requests found for branch \"gone\""));
}

#[test]
fn graphql_only_fields_are_refused_not_guessed() {
    let (o, calls) = run(
        "gqlonly",
        PROXY_403,
        &[
            "pr",
            "view",
            "7",
            "-R",
            "o/r",
            "--json",
            "number,mergeQueueEntry",
        ],
    );
    let errs = text(&o.stderr);
    assert_ne!(o.status.code(), Some(0));
    assert!(
        errs.contains("mergeQueueEntry needs GitHub GraphQL"),
        "{errs}"
    );
    assert!(!calls.contains("api"), "fetched anyway: {calls}");
}

#[test]
fn any_other_failure_surfaces_as_gh_reported_it() {
    let msg = "GraphQL: Could not resolve to a PullRequest with the number of 7. (repository.pullRequest)";
    let (o, calls) = run("other", msg, &["pr", "view", "7", "-R", "o/r"]);
    let errs = text(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{errs}");
    assert!(errs.contains(msg), "{errs}");
    assert!(!errs.contains("REST API"), "fell back: {errs}");
    assert!(!calls.contains("api"), "fell back: {calls}");
}
