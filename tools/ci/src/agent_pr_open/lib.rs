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

//! agent-pr-open — open the pull request for an agent's branch when it has
//! none (.github/workflows/agent-pr-open.yaml).
//!
//! Why: an agent in a cloud session can push (//tools/git:push), but opening a
//! PR needs a GitHub App key it does not hold (//tools/agent-app pr-create)
//! or a raw `gh api` write that agent-guard refuses. So the push is the
//! trigger: the workflow runs this with a short-lived App token narrowed to
//! pull-requests access, and the session never holds a key.
//!
//! Decides, in order, and opens a PR only when every answer is "yes":
//!   1. Is BRANCH an agent branch? `agent/<name>/<topic>` with <name> a row
//!      of tools/agent-app/agents.tsv, or `claude/<topic>` (Claude Code cloud
//!      sessions, whose branch names the harness picks).
//!   2. Has it commits that BASE lacks?
//!   3. Has it no open PR, and none that a person closed without merging?
//!      A closed one is left closed: to try again, push to a new branch.
//! The title is the oldest new commit's subject; the description is the
//! commit message(s), then a line saying who the PR was opened for.
//!
//! Env: REPO (owner/name), BRANCH, BASE (default main), AGENTS_TSV (path),
//! GH_TOKEN (for gh). Uses `git` in the checkout (origin/BASE must exist) and
//! `gh api` (REST only). Exits 0 when there is nothing to do.

use shell_compat::{capture, cat, env_or_empty, err, os, out};
use std::process::Command;

/// Who a PR is opened for, from the branch name.
#[derive(Debug, PartialEq)]
pub enum Opener {
    Agent(String),
    ClaudeCode,
}

impl Opener {
    fn describe(&self) -> String {
        match self {
            Opener::Agent(name) => format!("agent `{name}`"),
            Opener::ClaudeCode => "a Claude Code cloud session".to_string(),
        }
    }
}

/// The agent names in agents.tsv: the first field of every row that is not
/// blank or a `#` comment.
pub fn agent_names(tsv: &str) -> Vec<String> {
    tsv.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split('\t').next())
        .map(str::to_string)
        .collect()
}

/// Step 1: whose branch is this, or why it is not one to open a PR for.
pub fn classify(branch: &str, agents: &[String]) -> Result<Opener, String> {
    if let Some(rest) = branch.strip_prefix("agent/") {
        let (name, topic) = rest.split_once('/').unwrap_or((rest, ""));
        if topic.is_empty() {
            return Err(format!(
                "'{branch}' has no topic: agent branches are agent/<name>/<topic>"
            ));
        }
        if !agents.iter().any(|a| a == name) {
            return Err(format!(
                "'{name}' is not an agent in tools/agent-app/agents.tsv"
            ));
        }
        return Ok(Opener::Agent(name.to_string()));
    }
    if let Some(topic) = branch.strip_prefix("claude/") {
        if topic.is_empty() {
            return Err(format!("'{branch}' has no topic"));
        }
        return Ok(Opener::ClaudeCode);
    }
    Err(format!("'{branch}' is not an agent branch"))
}

/// Step 3's answer about the PRs GitHub already has for the branch.
#[derive(Debug, PartialEq)]
pub enum Existing {
    None,
    Open(String),
    ClosedUnmerged(String),
}

/// Reads `number<TAB>state<TAB>merged_at` lines (merged_at empty when not
/// merged). An open PR wins over a closed one; merged PRs are history and
/// do not stop a new PR for new commits on the same branch.
pub fn existing(lines: &str) -> Existing {
    let mut closed = None;
    for l in lines.lines() {
        let mut f = l.split('\t');
        let (num, state, merged) = (
            f.next().unwrap_or("").trim(),
            f.next().unwrap_or("").trim(),
            f.next().unwrap_or("").trim(),
        );
        if num.is_empty() {
            continue;
        }
        match state {
            "open" => return Existing::Open(num.to_string()),
            "closed" if merged.is_empty() && closed.is_none() => {
                closed = Some(num.to_string());
            }
            _ => {}
        }
    }
    match closed {
        Some(n) => Existing::ClosedUnmerged(n),
        None => Existing::None,
    }
}

/// The commit messages in `git log --reverse --format=%B%x1e` output, oldest
/// first, blank ones dropped.
pub fn messages(log: &str) -> Vec<String> {
    log.split('\u{1e}')
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .collect()
}

fn split_message(m: &str) -> (&str, &str) {
    let (subject, body) = m.split_once('\n').unwrap_or((m, ""));
    (subject.trim(), body.trim())
}

/// The PR's title and description from the branch's new commits (oldest
/// first): one commit gives its own message, several list their subjects and
/// then each message in full.
pub fn title_body(msgs: &[String], opener: &Opener, branch: &str) -> (String, String) {
    let (first_subject, first_body) = split_message(&msgs[0]);
    let title = if first_subject.is_empty() {
        branch.to_string()
    } else {
        first_subject.to_string()
    };
    let mut body = String::new();
    if msgs.len() == 1 {
        body.push_str(first_body);
    } else {
        body.push_str(&format!("This branch has {} commits:\n\n", msgs.len()));
        for m in msgs {
            body.push_str(&format!("- {}\n", split_message(m).0));
        }
        for m in msgs {
            let (s, b) = split_message(m);
            body.push_str(&format!("\n### {s}\n"));
            if !b.is_empty() {
                body.push_str(&format!("\n{b}\n"));
            }
        }
    }
    let body = format!(
        "{}\n\n---\n_Opened automatically by `agent-pr-open.yaml` for {} after a push to `{branch}`. \
The title and description come from the branch's commits._\n",
        body.trim_end(),
        opener.describe()
    );
    (title, body.trim_start().to_string())
}

fn s(v: Vec<u8>) -> String {
    String::from_utf8_lossy(&v).into_owned()
}

fn need(name: &str) -> Result<String, i32> {
    let v = s(env_or_empty(name));
    if v.is_empty() {
        err(format!("agent-pr-open: {name} must be set\n").as_bytes());
        return Err(1);
    }
    Ok(v)
}

pub fn run(_args: &[Vec<u8>]) -> i32 {
    match run_inner() {
        Ok(()) => 0,
        Err(rc) => rc,
    }
}

fn run_inner() -> Result<(), i32> {
    let repo = need("REPO")?;
    let branch = need("BRANCH")?;
    let agents_tsv = need("AGENTS_TSV")?;
    let base = match s(env_or_empty("BASE")) {
        b if b.is_empty() => "main".to_string(),
        b => b,
    };

    let tsv = std::fs::read_to_string(&agents_tsv).map_err(|e| {
        err(format!("agent-pr-open: cannot read {agents_tsv}: {e}\n").as_bytes());
        1
    })?;
    let opener = match classify(&branch, &agent_names(&tsv)) {
        Ok(o) => o,
        Err(why) => {
            out(format!("agent-pr-open: nothing to do: {why}\n").as_bytes());
            return Ok(());
        }
    };

    let log = capture(
        1,
        Command::new("git")
            .args(["log", "--reverse", "--format=%B%x1e"])
            .arg(format!("origin/{base}..HEAD")),
    );
    if log.status != 0 {
        err(&cat(&[b"agent-pr-open: git log failed: ", &log.stderr]));
        return Err(1);
    }
    let msgs = messages(&s(log.stdout));
    if msgs.is_empty() {
        out(
            format!("agent-pr-open: nothing to do: '{branch}' has no commits that {base} lacks\n")
                .as_bytes(),
        );
        return Ok(());
    }

    let owner = repo.split('/').next().unwrap_or("");
    let lookup = capture(
        2,
        Command::new("gh")
            .arg("api")
            .arg(format!(
                "repos/{repo}/pulls?head={owner}:{branch}&state=all&per_page=100"
            ))
            .args([
                "--jq",
                r#".[] | "\(.number)\t\(.state)\t\(.merged_at // "")""#,
            ]),
    );
    if lookup.status != 0 {
        err(&cat(&[
            b"agent-pr-open: could not list the branch's PRs: ",
            &lookup.stderr,
        ]));
        return Err(1);
    }
    match existing(&s(lookup.stdout)) {
        Existing::Open(n) => {
            out(
                format!("agent-pr-open: nothing to do: PR #{n} is already open for '{branch}'\n")
                    .as_bytes(),
            );
            return Ok(());
        }
        Existing::ClosedUnmerged(n) => {
            out(format!(
                "agent-pr-open: nothing to do: PR #{n} for '{branch}' was closed without merging; \
not reopening it. Push to a new branch to open another.\n"
            )
            .as_bytes());
            return Ok(());
        }
        Existing::None => {}
    }

    let (title, body) = title_body(&msgs, &opener, &branch);
    // -f (raw field), never -F: gh reads an -F value that starts with @ from
    // a file, and a commit message is free text.
    let create = capture(
        3,
        Command::new("gh")
            .args(["api", "-X", "POST"])
            .arg(format!("repos/{repo}/pulls"))
            .arg("-f")
            .arg(os(format!("title={title}").as_bytes()))
            .arg("-f")
            .arg(format!("head={branch}"))
            .arg("-f")
            .arg(format!("base={base}"))
            .arg("-f")
            .arg(os(format!("body={body}").as_bytes()))
            .args(["--jq", ".html_url"]),
    );
    if create.status != 0 {
        err(&cat(&[
            b"agent-pr-open: could not open the PR: ",
            &create.stderr,
        ]));
        return Err(1);
    }
    out(&cat(&[b"agent-pr-open: opened ", &create.stdout]));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agents() -> Vec<String> {
        agent_names("# agent\tapp_id\nwren\t1\t2\t3\natlas\t4\t5\t6\n\n")
    }

    #[test]
    fn agent_names_skips_comments_and_blank_lines() {
        assert_eq!(agents(), vec!["wren", "atlas"]);
    }

    #[test]
    fn classify_accepts_known_agents_and_claude_sessions() {
        assert_eq!(
            classify("agent/wren/fix-x", &agents()),
            Ok(Opener::Agent("wren".into()))
        );
        assert_eq!(
            classify("claude/fervent-rubin-7j1g0k", &agents()),
            Ok(Opener::ClaudeCode)
        );
    }

    #[test]
    fn classify_refuses_everything_else() {
        for b in [
            "main",
            "fix/thing",
            "agent/nobody/x",
            "agent/wren",
            "agent/wren/",
            "claude/",
            "image-updates/backstage",
        ] {
            assert!(classify(b, &agents()).is_err(), "{b} should be refused");
        }
    }

    #[test]
    fn existing_prefers_open_ignores_merged_and_keeps_closed() {
        assert_eq!(existing(""), Existing::None);
        assert_eq!(
            existing("12\tclosed\t2026-12-01T00:00:00Z\n"),
            Existing::None
        );
        assert_eq!(
            existing("12\tclosed\t\n"),
            Existing::ClosedUnmerged("12".into())
        );
        assert_eq!(
            existing("12\tclosed\t\n13\topen\t\n"),
            Existing::Open("13".into())
        );
    }

    #[test]
    fn messages_split_on_the_record_separator() {
        let log = "fix(a): one\n\nbody one\n\u{1e}\nfeat(b): two\n\u{1e}\n";
        assert_eq!(
            messages(log),
            vec!["fix(a): one\n\nbody one", "feat(b): two"]
        );
    }

    #[test]
    fn one_commit_gives_its_own_title_and_body() {
        let (t, b) = title_body(
            &["fix(x): do it\n\nBecause.\n\nCo-Authored-By: Y".into()],
            &Opener::ClaudeCode,
            "claude/x",
        );
        assert_eq!(t, "fix(x): do it");
        assert!(
            b.starts_with("Because.\n\nCo-Authored-By: Y\n\n---\n"),
            "{b}"
        );
        assert!(
            b.contains("for a Claude Code cloud session after a push to `claude/x`"),
            "{b}"
        );
    }

    #[test]
    fn several_commits_list_their_subjects_oldest_first() {
        let msgs = vec![
            "fix(a): first\n\nwhy a".to_string(),
            "test(a): second".to_string(),
        ];
        let (t, b) = title_body(&msgs, &Opener::Agent("wren".into()), "agent/wren/a");
        assert_eq!(t, "fix(a): first");
        assert!(
            b.starts_with("This branch has 2 commits:\n\n- fix(a): first\n- test(a): second\n"),
            "{b}"
        );
        assert!(b.contains("### fix(a): first\n\nwhy a\n"), "{b}");
        assert!(b.contains("for agent `wren`"), "{b}");
    }
}
