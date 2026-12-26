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

//! Table-first done check, ported from Freefall's `brain/table_proof.py`
//! (without `race` or brain-dict helpers). Pure functions: no clock or I/O.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use fancy_regex::{Regex, RegexBuilder};
use freefall_lines::Command;
use freefall_lines::elements::{ElementTable, LAYERS};
use freefall_pycompat::pattern::{Flags, translate};
use freefall_pycompat::re::{BACKTRACK_LIMIT, PyRe};
use freefall_pycompat::text::strip;
use icu_casemap::CaseMapper;
use serde_json::Value;

use crate::decide::local;
use crate::element_gate::{Element, element_names};

pub const PROOF_P: f64 = 0.95;

pub const PROVABLE_VERBS: &[&str] = &["el_press", "el_type", "el_focus", "type", "press"];
pub const COMMIT_KEYS: &[&str] = &["return", "enter"];
pub const TEXT_ROLES: &[&str] = &[
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "AXSecureTextField",
    "field",
    "combobox",
    "document",
    "password",
    "password text",
    "terminal",
];
pub const LINK_ROLES: &[&str] = &["AXLink", "link"];
const NAME_KEYS: &[&str] = &["title", "label", "placeholder", "id"];
const ROW_KEYS: &[&str] = &["role", "title", "label", "placeholder", "id", "value"];
const WORD_ROW_KEYS: &[&str] = &["title", "label", "placeholder", "value"];
const LOADING_KEYS: &[&str] = &["title", "label", "value", "help"];

const SKIP: &[&str] = &[
    "a", "an", "the", "and", "or", "then", "also", "now", "please", "just", "into", "in", "on",
    "onto", "of", "for", "to", "from", "with", "by", "at", "it", "its", "this", "that", "these",
    "those", "my", "me", "i", "you", "your", "our", "there", "here", "up", "down", "type", "typed",
    "typing", "enter", "entered", "write", "press", "pressed", "hit", "click", "clicked", "tap",
    "choose", "chose", "pick", "select", "selected", "open", "opened", "go", "show", "find",
    "search", "searched", "look", "use", "make", "set", "put", "fill", "change", "button",
    "buttons", "field", "fields", "box", "menu", "item", "items", "link", "tab", "tabs", "option",
    "options", "list", "window", "page", "bar", "text", "label", "entry", "result", "results",
];

const STEP_VERBS: &[&str] = &[
    "type", "enter", "write", "press", "hit", "click", "tap", "choose", "pick", "select", "open",
    "go", "search", "find", "look", "show", "set", "turn", "switch", "toggle", "check", "uncheck",
    "fill", "add", "create", "rename", "move", "change", "make", "put", "use", "sort", "filter",
    "scroll", "zoom", "play", "pause", "mark", "star", "pin", "save", "copy", "paste", "drag",
    "expand", "collapse", "view", "visit", "navigate", "start", "stop", "run", "launch",
];

const ARTICLES: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "my", "your", "our", "its",
];

const KINDS: &[&str] = &[
    "button", "buttons", "field", "fields", "box", "menu", "item", "items", "link", "tab", "tabs",
    "bar", "list", "window", "page",
];

const RISKY: &[&str] = &[
    "send",
    "sent",
    "sends",
    "reply",
    "forward",
    "email",
    "mail",
    "message",
    "post",
    "publish",
    "share",
    "tweet",
    "submit",
    "delete",
    "deleted",
    "remove",
    "erase",
    "trash",
    "empty",
    "clear",
    "wipe",
    "discard",
    "uninstall",
    "reset",
    "format",
    "pay",
    "paid",
    "payment",
    "buy",
    "bought",
    "purchase",
    "order",
    "checkout",
    "transfer",
    "donate",
    "subscribe",
    "unsubscribe",
    "sign",
    "login",
    "log",
    "password",
    "passcode",
    "credential",
    "credentials",
    "card",
    "account",
    "install",
    "accept",
    "approve",
    "allow",
    "confirm",
    "agree",
    "grant",
    "quit",
    "shutdown",
    "restart",
    "close",
    "cancel",
    "envoyer",
    "envoie",
    "envoyez",
    "supprimer",
    "supprime",
    "payer",
    "acheter",
    "commander",
    "partager",
    "publier",
    "répondre",
    "transférer",
    "enviar",
    "envía",
    "envie",
    "eliminar",
    "elimina",
    "borrar",
    "borra",
    "pagar",
    "paga",
    "comprar",
    "compra",
    "pedir",
    "compartir",
    "publicar",
    "responder",
    "apagar",
    "excluir",
    "exclua",
    "responda",
    "inviare",
    "invia",
    "inviate",
    "eliminare",
    "cancellare",
    "cancella",
    "pagare",
    "comprare",
    "ordinare",
    "condividere",
    "pubblicare",
    "rispondere",
    "senden",
    "sende",
    "sendet",
    "löschen",
    "lösche",
    "bezahlen",
    "bezahle",
    "zahlen",
    "kaufen",
    "kaufe",
    "bestellen",
    "bestelle",
    "teilen",
    "veröffentlichen",
    "antworten",
];

fn loading_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        PyRe::new(
            r"\b(loading|thinking|working|generating|searching|please wait|stop generating|in progress|chargement|cargando|carregando|caricamento|wird geladen)\b",
            Flags {
                ignore_case: true,
                ..Flags::default()
            },
        )
    })
}

fn word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        let p = translate(r"\w+", Flags::default());
        RegexBuilder::new(&p)
            .backtrack_limit(BACKTRACK_LIMIT)
            .build()
            .expect("valid word pattern")
    })
}

fn casefold(text: &str) -> String {
    CaseMapper::new().fold_string(text).into_owned()
}

/// Python `words(text)`: `\w+` tokens on `text.casefold()`.
pub fn words(text: &str) -> Vec<String> {
    let folded = casefold(text);
    word_re()
        .find_iter(&folded)
        .filter_map(|m| m.ok().map(|m| m.as_str().to_string()))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    pub seq: i64,
    pub width: i64,
    pub height: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ran {
    pub turn: u32,
    pub verb: String,
    pub ok: bool,
    pub asked: bool,
    pub element: Option<Element>,
    pub text: String,
    pub keys: Vec<String>,
    pub table: Option<ElementTable>,
}

#[derive(Clone, Debug, Default)]
pub struct Record {
    pub lines: Vec<Ran>,
    pub task: Option<String>,
    pub changed: bool,
    pub decider_failed: bool,
}

impl Record {
    pub fn same_task(&self, task: &str) -> bool {
        !self.changed && self.task.as_deref().is_none_or(|t| t == task)
    }

    pub fn note(
        &mut self,
        turn: u32,
        cmd: &Command,
        asked: bool,
        error: Option<&str>,
        table: Option<ElementTable>,
        task: &str,
    ) {
        if let Some(last) = self.lines.last()
            && turn < last.turn
        {
            self.lines.clear();
            self.task = None;
            self.changed = false;
        }
        if let Some(prev) = &self.task
            && prev != task
        {
            self.changed = true;
        }
        self.task = Some(task.to_string());
        let element = cmd.args.get("element").and_then(Value::as_object).cloned();
        let text = cmd
            .args
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let keys = cmd
            .args
            .get("keys")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|k| k.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        self.lines.push(Ran {
            turn,
            verb: cmd.verb.clone(),
            ok: error.is_none(),
            asked,
            element,
            text,
            keys,
            table,
        });
    }
}

/// Every line the brain wrote down ran (`"... (ok)"`).
pub fn all_ran(confirmed: &[String]) -> bool {
    confirmed
        .iter()
        .all(|c| c.rsplit(" (").next().unwrap_or(c).starts_with("ok"))
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum SigVal {
    Null,
    Bool(bool),
    Str(String),
    Other(String),
}

fn sig_val(v: Option<&Value>) -> SigVal {
    match v {
        None | Some(Value::Null) => SigVal::Null,
        Some(Value::Bool(b)) => SigVal::Bool(*b),
        Some(Value::String(s)) => SigVal::Str(s.clone()),
        Some(other) => SigVal::Other(other.to_string()),
    }
}

fn row_sig(el: &Element) -> Vec<SigVal> {
    ROW_KEYS.iter().map(|k| sig_val(el.get(*k))).collect()
}

fn name_sig(el: &Element) -> Vec<SigVal> {
    let mut out = Vec::with_capacity(NAME_KEYS.len() + 1);
    out.push(sig_val(el.get("role")));
    for k in NAME_KEYS {
        out.push(sig_val(el.get(*k)));
    }
    out
}

fn row_words(el: &Element) -> HashSet<String> {
    let mut out = HashSet::new();
    for k in WORD_ROW_KEYS {
        if let Some(s) = el.get(*k).and_then(Value::as_str) {
            out.extend(words(s));
        }
    }
    out
}

fn phrase_in(name_words: &[String], task_words: &[String]) -> bool {
    let n = name_words.len();
    n > 0 && task_words.windows(n).any(|w| w == name_words)
}

fn full(t: Option<&ElementTable>, width: i64, height: i64) -> bool {
    t.is_some_and(|tbl| !tbl.truncated && tbl.fits(width, height))
}

fn py_str_or_empty(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::Bool(false)) => String::new(),
        Some(Value::Bool(true)) => "True".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => String::new(),
        Some(other) => other.to_string(),
    }
}

fn py_truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(m)) => !m.is_empty(),
    }
}

/// The task's words before its first step, and its `(verb, own_words)` steps.
pub fn steps(tw: &[String]) -> (Vec<String>, Vec<(String, Vec<String>)>) {
    let mut head: Vec<String> = Vec::new();
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (i, w) in tw.iter().enumerate() {
        let named = (i > 0 && ARTICLES.contains(&tw[i - 1].as_str()))
            || (i + 1 < tw.len() && KINDS.contains(&tw[i + 1].as_str()));
        if STEP_VERBS.contains(&w.as_str()) && !named {
            out.push((w.clone(), Vec::new()));
        } else if !SKIP.contains(&w.as_str()) || (STEP_VERBS.contains(&w.as_str()) && named) {
            match out.last_mut() {
                Some((_, own)) => own.push(w.clone()),
                None => head.push(w.clone()),
            }
        }
    }
    (head, out)
}

/// Whether a press of `acting_turn` came after typing that no press had
/// followed yet.
pub fn submits_typing(lines: &[Ran], acting_turn: u32) -> bool {
    let mut typed = false;
    for r in lines {
        if matches!(r.verb.as_str(), "el_type" | "type") {
            typed = true;
        } else if matches!(r.verb.as_str(), "el_press" | "press") {
            if typed && r.turn == acting_turn {
                return true;
            }
            if r.verb == "el_press" || r.keys.iter().all(|k| COMMIT_KEYS.contains(&k.as_str())) {
                typed = false;
            }
        }
    }
    false
}

/// A task about sending, deleting, paying, signing in, and the like.
pub fn risky_task(task: &str) -> bool {
    words(task).iter().any(|w| RISKY.contains(&w.as_str()))
        || local::risky(task)
        || local::risk_level(task, 5) > 0.0
}

/// `None` when the table proves `task` complete; else the refusal reason.
#[allow(clippy::too_many_arguments)]
pub fn prove(
    task: &str,
    lines: &[Ran],
    turn: u32,
    after: Option<&ElementTable>,
    frame: Option<FrameInfo>,
    clean: bool,
    same_task: bool,
    decider_ok: bool,
) -> Option<String> {
    let tw = words(task);
    let mut seen_content = BTreeSet::new();
    let content: Vec<String> = tw
        .iter()
        .filter(|w| !SKIP.contains(&w.as_str()) && seen_content.insert((*w).clone()))
        .cloned()
        .collect();
    if content.is_empty() {
        return Some("the task has no word a table can show".to_string());
    }
    if risky_task(task) {
        return Some("the task sends, deletes, pays or signs in".to_string());
    }
    if !clean {
        return Some("a line of this task was refused, denied or skipped".to_string());
    }
    if !same_task {
        return Some("the task text changed during the run".to_string());
    }
    if !decider_ok {
        return Some("the decision model failed in this run".to_string());
    }
    let acting_turn = turn.checked_sub(1);
    let acting: Vec<&Ran> = match acting_turn {
        Some(at) => lines.iter().filter(|r| r.turn == at).collect(),
        None => Vec::new(),
    };
    if acting.is_empty() {
        return Some("no line ran in the last turn".to_string());
    }
    if lines.iter().any(|r| r.asked) {
        return Some("a line of this task was asked about".to_string());
    }
    if !acting.iter().all(|r| r.ok) {
        return Some("a line of the last turn failed".to_string());
    }
    for r in &acting {
        let v = r.verb.as_str();
        if !PROVABLE_VERBS.contains(&v)
            || (v == "press" && !r.keys.iter().all(|k| COMMIT_KEYS.contains(&k.as_str())))
        {
            return Some(format!("the last turn ran a {v} line"));
        }
        if matches!(v, "el_press" | "el_type" | "el_focus") && r.element.is_none() {
            return Some("an element line without its row".to_string());
        }
    }
    let last = acting.last().unwrap();
    if last.verb == "press" {
        return Some("the last line was Return: the page may still load".to_string());
    }
    if last.verb != "el_press" {
        return Some("the last turn ended on typing".to_string());
    }
    if let Some(el) = &last.element
        && let Some(role) = el.get("role").and_then(Value::as_str)
        && LINK_ROLES.contains(&role)
    {
        return Some("the last line pressed a link: the page may still load".to_string());
    }
    let before = acting[0].table.as_ref();
    let (Some(fr), Some(after_tbl)) = (frame, after) else {
        return Some("no full table for the judged frame".to_string());
    };
    if !full(Some(after_tbl), fr.width, fr.height) {
        return Some("no full table for the judged frame".to_string());
    }
    if after_tbl.frame_seq < fr.seq {
        return Some("the table is older than the frame".to_string());
    }
    if !full(before, after_tbl.width, after_tbl.height)
        || acting.iter().any(|r| r.table.as_ref() != before)
    {
        return Some("no full table for the last turn".to_string());
    }
    let before_tbl = before.unwrap();
    if after_tbl.table == before_tbl.table && after_tbl.frame_seq == before_tbl.frame_seq {
        return Some("the table was not read again after the last turn".to_string());
    }
    let rows_after: Vec<&Element> = after_tbl.elements.iter().map(|(_, el)| el).collect();
    let rows_before: Vec<&Element> = before_tbl.elements.iter().map(|(_, el)| el).collect();
    for el in &rows_after {
        if let Some(layer) = el.get("layer").and_then(Value::as_str)
            && LAYERS.contains(&layer)
        {
            return Some("a menu, sheet or dialog is open".to_string());
        }
        if py_truthy(el.get("dialog")) {
            return Some("a menu, sheet or dialog is open".to_string());
        }
        if LOADING_KEYS
            .iter()
            .any(|k| loading_re().is_search(&py_str_or_empty(el.get(*k))))
        {
            return Some("a row says the app is still loading or working".to_string());
        }
    }
    let mut names_after: HashMap<Vec<SigVal>, usize> = HashMap::new();
    for el in &rows_after {
        *names_after.entry(name_sig(el)).or_insert(0) += 1;
    }
    let kept = rows_before
        .iter()
        .filter(|el| names_after.get(&name_sig(el)).copied().unwrap_or(0) > 0)
        .count();
    if kept * 2 < rows_before.len() {
        return Some("the window's controls changed".to_string());
    }
    let acted_sigs: HashSet<Vec<SigVal>> = lines
        .iter()
        .filter_map(|r| r.element.as_ref().map(name_sig))
        .collect();
    for r in lines {
        let needle_raw = strip(&r.text);
        if r.verb == "el_type"
            && let Some(el) = &r.element
            && !needle_raw.is_empty()
        {
            let sig = name_sig(el);
            let same: Vec<&&Element> = rows_after.iter().filter(|a| name_sig(a) == sig).collect();
            let needle = casefold(needle_raw);
            if !same.is_empty()
                && !same
                    .iter()
                    .any(|a| casefold(&py_str_or_empty(a.get("value"))).contains(&needle))
            {
                return Some("a typed field does not hold the typed text".to_string());
            }
        }
    }
    for el in rows_before.iter().chain(rows_after.iter()) {
        for name in element_names(el) {
            let nw = words(&name);
            if phrase_in(&nw, &tw) && !acted_sigs.contains(&name_sig(el)) {
                return Some(format!(
                    "the task names a control this task did not use ({} words)",
                    nw.len()
                ));
            }
        }
    }
    let mut covered: HashSet<String> = HashSet::new();
    for r in lines {
        covered.extend(words(&r.text));
        covered.extend(r.keys.iter().map(|k| casefold(k)));
        if let Some(el) = &r.element {
            for name in element_names(el) {
                covered.extend(words(&name));
            }
        }
    }
    for (verb, own) in steps(&tw).1 {
        if own.is_empty() {
            return Some(format!("the step \"{verb}\" names nothing to check"));
        }
        if !own.iter().all(|w| covered.contains(w)) {
            return Some(format!(
                "the step \"{verb}\" names something this task did not act on"
            ));
        }
    }
    let mut old: HashMap<Vec<SigVal>, usize> = HashMap::new();
    for el in &rows_before {
        *old.entry(row_sig(el)).or_insert(0) += 1;
    }
    let mut shown: HashSet<String> = HashSet::new();
    for el in &rows_after {
        let s = row_sig(el);
        if let Some(count) = old.get_mut(&s)
            && *count > 0
        {
            *count -= 1;
            continue;
        }
        if el
            .get("role")
            .and_then(Value::as_str)
            .is_some_and(|r| TEXT_ROLES.contains(&r))
            || acted_sigs.contains(&name_sig(el))
        {
            continue;
        }
        shown.extend(row_words(el));
    }
    let missing = content
        .iter()
        .filter(|w| !covered.contains(*w) && !shown.contains(*w))
        .count();
    if missing > 0 {
        return Some(format!("{missing} task word(s) not on screen"));
    }
    if !content.iter().any(|w| shown.contains(w)) {
        return Some("no new or changed row shows the task's words".to_string());
    }
    if let Some(at) = acting_turn
        && submits_typing(lines, at)
    {
        return Some("a press after typing may load a page".to_string());
    }
    None
}
