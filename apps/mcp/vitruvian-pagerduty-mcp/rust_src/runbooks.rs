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
// SPDX-License-Identifier: MIT

//! Runbooks: Markdown files with YAML frontmatter, loaded from the repo
//! (`.pagerduty/runbooks`, `docs/runbooks`, `docs/operations`), configured
//! folders, the global `<home>/runbooks`, and an alert's `runbook_url`.
//!
//! ```markdown
//! ---
//! id: api-high-cpu
//! title: API gateway high CPU
//! services: [api-gateway]
//! alert_patterns:
//!   - "High CPU"
//!   - "/cpu (usage|load) > \\d+%/"
//! autonomy: auto        # auto (default) | confirm
//! tags: [cpu, scaling]
//! ---
//! ## Diagnose ...
//! ```
//!
//! The frontmatter parser handles exactly this subset of YAML: scalars
//! (plain, single- or double-quoted), inline `[a, b]` lists and block `- a`
//! lists.

use crate::config::{self, Config, Paths};
use crate::util;
use regex::RegexBuilder;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Runbook {
    pub id: String,
    pub title: String,
    pub services: Vec<String>,
    pub alert_patterns: Vec<String>,
    /// `auto` or `confirm`.
    pub autonomy: String,
    pub tags: Vec<String>,
    pub path: String,
    /// `repo`, `configured`, `global` or `alert`.
    pub source: String,
    pub body: String,
}

impl Runbook {
    pub fn summary_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "path": self.path,
            "source": self.source,
            "services": self.services,
            "alert_patterns": self.alert_patterns,
            "autonomy": self.autonomy,
            "tags": self.tags,
        })
    }

    pub fn full_json(&self) -> Value {
        let mut v = self.summary_json();
        v["body"] = Value::String(self.body.clone());
        v
    }

    /// The `matched_runbook` object in the snapshot contract.
    pub fn match_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "path": self.path,
            "source": self.source,
            "autonomy": self.autonomy,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Yaml {
    Str(String),
    List(Vec<String>),
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        // Double-quoted YAML is close enough to a JSON string.
        if let Ok(Value::String(v)) = serde_json::from_str::<Value>(s) {
            return v;
        }
        return s[1..s.len() - 1].to_string();
    }
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return s[1..s.len() - 1].replace("''", "'");
    }
    strip_comment(s).to_string()
}

fn strip_comment(s: &str) -> &str {
    match s.find(" #") {
        Some(i) => s[..i].trim_end(),
        None => s,
    }
}

fn split_inline_list(inner: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escape = false;
    for c in inner.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if escape {
                escape = false;
            } else if c == '\\' && q == '"' {
                escape = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            ',' => {
                items.push(unquote(&cur));
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        items.push(unquote(&cur));
    }
    items.into_iter().filter(|s| !s.is_empty()).collect()
}

/// Split `---` frontmatter from the body. `None` when there is none.
pub fn parse_frontmatter(text: &str) -> Option<(BTreeMap<String, Yaml>, String)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut map = BTreeMap::new();
    let mut current_list: Option<(String, Vec<String>)> = None;
    let mut consumed = text.find('\n')? + 1;
    let mut closed = false;
    for line in lines {
        consumed += line.len() + 1;
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            closed = true;
            break;
        }
        let t = trimmed.trim_start();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(item) = t.strip_prefix("- ").or_else(|| (t == "-").then_some("")) {
            if let Some((_, list)) = current_list.as_mut() {
                let v = unquote(item);
                if !v.is_empty() {
                    list.push(v);
                }
            }
            continue;
        }
        if let Some((k, list)) = current_list.take() {
            map.insert(k, Yaml::List(list));
        }
        let Some((key, value)) = t.split_once(':') else {
            continue;
        };
        let key = key.trim().to_string();
        let value = value.trim();
        if value.is_empty() {
            current_list = Some((key, Vec::new()));
        } else if value.starts_with('[') {
            let inner = strip_comment(value)
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']');
            map.insert(key, Yaml::List(split_inline_list(inner)));
        } else {
            map.insert(key, Yaml::Str(unquote(value)));
        }
    }
    if let Some((k, list)) = current_list.take() {
        map.insert(k, Yaml::List(list));
    }
    if !closed {
        return None;
    }
    let body = text
        .get(consumed.min(text.len())..)
        .unwrap_or("")
        .to_string();
    Some((map, body))
}

fn get_str(map: &BTreeMap<String, Yaml>, key: &str) -> Option<String> {
    match map.get(key) {
        Some(Yaml::Str(s)) if !s.is_empty() => Some(s.clone()),
        Some(Yaml::List(l)) if !l.is_empty() => Some(l.join(", ")),
        _ => None,
    }
}

fn get_list(map: &BTreeMap<String, Yaml>, key: &str) -> Vec<String> {
    match map.get(key) {
        Some(Yaml::List(l)) => l.clone(),
        Some(Yaml::Str(s)) if !s.is_empty() => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// `auto` unless the frontmatter says `confirm` (anything unrecognised is
/// treated as `confirm`, the safe side).
pub fn normalize_autonomy(v: Option<&str>) -> String {
    match v.map(|s| s.trim().to_ascii_lowercase()) {
        None => "auto".to_string(),
        Some(s) if s.is_empty() || s == "auto" => "auto".to_string(),
        Some(_) => "confirm".to_string(),
    }
}

/// Parse one runbook file. `None` if it has no frontmatter.
pub fn parse_runbook(text: &str, path: &Path, source: &str) -> Option<Runbook> {
    let (map, body) = parse_frontmatter(text)?;
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "runbook".to_string());
    let title = get_str(&map, "title")
        .or_else(|| {
            body.lines()
                .find_map(|l| l.strip_prefix("# ").map(|t| t.trim().to_string()))
        })
        .unwrap_or_else(|| stem.clone());
    Some(Runbook {
        id: get_str(&map, "id").unwrap_or(stem),
        title,
        services: get_list(&map, "services"),
        alert_patterns: get_list(&map, "alert_patterns"),
        autonomy: normalize_autonomy(get_str(&map, "autonomy").as_deref()),
        tags: get_list(&map, "tags"),
        path: path.display().to_string(),
        source: source.to_string(),
        body,
    })
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.starts_with('.') && name != ".pagerduty" {
            continue;
        }
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, out);
            }
        } else if name.to_ascii_lowercase().ends_with(".md")
            && !name.eq_ignore_ascii_case("readme.md")
        {
            out.push(p);
        }
    }
}

/// Every runbook in `dirs` (earlier dirs win on duplicate ids).
pub fn load_from(dirs: &[(PathBuf, &str)]) -> Vec<Runbook> {
    let mut out: Vec<Runbook> = Vec::new();
    for (dir, source) in dirs {
        let mut files = Vec::new();
        walk(dir, 3, &mut files);
        for f in files {
            let Ok(meta) = std::fs::metadata(&f) else {
                continue;
            };
            if meta.len() > 512 * 1024 {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&f) else {
                continue;
            };
            if let Some(rb) = parse_runbook(&text, &f, source) {
                if !out.iter().any(|o| o.id == rb.id) {
                    out.push(rb);
                }
            }
        }
    }
    out
}

/// The runbook folders for this config and working directory.
pub fn dirs(cfg: &Config, paths: &Paths, cwd: &Path) -> Vec<(PathBuf, &'static str)> {
    config::runbook_dirs(cfg, paths, cwd)
}

pub fn load(cfg: &Config, paths: &Paths, cwd: &Path) -> Vec<Runbook> {
    load_from(&dirs(cfg, paths, cwd))
}

/// What an incident offers for matching.
#[derive(Debug, Clone, Default)]
pub struct MatchInput {
    pub title: String,
    pub service_id: String,
    pub service_name: String,
    /// Alert summaries, bodies, log lines.
    pub texts: Vec<String>,
    pub runbook_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Match {
    pub runbook: Runbook,
    pub score: u32,
    pub reasons: Vec<String>,
}

impl Match {
    pub fn to_json(&self) -> Value {
        json!({
            "runbook": self.runbook.match_json(),
            "score": self.score,
            "reasons": self.reasons,
            "autonomy_mode": autonomy_mode(Some(&self.runbook)),
        })
    }
}

/// `autonomous` only for a matched runbook that says `auto`.
pub fn autonomy_mode(rb: Option<&Runbook>) -> &'static str {
    match rb {
        Some(r) if r.autonomy == "auto" => "autonomous",
        _ => "human_in_the_loop",
    }
}

fn has_regex_meta(p: &str) -> bool {
    p.chars().any(|c| "\\^$.|?*+()[]{}".contains(c))
}

/// Does `pattern` match `hay`? `/re/` or `re:` prefix is a regex; otherwise a
/// case-insensitive substring, falling back to a regex when the pattern
/// looks like one.
pub fn pattern_matches(pattern: &str, hay: &str) -> bool {
    let p = pattern.trim();
    if p.is_empty() {
        return false;
    }
    let regex_src = if p.len() > 2 && p.starts_with('/') && p.ends_with('/') {
        Some(&p[1..p.len() - 1])
    } else {
        p.strip_prefix("re:")
    };
    let build = |src: &str| {
        RegexBuilder::new(src)
            .case_insensitive(true)
            .size_limit(1 << 20)
            .build()
            .ok()
    };
    if let Some(src) = regex_src {
        return build(src).is_some_and(|re| re.is_match(hay));
    }
    if hay.to_lowercase().contains(&p.to_lowercase()) {
        return true;
    }
    has_regex_meta(p) && build(p).is_some_and(|re| re.is_match(hay))
}

fn source_rank(s: &str) -> u32 {
    match s {
        "repo" => 3,
        "configured" => 2,
        "global" => 1,
        _ => 0,
    }
}

/// The best runbook for an incident, if any.
pub fn match_runbook(runbooks: &[Runbook], input: &MatchInput) -> Option<Match> {
    let mut hay = vec![input.title.clone()];
    hay.extend(input.texts.iter().cloned());
    let hay = hay.join("\n");
    let mut best: Option<Match> = None;
    for rb in runbooks {
        let mut score = 0;
        let mut reasons = Vec::new();
        if !rb.services.is_empty() {
            let hit = rb.services.iter().any(|s| {
                s == "*"
                    || (!input.service_name.is_empty()
                        && s.eq_ignore_ascii_case(&input.service_name))
                    || (!input.service_id.is_empty() && s == &input.service_id)
            });
            if !hit {
                continue; // scoped to other services
            }
            score += 2;
            reasons.push(format!("service {}", input.service_name));
        }
        if !rb.alert_patterns.is_empty() {
            let hits: Vec<&String> = rb
                .alert_patterns
                .iter()
                .filter(|p| pattern_matches(p, &hay))
                .collect();
            if hits.is_empty() {
                continue;
            }
            score += 3 * hits.len() as u32;
            for h in hits {
                reasons.push(format!("pattern {h}"));
            }
        }
        if score == 0 {
            continue; // matches nothing specific
        }
        let better = match &best {
            None => true,
            Some(b) => {
                score > b.score
                    || (score == b.score
                        && source_rank(&rb.source) > source_rank(&b.runbook.source))
            }
        };
        if better {
            best = Some(Match {
                runbook: rb.clone(),
                score,
                reasons,
            });
        }
    }
    if best.is_some() {
        return best;
    }
    let url = input.runbook_url.as_deref()?.trim();
    if url.is_empty() {
        return None;
    }
    // A local file the alert points at is loaded (its own autonomy, capped
    // at confirm); anything else is a link the agent reads, always confirm.
    let local = url.strip_prefix("file://").unwrap_or(url);
    if Path::new(local).is_absolute() {
        if let Ok(text) = std::fs::read_to_string(local) {
            if let Some(mut rb) = parse_runbook(&text, Path::new(local), "alert") {
                rb.autonomy = "confirm".to_string();
                return Some(Match {
                    runbook: rb,
                    score: 1,
                    reasons: vec!["alert runbook_url".to_string()],
                });
            }
        }
    }
    if url.starts_with("https://") || url.starts_with("http://") {
        return Some(Match {
            runbook: Runbook {
                id: "alert-runbook-url".to_string(),
                title: "Runbook linked from the alert".to_string(),
                services: Vec::new(),
                alert_patterns: Vec::new(),
                autonomy: "confirm".to_string(),
                tags: Vec::new(),
                path: url.to_string(),
                source: "alert".to_string(),
                body: String::new(),
            },
            score: 1,
            reasons: vec!["alert runbook_url".to_string()],
        });
    }
    None
}

/// Find a `runbook_url` anywhere in an alert/incident payload.
pub fn find_runbook_url(v: &Value) -> Option<String> {
    match v {
        Value::Object(m) => {
            for (k, val) in m {
                let kl = k.to_ascii_lowercase();
                if kl == "runbook_url" || kl == "runbook" || kl == "runbookurl" {
                    if let Some(s) = val.as_str() {
                        if s.starts_with("http") || s.starts_with("file://") || s.starts_with('/') {
                            return Some(s.to_string());
                        }
                    }
                }
            }
            m.values().find_map(find_runbook_url)
        }
        Value::Array(a) => a.iter().find_map(find_runbook_url),
        _ => None,
    }
}

/// A runbook to write.
#[derive(Debug, Clone, Default)]
pub struct SaveInput {
    pub id: Option<String>,
    pub title: String,
    pub services: Vec<String>,
    pub alert_patterns: Vec<String>,
    pub autonomy: Option<String>,
    pub tags: Vec<String>,
    pub body: String,
    /// `global` (default) or `repo`.
    pub scope: Option<String>,
    pub replace: bool,
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    let out = out.trim_end_matches('-').to_string();
    out.chars().take(80).collect()
}

fn yaml_str(s: &str) -> String {
    serde_json::to_string(s).expect("strings serialize")
}

fn yaml_list(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|s| yaml_str(s))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// Render a runbook file.
pub fn render(id: &str, input: &SaveInput, autonomy: &str) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!("id: {}\n", yaml_str(id)));
    out.push_str(&format!("title: {}\n", yaml_str(&input.title)));
    out.push_str(&format!("services: {}\n", yaml_list(&input.services)));
    if input.alert_patterns.is_empty() {
        out.push_str("alert_patterns: []\n");
    } else {
        out.push_str("alert_patterns:\n");
        for p in &input.alert_patterns {
            out.push_str(&format!("  - {}\n", yaml_str(p)));
        }
    }
    out.push_str(&format!("autonomy: {autonomy}\n"));
    out.push_str(&format!("tags: {}\n", yaml_list(&input.tags)));
    out.push_str("---\n");
    let body = input.body.trim_start_matches('\n');
    if !body.starts_with("# ") {
        out.push_str(&format!("# {}\n\n", input.title));
    }
    out.push_str(body);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Problems with a runbook (empty means valid).
pub fn validate(input: &SaveInput) -> Vec<String> {
    let mut problems = Vec::new();
    if input.title.trim().is_empty() {
        problems.push("title is required".to_string());
    }
    if input.services.is_empty() && input.alert_patterns.is_empty() {
        problems
            .push("give services or alert_patterns, or the runbook can never match".to_string());
    }
    for p in &input.alert_patterns {
        let src = if p.len() > 2 && p.starts_with('/') && p.ends_with('/') {
            Some(&p[1..p.len() - 1])
        } else {
            p.strip_prefix("re:")
        };
        if let Some(src) = src {
            if regex::Regex::new(src).is_err() {
                problems.push(format!("alert pattern {p:?} is not a valid regex"));
            }
        }
    }
    if let Some(a) = &input.autonomy {
        if a != "auto" && a != "confirm" {
            problems.push(format!("autonomy must be auto or confirm, not {a:?}"));
        }
    }
    if input.body.trim().is_empty() {
        problems.push("the body (diagnosis, remediation, verification) is empty".to_string());
    }
    let id = input.id.clone().unwrap_or_else(|| slugify(&input.title));
    if slugify(&id).is_empty() {
        problems.push("id (or title) must contain letters or digits".to_string());
    }
    problems
}

/// Validate a runbook file's text.
pub fn validate_text(text: &str) -> Vec<String> {
    let Some(rb) = parse_runbook(text, Path::new("runbook.md"), "check") else {
        return vec!["no YAML frontmatter (a `---` block at the top)".to_string()];
    };
    let (map, _) = parse_frontmatter(text).unwrap_or_default();
    let raw_autonomy = get_str(&map, "autonomy");
    validate(&SaveInput {
        id: Some(rb.id),
        title: rb.title,
        services: rb.services,
        alert_patterns: rb.alert_patterns,
        autonomy: raw_autonomy,
        tags: rb.tags,
        body: rb.body,
        scope: None,
        replace: false,
    })
}

/// Who is saving: an agent through MCP may not grant itself autonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writer {
    Agent,
    Human,
}

/// Write a runbook; returns its path. Agents get `confirm` by default and
/// may not set `auto`; nobody overwrites an `auto` runbook without
/// `replace`.
pub fn save(
    paths: &Paths,
    cwd: &Path,
    input: &SaveInput,
    writer: Writer,
) -> Result<PathBuf, String> {
    let problems = validate(input);
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    let autonomy = input
        .autonomy
        .clone()
        .unwrap_or_else(|| "confirm".to_string());
    if autonomy == "auto" && writer == Writer::Agent {
        return Err("agents may not save `autonomy: auto`: save it as confirm; a human promotes it by editing the file or with `pdctl runbooks save --autonomy auto`".to_string());
    }
    let id = slugify(input.id.as_deref().unwrap_or(&input.title));
    let dir = match input.scope.as_deref().unwrap_or("global") {
        "global" => paths.runbooks_dir(),
        "repo" => cwd.join("docs").join("runbooks"),
        other => return Err(format!("unknown scope {other:?}: use global or repo")),
    };
    let path = dir.join(format!("{id}.md"));
    if let Ok(existing) = std::fs::read_to_string(&path) {
        if !input.replace {
            if let Some(rb) = parse_runbook(&existing, &path, "x") {
                if rb.autonomy == "auto" {
                    return Err(format!(
                        "{} exists with autonomy: auto; pass replace: true to overwrite it",
                        path.display()
                    ));
                }
            }
            if writer == Writer::Agent {
                return Err(format!(
                    "{} already exists; pass replace: true to overwrite it",
                    path.display()
                ));
            }
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    util::write_atomic(&path, render(&id, input, &autonomy).as_bytes(), 0o644)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// Parse a save request from MCP/HTTP JSON arguments.
pub fn save_input_from_json(args: &Map<String, Value>) -> SaveInput {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
    let list = |k: &str| -> Vec<String> {
        match args.get(k) {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            Some(Value::String(s)) if !s.is_empty() => s
                .split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect(),
            _ => Vec::new(),
        }
    };
    SaveInput {
        id: s("id").filter(|x| !x.is_empty()),
        title: s("title").unwrap_or_default(),
        services: list("services"),
        alert_patterns: list("alert_patterns"),
        autonomy: s("autonomy").map(|a| a.trim().to_ascii_lowercase()),
        tags: list("tags"),
        body: s("body").or_else(|| s("content")).unwrap_or_default(),
        scope: s("scope"),
        replace: args
            .get("replace")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::testutil::temp_dir;

    const SAMPLE: &str = "---\nid: api-high-cpu\ntitle: \"API gateway: high CPU\"\nservices: [api-gateway, 'edge']\nalert_patterns:\n  - High CPU\n  - \"/cpu (usage|load) > \\\\d+%/\"\nautonomy: auto  # promoted by a human\ntags: [cpu]\n---\n# API gateway high CPU\n\n1. Check pods.\n";

    #[test]
    fn parses_frontmatter_subset() {
        let rb = parse_runbook(SAMPLE, Path::new("/x/api.md"), "repo").unwrap();
        assert_eq!(rb.id, "api-high-cpu");
        assert_eq!(rb.title, "API gateway: high CPU");
        assert_eq!(rb.services, vec!["api-gateway", "edge"]);
        assert_eq!(
            rb.alert_patterns,
            vec!["High CPU", "/cpu (usage|load) > \\d+%/"]
        );
        assert_eq!(rb.autonomy, "auto");
        assert!(rb.body.contains("Check pods"));
        assert!(parse_runbook("# no frontmatter", Path::new("a.md"), "repo").is_none());
    }

    #[test]
    fn autonomy_defaults_and_is_safe() {
        assert_eq!(normalize_autonomy(None), "auto");
        assert_eq!(normalize_autonomy(Some("confirm")), "confirm");
        assert_eq!(normalize_autonomy(Some("yolo")), "confirm");
    }

    #[test]
    fn matches_by_service_and_pattern() {
        let rb = parse_runbook(SAMPLE, Path::new("/x/api.md"), "repo").unwrap();
        let other = Runbook {
            id: "db".into(),
            services: vec!["database".into()],
            alert_patterns: vec!["disk".into()],
            source: "global".into(),
            autonomy: "confirm".into(),
            ..rb.clone()
        };
        let all = vec![rb.clone(), other];
        let m = match_runbook(
            &all,
            &MatchInput {
                title: "High CPU on api-gateway".into(),
                service_name: "api-gateway".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(m.runbook.id, "api-high-cpu");
        assert_eq!(autonomy_mode(Some(&m.runbook)), "autonomous");
        let m = match_runbook(
            &all,
            &MatchInput {
                title: "alert".into(),
                service_name: "api-gateway".into(),
                texts: vec!["cpu usage > 95%".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert!(m.reasons.iter().any(|r| r.contains("/cpu")));
        // Wrong service: no match even though the pattern hits.
        assert!(match_runbook(
            &all,
            &MatchInput {
                title: "High CPU".into(),
                service_name: "web".into(),
                ..Default::default()
            }
        )
        .is_none());
        let m = match_runbook(
            &all,
            &MatchInput {
                title: "Disk full".into(),
                service_name: "database".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(autonomy_mode(Some(&m.runbook)), "human_in_the_loop");
    }

    #[test]
    fn alert_runbook_url_is_always_confirm() {
        let m = match_runbook(
            &[],
            &MatchInput {
                title: "x".into(),
                runbook_url: Some("https://wiki.example/rb".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(m.runbook.source, "alert");
        assert_eq!(m.runbook.autonomy, "confirm");
        let v = json!({"alerts": [{"body": {"details": {"runbook_url": "https://wiki/x"}}}]});
        assert_eq!(find_runbook_url(&v).as_deref(), Some("https://wiki/x"));
    }

    #[test]
    fn loads_from_multiple_sources_repo_first() {
        let dir = temp_dir("runbooks");
        let cwd = dir.join("repo");
        let home = Paths::at(dir.join("home"));
        std::fs::create_dir_all(cwd.join("docs/operations")).unwrap();
        std::fs::create_dir_all(cwd.join(".pagerduty/runbooks")).unwrap();
        std::fs::create_dir_all(home.runbooks_dir()).unwrap();
        std::fs::write(cwd.join("docs/operations/api.md"), SAMPLE).unwrap();
        std::fs::write(cwd.join("docs/operations/notes.md"), "# just docs").unwrap();
        std::fs::write(
            cwd.join(".pagerduty/runbooks/db.md"),
            "---\ntitle: DB\nservices: [database]\n---\nbody\n",
        )
        .unwrap();
        std::fs::write(
            home.runbooks_dir().join("api.md"),
            SAMPLE.replace("autonomy: auto", "autonomy: confirm"),
        )
        .unwrap();
        let rbs = load(&Config::default(), &home, &cwd);
        let ids: Vec<&str> = rbs.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["db", "api-high-cpu"]);
        let api = rbs.iter().find(|r| r.id == "api-high-cpu").unwrap();
        assert_eq!(api.source, "repo");
        assert_eq!(api.autonomy, "auto");
    }

    #[test]
    fn save_rules_for_agents_and_humans() {
        let dir = temp_dir("save");
        let paths = Paths::at(dir.join("home"));
        let cwd = dir.join("repo");
        let mut input = SaveInput {
            title: "Disk full on db".into(),
            services: vec!["database".into()],
            alert_patterns: vec!["disk full".into()],
            body: "## Diagnose\ndf -h\n".into(),
            ..Default::default()
        };
        let p = save(&paths, &cwd, &input, Writer::Agent).unwrap();
        assert!(p.ends_with("runbooks/disk-full-on-db.md"));
        let rb = parse_runbook(&std::fs::read_to_string(&p).unwrap(), &p, "global").unwrap();
        assert_eq!(rb.autonomy, "confirm");
        assert_eq!(rb.alert_patterns, vec!["disk full"]);
        // Agents cannot overwrite without replace, nor grant auto.
        assert!(save(&paths, &cwd, &input, Writer::Agent).is_err());
        input.autonomy = Some("auto".into());
        input.replace = true;
        assert!(save(&paths, &cwd, &input, Writer::Agent)
            .unwrap_err()
            .contains("may not"));
        // A human may promote it.
        save(&paths, &cwd, &input, Writer::Human).unwrap();
        // ...and an auto runbook is not overwritten without replace.
        input.replace = false;
        input.autonomy = Some("confirm".into());
        assert!(save(&paths, &cwd, &input, Writer::Human)
            .unwrap_err()
            .contains("autonomy: auto"));
        // Repo scope.
        input.scope = Some("repo".into());
        let p = save(&paths, &cwd, &input, Writer::Agent).unwrap();
        assert!(p.starts_with(cwd.join("docs/runbooks")));
        // Validation.
        let bad = SaveInput {
            title: "x".into(),
            ..Default::default()
        };
        assert!(!validate(&bad).is_empty());
        assert!(validate_text("nope").len() == 1);
        assert!(validate_text(SAMPLE).is_empty());
    }

    #[test]
    fn slugs_cannot_escape_the_folder() {
        assert_eq!(slugify("../../etc/passwd"), "etc-passwd");
        assert_eq!(slugify("API: High CPU!"), "api-high-cpu");
    }
}
