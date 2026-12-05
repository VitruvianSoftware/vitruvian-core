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

//! prune-agent-branches — delete agent branches on GitHub whose work is
//! already on main (.github/workflows/prune-agent-branches.yaml, daily).
//!
//! Why: agents in Claude Code cloud sessions cannot delete a branch
//! themselves. Their proxy refuses GitHub's App token endpoint, so
//! `//tools/agent-app branch-delete` cannot mint a token there, and a raw
//! `gh api` write is refused by agent-guard. Landed `claude/**` branches
//! piled up until someone deleted them by hand in the GitHub UI.
//!
//! It DELETES, so a branch is deleted only when every answer is "yes":
//!   1. It is `claude/<topic>` or `agent/<name>/<topic>`.
//!   2. It has no open pull request.
//!   3. `//tools/landed --remote-branch` proves its work is on main (its tip
//!      is on main, merging it would change nothing, or its PR merged with
//!      that tip). Work that only looks abandoned is kept.
//!   4. Its tip commit is at least MIN_AGE_HOURS old (default 24), so a
//!      branch pushed a moment ago with nothing on it yet is left alone.
//!   5. It still points at the commit checked in 3, read again just before
//!      the delete.
//! Anything that cannot be determined (an API error, a failed fetch) keeps
//! the branch.
//!
//! Env: REPO (owner/name), LANDED (path to the landed binary), GH_TOKEN (for
//! gh, and git through the checkout's credentials), DRY_RUN=1 to report
//! without deleting, MIN_AGE_HOURS, GITHUB_STEP_SUMMARY (optional). Uses
//! `git` in a checkout whose origin is REPO and `gh api` (REST only).
//! Exits 1 only when a delete was attempted and failed.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// The branch prefixes this tool may ever delete.
pub const PATTERNS: [&str; 2] = ["claude/*", "agent/*"];

/// Step 1: is this a branch name this tool may delete?
pub fn is_agent_branch(b: &str) -> bool {
    let ok_chars = b
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c));
    if !ok_chars || b.contains("..") || b.ends_with('/') {
        return false;
    }
    if let Some(topic) = b.strip_prefix("claude/") {
        return !topic.is_empty();
    }
    if let Some(rest) = b.strip_prefix("agent/") {
        return matches!(rest.split_once('/'), Some((n, t)) if !n.is_empty() && !t.is_empty());
    }
    false
}

/// `git ls-remote --heads` output: (sha, branch) for each agent branch.
pub fn parse_heads(out: &str) -> Vec<(String, String)> {
    out.lines()
        .filter_map(|l| {
            let (sha, r) = l.split_once('\t')?;
            let b = r.strip_prefix("refs/heads/")?;
            is_agent_branch(b).then(|| (sha.to_string(), b.to_string()))
        })
        .collect()
}

/// Why a branch was kept, or that it goes.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Delete,
    Keep(String),
}

fn run(cmd: &mut Command) -> (bool, String, String) {
    match cmd.stdin(Stdio::null()).output() {
        Ok(o) => (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).trim().to_string(),
            String::from_utf8_lossy(&o.stderr).trim().to_string(),
        ),
        Err(e) => (false, String::new(), e.to_string()),
    }
}

fn git(args: &[&str]) -> (bool, String, String) {
    run(Command::new("git").args(args))
}

fn gh(args: &[&str]) -> (bool, String, String) {
    run(Command::new("gh").args(args))
}

/// The branch's tip on origin now, or None if it is gone or unreadable.
fn remote_tip(b: &str) -> Option<String> {
    let (ok, out, _) = git(&["ls-remote", "origin", &format!("refs/heads/{b}")]);
    if !ok {
        return None;
    }
    out.split('\t')
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

struct Cfg {
    repo: String,
    owner: String,
    landed: String,
    min_age_secs: u64,
    now: u64,
}

impl Cfg {
    fn judge(&self, sha: &str, b: &str) -> Verdict {
        // 2. No open pull request.
        let q = format!(
            "repos/{}/pulls?state=open&head={}:{}",
            self.repo, self.owner, b
        );
        match gh(&["api", &q, "--jq", "length"]) {
            (true, n, _) if n == "0" => {}
            (true, n, _) if n.parse::<u64>().is_ok() => {
                return Verdict::Keep("it has an open pull request".into())
            }
            (_, _, e) => return Verdict::Keep(format!("could not list its pull requests: {e}")),
        }
        // 3. Its work is on main. landed fetches the branch to origin/<b>.
        let (landed, _, why) = run(Command::new(&self.landed).args(["--remote-branch", b]));
        if !landed {
            let why = why
                .lines()
                .next()
                .unwrap_or("")
                .trim_start_matches("\x1b[31m✗\x1b[0m ");
            return Verdict::Keep(format!("not landed: {why}"));
        }
        // 4. Old enough. The tip landed checked must be the one listed.
        let r = format!("refs/remotes/origin/{b}");
        let (ok, tip, _) = git(&["rev-parse", "--verify", "-q", &r]);
        if !ok || tip != sha {
            return Verdict::Keep("it moved while being checked".into());
        }
        let (ok, ct, _) = git(&["log", "-1", "--format=%ct", sha]);
        let Some(ct) = ct.parse::<u64>().ok().filter(|_| ok) else {
            return Verdict::Keep("could not read its tip's date".into());
        };
        if self.now.saturating_sub(ct) < self.min_age_secs {
            return Verdict::Keep("its tip is newer than the minimum age".into());
        }
        Verdict::Delete
    }
}

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}

pub fn main_with_env() -> i32 {
    let repo = env("REPO");
    let landed = env("LANDED");
    let Some((owner, _)) = repo.split_once('/') else {
        eprintln!("prune-agent-branches: REPO must be owner/name (got '{repo}')");
        return 2;
    };
    if landed.is_empty() {
        eprintln!("prune-agent-branches: LANDED (path to //tools/landed) is not set");
        return 2;
    }
    let dry = env("DRY_RUN") == "1";
    let hours: u64 = env("MIN_AGE_HOURS").parse().unwrap_or(24);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let cfg = Cfg {
        repo: repo.clone(),
        owner: owner.to_string(),
        landed,
        min_age_secs: hours * 3600,
        now,
    };

    let mut args = vec!["ls-remote", "--heads", "origin"];
    args.extend(PATTERNS);
    let (ok, heads, e) = git(&args);
    if !ok {
        eprintln!("prune-agent-branches: could not list origin's branches: {e}");
        return 1;
    }
    let branches = parse_heads(&heads);
    let mut report = Vec::new();
    let mut failed = false;
    for (sha, b) in &branches {
        let line = match cfg.judge(sha, b) {
            Verdict::Keep(why) => format!("kept     {b}: {why}"),
            Verdict::Delete if dry => format!("would delete {b} ({})", &sha[..sha.len().min(9)]),
            Verdict::Delete => {
                // 5. Still the same commit, read again just before deleting.
                if remote_tip(b).as_deref() != Some(sha.as_str()) {
                    format!("kept     {b}: it moved since it was checked")
                } else {
                    let path = format!("repos/{repo}/git/refs/heads/{b}");
                    match gh(&["api", "-X", "DELETE", &path, "--silent"]) {
                        (true, _, _) => format!("deleted  {b} ({})", &sha[..sha.len().min(9)]),
                        (false, _, e) => {
                            failed = true;
                            format!("FAILED   {b}: the delete was refused: {e}")
                        }
                    }
                }
            }
        };
        println!("{line}");
        report.push(line);
    }
    if branches.is_empty() {
        println!("no agent branches on origin");
    }
    let summary = env("GITHUB_STEP_SUMMARY");
    if !summary.is_empty() {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&summary)
        {
            let mode = if dry { " (dry run)" } else { "" };
            let _ = writeln!(
                f,
                "### Agent branches{mode}\n\n```\n{}\n```",
                report.join("\n")
            );
        }
    }
    i32::from(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_agent_branches_qualify() {
        for b in [
            "claude/x",
            "claude/fix-1.2",
            "agent/wren/topic",
            "agent/atlas/a/b",
        ] {
            assert!(is_agent_branch(b), "{b}");
        }
        for b in [
            "main",
            "claude/",
            "agent/wren",
            "agent//t",
            "agent/wren/",
            "feature/x",
            "claude/a..b",
            "claude/a b",
            "gh-readonly-queue/main/pr-1-abc",
            "claudex/y",
        ] {
            assert!(!is_agent_branch(b), "{b}");
        }
    }

    #[test]
    fn parse_heads_keeps_agent_branches_only() {
        let out = "aaa\trefs/heads/claude/x\nbbb\trefs/heads/main\nccc\trefs/heads/agent/wren/t\nddd\trefs/tags/v1\n";
        assert_eq!(
            parse_heads(out),
            vec![
                ("aaa".to_string(), "claude/x".to_string()),
                ("ccc".to_string(), "agent/wren/t".to_string())
            ]
        );
    }
}
