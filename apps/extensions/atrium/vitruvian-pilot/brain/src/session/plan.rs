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

//! Where a line lands and which app its keys go to, for the safety gate:
//! loop.py `_plan` and the client reports it reads (server/dispatch.py
//! `client_focus`, `front_bundle`, `plan_app_now`, `await_focus`).

use super::*;
use crate::element_gate::{self as gate, REPORTED_FOCUS};
use crate::sends::{RETURN_KEYS, is_search_field};
use freefall_gate::rules::has_line_break;

/// `FOCUS_SETTLED_S`: the client's settled focus report has come by then.
const FOCUS_SETTLED: Duration = Duration::from_millis(1800);
/// `FOCUS_WAIT_S`: the longest a line waits for a focus report that is due.
const FOCUS_WAIT: Duration = Duration::from_millis(600);

/// Roles that keep keyboard focus once clicked or pressed (loop.py `TEXT_ROLES`).
const TEXT_ROLES: [&str; 8] = [
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "AXSecureTextField",
    "field",
    "combobox",
    "password",
];
const FOCUS_KEYS: [&str; 2] = ["return", "space"];
const MODIFIER_KEYS: [&str; 5] = ["cmd", "control", "option", "shift", "fn"];
const CHORD_MODIFIERS: [&str; 3] = ["cmd", "control", "option"];

pub(super) fn arg_i64(cmd: &Command, k: &str) -> Option<i64> {
    cmd.args.get(k).and_then(Value::as_i64)
}

fn arg_str<'a>(cmd: &'a Command, k: &str) -> &'a str {
    cmd.args.get(k).and_then(Value::as_str).unwrap_or("")
}

/// The point named by two arguments of a line.
fn point_at(cmd: &Command, x: &str, y: &str) -> (i64, i64) {
    (arg_i64(cmd, x).unwrap_or(0), arg_i64(cmd, y).unwrap_or(0))
}

pub(super) fn keys(cmd: &Command) -> Vec<String> {
    cmd.args
        .get("keys")
        .and_then(Value::as_array)
        .map(|k| {
            k.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// `moves_focus`: after this line keyboard focus may be somewhere else.
pub(super) fn moves_focus(cmd: &Command) -> bool {
    let key = cmd.args.get("key").and_then(Value::as_str);
    match cmd.verb.as_str() {
        "el_focus" | "el_type" | "el_press" | "click" | "double" | "drag" | "open" | "type" => true,
        "hold" | "release" => {
            key == Some("all") || !key.is_some_and(|k| MODIFIER_KEYS.contains(&k))
        }
        "press" => !keys(cmd)
            .iter()
            .all(|k| MODIFIER_KEYS.contains(&k.as_str())),
        _ => false,
    }
}

/// Space or Return is among the line's keys.
fn focus_key(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "press" => keys(cmd).iter().any(|k| FOCUS_KEYS.contains(&k.as_str())),
        "hold" => FOCUS_KEYS.contains(&arg_str(cmd, "key")),
        _ => false,
    }
}

/// A press that puts the clipboard into whatever has focus.
fn paste(cmd: &Command) -> bool {
    cmd.verb == "press" && gate::pastes(&keys(cmd).into_iter().collect())
}

/// The text a `type` line types has a space or a line break, which press
/// what has focus when that is a button.
fn spaced(text: &str) -> bool {
    text.contains([' ', '\n', '\r'])
}

/// `needs_focus`: the gate reads keyboard focus for this line.
fn needs_focus(cmd: &Command) -> bool {
    focus_key(cmd)
        || paste(cmd)
        || (["type", "el_type"].contains(&cmd.verb.as_str()) && spaced(arg_str(cmd, "text")))
}

fn is_text(el: &Element) -> bool {
    el.get("role")
        .and_then(Value::as_str)
        .is_some_and(|r| TEXT_ROLES.contains(&r))
}

/// The smallest of `els` that holds a point, the first one on a tie: its
/// place among them.
fn smallest<'a>(els: impl Iterator<Item = &'a Element>, x: i64, y: i64) -> Option<usize> {
    let at = |el: &Element, k: &str| el.get(k).and_then(Value::as_i64).unwrap_or(0);
    els.enumerate()
        .filter(|(_, el)| {
            at(el, "x") <= x
                && x < at(el, "x") + at(el, "w")
                && at(el, "y") <= y
                && y < at(el, "y") + at(el, "h")
        })
        .min_by_key(|(i, el)| (at(el, "w") * at(el, "h"), *i))
        .map(|(i, _)| i)
}

/// `_hit`: the smallest element of this turn's table under a point.
pub(super) fn hit(table: Option<&ElementTable>, x: i64, y: i64) -> Option<Element> {
    let t = table?;
    smallest(t.elements.iter().map(|(_, el)| el), x, y).map(|i| t.elements[i].1.clone())
}

/// What the session knows around a line as it is planned.
#[derive(Default)]
pub(super) struct Around {
    /// This turn's elements in view, and those scrolled out of view.
    pub screen: Vec<Element>,
    pub offscreen: Vec<Element>,
    /// The client's focus report, when it still counts.
    pub client: Option<Element>,
    /// Keys the planned lines before this one keep down.
    pub held: BTreeSet<String>,
    /// Why this turn's table cannot name what a pixel line lands on, when
    /// this session reads tables; None when it never sent one.
    pub table_blind: Option<&'static str>,
    /// A click cannot move where keys go (`clicks_keep_app`).
    pub clicks_keep_app: bool,
    /// The app keys go to, as reported since the last line sent.
    pub app_now: Option<String>,
}

impl Around {
    /// `_gate_hits`: what the gate judges a point by: the smallest element in
    /// view there and, when it differs, the smallest counting those out of
    /// view. The line asks if either would.
    fn hits(&self, (x, y): (i64, i64)) -> Vec<Element> {
        let seen = smallest(self.screen.iter(), x, y);
        let all = || self.screen.iter().chain(&self.offscreen);
        let any = if self.offscreen.is_empty() {
            None
        } else {
            smallest(all(), x, y).filter(|i| Some(*i) != seen)
        };
        [seen, any]
            .into_iter()
            .flatten()
            .filter_map(|i| all().nth(i).cloned())
            .collect()
    }

    fn hit(&self, (x, y): (i64, i64)) -> Option<Element> {
        smallest(self.screen.iter(), x, y).map(|i| self.screen[i].clone())
    }
}

impl RunState {
    /// `_focused`: what Space or Return would press: the planned focus and,
    /// unless a line planned since may have moved it, the client's report.
    /// Both are checked: a fresh report of button "Delete selected" asks even
    /// when an earlier turn planned focus on a text field.
    pub(super) fn focused(&self, client: Option<&Element>) -> Vec<Element> {
        self.focus
            .iter()
            .chain(client.filter(|_| !self.client_stale))
            .cloned()
            .collect()
    }

    /// `_not_run`: a line that did not run drops the focus it planned.
    pub(super) fn not_run(&mut self, cmd: &Command) {
        if moves_focus(cmd) {
            self.focus = None;
        }
    }
}

/// `_plan`: what the gate needs about where a line lands, and the planned
/// pointer, focus and app after it. Called once per line, in command order.
pub(super) fn plan_line(cmd: &Command, around: &Around, st: &mut RunState) -> Plan {
    let v = cmd.verb.as_str();
    let held = &around.held;
    if st.plan_app.is_none() && !st.plan_app_lost {
        // No report named the app keys go to when the turn began (it came
        // just after): one read since names it under the same rule.
        st.plan_app = around.app_now.clone();
    }
    let (app, focus_before) = (st.plan_app.clone(), st.focus.clone());
    let text = arg_str(cmd, "text");
    let key = cmd.args.get("key").and_then(Value::as_str);
    let presses = focus_key(cmd);
    let on_mouse = ["hold", "release"].contains(&v)
        && (key == Some("mouse") || (key == Some("all") && st.rules.held.contains("mouse")));
    let typed = ["type", "el_type"].contains(&v);
    let focused = st.focused(around.client.as_ref());
    let screen: Vec<&Element> = around.screen.iter().chain(&around.offscreen).collect();
    let asks = |el: &Element| !gate::always_ask_target(el, &screen, "", true).is_empty();

    let mut targets: Vec<Element> = vec![];
    if ["click", "double"].contains(&v) && cmd.args.contains_key("x") {
        targets = around.hits(point_at(cmd, "x", "y"));
    } else if v == "drag" {
        targets = around.hits(point_at(cmd, "x2", "y2"));
    } else if on_mouse && let Some(at) = st.pointer_at {
        targets = around.hits(at);
    } else if presses || (v == "type" && spaced(text)) {
        targets = focused.clone();
    } else if v == "type" || paste(cmd) {
        // One word typed into a password, sign-in, signature or card field
        // always asks, so that field is the target even without a space to
        // press anything. A paste puts text there the same way; with focus
        // unknown it may land in any such field on the screen.
        targets = focused.iter().filter(|f| asks(f)).cloned().collect();
        if v == "press" && focused.is_empty() {
            targets.extend(
                screen
                    .iter()
                    .filter(|e| gate::text_field(e) && asks(e))
                    .map(|e| (*e).clone()),
            );
        }
    }
    if typed
        && spaced(text)
        && !st.client_stale
        && let Some(f) = &around.client
    {
        // The client says a button has focus (a dialog's default button): a
        // typed space or line break reaches it, also when the line names a
        // field. Marked as the fresh report: the gate lets typed line breaks
        // into a document's text area only on that.
        let button = !gate::focused_button(&[f]).is_empty();
        if button || has_line_break(text) {
            if !button {
                targets.retain(|t| t != f);
            }
            let mut marked = f.clone();
            marked.insert(REPORTED_FOCUS.into(), json!(true));
            targets.push(marked);
        }
    }
    let mut blind = "";
    if let Some(table) = around.table_blind {
        // This session reads the screen: a read that failed is no reason to act.
        if ["click", "double", "drag"].contains(&v)
            || (["hold", "release"].contains(&v) && matches!(key, Some("mouse" | "all")))
        {
            blind = table;
        } else if (presses || (v == "type" && spaced(text))) && targets.is_empty() {
            blind = "the focused element is unknown";
        }
    }

    // Planned state after this line.
    if ["move", "click", "double", "scroll"].contains(&v) && cmd.args.contains_key("x") {
        st.pointer_at = Some(point_at(cmd, "x", "y"));
    } else if v == "drag" {
        st.pointer_at = Some(point_at(cmd, "x2", "y2"));
    }
    if moves_focus(cmd) {
        st.client_stale = true;
        if typed && gate::leaves_field(text) {
            // A typed Tab or Escape can move focus where the brain cannot name it.
            st.focus = None;
        } else if v == "el_focus" || v == "el_type" {
            st.focus = command_element(cmd).cloned();
        } else if v == "type" {
            // Typing stays in the focused element, but Return in a search
            // field opens what it found.
            if has_line_break(text) {
                st.focus = st.focus.take().filter(|f| !is_search_field(f));
            }
        } else if ["el_press", "click", "double"].contains(&v) || presses {
            // A text field keeps focus once clicked; a button may open a
            // dialog whose default button takes it.
            let el = if v == "el_press" {
                command_element(cmd)
            } else {
                targets.first()
            };
            let returns = presses
                && keys(cmd)
                    .iter()
                    .map(String::as_str)
                    .chain(key)
                    .any(|k| RETURN_KEYS.contains(&k));
            st.focus = el
                .filter(|el| is_text(el) && !(returns && is_search_field(el)))
                .cloned();
        } else {
            st.focus = None;
        }
    }
    let hit_now = match v {
        "click" | "double" => targets.first().cloned(),
        "move" | "scroll" if cmd.args.contains_key("x") => around.hit(point_at(cmd, "x", "y")),
        _ => None,
    };
    if !keeps_app(
        cmd,
        hit_now.as_ref(),
        focus_before.as_ref(),
        held,
        around.clicks_keep_app,
    ) {
        st.plan_app = None;
        // Keys may go elsewhere: no later report names it this turn.
        st.plan_app_lost = true;
    }
    // A key line's focus as planned before it (a Delete outside a text input
    // asks). When neither the brain nor the client can name it, the text
    // input a run of editing keys is still in counts; any other line ends
    // the run.
    let mut focus = vec![];
    let run = st.edit_focus.take();
    if v == "press" || v == "hold" {
        focus = if focused.is_empty() {
            run.unwrap_or_default()
        } else {
            focused
        };
        let mut down = keys(cmd);
        down.extend(key.map(String::from));
        let mut down = crate::modes::chord_keys(&down);
        down.extend(held.iter().cloned());
        down.remove("mouse");
        if !focus.is_empty() && focus.iter().all(gate::text_input) && gate::edits_in_place(&down) {
            st.edit_focus = Some(focus.clone());
        }
    }
    Plan {
        targets,
        app,
        focus,
        blind: blind.into(),
        ..Plan::default()
    }
}

/// `keeps_app`: after this planned line, keys surely still go to the same
/// app: typing, a move or scroll onto a known element, a click on a text
/// input when clicks cannot move the keys, or a plain key while the planned
/// focus is a text input. Anything else (open, a click on a button, a
/// shortcut, a held key, a move over no known element) may send keys
/// elsewhere.
fn keeps_app(
    cmd: &Command,
    hit: Option<&Element>,
    focus: Option<&Element>,
    held: &BTreeSet<String>,
    clicks_keep_app: bool,
) -> bool {
    if held.iter().any(|k| CHORD_MODIFIERS.contains(&k.as_str())) {
        return false;
    }
    match cmd.verb.as_str() {
        "move" | "scroll" => !cmd.args.contains_key("x") || hit.is_some(),
        "wait" | "say" | "note" | "point" | "inspect" | "type" => true,
        "click" | "double" => clicks_keep_app && hit.is_some_and(is_text),
        "el_focus" | "el_type" | "el_press" => {
            clicks_keep_app && command_element(cmd).is_some_and(is_text)
        }
        "press" => {
            !keys(cmd)
                .iter()
                .any(|k| CHORD_MODIFIERS.contains(&k.as_str()))
                && focus.is_some_and(is_text)
        }
        _ => false,
    }
}

impl Session {
    /// The plan of one line, with what the session knows around it.
    pub(super) fn plan_for(
        &self,
        cmd: &Command,
        table: Option<&ElementTable>,
        st: &mut RunState,
    ) -> Plan {
        let client = self.client_focus();
        let app_now = {
            let sent = self.inner.lock().unwrap().sent_serial;
            self.reported_app(sent)
        };
        let (around, target_app) = {
            let s = self.inner.lock().unwrap();
            // `reads_tables`: a frame without a table is a failed read.
            let table_blind = (s.target_app.is_some() && s.elements.received > 0).then(|| {
                match table {
                    None => "the element table for this frame could not be read",
                    Some(t) if st.table_for.is_some_and(|seq| t.frame_seq < seq as i64) => {
                        "the element table is older than the frame, so what the line lands on is unknown"
                    }
                    Some(_) => "",
                }
            });
            let around = Around {
                screen: table
                    .map(|t| t.elements.iter().map(|(_, el)| el.clone()).collect())
                    .unwrap_or_default(),
                offscreen: table
                    .zip(s.offscreen.as_ref())
                    .filter(|(t, (id, _))| *id == t.table)
                    .map(|(_, (_, els))| els.clone())
                    .unwrap_or_default(),
                client,
                held: st.rules.held_keys(&s.held_now()),
                table_blind,
                // Keys go to the target's process whatever a click hits:
                // Background with a target app, or Private capture. In Drive
                // with Screen capture they follow the app in front.
                clicks_keep_app: s.target_app.is_some()
                    && (st.mode == "background" || s.capture_mode == "app"),
                app_now,
            };
            (around, s.target_app.clone())
        };
        let mut plan = plan_line(cmd, &around, st);
        plan.target_app = target_app;
        // The user's own request, never a task title: the model writes those
        // too (`task add`), and only the user's words can let a shut down or
        // a permission prompt ask instead of being refused.
        plan.request = Some(st.task.clone());
        plan.screen = around.screen;
        plan.offscreen = around.offscreen;
        plan
    }

    /// `client_focus`: the focused element of the target app (the frontmost
    /// app without one) from the client's last client.state `ax_focus`, as
    /// an element: role, title, and the dialog around it. Untrusted app text,
    /// read only by the safety gate. None when the report may predate the
    /// last line that moved focus: it arrived less than FOCUS_REPORT_LAG
    /// after that line ran, or its `after_cmd` names an older command (or one
    /// this session never sent).
    pub(super) fn client_focus(&self) -> Option<Element> {
        let s = self.inner.lock().unwrap();
        if let Some(moved) = s.focus_moved
            && s.state_t.is_none_or(|t| t < moved + FOCUS_REPORT_LAG)
        {
            return None;
        }
        let f = s.state.get("ax_focus")?;
        if !matches!(f, Ordered::Object(_)) {
            return None;
        }
        let after = cmd_serial(f.get("after_cmd").and_then(Ordered::as_str));
        if after < s.focus_moved_serial || after > s.serial {
            return None;
        }
        let text = |k: &str| {
            let v = f
                .get(k)
                .and_then(Ordered::as_str)
                .map(|t| Value::String(t.into()));
            freefall_lines::elements::clean_text(v.as_ref())
        };
        let role = text("role")?;
        let mut el = Element::new();
        el.insert(
            "role".into(),
            json!(role.chars().take(64).collect::<String>()),
        );
        if let Some(title) = text("title") {
            el.insert("title".into(), json!(title));
        }
        if let Some(context) = text("context") {
            el.insert("dialog".into(), json!(context));
        }
        Some(el)
    }

    /// `front_bundle`: the bundle id of the app input goes to as a turn
    /// starts.
    pub(super) fn front_bundle(&self) -> Option<String> {
        let serial = self.inner.lock().unwrap().serial;
        self.reported_app(serial)
    }

    /// `_reported_app`: the bundle id the client reports for the app input
    /// goes to (client.state `frontmost_bundle`), trusted only from a report
    /// whose focus was read after command `serial` ran; else None, and Return
    /// into a text area asks.
    fn reported_app(&self, serial: u64) -> Option<String> {
        self.client_focus()?;
        let s = self.inner.lock().unwrap();
        let bundle = s.state.get("frontmost_bundle")?.as_str()?;
        let after = s
            .state
            .get("ax_focus")?
            .get("after_cmd")
            .and_then(Ordered::as_str);
        (bundle.chars().count() <= 255 && cmd_serial(after) == serial).then(|| bundle.to_string())
    }

    /// `await_focus`: wait, briefly, for a focus report that is due: the
    /// client reports focus, the last line sent moved it, and no report
    /// counts for it yet. It only delays planning the line: the gate then
    /// decides on whatever focus is known.
    pub(super) async fn await_focus(&self, cmd: &Command, st: &RunState) {
        if st.client_stale || !needs_focus(cmd) {
            return;
        }
        let (sent, settled) = {
            let s = self.inner.lock().unwrap();
            let Some(moved) = s.focus_moved else { return };
            if s.focus_moved_serial == 0
                || s.focus_moved_serial != s.sent_serial
                || s.state.get("ax_focus").is_none()
            {
                return;
            }
            (s.sent_serial, moved + FOCUS_SETTLED)
        };
        let end = settled.min(Instant::now() + FOCUS_WAIT);
        while Instant::now() < end
            && self.client_focus().is_none()
            && self.inner.lock().unwrap().sent_serial == sent
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}
