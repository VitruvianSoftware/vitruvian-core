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

//! Builds the A2UI screen the phone draws for one Claude question.
//!
//! This is the only file that names A2UI messages and components, so a rename
//! in the A2UI spec touches nothing else (docs/agent-questions.md). Only the
//! basic catalog is used: the phone draws native controls and runs no code
//! from the Mac.
//!
//! The screen's buttons carry fixed action names (`approve`, `deny`, `answer`,
//! `submit`, `decline`) and a context that the phone resolves from the data
//! model when tapped. `questions::check_answer` validates that context against
//! the stored question; nothing here is trusted on the way back.

use vitruvian_remote_macagent_metrics::json::{JsonMap, JsonValue};

use crate::permission::{permission_title, DEFAULT_ASKER};
use crate::questions::{ChoiceQuestion, FieldType, FormField, Spec};

/// A2UI protocol version written into every message envelope. v0.9, because
/// that is what the phone's renderer (androidx.a2ui 1.0.0-alpha03) reads; its
/// v1.0 support is "planned". The components and buttons used here are the
/// same in both; only the envelope differs (see `messages`).
pub const A2UI_VERSION: &str = "v0.9";
/// The v0.9 basic catalog. An identifier, not a URL anyone fetches.
pub const BASIC_CATALOG: &str = "https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json";

/// Builds the `vitruvian.a2ui.surface` custom-event payload for one pending
/// question entry (`GET /v1/claude/questions` shape).
pub fn surface_payload(entry: &JsonValue) -> JsonValue {
    let id = entry.get_str("id");
    let kind = entry.get_str("kind");
    let messages = entry
        .get("a2ui")
        .and_then(|v| v.as_array())
        .map(|a| a.to_vec())
        .unwrap_or_default();
    let catalog_id = messages
        .first()
        .and_then(|m| m.get("createSurface"))
        .and_then(|c| c.get_opt_str("catalogId"))
        .unwrap_or_else(|| BASIC_CATALOG.to_string());
    let mut m = JsonMap::new();
    m.insert("version", JsonValue::String(A2UI_VERSION.to_string()));
    m.insert("surfaceId", JsonValue::String(id.to_string()));
    m.insert("catalogId", JsonValue::String(catalog_id));
    if !kind.is_empty() {
        m.insert("kind", JsonValue::String(kind.to_string()));
    }
    m.insert("messages", JsonValue::Array(messages));
    JsonValue::Object(m)
}

pub const ACTION_APPROVE: &str = "approve";
pub const ACTION_DENY: &str = "deny";
pub const ACTION_ANSWER: &str = "answer";
pub const ACTION_SUBMIT: &str = "submit";
pub const ACTION_DECLINE: &str = "decline";
/// Open an MCP server's link on the phone (and accept the request).
pub const ACTION_OPEN: &str = "open";
/// Leave a link request to the Mac's own dialog.
pub const ACTION_ON_MAC: &str = "mac";
/// Let a screen answer Claude's questions (a pairing request; `deny` refuses it).
pub const ACTION_ALLOW: &str = "allow";

/// Plan approval modes offered on the plan screen. `default` leaves Claude in
/// the mode where it asks before edits; `auto` switches it to auto mode.
pub const PLAN_MODE_AUTO: &str = "auto";
pub const PLAN_MODE_DEFAULT: &str = "default";

/// What the screen needs to know about the question besides its spec.
pub struct ScreenHeader<'a> {
    pub surface_id: &'a str,
    pub project: &'a str,
}

/// The permission screen: the same facts the old Approve / Deny card shows.
/// `asker` names the app that asks (`permission::asker_name`). Only Claude
/// reads a deny note, so only Claude's card offers one.
pub fn permission_screen(
    h: &ScreenHeader,
    asker: &str,
    tool: &str,
    detail: &str,
) -> Vec<JsonValue> {
    let mut c = Components::default();
    let mut root = vec![c.text("title", &permission_title(asker, tool), None)];
    if !h.project.is_empty() {
        root.push(c.text("project", h.project, Some("caption")));
    }
    if !detail.is_empty() {
        root.push(c.text("detail", detail, None));
    }
    let note = asker == DEFAULT_ASKER;
    if note {
        root.push(c.text_field(
            "note",
            "Note for Claude if you deny (optional)",
            "/note",
            "longText",
        ));
    }
    let approve = c.button(
        "approve",
        "Approve",
        "primary",
        ACTION_APPROVE,
        JsonMap::new(),
    );
    let mut deny_ctx = JsonMap::new();
    if note {
        deny_ctx.insert("note", bind("/note"));
    }
    let deny = c.button("deny", "Deny", "default", ACTION_DENY, deny_ctx);
    root.push(c.row("actions", vec![approve, deny]));
    c.column("root", root);

    let mut model = JsonMap::new();
    if note {
        model.insert("note", JsonValue::String(String::new()));
    }
    messages(h.surface_id, model, c)
}

/// The screen for a question kind that the helper holds (`Spec`).
pub fn question_screen(h: &ScreenHeader, spec: &Spec) -> Vec<JsonValue> {
    match spec {
        Spec::Choice { questions, .. } => choice_screen(h, questions),
        Spec::Plan { plan, .. } => plan_screen(h, plan),
        Spec::Form {
            server,
            message,
            fields,
        } => form_screen(h, server, message, fields),
        Spec::Link {
            server,
            message,
            url,
            host,
        } => link_screen(h, server, message, url, host),
        Spec::Pair { screen, code } => pair_screen(h, screen, code),
    }
}

/// Six digits as two groups of three ("482 917"), easier to compare at a glance.
pub fn spaced_code(code: &str) -> String {
    if code.len() == 6 && code.is_ascii() {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_string()
    }
}

/// A screen asks to answer Claude's questions. The code is the one that screen
/// shows; the person allows it only if the two match, the way a TV sign-in is
/// confirmed on a phone.
fn pair_screen(h: &ScreenHeader, screen: &str, code: &str) -> Vec<JsonValue> {
    let mut c = Components::default();
    let mut root = vec![c.text("title", "Let a screen answer Claude?", None)];
    root.push(c.text(
        "message",
        &format!(
            "{screen} wants to answer Claude Code's questions on this network. Allow it only if it shows this code:"
        ),
        None,
    ));
    root.push(c.text("code", &spaced_code(code), Some("h2")));
    let allow = c.button("allow", "Allow", "primary", ACTION_ALLOW, JsonMap::new());
    let deny = c.button("deny", "Deny", "default", ACTION_DENY, JsonMap::new());
    root.push(c.row("actions", vec![allow, deny]));
    c.column("root", root);
    messages(h.surface_id, JsonMap::new(), c)
}

/// The longest stretch of a link shown under its host; the whole of it is opened.
const LINK_SHOWN_RUNES: usize = 300;

/// An MCP server asks to have a page opened. The host has a line of its own, so the person
/// sees where it goes before tapping; the full link follows, cut if long.
fn link_screen(
    h: &ScreenHeader,
    server: &str,
    message: &str,
    url: &str,
    host: &str,
) -> Vec<JsonValue> {
    let mut c = Components::default();
    let title = if server.is_empty() {
        "An MCP server wants to open a link".to_string()
    } else {
        format!("{server} wants to open a link")
    };
    let mut root = vec![c.text("title", &title, None)];
    if !h.project.is_empty() {
        root.push(c.text("project", h.project, Some("caption")));
    }
    if !message.is_empty() {
        root.push(c.text("message", message, None));
    }
    root.push(c.text("host", host, Some("h5")));
    root.push(c.text(
        "url",
        &crate::permission::truncate_runes(url, LINK_SHOWN_RUNES),
        Some("caption"),
    ));
    let open = c.button("open", "Open link", "primary", ACTION_OPEN, JsonMap::new());
    let decline = c.button(
        "decline",
        "Decline",
        "default",
        ACTION_DECLINE,
        JsonMap::new(),
    );
    root.push(c.row("actions", vec![open, decline]));
    root.push(c.button(
        "on_mac",
        "Show it on the Mac",
        "borderless",
        ACTION_ON_MAC,
        JsonMap::new(),
    ));
    c.column("root", root);
    messages(h.surface_id, JsonMap::new(), c)
}

fn choice_screen(h: &ScreenHeader, questions: &[ChoiceQuestion]) -> Vec<JsonValue> {
    let mut c = Components::default();
    let mut model = JsonMap::new();
    let mut root = vec![c.text("title", "Claude has a question", None)];
    if !h.project.is_empty() {
        root.push(c.text("project", h.project, Some("caption")));
    }
    let mut send_ctx = JsonMap::new();
    for (i, q) in questions.iter().enumerate() {
        let p = format!("q{i}");
        let mut col = Vec::new();
        if !q.header.is_empty() {
            col.push(c.text(&format!("{p}_header"), &q.header, Some("caption")));
        }
        col.push(c.text(&format!("{p}_text"), &q.question, None));
        let options: Vec<(String, String)> = q
            .options
            .iter()
            .map(|o| {
                let shown = if o.description.is_empty() {
                    o.label.clone()
                } else {
                    format!("{} — {}", o.label, o.description)
                };
                (shown, o.label.clone())
            })
            .collect();
        let variant = if q.multi_select {
            "multipleSelection"
        } else {
            "mutuallyExclusive"
        };
        col.push(c.choice_picker(
            &format!("{p}_picker"),
            None,
            &options,
            &format!("/{p}/picked"),
            variant,
        ));
        col.push(c.text_field(
            &format!("{p}_other"),
            "Other…",
            &format!("/{p}/other"),
            "shortText",
        ));
        let col_id = c.column(&format!("{p}_column"), col);
        root.push(c.card(&format!("{p}_card"), &col_id));

        let mut entry = JsonMap::new();
        entry.insert("picked", JsonValue::Array(Vec::new()));
        entry.insert("other", JsonValue::String(String::new()));
        model.insert(p.clone(), JsonValue::Object(entry));
        send_ctx.insert(format!("{p}_picked"), bind(&format!("/{p}/picked")));
        send_ctx.insert(format!("{p}_other"), bind(&format!("/{p}/other")));
    }
    root.push(c.button("send", "Send", "primary", ACTION_ANSWER, send_ctx));
    c.column("root", root);
    messages(h.surface_id, model, c)
}

fn plan_screen(h: &ScreenHeader, plan: &str) -> Vec<JsonValue> {
    let mut c = Components::default();
    let mut root = vec![c.text("title", "Claude's plan is ready", None)];
    if !h.project.is_empty() {
        root.push(c.text("project", h.project, Some("caption")));
    }
    let (shown, cut) = crate::questions::plan_for_phone(plan);
    root.push(c.text("plan", &shown, None));
    if cut {
        root.push(c.text(
            "plan_cut",
            "The plan is longer than this; the full plan is on the Mac.",
            Some("caption"),
        ));
    }
    root.push(c.divider("divider"));
    let mut auto_ctx = JsonMap::new();
    auto_ctx.insert("mode", JsonValue::String(PLAN_MODE_AUTO.to_string()));
    root.push(c.button(
        "approve_auto",
        "Approve, auto mode",
        "primary",
        ACTION_APPROVE,
        auto_ctx,
    ));
    let mut manual_ctx = JsonMap::new();
    manual_ctx.insert("mode", JsonValue::String(PLAN_MODE_DEFAULT.to_string()));
    root.push(c.button(
        "approve_manual",
        "Approve, I'll approve edits",
        "default",
        ACTION_APPROVE,
        manual_ctx,
    ));
    root.push(c.text_field("note", "What should change?", "/note", "longText"));
    let mut keep_ctx = JsonMap::new();
    keep_ctx.insert("note", bind("/note"));
    root.push(c.button(
        "keep_planning",
        "Keep planning",
        "default",
        ACTION_DENY,
        keep_ctx,
    ));
    c.column("root", root);

    let mut model = JsonMap::new();
    model.insert("note", JsonValue::String(String::new()));
    messages(h.surface_id, model, c)
}

fn form_screen(
    h: &ScreenHeader,
    server: &str,
    message: &str,
    fields: &[FormField],
) -> Vec<JsonValue> {
    let mut c = Components::default();
    let title = if server.is_empty() {
        "An MCP server needs details".to_string()
    } else {
        format!("{server} needs details")
    };
    let mut root = vec![c.text("title", &title, None)];
    if !h.project.is_empty() {
        root.push(c.text("project", h.project, Some("caption")));
    }
    if !message.is_empty() {
        root.push(c.text("message", message, None));
    }
    let mut values = JsonMap::new();
    let mut submit_ctx = JsonMap::new();
    for (i, f) in fields.iter().enumerate() {
        let key = format!("f{i}");
        let path = format!("/f/{key}");
        let base = if f.title.is_empty() {
            &f.name
        } else {
            &f.title
        };
        let label = if f.required {
            format!("{base} *")
        } else {
            base.clone()
        };
        match &f.ty {
            FieldType::Text { .. } => {
                root.push(c.text_field(&key, &label, &path, "shortText"));
                let d = f.default.as_ref().and_then(|v| v.as_str()).unwrap_or("");
                values.insert(key.clone(), JsonValue::String(d.to_string()));
            }
            FieldType::Number { .. } => {
                root.push(c.text_field(&key, &label, &path, "number"));
                let d = match &f.default {
                    Some(JsonValue::Number(n)) => n.clone(),
                    _ => String::new(),
                };
                values.insert(key.clone(), JsonValue::String(d));
            }
            FieldType::Boolean => {
                root.push(c.check_box(&key, &label, &path));
                let d = f
                    .default
                    .as_ref()
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                values.insert(key.clone(), JsonValue::Bool(d));
            }
            FieldType::Enum {
                values: vals,
                labels,
            } => {
                let options: Vec<(String, String)> = vals
                    .iter()
                    .zip(labels.iter())
                    .map(|(v, l)| (l.clone(), v.clone()))
                    .collect();
                root.push(c.choice_picker(
                    &key,
                    Some(&label),
                    &options,
                    &path,
                    "mutuallyExclusive",
                ));
                let picked = match f.default.as_ref().and_then(|v| v.as_str()) {
                    Some(d) if vals.iter().any(|v| v == d) => {
                        vec![JsonValue::String(d.to_string())]
                    }
                    _ => Vec::new(),
                };
                values.insert(key.clone(), JsonValue::Array(picked));
            }
        }
        // The server's help for the field, under it. (A2UI v0.9's TextField has no placeholder,
        // and a CheckBox or picker nowhere else to put it.)
        if !f.description.is_empty() {
            root.push(c.text(&format!("{key}_help"), &f.description, Some("caption")));
        }
        submit_ctx.insert(key.clone(), bind(&path));
    }
    let submit = c.button("submit", "Submit", "primary", ACTION_SUBMIT, submit_ctx);
    let decline = c.button(
        "decline",
        "Decline",
        "default",
        ACTION_DECLINE,
        JsonMap::new(),
    );
    root.push(c.row("actions", vec![submit, decline]));
    c.column("root", root);

    let mut model = JsonMap::new();
    model.insert("f", JsonValue::Object(values));
    messages(h.surface_id, model, c)
}

/// `{"path": "/x"}`: a value the phone reads from the screen's data model.
fn bind(path: &str) -> JsonValue {
    let mut m = JsonMap::new();
    m.insert("path", JsonValue::String(path.to_string()));
    JsonValue::Object(m)
}

fn envelope(kind: &str, body: JsonMap) -> JsonValue {
    let mut m = JsonMap::new();
    m.insert("version", JsonValue::String(A2UI_VERSION.to_string()));
    m.insert(kind, JsonValue::Object(body));
    JsonValue::Object(m)
}

/// The three v0.9 messages for one screen: the surface, its starting data
/// (v1.0 would carry it inside `createSurface`), then its components.
fn messages(surface_id: &str, model: JsonMap, c: Components) -> Vec<JsonValue> {
    let mut create = JsonMap::new();
    create.insert("surfaceId", JsonValue::String(surface_id.to_string()));
    create.insert("catalogId", JsonValue::String(BASIC_CATALOG.to_string()));
    let mut data = JsonMap::new();
    data.insert("surfaceId", JsonValue::String(surface_id.to_string()));
    data.insert("path", JsonValue::String("/".to_string()));
    data.insert("value", JsonValue::Object(model));
    let mut update = JsonMap::new();
    update.insert("surfaceId", JsonValue::String(surface_id.to_string()));
    update.insert("components", JsonValue::Array(c.list));
    vec![
        envelope("createSurface", create),
        envelope("updateDataModel", data),
        envelope("updateComponents", update),
    ]
}

/// A flat component list, in the order the components are first defined.
#[derive(Default)]
struct Components {
    list: Vec<JsonValue>,
}

impl Components {
    fn push(&mut self, id: &str, component: &str, props: Vec<(&str, JsonValue)>) -> String {
        let mut m = JsonMap::new();
        m.insert("id", JsonValue::String(id.to_string()));
        m.insert("component", JsonValue::String(component.to_string()));
        for (k, v) in props {
            m.insert(k, v);
        }
        self.list.push(JsonValue::Object(m));
        id.to_string()
    }

    fn text(&mut self, id: &str, text: &str, variant: Option<&str>) -> String {
        let mut props = vec![("text", JsonValue::String(text.to_string()))];
        if let Some(v) = variant {
            props.push(("variant", JsonValue::String(v.to_string())));
        }
        self.push(id, "Text", props)
    }

    fn text_field(&mut self, id: &str, label: &str, path: &str, variant: &str) -> String {
        let props = vec![
            ("label", JsonValue::String(label.to_string())),
            ("value", bind(path)),
            ("variant", JsonValue::String(variant.to_string())),
        ];
        self.push(id, "TextField", props)
    }

    fn check_box(&mut self, id: &str, label: &str, path: &str) -> String {
        self.push(
            id,
            "CheckBox",
            vec![
                ("label", JsonValue::String(label.to_string())),
                ("value", bind(path)),
            ],
        )
    }

    /// `options` are (label shown, value sent back).
    fn choice_picker(
        &mut self,
        id: &str,
        label: Option<&str>,
        options: &[(String, String)],
        path: &str,
        variant: &str,
    ) -> String {
        let opts = options
            .iter()
            .map(|(l, v)| {
                let mut m = JsonMap::new();
                m.insert("label", JsonValue::String(l.clone()));
                m.insert("value", JsonValue::String(v.clone()));
                JsonValue::Object(m)
            })
            .collect();
        let mut props = Vec::new();
        if let Some(l) = label {
            props.push(("label", JsonValue::String(l.to_string())));
        }
        props.push(("options", JsonValue::Array(opts)));
        props.push(("value", bind(path)));
        props.push(("variant", JsonValue::String(variant.to_string())));
        self.push(id, "ChoicePicker", props)
    }

    fn button(
        &mut self,
        id: &str,
        label: &str,
        variant: &str,
        action: &str,
        context: JsonMap,
    ) -> String {
        let label_id = self.text(&format!("{id}_label"), label, None);
        let mut event = JsonMap::new();
        event.insert("name", JsonValue::String(action.to_string()));
        event.insert("context", JsonValue::Object(context));
        let mut act = JsonMap::new();
        act.insert("event", JsonValue::Object(event));
        self.push(
            id,
            "Button",
            vec![
                ("child", JsonValue::String(label_id)),
                ("variant", JsonValue::String(variant.to_string())),
                ("action", JsonValue::Object(act)),
            ],
        )
    }

    fn column(&mut self, id: &str, children: Vec<String>) -> String {
        self.push(id, "Column", vec![("children", ids(children))])
    }

    fn row(&mut self, id: &str, children: Vec<String>) -> String {
        self.push(id, "Row", vec![("children", ids(children))])
    }

    fn card(&mut self, id: &str, child: &str) -> String {
        self.push(
            id,
            "Card",
            vec![("child", JsonValue::String(child.to_string()))],
        )
    }

    fn divider(&mut self, id: &str) -> String {
        self.push(id, "Divider", Vec::new())
    }
}

fn ids(children: Vec<String>) -> JsonValue {
    JsonValue::Array(children.into_iter().map(JsonValue::String).collect())
}
