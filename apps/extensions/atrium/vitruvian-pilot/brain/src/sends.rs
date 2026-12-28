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

//! Sending and repeat-send detection, ported from Freefall's `brain/loop.py`
//! and `safety/gate.py` (`SEND_COMBOS`). Pure state with no clock, sleep, or
//! I/O: callers pass app names, held keys, focused elements, and click hits.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use freefall_gate::rules::{CHORD_MODIFIERS, FOCUS_KEYS, has_line_break};
use freefall_lines::Command;
use freefall_pycompat::pattern::Flags;
use freefall_pycompat::re::PyRe;
use freefall_pycompat::text::{squash, strip};
use icu_casemap::CaseMapper;
use serde_json::Value;

use crate::element_gate::{Element, element_describe, element_names, leaves_field};
use crate::modes::chord_keys;
use crate::prompt::Platform;

/// Roles that keep keyboard focus once clicked or pressed.
pub const TEXT_ROLES: &[&str] = &[
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "AXSecureTextField",
    "field",
    "combobox",
    "password",
];

pub const MULTILINE_ROLES: &[&str] = &["AXTextArea", "AXWebArea", "document", "Document"];
pub const SHOWN_NAME_KEYS: &[&str] = &["title", "label", "placeholder"];
pub const RETURN_KEYS: &[&str] = &["return", "enter"];
pub const LAUNCHER_DESKTOPS: &[&str] = &["GNOME", "KDE"];
pub const OPENER_KEYS: &[&str] = &[
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "delete",
    "forwarddelete",
];
pub const OPENER_COMBOS: &[&[&str]] = &[
    &["cmd", "a"],
    &["cmd", "v"],
    &["control", "a"],
    &["control", "v"],
];
pub const MUTATING: &[&str] = &[
    "click", "double", "drag", "type", "press", "hold", "scroll", "open", "copy", "el_press",
    "el_type", "el_focus",
];

/// Send shortcuts from `safety/gate.py`.
pub const SEND_COMBOS: &[&[&str]] = &[&["cmd", "return"], &["cmd", "shift", "d"]];
pub const WINDOWS_SEND_COMBOS: &[&[&str]] = &[&["control", "return"], &["option", "s"]];

/// Send chords the gate knows for this platform.
pub fn send_combos(platform: Platform) -> &'static [&'static [&'static str]] {
    if platform == Platform::Macos {
        SEND_COMBOS
    } else {
        WINDOWS_SEND_COMBOS
    }
}

/// `_opens_app_search`: these pressed keys open this platform's app search
/// (Spotlight, Start, the GNOME or KDE launcher).
pub fn opens_app_search(platform: Platform, keys: &[String]) -> bool {
    set_matches(&chord_keys(keys), app_search_combos(platform))
        && (platform != Platform::Linux
            || linux_desktop_has_launcher(
                &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            ))
}

fn app_search_combos(platform: Platform) -> &'static [&'static [&'static str]] {
    match platform {
        Platform::Macos => &[&["cmd", "space"]],
        Platform::Windows => &[&["cmd"], &["cmd", "s"], &["control", "escape"]],
        Platform::Linux => &[&["cmd"], &["cmd", "space"], &["option", "f2"]],
    }
}

fn address_bar_combos(platform: Platform) -> &'static [&'static [&'static str]] {
    match platform {
        Platform::Macos => &[&["cmd", "l"], &["cmd", "t"]],
        Platform::Windows | Platform::Linux => {
            &[&["control", "l"], &["control", "t"], &["option", "d"]]
        }
    }
}

fn re_i(pattern: &str) -> PyRe {
    PyRe::new(
        pattern,
        Flags {
            ignore_case: true,
            ..Flags::default()
        },
    )
}

pub(crate) fn chat_apps_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(
            r"whatsapp|messages|imessage|slack|telegram|signal|discord|teams|messenger|wechat|skype|mail|outlook|thunderbird|spark|superhuman|mimestream",
        )
    })
}

fn send_task_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(
            r"\b(send|sends|sent|(?<!error )(?<!commit )(?<!log )message|messages|messaging|reply|replies|respond|responds|responding|answer|answers|answering|write back|write to \w+|e-?mail|mail|dm|chat|post|tweet|text(?! (?:field|box|area|input|editor|file|into|in)\b)|texting|ping|notify|let \w+ know|tell (?!me\b|us\b)\w+|ask (?!me\b|us\b)\w+|whatsapp|imessage|slack|telegram|envoyer|envoie|envoies|envoyez|envoi|réponds|répondre|écris|écrire|dis|dites|enviar|envía|envia|manda|mandar|mensaje|responde|responder|escribe|escribir|dile|senden|schick|schicke|schreib|schreibe|antworte|nachricht)\b",
        )
    })
}

fn send_target_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| re_i(r"\b(send|submit|post|reply|envoyer|enviar|senden|invia)\b"))
}

pub(crate) fn mail_apps_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(r"\b(?:mail|outlook|olk|thunderbird|spark|superhuman|mimestream|airmail|mailspring)\b")
    })
}

fn mail_only_apps_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| re_i(r"\b(?:mail|outlook|olk|superhuman|mimestream|airmail|mailspring)\b"))
}

fn mail_field_name_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(r"^\W*(?:(?:message |mail |e-?mail )?body|to|cc|bcc|(?:to )?recipients?)\W*$")
    })
}

fn mail_app_field_name_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| re_i(r"^\W*subject\W*$"))
}

fn search_field_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| re_i(r"search|find|filter|look ?up|recherche|buscar|suche"))
}

fn message_field_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| re_i(r"\b(messag\w*|repl(?:y|ies)|compos\w*|comments?|post)\b"))
}

fn composer_name_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(r"^\W*(?:message|reply|compose|(?:type|write|send) a (?:message|reply))\b")
    })
}

fn show_task_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(
            r"(?:\b(?:show (?:me|us)|where|circle|highlight|point out|point (?:to|at)|draw|drawing|underline|annotate|diagram|locate|outline|où|montre[zr]?|montre-moi|entoure[zr]?|encercle[zr]?|surligne[zr]?|souligne[zr]?|indique-moi|pointe[zr]?|d[oó]nde|mu[eé]strame|ens[eé][nñ]ame|se[nñ]ala|rodea|resalta|subraya|ind[ií]came|wo|zeig(?:e)?(?: mir)?|umkreise|hebe|unterstreiche)\b|^\W*(?:(?:please|pls|can you|could you)\b\W*)*box\b|\bbox (?:the|it|this|that|them|around|each|every|all)\b)",
        )
    })
}

fn find_task_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(r"\b(?:find|which|trouve[zr]?|quel(?:le)?s?|encuentra|cu[aá]l(?:es)?|finde|welche[rsnm]?)\b")
    })
}

fn action_after_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(
            r"\b(?:press|click|tap|open|select|delete|remove|close|skip|play|download|install|send|submit|type|enter|fill|turn|enable|disable|toggle|buy|add|run|launch|start|stop|save|copy|paste|accept|dismiss|change|set|use|clique[zr]?|appuie[zr]?|ouvre[zr]?|ferme[zr]?|supprime[zr]?|lance[zr]?|envoie[zr]?|pulsa|presiona|haz|abre|cierra|borra|elimina|env[ií]a|klicke?|dr[uü]cke?|[oö]ffne|schlie(?:ß|ss)e|l[oö]sche|sende|starte)\b",
        )
    })
}

fn mark_task_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| re_i(r"\b(?:mark|marca|markiere)\b"))
}

fn mark_action_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(
            r"\b(?:mark|marca|markiere)\b.*\b(?:as|read|unread|done|complete|spam|como|le[ií]do|als|gelesen)\b",
        )
    })
}

fn question_task_re() -> &'static PyRe {
    static R: OnceLock<PyRe> = OnceLock::new();
    R.get_or_init(|| {
        re_i(
            r"^\W*(?:(?:hey|hi|ok|okay|so|please)\b\W*)*(?:what|what's|whats|which|who|whose|where|why|how|when|is|are|does|do|did|explain|describe|tell me|identify)\b",
        )
    })
}

fn app_search_app_re(platform: Platform) -> &'static PyRe {
    match platform {
        Platform::Macos => {
            static R: OnceLock<PyRe> = OnceLock::new();
            R.get_or_init(|| re_i(r"^spotlight$"))
        }
        Platform::Windows => {
            static R: OnceLock<PyRe> = OnceLock::new();
            R.get_or_init(|| {
                re_i(r"^(search|searchhost|searchapp|start|startmenuexperiencehost)(\.exe)?$")
            })
        }
        Platform::Linux => {
            static R: OnceLock<PyRe> = OnceLock::new();
            R.get_or_init(|| re_i(r"^(gnome-shell|plasmashell|krunner)$"))
        }
    }
}

/// Does Super open an app search on this Linux desktop (`XDG_CURRENT_DESKTOP`)?
pub fn linux_desktop_has_launcher(xdg_current_desktop: &str) -> bool {
    xdg_current_desktop
        .split(':')
        .any(|d| LAUNCHER_DESKTOPS.contains(&strip(d).to_ascii_uppercase().as_str()))
}

/// The task asks to be shown, found, or pointed at something: a drawing alone
/// can do it.
pub fn show_task(task: &str) -> bool {
    if show_task_re().is_search(task)
        || (mark_task_re().is_search(task) && !mark_action_re().is_search(task))
    {
        return true;
    }
    if let Some(c) = find_task_re().search(task)
        && let Some(m) = c.get(0)
    {
        return !action_after_re().is_search(&task[m.end()..]);
    }
    false
}

/// Whether the task asks a question (for `draw_only_done`).
pub fn question_task(task: &str) -> bool {
    question_task_re().is_search(task)
}

/// `dispatch.question_task`: English question words or a trailing question mark
/// in any language; quiet runs show its answers as they arrive.
pub fn is_question_request(task: &str) -> bool {
    let t = strip(task);
    question_task_re().is_search(t) || t.ends_with(['?', '\u{ff1f}'])
}

/// `dispatch.must_say`: a say line the user sees even in a quiet turn that
/// acts because it asks a question.
pub fn must_say(text: &str) -> bool {
    text.contains(['?', '\u{00bf}', '\u{ff1f}'])
}

/// `dispatch.demo_planner`: the scripted Demo model (`fake:demo`), whose say
/// line is the first run's own disclosure.
pub fn demo_planner(spec: &str) -> bool {
    let (vendor, model) = crate::live::split_spec(spec);
    vendor == "fake" && model.eq_ignore_ascii_case("demo")
}

fn str_field<'a>(el: &'a Element, key: &str) -> &'a str {
    el.get(key).and_then(Value::as_str).unwrap_or("")
}

/// A field or text area (keys type into it), not a control Space presses.
pub fn takes_text(el: &Element) -> bool {
    let role = str_field(el, "role");
    TEXT_ROLES.contains(&role)
        || matches!(role, "AXSecureTextField" | "AXWebArea" | "document")
        || role.to_lowercase().contains("text")
}

/// A field where Return finds something and sends nothing. A composer named
/// for a message ("Message #job-search") never is.
pub fn is_search_field(el: &Element) -> bool {
    let names = element_names(el);
    if names.iter().any(|n| composer_name_re().is_search(n)) {
        return false;
    }
    let hay = format!(
        "{} {} {}",
        str_field(el, "role"),
        str_field(el, "subrole"),
        names.join(" ")
    );
    search_field_re().is_search(&hay)
}

/// A field for writing a message (Message, Reply, Compose, Comment, Post).
pub fn is_message_field(el: &Element) -> bool {
    if is_search_field(el) {
        return false;
    }
    let names = element_names(el).join(" ");
    let hay = format!(
        "{} {} {}",
        str_field(el, "role"),
        str_field(el, "subrole"),
        names
    );
    message_field_re().is_search(&hay)
}

/// Case and spacing do not make a different message.
pub fn norm_send(s: &str) -> String {
    CaseMapper::new().fold_string(&squash(s)).into_owned()
}

/// Space or Return reaching what has focus: pressed or held (Space with Shift
/// at most), or typed (a space or a line break).
pub fn presses_focused(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "press" => {
            let keys = raw_keys(cmd);
            has_return(&keys)
                || (keys.iter().any(|k| k == "space")
                    && keys.iter().all(|k| k == "space" || k == "shift"))
        }
        "hold" => {
            let key = cmd.args.get("key").and_then(Value::as_str).unwrap_or("");
            FOCUS_KEYS.contains(&key) || RETURN_KEYS.contains(&key)
        }
        "type" => {
            let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
            text.contains(' ') || has_line_break(text)
        }
        _ => false,
    }
}

/// The verdict asked because the line would send again.
pub fn resends(reason: &str) -> bool {
    reason.contains("sends again: ")
}

/// Done after a run that only drew (box, circle, ...).
#[allow(clippy::too_many_arguments)]
pub fn draw_only_done(
    guide: bool,
    dry_run: bool,
    drew: bool,
    ran_action: bool,
    draw_refused: bool,
    answered: bool,
    spoke: bool,
    task: &str,
) -> bool {
    if guide || dry_run || !drew || ran_action {
        return false;
    }
    if show_task(task) {
        return false;
    }
    if draw_refused && answered {
        return false;
    }
    !(spoke && question_task(task))
}

fn raw_keys(cmd: &Command) -> Vec<String> {
    cmd.args
        .get("keys")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn has_return(keys: &[String]) -> bool {
    keys.iter().any(|k| RETURN_KEYS.contains(&k.as_str()))
}

fn set_matches(keys: &BTreeSet<String>, combos: &[&[&str]]) -> bool {
    combos
        .iter()
        .any(|c| c.len() == keys.len() && c.iter().all(|k| keys.contains(*k)))
}

fn is_subset_of(keys: &BTreeSet<String>, allowed: &[&str]) -> bool {
    keys.iter().all(|k| allowed.contains(&k.as_str()))
}

fn tail_chars(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        return s.to_string();
    }
    s.chars().skip(total - max_chars).collect()
}

pub struct SendContext<'a> {
    pub platform: Platform,
    pub notes_app: Option<&'a str>,
    pub front_app: Option<&'a str>,
    pub opened: Option<&'a str>,
    pub task: &'a str,
    pub held: &'a BTreeSet<String>,
    pub focused_now: &'a [Element],
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SendKey(pub String, pub String, pub String);

#[derive(Clone, Debug, Default)]
pub struct Sends {
    pub typed: String,
    pub typed_since_click: String,
    pub in_opener: String,
    pub sent: Vec<(u32, SendKey)>,
}

impl Sends {
    pub fn chat_context(ctx: &SendContext) -> bool {
        if [ctx.notes_app, ctx.front_app, ctx.opened]
            .into_iter()
            .flatten()
            .any(|a| chat_apps_re().is_search(a))
        {
            return true;
        }
        send_task_re().is_search(ctx.task)
    }

    fn mail_apps(ctx: &SendContext) -> Vec<String> {
        [ctx.notes_app, ctx.front_app]
            .into_iter()
            .flatten()
            .map(|a| strip(a).to_string())
            .filter(|a| !a.is_empty())
            .collect()
    }

    pub fn in_mail_field(ctx: &SendContext, fields: &[Element]) -> bool {
        if fields.is_empty() {
            return false;
        }
        let apps = Self::mail_apps(ctx);
        let mut known = apps.clone();
        if let Some(o) = ctx.opened {
            known.push(o.to_string());
        }
        if known.iter().any(|a| {
            let without_mail = mail_apps_re().sub(a, 0, |_| String::new());
            chat_apps_re().is_search(&without_mail)
        }) {
            return false;
        }
        let in_mail = !apps.is_empty() && apps.iter().all(|a| mail_apps_re().is_search(a));
        let mail_only = !apps.is_empty() && apps.iter().all(|a| mail_only_apps_re().is_search(a));
        fields.iter().all(|f| {
            let names: Vec<String> = SHOWN_NAME_KEYS
                .iter()
                .filter_map(|k| f.get(*k).and_then(Value::as_str))
                .map(|v| strip(v).to_string())
                .filter(|v| !v.is_empty())
                .collect();
            if !names.is_empty() && names.iter().all(|n| mail_field_name_re().is_search(n)) {
                return true;
            }
            if !in_mail || is_message_field(f) {
                return false;
            }
            if !names.is_empty() {
                return names.iter().all(|n| mail_app_field_name_re().is_search(n));
            }
            mail_only && MULTILINE_ROLES.contains(&str_field(f, "role"))
        })
    }

    pub fn mail_send_shortcut(ctx: &SendContext, keys: &[String]) -> bool {
        let held_vec: Vec<String> = ctx.held.iter().cloned().collect();
        let mut pressed = chord_keys(keys);
        pressed.extend(chord_keys(&held_vec));
        if pressed.contains("return") || !set_matches(&pressed, send_combos(ctx.platform)) {
            return false;
        }
        let apps = Self::mail_apps(ctx);
        !apps.is_empty() && apps.iter().all(|a| mail_apps_re().is_search(a))
    }

    pub fn opener_after(
        &self,
        ctx: &SendContext,
        cmd: &Command,
        xdg_desktop: Option<&str>,
    ) -> String {
        let v = cmd.verb.as_str();
        if v == "type" {
            let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
            let keeps = !has_line_break(text) && !leaves_field(text);
            return if keeps {
                self.in_opener.clone()
            } else {
                String::new()
            };
        }
        if v != "press" {
            return if !MUTATING.contains(&v) {
                self.in_opener.clone()
            } else {
                String::new()
            };
        }
        let keys = chord_keys(&raw_keys(cmd));
        if !ctx.held.is_empty() {
            return String::new();
        }
        if set_matches(&keys, app_search_combos(ctx.platform)) {
            if ctx.platform == Platform::Linux
                && !linux_desktop_has_launcher(xdg_desktop.unwrap_or(""))
            {
                return String::new();
            }
            return if self.in_opener.is_empty() {
                "app".to_string()
            } else {
                String::new()
            };
        }
        if set_matches(&keys, address_bar_combos(ctx.platform)) {
            let apps: Vec<&str> = [ctx.notes_app, ctx.front_app, ctx.opened]
                .into_iter()
                .flatten()
                .filter(|a| !a.is_empty())
                .collect();
            return if !apps.is_empty() && !apps.iter().any(|a| chat_apps_re().is_search(a)) {
                "address".to_string()
            } else {
                String::new()
            };
        }
        if is_subset_of(&keys, OPENER_KEYS) || set_matches(&keys, OPENER_COMBOS) {
            self.in_opener.clone()
        } else {
            String::new()
        }
    }

    pub fn opener_seen(&self, ctx: &SendContext, focused: &[Element]) -> bool {
        if self.in_opener.is_empty() {
            return false;
        }
        if focused
            .iter()
            .chain(ctx.focused_now.iter())
            .any(is_search_field)
        {
            return true;
        }
        if self.in_opener != "app" {
            return false;
        }
        let Some(front) = ctx.front_app else {
            return false;
        };
        app_search_app_re(ctx.platform).is_search(strip(front))
    }

    fn return_send(&self, cmd: &Command, focused: &[Element]) -> Option<(String, Vec<Element>)> {
        match cmd.verb.as_str() {
            "press" => has_return(&raw_keys(cmd)).then(|| (self.typed.clone(), focused.to_vec())),
            "hold" => {
                let key = cmd.args.get("key").and_then(Value::as_str).unwrap_or("");
                RETURN_KEYS
                    .contains(&key)
                    .then(|| (self.typed.clone(), focused.to_vec()))
            }
            "type" | "el_type" => {
                let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
                if !has_line_break(text) {
                    return None;
                }
                let els = if cmd.verb == "el_type" {
                    match cmd.args.get("element").and_then(Value::as_object) {
                        Some(el) => vec![el.clone()],
                        None => focused.to_vec(),
                    }
                } else {
                    focused.to_vec()
                };
                let before_break = text.split(['\r', '\n']).next().unwrap_or("");
                Some((format!("{}{before_break}", self.typed), els))
            }
            _ => None,
        }
    }

    fn is_send(
        &self,
        ctx: &SendContext,
        cmd: &Command,
        focused: &[Element],
        hits: &[Element],
    ) -> bool {
        let v = cmd.verb.as_str();
        if presses_focused(cmd)
            && focused.iter().filter(|f| !takes_text(f)).any(|f| {
                element_names(f)
                    .iter()
                    .any(|n| send_target_re().is_search(n))
            })
        {
            return true;
        }
        if let Some((before, fields)) = self.return_send(cmd, focused) {
            if !fields.is_empty() && fields.iter().all(is_search_field) {
                return false;
            }
            let mut chord = chord_keys(&raw_keys(cmd));
            chord.extend(ctx.held.iter().cloned());
            let has_chord = CHORD_MODIFIERS.iter().any(|m| chord.contains(*m));
            if !self.in_opener.is_empty()
                && v != "el_type"
                && !has_chord
                && !fields.iter().any(is_message_field)
                && self.opener_seen(ctx, &fields)
            {
                return false;
            }
            if !has_chord && Self::in_mail_field(ctx, &fields) {
                return false;
            }
            if Self::chat_context(ctx) {
                return true;
            }
            return !strip(&before).is_empty() && fields.iter().any(is_message_field);
        }
        if matches!(v, "click" | "double" | "el_press") {
            let els: Vec<&Element> = if v == "el_press" {
                cmd.args
                    .get("element")
                    .and_then(Value::as_object)
                    .into_iter()
                    .collect()
            } else if cmd.args.contains_key("x") {
                hits.iter().collect()
            } else {
                vec![]
            };
            let names: Vec<String> = els.into_iter().flat_map(element_names).collect();
            if names.iter().any(|n| send_target_re().is_search(n)) {
                return true;
            }
            return names.is_empty()
                && !strip(&self.typed_since_click).is_empty()
                && Self::chat_context(ctx);
        }
        if v == "press" {
            return Self::mail_send_shortcut(ctx, &raw_keys(cmd));
        }
        false
    }

    fn send_key(
        &self,
        ctx: &SendContext,
        cmd: &Command,
        focused: &[Element],
        hits: &[Element],
    ) -> SendKey {
        let app = ctx.notes_app.or(ctx.front_app).or(ctx.opened).unwrap_or("");
        let (how, typed, els): (String, String, Vec<Element>) =
            if let Some((t, e)) = self.return_send(cmd, focused) {
                ("return".to_string(), t, e)
            } else {
                let e = if matches!(cmd.verb.as_str(), "click" | "double") {
                    if cmd.args.contains_key("x") {
                        hits.to_vec()
                    } else {
                        vec![]
                    }
                } else {
                    cmd.args
                        .get("element")
                        .and_then(Value::as_object)
                        .cloned()
                        .into_iter()
                        .collect()
                };
                (
                    cmd.as_written().to_string(),
                    self.typed_since_click.clone(),
                    e,
                )
            };
        let where_ = els
            .iter()
            .map(element_describe)
            .collect::<Vec<_>>()
            .join(" ");
        SendKey(
            norm_send(&how),
            norm_send(&format!("{app}: {where_}")),
            norm_send(&typed),
        )
    }

    /// `SendKey` when the line sends something, else `None`.
    pub fn sends(
        &self,
        ctx: &SendContext,
        cmd: &Command,
        focused: &[Element],
        hits: &[Element],
    ) -> Option<SendKey> {
        self.is_send(ctx, cmd, focused, hits)
            .then(|| self.send_key(ctx, cmd, focused, hits))
    }

    /// The `"sends again: ..."` reason when this send repeats an earlier turn
    /// or the same send, else `None`.
    pub fn asks_again(&self, turn: u32, key: &SendKey) -> Option<String> {
        let earlier = self.sent.iter().find(|(t, _)| *t < turn).map(|(t, _)| *t);
        let same = self.sent.iter().find(|(_, k)| k == key).map(|(t, _)| *t);
        match (same, earlier) {
            (Some(t), _) => Some(format!(
                "sends again: the same message to the same place was already sent in turn {t}"
            )),
            (None, Some(t)) => Some(format!(
                "sends again: a message was already sent in turn {t} of this task"
            )),
            (None, None) => None,
        }
    }

    pub fn note_sent(&mut self, turn: u32, key: SendKey) {
        self.sent.push((turn, key));
    }

    /// Update typed text and opener state after `cmd` ran.
    pub fn note_typed(
        &mut self,
        ctx: &SendContext,
        cmd: &Command,
        focused: &[Element],
        sent: bool,
    ) {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
        self.note_typed_with_desktop(ctx, cmd, focused, sent, desktop.as_deref());
    }

    /// Same as [`note_typed`], with an explicit `XDG_CURRENT_DESKTOP` value.
    pub fn note_typed_with_desktop(
        &mut self,
        ctx: &SendContext,
        cmd: &Command,
        focused: &[Element],
        sent: bool,
        xdg_desktop: Option<&str>,
    ) {
        let v = cmd.verb.as_str();
        if matches!(v, "type" | "el_type") {
            let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
            let el_focused: Vec<Element>;
            let active: &[Element] = if v == "el_type" {
                if let Some(el) = cmd.args.get("element").and_then(Value::as_object) {
                    el_focused = vec![el.clone()];
                    &el_focused
                } else {
                    focused
                }
            } else {
                focused
            };
            let parts: Vec<&str> = text.split(['\r', '\n']).collect();
            self.typed = if parts.len() == 1 {
                tail_chars(&format!("{}{text}", self.typed), 500)
            } else {
                parts.last().copied().unwrap_or("").to_string()
            };
            let in_opener = v == "type" && self.opener_seen(ctx, active);
            if !in_opener && !(!active.is_empty() && active.iter().all(is_search_field)) {
                self.typed_since_click =
                    tail_chars(&format!("{}{text}", self.typed_since_click), 500);
            }
        } else if (v == "press" && has_return(&raw_keys(cmd)))
            || (v == "hold"
                && RETURN_KEYS.contains(&cmd.args.get("key").and_then(Value::as_str).unwrap_or("")))
        {
            self.typed.clear();
        } else if matches!(v, "click" | "double" | "el_press") {
            self.typed_since_click.clear();
        }
        if sent {
            self.typed.clear();
            self.typed_since_click.clear();
        }
        self.in_opener = self.opener_after(ctx, cmd, xdg_desktop);
    }

    /// A routine that hands off to the planner keeps its sends as turn 0.
    pub fn carry(&mut self, earlier: &Sends) {
        let mut carried: Vec<(u32, SendKey)> =
            earlier.sent.iter().map(|(_, k)| (0, k.clone())).collect();
        carried.append(&mut self.sent);
        self.sent = carried;
    }
}
