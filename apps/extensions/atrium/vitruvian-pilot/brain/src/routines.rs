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

//! Routines: Freefall's `tasks/routines.py` and `server/routines.py`, ported.
//!
//! A task that finished in a client bound to one app (Private mode) can be
//! saved as a routine: the request, the app, and its steps, each a press,
//! focus or search-field type on an element named by role and label (a word
//! of the request for type, never the model's text), or "plan" for anything
//! else. "run <name>" replays a routine the client sent (`routines.set`)
//! without a model: each step must match exactly one enabled element in the
//! current table, and goes through the safety gate like any line. A step
//! that cannot be found hands the task to the model with what is left.
//! Nothing raw is kept: no coordinates, keys, typed text or AX values, and
//! a request or label that looks like a key, a password field or anything
//! unprintable is never saved.
//!
//! `tests/routines_parity.rs` holds reading, matching, recording and
//! resolving to Python's answers. One known difference: Python's `redact`
//! also scrubs the passwords of the proxies this process would use; this
//! port reads no proxy settings, so a request naming a proxy password could
//! be saved here where Python would refuse it.

use std::collections::BTreeMap;

use freefall_lines::commands::{element_name, quote};
use freefall_lines::elements::ElementTable;
use freefall_lines::{Command, LineParser, Parsed};
use freefall_pycompat::pattern::Flags;
use freefall_pycompat::re::PyRe;
use freefall_pycompat::text;
use icu_casemap::CaseMapper;
use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use serde_json::{Map, Value, json};

use crate::decide::local::readings;
use crate::element_gate::{
    Element, command_element, element_dialog, fast_field, fast_name_ok, parser_elements, sensitive,
};
use crate::providers::redact::{configured_secrets, redact};

pub const MAX_STEPS: usize = 40;
/// Routines a client may send at once (`catalog`).
pub const MAX_ROUTINES: usize = 32;

/// `elements.ACTIONABLE`: roles a step may name.
pub const ACTIONABLE: &[&str] = &[
    "AXButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXMenuItem",
    "AXMenuButton",
    "AXPopUpButton",
    "AXLink",
    "AXDisclosureTriangle",
    "AXTab",
    "AXTextField",
    "AXSecureTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "AXCell",
    "AXRow",
    "AXSlider",
    "AXIncrementor",
    "AXColorWell",
    // The controls the Windows and Linux clients report.
    "button",
    "field",
    "link",
    "tab",
    "menuitem",
    "cell",
    "row",
    "checkbox",
    "radio",
    "combobox",
    "slider",
];

/// `commands.MUTATING`.
const MUTATING: &[&str] = &[
    "click", "double", "drag", "type", "press", "hold", "scroll", "open", "copy", "el_press",
    "el_type", "el_focus",
];

/// Why a routine was refused; the client hears only "Invalid event".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

/// `str.casefold`.
fn casefold(s: &str) -> String {
    CaseMapper::new().fold_string(s).into_owned()
}

/// `str.isalpha`: every character a letter (general category L*), not empty.
fn is_alpha(s: &str) -> bool {
    let gc = CodePointMapData::<GeneralCategory>::new();
    !s.is_empty()
        && s.chars().all(|c| {
            matches!(
                gc.get(c),
                GeneralCategory::UppercaseLetter
                    | GeneralCategory::LowercaseLetter
                    | GeneralCategory::TitlecaseLetter
                    | GeneralCategory::ModifierLetter
                    | GeneralCategory::OtherLetter
            )
        })
}

/// `_public_line`: one printable line, not blank, at most `limit`
/// characters, that redaction leaves as it is (no key, token or URL
/// credential in it).
fn public_line(value: &str, limit: usize) -> bool {
    let n = text::len(value);
    let secrets = configured_secrets(
        std::env::vars()
            .collect::<Vec<_>>()
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str())),
    );
    n > 0
        && n <= limit
        && !text::strip(value).is_empty()
        && text::is_printable(value)
        && redact(value, &secrets) == value
}

fn public_value(value: &Value, limit: usize) -> bool {
    value.as_str().is_some_and(|s| public_line(s, limit))
}

fn name_of(el: &Element) -> String {
    element_name(&Value::Object(el.clone()))
}

fn role_of(el: &Element) -> &str {
    el.get("role").and_then(Value::as_str).unwrap_or("")
}

/// `DIALOG_ANSWER`: a button that answers a dialog, by its whole name.
fn dialog_answer() -> &'static PyRe {
    static RE: std::sync::OnceLock<PyRe> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        PyRe::new(
            r"^(ok|okay|yes|no|cancel|continue|allow|accept|confirm|apply|replace|overwrite|retry|ignore|abort|close|done)\W*$",
            Flags { ignore_case: true, ..Flags::default() },
        )
    })
}

/// The element answers a dialog. Only the Mac names the dialog around a
/// control (`_blind_dialog`): elsewhere the button's own name says it.
fn in_dialog(el: &Element) -> bool {
    !element_dialog(el).is_empty()
        || (!role_of(el).starts_with("AX") && dialog_answer().is_search(&name_of(el)))
}

/// `_search_field`: an ordinary named field the fast path may type into,
/// that is a search field (by role, or "search" in its name).
pub fn search_field(el: &Element) -> bool {
    fast_field(el) && (role_of(el) == "AXSearchField" || casefold(&name_of(el)).contains("search"))
}

/// `_word`: the request's word at `index` (from 1), when it is a plain
/// search term: letters only, at most 40, a name the fast path accepts.
pub fn word(request: &str, index: Option<&Value>) -> Result<String, Invalid> {
    let words = text::split(request);
    let i = index
        .and_then(|v| if v.is_boolean() { None } else { v.as_i64() })
        .filter(|i| *i >= 1 && (*i as usize) <= words.len())
        .ok_or(Invalid("invalid routine word"))?;
    let w = words[i as usize - 1];
    if text::len(w) > 40 || !is_alpha(w) || !fast_name_ok(w) {
        return Err(Invalid("not a plain search term"));
    }
    Ok(w.to_string())
}

/// `_valid_goal`: a request and an app name that may be saved.
pub fn valid_goal(request: &str, target: &str) -> bool {
    public_line(request, 512)
        && public_line(target, 256)
        && !readings(request).iter().any(|r| sensitive(r))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub action: String,
    pub role: String,
    pub label: String,
    /// The request's word a search-field type enters (from 1).
    pub word: Option<i64>,
}

impl Step {
    pub fn plan() -> Step {
        Step {
            action: "plan".into(),
            role: String::new(),
            label: String::new(),
            word: None,
        }
    }

    pub fn payload(&self) -> Value {
        if self.action == "plan" && self.role.is_empty() {
            return json!({ "action": "plan" });
        }
        let mut m = Map::new();
        m.insert("action".into(), json!(self.action));
        m.insert("role".into(), json!(self.role));
        m.insert("label".into(), json!(self.label));
        if let Some(w) = self.word {
            m.insert("word".into(), json!(w));
        }
        Value::Object(m)
    }

    /// `Step.read`: a step as a client sent it, checked as Python checks it.
    pub fn read(data: &Value, request: &str) -> Result<Step, Invalid> {
        if *data == json!({ "action": "plan" }) {
            return Ok(Step::plan());
        }
        let Some(d) = data.as_object() else {
            return Err(Invalid("invalid routine step"));
        };
        let action = d.get("action").and_then(Value::as_str);
        let role = d.get("role").and_then(Value::as_str);
        let (Some(action), Some(role)) = (action, role) else {
            return Err(Invalid("invalid routine action or role"));
        };
        if !["press", "focus", "type", "plan"].contains(&action) || !ACTIONABLE.contains(&role) {
            return Err(Invalid("invalid routine action or role"));
        }
        let label = d.get("label").cloned().unwrap_or(Value::Null);
        if !public_value(&label, 200) {
            return Err(Invalid("invalid routine label"));
        }
        let label = label.as_str().unwrap_or_default().to_string();
        let mut step = Step {
            action: action.into(),
            role: role.into(),
            label,
            word: None,
        };
        if action == "type" {
            let mut field = Element::new();
            field.insert("role".into(), json!(role));
            field.insert("title".into(), json!(step.label));
            if !search_field(&field) {
                return Err(Invalid("not a search field"));
            }
            word(request, d.get("word"))?;
            step.word = d.get("word").and_then(Value::as_i64);
        } else if d.contains_key("word") {
            return Err(Invalid("unexpected routine word"));
        }
        if *data != step.payload() {
            return Err(Invalid("unexpected routine field"));
        }
        Ok(step)
    }

    /// `Step.resolve`: the element line for exactly one enabled target in
    /// `table` (not in a dialog), or None.
    pub fn resolve(
        &self,
        table: &ElementTable,
        request: &str,
        windows_keys: bool,
    ) -> Option<Command> {
        if self.action == "plan" || table.truncated {
            return None;
        }
        let matches: Vec<&(i64, Element)> = table
            .elements
            .iter()
            .filter(|(_, el)| role_of(el) == self.role && name_of(el) == self.label)
            .collect();
        let [only] = matches[..] else {
            return None;
        };
        let (n, el) = only;
        if el.get("enabled") == Some(&Value::Bool(false)) || in_dialog(el) {
            return None;
        }
        let mut line = format!("{} #{n}", self.action);
        if self.action == "type" {
            if !search_field(el) {
                return None;
            }
            let w = word(request, self.word.map(Value::from).as_ref()).ok()?;
            line.push(' ');
            line.push_str(&quote(&w));
        }
        let mut parser = LineParser::new(
            Some(table.width),
            Some(table.height),
            "pixels",
            Some(parser_elements(table)),
            windows_keys,
        )
        .ok()?;
        match parser
            .feed(&format!("{line}\n"))
            .into_iter()
            .chain(parser.flush())
            .next()
        {
            Some(Parsed::Command(c)) => Some(c),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Routine {
    pub request: String,
    pub target: String,
    pub steps: Vec<Step>,
}

impl Routine {
    pub fn payload(&self) -> Value {
        json!({
            "request": self.request,
            "target": self.target,
            "steps": self.steps.iter().map(Step::payload).collect::<Vec<_>>(),
        })
    }

    /// `Routine.read`.
    pub fn read(data: &Value) -> Result<Routine, Invalid> {
        let bad = Invalid("invalid routine");
        let Some(d) = data.as_object() else {
            return Err(bad);
        };
        let mut keys: Vec<&str> = d.keys().map(String::as_str).collect();
        keys.sort_unstable();
        if keys != ["request", "steps", "target"] {
            return Err(bad);
        }
        let (Some(request), Some(target)) = (d["request"].as_str(), d["target"].as_str()) else {
            return Err(bad);
        };
        let Some(steps) = d["steps"].as_array() else {
            return Err(bad);
        };
        if !valid_goal(request, target) || steps.is_empty() || steps.len() > MAX_STEPS {
            return Err(bad);
        }
        Ok(Routine {
            request: request.into(),
            target: target.into(),
            steps: steps
                .iter()
                .map(|s| Step::read(s, request))
                .collect::<Result<_, _>>()?,
        })
    }
}

/// `_key`: how routine names compare: spaces squashed, case folded.
pub fn key(name: &str) -> String {
    casefold(&text::squash(name))
}

/// The routines a client sent, by key.
pub type Catalog = BTreeMap<String, Routine>;

/// `catalog`: a `routines.set` event's routines, all or nothing.
pub fn catalog(data: &Value) -> Result<Catalog, Invalid> {
    let Some(rows) = data.get("routines").and_then(Value::as_array) else {
        return Err(Invalid("invalid routine list"));
    };
    if rows.len() > MAX_ROUTINES {
        return Err(Invalid("invalid routine list"));
    }
    let mut out = Catalog::new();
    for row in rows {
        let Some(r) = row.as_object() else {
            return Err(Invalid("invalid named routine"));
        };
        let mut keys: Vec<&str> = r.keys().map(String::as_str).collect();
        keys.sort_unstable();
        if keys != ["name", "plan"] {
            return Err(Invalid("invalid named routine"));
        }
        let name = r["name"]
            .as_str()
            .filter(|n| text::len(n) <= 80 && text::is_printable(n) && !key(n).is_empty())
            .ok_or(Invalid("invalid routine name"))?;
        let k = key(name);
        if out.contains_key(&k) {
            return Err(Invalid("duplicate routine name"));
        }
        out.insert(k, Routine::read(&r["plan"])?);
    }
    Ok(out)
}

/// `match`: the routine "run <name>" names, or None. Speech often adds a
/// final period; the exact name wins, and `exact` (the Run button) takes
/// only it.
pub fn matching<'a>(routines: &'a Catalog, text: &str, exact: bool) -> Option<&'a Routine> {
    let k = key(text);
    let (verb, name) = k.split_once(' ').unwrap_or((k.as_str(), ""));
    if verb != "run" {
        return None;
    }
    if exact || routines.contains_key(name) {
        return routines.get(name);
    }
    routines.get(name.strip_suffix('.').unwrap_or(name))
}

/// `handoff`: the hint the model gets when a replay stops part way:
/// how many steps ran, and the next target (untrusted app text).
pub fn handoff(routine: &Routine, completed: usize) -> String {
    let step = &routine.steps[completed];
    let label = if step.label.is_empty() {
        String::new()
    } else {
        format!(
            " Next target (untrusted app text): {} {}.",
            step.role,
            text::repr(&step.label)
        )
    };
    format!(
        "Saved routine: {completed} of {} actions already completed. Check the current screen and \
         finish the original request without repeating successful actions.{label}",
        routine.steps.len()
    )
}

/// `Recording`: the steps of a task as it runs, while it can still be saved.
#[derive(Debug, Clone)]
pub struct Recording {
    pub request: String,
    pub target: String,
    pub steps: Vec<Step>,
    pub eligible: bool,
}

impl Recording {
    pub fn new(request: &str, target: &str) -> Recording {
        Recording {
            request: request.into(),
            target: target.into(),
            steps: vec![],
            eligible: true,
        }
    }

    /// `acknowledge`: a line the gate allowed and the client ran. `hit`: the
    /// element under a coordinate line's point.
    pub fn acknowledge(&mut self, cmd: &Command, hit: Option<Element>) {
        if !self.eligible || !MUTATING.contains(&cmd.verb.as_str()) {
            return;
        }
        if self.steps.len() >= MAX_STEPS
            || cmd.verb == "type"
            || cmd.args.contains_key("dictation_id")
        {
            // Never save part of a task, or typing into unknown focus.
            self.eligible = false;
            return;
        }
        let own = command_element(cmd).cloned();
        let mut action = if own.is_some() {
            cmd.verb
                .strip_prefix("el_")
                .unwrap_or(&cmd.verb)
                .to_string()
        } else {
            "plan".to_string()
        };
        let mut el = own;
        if hit.is_some() {
            el = hit.clone();
        }
        if cmd.verb == "click"
            && cmd.args.get("button").and_then(Value::as_str) == Some("left")
            && cmd.args.get("count").and_then(Value::as_i64) == Some(1)
        {
            el = hit;
            action = "press".into();
        }
        let mut w = None;
        if cmd.verb == "el_type" {
            // A word the user supplied, never the model's typed text.
            let typed = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
            let found = el.as_ref().filter(|e| search_field(e)).and_then(|_| {
                let i = text::split(&self.request)
                    .iter()
                    .position(|x| *x == typed)? as i64
                    + 1;
                word(&self.request, Some(&json!(i))).ok().map(|_| i)
            });
            match found {
                Some(i) => w = Some(i),
                None => {
                    self.eligible = false;
                    return;
                }
            }
        }
        match el {
            Some(e)
                if ACTIONABLE.contains(&role_of(&e))
                    && !name_of(&e).is_empty()
                    && !in_dialog(&e) =>
            {
                self.steps.push(Step {
                    action,
                    role: role_of(&e).to_string(),
                    label: name_of(&e),
                    word: w,
                });
            }
            // Never bare coordinates or key sequences.
            _ => self.steps.push(Step::plan()),
        }
    }

    /// `candidate`: the routine this finished task may be saved as, or None.
    pub fn candidate(&self, status: &str) -> Option<Routine> {
        if status != "done"
            || !self.eligible
            || self.steps.is_empty()
            || !valid_goal(&self.request, &self.target)
        {
            return None;
        }
        if !self
            .steps
            .iter()
            .filter(|s| !s.role.is_empty())
            .all(|s| public_line(&s.label, 200))
        {
            return None;
        }
        Some(Routine {
            request: self.request.clone(),
            target: self.target.clone(),
            steps: self.steps.clone(),
        })
    }
}
