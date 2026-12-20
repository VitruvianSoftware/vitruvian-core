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

//! Parameterized, multi-app routines (Vitruvian Pilot workflows).
//!
//! Extends Freefall's single-app, zero-parameter `routines.rs` without altering
//! its v1 wire schema or parity fixtures. Workflows are loaded from an
//! owner-only 0600 JSON file (`FREEFALL_PILOT_WORKFLOWS` /
//! `<ToolData>/routines/workflows.json`), support `{{variable}}` placeholders,
//! cross-app steps (`open_app`, `plan`), and gated `fastlane` steps
//! (`web_search`, `web_fetch`, `shortcut`, `mcp`).
//!
//! Safety invariants:
//! - Loaded only from a user-owned regular file (no symlinks, no group/world
//!   write permissions). Missing or untrusted files fail closed to an empty
//!   catalog.
//! - Parameter values and workflow text are screened for secrets/keys and
//!   control characters before execution.
//! - Every GUI step runs through Pilot's mode, acting lock, and safety gate;
//!   every fast-lane step runs through the same allow-lists and confirmations.

use std::collections::BTreeMap;
use std::path::Path;

use freefall_pycompat::text;
use serde::{Deserialize, Serialize};

use crate::providers::Env;
use crate::providers::redact::{configured_secrets, redact};
use crate::routines;

pub const MAX_WORKFLOWS: usize = 32;
pub const MAX_WORKFLOW_STEPS: usize = 12;
pub const MAX_PARAM_VALUE_CHARS: usize = 200;

/// One step of a multi-app parameterized workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkflowStep {
    /// Open or switch to another macOS app (`open "<app>"`).
    OpenApp { app: String },
    /// Hand a parameterized sub-goal to the GUI planner (optionally naming the app).
    Plan {
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
    },
    /// Run a gated fast-lane tool (`web_search`, `web_fetch`, `shortcut`, `mcp`)
    /// and pass its fenced output as context to subsequent steps.
    FastLane {
        tool: String,
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
    },
}

/// One saved multi-app workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PilotWorkflow {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parameters: Vec<String>,
    pub steps: Vec<WorkflowStep>,
}

/// Persisted `<ToolData>/routines/workflows.json` schema shared with Swift.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowFile {
    #[serde(default)]
    pub workflows: Vec<PilotWorkflow>,
}

/// Validated in-memory catalog keyed by normalized workflow name (`routines::key`).
#[derive(Debug, Clone, Default)]
pub struct WorkflowCatalog {
    items: BTreeMap<String, PilotWorkflow>,
}

/// A matched workflow invocation with bound parameter values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowMatch {
    pub workflow: PilotWorkflow,
    pub bindings: BTreeMap<String, String>,
}

impl WorkflowCatalog {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn from_env(env: &Env) -> WorkflowCatalog {
        let Some(path) = env.get("FREEFALL_PILOT_WORKFLOWS") else {
            return WorkflowCatalog::default();
        };
        Self::load_from_path(Path::new(path)).unwrap_or_default()
    }

    pub fn load_from_path(path: &Path) -> Result<WorkflowCatalog, String> {
        check_trusted_file(path)?;
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("could not read workflows file: {e}"))?;
        let file: WorkflowFile =
            serde_json::from_str(&raw).map_err(|e| format!("invalid workflows JSON: {e}"))?;
        Self::from_list(file.workflows)
    }

    pub fn from_list(list: Vec<PilotWorkflow>) -> Result<WorkflowCatalog, String> {
        if list.len() > MAX_WORKFLOWS {
            return Err("too many workflows".into());
        }
        let mut items = BTreeMap::new();
        for mut wf in list {
            validate_workflow(&mut wf)?;
            let k = routines::key(&wf.name);
            if items.contains_key(&k) {
                return Err(format!("duplicate workflow name '{}'", wf.name));
            }
            items.insert(k, wf);
        }
        Ok(WorkflowCatalog { items })
    }

    /// Matches `"run <name>"`, `"run <name> with <val>"`, `"run <name> for <val>"`,
    /// or `"run <name> key=value key2=\"quoted value\""`.
    pub fn matching(&self, input: &str) -> Option<Result<WorkflowMatch, String>> {
        if self.items.is_empty() {
            return None;
        }
        let trimmed = input.trim();
        let rest = strip_run_prefix(trimmed)?;
        if rest.is_empty() {
            return None;
        }
        // Longest workflow name match wins so `"file expense"` beats `"file"`.
        let rest_folded = routines::key(rest);
        let mut best: Option<(&PilotWorkflow, usize)> = None;
        for (k, wf) in &self.items {
            let trimmed_dot = rest_folded.strip_suffix('.').unwrap_or(&rest_folded);
            if rest_folded == *k || trimmed_dot == *k {
                if best.is_none_or(|(_, len)| k.len() > len) {
                    best = Some((wf, k.len()));
                }
                continue;
            }
            if rest_folded.starts_with(k)
                && rest_folded[k.len()..].starts_with(' ')
                && best.is_none_or(|(_, len)| k.len() > len)
            {
                best = Some((wf, k.len()));
            }
        }
        let (wf, _) = best?;
        let tail = extract_tail_after_name(rest, &wf.name).trim();
        Some(bind_parameters(wf, tail))
    }
}

fn check_trusted_file(path: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("workflows file error: {e}"))?;
    if !meta.file_type().is_file() {
        return Err("workflows file must be a regular file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let my_uid = unsafe { libc::geteuid() };
        if meta.uid() != my_uid {
            return Err("workflows file must be owned by current user".into());
        }
        if (meta.mode() & 0o022) != 0 {
            return Err("workflows file must not be group/world writable".into());
        }
    }
    Ok(())
}

fn safe_text(s: &str, max_chars: usize) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() || text::len(trimmed) > max_chars || !text::is_printable(trimmed) {
        return false;
    }
    let secrets = configured_secrets(
        std::env::vars()
            .collect::<Vec<_>>()
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str())),
    );
    redact(trimmed, &secrets) == trimmed
}

/// Extracts unique `{{param_name}}` placeholders in order of appearance.
pub fn extract_placeholders(template: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let name = after[..end].trim();
        if is_valid_param_name(name) && !out.iter().any(|p| p == name) {
            out.push(name.to_string());
        }
        rest = &after[end + 2..];
    }
    out
}

pub fn is_valid_param_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

fn validate_workflow(wf: &mut PilotWorkflow) -> Result<(), String> {
    if !safe_text(&wf.name, 80) || routines::key(&wf.name).is_empty() {
        return Err("invalid workflow name".into());
    }
    if !wf.description.trim().is_empty() && !safe_text(&wf.description, 256) {
        return Err("invalid workflow description".into());
    }
    if wf.steps.is_empty() || wf.steps.len() > MAX_WORKFLOW_STEPS {
        return Err("workflow must have 1 to 12 steps".into());
    }
    let mut params = Vec::new();
    for p in &wf.parameters {
        let p = p.trim();
        if !is_valid_param_name(p) {
            return Err(format!("invalid workflow parameter name '{p}'"));
        }
        if !params.iter().any(|x| x == p) {
            params.push(p.to_string());
        }
    }
    for step in &wf.steps {
        match step {
            WorkflowStep::OpenApp { app } => {
                if !safe_text(app, 128) {
                    return Err("invalid workflow app name".into());
                }
                for p in extract_placeholders(app) {
                    if !params.contains(&p) {
                        params.push(p);
                    }
                }
            }
            WorkflowStep::Plan { prompt, app } => {
                if !safe_text(prompt, 512) {
                    return Err("invalid workflow plan prompt".into());
                }
                if let Some(a) = app
                    && !a.trim().is_empty()
                    && !safe_text(a, 128)
                {
                    return Err("invalid workflow step app".into());
                }
                for p in extract_placeholders(prompt) {
                    if !params.contains(&p) {
                        params.push(p);
                    }
                }
            }
            WorkflowStep::FastLane {
                tool,
                target,
                input,
            } => {
                if !matches!(
                    tool.as_str(),
                    "web_search" | "web_fetch" | "shortcut" | "mcp"
                ) {
                    return Err(format!("unknown workflow fast-lane tool '{tool}'"));
                }
                if !safe_text(target, 256) {
                    return Err("invalid workflow fast-lane target".into());
                }
                if let Some(i) = input
                    && !i.trim().is_empty()
                    && !safe_text(i, 512)
                {
                    return Err("invalid workflow fast-lane input".into());
                }
                for p in extract_placeholders(target).into_iter().chain(
                    input
                        .as_deref()
                        .map(extract_placeholders)
                        .unwrap_or_default(),
                ) {
                    if !params.contains(&p) {
                        params.push(p);
                    }
                }
            }
        }
    }
    wf.parameters = params;
    Ok(())
}

fn strip_run_prefix(s: &str) -> Option<&str> {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(3).collect();
    if !head.eq_ignore_ascii_case("run") {
        return None;
    }
    let rest = chars.as_str();
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(rest.trim())
}

fn extract_tail_after_name<'a>(rest: &'a str, wf_name: &str) -> &'a str {
    let name_words: Vec<String> = wf_name.split_whitespace().map(routines::key).collect();
    let mut byte_pos = 0usize;
    let mut matched = 0usize;
    let mut iter = rest.char_indices().peekable();
    while matched < name_words.len() {
        while let Some(&(_, c)) = iter.peek() {
            if c.is_whitespace() {
                iter.next();
            } else {
                break;
            }
        }
        let Some(&(start, _)) = iter.peek() else {
            break;
        };
        let mut end = start;
        while let Some(&(i, c)) = iter.peek() {
            if c.is_whitespace() {
                break;
            }
            end = i + c.len_utf8();
            iter.next();
        }
        let token = &rest[start..end];
        let cleaned = token.strip_suffix('.').unwrap_or(token);
        if routines::key(cleaned) != name_words[matched] {
            return "";
        }
        byte_pos = end;
        matched += 1;
    }
    rest[byte_pos..].trim_start_matches([' ', '\t', '.', ':', ','])
}

/// Parses `key=value` pairs or single-parameter `"with <value>"` / `"for <value>"` / `"<value>"`.
fn bind_parameters(wf: &PilotWorkflow, tail: &str) -> Result<WorkflowMatch, String> {
    let mut bindings = BTreeMap::new();
    let cleaned_tail = tail.trim().trim_end_matches('.').trim();
    if !cleaned_tail.is_empty() {
        if let Some(kv) = parse_key_values(cleaned_tail) {
            for (k, v) in kv {
                if !safe_text(&v, MAX_PARAM_VALUE_CHARS) {
                    return Err(format!("parameter '{k}' holds unsafe or empty text"));
                }
                bindings.insert(k, v);
            }
        } else if wf.parameters.len() == 1 {
            let value = strip_preposition(cleaned_tail)
                .trim_matches(|c| c == '"' || c == '\'')
                .trim();
            if !safe_text(value, MAX_PARAM_VALUE_CHARS) {
                return Err(format!(
                    "parameter '{}' holds unsafe or empty text",
                    wf.parameters[0]
                ));
            }
            bindings.insert(wf.parameters[0].clone(), value.to_string());
        } else if !wf.parameters.is_empty() {
            return Err(format!(
                "Workflow '{}' needs named parameters: {}",
                wf.name,
                wf.parameters
                    .iter()
                    .map(|p| format!("{p}=..."))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
    }
    let missing: Vec<&str> = wf
        .parameters
        .iter()
        .filter(|p| !bindings.contains_key(*p))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "Workflow '{}' is missing: {}. Try: run {} {}",
            wf.name,
            missing.join(", "),
            wf.name,
            missing
                .iter()
                .map(|p| format!("{p}=\"...\""))
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    Ok(WorkflowMatch {
        workflow: wf.clone(),
        bindings,
    })
}

fn strip_preposition(s: &str) -> &str {
    for prefix in ["with ", "for ", "about ", "on "] {
        if s.len() > prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
            return s[prefix.len()..].trim();
        }
    }
    s
}

fn parse_key_values(s: &str) -> Option<Vec<(String, String)>> {
    if !s.contains('=') {
        return None;
    }
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let key_start = i;
        while i < chars.len() && chars[i] != '=' && !chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '=' {
            return None;
        }
        let key: String = chars[key_start..i].iter().collect();
        if !is_valid_param_name(&key) {
            return None;
        }
        i += 1; // skip '='
        let val = if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
            let q = chars[i];
            i += 1;
            let mut v = String::new();
            while i < chars.len() && chars[i] != q {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                }
                v.push(chars[i]);
                i += 1;
            }
            if i < chars.len() && chars[i] == q {
                i += 1;
            }
            v
        } else {
            let v_start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            chars[v_start..i].iter().collect()
        };
        out.push((key, val));
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Replaces all `{{key}}` placeholders with their validated bindings.
pub fn render_template(template: &str, bindings: &BTreeMap<String, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in bindings {
        let needle = format!("{{{{{k}}}}}");
        out = out.replace(&needle, v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_expense_workflow() -> PilotWorkflow {
        PilotWorkflow {
            name: "File expense".into(),
            description: "Find a receipt in Mail and log it in Notes".into(),
            parameters: vec![],
            steps: vec![
                WorkflowStep::OpenApp { app: "Mail".into() },
                WorkflowStep::Plan {
                    prompt: "Find the latest receipt from {{vendor}} and note the total".into(),
                    app: Some("Mail".into()),
                },
                WorkflowStep::OpenApp {
                    app: "Notes".into(),
                },
                WorkflowStep::Plan {
                    prompt: "Append {{vendor}} and the receipt total to the Expenses note".into(),
                    app: Some("Notes".into()),
                },
            ],
        }
    }

    #[test]
    fn auto_extracts_placeholders_and_binds_single_param() {
        let cat = WorkflowCatalog::from_list(vec![sample_expense_workflow()]).unwrap();
        let matched = cat
            .matching("run file expense for Uber")
            .expect("should match")
            .expect("should bind");
        assert_eq!(matched.workflow.parameters, vec!["vendor"]);
        assert_eq!(
            matched.bindings.get("vendor").map(String::as_str),
            Some("Uber")
        );
        let rendered =
            render_template("Find the latest receipt from {{vendor}}", &matched.bindings);
        assert_eq!(rendered, "Find the latest receipt from Uber");
    }

    #[test]
    fn binds_multiple_named_quoted_parameters() {
        let wf = PilotWorkflow {
            name: "Brief team".into(),
            description: String::new(),
            parameters: vec![],
            steps: vec![
                WorkflowStep::FastLane {
                    tool: "web_search".into(),
                    target: "{{topic}} release notes".into(),
                    input: None,
                },
                WorkflowStep::Plan {
                    prompt: "Post the summary in {{channel}}".into(),
                    app: Some("Slack".into()),
                },
            ],
        };
        let cat = WorkflowCatalog::from_list(vec![wf]).unwrap();
        let m = cat
            .matching(r#"run brief team topic="Swift 6.2" channel=#eng"#)
            .expect("match")
            .expect("bind");
        assert_eq!(
            m.bindings.get("topic").map(String::as_str),
            Some("Swift 6.2")
        );
        assert_eq!(m.bindings.get("channel").map(String::as_str), Some("#eng"));
    }

    #[test]
    fn missing_parameters_returns_helpful_error() {
        let cat = WorkflowCatalog::from_list(vec![sample_expense_workflow()]).unwrap();
        let err = cat
            .matching("run file expense")
            .expect("match")
            .unwrap_err();
        assert!(err.contains("vendor"));
    }
}
