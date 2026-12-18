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

//! The merge-queue dequeue guard end to end: the real binary runs
//! `pr-hold` and `pr-update-branch` against a fake gh that keeps the PR's
//! state (auto-merge, queued, label) in files and answers the queue query
//! from a canned answer. Minting the App token uses fake `openssl` and
//! `curl` on PATH, so nothing reaches GitHub. Each case checks what the
//! command changed on the fake, not just its exit status.

use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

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

fn script(path: &Path, body: &str) {
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

const FAKE_GH: &str = r#"#!/usr/bin/env bash
S="$FAKE_STATE"
printf '%s\n' "$*" | tr '\n' ' ' >> "$S/calls"; echo >> "$S/calls"
case "$1 $2" in
  "pr view") echo PR_node7; exit 0 ;;
  "pr edit")
    case "$*" in
      *--add-label*) echo true > "$S/labelled" ;;
      *--remove-label*) echo false > "$S/labelled" ;;
    esac
    exit 0 ;;
  "pr merge")
    case "$*" in
      *--disable-auto*)
        echo false > "$S/auto"
        if [ -f "$S/queue-joined.json" ]; then
          mv "$S/queue-joined.json" "$S/queue.json"; echo true > "$S/queued"
        fi ;;
    esac
    exit 0 ;;
  "pr comment")
    shift 2
    while [ $# -gt 0 ]; do
      if [ "$1" = --body ]; then printf '%s' "$2" > "$S/comment"; fi
      shift
    done
    exit 0 ;;
  "pr update-branch") echo "$*" > "$S/updated"; exit 0 ;;
  "api graphql")
    case "$*" in
      *dequeuePullRequest*) echo false > "$S/queued"; echo '{}'; exit 0 ;;
      *"mergeQueue { entries"*)
        if [ -f "$S/queue.fail" ]; then echo "gh: HTTP 502" >&2; exit 1; fi
        cat "$S/queue.json"; exit 0 ;;
      *"labels(first"*)
        echo "$(cat "$S/auto") $(cat "$S/queued") $(cat "$S/labelled") OPEN -"; exit 0 ;;
    esac ;;
esac
echo "fake gh: unexpected: $*" >&2
exit 9
"#;

/// The PR's state on the fake: auto-merge armed, queued, labelled.
struct Pr {
    auto: bool,
    queued: bool,
    queue: Vec<u8>,
    /// The queue as it reads once auto-merge is turned off (the PR joined it).
    joined: Option<Vec<u8>>,
    queue_fails: bool,
}

struct Ran {
    code: i32,
    stderr: String,
    calls: String,
    state: PathBuf,
}

impl Ran {
    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.state.join(name)).unwrap_or_default()
    }
    fn called(&self, what: &str) -> bool {
        self.calls.lines().any(|l| l.contains(what))
    }
    fn why(&self) -> String {
        format!(
            "exit {}\nstderr:\n{}\ncalls:\n{}",
            self.code, self.stderr, self.calls
        )
    }
}

fn run(tag: &str, pr: &Pr, args: &[&str]) -> Ran {
    let keys = scratch(&format!("{tag}-keys"));
    let home = scratch(&format!("{tag}-home"));
    let bin = scratch(&format!("{tag}-bin"));
    let state = scratch(&format!("{tag}-state"));
    std::fs::write(keys.join("wren.pem"), "not a real key").unwrap();
    script(&bin.join("gh"), FAKE_GH);
    script(
        &bin.join("openssl"),
        "#!/usr/bin/env bash\ncat >/dev/null\nprintf sig\n",
    );
    script(
        &bin.join("curl"),
        "#!/usr/bin/env bash\necho '{\"token\":\"tok\"}'\n",
    );
    let b = |v: bool| if v { "true\n" } else { "false\n" };
    std::fs::write(state.join("auto"), b(pr.auto)).unwrap();
    std::fs::write(state.join("queued"), b(pr.queued)).unwrap();
    std::fs::write(state.join("labelled"), b(false)).unwrap();
    std::fs::write(state.join("queue.json"), &pr.queue).unwrap();
    if let Some(j) = &pr.joined {
        std::fs::write(state.join("queue-joined.json"), j).unwrap();
    }
    if pr.queue_fails {
        std::fs::write(state.join("queue.fail"), "").unwrap();
    }
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let o = Command::new(runfile("AGENT_APP_BIN"))
        .args(args)
        .env_clear()
        .env("PATH", path)
        .env("HOME", &home)
        .env("AGENT_REGISTRY", runfile("AGENT_REGISTRY_TSV"))
        .env("AGENT_KEY_DIR", &keys)
        .env("GH_BIN", bin.join("gh"))
        .env("GITHUB_API_URL", "http://127.0.0.1:9")
        .env("FAKE_STATE", &state)
        .env("TEST_TMPDIR", std::env::var("TEST_TMPDIR").unwrap())
        .output()
        .expect("agent-app starts");
    Ran {
        code: o.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        calls: std::fs::read_to_string(state.join("calls")).unwrap_or_default(),
        state,
    }
}

/// QUEUE_QUERY's answer for PR 7 at `position` in `state` (None: not
/// queued), behind a pending head, with `checks` on its merge-group commit.
fn queue(position: Option<u64>, state: &str, checks: serde_json::Value) -> Vec<u8> {
    let mut nodes =
        vec![json!({"position": 1, "state": "AWAITING_CHECKS", "pullRequest": {"number": 5}})];
    let own = match position {
        Some(1) => {
            nodes[0] = json!({"position": 1, "state": state, "pullRequest": {"number": 7}});
            json!({"position": 1, "state": state, "headCommit": {"statusCheckRollup": {"contexts": {"nodes": checks}}}})
        }
        Some(p) => {
            nodes.push(json!({"position": p, "state": state, "pullRequest": {"number": 7}}));
            json!({"position": p, "state": state, "headCommit": {"statusCheckRollup": {"contexts": {"nodes": checks}}}})
        }
        None => serde_json::Value::Null,
    };
    nodes.push(
        json!({"position": nodes.len() + 1, "state": "QUEUED", "pullRequest": {"number": 9}}),
    );
    let total = nodes.len();
    serde_json::to_vec(&json!({"data": {"node": {
        "number": 7,
        "mergeQueueEntry": own,
        "mergeQueue": {"entries": {"totalCount": total, "nodes": nodes}}
    }}}))
    .unwrap()
}

fn behind() -> Vec<u8> {
    queue(Some(2), "AWAITING_CHECKS", json!([]))
}

fn queued(q: Vec<u8>) -> Pr {
    Pr {
        auto: true,
        queued: true,
        queue: q,
        joined: None,
        queue_fails: false,
    }
}

fn red_check() -> Vec<u8> {
    queue(
        Some(2),
        "AWAITING_CHECKS",
        json!([{"name": "tidy-check", "conclusion": "TIMED_OUT", "isRequired": true}]),
    )
}

// --- pr-hold ---------------------------------------------------------------

#[test]
fn hold_refuses_a_healthy_pr_behind_the_head_and_changes_nothing() {
    let r = run(
        "hold-behind",
        &queued(behind()),
        &["pr-hold", "7", "--reason", "x"],
    );
    assert_eq!(r.code, 1, "{}", r.why());
    assert!(
        r.stderr
            .contains("is at position 2 of 3 in the merge queue"),
        "{}",
        r.why()
    );
    assert!(
        r.stderr
            .contains("let the queue land or eject it, then push a follow-up"),
        "{}",
        r.why()
    );
    for mutation in ["pr edit", "pr merge", "dequeuePullRequest", "pr comment"] {
        assert!(!r.called(mutation), "{mutation} ran: {}", r.why());
    }
}

#[test]
fn hold_force_takes_it_out_and_posts_why() {
    let r = run(
        "hold-force",
        &queued(behind()),
        &[
            "pr-hold",
            "7",
            "--force",
            "--reason",
            "bad change, must not land",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.why());
    assert!(r.called("dequeuePullRequest"), "{}", r.why());
    let c = r.file("comment");
    assert!(c.contains("bad change, must not land"), "{c}");
    assert!(
        c.contains("`--force`") && c.contains("position 2 of 3"),
        "{c}"
    );
}

#[test]
fn hold_allows_the_head() {
    let r = run(
        "hold-head",
        &queued(queue(Some(1), "AWAITING_CHECKS", json!([]))),
        &["pr-hold", "7"],
    );
    assert_eq!(r.code, 0, "{}", r.why());
    assert!(r.called("dequeuePullRequest"), "{}", r.why());
    assert!(r.file("comment").is_empty());
}

#[test]
fn hold_allows_an_unmergeable_entry() {
    let r = run(
        "hold-unmergeable",
        &queued(queue(Some(2), "UNMERGEABLE", json!([]))),
        &["pr-hold", "7"],
    );
    assert_eq!(r.code, 0, "{}", r.why());
    assert!(r.called("dequeuePullRequest"), "{}", r.why());
}

#[test]
fn hold_allows_a_failed_required_check_while_awaiting_checks() {
    let r = run("hold-red", &queued(red_check()), &["pr-hold", "7"]);
    assert_eq!(r.code, 0, "{}", r.why());
    assert!(r.called("dequeuePullRequest"), "{}", r.why());
}

#[test]
fn hold_allows_a_pr_not_in_the_queue() {
    let pr = Pr {
        auto: true,
        queued: false,
        queue: queue(None, "", json!([])),
        joined: None,
        queue_fails: false,
    };
    let r = run("hold-armed", &pr, &["pr-hold", "7"]);
    assert_eq!(r.code, 0, "{}", r.why());
    assert!(r.called("--disable-auto"), "{}", r.why());
    assert!(!r.called("dequeuePullRequest"), "{}", r.why());
}

#[test]
fn hold_refuses_a_queued_pr_whose_queue_cannot_be_read() {
    let mut pr = queued(behind());
    pr.queue_fails = true;
    let r = run("hold-unread", &pr, &["pr-hold", "7"]);
    assert_eq!(r.code, 1, "{}", r.why());
    assert!(
        r.stderr.contains("could not read the merge queue"),
        "{}",
        r.why()
    );
    assert!(
        !r.called("pr edit") && !r.called("dequeuePullRequest"),
        "{}",
        r.why()
    );
}

#[test]
fn hold_checks_again_just_before_dequeuing() {
    // Not queued at the first read; behind the head by the time it would dequeue.
    let pr = Pr {
        auto: true,
        queued: false,
        queue: queue(None, "", json!([])),
        joined: Some(behind()),
        queue_fails: false,
    };
    let r = run("hold-race", &pr, &["pr-hold", "7"]);
    assert_eq!(r.code, 1, "{}", r.why());
    assert!(!r.called("dequeuePullRequest"), "{}", r.why());
    assert!(r.stderr.contains("is NOT held"), "{}", r.why());
    // The label it added is taken off again.
    assert!(r.called("--remove-label"), "{}", r.why());
    assert_eq!(r.file("labelled").trim(), "false");
}

// --- pr-update-branch ----------------------------------------------------

#[test]
fn update_branch_refuses_a_healthy_pr_behind_the_head() {
    let r = run("ub-behind", &queued(behind()), &["pr-update-branch", "7"]);
    assert_eq!(r.code, 1, "{}", r.why());
    assert!(
        r.stderr.contains("pr-update-branch 7 --force --reason"),
        "{}",
        r.why()
    );
    assert!(!r.called("pr update-branch"), "{}", r.why());
}

#[test]
fn update_branch_force_runs_without_the_guards_flags_and_posts_why() {
    let r = run(
        "ub-force",
        &queued(behind()),
        &[
            "pr-update-branch",
            "7",
            "--rebase",
            "--force",
            "--reason",
            "needs main's fix",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.why());
    assert_eq!(
        r.file("updated").trim(),
        "pr update-branch 7 --rebase",
        "{}",
        r.why()
    );
    let c = r.file("comment");
    assert!(
        c.contains("needs main's fix") && c.contains("position 2 of 3"),
        "{c}"
    );
}

#[test]
fn update_branch_allows_the_head_a_failed_group_and_a_pr_not_queued() {
    let cases = [
        ("ub-head", queue(Some(1), "AWAITING_CHECKS", json!([]))),
        ("ub-unmergeable", queue(Some(2), "UNMERGEABLE", json!([]))),
        ("ub-red", red_check()),
        ("ub-none", queue(None, "", json!([]))),
    ];
    for (tag, q) in cases {
        let r = run(tag, &queued(q), &["pr-update-branch", "7"]);
        assert_eq!(r.code, 0, "{tag}: {}", r.why());
        assert_eq!(r.file("updated").trim(), "pr update-branch 7", "{tag}");
        assert!(r.file("comment").is_empty(), "{tag}");
    }
}

#[test]
fn update_branch_with_an_unreadable_queue_decides_from_the_prs_own_entry() {
    let mut pr = queued(behind());
    pr.queue_fails = true;
    pr.queued = false;
    let r = run("ub-unread-out", &pr, &["pr-update-branch", "7"]);
    assert_eq!(r.code, 0, "{}", r.why());
    assert!(r.called("pr update-branch"), "{}", r.why());

    pr.queued = true;
    let r = run("ub-unread-in", &pr, &["pr-update-branch", "7"]);
    assert_eq!(r.code, 1, "{}", r.why());
    assert!(!r.called("pr update-branch"), "{}", r.why());

    let r = run(
        "ub-unread-force",
        &pr,
        &["pr-update-branch", "7", "--force", "--reason", "r"],
    );
    assert_eq!(r.code, 0, "{}", r.why());
    assert!(
        r.file("comment").contains("could not be read"),
        "{}",
        r.why()
    );
}
