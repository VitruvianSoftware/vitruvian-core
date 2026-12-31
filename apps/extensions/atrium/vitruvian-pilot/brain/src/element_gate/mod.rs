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
//! - The floor (`floor` / `floor_with_under`): a target whose own name is a
//!   risk word, or a button in a dialog whose text is risky unless it backs
//!   out (Cancel, No), always asks, whatever the risk score.
//! - Always ask (`always_ask` / `always_ask_target`): credentials, signatures
//!   and payments ask even with confirmations off, including weak names
//!   judged with the other elements on screen (and offscreen), charge dialogs
//!   under generic confirm buttons, and drawing in a signature task.
//! - Bin floor (`empties_bin_target`): emptying a trash or bin always asks.
//! - Return into a field where it may send (`return_may_send`), typed line
//!   breaks in editors or single-line address/search bars (`submits_one_line`,
//!   `editor_text_area`), leaving a field with Tab/Escape or line breaks
//!   (`goes_on_after_leaving`, `breaks_then_goes_on`).
//! - Delete selection (`to_focused`, `fields_only`, `edits_in_place`) and
//!   paste (`pastes`).
//! - The fast path (`fast_allow`): `press #N` on, or one plain line typed
//!   into, an ordinary named text field needs no decider call.

mod tables;

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use fancy_regex::Regex;
use freefall_gate::Rules;
use freefall_gate::rules::{
    CHECK_VERBS, FOCUS_KEYS, LINE_BREAKS, MODIFIER_KEYS, TEXT_VERBS, has_line_break, return_chord,
};
use freefall_lines::Command;
use freefall_lines::commands::{element_name, quote};
use freefall_lines::elements::{
    LAYERS, MAX_ELEMENTS, SECURE_ROLES as TABLE_SECURE_ROLES, TEXT_KEYS, clean_text,
};
use icu_casemap::CaseMapper;
use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use serde_json::{Map, Value};

use crate::decide::local::{
    empties_bin, empty_label, names_bin, normalize, readings, risky, strip_marks,
};
use tables::{
    BACKS_OUT, CHARGE_AMOUNT_RX, CHARGE_WEAK, CHARGED, CLOSE_TAB_TASK, CREDENTIAL_NAMES,
    DIALOG_PASSES, DIALOG_SETTINGS, DIGITS, FREE_TEXT, GENERIC_JOIN, GENERIC_WORD, LETTERS,
    NAV_NOUNS, NOT_ALWAYS, NOT_CHARGE, PAYMENT_NAMES, PIN, PRESS_ONLY, PRICE, RECURRING_PRICE,
    REFUND, SCRIPT_SCHEME, SCRIPTS, SENSITIVE_FIELD, SIGNATURE_NAMES, WEAK, WHOLE_PAYMENT,
};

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
pub const NAME_KEYS: [&str; 5] = ["title", "label", "placeholder", "help", "id"];

/// Marker on a target taken from the client's fresh focus report (`ax_focus`).
pub const REPORTED_FOCUS: &str = "reported_focus";
/// Fast-path refusal error returned by the client when AX focus failed.
pub const AX_FOCUS_FAILED: &str = "ax_focus_failed";
/// Refusal error returned by the client when typing into a password field unconfirmed.
pub const SECURE_FIELD: &str = "secure_field";
/// Reason for typed text containing a line break.
pub const MULTILINE_REASON: &str = "multiline text presses Return";
/// Reason when typed text moves focus with Tab/Escape and continues typing.
pub const TAB_UNREAD: &str =
    "the text moves focus with Tab or Escape and goes on typing into a field the gate cannot name";
/// Reason when typed text presses Enter in a single-line or unknown field and continues typing.
pub const BREAK_UNREAD: &str = "the text presses Enter in a single-line or unknown field and goes on typing into a field the gate cannot name";
/// Safari's name for its address bar as the Mac client's focus report gives it.
pub const SAFARI_BAR_NAME: &str = "smart search field";
/// Browsers where `press cmd+w` alone may skip the close rule if the task asks.
pub const CLOSE_TAB_BROWSERS: [&str; 6] = [
    "com.apple.safari",
    "com.google.chrome",
    "com.microsoft.edgemac",
    "org.mozilla.firefox",
    "company.thebrowser.browser",
    "com.brave.browser",
];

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
/// `button "OK" in dialog "Delete Report 12? ..."`, or `under`.
pub fn describe_target_with_under(cmd: &Command, under: &str, targets: &[Element]) -> String {
    let Some(el) = elements_of(cmd, targets).into_iter().next() else {
        return under.to_string();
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

/// `SafetyGate._describe` without an `under` string.
pub fn describe_target(cmd: &Command, targets: &[Element]) -> String {
    describe_target_with_under(cmd, "", targets)
}

static BACKS_OUT_RE: LazyLock<Regex> = LazyLock::new(|| re(BACKS_OUT));
static DESCRIBED_RE: LazyLock<Regex> = LazyLock::new(|| re(r#"\A(\S+) "(.*)"\z"#));

pub(crate) fn backs_out(text: &str) -> bool {
    found(&BACKS_OUT_RE, text)
}

/// `_described`: `button "Pay now"` as an element with `role` and `title`.
pub fn described(under: &str) -> Option<Element> {
    let caps = DESCRIBED_RE.captures(under.trim()).ok().flatten()?;
    let mut el = Element::new();
    el.insert("role".into(), Value::String(caps.get(1)?.as_str().into()));
    el.insert("title".into(), Value::String(caps.get(2)?.as_str().into()));
    Some(el)
}

/// `SafetyGate.floor`: why the line asks whatever its score, or "".
pub fn floor_with_under(cmd: &Command, under: &str, targets: &[Element]) -> String {
    if !under.is_empty() && risky(under) {
        return format!("target is {under}");
    }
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

/// `SafetyGate.floor` without an `under` string.
pub fn floor(cmd: &Command, targets: &[Element]) -> String {
    floor_with_under(cmd, "", targets)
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

/// Parse `raw.offscreen` from an `ax.elements` wire event, matching Python's
/// `elements.py::_element` (keeping elements whose centre lies in `frame`,
/// tagging `"offscreen": true`, capped at `MAX_ELEMENTS`). None when the list
/// is malformed, which refuses the whole event.
pub fn parse_offscreen(raw: &freefall_protocol::brain::AxElements) -> Option<Vec<Element>> {
    let Some(hidden) = &raw.offscreen else {
        return Some(Vec::new());
    };
    if hidden.len() > freefall_lines::elements::MAX_WIRE_ELEMENTS {
        return None;
    }
    let (w, h) = (i64::from(raw.frame[0]), i64::from(raw.frame[1]));
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut out = Vec::new();
    for e in hidden {
        let role = clean_text(Some(&Value::String(e.role.clone())))?;
        let (x, y, ew, eh) = (e.x, e.y, e.w, e.h);
        if [x, y, ew, eh].iter().any(|v| i32::try_from(*v).is_err()) {
            return None;
        }
        let (cx, cy) = (x + ew.div_euclid(2), y + eh.div_euclid(2));
        if ew <= 0 || eh <= 0 || !((0..w).contains(&cx) && (0..h).contains(&cy)) {
            continue;
        }
        let mut el = Element::new();
        el.insert(
            "role".into(),
            Value::String(role.chars().take(64).collect()),
        );
        for (k, v) in [("x", x), ("y", y), ("w", ew), ("h", eh)] {
            el.insert(k.into(), Value::from(v));
        }
        if !TABLE_SECURE_ROLES.contains(&role.as_str()) {
            let fields: [(&str, Option<&str>); 8] = [
                ("title", e.title.as_deref()),
                ("label", e.label.as_deref()),
                ("placeholder", e.placeholder.as_deref()),
                ("id", e.id.as_deref()),
                ("value", e.value.as_deref()),
                ("help", e.help.as_deref()),
                ("ancestor", e.ancestor.as_deref()),
                ("dialog", e.dialog.as_deref()),
            ];
            for k in TEXT_KEYS {
                if let Some((_, Some(s))) = fields.iter().find(|(fk, _)| fk == k)
                    && let Some(v) = clean_text(Some(&Value::String((*s).into())))
                {
                    el.insert((*k).into(), Value::String(v));
                }
            }
        }
        if e.enabled == Some(false) {
            el.insert("enabled".into(), Value::Bool(false));
        }
        if let Some(layer) = e.layer.as_deref()
            && LAYERS.contains(&layer)
        {
            el.insert("layer".into(), Value::String(layer.into()));
        }
        el.insert("offscreen".into(), Value::Bool(true));
        out.push(el);
        if out.len() >= MAX_ELEMENTS {
            break;
        }
    }
    Some(out)
}

pub const MAX_APP_NAME: usize = 80;
const COVERED_NOTE: &str = " (behind another window: press it by number, a click there misses)";

/// Validates `raw.covered` against wire limits before mutating the store.
pub fn valid_covered(raw: &freefall_protocol::brain::AxElements) -> bool {
    raw.covered
        .as_ref()
        .is_none_or(|c| c.len() <= freefall_lines::elements::MAX_WIRE_ELEMENTS)
}

/// Applies `covered` flags and extracts the sanitized `app` name from a raw
/// `ax.elements` wire event (`elements.py::parse_table`), without modifying the
/// vendored `freefall_lines` crate.
pub fn apply_elements_meta(
    table: &mut freefall_lines::elements::ElementTable,
    raw: &freefall_protocol::brain::AxElements,
) -> Option<String> {
    if let Some(covered) = &raw.covered {
        let mut set: HashSet<i64> = HashSet::with_capacity(covered.len());
        for &n in covered {
            set.insert(i64::from(n));
        }
        for (n, el) in &mut table.elements {
            if set.contains(n) {
                el.insert("covered".into(), Value::Bool(true));
            }
        }
    }
    raw.app
        .as_deref()
        .and_then(|s| clean_text(Some(&Value::String(s.replace('"', "'")))))
        .map(|s| freefall_pycompat::text::prefix(&s, MAX_APP_NAME).to_string())
        .filter(|s| !s.is_empty())
}

/// Prompt lines for `table`, adding the `covered` warning before `@cx,cy`.
pub fn table_lines(
    table: &freefall_lines::elements::ElementTable,
    space: &str,
    limit: usize,
) -> Vec<String> {
    table
        .lines(space, limit)
        .into_iter()
        .zip(table.elements.iter().take(limit))
        .map(|(line, (_, el))| {
            if el.get("covered").and_then(Value::as_bool) == Some(true)
                && let Some((prefix, coords)) = line.rsplit_once(" @")
            {
                format!("{prefix}{COVERED_NOTE} @{coords}")
            } else {
                line
            }
        })
        .collect()
}

// ── Return into a field & line breaks ─────────────────────────────────────

const TEXT_INPUT_ROLES: [&str; 7] = [
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "field",
    "combobox",
    "document",
];
pub const TERMINAL_ROLES: [&str; 1] = ["terminal"];
const TERMINAL_APPS: [&str; 9] = [
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "dev.warp.warp-stable",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "io.alacritty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    "com.mitchellh.ghostty",
];
const SHELL_LINE_APPS: [&str; 39] = [
    // Terminal apps
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "dev.warp.warp-stable",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "io.alacritty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    "com.mitchellh.ghostty",
    // Editors and IDEs with a built-in terminal
    "com.microsoft.vscode",
    "com.microsoft.vscodeinsiders",
    "com.vscodium",
    "com.todesktop.230313mzl4w4u92",
    "com.exafunction.windsurf",
    "dev.zed.zed",
    "com.panic.nova",
    "com.jetbrains.intellij",
    "com.jetbrains.intellij.ce",
    "com.jetbrains.pycharm",
    "com.jetbrains.pycharm.ce",
    "com.jetbrains.webstorm",
    "com.jetbrains.goland",
    "com.jetbrains.clion",
    "com.jetbrains.rider",
    "com.jetbrains.phpstorm",
    "com.jetbrains.rubymine",
    "com.jetbrains.datagrip",
    "com.google.android.studio",
    "org.gnu.emacs",
    "org.vim.macvim",
    // Remote desktop, screen sharing and virtual machines
    "com.apple.screensharing",
    "com.microsoft.rdc.macos",
    "com.microsoft.rdc.mac",
    "com.realvnc.vncviewer",
    "com.teamviewer.teamviewer",
    "com.philandro.anydesk",
    "com.p5sys.jump.mac.viewer",
    "tv.parsec.www",
    "com.parallels.desktop.console",
];
const SHELL_LINE_VM_APPS: [&str; 2] = ["com.vmware.fusion", "com.utmapp.utm"];
const NO_LINE_ROLES: [&str; 26] = [
    "list",
    "outline",
    "table",
    "tree",
    "browser",
    "row",
    "outlinerow",
    "cell",
    "listitem",
    "list item",
    "treeitem",
    "tree item",
    "menu",
    "menubar",
    "menubaritem",
    "menuitem",
    "menu item",
    "button",
    "push button",
    "pushbutton",
    "checkbox",
    "check box",
    "radiobutton",
    "radio button",
    "popupbutton",
    "tab",
];
const NO_LINE_ROLES_EXTRA: [&str; 3] = ["tabgroup", "page tab", "page tab list"];
const NO_LINE_LINK: &str = "link";
const TEXT_FIELD_ROLES: [&str; 8] = [
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "AXSecureTextField",
    "field",
    "combobox",
    "password",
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
static SCRIPT_SCHEME_RE: LazyLock<Regex> = LazyLock::new(|| re(SCRIPT_SCHEME));
static CLOSE_TAB_TASK_RE: LazyLock<Regex> = LazyLock::new(|| re(CLOSE_TAB_TASK));

fn role(el: &Element) -> &str {
    text(el, "role").unwrap_or("")
}

pub fn is_multiline_role(el: &Element) -> bool {
    MULTILINE_ROLES.contains(&role(el))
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

/// `_safari_bar`: Safari's address bar by the name its focus report gives.
pub fn safari_bar(el: &Element) -> bool {
    SINGLE_LINE_ROLES.contains(&role(el))
        && element_names(el)
            .iter()
            .any(|n| n.to_lowercase() == SAFARI_BAR_NAME)
}

/// `submits_one_line`: one plain line and then a single Return (not a
/// `javascript:`, `data:`, `file:` or `vbscript:` address).
pub fn submits_one_line(text: &str) -> bool {
    let body = ["\r\n", "\n", "\r"]
        .iter()
        .find_map(|end| text.strip_suffix(end));
    let Some(body) = body else {
        return false;
    };
    if body.trim().is_empty() || !plain_line(body) {
        return false;
    }
    let categories = CodePointMapData::<GeneralCategory>::new();
    let visible: String = body
        .chars()
        .filter(|c| categories.get(*c) != GeneralCategory::Format)
        .collect();
    !found(&SCRIPT_SCHEME_RE, &visible)
}

/// `CLOSE_TAB_TASK.fullmatch(task)`.
pub fn close_tab_task_matches(task: &str) -> bool {
    found(&CLOSE_TAB_TASK_RE, task)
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
pub fn editor_text_area(el: &Element, app: Option<&str>) -> bool {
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

/// `may_run_shell_line`: Return with unknown focus may run a shell line in `app`.
pub fn may_run_shell_line(app: Option<&str>) -> bool {
    let Some(app) = app.filter(|a| !a.is_empty()) else {
        return true;
    };
    let folded = CaseMapper::new().fold_string(app).into_owned();
    SHELL_LINE_APPS.contains(&folded.as_str()) || SHELL_LINE_VM_APPS.contains(&folded.as_str())
}

/// `terminal_view`: terminal role, or text input in a terminal app or surroundings.
pub fn terminal_view(el: &Element, app: Option<&str>) -> bool {
    let r = role(el);
    if TERMINAL_ROLES.contains(&r) {
        return true;
    }
    if !TEXT_INPUT_ROLES.contains(&r) && !MULTILINE_ROLES.contains(&r) {
        return false;
    }
    if app.is_some_and(|a| TERMINAL_APPS.contains(&a.to_lowercase().as_str())) {
        return true;
    }
    element_surroundings(el)
        .iter()
        .any(|n| found(&TERMINAL_LIKE, &n.replace('_', " ")))
}

/// `runs_line`: whether Return at `el` may run a line the gate did not see typed.
pub fn runs_line(el: &Element, app: Option<&str>) -> bool {
    if terminal_view(el, app) {
        return true;
    }
    let r = role(el);
    if SINGLE_LINE_ROLES.contains(&r) {
        return false;
    }
    let low = r.to_lowercase().replace('_', " ");
    let bare = low.strip_prefix("ax").unwrap_or(&low);
    !NO_LINE_ROLES.contains(&bare) && !NO_LINE_ROLES_EXTRA.contains(&bare) && bare != NO_LINE_LINK
}

/// `return_may_send`: a text input whose Return can send or submit.
pub fn return_may_send(el: &Element, app: Option<&str>) -> bool {
    TEXT_INPUT_ROLES.contains(&role(el))
        && !search_or_address_field(el)
        && !editor_text_area(el, app)
}

/// `presses_return`: a press or hold of Return, or of a RETURN_CHORDS chord
/// (also with Control already held).
pub fn presses_return(cmd: &Command, held: &[String]) -> bool {
    let mut keys: Vec<&str> = match cmd.verb.as_str() {
        "press" => cmd
            .args
            .get("keys")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect(),
        "hold" => cmd
            .args
            .get("key")
            .and_then(Value::as_str)
            .into_iter()
            .collect(),
        _ => return false,
    };
    keys.extend(held.iter().map(String::as_str));
    return_chord(keys)
}

/// `fires_at_point`: pixel click/double, drag, or mouse release.
pub fn fires_at_point(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "click" | "double" => cmd.args.contains_key("x"),
        "drag" => true,
        "release" => cmd.args.get("key").and_then(Value::as_str) == Some("mouse"),
        _ => false,
    }
}

/// rightcmd -> cmd.
fn unside(k: &str) -> &str {
    match k.strip_prefix("right") {
        Some(rest) if k != "right" => rest,
        _ => k,
    }
}

/// `pastes`: Cmd+V or Control+V (including Paste and Match Style).
pub fn pastes(keys: &BTreeSet<String>) -> bool {
    let mut has_v = false;
    let mut has_mod = false;
    for k in keys {
        match unside(k) {
            "v" => has_v = true,
            "cmd" | "control" => has_mod = true,
            _ => {}
        }
    }
    has_v && has_mod
}

/// `BUTTON_ROLES`: push buttons pressed by Space or Return.
const BUTTON_ROLES: [&str; 5] = [
    "axbutton",
    "button",
    "push button",
    "pushbutton",
    "push_button",
];

/// `focused_button`: why a Space, Return or typed space asks when the client
/// reports a button has focus, or "".
pub fn focused_button(els: &[&Element]) -> String {
    for el in els {
        let r = role(el).trim().to_lowercase();
        if BUTTON_ROLES.contains(&r.as_str()) {
            return format!(
                "the focused element is {}, where a space or Return presses it",
                element_describe(el)
            );
        }
    }
    String::new()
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

/// `_goes_on_after_leaving`: control char (Tab/Escape/backtab) followed by
/// more typed text or line breaks.
pub fn goes_on_after_leaving(text: &str) -> bool {
    let Some(i) = leaves_field_at(text) else {
        return false;
    };
    let categories = CodePointMapData::<GeneralCategory>::new();
    let ch = text[i..].chars().next().unwrap();
    text[i + ch.len_utf8()..]
        .chars()
        .any(|c| LINE_BREAKS.contains(&c) || categories.get(c) != GeneralCategory::Control)
}

/// `_breaks_then_goes_on`: a line break followed by more than line breaks.
pub fn breaks_then_goes_on(text: &str) -> bool {
    for (i, c) in text.char_indices() {
        if LINE_BREAKS.contains(&c) {
            return text[i + c.len_utf8()..]
                .chars()
                .any(|ch| !LINE_BREAKS.contains(&ch));
        }
    }
    false
}

/// `lands_blind`: a line that lands on something the brain names from the screen.
pub fn lands_blind(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "click" | "double" | "drag" => true,
        "hold" | "release" => matches!(
            cmd.args.get("key").and_then(Value::as_str),
            Some("mouse" | "all")
        ),
        v if TEXT_VERBS.contains(&v) => command_element(cmd).is_none(),
        _ => {
            let g = crate::safety::gate_command(cmd);
            crate::safety::presses_focus(&g) && command_element(cmd).is_none()
        }
    }
}

// ── Password fields, Delete selection & edit keys ─────────────────────────

const SECURE_ROLE_TOKENS: [&str; 2] = ["secure", "password"];
const LABEL_ROLES: [&str; 3] = ["statictext", "text", "heading"];
const EDIT_KEYS: [&str; 6] = ["delete", "forwarddelete", "left", "right", "home", "end"];

/// `secure_field`: a password field, on any platform.
pub fn secure_field(el: &Element) -> bool {
    let both = format!(
        "{} {}",
        text(el, "role").unwrap_or(""),
        text(el, "subrole").unwrap_or("")
    )
    .to_lowercase();
    SECURE_ROLE_TOKENS.iter().any(|k| both.contains(k))
        || el.get("secure").and_then(Value::as_bool) == Some(true)
}

/// `text_field`: a field that takes typed text (a password field included).
pub fn text_field(el: &Element) -> bool {
    TEXT_FIELD_ROLES.contains(&role(el)) || secure_field(el)
}

/// `text_input`: a text input on any client, a password field included.
pub fn text_input(el: &Element) -> bool {
    text_field(el) || TEXT_INPUT_ROLES.contains(&role(el))
}

/// `fields_only`: the screen's text inputs when nothing else on it could have
/// focus (only fields, labels and headings), else empty.
pub fn fields_only<'a>(screen: &'a [&'a Element]) -> Vec<&'a Element> {
    let mut fields = Vec::new();
    for e in screen {
        if text_input(e) {
            fields.push(*e);
        } else if !LABEL_ROLES.contains(&element_role(e).as_str()) {
            return Vec::new();
        }
    }
    fields
}

/// `edits_in_place`: a key line that keeps the caret in the text input.
pub fn edits_in_place(keys: &BTreeSet<String>) -> bool {
    let plain: Vec<&str> = keys
        .iter()
        .map(String::as_str)
        .filter(|k| !MODIFIER_KEYS.contains(k))
        .collect();
    if plain.iter().all(|k| EDIT_KEYS.contains(k)) {
        return true;
    }
    plain == ["a"] && (keys.contains("cmd") || keys.contains("control"))
}

/// Convert an element into `freefall_gate::rules::Focused` for `deletes_selection`.
pub fn to_focused(el: &Element) -> freefall_gate::rules::Focused {
    freefall_gate::rules::Focused {
        role: text(el, "role").unwrap_or("").to_string(),
        subrole: text(el, "subrole").unwrap_or("").to_string(),
        secure: el.get("secure").and_then(Value::as_bool) == Some(true),
        describe: element_describe(el),
    }
}

// ── Always ask (credentials, signatures, payments) & bin floor ────────────

static CREDENTIAL_RE: LazyLock<Regex> = LazyLock::new(|| re(CREDENTIAL_NAMES));
static SIGNATURE_RE: LazyLock<Regex> = LazyLock::new(|| re(SIGNATURE_NAMES));
static PAYMENT_RE: LazyLock<Regex> = LazyLock::new(|| re(PAYMENT_NAMES));
static PRICE_RE: LazyLock<Regex> = LazyLock::new(|| re(PRICE));
static WHOLE_PAYMENT_RE: LazyLock<Regex> = LazyLock::new(|| re(WHOLE_PAYMENT));
static PIN_RE: LazyLock<Regex> = LazyLock::new(|| re(PIN));
static NOT_ALWAYS_RE: LazyLock<Regex> = LazyLock::new(|| re(NOT_ALWAYS));
static NAV_NOUNS_RE: LazyLock<Regex> = LazyLock::new(|| re(NAV_NOUNS));
static PRESS_ONLY_RE: LazyLock<Regex> = LazyLock::new(|| re(PRESS_ONLY));
static FREE_TEXT_RE: LazyLock<Regex> = LazyLock::new(|| re(FREE_TEXT));
static WEAK_RE: LazyLock<Regex> = LazyLock::new(|| re(WEAK));
static DIALOG_PASSES_RE: LazyLock<Regex> = LazyLock::new(|| re(DIALOG_PASSES));
static DIALOG_SETTINGS_RE: LazyLock<Regex> = LazyLock::new(|| re(DIALOG_SETTINGS));
static GENERIC_WORD_RE: LazyLock<Regex> = LazyLock::new(|| re(GENERIC_WORD));
static GENERIC_JOIN_RE: LazyLock<Regex> = LazyLock::new(|| re(GENERIC_JOIN));
static CHARGED_RE: LazyLock<Regex> = LazyLock::new(|| re(CHARGED));
static CHARGE_WEAK_RE: LazyLock<Regex> = LazyLock::new(|| re(CHARGE_WEAK));
static NOT_CHARGE_RE: LazyLock<Regex> = LazyLock::new(|| re(NOT_CHARGE));
static REFUND_RE: LazyLock<Regex> = LazyLock::new(|| re(REFUND));
static CHARGE_AMOUNT_RE: LazyLock<Regex> = LazyLock::new(|| re(CHARGE_AMOUNT_RX));
static RECURRING_PRICE_RE: LazyLock<Regex> = LazyLock::new(|| re(RECURRING_PRICE));
static CAMEL_SPLIT_RE: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])"));
static SEP_SPLIT_RE: LazyLock<Regex> = LazyLock::new(|| re(r"[-_]+"));

const GENERIC_TRIM: &[char] = &[' ', '.', '!', '…', '→', '›', '»', '>', '-', '–', '—', ':'];
const CELL_ROLES: [&str; 1] = ["cell"];
const TEXT_ROLES_KIND: [&str; 4] = ["statictext", "text", "heading", "image"];
const NAV_ROLES: [&str; 10] = [
    "link",
    "tab",
    "row",
    "outlinerow",
    "menuitem",
    "menu item",
    "listitem",
    "list item",
    "treeitem",
    "tree item",
];
const FIELD_ROLES_KIND: [&str; 7] = [
    "textfield",
    "textarea",
    "searchfield",
    "combobox",
    "securetextfield",
    "field",
    "document",
];

/// `split_name`: hyphens and underscores as spaces, camelCase split.
pub fn split_name(text: &str) -> String {
    let s = CAMEL_SPLIT_RE.replace_all(text, " ");
    SEP_SPLIT_RE.replace_all(&s, " ").into_owned()
}

/// `always_ask_category`: `credentials`, `signature`, `payment`, or `None`.
pub fn always_ask_category(text: &str, masks: &[&Regex]) -> Option<&'static str> {
    let split = split_name(text);
    if found(&PIN_RE, text) || found(&PIN_RE, &split) {
        return Some("credentials");
    }
    let variants: Vec<&str> = if split == text {
        vec![text]
    } else {
        vec![text, split.as_str()]
    };
    let table: [(&'static str, &Regex); 5] = [
        ("credentials", &CREDENTIAL_RE),
        ("signature", &SIGNATURE_RE),
        ("payment", &PAYMENT_RE),
        ("payment", &PRICE_RE),
        ("payment", &WHOLE_PAYMENT_RE),
    ];
    for t in variants {
        for r in readings(t) {
            let mut masked = NOT_ALWAYS_RE.replace_all(&r, " ").into_owned();
            for m in masks {
                masked = m.replace_all(&masked, " ").into_owned();
            }
            for (cat, pat) in table {
                if found(pat, &masked) {
                    return Some(cat);
                }
            }
        }
    }
    None
}

/// `charge_signal`: `text` says money is charged.
pub fn charge_signal(text: &str, dialog: bool) -> bool {
    if text.is_empty() {
        return false;
    }
    let without_nav = NAV_NOUNS_RE.replace_all(text, " ");
    for r in readings(&without_nav) {
        let r = NOT_CHARGE_RE.replace_all(&r, " ");
        if found(&CHARGED_RE, &r) || found(&RECURRING_PRICE_RE, &r) {
            return true;
        }
        if !dialog || found(&DIALOG_SETTINGS_RE, &r) {
            continue;
        }
        if found(&CHARGE_WEAK_RE, &r) || (found(&CHARGE_AMOUNT_RE, &r) && !found(&REFUND_RE, &r)) {
            return true;
        }
    }
    false
}

/// `generic_confirm`: Continue, OK, Next, "Agree and continue", etc.
pub fn generic_confirm(name: &str) -> bool {
    let stripped = strip_marks(name);
    let folded = CaseMapper::new().fold_string(&stripped).into_owned();
    let n = folded.trim_matches(GENERIC_TRIM);
    if n.is_empty() {
        return false;
    }
    let mut any = false;
    for part in GENERIC_JOIN_RE.split(n) {
        let Ok(part) = part else {
            return false;
        };
        let p = part.trim_matches(GENERIC_TRIM);
        if p.is_empty() || !found(&GENERIC_WORD_RE, p) {
            return false;
        }
        any = true;
    }
    any
}

/// `_kind`: cell, text, nav, field or press.
pub fn element_kind(el: &Element) -> &'static str {
    let r = element_role(el);
    if CELL_ROLES.contains(&r.as_str()) {
        return "cell";
    }
    if TEXT_ROLES_KIND.contains(&r.as_str()) {
        return "text";
    }
    if NAV_ROLES.contains(&r.as_str()) {
        return "nav";
    }
    if FIELD_ROLES_KIND.contains(&r.as_str()) || text_field(el) {
        return "field";
    }
    "press"
}

/// `charge_around`: the text that makes a generic confirm button pay, or "".
pub fn charge_around(el: &Element, screen: &[&Element]) -> String {
    if !generic_confirm(&element_name(&Value::Object(el.clone()))) {
        return String::new();
    }
    for k in ["dialog", "ancestor", "layer", "context"] {
        if let Some(v) = text(el, k)
            && charge_signal(v, k != "ancestor")
        {
            return v.trim().to_string();
        }
    }
    let dialog = element_dialog(el);
    for e in others(el, screen) {
        if element_kind(e) != "text" {
            continue;
        }
        if !dialog.is_empty() && element_dialog(e) != dialog {
            continue;
        }
        let value = text(e, "value").unwrap_or("");
        for n in element_names(e)
            .into_iter()
            .chain(std::iter::once(value.to_string()))
        {
            if charge_signal(&n, !dialog.is_empty()) {
                return n.trim().to_string();
            }
        }
    }
    String::new()
}

fn named_for_kind(el: &Element, kind: &str) -> (Vec<String>, Vec<&'static Regex>) {
    match kind {
        "cell" => (Vec::new(), Vec::new()),
        "field" => {
            let own: Vec<String> = NAME_KEYS
                .iter()
                .filter_map(|k| text(el, k))
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(String::from)
                .collect();
            if element_role(el) == "searchfield" {
                (Vec::new(), Vec::new())
            } else {
                let kept: Vec<String> = own
                    .into_iter()
                    .filter(|n| !found(&FREE_TEXT_RE, n))
                    .collect();
                (kept, vec![&*PRESS_ONLY_RE])
            }
        }
        "text" => (element_names(el), vec![&*NAV_NOUNS_RE, &*CREDENTIAL_RE]),
        "nav" => (element_names(el), vec![&*NAV_NOUNS_RE]),
        _ => (element_names(el), Vec::new()),
    }
}

/// `_strong_categories`: categories named without a weak name across `screen`.
pub fn strong_categories(screen: &[&Element]) -> HashSet<&'static str> {
    let mut out = HashSet::new();
    for e in screen {
        if secure_field(e) {
            out.insert("credentials");
        }
        for n in element_names(e)
            .into_iter()
            .chain(std::iter::once(element_dialog(e)))
        {
            if !n.is_empty()
                && let Some(cat) = always_ask_category(&n, &[&*WEAK_RE])
            {
                out.insert(cat);
            }
        }
    }
    out
}

/// `screen` without `el` itself. Freefall compares the objects; here the line
/// and the screen each hold a copy, so the first equal one is the same.
fn others<'a>(el: &Element, screen: &[&'a Element]) -> Vec<&'a Element> {
    let own = screen
        .iter()
        .position(|e| std::ptr::eq(*e, el))
        .or_else(|| screen.iter().position(|e| *e == el));
    let kept = screen.iter().enumerate().filter(|(i, _)| Some(*i) != own);
    kept.map(|(_, e)| *e).collect()
}

fn says_category(text: &str, category: &str) -> bool {
    !text.is_empty() && always_ask_category(text, &[&*WEAK_RE]) == Some(category)
}

fn element_rect(el: &Element) -> Option<(f64, f64, f64, f64)> {
    Some((
        el.get("x")?.as_f64()?,
        el.get("y")?.as_f64()?,
        el.get("w")?.as_f64()?,
        el.get("h")?.as_f64()?,
    ))
}

fn container<'a>(el: &Element, screen: &'a [&'a Element]) -> Option<&'a Element> {
    let (x, y, w, h) = element_rect(el)?;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let mut best: Option<(f64, &'a Element)> = None;
    for e in screen {
        if std::ptr::eq(*e, el) || !matches!(element_kind(e), "press" | "nav") {
            continue;
        }
        let Some((ex, ey, ew, eh)) = element_rect(e) else {
            continue;
        };
        let inside = ex <= cx && cx < ex + ew && ey <= cy && cy < ey + eh;
        let area = ew * eh;
        if inside && best.is_none_or(|(b, _)| area < b) {
            best = Some((area, *e));
        }
    }
    best.map(|(_, e)| e)
}

/// `always_ask_target`: why acting on `el` always asks, or "".
pub fn always_ask_target(el: &Element, screen: &[&Element], context: &str, weak: bool) -> String {
    if secure_field(el) {
        return format!("credentials: {} is a password field", element_describe(el));
    }
    let kind = element_kind(el);
    let (names, masks) = named_for_kind(el, kind);
    let mut strong: Option<HashSet<&'static str>> = None;
    let dialog = element_dialog(el);
    let mut counts = |cat: &str, texts: &[&str]| -> bool {
        if weak {
            return true;
        }
        let mut with_weak = Vec::with_capacity(masks.len() + 1);
        with_weak.extend_from_slice(&masks);
        with_weak.push(&*WEAK_RE);
        if texts
            .iter()
            .any(|t| always_ask_category(t, &with_weak).is_some())
        {
            return true;
        }
        let cats = strong.get_or_insert_with(|| strong_categories(&others(el, screen)));
        cats.contains(cat) || says_category(&dialog, cat) || says_category(context, cat)
    };
    for n in &names {
        if let Some(cat) = always_ask_category(n, &masks)
            && counts(cat, &[n.as_str()])
        {
            return format!("{cat}: {}", element_describe(el));
        }
    }
    if kind == "text"
        && !screen.is_empty()
        && let Some(b) = container(el, screen)
    {
        let why = always_ask_target(b, &[], context, weak);
        if !why.is_empty() {
            return why;
        }
    }
    let name = element_name(&Value::Object(el.clone()));
    if !dialog.is_empty()
        && kind != "cell"
        && !found(&BACKS_OUT_RE, &name)
        && !found(&DIALOG_PASSES_RE, name.trim())
        && !found(&DIALOG_SETTINGS_RE, &dialog)
        && let Some(cat) = always_ask_category(&dialog, &[])
        && counts(cat, &[dialog.as_str()])
    {
        return format!(
            "{cat}: {} in dialog {}",
            element_describe(el),
            quote(&dialog.chars().take(80).collect::<String>())
        );
    }
    if matches!(kind, "press" | "nav") {
        let charge = charge_around(el, screen);
        if !charge.is_empty() {
            return format!(
                "payment: {} under {}",
                element_describe(el),
                quote(&charge.chars().take(80).collect::<String>())
            );
        }
    }
    String::new()
}

/// `SafetyGate.always_ask`: why the action asks even with confirmations off, or "".
pub fn always_ask(
    cmd: &Command,
    under: &str,
    targets: &[Element],
    context: &str,
    screen: &[&Element],
) -> String {
    let key = cmd.args.get("key").and_then(Value::as_str);
    let checks_verb = CHECK_VERBS.contains(&cmd.verb.as_str())
        || (matches!(cmd.verb.as_str(), "hold" | "release")
            && matches!(key, Some("mouse" | "all")))
        || (cmd.verb == "hold" && key.is_some_and(|k| FOCUS_KEYS.contains(&k)));
    if !checks_verb {
        return String::new();
    }
    let els = elements_of(cmd, targets);
    if matches!(cmd.verb.as_str(), "click" | "double" | "el_press")
        && !els.is_empty()
        && els.iter().all(|e| text_field(e))
    {
        return String::new();
    }
    for el in &els {
        let why = always_ask_target(el, screen, context, false);
        if !why.is_empty() {
            return why;
        }
    }
    if !under.is_empty() && els.is_empty() {
        if let Some(el) = described(under) {
            let why = always_ask_target(&el, screen, context, false);
            if !why.is_empty() {
                let cat = why.split(':').next().unwrap_or(&why);
                return format!("{cat}: {under}");
            }
        } else if let Some(cat) = always_ask_category(under, &[]) {
            return format!("{cat}: {under}");
        }
    }
    let draws = cmd.verb == "drag"
        || (matches!(cmd.verb.as_str(), "hold" | "release") && key == Some("mouse"));
    if draws && !context.is_empty() && readings(context).iter().any(|r| found(&SIGNATURE_RE, r)) {
        return "signature: drawing in a task about a signature".into();
    }
    String::new()
}

/// `empties_bin_target`: why the target empties a trash or bin, or "".
pub fn empties_bin_target(
    els: &[&Element],
    under: &str,
    screen: &[&Element],
    app: Option<&str>,
    context: &str,
) -> String {
    let owned_under;
    let els_vec: Vec<&Element> = if els.is_empty() && !under.is_empty() {
        if let Some(d) = described(under) {
            owned_under = d;
            vec![&owned_under]
        } else {
            Vec::new()
        }
    } else {
        els.to_vec()
    };
    for el in els_vec {
        let names = element_names(el);
        if names.iter().any(|n| empties_bin(n)) {
            return format!("target is {}, which empties a bin", element_describe(el));
        }
        if !names.iter().any(|n| empty_label(n)) {
            continue;
        }
        let mut place = ["ancestor", "dialog", "layer", "context"]
            .iter()
            .filter_map(|k| text(el, k))
            .find(|a| names_bin(a, false))
            .map(|a| a.trim().to_string())
            .unwrap_or_default();
        if place.is_empty() {
            'outer: for e in screen {
                for k in TEXT_KEYS {
                    if let Some(v) = text(e, k)
                        && names_bin(v, true)
                    {
                        place = v.trim().to_string();
                        break 'outer;
                    }
                }
            }
        }
        if place.is_empty() && app.unwrap_or("").eq_ignore_ascii_case("com.apple.finder") {
            place = "the Trash in Finder".into();
        }
        if place.is_empty() && !context.is_empty() && names_bin(context, false) {
            place = format!(
                "the bin the task names ({})",
                context.trim().chars().take(60).collect::<String>()
            );
        }
        if !place.is_empty() {
            return format!(
                "target is {}, which empties {}",
                element_describe(el),
                quote(&place.chars().take(80).collect::<String>())
            );
        }
    }
    String::new()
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
/// nothing sensitive.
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
        return None;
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

    /// A malformed list of controls out of view refuses the whole event.
    #[test]
    fn a_malformed_out_of_view_list_is_refused() {
        let parse = |offscreen: Value| {
            parse_offscreen(
                &serde_json::from_value(serde_json::json!({
                    "table": "t1", "frame_seq": 1, "frame": [800, 600],
                    "elements": [], "offscreen": offscreen
                }))
                .unwrap(),
            )
        };
        let el = |role: &str, x: i64| serde_json::json!({ "role": role, "x": x, "y": 10, "w": 20, "h": 20 });
        assert_eq!(
            parse(serde_json::json!([el("AXButton", 10)]))
                .unwrap()
                .len(),
            1
        );
        assert!(parse(serde_json::json!([el("AXButton", i64::MAX)])).is_none());
        assert!(parse(serde_json::json!([el("", 10)])).is_none());
        assert!(parse(Value::Array(vec![el("AXButton", 10); 301])).is_none());
    }

    #[test]
    fn fast_names() {
        assert!(fast_name_ok("Search"));
        assert!(fast_name_ok("検索"));
        assert!(!fast_name_ok("Password"));
        assert!(!fast_name_ok("Digit 1"));
        assert!(!fast_name_ok("Αναζήτηση"), "Greek is not a covered script");
        assert!(!fast_name_ok("\u{405}earch"), "Cyrillic Ѕ in a Latin word");
    }

    #[test]
    fn pastes_and_edits_in_place() {
        let ks = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
        assert!(pastes(&ks(&["cmd", "v"])));
        assert!(pastes(&ks(&["control", "v"])));
        assert!(pastes(&ks(&["cmd", "shift", "option", "v"])));
        assert!(pastes(&ks(&["rightcmd", "v"])));
        assert!(!pastes(&ks(&["v"])));
        assert!(!pastes(&ks(&["cmd", "c"])));

        assert!(edits_in_place(&ks(&["delete"])));
        assert!(edits_in_place(&ks(&["shift", "left"])));
        assert!(edits_in_place(&ks(&["cmd", "a"])));
        assert!(!edits_in_place(&ks(&["down"])));
        assert!(!edits_in_place(&ks(&["return"])));
    }

    #[test]
    fn secure_field_detection() {
        let mut pw = Element::new();
        pw.insert("role".into(), "AXSecureTextField".into());
        assert!(secure_field(&pw));
        assert!(text_field(&pw));
        assert!(text_input(&pw));

        let mut flag = Element::new();
        flag.insert("role".into(), "field".into());
        flag.insert("secure".into(), true.into());
        assert!(secure_field(&flag));

        let mut plain = Element::new();
        plain.insert("role".into(), "AXTextField".into());
        plain.insert("title".into(), "Search".into());
        assert!(!secure_field(&plain));
        assert!(text_field(&plain));
    }
}
