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

//! The safety gate's element checks (Freefall's `safety/gate.py` and
//! `commands.py`): what an accessibility element says about where a line
//! lands.
//!
//! - The floor (`floor`): a target whose own name is a risk word (button
//!   "Delete", an icon button with help "Move to Trash", a link "Buy now"),
//!   or a button in a dialog whose text is risky (OK under "Delete Report
//!   12?") unless the button backs out (Cancel, No), always asks, whatever
//!   the risk score.
//! - Return into a field where it may send (`return_may_send`): every text
//!   input but a search or address field and, in an editor app, a document
//!   or the code editor itself.
//! - The fast path (`fast_allow`): `press #N` on, or one plain line typed
//!   into, an ordinary named text field needs no decider call; a field whose
//!   name could hold credentials, payment or identity details never takes it.
//!
//! Element role and names are untrusted app text: they only ever make the
//! gate ask more, never less, except the fast path's narrow, fail-closed case.

mod tables;

use std::sync::LazyLock;

use fancy_regex::Regex;
use freefall_gate::Rules;
use freefall_gate::rules::{LINE_BREAKS, has_line_break};
use freefall_lines::Command;
use freefall_lines::commands::{element_name, quote};
use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use serde_json::{Map, Value};

use crate::decide::local::{normalize, readings, risky};
use tables::{BACKS_OUT, DIGITS, LETTERS, SCRIPTS, SENSITIVE_FIELD};

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// A regex search; a match the engine gives up on reads as found (asks).
fn found(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(true)
}

/// An element as the gate reads it (a JSON object from the table).
pub type Element = Map<String, Value>;

fn text<'a>(el: &'a Element, key: &str) -> Option<&'a str> {
    el.get(key).and_then(Value::as_str)
}

/// `NAME_KEYS`: where an element's names come from, in order.
const NAME_KEYS: [&str; 5] = ["title", "label", "placeholder", "help", "id"];

/// `element_role`: AXButton -> button.
pub fn element_role(el: &Element) -> String {
    freefall_lines::elements::element_role(el)
}

/// `element_describe`: `button "Send"`; an unnamed element by its nearest
/// named ancestor (`button in "Message actions"`). Names capped at 80.
pub fn element_describe(el: &Element) -> String {
    let name = element_name(&Value::Object(el.clone()));
    let role = element_role(el);
    if !name.is_empty() {
        return format!(
            "{role} {}",
            quote(&name.chars().take(80).collect::<String>())
        );
    }
    match text(el, "ancestor")
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        Some(a) => format!(
            "{role} in {}",
            quote(&a.chars().take(80).collect::<String>())
        ),
        None => role,
    }
}

/// `element_names`: every name the element goes by (an icon button titled
/// "🗑" may have id "delete-button"), or its ancestor when it has none.
pub fn element_names(el: &Element) -> Vec<String> {
    let mut out: Vec<String> = NAME_KEYS
        .iter()
        .filter_map(|k| text(el, k))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(String::from)
        .collect();
    if out.is_empty()
        && let Some(a) = text(el, "ancestor")
            .map(str::trim)
            .filter(|a| !a.is_empty())
    {
        out.push(a.to_string());
    }
    out
}

/// `element_dialog`: the title and text of the dialog around it, or "".
pub fn element_dialog(el: &Element) -> String {
    text(el, "dialog").map(str::trim).unwrap_or("").to_string()
}

/// `ELEMENT_REF_VERBS` the gate meets: the lines that act on `#N`.
const ELEMENT_VERBS: [&str; 4] = ["el_press", "el_type", "el_focus", "el_point"];

/// `command_element`: the element a `#N` line acts on.
pub fn command_element(cmd: &Command) -> Option<&Element> {
    if !ELEMENT_VERBS.contains(&cmd.verb.as_str()) {
        return None;
    }
    cmd.args.get("element").and_then(Value::as_object)
}

/// `SafetyGate._elements`: the line's own element, else the targets the
/// brain planned for it.
pub fn elements_of<'a>(cmd: &'a Command, targets: &'a [Element]) -> Vec<&'a Element> {
    match command_element(cmd) {
        Some(el) => vec![el],
        None => targets.iter().collect(),
    }
}

/// `SafetyGate._describe`: the target for the risk question,
/// `button "OK" in dialog "Delete Report 12? ..."`, or "".
pub fn describe_target(cmd: &Command, targets: &[Element]) -> String {
    let Some(el) = elements_of(cmd, targets).into_iter().next() else {
        return String::new();
    };
    let dialog = element_dialog(el);
    if dialog.is_empty() {
        element_describe(el)
    } else {
        format!(
            "{} in dialog {}",
            element_describe(el),
            quote(&dialog.chars().take(200).collect::<String>())
        )
    }
}

static BACKS_OUT_RE: LazyLock<Regex> = LazyLock::new(|| re(BACKS_OUT));

/// `SafetyGate.floor`: why the line asks whatever its score, or "".
pub fn floor(cmd: &Command, targets: &[Element]) -> String {
    for el in elements_of(cmd, targets) {
        if element_names(el).iter().any(|n| risky(n)) {
            return format!("target is {}", element_describe(el));
        }
        let dialog = element_dialog(el);
        let name = element_name(&Value::Object(el.clone()));
        if !dialog.is_empty() && risky(&dialog) && !found(&BACKS_OUT_RE, &name) {
            return format!(
                "target is {} in dialog {}",
                element_describe(el),
                quote(&dialog.chars().take(80).collect::<String>())
            );
        }
    }
    String::new()
}

/// The table as the line parser takes it: its id and elements by number.
pub fn parser_elements(t: &freefall_lines::elements::ElementTable) -> freefall_lines::Elements {
    freefall_lines::Elements {
        table: Value::String(t.table.clone()),
        items: t
            .elements
            .iter()
            .map(|(n, el)| (*n, Value::Object(el.clone())))
            .collect(),
    }
}

// ── Return into a field ───────────────────────────────────────────────────

const TEXT_INPUT_ROLES: [&str; 7] = [
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "field",
    "combobox",
    "document",
];
const SINGLE_LINE_ROLES: [&str; 5] = [
    "AXTextField",
    "AXSearchField",
    "AXComboBox",
    "field",
    "combobox",
];
const ADDRESS_BAR_IDS: [&str; 2] = ["web_browser_address_and_search_field", "urlbar-input"];
const ADDRESS_BAR_NAMES: [&str; 2] = ["address and search bar", "search or enter address"];
/// Apps where Return in a document or text area starts a new line.
const DOCUMENT_APPS: [&str; 6] = [
    "com.apple.notes",
    "com.apple.textedit",
    "com.apple.iwork.pages",
    "com.microsoft.word",
    "md.obsidian",
    "net.shinyfrog.bear",
];
/// Code editors: only the editor itself, named as one, is exempt.
const CODE_EDITOR_APPS: [&str; 17] = [
    "com.apple.dt.xcode",
    "com.microsoft.vscode",
    "com.todesktop.230313mzl4w4u92",
    "com.jetbrains.intellij",
    "com.jetbrains.intellij.ce",
    "com.jetbrains.pycharm",
    "com.jetbrains.pycharm.ce",
    "com.jetbrains.webstorm",
    "com.jetbrains.goland",
    "com.jetbrains.clion",
    "com.jetbrains.rider",
    "com.jetbrains.rubymine",
    "com.jetbrains.phpstorm",
    "com.jetbrains.datagrip",
    "com.jetbrains.rustrover",
    "com.sublimetext.3",
    "com.sublimetext.4",
];
const MULTILINE_ROLES: [&str; 2] = ["AXTextArea", "document"];
static CODE_EDITOR_AREA: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^(source editor|editor content|editor for)\b"));
static CHAT_LIKE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\b(chat|message|reply|comment|ask|prompt|agent|composer|copilot|assistant|send|question|post|write|input)",
    )
});
static TERMINAL_LIKE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)\b(terminal|console|shell|bash|zsh|fish|powershell|pwsh|cmd|ssh|tty)\b")
});

fn role(el: &Element) -> &str {
    text(el, "role").unwrap_or("")
}

/// `search_or_address_field`: a real search field or a browser's address
/// bar, whose Return searches or loads, never sends.
pub fn search_or_address_field(el: &Element) -> bool {
    let r = role(el);
    if r == "AXSearchField" {
        return true;
    }
    if !SINGLE_LINE_ROLES.contains(&r) {
        return false;
    }
    if let Some(id) = text(el, "id")
        && ADDRESS_BAR_IDS.contains(&id.trim().to_lowercase().as_str())
    {
        return true;
    }
    element_names(el)
        .iter()
        .any(|n| ADDRESS_BAR_NAMES.contains(&n.to_lowercase().as_str()))
}

/// `element_surroundings`: its names and the ancestor, dialog, layer or
/// focus context it sits in.
fn element_surroundings(el: &Element) -> Vec<String> {
    let mut out = element_names(el);
    for k in ["ancestor", "dialog", "layer", "context"] {
        if let Some(v) = text(el, k).map(str::trim).filter(|v| !v.is_empty()) {
            out.push(v.to_string());
        }
    }
    out
}

/// `editor_text_area`: a document or text area where Return starts a new
/// line: any in a document app, only the code editor itself in a code
/// editor, never one that reads like a chat, a prompt or a terminal.
fn editor_text_area(el: &Element, app: Option<&str>) -> bool {
    let app = app.unwrap_or("").to_lowercase();
    let editor = DOCUMENT_APPS.contains(&app.as_str()) || CODE_EDITOR_APPS.contains(&app.as_str());
    if !editor || !MULTILINE_ROLES.contains(&role(el)) {
        return false;
    }
    let around: Vec<String> = element_surroundings(el)
        .iter()
        .map(|n| n.replace('_', " "))
        .collect();
    if around
        .iter()
        .any(|n| found(&CHAT_LIKE, n) || found(&TERMINAL_LIKE, n))
    {
        return false;
    }
    if CODE_EDITOR_APPS.contains(&app.as_str()) {
        return element_names(el)
            .iter()
            .any(|n| found(&CODE_EDITOR_AREA, n));
    }
    true
}

/// `return_may_send`: a text input whose Return can send or submit.
pub fn return_may_send(el: &Element, app: Option<&str>) -> bool {
    TEXT_INPUT_ROLES.contains(&role(el))
        && !search_or_address_field(el)
        && !editor_text_area(el, app)
}

/// `presses_return`: a press or hold of Return, with or without modifiers.
pub fn presses_return(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "press" => cmd
            .args
            .get("keys")
            .and_then(Value::as_array)
            .is_some_and(|k| k.iter().any(|v| v == "return")),
        "hold" => cmd.args.get("key").is_some_and(|k| k == "return"),
        _ => false,
    }
}

/// `leaves_field_at`: where typed text can first move focus out of the
/// field (any control character but a line break), or None.
fn leaves_field_at(text: &str) -> Option<usize> {
    let categories = CodePointMapData::<GeneralCategory>::new();
    text.char_indices()
        .find(|(_, c)| !LINE_BREAKS.contains(c) && categories.get(*c) == GeneralCategory::Control)
        .map(|(i, _)| i)
}

/// `_tab_then_press`: a Tab (or another control character) then a space or
/// a line break, which presses whatever took focus.
pub fn tab_then_press(text: &str) -> bool {
    leaves_field_at(text).is_some_and(|i| {
        let rest = &text[i..];
        rest.contains(' ') || has_line_break(rest)
    })
}

/// `leaves_field_at(text) >= 0`, for the planned focus.
pub fn leaves_field(text: &str) -> bool {
    leaves_field_at(text).is_some()
}

// ── The fast path ─────────────────────────────────────────────────────────

const FAST_INPUT_ROLES: [&str; 2] = ["AXTextField", "AXSearchField"];
static SENSITIVE_RE: LazyLock<Regex> = LazyLock::new(|| re(SENSITIVE_FIELD));

/// `SENSITIVE_FIELD.search(text)`: a password, PIN or other secret named.
pub(crate) fn sensitive(text: &str) -> bool {
    found(&SENSITIVE_RE, text)
}

fn in_ranges<T: Copy>(table: &[(u32, u32, T)], c: char) -> Option<T> {
    let cp = c as u32;
    let i = table.partition_point(|(_, last, _)| *last < cp);
    table
        .get(i)
        .filter(|(first, _, _)| *first <= cp)
        .map(|(_, _, v)| *v)
}

fn is_digit(c: char) -> bool {
    let cp = c as u32;
    let i = DIGITS.partition_point(|(_, last)| *last < cp);
    DIGITS.get(i).is_some_and(|(first, _)| *first <= cp)
}

/// `fast_name_ok`: a field name the fast path understands and that names
/// nothing sensitive. Fails closed: digits, fewer than two letters, letters
/// of a script the word lists do not cover, Latin mixed with Cyrillic, a
/// risk word, or a sensitive stem in any reading.
pub fn fast_name_ok(name: &str) -> bool {
    let n = normalize(name);
    let scripts: Vec<u8> = n.chars().filter_map(|c| in_ranges(LETTERS, c)).collect();
    if scripts.len() < 2 || n.chars().any(is_digit) {
        return false;
    }
    if scripts.contains(&0) {
        return false;
    }
    let code = |name: &str| SCRIPTS.iter().position(|s| *s == name).map(|i| i as u8 + 1);
    if scripts.contains(&code("LATIN").expect("a script"))
        && scripts.contains(&code("CYRILLIC").expect("a script"))
    {
        return false;
    }
    if risky(name) {
        return false;
    }
    !readings(name).iter().any(|r| found(&SENSITIVE_RE, r))
}

/// `plain_line`: one line of plain text, with no control or format character.
pub fn plain_line(text: &str) -> bool {
    let categories = CodePointMapData::<GeneralCategory>::new();
    !has_line_break(text)
        && !text.chars().any(|c| {
            matches!(
                categories.get(c),
                GeneralCategory::Control | GeneralCategory::Format
            )
        })
}

/// `fast_field`: an ordinary named text field the fast path may act on.
pub(crate) fn fast_field(el: &Element) -> bool {
    let r = role(el);
    let subrole = text(el, "subrole").unwrap_or("");
    if !FAST_INPUT_ROLES.contains(&r) || format!("{r} {subrole}").to_lowercase().contains("secure")
    {
        return false;
    }
    if element_name(&Value::Object(el.clone())).is_empty() || !element_dialog(el).is_empty() {
        return false;
    }
    let names = element_names(el);
    !names.is_empty() && names.iter().all(|n| fast_name_ok(n))
}

/// `fast_allow`: why this line needs no decider call (`press #N` on, or one
/// plain line typed into, an ordinary named text field), or None.
pub fn fast_allow(rules: &Rules, cmd: &Command, held: &[String]) -> Option<String> {
    if rules.mode == "off" || !["el_press", "el_type"].contains(&cmd.verb.as_str()) {
        return None;
    }
    if !rules.held_keys(held).is_empty() || rules.mouse_held(held) {
        return None; // a held key turns typing and presses into chords
    }
    if cmd.verb == "el_type"
        && !plain_line(cmd.args.get("text").and_then(Value::as_str).unwrap_or(""))
    {
        return None;
    }
    let el = command_element(cmd)?;
    if !fast_field(el) || !floor(cmd, std::slice::from_ref(el)).is_empty() {
        return None;
    }
    let what = element_describe(el);
    Some(if cmd.verb == "el_press" {
        format!("focuses {what}")
    } else {
        format!("one line into {what}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_names() {
        assert!(fast_name_ok("Search"));
        assert!(fast_name_ok("検索"));
        assert!(!fast_name_ok("Password"));
        assert!(!fast_name_ok("Digit 1"));
        assert!(!fast_name_ok("Αναζήτηση"), "Greek is not a covered script");
        assert!(!fast_name_ok("\u{405}earch"), "Cyrillic Ѕ in a Latin word");
    }
}
