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

//! Every Claude question the phone can answer (docs/agent-questions.md):
//! tool permissions, multiple choice (`AskUserQuestion`), plan approval
//! (`ExitPlanMode`) and MCP forms (`Elicitation`).
//!
//! `POST /v1/claude/questions/ask` takes the hook's stdin verbatim and replies
//! with the hook output to print, or `{"decision":"ask"}` for "show the normal
//! Mac dialog". Permission questions still park in the `PermissionBroker`, so
//! older phones keep seeing them on `/v1/claude/permissions`; the other kinds
//! park here, and only when the linked phone has said it can draw A2UI.
//!
//! The answer check never trusts the phone: an answer is validated against the
//! question this helper stored, and the hook output is built from the stored
//! copy (the `questions` Claude gets back are ours, not the phone's).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vitruvian_remote_macagent_metrics::json::{JsonMap, JsonValue};
use vitruvian_remote_macagent_metrics::time_util::Timestamp;

use crate::a2ui::{
    self, ScreenHeader, ACTION_ALLOW, ACTION_ANSWER, ACTION_APPROVE, ACTION_DECLINE, ACTION_DENY,
    ACTION_ON_MAC, ACTION_OPEN, ACTION_SUBMIT, PLAN_MODE_AUTO, PLAN_MODE_DEFAULT,
};
use crate::hook::{claude_forms_hook_installed, claude_hook_installed};
use crate::http_util::{log_act, CancelToken, HttpRequest, HttpResponse, SseSink};
use crate::mcp::loopback_gate;
use crate::notify::Notifier;
use crate::pair::Store;
use crate::permission::{
    is_permission_tool, park_permission, settles, truncate_bytes, truncate_runes, PermissionAnswer,
    PermissionBroker, PermissionRequest, DECISION_ALLOW, DECISION_ASK, DECISION_DENY,
    DEFAULT_DENY_MESSAGE, DENY_MESSAGE_MAX_RUNES, MAX_PENDING_PERMISSIONS, SUMMARY_MAX_RUNES,
};

pub const KIND_PERMISSION: &str = "permission";
pub const KIND_CHOICE: &str = "choice";
pub const KIND_PLAN: &str = "plan";
pub const KIND_FORM: &str = "form";
pub const KIND_LINK: &str = "link";
/// A screen on the network asks to answer Claude's questions (Vitruvian Hub
/// pairing, `POST /v1/hub/pair`). Never comes from Claude Code.
pub const KIND_PAIR: &str = "pair";

/// What a phone adds to its link's `capabilities` when it can draw A2UI.
pub const A2UI_CAPABILITY: &str = "a2ui";

pub const EVENT_PERMISSION_REQUEST: &str = "PermissionRequest";
pub const EVENT_ELICITATION: &str = "Elicitation";
pub const TOOL_ASK_USER_QUESTION: &str = "AskUserQuestion";
pub const TOOL_EXIT_PLAN_MODE: &str = "ExitPlanMode";

/// "Other" text in a multiple-choice answer. Claude Code takes any string, so
/// the limit is ours.
pub const OTHER_MAX_RUNES: usize = 1000;
/// A string value in an MCP form.
pub const FORM_STRING_MAX_BYTES: usize = 4 << 10;
/// The plan text shown on the phone; longer plans are cut with a note.
pub const PLAN_MAX_BYTES: usize = 16 << 10;
/// Questions larger than these get the Mac dialog instead of a phone screen.
pub const MAX_CHOICE_QUESTIONS: usize = 8;
pub const MAX_CHOICE_OPTIONS: usize = 32;
pub const MAX_FORM_FIELDS: usize = 32;
/// A link an MCP server asks to have opened; longer ones stay on the Mac.
pub const LINK_MAX_BYTES: usize = 2 << 10;
pub const KEEP_PLANNING_DEFAULT: &str = "Keep planning";

// ---------------------------------------------------------------------------
// What the hook sent
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceOption {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceQuestion {
    /// The question text exactly as Claude sent it: `answers` are keyed by it.
    pub key: String,
    /// The same text, trimmed, for display.
    pub question: String,
    pub header: String,
    pub options: Vec<ChoiceOption>,
    pub multi_select: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldType {
    Text {
        min_len: Option<usize>,
        max_len: Option<usize>,
    },
    Number {
        integer: bool,
        min: Option<f64>,
        max: Option<f64>,
    },
    Boolean,
    /// `values` are what Claude gets back; `labels` are shown (same length).
    Enum {
        values: Vec<String>,
        labels: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormField {
    /// The schema's property name, which keys the answer's `content`.
    pub name: String,
    pub title: String,
    pub description: String,
    pub ty: FieldType,
    pub required: bool,
    pub default: Option<JsonValue>,
}

/// A question this helper holds for the phone, as parsed from the hook input.
#[derive(Debug, Clone, PartialEq)]
pub enum Spec {
    /// `input` is the original `tool_input`, echoed back with `answers`.
    Choice {
        input: JsonValue,
        questions: Vec<ChoiceQuestion>,
    },
    /// `input` is the original `tool_input`; approval must echo it.
    Plan { input: JsonValue, plan: String },
    Form {
        server: String,
        message: String,
        fields: Vec<FormField>,
    },
    /// An MCP server asks to have a web page opened (`Elicitation`, `mode: url`), to sign in
    /// or pay, say. `host` is shown on its own so the person sees where the link goes.
    Link {
        server: String,
        message: String,
        url: String,
        host: String,
    },
    /// A screen (a Nest Hub showing Vitruvian Hub, say) asks to be allowed to
    /// answer Claude's questions. `code` is the six digits that screen shows, so
    /// the person can check they allow the right one. Made by `hubpair`, never
    /// by a hook, so no Claude Code output is built for it.
    Pair { screen: String, code: String },
}

impl Spec {
    pub fn kind(&self) -> &'static str {
        match self {
            Spec::Choice { .. } => KIND_CHOICE,
            Spec::Plan { .. } => KIND_PLAN,
            Spec::Form { .. } => KIND_FORM,
            Spec::Link { .. } => KIND_LINK,
            Spec::Pair { .. } => KIND_PAIR,
        }
    }

    pub fn summary(&self) -> String {
        let s = match self {
            Spec::Choice { questions, .. } => questions
                .first()
                .map(|q| q.question.clone())
                .unwrap_or_default(),
            Spec::Plan { plan, .. } => plan
                .lines()
                .map(|l| l.trim().trim_start_matches('#').trim())
                .find(|l| !l.is_empty())
                .unwrap_or("")
                .to_string(),
            Spec::Form { message, .. } => message.clone(),
            Spec::Link { message, host, .. } if message.trim().is_empty() => host.clone(),
            Spec::Link { message, .. } => message.clone(),
            Spec::Pair { screen, .. } => format!("{screen} wants to answer Claude"),
        };
        truncate_runes(s.trim(), SUMMARY_MAX_RUNES)
    }

    /// The ntfy title for this kind of question.
    pub fn notification_title(&self) -> String {
        match self {
            Spec::Choice { .. } => "Claude has a question".to_string(),
            Spec::Plan { .. } => "Claude's plan is ready".to_string(),
            Spec::Form { server, .. } if !server.is_empty() => format!("{server} needs details"),
            Spec::Form { .. } => "An MCP server needs details".to_string(),
            Spec::Link { server, .. } if !server.is_empty() => {
                format!("{server} wants to open a link")
            }
            Spec::Link { .. } => "An MCP server wants to open a link".to_string(),
            Spec::Pair { screen, .. } => format!("{screen} wants to answer Claude"),
        }
    }
}

/// How the helper treats one hook input.
#[derive(Debug, Clone, PartialEq)]
pub enum Classified {
    /// A tool permission: parked in the `PermissionBroker`, as before.
    Permission,
    /// A question the phone can answer.
    Question(Spec),
    /// Show the normal Mac dialog at once; the reason is logged.
    Ask(String),
}

pub fn classify(input: &JsonValue) -> Classified {
    let event = input.get_str("hook_event_name");
    match event {
        EVENT_ELICITATION => classify_elicitation(input),
        EVENT_PERMISSION_REQUEST | "" => {
            let tool = input.get_str("tool_name").trim();
            let tool_input = input.get("tool_input").cloned().unwrap_or(JsonValue::Null);
            match tool {
                "" => Classified::Ask("no tool_name".to_string()),
                TOOL_ASK_USER_QUESTION => match parse_choice(&tool_input) {
                    Ok(spec) => Classified::Question(spec),
                    Err(e) => Classified::Ask(e),
                },
                TOOL_EXIT_PLAN_MODE => match parse_plan(&tool_input) {
                    Ok(spec) => Classified::Question(spec),
                    Err(e) => Classified::Ask(e),
                },
                t if is_permission_tool(t) => Classified::Permission,
                t => Classified::Ask(format!("{t} is not a permission question")),
            }
        }
        other => Classified::Ask(format!("unsupported hook event {other:?}")),
    }
}

fn classify_elicitation(input: &JsonValue) -> Classified {
    let mode = input.get_str("mode");
    if mode == "url" {
        return match parse_link(input.get_str("url")) {
            Ok((url, host)) => Classified::Question(Spec::Link {
                server: truncate_runes(input.get_str("mcp_server_name").trim(), 64),
                message: truncate_bytes(input.get_str("message").trim(), FORM_STRING_MAX_BYTES),
                url,
                host,
            }),
            Err(e) => Classified::Ask(e),
        };
    }
    if !mode.is_empty() && mode != "form" {
        return Classified::Ask(format!("elicitation mode {mode:?} stays on the Mac"));
    }
    let schema = input
        .get("requested_schema")
        .cloned()
        .unwrap_or(JsonValue::Null);
    match parse_form_fields(&schema) {
        Ok(fields) => Classified::Question(Spec::Form {
            server: truncate_runes(input.get_str("mcp_server_name").trim(), 64),
            message: truncate_bytes(input.get_str("message").trim(), FORM_STRING_MAX_BYTES),
            fields,
        }),
        Err(e) => Classified::Ask(e),
    }
}

/// A link the phone may open: `https://` or `http://` with a host, no credentials, at most
/// [`LINK_MAX_BYTES`]. Anything else (`file:`, `intent:`, `javascript:`, a bare path) stays on
/// the Mac, whose own dialog shows it. Returns the link and its host, lower case.
pub fn parse_link(raw: &str) -> Result<(String, String), String> {
    let url = raw.trim();
    if url.is_empty() {
        return Err("a link request without a link".to_string());
    }
    if url.len() > LINK_MAX_BYTES {
        return Err("the link is too long to show on the phone".to_string());
    }
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("the link has spaces or control characters".to_string());
    }
    let lower = url.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &url["https://".len()..]
    } else if lower.starts_with("http://") {
        &url["http://".len()..]
    } else {
        return Err("only web links (https, http) are opened on the phone".to_string());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        // user:pass@host hides the real host behind a plausible one.
        return Err("a link with a user name in it stays on the Mac".to_string());
    }
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        return Err("the link has no host".to_string());
    }
    if !host.is_ascii() || host.contains('%') {
        // A look-alike letter (a Cyrillic "а" in "pаypal.com") or an escaped one reads as a
        // host it is not; the Mac's dialog shows such a link instead.
        return Err("a link whose host is not plain letters stays on the Mac".to_string());
    }
    Ok((url.to_string(), host.to_ascii_lowercase()))
}

pub fn parse_choice(tool_input: &JsonValue) -> Result<Spec, String> {
    let qs = tool_input
        .get("questions")
        .and_then(|v| v.as_array())
        .ok_or("AskUserQuestion without questions")?;
    if qs.is_empty() || qs.len() > MAX_CHOICE_QUESTIONS {
        return Err(format!("AskUserQuestion with {} questions", qs.len()));
    }
    let mut out = Vec::with_capacity(qs.len());
    for q in qs {
        let key = q.get_str("question").to_string();
        let question = key.trim().to_string();
        if question.is_empty() {
            return Err("a question without text".to_string());
        }
        if out.iter().any(|o: &ChoiceQuestion| o.key == key) {
            // Answers are keyed by question text, so two equal texts collide.
            return Err("two questions with the same text".to_string());
        }
        let opts = q.get("options").and_then(|v| v.as_array()).unwrap_or(&[]);
        if opts.len() > MAX_CHOICE_OPTIONS {
            return Err(format!("a question with {} options", opts.len()));
        }
        let mut options: Vec<ChoiceOption> = Vec::with_capacity(opts.len());
        for o in opts {
            let label = o.get_str("label").trim().to_string();
            if label.is_empty() || options.iter().any(|x| x.label == label) {
                return Err("an option with an empty or repeated label".to_string());
            }
            options.push(ChoiceOption {
                label,
                description: o.get_str("description").trim().to_string(),
            });
        }
        out.push(ChoiceQuestion {
            key,
            question,
            header: q.get_str("header").trim().to_string(),
            options,
            multi_select: q.get_bool("multiSelect"),
        });
    }
    Ok(Spec::Choice {
        input: tool_input.clone(),
        questions: out,
    })
}

pub fn parse_plan(tool_input: &JsonValue) -> Result<Spec, String> {
    if tool_input.as_object().is_none() {
        return Err("ExitPlanMode without an input object".to_string());
    }
    Ok(Spec::Plan {
        input: tool_input.clone(),
        plan: tool_input.get_str("plan").to_string(),
    })
}

/// The plan text the phone shows, and whether it was cut.
pub fn plan_for_phone(plan: &str) -> (String, bool) {
    if plan.len() <= PLAN_MAX_BYTES {
        return (plan.to_string(), false);
    }
    (truncate_bytes(plan, PLAN_MAX_BYTES), true)
}

/// Maps an elicitation's `requested_schema` onto form fields. Anything the
/// phone's controls cannot represent is an error, which means "use the Mac".
pub fn parse_form_fields(schema: &JsonValue) -> Result<Vec<FormField>, String> {
    let obj = schema.as_object().ok_or("no requested_schema")?;
    let ty = schema.get_str("type");
    if !ty.is_empty() && ty != "object" {
        return Err(format!("requested_schema of type {ty:?}"));
    }
    let props = match obj.get("properties") {
        None => return Ok(Vec::new()),
        Some(p) => p.as_object().ok_or("properties is not an object")?,
    };
    if props.len() > MAX_FORM_FIELDS {
        return Err(format!("a form with {} fields", props.len()));
    }
    let required: Vec<&str> = schema
        .get("required")
        .and_then(|v| v.as_array())
        .unwrap_or(&[])
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    let mut fields = Vec::with_capacity(props.len());
    for (name, p) in props.iter() {
        let fty = field_type(name, p)?;
        fields.push(FormField {
            name: name.clone(),
            title: truncate_runes(p.get_str("title").trim(), 120),
            description: truncate_runes(p.get_str("description").trim(), 300),
            ty: fty,
            required: required.contains(&name.as_str()),
            default: p.get("default").cloned(),
        });
    }
    Ok(fields)
}

fn opt_usize(p: &JsonValue, key: &str) -> Option<usize> {
    p.get(key).and_then(|v| v.as_u64()).map(|n| n as usize)
}

fn opt_f64(p: &JsonValue, key: &str) -> Option<f64> {
    p.get(key).and_then(|v| v.as_f64())
}

fn field_type(name: &str, p: &JsonValue) -> Result<FieldType, String> {
    if let Some(vals) = p.get("enum").and_then(|v| v.as_array()) {
        let values: Vec<String> = vals
            .iter()
            .map(|v| v.as_str().map(str::to_string))
            .collect::<Option<_>>()
            .ok_or_else(|| format!("field {name:?}: a non-string enum"))?;
        if values.is_empty() {
            return Err(format!("field {name:?}: an empty enum"));
        }
        let names: Vec<String> = p
            .get("enumNames")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let labels = if names.len() == values.len() {
            names
        } else {
            values.clone()
        };
        return Ok(FieldType::Enum { values, labels });
    }
    if let Some(alts) = p.get("oneOf").and_then(|v| v.as_array()) {
        // Titled enum: [{"const": "a", "title": "A"}, ...].
        let mut values = Vec::with_capacity(alts.len());
        let mut labels = Vec::with_capacity(alts.len());
        for a in alts {
            let c = a
                .get("const")
                .and_then(|v| v.as_str())
                .ok_or_else(|| format!("field {name:?}: oneOf without a string const"))?;
            values.push(c.to_string());
            let t = a.get_str("title");
            labels.push(if t.is_empty() {
                c.to_string()
            } else {
                t.to_string()
            });
        }
        if values.is_empty() {
            return Err(format!("field {name:?}: an empty oneOf"));
        }
        return Ok(FieldType::Enum { values, labels });
    }
    match p.get_str("type") {
        "string" => Ok(FieldType::Text {
            min_len: opt_usize(p, "minLength"),
            max_len: opt_usize(p, "maxLength"),
        }),
        "number" | "integer" => Ok(FieldType::Number {
            integer: p.get_str("type") == "integer",
            min: opt_f64(p, "minimum"),
            max: opt_f64(p, "maximum"),
        }),
        "boolean" => Ok(FieldType::Boolean),
        other => Err(format!("field {name:?} of type {other:?}")),
    }
}

// ---------------------------------------------------------------------------
// Hook output
// ---------------------------------------------------------------------------

fn obj(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
    let mut m = JsonMap::new();
    for (k, v) in pairs {
        m.insert(k, v);
    }
    JsonValue::Object(m)
}

fn s(v: &str) -> JsonValue {
    JsonValue::String(v.to_string())
}

fn permission_request_output(decision: JsonValue) -> JsonValue {
    obj(vec![(
        "hookSpecificOutput",
        obj(vec![
            ("hookEventName", s(EVENT_PERMISSION_REQUEST)),
            ("decision", decision),
        ]),
    )])
}

/// The hook output for a permission answer, or None for "ask".
pub fn permission_output(a: &PermissionAnswer) -> Option<JsonValue> {
    match a.decision.as_str() {
        DECISION_ALLOW => Some(permission_request_output(obj(vec![(
            "behavior",
            s(DECISION_ALLOW),
        )]))),
        DECISION_DENY => {
            let msg = if a.message.trim().is_empty() {
                DEFAULT_DENY_MESSAGE
            } else {
                a.message.trim()
            };
            Some(permission_request_output(obj(vec![
                ("behavior", s(DECISION_DENY)),
                ("message", s(msg)),
            ])))
        }
        _ => None,
    }
}

fn deny_output(message: &str) -> JsonValue {
    permission_request_output(obj(vec![
        ("behavior", s(DECISION_DENY)),
        ("message", s(message)),
    ]))
}

fn elicitation_output(action: &str, content: Option<JsonMap>) -> JsonValue {
    let mut spec = vec![
        ("hookEventName", s(EVENT_ELICITATION)),
        ("action", s(action)),
    ];
    if let Some(c) = content {
        spec.push(("content", JsonValue::Object(c)));
    }
    obj(vec![("hookSpecificOutput", obj(spec))])
}

// ---------------------------------------------------------------------------
// The answer check
// ---------------------------------------------------------------------------

/// The note a person typed, trimmed and capped like a deny message today.
fn note(context: &JsonValue) -> String {
    truncate_runes(context.get_str("note").trim(), DENY_MESSAGE_MAX_RUNES)
}

/// A permission answer from the A2UI screen.
pub fn check_permission_answer(
    name: &str,
    context: &JsonValue,
) -> Result<PermissionAnswer, String> {
    match name {
        ACTION_APPROVE => Ok(PermissionAnswer {
            decision: DECISION_ALLOW.to_string(),
            message: String::new(),
        }),
        ACTION_DENY => Ok(PermissionAnswer {
            decision: DECISION_DENY.to_string(),
            message: note(context),
        }),
        other => Err(format!(
            "{other:?} is not an answer to a permission question"
        )),
    }
}

/// Validates the phone's action against the stored question and builds the
/// hook output from the stored copy. An error is one line the phone shows.
pub fn check_answer(spec: &Spec, name: &str, context: &JsonValue) -> Result<JsonValue, String> {
    match spec {
        Spec::Choice { input, questions } => {
            if name != ACTION_ANSWER {
                return Err(format!("{name:?} is not an answer to a question"));
            }
            check_choice(input, questions, context)
        }
        Spec::Plan { input, .. } => check_plan(input, name, context),
        Spec::Form { fields, .. } => match name {
            ACTION_SUBMIT => Ok(elicitation_output(
                "accept",
                Some(check_form(fields, context)?),
            )),
            ACTION_DECLINE => Ok(elicitation_output("decline", None)),
            other => Err(format!("{other:?} is not an answer to a form")),
        },
        // Accepted only on a person's tap of "Open link" on the phone, which then opens it:
        // measured on Claude Code 2.1.337, a hook's accept opens nothing on the Mac, so the
        // page opens once, where the person is. Null asks for the Mac's own dialog.
        Spec::Link { .. } => match name {
            ACTION_OPEN => Ok(elicitation_output("accept", None)),
            ACTION_DECLINE => Ok(elicitation_output("decline", None)),
            ACTION_ON_MAC => Ok(JsonValue::Null),
            other => Err(format!("{other:?} is not an answer to a link")),
        },
        // The decision itself; `hubpair` reads it back for the Hub.
        Spec::Pair { .. } => match name {
            ACTION_ALLOW | ACTION_DENY => Ok(JsonValue::String(name.to_string())),
            other => Err(format!("{other:?} is not an answer to a pairing request")),
        },
    }
}

/// A picked value: a list of strings, one string, or nothing.
fn picked_labels(v: Option<&JsonValue>) -> Result<Vec<String>, String> {
    match v {
        None | Some(JsonValue::Null) => Ok(Vec::new()),
        Some(JsonValue::String(s)) if s.is_empty() => Ok(Vec::new()),
        Some(JsonValue::String(s)) => Ok(vec![s.clone()]),
        Some(JsonValue::Array(a)) => a
            .iter()
            .map(|x| x.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| "a picked value is not text".to_string()),
        Some(_) => Err("a picked value is not text".to_string()),
    }
}

fn check_choice(
    input: &JsonValue,
    questions: &[ChoiceQuestion],
    context: &JsonValue,
) -> Result<JsonValue, String> {
    let mut answers = JsonMap::new();
    for (i, q) in questions.iter().enumerate() {
        let picked = picked_labels(context.get(&format!("q{i}_picked")))?;
        let other = context.get_str(&format!("q{i}_other")).trim().to_string();
        let n = i + 1;
        let value = match (picked.is_empty(), other.is_empty()) {
            (true, true) => return Err(format!("question {n} has no answer")),
            (false, false) => {
                return Err(format!(
                    "question {n}: pick an option or type an answer, not both"
                ))
            }
            (true, false) => {
                if other.chars().count() > OTHER_MAX_RUNES {
                    return Err(format!(
                        "question {n}: the typed answer is longer than {OTHER_MAX_RUNES} characters"
                    ));
                }
                JsonValue::String(other)
            }
            (false, true) => {
                for p in &picked {
                    if !q.options.iter().any(|o| &o.label == p) {
                        return Err(format!("question {n}: {p:?} is not one of its options"));
                    }
                }
                let mut uniq = picked.clone();
                uniq.sort();
                uniq.dedup();
                if uniq.len() != picked.len() {
                    return Err(format!("question {n}: an option is picked twice"));
                }
                if q.multi_select {
                    JsonValue::Array(picked.into_iter().map(JsonValue::String).collect())
                } else if picked.len() == 1 {
                    JsonValue::String(picked.into_iter().next().unwrap_or_default())
                } else {
                    return Err(format!("question {n} takes one option"));
                }
            }
        };
        answers.insert(q.key.clone(), value);
    }
    let mut updated = match input {
        JsonValue::Object(m) => m.clone(),
        _ => JsonMap::new(),
    };
    updated.insert("answers", JsonValue::Object(answers));
    Ok(permission_request_output(obj(vec![
        ("behavior", s(DECISION_ALLOW)),
        ("updatedInput", JsonValue::Object(updated)),
    ])))
}

fn check_plan(input: &JsonValue, name: &str, context: &JsonValue) -> Result<JsonValue, String> {
    match name {
        ACTION_APPROVE => {
            // Approval only takes when the original input is echoed back
            // (Phase 0: a bare allow is ignored).
            let mut decision = vec![
                ("behavior", s(DECISION_ALLOW)),
                ("updatedInput", input.clone()),
            ];
            match context.get_str("mode") {
                PLAN_MODE_DEFAULT => {}
                PLAN_MODE_AUTO => decision.push((
                    "updatedPermissions",
                    JsonValue::Array(vec![obj(vec![
                        ("type", s("setMode")),
                        ("mode", s(PLAN_MODE_AUTO)),
                        ("destination", s("session")),
                    ])]),
                )),
                other => return Err(format!("{other:?} is not a mode Claude can carry on in")),
            }
            Ok(permission_request_output(obj(decision)))
        }
        ACTION_DENY => {
            let n = note(context);
            Ok(deny_output(if n.is_empty() {
                KEEP_PLANNING_DEFAULT
            } else {
                &n
            }))
        }
        other => Err(format!("{other:?} is not an answer to a plan")),
    }
}

/// Largest integer a JSON reader on the other side can hold exactly.
pub const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

fn integer_value(t: &str, shown: &str) -> Result<i64, String> {
    match t.parse::<i64>() {
        Ok(n) if n.abs() <= MAX_SAFE_INTEGER => Ok(n),
        Ok(_) => Err(format!("{shown} is out of range")),
        Err(_) => match t.parse::<f64>() {
            Ok(x) if x.is_finite() && x.fract() != 0.0 => {
                Err(format!("{shown} must be a whole number"))
            }
            Ok(x) if x.is_finite() => Err(format!("{shown} is out of range")),
            _ => Err(format!("{shown} must be a number")),
        },
    }
}

fn check_form(fields: &[FormField], context: &JsonValue) -> Result<JsonMap, String> {
    let mut content = JsonMap::new();
    for (i, f) in fields.iter().enumerate() {
        let shown = if f.title.is_empty() {
            &f.name
        } else {
            &f.title
        };
        let raw = context.get(&format!("f{i}"));
        let value = match &f.ty {
            FieldType::Text { min_len, max_len } => match raw {
                None | Some(JsonValue::Null) => None,
                Some(JsonValue::String(t)) if t.is_empty() => None,
                Some(JsonValue::String(t)) => {
                    let n = t.chars().count();
                    if t.len() > FORM_STRING_MAX_BYTES {
                        return Err(format!("{shown} is too long"));
                    }
                    if min_len.is_some_and(|m| n < m) || max_len.is_some_and(|m| n > m) {
                        return Err(format!("{shown} has the wrong length"));
                    }
                    Some(JsonValue::String(t.clone()))
                }
                Some(_) => return Err(format!("{shown} must be text")),
            },
            FieldType::Number {
                integer: true,
                min,
                max,
            } => {
                // Parsed as an integer, never through f64: a large value must
                // be refused, not rounded or clamped.
                let n: Option<i64> = match raw {
                    None | Some(JsonValue::Null) => None,
                    Some(JsonValue::String(t)) if t.trim().is_empty() => None,
                    Some(JsonValue::String(t)) => Some(integer_value(t.trim(), shown)?),
                    Some(JsonValue::Number(t)) => Some(integer_value(t, shown)?),
                    Some(_) => return Err(format!("{shown} must be a number")),
                };
                match n {
                    None => None,
                    Some(x) => {
                        let xf = x as f64;
                        if min.is_some_and(|m| xf < m) || max.is_some_and(|m| xf > m) {
                            return Err(format!("{shown} is out of range"));
                        }
                        Some(JsonValue::from_i64(x))
                    }
                }
            }
            FieldType::Number { integer, min, max } => {
                let num = match raw {
                    None | Some(JsonValue::Null) => None,
                    Some(JsonValue::String(t)) if t.trim().is_empty() => None,
                    Some(JsonValue::String(t)) => Some(
                        t.trim()
                            .parse::<f64>()
                            .map_err(|_| format!("{shown} must be a number"))?,
                    ),
                    Some(v @ JsonValue::Number(_)) => v.as_f64(),
                    Some(_) => return Err(format!("{shown} must be a number")),
                };
                match num {
                    None => None,
                    Some(x) if !x.is_finite() => return Err(format!("{shown} must be a number")),
                    Some(x) => {
                        if *integer && x.fract() != 0.0 {
                            return Err(format!("{shown} must be a whole number"));
                        }
                        if min.is_some_and(|m| x < m) || max.is_some_and(|m| x > m) {
                            return Err(format!("{shown} is out of range"));
                        }
                        Some(if *integer {
                            JsonValue::from_i64(x as i64)
                        } else {
                            JsonValue::from_f64(x)
                        })
                    }
                }
            }
            FieldType::Boolean => match raw {
                None | Some(JsonValue::Null) => None,
                Some(JsonValue::Bool(b)) => Some(JsonValue::Bool(*b)),
                Some(_) => return Err(format!("{shown} must be on or off")),
            },
            FieldType::Enum { values, .. } => {
                let picked = picked_labels(raw).map_err(|_| format!("{shown}: pick one option"))?;
                match picked.as_slice() {
                    [] => None,
                    [one] if values.contains(one) => Some(JsonValue::String(one.clone())),
                    [one] => return Err(format!("{shown}: {one:?} is not one of its options")),
                    _ => return Err(format!("{shown}: pick one option")),
                }
            }
        };
        match value {
            Some(v) => content.insert(f.name.clone(), v),
            None if f.required => return Err(format!("{shown} is required")),
            None => {}
        }
    }
    Ok(content)
}

// ---------------------------------------------------------------------------
// The queue
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Question {
    pub id: String,
    pub session_id: String,
    pub project: String,
    pub cwd: String,
    pub spec: Spec,
    /// The tool call behind the question (empty for an MCP form), kept to
    /// recognise it when Claude reports the call finished. Never sent.
    pub tool: String,
    pub tool_input: JsonValue,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
    pub expires_instant: Instant,
    /// The furthest a screen can push `expires_instant` by saying someone is
    /// still answering (v1.19): `--permission-wait` after the question arrived,
    /// the wait every other kind gets anyway.
    pub latest_instant: Instant,
}

impl Question {
    pub fn to_json_value(&self) -> JsonValue {
        let header = ScreenHeader {
            surface_id: &self.id,
            project: &self.project,
        };
        entry_json(
            &self.id,
            self.spec.kind(),
            &self.session_id,
            &self.project,
            &self.created_at,
            &self.expires_at,
            &self.spec.summary(),
            a2ui::question_screen(&header, &self.spec),
        )
    }
}

/// A permission question in the shape of `GET /v1/claude/questions`.
pub fn permission_entry(p: &PermissionRequest) -> JsonValue {
    let header = ScreenHeader {
        surface_id: &p.id,
        project: p.shown_project(),
    };
    entry_json(
        &p.id,
        KIND_PERMISSION,
        &p.session_id,
        p.shown_project(),
        &p.created_at,
        &p.expires_at,
        &p.summary,
        a2ui::permission_screen(&header, &p.asker, &p.tool, &p.detail),
    )
}

#[allow(clippy::too_many_arguments)]
fn entry_json(
    id: &str,
    kind: &str,
    session_id: &str,
    project: &str,
    created_at: &Timestamp,
    expires_at: &Timestamp,
    summary: &str,
    screen: Vec<JsonValue>,
) -> JsonValue {
    obj(vec![
        ("id", s(id)),
        ("kind", s(kind)),
        ("session_id", s(session_id)),
        ("project", s(project)),
        ("created_at", s(&created_at.to_rfc3339_nano())),
        ("expires_at", s(&expires_at.to_rfc3339_nano())),
        ("summary", s(summary)),
        ("a2ui", JsonValue::Array(screen)),
    ])
}

struct Pending {
    q: Question,
    tx: SyncSender<JsonValue>,
}

struct State {
    next_id: i64,
    order: Vec<String>,
    pending: HashMap<String, Pending>,
}

/// Parked questions waiting for the phone. Same rules as the permission
/// broker: a cap of 64, first come first listed, an answer after the deadline
/// is refused.
#[derive(Clone)]
pub struct QuestionBroker {
    state: Arc<Mutex<State>>,
}

impl Default for QuestionBroker {
    fn default() -> Self {
        Self::new()
    }
}

impl QuestionBroker {
    /// Ids start at [`crate::permission::id_base`], so they are not reused after a restart.
    pub fn new() -> Self {
        Self::starting_at(crate::permission::id_base())
    }

    /// The first id will be `q-<last + 1>`. Tests use 0, for readable ids.
    pub fn starting_at(last: i64) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                next_id: last,
                order: Vec::new(),
                pending: HashMap::new(),
            })),
        }
    }

    pub fn add(&self, mut q: Question) -> Option<(Question, Receiver<JsonValue>)> {
        let mut st = self.state.lock().unwrap();
        if st.pending.len() >= MAX_PENDING_PERMISSIONS {
            return None;
        }
        st.next_id += 1;
        q.id = format!("q-{}", st.next_id);
        let (tx, rx) = mpsc::sync_channel(1);
        st.order.push(q.id.clone());
        st.pending
            .insert(q.id.clone(), Pending { q: q.clone(), tx });
        Some((q, rx))
    }

    fn take_locked(st: &mut State, id: &str) -> Option<Pending> {
        let p = st.pending.remove(id)?;
        if let Some(pos) = st.order.iter().position(|x| x == id) {
            st.order.remove(pos);
        }
        Some(p)
    }

    pub fn drop_req(&self, id: &str) -> bool {
        let mut st = self.state.lock().unwrap();
        Self::take_locked(&mut st, id).is_some()
    }

    /// The stored question, if it is still open.
    pub fn get(&self, id: &str, now: Instant) -> Option<Question> {
        let st = self.state.lock().unwrap();
        st.pending
            .get(id)
            .filter(|p| now < p.q.expires_instant)
            .map(|p| p.q.clone())
    }

    pub fn answer(&self, id: &str, output: JsonValue, now: Instant) -> Option<Question> {
        let mut st = self.state.lock().unwrap();
        let p = st.pending.get(id)?;
        if now >= p.q.expires_instant {
            return None;
        }
        let p = Self::take_locked(&mut st, id)?;
        let _ = p.tx.send(output);
        Some(p.q)
    }

    /// Someone is still answering this question on a screen: push its deadline
    /// to `now + by`, never past its `latest_instant` and never earlier than it
    /// already is. The new expiry, or None when the question is gone or expired.
    pub fn extend(&self, id: &str, now: Instant, by: Duration) -> Option<Timestamp> {
        let mut st = self.state.lock().unwrap();
        let p = st.pending.get_mut(id)?;
        if now >= p.q.expires_instant {
            return None;
        }
        let target = (now + by).min(p.q.latest_instant);
        if target > p.q.expires_instant {
            let gained = target - p.q.expires_instant;
            p.q.expires_instant = target;
            p.q.expires_at =
                Timestamp::from_unix_nanos(p.q.expires_at.unix_nanos() + gained.as_nanos() as i128);
        }
        Some(p.q.expires_at.clone())
    }

    /// The question's current deadline, if it is still parked.
    pub fn deadline(&self, id: &str) -> Option<Instant> {
        let st = self.state.lock().unwrap();
        st.pending.get(id).map(|p| p.q.expires_instant)
    }

    pub fn list(&self, now: Instant) -> Vec<Question> {
        let st = self.state.lock().unwrap();
        st.order
            .iter()
            .filter_map(|id| st.pending.get(id))
            .filter(|p| now < p.q.expires_instant)
            .map(|p| p.q.clone())
            .collect()
    }

    /// Drops the oldest parked question for this finished tool call (see
    /// `permission::settles`); its waiting hook then answers "ask".
    pub fn settle(&self, session_id: &str, tool: &str, tool_input: &JsonValue) -> bool {
        let mut st = self.state.lock().unwrap();
        let found = st.order.iter().find(|id| {
            st.pending.get(*id).is_some_and(|p| {
                settles(
                    session_id,
                    tool,
                    tool_input,
                    &p.q.session_id,
                    &p.q.tool,
                    &p.q.tool_input,
                )
            })
        });
        match found.cloned() {
            Some(id) => Self::take_locked(&mut st, &id).is_some(),
            None => false,
        }
    }

    pub fn len(&self) -> usize {
        self.state.lock().unwrap().pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

/// Whether a phone that can draw A2UI is around. Kept as a closure so the
/// handlers do not depend on the phone bridge.
pub type A2uiGate<'a> = &'a dyn Fn() -> bool;

fn ask_reply() -> HttpResponse {
    HttpResponse::json(200, &obj(vec![("decision", s(DECISION_ASK))]))
}

fn output_reply(output: JsonValue) -> HttpResponse {
    HttpResponse::json(200, &obj(vec![("output", output)]))
}

fn project_of(cwd: &str) -> String {
    Path::new(cwd)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

/// How long an MCP form or link waits for a screen before the Mac, by default
/// (`--form-wait`). Claude Code shows the Mac form only after the hook replies
/// (measured on 2.1.336), so unlike the other kinds the Mac waits too. 90 s
/// leaves time to notice the question and walk over to a display (on a Nest
/// Hub 45 s ran out before anyone reached it); someone answering keeps it
/// open longer (`/busy`), up to `--permission-wait`.
pub const FORM_WAIT_DEFAULT: Duration = Duration::from_secs(90);
pub const FORM_WAIT_MIN: Duration = Duration::from_secs(10);

static FORM_WAIT: Mutex<Duration> = Mutex::new(FORM_WAIT_DEFAULT);

/// `--form-wait` kept to 10 s .. 140 s (the hook's own limit; the permission
/// wait caps it again per question).
pub fn clamp_form_wait(d: Duration) -> Duration {
    d.clamp(FORM_WAIT_MIN, crate::permission::PERMISSION_WAIT_MAX)
}

pub fn set_form_wait(d: Duration) {
    if let Ok(mut g) = FORM_WAIT.lock() {
        *g = d;
    }
}

pub fn get_form_wait() -> Duration {
    FORM_WAIT.lock().map(|g| *g).unwrap_or(FORM_WAIT_DEFAULT)
}

/// The phone's window for a question: `--permission-wait`, or for a form or
/// link at most [`FORM_WAIT_DEFAULT`].
pub fn phone_window(spec: &Spec, wait: Duration) -> Duration {
    phone_window_with(spec, wait, FORM_WAIT_DEFAULT)
}

/// [`phone_window`] with the form window given (tests shorten it).
pub fn phone_window_with(spec: &Spec, wait: Duration, form_wait: Duration) -> Duration {
    match spec {
        // The Mac shows its own dialog for these only once the hook replies.
        Spec::Form { .. } | Spec::Link { .. } => wait.min(form_wait),
        _ => wait,
    }
}

pub struct AskDeps<'a> {
    pub store: &'a Store,
    pub perms: &'a PermissionBroker,
    pub questions: &'a QuestionBroker,
    pub wait: Duration,
    /// The first window for a form or link (`--form-wait`); a screen
    /// that says someone is still answering extends it up to `wait`.
    pub form_wait: Duration,
    pub notifier: Option<&'a Notifier>,
    pub a2ui_phone: A2uiGate<'a>,
}

/// `POST /v1/claude/questions/ask`: loopback and hook token only.
pub fn handle_question_ask(req: &HttpRequest, d: &AskDeps) -> HttpResponse {
    if req.method != "POST" {
        return HttpResponse::method_not_allowed("POST");
    }
    if let Err(resp) = loopback_gate(
        req,
        |tok| d.store.hook_authorized(tok),
        "vitruvian-remote-hook",
        "the question hook endpoint is loopback-only",
        "send the token in ~/.config/vitruvian-remote-agent/hook-token as a bearer",
    ) {
        return resp;
    }
    let parsed = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::error(400, &e),
    };
    let spec = match classify(&parsed) {
        Classified::Permission => {
            let a = park_permission(req, &parsed, d.perms, d.wait, d.notifier);
            return match permission_output(&a) {
                Some(out) => output_reply(out),
                None => ask_reply(),
            };
        }
        Classified::Ask(_) => return ask_reply(),
        Classified::Question(spec) => spec,
    };
    // Older phones cannot draw the screen; do not make Claude wait for one.
    if !(d.a2ui_phone)() {
        return ask_reply();
    }

    let cwd = parsed.get_str("cwd").to_string();
    let now_ts = Timestamp::now();
    let wait = phone_window_with(&spec, d.wait, d.form_wait);
    let arrived = Instant::now();
    let expires_inst = arrived + wait;
    let q = Question {
        id: String::new(),
        session_id: parsed.get_str("session_id").to_string(),
        project: project_of(&cwd),
        cwd,
        spec,
        tool: parsed.get_str("tool_name").to_string(),
        tool_input: parsed.get("tool_input").cloned().unwrap_or(JsonValue::Null),
        created_at: now_ts,
        expires_at: Timestamp::from_unix_nanos(now_ts.unix_nanos() + wait.as_nanos() as i128),
        expires_instant: expires_inst,
        latest_instant: arrived + d.wait,
    };
    let Some((parked, rx)) = d.questions.add(q) else {
        return ask_reply();
    };

    if let Some(n) = d.notifier {
        let n = n.clone();
        let q = parked.clone();
        std::thread::spawn(move || {
            let summary = q.spec.summary();
            let body = if q.project.is_empty() {
                summary
            } else {
                format!("{} · {}", q.project, summary)
            };
            n.notify(
                crate::notify::KIND_QUESTIONS,
                &format!("claude-question-{}", q.id),
                &q.spec.notification_title(),
                &body,
                "high",
                "question",
                "vitruvian-remote://apps/claude",
            );
        });
    }

    loop {
        if req.cancel.is_cancelled() {
            d.questions.drop_req(&parked.id);
            return ask_reply();
        }
        let now = Instant::now();
        // Re-read each time: a screen may have pushed it (v1.19).
        let deadline = d.questions.deadline(&parked.id).unwrap_or(now);
        if now >= deadline {
            if d.questions.drop_req(&parked.id) {
                return ask_reply();
            }
            // Answered (or dropped) in the same instant it expired.
            return match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(JsonValue::Null) | Err(_) => ask_reply(),
                Ok(out) => output_reply(out),
            };
        }
        let rem = deadline.duration_since(now).min(Duration::from_millis(10));
        match rx.recv_timeout(rem) {
            // "Show it on the Mac": no output, so Claude Code shows its own dialog.
            Ok(JsonValue::Null) => return ask_reply(),
            Ok(out) => return output_reply(out),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                d.questions.drop_req(&parked.id);
                return ask_reply();
            }
        }
    }
}

/// `POST /v1/claude/questions/settled`: loopback and hook token only. The hook
/// sends it from `PostToolUse` and `PostToolUseFailure`: a tool call finished,
/// so a question parked for it was answered some other way (on the Mac). The
/// helper drops that question, so the phone stops showing it, and its waiting
/// hook exits. A Mac "No" or Escape needs no message: Claude Code kills the
/// waiting hook, and the helper sees it hang up.
pub fn handle_question_settled(
    req: &HttpRequest,
    store: &Store,
    perms: &PermissionBroker,
    questions: &QuestionBroker,
) -> HttpResponse {
    if req.method != "POST" {
        return HttpResponse::method_not_allowed("POST");
    }
    if let Err(resp) = loopback_gate(
        req,
        |tok| store.hook_authorized(tok),
        "vitruvian-remote-hook",
        "the question hook endpoint is loopback-only",
        "send the token in ~/.config/vitruvian-remote-agent/hook-token as a bearer",
    ) {
        return resp;
    }
    let parsed = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::error(400, &e),
    };
    let session = parsed.get_str("session_id");
    let tool = parsed.get_str("tool_name");
    if session.is_empty() || tool.is_empty() {
        return HttpResponse::error(400, "session_id and tool_name are required");
    }
    let input = parsed.get("tool_input").cloned().unwrap_or(JsonValue::Null);
    let dropped = perms.settle(session, tool, &input) || questions.settle(session, tool, &input);
    HttpResponse::json(
        200,
        &obj(vec![("dropped", JsonValue::from_i64(i64::from(dropped)))]),
    )
}

fn pending_question_entries(
    perms: &PermissionBroker,
    questions: &QuestionBroker,
    now: Instant,
) -> Vec<JsonValue> {
    let mut entries: Vec<(Timestamp, JsonValue)> = perms
        .list(now)
        .iter()
        .map(|p| (p.created_at.clone(), permission_entry(p)))
        .collect();
    entries.extend(
        questions
            .list(now)
            .iter()
            .map(|q| (q.created_at.clone(), q.to_json_value())),
    );
    entries.sort_by_key(|(t, _)| t.unix_nanos());
    entries.into_iter().map(|(_, v)| v).collect()
}

fn question_snapshot(
    perms: &PermissionBroker,
    questions: &QuestionBroker,
    wait: Duration,
    claude_settings: &Path,
    hook_command: &str,
    now: Instant,
) -> (Vec<JsonValue>, JsonValue) {
    let entries = pending_question_entries(perms, questions, now);
    let on = claude_hook_installed(claude_settings, hook_command).unwrap_or(false);
    let forms = claude_forms_hook_installed(claude_settings, hook_command).unwrap_or(false);
    let snapshot = obj(vec![
        ("enabled", JsonValue::Bool(on)),
        ("forms", JsonValue::Bool(forms)),
        ("wait_seconds", JsonValue::from_i64(wait.as_secs() as i64)),
        ("pending", JsonValue::Array(entries.clone())),
    ]);
    (entries, snapshot)
}

/// `GET /v1/claude/questions` (act tier): every pending question, permission
/// ones included, each with its A2UI screen.
pub fn handle_question_list(
    req: &HttpRequest,
    perms: &PermissionBroker,
    questions: &QuestionBroker,
    wait: Duration,
    claude_settings: &Path,
    hook_command: &str,
) -> HttpResponse {
    if req.method != "GET" {
        return HttpResponse::method_not_allowed("GET");
    }
    let (_, snapshot) = question_snapshot(
        perms,
        questions,
        wait,
        claude_settings,
        hook_command,
        Instant::now(),
    );
    HttpResponse::json(200, &snapshot)
}

pub const AGUI_PROTOCOL_VERSION: &str = "0.1";
const AGUI_POLL_INTERVAL: Duration = Duration::from_millis(25);
const AGUI_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);

fn ag_ui_timestamp_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn ag_ui_run_started(thread_id: &str, run_id: &str, ts: i64) -> JsonValue {
    obj(vec![
        ("type", s("RUN_STARTED")),
        ("protocolVersion", s(AGUI_PROTOCOL_VERSION)),
        ("threadId", s(thread_id)),
        ("runId", s(run_id)),
        ("timestamp", JsonValue::from_i64(ts)),
    ])
}

fn ag_ui_state_snapshot(snapshot: JsonValue, ts: i64) -> JsonValue {
    obj(vec![
        ("type", s("STATE_SNAPSHOT")),
        ("snapshot", snapshot),
        ("timestamp", JsonValue::from_i64(ts)),
    ])
}

fn ag_ui_custom(name: &str, value: JsonValue, ts: i64) -> JsonValue {
    obj(vec![
        ("type", s("CUSTOM")),
        ("name", s(name)),
        ("value", value),
        ("timestamp", JsonValue::from_i64(ts)),
    ])
}

fn settled_payload(entry: &JsonValue) -> JsonValue {
    obj(vec![
        ("id", s(entry.get_str("id"))),
        ("kind", s(entry.get_str("kind"))),
        ("session_id", s(entry.get_str("session_id"))),
        ("project", s(entry.get_str("project"))),
    ])
}

/// `GET /v1/claude/ag-ui/stream` (act tier): AG-UI SSE stream for pending
/// Claude questions and live question added/settled events. Pass `?once=1` to
/// emit only the initial snapshot and close cleanly.
pub fn handle_question_ag_ui_stream(
    req: &HttpRequest,
    perms: &PermissionBroker,
    questions: &QuestionBroker,
    wait: Duration,
    claude_settings: &Path,
    hook_command: &str,
) -> HttpResponse {
    if req.method != "GET" {
        return HttpResponse::method_not_allowed("GET");
    }
    let once = req
        .query_param("once")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let thread_id = req
        .query_param("threadId")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "claude-questions".to_string());
    let run_id = req
        .query_param("runId")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| format!("run-claude-{}", ag_ui_timestamp_ms()));
    let perms = perms.clone();
    let questions = questions.clone();
    let claude_settings = PathBuf::from(claude_settings);
    let hook_command = hook_command.to_string();

    HttpResponse::sse(move |sink: &mut dyn SseSink, cancel: CancelToken| {
        let ts = ag_ui_timestamp_ms();
        let (mut known, snapshot) = question_snapshot(
            &perms,
            &questions,
            wait,
            &claude_settings,
            &hook_command,
            Instant::now(),
        );
        if sink
            .write_event(
                "message",
                &ag_ui_run_started(&thread_id, &run_id, ts).to_json_string(),
            )
            .is_err()
        {
            return;
        }
        if sink
            .write_event(
                "message",
                &ag_ui_state_snapshot(snapshot, ts).to_json_string(),
            )
            .is_err()
        {
            return;
        }
        for entry in &known {
            let ev = ag_ui_custom("vitruvian.a2ui.surface", a2ui::surface_payload(entry), ts);
            if sink.write_event("message", &ev.to_json_string()).is_err() {
                return;
            }
        }
        if once {
            return;
        }

        let mut last_ka = Instant::now();
        loop {
            if cancel.wait_timeout(AGUI_POLL_INTERVAL) {
                return;
            }
            let current = pending_question_entries(&perms, &questions, Instant::now());
            let mut wrote = false;
            let now_ms = ag_ui_timestamp_ms();

            for entry in &current {
                let id = entry.get_str("id");
                if !known.iter().any(|k| k.get_str("id") == id) {
                    let added = ag_ui_custom("vitruvian.question.added", entry.clone(), now_ms);
                    if sink
                        .write_event("message", &added.to_json_string())
                        .is_err()
                    {
                        return;
                    }
                    let surface = ag_ui_custom(
                        "vitruvian.a2ui.surface",
                        a2ui::surface_payload(entry),
                        now_ms,
                    );
                    if sink
                        .write_event("message", &surface.to_json_string())
                        .is_err()
                    {
                        return;
                    }
                    wrote = true;
                }
            }

            for prev in &known {
                let id = prev.get_str("id");
                if !current.iter().any(|c| c.get_str("id") == id) {
                    let settled =
                        ag_ui_custom("vitruvian.question.settled", settled_payload(prev), now_ms);
                    if sink
                        .write_event("message", &settled.to_json_string())
                        .is_err()
                    {
                        return;
                    }
                    wrote = true;
                }
            }

            known = current;
            if wrote {
                last_ka = Instant::now();
            } else if last_ka.elapsed() >= AGUI_KEEPALIVE_INTERVAL {
                last_ka = Instant::now();
                if sink.write_event("ping", "{}").is_err() {
                    return;
                }
            }
        }
    })
}

/// `POST /v1/claude/questions/answer` (act tier):
/// `{"id", "action": {"name", "context"}}`.
/// `POST /v1/claude/questions/busy` (act tier, v1.19): someone is answering
/// this question on a screen right now, so do not hand it to the Mac yet. Body
/// `{"id":"q-1"}`. Pushes the deadline of a form or link to `by` from now,
/// never past `--permission-wait` from when it arrived; other kinds already
/// have that much, so nothing changes for them. `200 {"expires_at":…}`, or
/// `404` when the question is unknown, answered or expired.
pub fn handle_question_busy(
    req: &HttpRequest,
    perms: &PermissionBroker,
    questions: &QuestionBroker,
    by: Duration,
) -> HttpResponse {
    if req.method != "POST" {
        return HttpResponse::method_not_allowed("POST");
    }
    let parsed = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::error(400, &e),
    };
    let id = parsed.get_str("id");
    if id.is_empty() {
        return HttpResponse::error(400, "id is required");
    }
    let now = Instant::now();
    let expires_at = if id.starts_with("p-") {
        // A permission question keeps the full wait from the start.
        perms
            .list(now)
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| p.expires_at)
    } else {
        questions.extend(id, now, by)
    };
    match expires_at {
        Some(t) => HttpResponse::json(200, &obj(vec![("expires_at", s(&t.to_rfc3339_nano()))])),
        None => HttpResponse::error(
            404,
            "no such pending question (unknown, already answered, or expired)",
        ),
    }
}

pub fn handle_question_answer(
    req: &HttpRequest,
    perms: &PermissionBroker,
    questions: &QuestionBroker,
) -> HttpResponse {
    if req.method != "POST" {
        return HttpResponse::method_not_allowed("POST");
    }
    let parsed = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::error(400, &e),
    };
    let id = parsed.get_str("id");
    let action = parsed.get("action").cloned().unwrap_or(JsonValue::Null);
    let name = action.get_str("name");
    if name.is_empty() {
        return HttpResponse::error(400, "action.name is required");
    }
    let empty = JsonValue::Object(JsonMap::new());
    let context = match action.get("context") {
        None | Some(JsonValue::Null) => &empty,
        Some(c @ JsonValue::Object(_)) => c,
        Some(_) => return HttpResponse::error(400, "action.context must be an object"),
    };
    let gone = || {
        HttpResponse::error(
            404,
            "no such pending question (unknown, already answered, or expired)",
        )
    };
    let now = Instant::now();

    if id.starts_with("p-") {
        let a = match check_permission_answer(name, context) {
            Ok(a) => a,
            Err(e) => return HttpResponse::error(400, &e),
        };
        let decision = a.decision.clone();
        return match perms.answer(id, a, now) {
            Some(p) => {
                log_act("claude", &format!("{decision} {} in {}", p.tool, p.project));
                HttpResponse::json(200, &empty)
            }
            None => gone(),
        };
    }

    let Some(q) = questions.get(id, now) else {
        return gone();
    };
    let output = match check_answer(&q.spec, name, context) {
        Ok(o) => o,
        Err(e) => return HttpResponse::error(400, &e),
    };
    match questions.answer(id, output, Instant::now()) {
        Some(q) => {
            log_act(
                "claude",
                &format!("{name} {} in {}", q.spec.kind(), q.project),
            );
            // The phone opens the link from the helper's own copy, never from its screen.
            match &q.spec {
                Spec::Link { url, .. } if name == ACTION_OPEN => {
                    HttpResponse::json(200, &obj(vec![("open_url", s(url))]))
                }
                _ => HttpResponse::json(200, &empty),
            }
        }
        None => gone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_util::{http_request, HttpRequest};
    use crate::permission::tests::PermAgent;
    use crate::permission::{permission_detail, permission_summary, DEFAULT_ASKER};
    use std::sync::atomic::Ordering;

    const PERMISSION_IN: &str = include_str!("../../testdata/questions/permission.input.json");
    const CHOICE_IN: &str = include_str!("../../testdata/questions/choice.input.json");
    const PLAN_IN: &str = include_str!("../../testdata/questions/plan.input.json");
    const FORM_IN: &str = include_str!("../../testdata/questions/form.input.json");
    const PERMISSION_A2UI: &str = include_str!("../../testdata/questions/permission.a2ui.json");
    const CHOICE_A2UI: &str = include_str!("../../testdata/questions/choice.a2ui.json");
    const PLAN_A2UI: &str = include_str!("../../testdata/questions/plan.a2ui.json");
    const FORM_A2UI: &str = include_str!("../../testdata/questions/form.a2ui.json");
    const LINK_IN: &str = include_str!("../../testdata/questions/link.input.json");
    const LINK_A2UI: &str = include_str!("../../testdata/questions/link.a2ui.json");
    const PAIR_A2UI: &str = include_str!("../../testdata/questions/pair.a2ui.json");

    fn parse(raw: &str) -> JsonValue {
        JsonValue::parse(raw).unwrap()
    }

    fn spec_of(raw: &str) -> Spec {
        match classify(&parse(raw)) {
            Classified::Question(s) => s,
            other => panic!("not a question: {other:?}"),
        }
    }

    fn ctx(raw: &str) -> JsonValue {
        parse(raw)
    }

    /// Compares a screen with its golden file. With GOLDEN_UPDATE_DIR set,
    /// writes the golden instead (bazel test --test_env=GOLDEN_UPDATE_DIR=…
    /// --spawn_strategy=local), so a change in the screens is reviewed as a
    /// diff of the files.
    fn assert_golden(name: &str, golden: &str, screen: Vec<JsonValue>) {
        let mut got = JsonValue::Array(screen).to_json_pretty();
        got.push('\n');
        if let Ok(dir) = std::env::var("GOLDEN_UPDATE_DIR") {
            std::fs::write(format!("{dir}/{name}.a2ui.json"), &got).unwrap();
            return;
        }
        // Compared as JSON: the repo formatter may re-indent the files.
        let want = JsonValue::parse(golden).expect("golden is JSON");
        let have = JsonValue::parse(&got).unwrap();
        assert!(
            have == want,
            "{name}.a2ui.json is stale (see assert_golden); the code now builds:\n{got}"
        );
    }

    #[test]
    fn test_golden_screens() {
        let p = parse(PERMISSION_IN);
        assert_eq!(classify(&p), Classified::Permission);
        let tool = p.get_str("tool_name");
        let raw_input = p.get("tool_input").unwrap().to_json_string();
        let header = ScreenHeader {
            surface_id: "p-1",
            project: "acme",
        };
        assert_golden(
            "permission",
            PERMISSION_A2UI,
            a2ui::permission_screen(
                &header,
                DEFAULT_ASKER,
                tool,
                &permission_detail(tool, &raw_input),
            ),
        );
        for (name, input, golden) in [
            ("choice", CHOICE_IN, CHOICE_A2UI),
            ("plan", PLAN_IN, PLAN_A2UI),
            ("form", FORM_IN, FORM_A2UI),
            ("link", LINK_IN, LINK_A2UI),
        ] {
            let header = ScreenHeader {
                surface_id: "q-1",
                project: "acme",
            };
            assert_golden(
                name,
                golden,
                a2ui::question_screen(&header, &spec_of(input)),
            );
        }
        // A pairing request comes from Vitruvian Hub, not a hook input.
        let pair = Spec::Pair {
            screen: "Lake Office display".to_string(),
            code: "482917".to_string(),
        };
        let header = ScreenHeader {
            surface_id: "q-1",
            project: "",
        };
        assert_golden("pair", PAIR_A2UI, a2ui::question_screen(&header, &pair));
    }

    #[test]
    fn test_a_pairing_request_takes_only_allow_or_deny() {
        let pair = Spec::Pair {
            screen: "Lake".to_string(),
            code: "482917".to_string(),
        };
        let empty = ctx("{}");
        assert_eq!(check_answer(&pair, "allow", &empty).unwrap(), s("allow"));
        assert_eq!(check_answer(&pair, "deny", &empty).unwrap(), s("deny"));
        for other in ["approve", "submit", "open", "mac", "answer", ""] {
            assert!(check_answer(&pair, other, &empty).is_err(), "{other}");
        }
        assert_eq!(pair.kind(), KIND_PAIR);
        assert_eq!(pair.summary(), "Lake wants to answer Claude");
        assert_eq!(pair.notification_title(), "Lake wants to answer Claude");
    }

    /// Every component a screen names exists, ids are unique, one is "root",
    /// and only the basic catalog's components appear.
    #[test]
    fn test_screens_are_well_formed() {
        let basic = [
            "Text",
            "Button",
            "Row",
            "Column",
            "Card",
            "CheckBox",
            "ChoicePicker",
            "TextField",
            "Divider",
        ];
        let header = ScreenHeader {
            surface_id: "q-1",
            project: "",
        };
        let mut screens = vec![a2ui::permission_screen(
            &header,
            DEFAULT_ASKER,
            "Bash",
            "ls",
        )];
        for input in [CHOICE_IN, PLAN_IN, FORM_IN] {
            screens.push(a2ui::question_screen(&header, &spec_of(input)));
        }
        screens.push(a2ui::question_screen(
            &header,
            &Spec::Pair {
                screen: "Lake".to_string(),
                code: "482917".to_string(),
            },
        ));
        for screen in screens {
            // v0.9, as the phone's renderer reads it: the surface, its data
            // (the whole model at "/"), then the components.
            assert_eq!(screen.len(), 3);
            for m in &screen {
                assert_eq!(m.get_str("version"), "v0.9");
            }
            let create = screen[0].get("createSurface").unwrap();
            assert_eq!(create.get_str("surfaceId"), "q-1");
            assert_eq!(
                create.get_str("catalogId"),
                "https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json"
            );
            let data = screen[1].get("updateDataModel").unwrap();
            assert_eq!(data.get_str("surfaceId"), "q-1");
            assert_eq!(data.get_str("path"), "/");
            assert!(data.get("value").unwrap().as_object().is_some());
            // Bindings are {"path": …}; v1.0's "@path" would bind nothing.
            assert!(!JsonValue::Array(screen.clone())
                .to_json_string()
                .contains("@path"));
            let comps = screen[2]
                .get("updateComponents")
                .unwrap()
                .get("components")
                .unwrap()
                .as_array()
                .unwrap();
            let ids: Vec<&str> = comps.iter().map(|c| c.get_str("id")).collect();
            let mut uniq = ids.clone();
            uniq.sort();
            uniq.dedup();
            assert_eq!(uniq.len(), ids.len(), "duplicate ids in {ids:?}");
            assert!(ids.contains(&"root"));
            for c in comps {
                assert!(basic.contains(&c.get_str("component")), "{c:?}");
                // Not a v0.9 property: the phone's renderer drops it, so its text is lost.
                assert!(c.get("placeholder").is_none(), "{c:?}");
                let mut refs: Vec<&str> = Vec::new();
                if let Some(ch) = c.get("children").and_then(|v| v.as_array()) {
                    refs.extend(ch.iter().filter_map(|v| v.as_str()));
                }
                if let Some(ch) = c.get("child").and_then(|v| v.as_str()) {
                    refs.push(ch);
                }
                for r in refs {
                    assert!(ids.contains(&r), "{r} is referenced but not defined");
                }
            }
        }
    }

    #[test]
    fn test_classify() {
        assert_eq!(classify(&parse(PERMISSION_IN)), Classified::Permission);
        assert_eq!(spec_of(CHOICE_IN).kind(), KIND_CHOICE);
        assert_eq!(spec_of(PLAN_IN).kind(), KIND_PLAN);
        assert_eq!(spec_of(FORM_IN).kind(), KIND_FORM);

        let asks = [
            // Links the phone must not open stay on the Mac.
            r#"{"hook_event_name":"Elicitation","mode":"url","url":"file:///etc/passwd"}"#,
            r#"{"hook_event_name":"Elicitation","mode":"url"}"#,
            // Shapes the phone's controls cannot draw.
            r#"{"hook_event_name":"Elicitation","mode":"form","requested_schema":{"type":"object","properties":{"a":{"type":"object"}}}}"#,
            r#"{"hook_event_name":"Elicitation","mode":"form","requested_schema":{"type":"object","properties":{"a":{"type":"array","items":{"type":"string"}}}}}"#,
            r#"{"hook_event_name":"Elicitation","mode":"form","requested_schema":{"type":"object","properties":{"a":{"enum":[1,2]}}}}"#,
            r#"{"hook_event_name":"Elicitation","mode":"form"}"#,
            // Malformed or oversized multiple choice.
            r#"{"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion","tool_input":{}}"#,
            r#"{"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Q","options":[{"label":"A"},{"label":"A"}]}]}}"#,
            r#"{"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Q","options":[]},{"question":"Q","options":[]}]}}"#,
            r#"{"hook_event_name":"PermissionRequest","tool_name":"ExitPlanMode","tool_input":"x"}"#,
            r#"{"hook_event_name":"PermissionRequest"}"#,
            r#"{"hook_event_name":"Stop"}"#,
        ];
        for raw in asks {
            assert!(matches!(classify(&parse(raw)), Classified::Ask(_)), "{raw}");
        }
        // A titled enum (oneOf) is a picker.
        let titled = r#"{"hook_event_name":"Elicitation","requested_schema":{"properties":{"a":{"type":"string","oneOf":[{"const":"x","title":"Ex"},{"const":"y"}]}}}}"#;
        match spec_of(titled) {
            Spec::Form { fields, .. } => assert_eq!(
                fields[0].ty,
                FieldType::Enum {
                    values: vec!["x".into(), "y".into()],
                    labels: vec!["Ex".into(), "y".into()],
                }
            ),
            other => panic!("{other:?}"),
        }
    }

    fn decision(out: &JsonValue) -> &JsonValue {
        out.get("hookSpecificOutput")
            .unwrap()
            .get("decision")
            .unwrap()
    }

    #[test]
    fn test_choice_answers() {
        let spec = spec_of(CHOICE_IN);
        let original = parse(CHOICE_IN).get("tool_input").unwrap().clone();

        let out = check_answer(
            &spec,
            ACTION_ANSWER,
            // A forged "questions" in the context must not reach Claude.
            &ctx(r#"{"q0_picked":["Tea","Juice"],"q0_other":"","q1_picked":["Blue"],"q1_other":"","questions":[]}"#),
        )
        .unwrap();
        let d = decision(&out);
        assert_eq!(
            out.get("hookSpecificOutput")
                .unwrap()
                .get_str("hookEventName"),
            "PermissionRequest"
        );
        assert_eq!(d.get_str("behavior"), "allow");
        let updated = d.get("updatedInput").unwrap();
        assert_eq!(updated.get("questions"), original.get("questions"));
        let answers = updated.get("answers").unwrap();
        assert_eq!(
            answers.get("Which drinks should the menu offer?").unwrap(),
            &JsonValue::Array(vec![
                JsonValue::String("Tea".into()),
                JsonValue::String("Juice".into())
            ])
        );
        assert_eq!(answers.get_str("Which colour do you prefer?"), "Blue");

        // Free text instead of an option; a single pick given as a string.
        let out = check_answer(
            &spec,
            ACTION_ANSWER,
            &ctx(
                r#"{"q0_picked":[],"q0_other":"  Something purple and fizzy ","q1_picked":"Red"}"#,
            ),
        )
        .unwrap();
        let answers = decision(&out)
            .get("updatedInput")
            .unwrap()
            .get("answers")
            .unwrap();
        assert_eq!(
            answers.get_str("Which drinks should the menu offer?"),
            "Something purple and fizzy"
        );
        assert_eq!(answers.get_str("Which colour do you prefer?"), "Red");

        let long = "x".repeat(OTHER_MAX_RUNES + 1);
        let rejects = [
            (
                r#"{"q0_picked":["Tea"]}"#.to_string(),
                "question 2 has no answer",
            ),
            (
                r#"{"q0_picked":["Tea"],"q0_other":"and cake","q1_picked":["Red"]}"#.to_string(),
                "not both",
            ),
            (
                r#"{"q0_picked":["Coffee"],"q1_picked":["Red"]}"#.to_string(),
                "not one of its options",
            ),
            (
                r#"{"q0_picked":["Tea"],"q1_picked":["Red","Blue"]}"#.to_string(),
                "takes one option",
            ),
            (
                r#"{"q0_picked":["Tea","Tea"],"q1_picked":["Red"]}"#.to_string(),
                "picked twice",
            ),
            (
                r#"{"q0_picked":[1],"q1_picked":["Red"]}"#.to_string(),
                "not text",
            ),
            (
                format!(r#"{{"q0_other":"{long}","q1_picked":["Red"]}}"#),
                "longer than 1000",
            ),
        ];
        for (c, want) in rejects {
            let err = check_answer(&spec, ACTION_ANSWER, &ctx(&c)).unwrap_err();
            assert!(err.contains(want), "{c}: {err}");
        }
        assert!(check_answer(&spec, ACTION_SUBMIT, &ctx("{}")).is_err());
        assert!(check_answer(&spec, ACTION_APPROVE, &ctx("{}")).is_err());
    }

    #[test]
    fn test_answers_are_keyed_by_the_question_text_as_sent() {
        let spec = spec_of(
            r#"{"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Pick one ","options":[{"label":"A"}]}]}}"#,
        );
        let out = check_answer(&spec, ACTION_ANSWER, &ctx(r#"{"q0_picked":["A"]}"#)).unwrap();
        let answers = decision(&out)
            .get("updatedInput")
            .unwrap()
            .get("answers")
            .unwrap();
        assert_eq!(answers.get_str("Pick one "), "A");
        // The screen shows the trimmed text.
        let header = ScreenHeader {
            surface_id: "q-1",
            project: "",
        };
        let screen = JsonValue::Array(a2ui::question_screen(&header, &spec)).to_json_string();
        assert!(screen.contains(r#""text":"Pick one""#), "{screen}");
    }

    #[test]
    fn test_plan_answers() {
        let spec = spec_of(PLAN_IN);
        let original = parse(PLAN_IN).get("tool_input").unwrap().clone();

        let out = check_answer(&spec, ACTION_APPROVE, &ctx(r#"{"mode":"default"}"#)).unwrap();
        let d = decision(&out);
        assert_eq!(d.get_str("behavior"), "allow");
        assert_eq!(d.get("updatedInput").unwrap(), &original);
        assert!(d.get("updatedPermissions").is_none());

        let out = check_answer(&spec, ACTION_APPROVE, &ctx(r#"{"mode":"auto"}"#)).unwrap();
        let d = decision(&out);
        assert_eq!(d.get("updatedInput").unwrap(), &original);
        assert_eq!(
            d.get("updatedPermissions").unwrap().to_json_string(),
            r#"[{"type":"setMode","mode":"auto","destination":"session"}]"#
        );

        for bad in [r#"{"mode":"bypassPermissions"}"#, r#"{}"#] {
            assert!(
                check_answer(&spec, ACTION_APPROVE, &ctx(bad)).is_err(),
                "{bad}"
            );
        }

        let out = check_answer(&spec, ACTION_DENY, &ctx(r#"{"note":" add a step "}"#)).unwrap();
        assert_eq!(decision(&out).get_str("behavior"), "deny");
        assert_eq!(decision(&out).get_str("message"), "add a step");
        let out = check_answer(&spec, ACTION_DENY, &ctx(r#"{"note":""}"#)).unwrap();
        assert_eq!(decision(&out).get_str("message"), KEEP_PLANNING_DEFAULT);
        let long = format!(r#"{{"note":"{}"}}"#, "y".repeat(400));
        let out = check_answer(&spec, ACTION_DENY, &ctx(&long)).unwrap();
        assert!(decision(&out).get_str("message").chars().count() <= DENY_MESSAGE_MAX_RUNES);

        assert!(check_answer(&spec, ACTION_ANSWER, &ctx("{}")).is_err());
    }

    #[test]
    fn test_form_answers() {
        let spec = spec_of(FORM_IN);
        let content_of = |out: &JsonValue| -> JsonValue {
            let h = out.get("hookSpecificOutput").unwrap();
            assert_eq!(h.get_str("hookEventName"), "Elicitation");
            assert_eq!(h.get_str("action"), "accept");
            h.get("content").unwrap().clone()
        };

        // Form fields are f0..f3 in schema order: name, env, replicas, confirm.
        let out = check_answer(
            &spec,
            ACTION_SUBMIT,
            &ctx(r#"{"f0":"Ada","f1":["prod"],"f2":"3","f3":true,"extra":"dropped"}"#),
        )
        .unwrap();
        assert_eq!(
            content_of(&out).to_json_string(),
            r#"{"name":"Ada","env":"prod","replicas":3,"confirm":true}"#
        );

        // Optional fields left empty are left out.
        let out = check_answer(
            &spec,
            ACTION_SUBMIT,
            &ctx(r#"{"f0":"Ada","f1":"dev","f2":""}"#),
        )
        .unwrap();
        assert_eq!(
            content_of(&out).to_json_string(),
            r#"{"name":"Ada","env":"dev"}"#
        );

        let long = format!(r#"{{"f0":"{}","f1":["dev"]}}"#, "n".repeat(41));
        let huge = format!(
            r#"{{"f0":"{}","f1":["dev"]}}"#,
            "n".repeat(FORM_STRING_MAX_BYTES + 1)
        );
        let rejects = [
            (r#"{"f1":["dev"]}"#.to_string(), "Name is required"),
            (r#"{"f0":"Ada"}"#.to_string(), "Environment is required"),
            (
                r#"{"f0":"Ada","f1":["staging"]}"#.to_string(),
                "not one of its options",
            ),
            (
                r#"{"f0":"Ada","f1":["dev","prod"]}"#.to_string(),
                "pick one option",
            ),
            (
                r#"{"f0":"Ada","f1":["dev"],"f2":"2.5"}"#.to_string(),
                "whole number",
            ),
            (
                r#"{"f0":"Ada","f1":["dev"],"f2":"11"}"#.to_string(),
                "out of range",
            ),
            (
                r#"{"f0":"Ada","f1":["dev"],"f2":"many"}"#.to_string(),
                "must be a number",
            ),
            (
                r#"{"f0":"Ada","f1":["dev"],"f3":"yes"}"#.to_string(),
                "on or off",
            ),
            (r#"{"f0":5,"f1":["dev"]}"#.to_string(), "must be text"),
            (long, "wrong length"),
            (huge, "too long"),
        ];
        for (c, want) in rejects {
            let err = check_answer(&spec, ACTION_SUBMIT, &ctx(&c)).unwrap_err();
            assert!(err.contains(want), "{c}: {err}");
        }

        // Integers are exact: large values are refused, never clamped.
        let unbounded = spec_of(
            r#"{"hook_event_name":"Elicitation","requested_schema":{"properties":{"n":{"type":"integer"}}}}"#,
        );
        for (v, want) in [
            (r#""99999999999999999999""#, Err("out of range")),
            ("1e30", Err("out of range")),
            (r#""9007199254740993""#, Err("out of range")),
            (r#""2.5""#, Err("whole number")),
            (r#""-42""#, Ok("-42")),
            ("7", Ok("7")),
            (r#""9007199254740991""#, Ok("9007199254740991")),
        ] {
            let got = check_answer(&unbounded, ACTION_SUBMIT, &ctx(&format!(r#"{{"f0":{v}}}"#)));
            match (got, want) {
                (Ok(out), Ok(n)) => assert_eq!(
                    content_of(&out).to_json_string(),
                    format!(r#"{{"n":{n}}}"#),
                    "{v}"
                ),
                (Err(e), Err(w)) => assert!(e.contains(w), "{v}: {e}"),
                (got, want) => panic!("{v}: got {got:?}, want {want:?}"),
            }
        }

        let out = check_answer(&spec, ACTION_DECLINE, &ctx("{}")).unwrap();
        assert_eq!(
            out.to_json_string(),
            r#"{"hookSpecificOutput":{"hookEventName":"Elicitation","action":"decline"}}"#
        );
        assert!(check_answer(&spec, ACTION_APPROVE, &ctx("{}")).is_err());
    }

    #[test]
    fn test_permission_answers() {
        let a = check_permission_answer(ACTION_APPROVE, &ctx("{}")).unwrap();
        assert_eq!(a.decision, "allow");
        let a = check_permission_answer(ACTION_DENY, &ctx(r#"{"note":"not now"}"#)).unwrap();
        assert_eq!(
            (a.decision.as_str(), a.message.as_str()),
            ("deny", "not now")
        );
        assert!(check_permission_answer(ACTION_ANSWER, &ctx("{}")).is_err());
        assert_eq!(
            permission_output(&a).unwrap().to_json_string(),
            r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"not now"}}}"#
        );
        let ask = PermissionAnswer {
            decision: DECISION_ASK.into(),
            message: String::new(),
        };
        assert!(permission_output(&ask).is_none());
    }

    #[test]
    fn test_summaries_and_titles() {
        assert_eq!(
            spec_of(CHOICE_IN).summary(),
            "Which drinks should the menu offer?"
        );
        assert_eq!(spec_of(PLAN_IN).summary(), "Add NOTES.md");
        assert_eq!(spec_of(FORM_IN).summary(), "Where should this go?");
        assert_eq!(
            spec_of(CHOICE_IN).notification_title(),
            "Claude has a question"
        );
        assert_eq!(
            spec_of(PLAN_IN).notification_title(),
            "Claude's plan is ready"
        );
        assert_eq!(
            spec_of(FORM_IN).notification_title(),
            "deploy needs details"
        );
        let p = parse(PERMISSION_IN);
        let raw = p.get("tool_input").unwrap().to_json_string();
        assert!(!permission_summary("Bash", &raw).is_empty());
    }

    #[test]
    fn test_long_plans_are_cut_with_a_note() {
        let big = format!("{}tail", "a".repeat(PLAN_MAX_BYTES));
        let (shown, cut) = plan_for_phone(&big);
        assert!(cut);
        assert!(shown.len() <= PLAN_MAX_BYTES);
        let input = format!(
            r#"{{"hook_event_name":"PermissionRequest","tool_name":"ExitPlanMode","tool_input":{{"plan":"{big}"}}}}"#
        );
        let spec = spec_of(&input);
        let header = ScreenHeader {
            surface_id: "q-1",
            project: "",
        };
        let screen = JsonValue::Array(a2ui::question_screen(&header, &spec)).to_json_string();
        assert!(screen.contains("the full plan is on the Mac"));
        // Approval still echoes the whole plan, not the cut one.
        let out = check_answer(&spec, ACTION_APPROVE, &ctx(r#"{"mode":"default"}"#)).unwrap();
        assert!(out.to_json_string().contains("tail"));
    }

    // --- over HTTP ---------------------------------------------------------

    const ASK: &str = "/v1/claude/questions/ask";

    fn wait_questions(a: &PermAgent, n: usize) -> Vec<JsonValue> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let (status, body) = a.do_act("GET", "/v1/claude/questions", "");
            assert_eq!(status, 200);
            let pending = body.get("pending").unwrap().as_array().unwrap().to_vec();
            if pending.len() >= n {
                return pending;
            }
            assert!(Instant::now() < deadline, "only {} pending", pending.len());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn test_a_phone_without_a2ui_gets_ask_at_once() {
        let a = PermAgent::new(Duration::from_secs(5));
        for body in [CHOICE_IN, PLAN_IN, FORM_IN] {
            let start = Instant::now();
            let (status, reply) = a
                .ask_at(ASK, body)
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            assert_eq!(status, 200);
            assert_eq!(reply.get_str("decision"), "ask");
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        assert!(a.questions.is_empty());
        // Permission questions still park, for old phones and new.
        let _p = a.ask_at(ASK, PERMISSION_IN);
        a.wait_pending(1);
    }

    #[test]
    fn test_choice_round_trip_over_http() {
        let a = PermAgent::new(Duration::from_secs(5));
        a.a2ui.store(true, Ordering::SeqCst);
        let reply = a.ask_at(ASK, CHOICE_IN);
        let pending = wait_questions(&a, 1);
        let q = &pending[0];
        assert_eq!(q.get_str("kind"), "choice");
        assert_eq!(q.get_str("project"), "acme");
        assert_eq!(q.get_str("summary"), "Which drinks should the menu offer?");
        assert_eq!(q.get("a2ui").unwrap().as_array().unwrap().len(), 3);
        let id = q.get_str("id").to_string();

        // A failed check is a 400 with a reason, and the question stays open.
        let (status, body) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            &format!(
                r#"{{"id":"{id}","action":{{"name":"answer","context":{{"q0_picked":["Tea"]}}}}}}"#
            ),
        );
        assert_eq!(status, 400);
        assert!(body.get_str("error").contains("question 2"), "{body:?}");
        assert_eq!(a.questions.len(), 1);

        let (status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            &format!(r#"{{"id":"{id}","action":{{"name":"answer","context":{{"q0_picked":["Water"],"q1_picked":["Blue"]}}}}}}"#),
        );
        assert_eq!(status, 200);
        let (status, reply) = reply.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(status, 200);
        let answers = reply
            .get("output")
            .unwrap()
            .get("hookSpecificOutput")
            .unwrap()
            .get("decision")
            .unwrap()
            .get("updatedInput")
            .unwrap()
            .get("answers")
            .unwrap()
            .to_json_string();
        assert_eq!(
            answers,
            r#"{"Which drinks should the menu offer?":["Water"],"Which colour do you prefer?":"Blue"}"#
        );

        // Answering twice, or an unknown id: 404.
        let (status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            &format!(r#"{{"id":"{id}","action":{{"name":"answer","context":{{}}}}}}"#),
        );
        assert_eq!(status, 404);
    }

    /// Another app that asks through the hook endpoint (Vitruvian Desktop
    /// Relay) is named on its card instead of Claude, its folder line is left
    /// out when it only repeats that name, and its card offers no note, since
    /// only Claude reads one.
    #[test]
    fn test_another_app_is_named_on_its_card() {
        const RELAY_IN: &str = r#"{"hook_event_name":"PermissionRequest","session_id":"vitruvian-desktop-relay","cwd":"/Vitruvian Desktop Relay","asker":"Vitruvian Desktop Relay","tool_name":"start_process","tool_input":{"request":"Run: ls"}}"#;
        let a = PermAgent::new(Duration::from_secs(5));
        let _reply = a.ask_at(ASK, RELAY_IN);
        let old = a.wait_pending(1);
        assert_eq!(old[0].get_str("asker"), "Vitruvian Desktop Relay");
        let pending = wait_questions(&a, 1);
        assert_eq!(pending[0].get_str("project"), "");
        let screen = pending[0].get("a2ui").unwrap().to_json_string();
        assert!(
            screen.contains(r#""text":"Vitruvian Desktop Relay wants to: start_process""#),
            "{screen}"
        );
        assert!(!screen.contains("Claude"), "{screen}");
        assert!(!screen.contains(r#""id":"project""#), "{screen}");
        assert!(!screen.contains("TextField"), "{screen}");
        assert!(!screen.contains("/note"), "{screen}");
    }

    /// Claude Code's own questions look exactly as before.
    #[test]
    fn test_claudes_card_is_unchanged() {
        let a = PermAgent::new(Duration::from_secs(5));
        let _reply = a.ask_at(ASK, PERMISSION_IN);
        let old = a.wait_pending(1);
        assert_eq!(old[0].get_str("asker"), "Claude");
        let pending = wait_questions(&a, 1);
        let screen = pending[0].get("a2ui").unwrap().to_json_string();
        assert!(screen.contains("Claude wants to: Bash"), "{screen}");
        assert!(screen.contains("Note for Claude if you deny"), "{screen}");
    }

    #[test]
    fn test_permission_through_the_questions_endpoint() {
        let a = PermAgent::new(Duration::from_secs(5));
        let reply = a.ask_at(ASK, PERMISSION_IN);
        // Old phones still see it on the old list.
        let old = a.wait_pending(1);
        assert_eq!(old[0].get_str("tool"), "Bash");
        // New phones see it with its screen.
        let pending = wait_questions(&a, 1);
        assert_eq!(pending[0].get_str("kind"), "permission");
        let id = pending[0].get_str("id").to_string();
        assert!(id.starts_with("p-"));

        let (status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            &format!(r#"{{"id":"{id}","action":{{"name":"submit"}}}}"#),
        );
        assert_eq!(status, 400);
        let (status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            &format!(r#"{{"id":"{id}","action":{{"name":"deny","context":{{"note":"use make clean"}}}}}}"#),
        );
        assert_eq!(status, 200);
        let (_, reply) = reply.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            reply.get("output").unwrap().to_json_string(),
            r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"use make clean"}}}"#
        );
    }

    #[test]
    fn test_question_timeout_falls_back_to_ask() {
        let a = PermAgent::new(Duration::from_millis(150));
        a.a2ui.store(true, Ordering::SeqCst);
        let (status, reply) = a
            .ask_at(ASK, PLAN_IN)
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert_eq!(status, 200);
        assert_eq!(reply.get_str("decision"), "ask");
        assert!(a.questions.is_empty());
        let (status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            r#"{"id":"q-1","action":{"name":"deny"}}"#,
        );
        assert_eq!(status, 404);
    }

    #[test]
    fn test_answer_request_shape() {
        let a = PermAgent::new(Duration::from_secs(5));
        for (body, want) in [
            (r#"{"id":"q-1"}"#, 400),
            (r#"{"id":"q-1","action":{"name":""}}"#, 400),
            (
                r#"{"id":"q-1","action":{"name":"deny","context":[1]}}"#,
                400,
            ),
            (r#"{"id":"q-9","action":{"name":"deny"}}"#, 404),
            ("not json", 400),
        ] {
            let (status, _) = a.do_act("POST", "/v1/claude/questions/answer", body);
            assert_eq!(status, want, "{body}");
        }
    }

    #[test]
    fn test_questions_ask_is_loopback_and_hook_token_only() {
        let a = PermAgent::new(Duration::from_secs(5));
        let gate = || true;
        let deps = AskDeps {
            store: &a.store,
            perms: &a.perms,
            questions: &a.questions,
            wait: Duration::from_secs(5),
            form_wait: FORM_WAIT_DEFAULT,
            notifier: None,
            a2ui_phone: &gate,
        };
        let req = |addr: &str, tok: &str| {
            let mut r = HttpRequest::new_test("POST", ASK, CHOICE_IN);
            r.remote_addr = addr.to_string();
            r.headers = vec![("Authorization".to_string(), format!("Bearer {tok}"))];
            r
        };
        assert_eq!(
            handle_question_ask(&req("100.64.0.9:5000", &a.hook_tok), &deps).status,
            403
        );
        // The act token is not the hook token.
        assert_ne!(
            handle_question_ask(&req("127.0.0.1:5000", &a.act_tok), &deps).status,
            200
        );
        let (status, _) = {
            let url = format!("{}{}", a.server.url(), ASK);
            let (s, _, b) = http_request(
                "POST",
                &url,
                &[("Authorization", "Bearer nope")],
                Some(CHOICE_IN.as_bytes()),
                Duration::from_secs(5),
            )
            .unwrap();
            (s, b)
        };
        assert_ne!(status, 200);
    }

    // --- A question answered on the Mac (the stale-question gap) ---

    const SETTLED: &str = "/v1/claude/questions/settled";

    /// The `PostToolUse` input Claude Code sends once the call in `ask_input`
    /// has run: the same call, keys in another order, fields added to the
    /// input (`added`), and the tool's response.
    fn finished(ask_input: &str, event: &str, added: &[(&str, JsonValue)]) -> String {
        let a = JsonValue::parse(ask_input).unwrap();
        let mut input = JsonMap::new();
        if let Some(JsonValue::Object(m)) = a.get("tool_input") {
            for (k, v) in m.iter().rev() {
                input.insert(k.clone(), v.clone());
            }
        }
        for (k, v) in added {
            input.insert(k.to_string(), v.clone());
        }
        obj(vec![
            ("tool_response", s("ok")),
            ("tool_input", JsonValue::Object(input)),
            ("tool_name", s(a.get_str("tool_name"))),
            ("hook_event_name", s(event)),
            ("session_id", s(a.get_str("session_id"))),
            ("tool_use_id", s("toolu_1")),
        ])
        .to_json_string()
    }

    fn settle(a: &PermAgent, body: &str) -> (u16, JsonValue) {
        a.ask_at(SETTLED, body)
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
    }

    #[test]
    fn test_settles_matches_only_the_same_call() {
        let input = JsonValue::parse(r#"{"command":"make","description":"build"}"#).unwrap();
        let reordered = JsonValue::parse(r#"{"description":"build","command":"make"}"#).unwrap();
        let more =
            JsonValue::parse(r#"{"command":"make","description":"build","answers":{"a":"b"}}"#)
                .unwrap();
        let other = JsonValue::parse(r#"{"command":"make clean","description":"build"}"#).unwrap();
        assert!(settles("s-1", "Bash", &input, "s-1", "Bash", &input));
        assert!(settles("s-1", "Bash", &reordered, "s-1", "Bash", &input));
        assert!(settles("s-1", "Bash", &more, "s-1", "Bash", &input));
        assert!(!settles("s-1", "Bash", &other, "s-1", "Bash", &input));
        assert!(!settles("s-2", "Bash", &input, "s-1", "Bash", &input));
        assert!(!settles("s-1", "Write", &input, "s-1", "Bash", &input));
        // Missing a field the parked call had.
        let less = JsonValue::parse(r#"{"command":"make"}"#).unwrap();
        assert!(!settles("s-1", "Bash", &less, "s-1", "Bash", &input));
        // No session or tool: never a match (a malformed report drops nothing).
        assert!(!settles("", "Bash", &input, "", "Bash", &input));
        assert!(!settles("s-1", "", &input, "s-1", "", &input));
        // Nested objects compare in any key order, arrays in order.
        let n1 = JsonValue::parse(r#"{"q":[{"a":1,"b":2}]}"#).unwrap();
        let n2 = JsonValue::parse(r#"{"q":[{"b":2,"a":1}]}"#).unwrap();
        let n3 = JsonValue::parse(r#"{"q":[{"b":2,"a":1,"c":3}]}"#).unwrap();
        assert!(settles("s", "T", &n2, "s", "T", &n1));
        assert!(!settles("s", "T", &n3, "s", "T", &n1));
    }

    #[test]
    fn test_settle_drops_the_oldest_matching_request_only() {
        let a = PermAgent::new(Duration::from_secs(30));
        // Two identical prompts (Claude shows them one at a time; the first
        // one answered is the first one parked).
        let r1 = a.ask_at(ASK, PERMISSION_IN);
        a.wait_pending(1);
        let _r2 = a.ask_at(ASK, PERMISSION_IN);
        let pending = a.wait_pending(2);
        let second = pending[1].get_str("id").to_string();

        let (status, body) = settle(&a, &finished(PERMISSION_IN, "PostToolUse", &[]));
        assert_eq!(status, 200);
        assert_eq!(body.get_i64("dropped"), 1);
        let left = a.wait_pending(1);
        assert_eq!(left[0].get_str("id"), second);
        // The dropped request's hook gets "ask" and exits; Claude ignores it.
        let (status, reply) = r1.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(status, 200);
        assert_eq!(reply.get_str("decision"), "ask");
    }

    #[test]
    fn test_a_permission_approved_on_the_mac_leaves_the_phone() {
        let a = PermAgent::new(Duration::from_secs(30));
        let reply = a.ask_at(ASK, PERMISSION_IN);
        wait_questions(&a, 1);
        let start = Instant::now();
        // A failing command reports PostToolUseFailure instead.
        let (status, body) = settle(&a, &finished(PERMISSION_IN, "PostToolUseFailure", &[]));
        assert_eq!(status, 200);
        assert_eq!(body.get_i64("dropped"), 1);
        let (_, reply) = reply.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(reply.get_str("decision"), "ask");
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(wait_questions(&a, 0).is_empty());
        // The phone's late answer: gone.
        let (status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            r#"{"id":"p-1","action":{"name":"approve"}}"#,
        );
        assert_eq!(status, 404);
    }

    #[test]
    fn test_a_question_answered_on_the_mac_leaves_the_phone() {
        let a = PermAgent::new(Duration::from_secs(30));
        a.a2ui.store(true, Ordering::SeqCst);
        for input in [CHOICE_IN, PLAN_IN] {
            let reply = a.ask_at(ASK, input);
            wait_questions(&a, 1);
            // Claude adds the answers to the input once they are given.
            let answers = obj(vec![("Which colour do you prefer?", s("Blue"))]);
            let (_, body) = settle(
                &a,
                &finished(
                    input,
                    "PostToolUse",
                    &[("answers", answers), ("annotations", obj(vec![]))],
                ),
            );
            assert_eq!(body.get_i64("dropped"), 1, "{input}");
            let (_, reply) = reply.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(reply.get_str("decision"), "ask");
            assert!(a.questions.is_empty());
        }
    }

    #[test]
    fn test_another_call_finishing_leaves_the_question() {
        let a = PermAgent::new(Duration::from_secs(30));
        a.a2ui.store(true, Ordering::SeqCst);
        let _reply = a.ask_at(ASK, CHOICE_IN);
        wait_questions(&a, 1);
        let sid = format!(
            "\"{}\"",
            JsonValue::parse(PERMISSION_IN)
                .unwrap()
                .get_str("session_id")
        );
        let other_session = PERMISSION_IN.replace(&sid, "\"another-session\"");
        for body in [
            // A different tool in the same session (a parallel Read, say).
            finished(PERMISSION_IN, "PostToolUse", &[]),
            // The same question asked in another session.
            finished(
                &CHOICE_IN.replace(&sid, "\"another-session\""),
                "PostToolUse",
                &[],
            ),
            other_session,
        ] {
            let (status, b) = settle(&a, &body);
            assert!(status == 200 || status == 400, "{status}");
            assert_eq!(b.get_i64("dropped"), 0, "{body}");
        }
        assert_eq!(a.questions.len(), 1);
        for bad in [
            "not json",
            r#"{"tool_name":"Bash"}"#,
            r#"{"session_id":"s"}"#,
        ] {
            assert_eq!(settle(&a, bad).0, 400, "{bad}");
        }
        assert_eq!(a.questions.len(), 1);
    }

    #[test]
    fn test_settled_is_loopback_and_hook_token_only() {
        let a = PermAgent::new(Duration::from_secs(5));
        let body = finished(PERMISSION_IN, "PostToolUse", &[]);
        let req = |addr: &str, tok: &str| {
            let mut r = HttpRequest::new_test("POST", SETTLED, body.as_str());
            r.remote_addr = addr.to_string();
            r.headers = vec![("Authorization".to_string(), format!("Bearer {tok}"))];
            r
        };
        let call =
            |r: HttpRequest| handle_question_settled(&r, &a.store, &a.perms, &a.questions).status;
        assert_eq!(call(req("100.64.0.9:5000", &a.hook_tok)), 403);
        assert_ne!(call(req("127.0.0.1:5000", &a.act_tok)), 200);
        assert_eq!(call(req("127.0.0.1:5000", &a.hook_tok)), 200);
        let mut get = req("127.0.0.1:5000", &a.hook_tok);
        get.method = "GET".to_string();
        assert_eq!(call(get), 405);
    }

    #[test]
    fn test_a_question_whose_hook_is_killed_leaves_the_phone() {
        // A "No" or Escape on the Mac: Claude Code kills the waiting hook
        // (measured on 2.1.336), so its connection closes.
        let a = PermAgent::new(Duration::from_secs(30));
        a.a2ui.store(true, Ordering::SeqCst);
        let mut stream = std::net::TcpStream::connect(&a.server.addr).unwrap();
        let req = format!(
            "POST {ASK} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{}",
            a.hook_tok,
            CHOICE_IN.len(),
            CHOICE_IN
        );
        std::io::Write::write_all(&mut stream, req.as_bytes()).unwrap();
        wait_questions(&a, 1);
        drop(stream);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !a.questions.is_empty() {
            assert!(Instant::now() < deadline, "the question outlived its hook");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    // --- v1.19: a screen says someone is still answering ---

    const BUSY: &str = "/v1/claude/questions/busy";

    /// How long the hook takes to answer a form while `ping` runs on another
    /// thread with the question's id.
    fn form_reply_after(a: &PermAgent, ping: impl Fn(&PermAgent, &str)) -> (Duration, JsonValue) {
        a.a2ui.store(true, Ordering::SeqCst);
        let start = Instant::now();
        let rx = a.ask_at(ASK, FORM_IN);
        let id = wait_questions(a, 1)[0].get_str("id").to_string();
        ping(a, &id);
        let (status, reply) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(status, 200);
        (start.elapsed(), reply)
    }

    #[test]
    fn test_a_busy_screen_holds_a_form_until_it_stops_up_to_the_full_wait() {
        // Without pings the form goes to the Mac after its short window.
        let a = PermAgent::with_form_wait(Duration::from_millis(3000), Duration::from_millis(300));
        let (took, reply) = form_reply_after(&a, |_, _| {});
        assert_eq!(reply.get_str("decision"), "ask");
        assert!(took < Duration::from_millis(1100), "no pings: {took:?}");

        // Pinging every 100 ms for 1.4 s keeps it open past the short window;
        // once the pings stop, it goes to the Mac a window later.
        let a = PermAgent::with_form_wait(Duration::from_millis(3000), Duration::from_millis(300));
        let (took, reply) = form_reply_after(&a, |a, id| {
            let until = Instant::now() + Duration::from_millis(1400);
            while Instant::now() < until {
                let (status, body) = a.do_act("POST", BUSY, &format!(r#"{{"id":"{id}"}}"#));
                assert_eq!(status, 200, "{body:?}");
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        assert_eq!(reply.get_str("decision"), "ask");
        assert!(took >= Duration::from_millis(1500), "pinged: {took:?}");
        assert!(took < Duration::from_millis(2900), "pinged: {took:?}");

        // Pinging forever still ends at the full wait (--permission-wait).
        let a = PermAgent::with_form_wait(Duration::from_millis(1500), Duration::from_millis(300));
        let (took, reply) = form_reply_after(&a, |a, id| {
            let until = Instant::now() + Duration::from_millis(4000);
            while Instant::now() < until {
                let (status, _) = a.do_act("POST", BUSY, &format!(r#"{{"id":"{id}"}}"#));
                if status == 404 {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        assert_eq!(reply.get_str("decision"), "ask");
        assert!(took >= Duration::from_millis(1450), "capped: {took:?}");
        assert!(took < Duration::from_millis(2900), "capped: {took:?}");
    }

    #[test]
    fn test_a_busy_form_can_still_be_answered() {
        // The form's first window has to outlast the time it takes to see the
        // question and say "busy". At 300 ms a busy Mac sometimes took longer,
        // the form had already gone to the Mac, and "busy" got a 404. Nothing
        // here waits out either window: the decline below ends the question.
        let a = PermAgent::with_form_wait(Duration::from_secs(60), Duration::from_secs(10));
        a.a2ui.store(true, Ordering::SeqCst);
        let rx = a.ask_at(ASK, FORM_IN);
        let id = wait_questions(&a, 1)[0].get_str("id").to_string();
        let before = wait_questions(&a, 1)[0].get_str("expires_at").to_string();
        let (status, body) = a.do_act("POST", BUSY, &format!(r#"{{"id":"{id}"}}"#));
        assert_eq!(status, 200);
        assert!(
            body.get_str("expires_at") > before.as_str(),
            "{body:?} vs {before}"
        );
        // The list shows the new deadline.
        assert_eq!(
            wait_questions(&a, 1)[0].get_str("expires_at"),
            body.get_str("expires_at")
        );
        let (status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            &format!(r#"{{"id":"{id}","action":{{"name":"decline"}}}}"#),
        );
        assert_eq!(status, 200);
        let (_, reply) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            reply
                .get("output")
                .unwrap()
                .get("hookSpecificOutput")
                .unwrap()
                .get_str("action"),
            "decline"
        );
    }

    #[test]
    fn test_busy_request_shape() {
        let a = PermAgent::new(Duration::from_secs(5));
        for (body, want) in [
            ("{}", 400),
            ("not json", 400),
            (r#"{"id":"q-9"}"#, 404),
            (r#"{"id":"p-9"}"#, 404),
        ] {
            let (status, _) = a.do_act("POST", BUSY, body);
            assert_eq!(status, want, "{body}");
        }
    }

    #[test]
    fn test_extend_never_shortens_and_stops_at_the_cap() {
        let b = QuestionBroker::starting_at(0);
        let now = Instant::now();
        let q = Question {
            id: String::new(),
            session_id: String::new(),
            project: String::new(),
            cwd: String::new(),
            spec: Spec::Link {
                server: "s".to_string(),
                message: "m".to_string(),
                url: "https://example.com".to_string(),
                host: "example.com".to_string(),
            },
            tool: String::new(),
            tool_input: JsonValue::Null,
            created_at: Timestamp::now(),
            expires_at: Timestamp::now(),
            expires_instant: now + Duration::from_secs(10),
            latest_instant: now + Duration::from_secs(20),
        };
        let (q, _rx) = b.add(q).unwrap();
        // A short push does not pull the deadline in.
        b.extend(&q.id, now, Duration::from_secs(1)).unwrap();
        assert_eq!(b.deadline(&q.id), Some(now + Duration::from_secs(10)));
        // A long one stops at the cap.
        b.extend(&q.id, now, Duration::from_secs(60)).unwrap();
        assert_eq!(b.deadline(&q.id), Some(now + Duration::from_secs(20)));
        // Expired: nothing to extend.
        assert!(b
            .extend(&q.id, now + Duration::from_secs(30), Duration::from_secs(5))
            .is_none());
    }

    #[test]
    fn test_form_wait_is_clamped_to_ten_seconds_and_the_hook_limit() {
        assert_eq!(
            clamp_form_wait(Duration::from_secs(1)),
            Duration::from_secs(10)
        );
        assert_eq!(
            clamp_form_wait(Duration::from_secs(60)),
            Duration::from_secs(60)
        );
        assert_eq!(
            clamp_form_wait(Duration::from_secs(600)),
            Duration::from_secs(140)
        );
        assert_eq!(FORM_WAIT_DEFAULT, Duration::from_secs(90));
    }

    #[test]
    fn test_a_form_waits_for_a_screen_at_most_ninety_seconds_by_default() {
        // The Mac form shows only once the hook replies, so a form's window is
        // short; the others keep the full wait (the Mac dialog is up anyway).
        let a = PermAgent::new(Duration::from_secs(120));
        a.a2ui.store(true, Ordering::SeqCst);
        let _f = a.ask_at(ASK, FORM_IN);
        let _c = a.ask_at(ASK, CHOICE_IN);
        let pending = wait_questions(&a, 2);
        let window = |kind: &str| {
            let q = pending.iter().find(|q| q.get_str("kind") == kind).unwrap();
            let c = Timestamp::parse_rfc3339(q.get_str("created_at")).unwrap();
            let e = Timestamp::parse_rfc3339(q.get_str("expires_at")).unwrap();
            e.unix_secs() - c.unix_secs()
        };
        assert_eq!(window("form"), 90);
        assert_eq!(window("choice"), 120);
        // A shorter --permission-wait still wins.
        let form = match classify(&JsonValue::parse(FORM_IN).unwrap()) {
            Classified::Question(s) => s,
            _ => panic!("form did not classify"),
        };
        assert_eq!(
            phone_window(&form, Duration::from_secs(8)),
            Duration::from_secs(8)
        );
    }

    #[test]
    fn test_ids_are_not_reused_after_a_restart() {
        // Each run numbers from the time it started, so a restarted helper never hands out an
        // id the phone may still hold for an older question (it would show the old screen, and
        // an Approve on it would approve the new request).
        let base = crate::permission::id_base();
        assert!(base > 1_700_000_000_000, "not a clock: {base}");
        let perms = PermissionBroker::new();
        let questions = QuestionBroker::new();
        let req = |n: &str| PermissionRequest {
            id: String::new(),
            session_id: n.to_string(),
            project: String::new(),
            cwd: String::new(),
            tool: "Bash".to_string(),
            tool_input: JsonValue::Null,
            summary: String::new(),
            detail: String::new(),
            created_at: Timestamp::now(),
            expires_at: Timestamp::now(),
            expires_instant: Instant::now() + Duration::from_secs(5),
            asker: DEFAULT_ASKER.to_string(),
        };
        let (p, _rx) = perms.add(req("s")).unwrap();
        assert_eq!(p.id, format!("p-{}", base + 1));
        let a = JsonValue::parse(PLAN_IN).unwrap();
        let spec = match classify(&a) {
            Classified::Question(s) => s,
            _ => panic!("plan did not classify"),
        };
        let (q, _rx) = questions
            .add(Question {
                id: String::new(),
                session_id: "s".into(),
                project: String::new(),
                cwd: String::new(),
                spec,
                tool: String::new(),
                tool_input: JsonValue::Null,
                created_at: Timestamp::now(),
                expires_at: Timestamp::now(),
                expires_instant: Instant::now() + Duration::from_secs(5),
                latest_instant: Instant::now() + Duration::from_secs(5),
            })
            .unwrap();
        assert_eq!(q.id, format!("q-{}", base + 1));
        // A run that starts later starts above every id this one gave out.
        std::thread::sleep(Duration::from_millis(3));
        let later = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        assert!(later > base + 1);
    }

    #[test]
    fn test_which_links_the_phone_may_open() {
        let ok = |u: &str, host: &str| assert_eq!(parse_link(u).unwrap().1, host, "{u}");
        ok("https://login.example/a?b=c", "login.example");
        ok("HTTP://Example.COM:8080/x", "example.com");
        ok("https://[::1]:9/x", "::1");
        ok("  https://a.example  ", "a.example");
        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "intent://scan/#Intent;scheme=zxing;end",
            "ftp://x.example/f",
            "https://",
            "https:///path",
            // The real host is evil.example; a plausible one goes in front.
            "https://bank.example@evil.example/login",
            "https://a.example/with space",
            "https://a.example/\u{7}bell",
            // Look-alike and escaped hosts.
            "https://p\u{430}ypal.com/login",
            "https://%62ank.example/",
        ] {
            assert!(parse_link(bad).is_err(), "{bad:?} should stay on the Mac");
        }
        let long = format!("https://a.example/{}", "x".repeat(LINK_MAX_BYTES));
        assert!(parse_link(&long).is_err());
    }

    #[test]
    fn test_link_answers() {
        let spec = spec_of(LINK_IN);
        assert_eq!(spec.kind(), KIND_LINK);
        assert_eq!(spec.notification_title(), "billing wants to open a link");
        assert_eq!(
            check_answer(&spec, "open", &JsonValue::Null)
                .unwrap()
                .to_json_string(),
            r#"{"hookSpecificOutput":{"hookEventName":"Elicitation","action":"accept"}}"#
        );
        assert_eq!(
            check_answer(&spec, "decline", &JsonValue::Null)
                .unwrap()
                .to_json_string(),
            r#"{"hookSpecificOutput":{"hookEventName":"Elicitation","action":"decline"}}"#
        );
        assert_eq!(
            check_answer(&spec, "mac", &JsonValue::Null).unwrap(),
            JsonValue::Null
        );
        for bad in ["submit", "approve", "answer", ""] {
            assert!(check_answer(&spec, bad, &JsonValue::Null).is_err(), "{bad}");
        }
        // A form-length window: the Mac shows its dialog only once the hook replies.
        assert_eq!(
            phone_window(&spec, Duration::from_secs(120)),
            FORM_WAIT_DEFAULT
        );
    }

    #[test]
    fn test_a_link_opened_on_the_phone() {
        let a = PermAgent::new(Duration::from_secs(30));
        a.a2ui.store(true, Ordering::SeqCst);
        let reply = a.ask_at(ASK, LINK_IN);
        let pending = wait_questions(&a, 1);
        assert_eq!(pending[0].get_str("kind"), "link");
        let id = pending[0].get_str("id").to_string();
        let (status, body) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            &format!(r#"{{"id":"{id}","action":{{"name":"open","context":{{}}}}}}"#),
        );
        assert_eq!(status, 200);
        // The link to open is the helper's own copy, never anything the phone sent.
        assert_eq!(
            body.get_str("open_url"),
            "https://login.billing.example/oauth/authorize?client=claude&state=abc123"
        );
        let (_, reply) = reply.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            reply.get("output").unwrap().to_json_string(),
            r#"{"hookSpecificOutput":{"hookEventName":"Elicitation","action":"accept"}}"#
        );
    }

    #[test]
    fn test_a_link_left_to_the_mac() {
        let a = PermAgent::new(Duration::from_secs(30));
        a.a2ui.store(true, Ordering::SeqCst);
        let reply = a.ask_at(ASK, LINK_IN);
        let id = wait_questions(&a, 1)[0].get_str("id").to_string();
        let (status, body) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            &format!(r#"{{"id":"{id}","action":{{"name":"mac"}}}}"#),
        );
        assert_eq!(status, 200);
        assert!(body.get("open_url").is_none());
        // No output: Claude Code shows its own dialog straight away.
        let (_, reply) = reply.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(reply.get_str("decision"), "ask");
        assert!(reply.get("output").is_none());
    }

    fn parse_sse_json_events(raw: &str) -> Vec<(String, JsonValue)> {
        let mut out = Vec::new();
        let mut event_name = String::new();
        let mut data_lines: Vec<String> = Vec::new();
        let flush =
            |ev: &mut String, data: &mut Vec<String>, out: &mut Vec<(String, JsonValue)>| {
                if data.is_empty() && ev.is_empty() {
                    return;
                }
                let payload = data.join("\n");
                let parsed = JsonValue::parse(&payload).unwrap_or(JsonValue::Null);
                out.push((ev.clone(), parsed));
                ev.clear();
                data.clear();
            };
        for raw_line in raw.lines() {
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty() {
                flush(&mut event_name, &mut data_lines, &mut out);
            } else if line.starts_with(':') {
                continue;
            } else if let Some(ev) = line.strip_prefix("event:") {
                event_name = ev.trim_start_matches(' ').to_string();
            } else if let Some(d) = line.strip_prefix("data:") {
                data_lines.push(d.trim_start_matches(' ').to_string());
            }
        }
        flush(&mut event_name, &mut data_lines, &mut out);
        out
    }

    fn read_next_sse_json(
        reader: &mut std::io::BufReader<std::net::TcpStream>,
    ) -> Option<(String, JsonValue)> {
        use std::io::BufRead;
        let mut event_name = String::new();
        let mut data_lines: Vec<String> = Vec::new();
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).ok()?;
            if n == 0 {
                if data_lines.is_empty() && event_name.is_empty() {
                    return None;
                }
                let parsed = JsonValue::parse(&data_lines.join("\n")).unwrap_or(JsonValue::Null);
                return Some((event_name, parsed));
            }
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                if !data_lines.is_empty() || !event_name.is_empty() {
                    let parsed =
                        JsonValue::parse(&data_lines.join("\n")).unwrap_or(JsonValue::Null);
                    return Some((event_name, parsed));
                }
            } else if trimmed.starts_with(':') {
                continue;
            } else if let Some(ev) = trimmed.strip_prefix("event:") {
                event_name = ev.trim_start_matches(' ').to_string();
            } else if let Some(d) = trimmed.strip_prefix("data:") {
                data_lines.push(d.trim_start_matches(' ').to_string());
            }
        }
    }

    #[test]
    fn test_ag_ui_stream_once_emits_snapshot_and_surfaces() {
        let a = PermAgent::new(Duration::from_secs(30));
        a.a2ui.store(true, Ordering::SeqCst);
        let _perm = a.ask_at(ASK, PERMISSION_IN);
        let _choice = a.ask_at(ASK, CHOICE_IN);
        let _ = wait_questions(&a, 2);

        let auth = format!("Bearer {}", a.act_tok);
        let resp = crate::http_util::http_do(
            "GET",
            &format!(
                "{}/v1/claude/ag-ui/stream?once=1&threadId=th-1&runId=run-1",
                a.server.url()
            ),
            &[("Authorization", &auth)],
            &[],
            Some(Duration::from_secs(5)),
        )
        .unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.header("Content-Type"), "text/event-stream");

        let events = parse_sse_json_events(&resp.body_string());
        assert_eq!(events.len(), 4, "events: {events:?}");
        assert_eq!(events[0].0, "message");
        assert_eq!(events[0].1.get_str("type"), "RUN_STARTED");
        assert_eq!(
            events[0].1.get_str("protocolVersion"),
            AGUI_PROTOCOL_VERSION
        );
        assert_eq!(events[0].1.get_str("threadId"), "th-1");
        assert_eq!(events[0].1.get_str("runId"), "run-1");

        assert_eq!(events[1].1.get_str("type"), "STATE_SNAPSHOT");
        let snap = events[1].1.get("snapshot").unwrap();
        assert_eq!(snap.get_i64("wait_seconds"), 30);
        let pending = snap.get("pending").unwrap().as_array().unwrap();
        assert_eq!(pending.len(), 2);

        for (idx, ev) in events[2..].iter().enumerate() {
            assert_eq!(ev.1.get_str("type"), "CUSTOM");
            assert_eq!(ev.1.get_str("name"), "vitruvian.a2ui.surface");
            let val = ev.1.get("value").unwrap();
            assert_eq!(val.get_str("version"), crate::a2ui::A2UI_VERSION);
            assert_eq!(val.get_str("catalogId"), crate::a2ui::BASIC_CATALOG);
            assert_eq!(val.get_str("surfaceId"), pending[idx].get_str("id"));
            assert_eq!(val.get("messages").unwrap().as_array().unwrap().len(), 3);
        }
    }

    #[test]
    fn test_ag_ui_stream_live_emits_added_and_settled() {
        let a = PermAgent::new(Duration::from_secs(30));
        a.a2ui.store(true, Ordering::SeqCst);

        let auth = format!("Bearer {}", a.act_tok);
        let (status, headers, mut reader, ctrl) = crate::http_util::http_open_stream(
            "GET",
            &format!("{}/v1/claude/ag-ui/stream", a.server.url()),
            &[("Authorization", &auth)],
            &[],
        )
        .unwrap();
        assert_eq!(status, 200);
        let ct = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        assert_eq!(ct, "text/event-stream");

        let (_, ev0) = read_next_sse_json(&mut reader).expect("RUN_STARTED");
        assert_eq!(ev0.get_str("type"), "RUN_STARTED");
        let (_, ev1) = read_next_sse_json(&mut reader).expect("STATE_SNAPSHOT");
        assert_eq!(ev1.get_str("type"), "STATE_SNAPSHOT");
        assert!(ev1
            .get("snapshot")
            .unwrap()
            .get("pending")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());

        let hook_reply = a.ask_at(ASK, CHOICE_IN);

        let mut saw_added = false;
        let mut saw_surface = false;
        while !(saw_added && saw_surface) {
            let (_, ev) = read_next_sse_json(&mut reader).expect("live added event");
            if ev.get_str("type") != "CUSTOM" {
                continue;
            }
            match ev.get_str("name") {
                "vitruvian.question.added" => {
                    let v = ev.get("value").unwrap();
                    assert_eq!(v.get_str("id"), "q-1");
                    assert_eq!(v.get_str("kind"), "choice");
                    saw_added = true;
                }
                "vitruvian.a2ui.surface" => {
                    let v = ev.get("value").unwrap();
                    assert_eq!(v.get_str("surfaceId"), "q-1");
                    assert_eq!(v.get("messages").unwrap().as_array().unwrap().len(), 3);
                    saw_surface = true;
                }
                _ => {}
            }
        }

        let (ans_status, _) = a.do_act(
            "POST",
            "/v1/claude/questions/answer",
            r#"{"id":"q-1","action":{"name":"answer","context":{"q0_picked":["Tea"],"q1_picked":["Red"]}}}"#,
        );
        assert_eq!(ans_status, 200);
        let _ = hook_reply.recv_timeout(Duration::from_secs(5)).unwrap();

        loop {
            let (_, ev) = read_next_sse_json(&mut reader).expect("live settled event");
            if ev.get_str("type") == "CUSTOM" && ev.get_str("name") == "vitruvian.question.settled"
            {
                let v = ev.get("value").unwrap();
                assert_eq!(v.get_str("id"), "q-1");
                assert_eq!(v.get_str("kind"), "choice");
                break;
            }
        }

        let _ = ctrl.shutdown(std::net::Shutdown::Both);
    }
}
