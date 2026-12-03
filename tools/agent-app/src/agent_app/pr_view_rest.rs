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

//! `read pr view` over the REST API, for where GitHub GraphQL is refused.
//!
//! `gh pr view` is GraphQL-only. Claude Code cloud sessions reach GitHub
//! through a proxy that refuses GraphQL, so there `gh pr view` always fails.
//! When it does, agent-app answers the same question from REST: the pull
//! request, plus its reviews, comments and check runs when asked for. This
//! module holds the pure parts (arguments, which endpoints, the mapping onto
//! `gh`'s field names, the text view); `mod.rs` does the fetching.
//!
//! Fields come back under `gh pr view --json` names and shapes, keys sorted as
//! `gh` sorts them. A field only GraphQL knows (`mergeQueueEntry`,
//! `reviewDecision`, ...) is refused by name rather than guessed.

use serde_json::{json, Map, Value};

/// `pr view` arguments the REST view understands.
#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub selector: Option<String>,
    pub repo: Option<String>,
    pub json: Option<Vec<String>>,
    pub jq: Option<String>,
    pub comments: bool,
}

/// Which pull request: by number, or by its head branch.
#[derive(Debug, PartialEq)]
pub enum Selector {
    Number(u64),
    Branch(String),
}

/// The pull request to fetch. `repo: None` means the current repository,
/// which `gh api` resolves from its `{owner}/{repo}` placeholders.
#[derive(Debug, PartialEq)]
pub struct Target {
    pub repo: Option<String>,
    pub sel: Selector,
}

/// Fields the REST view can fill, under `gh pr view --json` names.
pub const SUPPORTED: &[&str] = &[
    "additions",
    "assignees",
    "author",
    "autoMergeRequest",
    "baseRefName",
    "body",
    "changedFiles",
    "closed",
    "closedAt",
    "comments",
    "createdAt",
    "deletions",
    "headRefName",
    "headRefOid",
    "headRepositoryOwner",
    "id",
    "isCrossRepository",
    "isDraft",
    "labels",
    "latestReviews",
    "maintainerCanModify",
    "mergeCommit",
    "mergeStateStatus",
    "mergeable",
    "mergedAt",
    "mergedBy",
    "milestone",
    "number",
    "reviewRequests",
    "reviews",
    "state",
    "statusCheckRollup",
    "title",
    "updatedAt",
    "url",
];

/// Fields only GraphQL can answer; refused by name so nobody gets a guess.
pub const GRAPHQL_ONLY: &[&str] = &[
    "mergeQueueEntry",
    "reviewDecision",
    "projectCards",
    "projectItems",
    "potentialMergeCommit",
];

fn value_of(args: &[String], i: usize, flag: &str) -> Result<String, String> {
    args.get(i + 1)
        .filter(|v| !v.is_empty())
        .cloned()
        .ok_or_else(|| format!("{flag} needs a value"))
}

/// Parse the arguments after `pr view`. Anything the REST view cannot honour
/// (`--template`, `--web`, an unknown flag) is refused, not ignored.
pub fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut i = 0;
    while i < args.len() {
        let s = args[i].as_str();
        let (flag, inline) = match s.split_once('=') {
            Some((f, v)) if f.starts_with('-') => (f, Some(v.to_string())),
            _ => (s, None),
        };
        let take = |a_i: &mut usize| -> Result<String, String> {
            match &inline {
                Some(v) if !v.is_empty() => {
                    *a_i += 1;
                    Ok(v.clone())
                }
                Some(_) => Err(format!("{flag} needs a value")),
                None => {
                    let v = value_of(args, *a_i, flag)?;
                    *a_i += 2;
                    Ok(v)
                }
            }
        };
        match flag {
            "--repo" | "-R" => a.repo = Some(take(&mut i)?),
            "--json" => {
                let v = take(&mut i)?;
                let fields: Vec<String> = v
                    .split(',')
                    .map(str::trim)
                    .filter(|f| !f.is_empty())
                    .map(str::to_string)
                    .collect();
                if fields.is_empty() {
                    return Err("--json needs a list of fields".into());
                }
                a.json = Some(fields);
            }
            "--jq" | "-q" => a.jq = Some(take(&mut i)?),
            "--comments" | "-c" if inline.is_none() => {
                a.comments = true;
                i += 1;
            }
            _ if s.starts_with('-') => {
                return Err(format!(
                    "{flag} is not supported when pr view falls back to REST \
                     (supported: --repo, --json, --jq, --comments)"
                ));
            }
            _ => {
                if a.selector.is_some() {
                    return Err(format!("pr view takes one pull request, got a second: {s}"));
                }
                a.selector = Some(s.to_string());
                i += 1;
            }
        }
    }
    if a.jq.is_some() && a.json.is_none() {
        return Err("cannot use --jq without specifying --json".into());
    }
    if let Some(fields) = &a.json {
        check_fields(fields)?;
    }
    Ok(a)
}

/// Refuse any field the REST view cannot fill, naming the reason.
pub fn check_fields(fields: &[String]) -> Result<(), String> {
    for f in fields {
        if GRAPHQL_ONLY.contains(&f.as_str()) {
            return Err(format!(
                "field {f} needs GitHub GraphQL, which is refused here; \
                 the REST view can't answer it"
            ));
        }
        if !SUPPORTED.contains(&f.as_str()) {
            return Err(format!(
                "unknown or unsupported field {f} in the REST view; supported: {}",
                SUPPORTED.join(", ")
            ));
        }
    }
    Ok(())
}

/// Which pull request the arguments name. A URL carries its own repository;
/// `#N` and `N` are numbers; anything else is a head branch; nothing at all is
/// the current branch (`current_branch`).
pub fn target(a: &Args, current_branch: impl FnOnce() -> Option<String>) -> Result<Target, String> {
    let number = |s: &str| s.strip_prefix('#').unwrap_or(s).parse::<u64>().ok();
    let Some(sel) = a.selector.as_deref() else {
        let b = current_branch()
            .filter(|b| !b.is_empty())
            .ok_or("no pull request given and not on a branch")?;
        return Ok(Target {
            repo: a.repo.clone(),
            sel: Selector::Branch(b),
        });
    };
    for prefix in ["https://github.com/", "http://github.com/"] {
        if let Some(rest) = sel.strip_prefix(prefix) {
            let parts: Vec<&str> = rest.split('/').collect();
            if parts.len() >= 4 && parts[2] == "pull" {
                if let Some(n) = number(parts[3]) {
                    return Ok(Target {
                        repo: Some(format!("{}/{}", parts[0], parts[1])),
                        sel: Selector::Number(n),
                    });
                }
            }
            return Err(format!("not a pull request URL: {sel}"));
        }
    }
    let sel = match number(sel) {
        Some(n) => Selector::Number(n),
        None => Selector::Branch(sel.to_string()),
    };
    Ok(Target {
        repo: a.repo.clone(),
        sel,
    })
}

/// `owner/repo` for REST paths, or `gh api`'s placeholders for the current one.
pub fn repo_path(t: &Target) -> String {
    t.repo.clone().unwrap_or_else(|| "{owner}/{repo}".into())
}

/// Percent-encode a branch name for a query string.
pub fn query_escape(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// The REST path that finds a branch's pull request (newest first, any state).
pub fn branch_lookup_path(t: &Target, branch: &str) -> String {
    let repo = repo_path(t);
    // The owner is a GitHub login or gh's `{owner}` placeholder, which gh
    // only substitutes unescaped; logins need no escaping.
    let owner = repo.split('/').next().unwrap_or("{owner}");
    format!(
        "repos/{repo}/pulls?head={owner}:{}&state=all&per_page=1",
        query_escape(branch)
    )
}

/// Which extra endpoints a view needs, beyond the pull request itself.
#[derive(Debug, Default, PartialEq)]
pub struct Needs {
    pub reviews: bool,
    pub comments: bool,
    pub checks: bool,
}

pub fn needs(a: &Args) -> Needs {
    match &a.json {
        Some(f) => {
            let has = |n: &str| f.iter().any(|x| x == n);
            Needs {
                reviews: has("reviews") || has("latestReviews"),
                comments: has("comments"),
                checks: has("statusCheckRollup"),
            }
        }
        // The text view lists reviewers, and comments with --comments.
        None => Needs {
            reviews: true,
            comments: a.comments,
            checks: false,
        },
    }
}

/// What was fetched: the pull request, and each extra list when needed.
#[derive(Debug, Default)]
pub struct Fetched {
    pub pr: Value,
    pub reviews: Option<Value>,
    pub comments: Option<Value>,
    pub checks: Option<Value>,
}

fn upper(v: &Value) -> Value {
    match v.as_str() {
        Some(s) => Value::String(s.to_ascii_uppercase()),
        None => Value::String(String::new()),
    }
}

fn user(v: &Value) -> Value {
    if !v.is_object() {
        return Value::Null;
    }
    json!({
        "id": v["node_id"],
        "is_bot": v["type"] == "Bot",
        "login": v["login"],
    })
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn review(r: &Value) -> Value {
    json!({
        "author": {"login": r["user"]["login"]},
        "authorAssociation": r["author_association"],
        "body": r["body"],
        "commit": {"oid": r["commit_id"]},
        "id": r["node_id"],
        "state": r["state"],
        "submittedAt": r["submitted_at"],
    })
}

/// The latest submitted review of each reviewer, oldest first, as GraphQL's
/// `latestReviews` has it. Pending reviews are not submitted, so not counted.
pub fn latest_reviews(reviews: &[Value]) -> Vec<Value> {
    let mut last: Vec<(String, usize)> = Vec::new();
    for (i, r) in reviews.iter().enumerate() {
        if r["state"] == "PENDING" {
            continue;
        }
        let login = r["user"]["login"].as_str().unwrap_or("").to_string();
        match last.iter_mut().find(|(l, _)| *l == login) {
            Some(slot) => slot.1 = i,
            None => last.push((login, i)),
        }
    }
    let mut idx: Vec<usize> = last.into_iter().map(|(_, i)| i).collect();
    idx.sort_unstable();
    idx.into_iter().map(|i| review(&reviews[i])).collect()
}

fn missing(what: &str) -> String {
    format!("internal: {what} was not fetched")
}

/// One field, under its `gh pr view --json` name and shape.
pub fn field(name: &str, f: &Fetched) -> Result<Value, String> {
    let pr = &f.pr;
    let merged = !pr["merged_at"].is_null();
    Ok(match name {
        "additions" => pr["additions"].clone(),
        "assignees" => Value::Array(
            list(&pr["assignees"])
                .iter()
                .map(|u| json!({"id": u["node_id"], "login": u["login"]}))
                .collect(),
        ),
        "author" => user(&pr["user"]),
        "autoMergeRequest" => {
            let am = &pr["auto_merge"];
            if am.is_object() {
                json!({
                    "commitBody": am["commit_message"],
                    "commitHeadline": am["commit_title"],
                    "enabledBy": {"login": am["enabled_by"]["login"]},
                    "mergeMethod": upper(&am["merge_method"]),
                })
            } else {
                Value::Null
            }
        }
        "baseRefName" => pr["base"]["ref"].clone(),
        "body" => match &pr["body"] {
            Value::Null => Value::String(String::new()),
            b => b.clone(),
        },
        "changedFiles" => pr["changed_files"].clone(),
        "closed" => Value::Bool(pr["state"] == "closed"),
        "closedAt" => pr["closed_at"].clone(),
        "comments" => {
            let c = f.comments.as_ref().ok_or_else(|| missing("comments"))?;
            Value::Array(
                list(c)
                    .iter()
                    .map(|c| {
                        json!({
                            "author": {"login": c["user"]["login"]},
                            "authorAssociation": c["author_association"],
                            "body": c["body"],
                            "createdAt": c["created_at"],
                            "id": c["node_id"],
                            "url": c["html_url"],
                        })
                    })
                    .collect(),
            )
        }
        "createdAt" => pr["created_at"].clone(),
        "deletions" => pr["deletions"].clone(),
        "headRefName" => pr["head"]["ref"].clone(),
        "headRefOid" => pr["head"]["sha"].clone(),
        "headRepositoryOwner" => {
            let o = &pr["head"]["repo"]["owner"];
            if o.is_object() {
                json!({"id": o["node_id"], "login": o["login"]})
            } else {
                Value::Null
            }
        }
        "id" => pr["node_id"].clone(),
        "isCrossRepository" => {
            Value::Bool(pr["head"]["repo"]["full_name"] != pr["base"]["repo"]["full_name"])
        }
        "isDraft" => Value::Bool(pr["draft"].as_bool().unwrap_or(false)),
        "labels" => Value::Array(
            list(&pr["labels"])
                .iter()
                .map(|l| {
                    json!({
                        "color": l["color"],
                        "description": match &l["description"] {
                            Value::Null => Value::String(String::new()),
                            d => d.clone(),
                        },
                        "id": l["node_id"],
                        "name": l["name"],
                    })
                })
                .collect(),
        ),
        "latestReviews" => {
            let r = f.reviews.as_ref().ok_or_else(|| missing("reviews"))?;
            Value::Array(latest_reviews(list(r)))
        }
        "maintainerCanModify" => {
            Value::Bool(pr["maintainer_can_modify"].as_bool().unwrap_or(false))
        }
        "mergeCommit" => match (&pr["merge_commit_sha"], merged) {
            (Value::String(s), true) => json!({"oid": s}),
            _ => Value::Null,
        },
        "mergeStateStatus" => upper(&pr["mergeable_state"]),
        "mergeable" => Value::String(
            match pr["mergeable"].as_bool() {
                Some(true) => "MERGEABLE",
                Some(false) => "CONFLICTING",
                None => "UNKNOWN",
            }
            .into(),
        ),
        "mergedAt" => pr["merged_at"].clone(),
        "mergedBy" => user(&pr["merged_by"]),
        "milestone" => {
            let m = &pr["milestone"];
            if m.is_object() {
                json!({
                    "description": m["description"],
                    "dueOn": m["due_on"],
                    "number": m["number"],
                    "title": m["title"],
                })
            } else {
                Value::Null
            }
        }
        "number" => pr["number"].clone(),
        "reviewRequests" => {
            let mut v: Vec<Value> = list(&pr["requested_reviewers"])
                .iter()
                .map(|u| json!({"__typename": "User", "login": u["login"]}))
                .collect();
            v.extend(
                list(&pr["requested_teams"])
                    .iter()
                    .map(|t| json!({"__typename": "Team", "name": t["name"], "slug": t["slug"]})),
            );
            Value::Array(v)
        }
        "reviews" => {
            let r = f.reviews.as_ref().ok_or_else(|| missing("reviews"))?;
            Value::Array(list(r).iter().map(review).collect())
        }
        "state" => Value::String(if merged {
            "MERGED".into()
        } else {
            pr["state"].as_str().unwrap_or("").to_ascii_uppercase()
        }),
        "statusCheckRollup" => {
            let c = f.checks.as_ref().ok_or_else(|| missing("check runs"))?;
            Value::Array(
                list(&c["check_runs"])
                    .iter()
                    .map(|r| {
                        json!({
                            "__typename": "CheckRun",
                            "completedAt": r["completed_at"],
                            "conclusion": upper(&r["conclusion"]),
                            "detailsUrl": r["details_url"],
                            "name": r["name"],
                            "startedAt": r["started_at"],
                            "status": upper(&r["status"]),
                        })
                    })
                    .collect(),
            )
        }
        "title" => pr["title"].clone(),
        "updatedAt" => pr["updated_at"].clone(),
        "url" => pr["html_url"].clone(),
        other => return Err(format!("unsupported field {other}")),
    })
}

/// The `--json` object: the requested fields, keys sorted as `gh` sorts them.
pub fn render_json(fields: &[String], f: &Fetched) -> Result<Value, String> {
    let mut sorted: Vec<&String> = fields.iter().collect();
    sorted.sort();
    sorted.dedup();
    let mut m = Map::new();
    for name in sorted {
        m.insert(name.clone(), field(name, f)?);
    }
    Ok(Value::Object(m))
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn review_word(state: &str) -> &'static str {
    match state {
        "APPROVED" => "Approved",
        "CHANGES_REQUESTED" => "Changes requested",
        "COMMENTED" => "Commented",
        "DISMISSED" => "Dismissed",
        _ => "Reviewed",
    }
}

/// The text view, in `gh pr view`'s non-terminal layout: `key:\tvalue` lines,
/// `--`, then the body (and, with comments, each comment after its own `--`).
pub fn render_text(f: &Fetched) -> String {
    let pr = &f.pr;
    let names = |v: &Value, key: &str| -> String {
        list(v)
            .iter()
            .map(|x| s(&x[key]))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut reviewers: Vec<String> = f
        .reviews
        .as_ref()
        .map(|r| {
            latest_reviews(list(r))
                .iter()
                .map(|r| {
                    format!(
                        "{} ({})",
                        s(&r["author"]["login"]),
                        review_word(r["state"].as_str().unwrap_or(""))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    for u in list(&pr["requested_reviewers"]) {
        reviewers.push(format!("{} (Requested)", s(&u["login"])));
    }
    for t in list(&pr["requested_teams"]) {
        reviewers.push(format!("{} (Requested)", s(&t["slug"])));
    }
    let state = field("state", f).map(|v| s(&v)).unwrap_or_default();
    let auto = if pr["auto_merge"].is_object() {
        format!(
            "enabled\t{}",
            s(&pr["auto_merge"]["merge_method"]).to_ascii_lowercase()
        )
    } else {
        "disabled".into()
    };
    let mut o = String::new();
    let mut line = |k: &str, v: String| o.push_str(&format!("{k}:\t{v}\n"));
    line("title", s(&pr["title"]));
    line("state", state);
    line("author", s(&pr["user"]["login"]));
    line("labels", names(&pr["labels"], "name"));
    line("assignees", names(&pr["assignees"], "login"));
    line("reviewers", reviewers.join(", "));
    line("milestone", s(&pr["milestone"]["title"]));
    line("number", s(&pr["number"]));
    line("url", s(&pr["html_url"]));
    line("additions", s(&pr["additions"]));
    line("deletions", s(&pr["deletions"]));
    line("auto-merge", auto);
    o.push_str("--\n");
    o.push_str(&s(&pr["body"]));
    o.push('\n');
    if let Some(c) = &f.comments {
        for c in list(c) {
            o.push_str(&format!(
                "--\nauthor:\t{}\nassociation:\t{}\ncreated:\t{}\n--\n{}\n",
                s(&c["user"]["login"]),
                s(&c["author_association"]).to_ascii_lowercase(),
                s(&c["created_at"]),
                s(&c["body"])
            ));
        }
    }
    o
}

/// True when gh's error says GitHub GraphQL was refused (the cloud proxy's
/// 403), as opposed to any other failure, which must surface as it is.
pub fn graphql_refused(stderr: &[u8]) -> bool {
    let e = String::from_utf8_lossy(stderr);
    e.contains("HTTP 403") && (e.contains("/graphql") || e.contains("GraphQL is not available"))
}
