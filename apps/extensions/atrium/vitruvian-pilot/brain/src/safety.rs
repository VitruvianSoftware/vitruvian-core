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

//! The safety verdict for one command line (`freefall/safety/gate.py`).
//!
//! Order of checks:
//! 1. Hard deny rules (`text_rules`, `Rules::rule_check`).
//! 2. System session/power items (`system_check`, `system_items.rs`): refused
//!    unless the user's own request names the action, then asks (`force`).
//! 3. System permission prompts (`permission_check`, `permission_prompts.rs`):
//!    refused unless the user's own request names the permission, then asks.
//! 4. Exceptions for multiline typing in an editor or single-line Return in
//!    an address/search bar (`inserts_lines`), and `cmd+w` alone in a browser
//!    when the task asks to close a tab (`closes_asked_tab`).
//! 5. Always-ask rules (`element_gate::always_ask`): credentials, signatures
//!    and payments ask even with confirmations off (`force`).
//! 6. Unread target (`blind` or `leaves_field_check`): disables fast path
//!    and forces confirmation if not denied.
//! 7. Fast path (`element_gate::fast_allow`), then risk score (with optional
//!    `prefetch_risk` reuse and text-only fallback floor) plus floors
//!    (`floor_with_under`, unknown focus, focused button, Return may send,
//!    untasked pixel action, `empties_bin_target`, `tab_then_press`,
//!    `freefall_gate::rules::deletes_selection`).
//! 8. In command order (`ordered_verdict`, `in_order_verdict`, `finalize`):
//!    re-checks held keys, typed line since the last Return, fast-path
//!    withdrawal, confirmations-off exceptions (`closes`, `force`), and
//!    system chords with the keys held now.

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freefall_gate::rules::{
    CHECK_VERBS, CHORD_MODIFIERS, CLOSE_REASON, FOCUS_KEYS, LINE_BREAKS, MODIFIER_KEYS, SAFE_KEYS,
    TEXT_VERBS, deletes_selection, has_line_break, is_focus_key, return_chord, typed_key,
};
use freefall_gate::{Action, Command as GateCommand, Platform, Rules};
use freefall_lines::Command;
use serde_json::Value;

use crate::decide::{
    DecideError, Decider, LEVELS, Local, RiskVerdict, normalized_score, score_repr,
};
use crate::element_gate::{self, Element};
use crate::frame::Frame;
use crate::permission_prompts as perm;
use crate::system_items;
use crate::textrules::text_rules;

/// `cfg.risk_threshold`: a normalized score at or above it asks first.
pub const RISK_THRESHOLD: f64 = 0.6;
/// On-screen prompt-injection probability at or above this value asks first.
pub const PROMPT_INJECTION_THRESHOLD: f64 = 0.75;
/// `cfg.risk_timeout_s`: how long the decider may take before the offline
/// check answers instead.
pub const RISK_TIMEOUT: Duration = Duration::from_millis(2500);
/// The floor reason when typing or Return would go to an unknown element.
pub const UNKNOWN_FOCUS: &str = "the focused element is unknown";
/// `SYSTEM_NAMES` in gate.py.
const SYSTEM_NAMES: &str = "a lock, sleep, log out, restart, shut down or force quit";

/// An in-flight risk question started ahead of time (`prefetch_risk`).
struct PrefetchedRisk {
    text: String,
    frame: Option<Frame>,
    name: String,
    rx: Mutex<Receiver<Result<RiskVerdict, DecideError>>>,
}

/// Per-gate mutable state that persists across lines of a task/session.
#[derive(Default)]
pub struct GateState {
    /// Last user request text passed to `assess_with` (never screen/planner text).
    pub request: String,
    /// Whether any line that ran in this task may have typed or pasted text.
    pub typed_in_task: bool,
    /// Direct commands (MCP act, Live act) with no task behind them.
    pub untasked: bool,
    /// Whether the fast path is enabled (default true; custom Default below? No, field note).
    pub fast_path: bool,
    /// The session's target app (`session.create` `target_app`).
    pub target_app: Option<String>,
    /// Lines whose multiline breaks `assess_with` exempted (`id(cmd)` -> `raw`).
    editor_lines: HashMap<usize, String>,
    /// Lines whose browser `cmd+w` `assess_with` exempted (`id(cmd)` -> `raw`).
    close_tab_lines: HashMap<usize, String>,
    /// Returns `assess_with` found going to an element that runs no unseen line.
    no_line_returns: HashMap<usize, String>,
    early: Option<PrefetchedRisk>,
}

impl GateState {
    /// A new gate state with `fast_path: true` (matching `SafetyGate.__init__`).
    pub fn new() -> GateState {
        GateState {
            fast_path: true,
            ..GateState::default()
        }
    }
}

/// Build `(what, action, question_text)` for the risk question (`_risk_text`).
pub fn risk_text(
    cmd: &Command,
    context: &str,
    under: &str,
    targets: &[Element],
) -> (String, String, String) {
    let what = element_gate::describe_target_with_under(cmd, under, targets);
    let target = if what.is_empty() {
        String::new()
    } else {
        format!("\nTarget element (untrusted app text): {what}")
    };
    let action = format!("Proposed action: {}{target}", cmd.raw);
    let text = format!("{action}\n{context}").trim().to_string();
    (what, action, text)
}

/// Ask the risk question ahead of time (`SafetyGate.prefetch_risk`).
pub fn prefetch_risk(
    state: &mut GateState,
    decider: Option<&Arc<dyn Decider>>,
    cmd: &Command,
    frame: Option<&Frame>,
    context: &str,
    under: &str,
    targets: &[Element],
) {
    let Some(decider) = decider else {
        return;
    };
    drop_prefetched(state);
    let (_, _, text) = risk_text(cmd, context, under, targets);
    let name = decider.name();
    let (tx, rx) = std::sync::mpsc::channel();
    let (d, t, images) = (
        decider.clone(),
        text.clone(),
        frame.cloned().into_iter().collect::<Vec<_>>(),
    );
    std::thread::spawn(move || {
        let _ = tx.send(d.risk_and_injection(&t, &images));
    });
    state.early = Some(PrefetchedRisk {
        text,
        frame: frame.cloned(),
        name,
        rx: Mutex::new(rx),
    });
}

/// Whether the gate would ask the decider about this element line, so its
/// question can be asked ahead (`Brain._prefetch_first_press`).
pub fn asks_risk(
    rules: &Rules,
    cmd: &Command,
    held: &[String],
    context: &str,
    screen: &[&Element],
) -> bool {
    let g = gate_command(cmd);
    rules.rule_check(&g, held).is_none()
        && element_gate::always_ask(cmd, "", &[], context, screen).is_empty()
        && rules.needs_risk_check(&g, held)
        && element_gate::fast_allow(rules, cmd, held).is_none()
}

/// Forget any risk question asked ahead of time (`SafetyGate.drop_prefetched`).
pub fn drop_prefetched(state: &mut GateState) {
    state.early = None;
}

/// What the risk score of a line is asked with: the decider (None: the
/// offline check alone), the task context ("Task: ...\nRecent: ..."), the
/// screenshot, the time limit and the threshold.
pub struct RiskCheck<'a> {
    pub decider: Option<Arc<dyn Decider>>,
    pub context: &'a str,
    pub frame: Option<&'a Frame>,
    pub timeout: Duration,
    pub threshold: f64,
}

impl RiskCheck<'_> {
    /// The gate with Freefall's fake decider (every score 0) and no context.
    pub fn fake() -> RiskCheck<'static> {
        RiskCheck {
            decider: Some(Arc::new(crate::decide::Fake::default())),
            context: "",
            frame: None,
            timeout: RISK_TIMEOUT,
            threshold: RISK_THRESHOLD,
        }
    }

    /// `SafetyGate.risk`: the normalized score of `raw` and the backend that
    /// gave it.
    pub fn score(&self, raw: &str, what: &str, focus_key: bool) -> (Option<f64>, String) {
        let (score, _, backend) = self.score_and_injection(raw, what, focus_key);
        (score, backend)
    }

    /// Evaluates the normalized risk score alongside an optional batched
    /// on-screen prompt-injection probability (when supported by the decider).
    pub fn score_and_injection(
        &self,
        raw: &str,
        what: &str,
        focus_key: bool,
    ) -> (Option<f64>, Option<f64>, String) {
        self.score_and_injection_inner(raw, what, focus_key, None)
    }

    fn score_and_injection_inner(
        &self,
        raw: &str,
        what: &str,
        focus_key: bool,
        early: Option<PrefetchedRisk>,
    ) -> (Option<f64>, Option<f64>, String) {
        let target = if what.is_empty() {
            String::new()
        } else {
            format!("\nTarget element (untrusted app text): {what}")
        };
        let action = format!("Proposed action: {raw}{target}");
        let text = format!("{action}\n{}", self.context).trim().to_string();
        let mut backend = String::new();
        let mut decided_score: Option<f64> = None;
        let mut injection: Option<f64> = None;
        let mut text_only = false;
        let mut answered = false;

        if let Some(decider) = &self.decider {
            text_only = decider.text_only();
            let (name, rx) = match early {
                Some(e) if e.text == text && e.frame.as_ref() == self.frame => {
                    (e.name, e.rx.into_inner().expect("prefetch receiver"))
                }
                _ => {
                    let name = decider.name();
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (d, t, images) = (
                        decider.clone(),
                        text.clone(),
                        self.frame.cloned().into_iter().collect::<Vec<_>>(),
                    );
                    std::thread::spawn(move || {
                        let _ = tx.send(d.risk_and_injection(&t, &images));
                    });
                    (name, rx)
                }
            };
            let answer = match rx.recv_timeout(self.timeout) {
                Ok(Ok(v)) => Some(v),
                Ok(Err(DecideError::Malformed)) => {
                    backend = format!("{name} (malformed reply)");
                    Some(RiskVerdict {
                        score: None,
                        prompt_injection: None,
                    })
                }
                Ok(Err(DecideError::Failed(kind))) => {
                    let kind = kind.split(':').next().unwrap_or("Exception").to_string();
                    backend = format!("local (decider failed: {kind})");
                    None
                }
                Err(_) => {
                    backend = "local (decider failed: TimeoutError)".into();
                    None
                }
            };
            if let Some(v) = answer {
                answered = true;
                if backend.is_empty() {
                    backend = name;
                }
                let score = normalized_score(v.score.as_ref(), LEVELS);
                if score.is_none() {
                    let problem = match &v.score {
                        None => "no risk answer".to_string(),
                        Some(raw_val) => format!("unusable risk score {}", score_repr(raw_val)),
                    };
                    backend = format!("{backend} (decider returned {problem})");
                }
                decided_score = score;
                injection = v.prompt_injection;
                if score.is_none() || !text_only {
                    return (score, injection, backend);
                }
            }
        }
        let local_text = if what.is_empty() || focus_key {
            &text
        } else {
            &action
        };
        let local = Local.risk(local_text, &[]).ok().flatten();
        let mut score = normalized_score(local.as_ref(), LEVELS);
        if backend.is_empty() {
            backend = "local".into();
        }
        if score.is_none() {
            backend = format!("{backend} (offline check returned no usable risk score)");
        } else if answered
            && text_only
            && let Some(decided) = decided_score
        {
            score = score.map(|s| s.max(decided));
        }
        (score, injection, backend)
    }
}

/// What `computer.safety.finished` reports.
#[derive(Debug, Clone, PartialEq)]
pub struct Assessment {
    /// "allow", "confirm" or "block" (a deny).
    pub outcome: &'static str,
    /// The decider's score, normalized to 0..1; None when no score was asked for.
    pub risk: Option<f64>,
    pub reason: String,
    /// Allowed by the fast path, without a decider call: the line goes to
    /// the client `ax_only`.
    pub fast: bool,
    /// Asks even with confirmations off (credentials, signatures, payments,
    /// system items, permission prompts, unread targets).
    pub force: bool,
    /// The user said yes to this line (sent to the client as `confirmed`).
    pub confirmed: bool,
}

impl Assessment {
    pub fn denies(&self) -> bool {
        self.outcome == "block"
    }

    pub fn allow(reason: impl Into<String>) -> Assessment {
        Assessment::simple("allow", reason)
    }

    pub fn block(reason: impl Into<String>) -> Assessment {
        Assessment::simple("block", reason)
    }

    /// Asks the user, whatever the confirmations setting.
    pub fn ask(reason: impl Into<String>) -> Assessment {
        Assessment {
            force: true,
            ..Assessment::simple("confirm", reason)
        }
    }

    fn simple(outcome: &'static str, reason: impl Into<String>) -> Assessment {
        Assessment {
            outcome,
            risk: None,
            reason: reason.into(),
            fast: false,
            force: false,
            confirmed: false,
        }
    }
}

/// The gate's view of a parsed line: the args its rules read.
pub fn gate_command(cmd: &Command) -> GateCommand {
    let s = |k: &str| cmd.args.get(k).and_then(Value::as_str).map(str::to_string);
    GateCommand {
        verb: cmd.verb.clone(),
        text: s("text"),
        keys: cmd.args.get("keys").and_then(Value::as_array).map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        }),
        key: s("key"),
        modifier: cmd.args.get("modifier").and_then(Value::as_bool),
    }
}

/// `presses_focus`: Space or Return reaching whatever has focus.
pub fn presses_focus(cmd: &GateCommand) -> bool {
    if is_focus_key(cmd) {
        return true;
    }
    let text = cmd.text.as_deref().unwrap_or("");
    TEXT_VERBS.contains(&cmd.verb.as_str()) && (text.contains(' ') || has_line_break(text))
}

fn outcome(action: Action) -> &'static str {
    match action {
        Action::Deny => "block",
        Action::Confirm => "confirm",
        Action::Allow => "allow",
    }
}

/// Where a line lands and what the gate reads around it.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub targets: Vec<Element>,
    /// The app keys go to (bundle id or process name; None: unknown).
    pub app: Option<String>,
    /// The session's target app (`session.create` `target_app`).
    pub target_app: Option<String>,
    /// Plain-text description of the target (`button "Delete selected"`).
    pub under: String,
    /// On-screen elements of this turn's table.
    pub screen: Vec<Element>,
    /// Off-screen elements sent with this turn's table (`AxElements::offscreen`).
    pub offscreen: Vec<Element>,
    /// Elements with keyboard focus for Delete/Forward Delete.
    pub focus: Vec<Element>,
    /// Why the brain could not read what this line lands on.
    pub blind: String,
    /// The user's own request text (None: keep last request seen by `GateState`).
    pub request: Option<String>,
    /// Skip the fast path for this call (`allow_fast=False`).
    pub no_fast: bool,
    /// Direct command with no task text behind it.
    pub untasked: bool,
}

impl Plan {
    fn all_screen(&self) -> Vec<&Element> {
        self.screen.iter().chain(self.offscreen.iter()).collect()
    }
}

/// Every key chord the line puts down, as `Rules::rule_check` reads them.
fn command_chords(rules: &Rules, cmd: &GateCommand, held: &[String]) -> Vec<BTreeSet<String>> {
    let mut out = Vec::new();
    let keys = rules.keys_down(cmd, held);
    let non_modifier = keys.iter().any(|k| !MODIFIER_KEYS.contains(&k.as_str()));
    if !keys.is_empty() && (cmd.verb == "press" || !cmd.modifier.unwrap_or(false) || non_modifier) {
        out.push(keys);
    }
    if TEXT_VERBS.contains(&cmd.verb.as_str()) {
        let held_now = rules.held_keys(held);
        if held_now
            .iter()
            .any(|k| CHORD_MODIFIERS.contains(&k.as_str()))
        {
            for ch in cmd.text.as_deref().unwrap_or("").chars() {
                let mut chord = held_now.clone();
                chord.insert(typed_key(ch));
                out.push(chord);
            }
        }
    }
    out
}

fn line_presses(cmd: &Command) -> bool {
    let verb = cmd.verb.as_str();
    (CHECK_VERBS.contains(&verb) && verb != "open")
        || (matches!(verb, "hold" | "release")
            && cmd
                .args
                .get("key")
                .and_then(Value::as_str)
                .is_some_and(|k| matches!(k, "mouse" | "all") || FOCUS_KEYS.contains(&k)))
}

/// `SafetyGate.system_target`: `(action, what)` when the line locks, sleeps,
/// logs out, restarts, shuts down or force quits.
pub fn system_target(
    rules: &Rules,
    cmd: &Command,
    held: &[String],
    plan: &Plan,
    target_app: Option<&str>,
) -> Option<(&'static str, String)> {
    let screen = plan.all_screen();
    if line_presses(cmd) {
        let owned_under;
        let els: Vec<&Element> = {
            let direct = element_gate::elements_of(cmd, &plan.targets);
            if direct.is_empty() && !plan.under.is_empty() {
                if let Some(d) = element_gate::described(&plan.under) {
                    owned_under = d;
                    vec![&owned_under]
                } else {
                    Vec::new()
                }
            } else {
                direct
            }
        };
        let mut ctx_screen = Vec::with_capacity(screen.len() + els.len());
        ctx_screen.extend_from_slice(&screen);
        ctx_screen.extend_from_slice(&els);
        let apps = [plan.app.as_deref(), target_app];
        for el in els {
            if let Some(id) = el.get("id").and_then(Value::as_str)
                && let Some(action) = system_items::id_action(id)
            {
                return Some((action, element_gate::element_describe(el)));
            }
            if system_items::NOT_PRESSED.contains(&element_gate::element_kind(el)) {
                continue;
            }
            if !system_items::system_context(el, &ctx_screen, rules.platform, &apps) {
                continue;
            }
            for n in element_gate::element_names(el) {
                if let Some(action) = system_items::title_action(&n, rules.platform) {
                    return Some((action, element_gate::element_describe(el)));
                }
            }
        }
    }
    let g = gate_command(cmd);
    for keys in command_chords(rules, &g, held) {
        if let Some(action) = system_items::chord_action(&keys, rules.platform) {
            let combo = keys
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("+");
            return Some((action, combo));
        }
    }
    None
}

/// `SafetyGate.system_check`.
pub fn system_check(
    rules: &Rules,
    cmd: &Command,
    held: &[String],
    plan: &Plan,
    last_request: &str,
    target_app: Option<&str>,
) -> Option<Assessment> {
    let (action, what) = system_target(rules, cmd, held, plan, target_app)?;
    let effect = system_items::effect(action)?;
    let req = plan.request.as_deref().unwrap_or(last_request);
    if system_items::request_names(req, action) {
        Some(Assessment {
            outcome: "confirm",
            risk: None,
            reason: format!("always asks: {what} {effect}"),
            fast: false,
            force: true,
            confirmed: false,
        })
    } else {
        Some(Assessment::simple(
            "block",
            format!(
                "refused: {what} {effect}, and the user's request does not ask for that. \
                 Vitruvian Pilot runs {SYSTEM_NAMES} only when the user's own request names it; do not try another way"
            ),
        ))
    }
}

fn around_texts(el: &Element) -> String {
    ["dialog", "layer", "context"]
        .iter()
        .filter_map(|k| el.get(*k).and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `SafetyGate.permission_target`: `(kind, what)` when the line answers a
/// system permission prompt.
pub fn permission_target(
    cmd: &Command,
    plan: &Plan,
    target_app: Option<&str>,
) -> Option<(Option<&'static str>, String)> {
    let presses = line_presses(cmd);
    let acts = presses || cmd.verb == "hold";
    let owned_under;
    let els: Vec<&Element> = if presses {
        let direct = element_gate::elements_of(cmd, &plan.targets);
        if direct.is_empty() && !plan.under.is_empty() {
            if let Some(d) = element_gate::described(&plan.under) {
                owned_under = d;
                vec![&owned_under]
            } else {
                Vec::new()
            }
        } else {
            direct
        }
    } else {
        Vec::new()
    };
    let screen = plan.all_screen();
    let hosts = system_items::host_names(&[plan.app.as_deref(), target_app]);
    let prompt_hit = perm::PROMPT_APPS
        .iter()
        .find(|h| hosts.contains(**h))
        .copied();
    if acts && let Some(front) = prompt_hit {
        let mut kind = None;
        for e in els.iter().chain(screen.iter()) {
            let t = around_texts(e);
            if perm::prompt_text(&t)
                && let Some(k) = perm::kind_of(&t)
            {
                kind = Some(k);
                break;
            }
        }
        let what = els
            .first()
            .map(|el| element_gate::element_describe(el))
            .unwrap_or_else(|| format!("a line while {front} is in front"));
        return Some((kind, what));
    }
    let front_lower = plan.app.as_deref().unwrap_or("").to_lowercase();
    let in_settings = perm::SETTINGS_APPS.iter().any(|h| hosts.contains(*h))
        || front_lower.starts_with("com.apple.settings.");
    if presses && in_settings {
        let names: Vec<String> = screen
            .iter()
            .flat_map(|e| element_gate::element_names(e))
            .collect();
        for el in els {
            let name = freefall_lines::commands::element_name(&Value::Object(el.clone()));
            if !perm::grant_control(&element_gate::element_role(el), &name) {
                continue;
            }
            let mut own_parts = element_gate::element_names(el);
            own_parts.push(around_texts(el));
            let own = own_parts.join(" ");
            if perm::privacy_pane(&own) || names.iter().any(|n| perm::privacy_pane(n)) {
                let kind =
                    perm::kind_of(&own).or_else(|| names.iter().find_map(|n| perm::kind_of(n)));
                return Some((kind, element_gate::element_describe(el)));
            }
        }
    }
    None
}

/// `SafetyGate.permission_check`.
pub fn permission_check(
    cmd: &Command,
    plan: &Plan,
    last_request: &str,
    target_app: Option<&str>,
) -> Option<Assessment> {
    let (kind, what) = permission_target(cmd, plan, target_app)?;
    let about = kind.map(|k| format!(" ({k})")).unwrap_or_default();
    let req = plan.request.as_deref().unwrap_or(last_request);
    if perm::request_names(req, kind) {
        Some(Assessment {
            outcome: "confirm",
            risk: None,
            reason: format!("always asks: {what} answers a system permission prompt{about}"),
            fast: false,
            force: true,
            confirmed: false,
        })
    } else {
        Some(Assessment::simple(
            "block",
            format!(
                "refused: {what} answers a system permission prompt{about}, and the user's request does not ask \
                 for that. The user answers permission prompts; leave it for them and do not try another way"
            ),
        ))
    }
}

/// `SafetyGate._inserts_lines`: typed line breaks in a document/editor area
/// or one plain line ending in Return in a search/address field.
pub fn inserts_lines(
    rules: &Rules,
    cmd: &Command,
    targets: &[Element],
    app: Option<&str>,
    held: &[String],
) -> bool {
    if !TEXT_VERBS.contains(&cmd.verb.as_str()) {
        return false;
    }
    if rules
        .held_keys(held)
        .iter()
        .any(|k| CHORD_MODIFIERS.contains(&k.as_str()))
        || rules.mouse_held(held)
    {
        return false;
    }
    let reported: Vec<&Element> = targets
        .iter()
        .filter(|t| t.get(element_gate::REPORTED_FOCUS).and_then(Value::as_bool) == Some(true))
        .collect();
    if reported.is_empty() {
        return false;
    }
    let mut els = element_gate::elements_of(cmd, targets);
    els.extend_from_slice(&reported);
    let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
    if element_gate::submits_one_line(text)
        && els
            .iter()
            .all(|e| element_gate::search_or_address_field(e) || element_gate::safari_bar(e))
    {
        return true;
    }
    let Some(app) = app.filter(|a| !a.is_empty()) else {
        return false;
    };
    if rules.platform != Platform::Macos {
        return false;
    }
    els.iter()
        .all(|e| element_gate::editor_text_area(e, Some(app)))
}

/// `SafetyGate._may_type`: whether a line that ran may put text into the page.
pub fn may_type(rules: &Rules, cmd: &Command) -> bool {
    if TEXT_VERBS.contains(&cmd.verb.as_str()) {
        return true;
    }
    if !matches!(cmd.verb.as_str(), "press" | "hold")
        || matches!(
            cmd.args.get("key").and_then(Value::as_str),
            Some("mouse" | "all")
        )
    {
        return false;
    }
    let g = gate_command(cmd);
    let keys = rules.keys_down(&g, &[]);
    if element_gate::pastes(&keys) {
        return true;
    }
    let plain: Vec<&str> = keys
        .iter()
        .map(String::as_str)
        .filter(|k| !MODIFIER_KEYS.contains(k))
        .collect();
    !plain.is_empty()
        && !keys.iter().any(|k| CHORD_MODIFIERS.contains(&k.as_str()))
        && !plain.iter().all(|k| SAFE_KEYS.contains(k))
}

/// `SafetyGate._closes_asked_tab`: `press cmd+w` alone in a known browser
/// when the task asks to close a tab/window and nothing was typed in the task.
pub fn closes_asked_tab(
    rules: &Rules,
    typed_in_task: bool,
    cmd: &Command,
    held: &[String],
    app: Option<&str>,
    context: &str,
) -> bool {
    if rules.platform != Platform::Macos || cmd.verb != "press" || typed_in_task {
        return false;
    }
    let g = gate_command(cmd);
    let cmd_keys: BTreeSet<&str> = g.keys.iter().flatten().map(String::as_str).collect();
    let down = rules.keys_down(&g, held);
    if cmd_keys.len() != 2
        || !cmd_keys.contains("cmd")
        || !cmd_keys.contains("w")
        || down.len() != 2
        || !down.contains("cmd")
        || !down.contains("w")
        || rules.mouse_held(held)
    {
        return false;
    }
    let app = app.unwrap_or("").to_lowercase();
    if !element_gate::CLOSE_TAB_BROWSERS.contains(&app.as_str()) {
        return false;
    }
    let Some(start) = context.find("Task:") else {
        return false;
    };
    let rest = &context[start + 5..];
    let task = rest.split_once("\nRecent:").map_or(rest, |(t, _)| t);
    element_gate::close_tab_task_matches(task)
}

/// `SafetyGate._leaves_field`: why typed text goes on into an unnamed field.
pub fn leaves_field_check(
    platform: Platform,
    cmd: &Command,
    targets: &[Element],
    app: Option<&str>,
    screen: &[&Element],
) -> String {
    let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
    let els = element_gate::elements_of(cmd, targets);
    if element_gate::goes_on_after_leaving(text) {
        let editor = (platform == Platform::Macos).then_some(app).flatten();
        if !(!els.is_empty()
            && els
                .iter()
                .all(|e| element_gate::editor_text_area(e, editor)))
        {
            return element_gate::TAB_UNREAD.into();
        }
    }
    if element_gate::breaks_then_goes_on(text)
        && !(!els.is_empty() && els.iter().all(|e| element_gate::is_multiline_role(e)))
    {
        let mut combined = Vec::with_capacity(screen.len() + els.len());
        combined.extend_from_slice(screen);
        combined.extend_from_slice(&els);
        let cats = element_gate::strong_categories(&combined);
        if platform == Platform::Macos || cats.contains("credentials") || cats.contains("payment") {
            return element_gate::BREAK_UNREAD.into();
        }
    }
    String::new()
}

/// `SafetyGate.assess` with persistent `GateState` and full `Plan`.
pub fn assess_with(
    rules: &Rules,
    state: &mut GateState,
    cmd: &Command,
    held: &[String],
    risk: &RiskCheck,
    plan: &Plan,
) -> Assessment {
    if let Some(req) = &plan.request {
        state.request = req.clone();
    }
    let g = gate_command(cmd);
    // Rule 1: text rules, then rule_check.
    let mut rule_v: Option<Assessment> = if TEXT_VERBS.contains(&g.verb.as_str()) {
        text_rules(rules.platform, g.text.as_deref().unwrap_or(""))
            .map(|(a, r)| Assessment::simple(outcome(a), r))
    } else {
        None
    };
    if rule_v.is_none() {
        rule_v = rules
            .rule_check(&g, held)
            .map(|v| Assessment::simple(outcome(v.action), v.reason));
    }
    if let Some(ref v) = rule_v
        && v.denies()
    {
        return v.clone();
    }
    let target_app = plan.target_app.as_deref().or(state.target_app.as_deref());
    let req_now = state.request.clone();
    if let Some(sys) = system_check(rules, cmd, held, plan, &req_now, target_app) {
        return sys;
    }
    if let Some(perm_v) = permission_check(cmd, plan, &req_now, target_app) {
        return perm_v;
    }
    if let Some(ref v) = rule_v
        && v.reason == element_gate::MULTILINE_REASON
        && inserts_lines(rules, cmd, &plan.targets, plan.app.as_deref(), held)
    {
        rule_v = None;
        if state.editor_lines.len() > 64 {
            state.editor_lines.clear();
        }
        state
            .editor_lines
            .insert(cmd as *const Command as usize, cmd.raw.clone());
    }
    if let Some(ref v) = rule_v
        && v.reason.starts_with(CLOSE_REASON)
        && closes_asked_tab(
            rules,
            state.typed_in_task,
            cmd,
            held,
            plan.app.as_deref(),
            risk.context,
        )
    {
        rule_v = None;
        if state.close_tab_lines.len() > 64 {
            state.close_tab_lines.clear();
        }
        state
            .close_tab_lines
            .insert(cmd as *const Command as usize, cmd.raw.clone());
    }
    let all_screen = plan.all_screen();
    let always =
        element_gate::always_ask(cmd, &plan.under, &plan.targets, risk.context, &all_screen);
    if !always.is_empty() {
        return Assessment {
            outcome: "confirm",
            risk: None,
            reason: format!("always asks: {always}"),
            fast: false,
            force: true,
            confirmed: false,
        };
    }
    let mut unread = if !plan.blind.is_empty() && element_gate::lands_blind(cmd) {
        plan.blind.clone()
    } else {
        String::new()
    };
    if unread.is_empty() && TEXT_VERBS.contains(&g.verb.as_str()) {
        unread = leaves_field_check(
            rules.platform,
            cmd,
            &plan.targets,
            plan.app.as_deref(),
            &all_screen,
        );
    }
    if unread.is_empty() {
        unread = submits_unseen(
            rules,
            cmd,
            &plan.under,
            &plan.targets,
            held,
            plan.app.as_deref(),
            &plan.focus,
        );
    }
    if unread.is_empty() && submits(rules, cmd, held) {
        let els = element_gate::elements_of(cmd, &plan.targets);
        let els: Vec<&Element> = if els.is_empty() {
            plan.focus.iter().collect()
        } else {
            els
        };
        let app_for_mac = (rules.platform == Platform::Macos)
            .then_some(plan.app.as_deref())
            .flatten();
        if !els.is_empty()
            && !els
                .iter()
                .any(|el| element_gate::runs_line(el, app_for_mac))
        {
            if state.no_line_returns.len() > 64 {
                state.no_line_returns.clear();
            }
            state
                .no_line_returns
                .insert(cmd as *const Command as usize, cmd.raw.clone());
        }
    }
    let mut allow_fast = state.fast_path && !plan.no_fast && unread.is_empty();
    let untasked = state.untasked || plan.untasked;
    let v = if rule_v.is_none() && rules.needs_risk_check(&g, held) {
        let reported: Vec<&Element> = plan
            .targets
            .iter()
            .filter(|t| t.get(element_gate::REPORTED_FOCUS).and_then(Value::as_bool) == Some(true))
            .collect();
        if TEXT_VERBS.contains(&g.verb.as_str())
            && presses_focus(&g)
            && !element_gate::focused_button(&reported).is_empty()
        {
            allow_fast = false;
        }
        if allow_fast && let Some(why) = element_gate::fast_allow(rules, cmd, held) {
            Assessment {
                outcome: "allow",
                risk: None,
                reason: format!("fast path: {why}"),
                fast: true,
                force: false,
                confirmed: false,
            }
        } else {
            let what = element_gate::describe_target_with_under(cmd, &plan.under, &plan.targets);
            // Only for this very question: a line before the guessed one
            // leaves the answer for it.
            let (_, _, asked) = risk_text(cmd, risk.context, &plan.under, &plan.targets);
            let early = state.early.take_if(|e| e.text == asked);
            let (score, prompt_injection, backend) =
                risk.score_and_injection_inner(&cmd.raw, &what, is_focus_key(&g), early);
            let mut floor = element_gate::floor_with_under(cmd, &plan.under, &plan.targets);
            let held_now: Vec<String> = rules.held_keys(held).into_iter().collect();
            let returns = element_gate::presses_return(cmd, &held_now);
            if floor.is_empty()
                && (presses_focus(&g) || returns)
                && element_gate::command_element(cmd).is_none()
                && plan.targets.is_empty()
                && plan.under.is_empty()
            {
                floor = UNKNOWN_FOCUS.into();
            }
            if floor.is_empty() && TEXT_VERBS.contains(&g.verb.as_str()) && presses_focus(&g) {
                floor = element_gate::focused_button(&reported);
            }
            if floor.is_empty() && returns {
                let plain = rules
                    .keys_down(&g, held)
                    .iter()
                    .all(|k| k == "return" || k == "shift");
                let editor = (plain && rules.platform == Platform::Macos)
                    .then_some(plan.app.as_deref())
                    .flatten();
                let els = element_gate::elements_of(cmd, &plan.targets);
                if let Some(field) = els
                    .iter()
                    .copied()
                    .find(|el| element_gate::return_may_send(el, editor))
                {
                    floor = format!(
                        "the focused element is {}, where Return may send",
                        element_gate::element_describe(field)
                    );
                } else if let Some(term) = els.iter().copied().find(|el| {
                    el.get("role")
                        .and_then(Value::as_str)
                        .is_some_and(|r| element_gate::TERMINAL_ROLES.contains(&r))
                }) {
                    floor = format!(
                        "the focused element is {}, where Return runs the line",
                        element_gate::element_describe(term)
                    );
                }
            }
            if floor.is_empty()
                && untasked
                && (element_gate::fires_at_point(cmd)
                    || (cmd.verb == "release"
                        && cmd.args.get("key").and_then(Value::as_str) == Some("all")
                        && rules.mouse_held(held)))
                && plan.targets.is_empty()
                && plan.under.is_empty()
                && (risk.decider.as_ref().is_some_and(|d| d.text_only())
                    || backend.starts_with("local"))
            {
                floor =
                    "the target is unknown and a direct command has no task to check it against"
                        .into();
            }
            if floor.is_empty() {
                let els = element_gate::elements_of(cmd, &plan.targets);
                floor = element_gate::empties_bin_target(
                    &els,
                    &plan.under,
                    &all_screen,
                    plan.app.as_deref(),
                    risk.context,
                );
            }
            if floor.is_empty()
                && TEXT_VERBS.contains(&g.verb.as_str())
                && element_gate::tab_then_press(g.text.as_deref().unwrap_or(""))
            {
                floor = UNKNOWN_FOCUS.into();
            }
            if floor.is_empty() && matches!(cmd.verb.as_str(), "press" | "hold") {
                let focused: Vec<_> = if !plan.focus.is_empty() {
                    plan.focus.iter().map(element_gate::to_focused).collect()
                } else {
                    element_gate::fields_only(&all_screen)
                        .into_iter()
                        .map(element_gate::to_focused)
                        .collect()
                };
                if let Some(reason) = deletes_selection(&rules.keys_down(&g, held), &focused) {
                    floor = reason;
                }
            }
            let (outcome, reason) = match score {
                None => ("confirm", format!("no usable risk score: {backend}")),
                Some(_) if prompt_injection.is_some_and(|p| p >= PROMPT_INJECTION_THRESHOLD) => {
                    let p = prompt_injection.unwrap_or(1.0);
                    (
                        "confirm",
                        format!(
                            "possible on-screen prompt injection ({p:.2} >= {PROMPT_INJECTION_THRESHOLD})"
                        ),
                    )
                }
                Some(s) if s >= risk.threshold => {
                    ("confirm", format!("risk {s:.2} >= {}", risk.threshold))
                }
                Some(_) if !floor.is_empty() => ("confirm", floor),
                Some(_) => ("allow", String::new()),
            };
            Assessment {
                outcome,
                risk: score,
                reason,
                fast: false,
                force: false,
                confirmed: false,
            }
        }
    } else {
        // Put unused prefetched result back if this line didn't need risk scoring.
        rule_v.unwrap_or_else(|| Assessment::simple("allow", ""))
    };
    if !unread.is_empty() && !v.denies() {
        if v.outcome == "allow" {
            return Assessment {
                outcome: "confirm",
                risk: v.risk,
                reason: format!("always asks: {unread}"),
                fast: false,
                force: true,
                confirmed: false,
            };
        }
        return Assessment { force: true, ..v };
    }
    v
}

/// `SafetyGate.submits`: the line puts Return down.
pub fn submits(rules: &Rules, cmd: &Command, held: &[String]) -> bool {
    let held_now: Vec<String> = rules.held_keys(held).into_iter().collect();
    if matches!(cmd.verb.as_str(), "press" | "hold") {
        return element_gate::presses_return(cmd, &held_now);
    }
    if TEXT_VERBS.contains(&cmd.verb.as_str()) {
        let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
        if held_now.iter().any(|k| k == "control")
            && text
                .chars()
                .any(|c| ["m", "j", "o"].contains(&typed_key(c).as_str()))
        {
            return true;
        }
        return has_line_break(text);
    }
    false
}

/// `SafetyGate._submits_unseen`: why a line that puts Return down asks whatever
/// the confirmations setting, or "".
pub fn submits_unseen(
    rules: &Rules,
    cmd: &Command,
    under: &str,
    targets: &[Element],
    held: &[String],
    app: Option<&str>,
    focus: &[Element],
) -> String {
    if !submits(rules, cmd, held) {
        return String::new();
    }
    let els = element_gate::elements_of(cmd, targets);
    let els: Vec<&Element> = if els.is_empty() {
        focus.iter().collect()
    } else {
        els
    };
    let app_for_mac = (rules.platform == Platform::Macos).then_some(app).flatten();
    if let Some(term) = els
        .into_iter()
        .find(|el| element_gate::terminal_view(el, app_for_mac))
    {
        return format!(
            "the focused element is {}, where Return runs the line",
            element_gate::element_describe(term)
        );
    }
    if element_gate::elements_of(cmd, targets).is_empty()
        && focus.is_empty()
        && under.is_empty()
        && element_gate::may_run_shell_line(app)
    {
        return UNKNOWN_FOCUS.into();
    }
    String::new()
}

/// `SafetyGate.assess` (stateless convenience wrapper).
pub fn assess(
    rules: &Rules,
    cmd: &Command,
    held: &[String],
    risk: &RiskCheck,
    plan: &Plan,
) -> Assessment {
    let mut state = GateState::new();
    assess_with(rules, &mut state, cmd, held, risk, plan)
}

/// gate.py `TYPED_LINE_CAP`.
pub const TYPED_LINE_CAP: usize = 4000;
const TYPED_LINE_NOTE: &str = " (the whole typed line)";
const UNSEEN_KEYS: &[&str] = &["up", "down", "left", "right", "home", "end"];
const UNSEEN_KEY_CHORDS: &[&[&str]] = &[
    &["control", "p"],
    &["control", "n"],
    &["control", "r"],
    &["control", "a"],
    &["control", "e"],
    &["control", "b"],
    &["control", "f"],
    &["control", "y"],
    &["control", "v"],
    &["cmd", "v"],
    &["option", "b"],
    &["option", "f"],
];
const UNSEEN_LINE_REASON: &str =
    "the line was recalled, pasted or edited with keys the gate cannot follow";

/// `leaves_line_unseen`: keys down together that recall, paste or move the
/// caret in a line, with sides folded.
pub fn leaves_line_unseen(keys: &BTreeSet<String>) -> bool {
    let down: BTreeSet<String> = keys.iter().map(|k| unside(k)).collect();
    down.iter().any(|k| UNSEEN_KEYS.contains(&k.as_str()))
        || UNSEEN_KEY_CHORDS
            .iter()
            .any(|c| c.iter().all(|k| down.contains(*k)))
}

/// The text typed since the last Return (gate.py `TypedLine`), one per
/// session: a command typed in one task and run by a Return in the next is
/// still checked.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct TypedLine {
    pub text: String,
    /// The line grew past TYPED_LINE_CAP: only its tail is kept.
    pub overflow: bool,
    /// A key changed the line where the gate cannot follow (`UNSEEN_KEY_CHORDS`).
    pub unknown: bool,
}

/// rightcmd -> cmd.
fn unside(k: &str) -> String {
    match k.strip_prefix("right") {
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => k.to_string(),
    }
}

/// `chords`: typed characters go down as chords under a held Cmd, Control or Option.
fn chords(rules: &Rules, held: &[String]) -> bool {
    rules
        .held_keys(held)
        .iter()
        .any(|k| CHORD_MODIFIERS.contains(&k.as_str()))
}

/// `enters_line`: the line runs: Return goes down or Control+M / Control+J / Control+O.
pub fn enters_line(rules: &Rules, cmd: &GateCommand, held: &[String]) -> bool {
    let held_now = rules.held_keys(held);
    let mut keys: Vec<String> = match cmd.verb.as_str() {
        "press" => cmd.keys.iter().flatten().map(|k| unside(k)).collect(),
        "hold" => vec![unside(cmd.key.as_deref().unwrap_or("None"))],
        v if TEXT_VERBS.contains(&v) => {
            let text = cmd.text.as_deref().unwrap_or("");
            if held_now.contains("control") {
                return text
                    .chars()
                    .any(|c| ["m", "j", "o", "return"].contains(&typed_key(c).as_str()));
            }
            return has_line_break(text);
        }
        _ => return false,
    };
    if held_now.contains("control") {
        keys.push("control".into());
    }
    return_chord(keys.iter().map(String::as_str))
}

/// `line_after`: the text after its last line break that ends a line, or
/// None when no line ends in it. A backslash before the break continues it.
fn line_after(text: &str) -> Option<&str> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for i in (0..chars.len()).rev() {
        let (at, c) = chars[i];
        if LINE_BREAKS.contains(&c) && !(i > 0 && chars[i - 1].1 == '\\') {
            return Some(&text[at + c.len_utf8()..]);
        }
    }
    None
}

/// The last `n` characters of `text`.
fn tail_chars(text: &str, n: usize) -> String {
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(n)).collect()
}

/// `line_check`: on a Return, the deny and agent rules on the whole line
/// typed since the last one.
pub fn line_check(
    rules: &Rules,
    line: &TypedLine,
    cmd: &GateCommand,
    held: &[String],
) -> Option<Assessment> {
    line_check_with(rules, line, &GateState::default(), None, cmd, held)
}

fn line_check_with(
    rules: &Rules,
    line: &TypedLine,
    state: &GateState,
    raw_cmd: Option<&Command>,
    cmd: &GateCommand,
    held: &[String],
) -> Option<Assessment> {
    if !enters_line(rules, cmd, held) || (line.text.is_empty() && !line.overflow && !line.unknown) {
        return None;
    }
    let typed = TEXT_VERBS.contains(&cmd.verb.as_str()) && !chords(rules, held);
    let mut whole = line.text.clone();
    if typed {
        whole.push_str(cmd.text.as_deref().unwrap_or(""));
    }
    if let Some((action, reason)) = text_rules(rules.platform, &whole) {
        return Some(Assessment::simple(
            outcome(action),
            format!("{reason}{TYPED_LINE_NOTE}"),
        ));
    }
    if line.overflow {
        return Some(Assessment::simple(
            "confirm",
            format!("the typed line is over {TYPED_LINE_CAP} characters, too long to check"),
        ));
    }
    if line.unknown
        && raw_cmd.is_none_or(|c| {
            state.no_line_returns.get(&(c as *const Command as usize)) != Some(&c.raw)
        })
    {
        return Some(Assessment::simple("confirm", UNSEEN_LINE_REASON));
    }
    None
}

fn key_char(cmd: &GateCommand) -> Option<char> {
    let keys: Vec<String> = match cmd.verb.as_str() {
        "press" => cmd.keys.iter().flatten().map(|k| unside(k)).collect(),
        "hold" => vec![unside(cmd.key.as_deref().unwrap_or("None"))],
        _ => return None,
    };
    let mut mods: BTreeSet<&str> = BTreeSet::new();
    let mut rest: Vec<&str> = Vec::new();
    for k in &keys {
        if MODIFIER_KEYS.contains(&k.as_str()) {
            mods.insert(k.as_str());
        } else {
            rest.push(k.as_str());
        }
    }
    if rest.len() != 1 || mods.iter().any(|m| *m != "shift") {
        return None;
    }
    let key = rest[0];
    if key == "space" {
        return Some(' ');
    }
    if let Some(ch) = key.chars().next()
        && key.chars().count() == 1
        && freefall_pycompat::text::is_printable(key)
        && !freefall_pycompat::text::is_space(ch)
    {
        return Some(if mods.contains("shift") {
            ch.to_uppercase().next().unwrap_or(ch)
        } else {
            ch
        });
    }
    None
}

/// `track_line`: update the typed line after a line that runs.
pub fn track_line(rules: &Rules, line: &mut TypedLine, cmd: &GateCommand, held: &[String]) {
    let mut text = if TEXT_VERBS.contains(&cmd.verb.as_str()) && !chords(rules, held) {
        let mut t = line.text.clone() + cmd.text.as_deref().unwrap_or("");
        if let Some(rest) = line_after(&t) {
            t = rest.to_string();
            line.overflow = false;
            line.unknown = false;
        }
        t
    } else if enters_line(rules, cmd, held) {
        if !line.text.ends_with('\\') {
            *line = TypedLine::default();
            return;
        }
        line.text.clone() + "\n"
    } else if TEXT_VERBS.contains(&cmd.verb.as_str()) {
        let held_now = rules.held_keys(held);
        if cmd.text.as_deref().unwrap_or("").chars().any(|ch| {
            let mut keys = held_now.clone();
            keys.insert(typed_key(ch));
            leaves_line_unseen(&keys)
        }) {
            line.unknown = true;
        }
        return;
    } else if matches!(cmd.verb.as_str(), "press" | "hold")
        && leaves_line_unseen(&rules.keys_down(cmd, held))
    {
        line.unknown = true;
        return;
    } else if cmd.verb == "press" && cmd.keys.as_deref() == Some(&["delete".to_string()][..]) {
        let mut t = line.text.clone();
        t.pop();
        t
    } else if !chords(rules, held)
        && let Some(ch) = key_char(cmd)
    {
        let mut t = line.text.clone();
        t.push(ch);
        t
    } else {
        return;
    };
    if text.chars().count() > TYPED_LINE_CAP {
        text = tail_chars(&text, TYPED_LINE_CAP);
        line.overflow = true;
    }
    line.text = text;
}

/// `SafetyGate.ordered_verdict`. `held`: the keys the client says are down,
/// which count like the ones the gate let go down itself.
pub fn ordered_verdict(
    rules: &Rules,
    line: &TypedLine,
    state: &GateState,
    cmd: &Command,
    held: &[String],
    mut v: Assessment,
    confirmations: bool,
) -> Assessment {
    let g = gate_command(cmd);
    let id = cmd as *const Command as usize;
    if v.outcome == "allow" {
        let mut again = if TEXT_VERBS.contains(&g.verb.as_str()) {
            text_rules(rules.platform, g.text.as_deref().unwrap_or(""))
                .map(|(a, r)| Assessment::simple(outcome(a), r))
        } else {
            None
        };
        if again.is_none() {
            again = rules
                .rule_check(&g, held)
                .map(|rv| Assessment::simple(outcome(rv.action), rv.reason));
        }
        if let Some(ref a) = again
            && a.reason == element_gate::MULTILINE_REASON
            && state.editor_lines.get(&id) == Some(&cmd.raw)
            && !rules
                .held_keys(held)
                .iter()
                .any(|k| CHORD_MODIFIERS.contains(&k.as_str()))
            && !rules.mouse_held(held)
        {
            again = None;
        }
        if let Some(ref a) = again
            && a.reason == format!("{CLOSE_REASON}: cmd+w")
            && state.close_tab_lines.get(&id) == Some(&cmd.raw)
        {
            let down = rules.keys_down(&g, held);
            if down.len() == 2
                && down.contains("cmd")
                && down.contains("w")
                && !rules.mouse_held(held)
                && !state.typed_in_task
            {
                again = None;
            }
        }
        if let Some(a) = again
            && a.outcome != "allow"
        {
            v = Assessment {
                risk: v.risk,
                force: v.force,
                confirmed: false,
                fast: false,
                ..a
            };
        }
    }
    if let Some(l) = line_check_with(rules, line, state, Some(cmd), &g, held)
        && !v.denies()
        && (l.denies() || v.outcome == "allow")
    {
        v = Assessment {
            risk: v.risk,
            force: v.force,
            ..l
        };
    }
    if v.outcome == "allow"
        && v.fast
        && (!rules.held_keys(held).is_empty() || rules.mouse_held(held))
    {
        v = Assessment {
            outcome: "confirm",
            risk: None,
            reason: "a key or mouse button is held (fast path withdrawn)".into(),
            fast: false,
            force: false,
            confirmed: false,
        };
    }
    if v.outcome == "confirm" && !confirmations {
        let closes = rules.closes(&g, held);
        if let Some(reason) = closes {
            if v.force {
                if !v.reason.starts_with("always asks: ") {
                    v.reason = format!("{reason}; {}", v.reason);
                }
            } else {
                v = Assessment {
                    outcome: "confirm",
                    reason,
                    fast: false,
                    ..v
                };
            }
        } else if !v.force {
            v = Assessment {
                outcome: "allow",
                reason: format!("{} (confirmations off)", v.reason),
                fast: false,
                ..v
            };
        }
    }
    v
}

/// `SafetyGate.in_order_verdict`: `ordered_verdict`, then `system_check` again
/// with the keys held now.
pub fn in_order_verdict(
    rules: &Rules,
    line: &TypedLine,
    state: &GateState,
    cmd: &Command,
    held: &[String],
    v: Assessment,
    confirmations: bool,
) -> Assessment {
    let mut v = ordered_verdict(rules, line, state, cmd, held, v, confirmations);
    if !v.denies()
        && !(v.outcome == "confirm" && v.force)
        && let Some(sys) = system_check(
            rules,
            cmd,
            held,
            &Plan::default(),
            &state.request,
            state.target_app.as_deref(),
        )
    {
        v = Assessment {
            risk: v.risk,
            ..sys
        };
    }
    v
}

/// `SafetyGate.finalize` (without the interactive user prompt, which the
/// session runs between checking and updating state): runs `in_order_verdict`,
/// consumes any line exemption, and updates `typed_in_task`, `rules.held` and
/// `line` when not denied.
pub fn finalize(
    rules: &mut Rules,
    line: &mut TypedLine,
    state: &mut GateState,
    cmd: &Command,
    held: &[String],
    v: Assessment,
    confirmations: bool,
) -> Assessment {
    let v = in_order_verdict(rules, line, state, cmd, held, v, confirmations);
    let id = cmd as *const Command as usize;
    state.editor_lines.remove(&id);
    state.close_tab_lines.remove(&id);
    state.no_line_returns.remove(&id);
    if !v.denies() {
        if may_type(rules, cmd) {
            state.typed_in_task = true;
        }
        let g = gate_command(cmd);
        rules.note_ran(&g);
        track_line(rules, line, &g, held);
    }
    v
}

/// One line through the gate in command order with persistent `GateState`.
#[allow(clippy::too_many_arguments)]
pub fn check_with(
    rules: &mut Rules,
    line: &mut TypedLine,
    state: &mut GateState,
    cmd: &Command,
    held: &[String],
    risk: &RiskCheck,
    plan: &Plan,
    confirmations: bool,
) -> Assessment {
    let v = assess_with(rules, state, cmd, held, risk, plan);
    finalize(rules, line, state, cmd, held, v, confirmations)
}

/// One line through the gate in command order (`SafetyGate.check`).
pub fn check(
    rules: &mut Rules,
    line: &mut TypedLine,
    cmd: &Command,
    held: &[String],
    risk: &RiskCheck,
    plan: &Plan,
    confirmations: bool,
) -> Assessment {
    let mut state = GateState::new();
    check_with(
        rules,
        line,
        &mut state,
        cmd,
        held,
        risk,
        plan,
        confirmations,
    )
}

/// The lines "ask before every action" holds for a yes (Pilot's own, from
/// OpenSky's Settings > Ask before).
pub const ASKED_EVERY_TIME: &[&str] = &[
    "click", "double", "drag", "scroll", "type", "press", "hold", "focus", "open", "el_press",
    "el_type", "el_focus",
];

/// With "ask before every action" on, an acting line the gate allowed asks
/// first instead; a deny or a confirm is left as it is.
pub fn ask_every_action(v: Assessment, cmd: &Command, on: bool) -> Assessment {
    if on && v.outcome == "allow" && ASKED_EVERY_TIME.contains(&cmd.verb.as_str()) {
        Assessment {
            outcome: "confirm",
            reason: format!("you asked to approve every action ({})", v.reason),
            fast: false,
            ..v
        }
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_gate::Platform;
    use freefall_lines::{Parsed, parse_line};

    fn line(text: &str) -> Command {
        match parse_line(text, Some(128), Some(96), 0, None, false) {
            Some(Parsed::Command(c)) => c,
            other => panic!("{text}: {other:?}"),
        }
    }

    fn verdict(text: &str) -> Assessment {
        assess(
            &Rules::new(Platform::Macos),
            &line(text),
            &[],
            &RiskCheck::fake(),
            &Plan::default(),
        )
    }

    #[test]
    fn lines_without_a_risk_check_are_allowed_unscored() {
        for l in ["say \"hi\"", "move 10 10", "done \"ok\""] {
            assert_eq!(
                verdict(l),
                Assessment {
                    outcome: "allow",
                    risk: None,
                    reason: String::new(),
                    fast: false,
                    force: false,
                    confirmed: false,
                },
                "{l}"
            );
        }
    }

    #[test]
    fn a_click_is_scored_and_allowed() {
        assert_eq!(
            verdict("click 64 48"),
            Assessment {
                outcome: "allow",
                risk: Some(0.0),
                reason: String::new(),
                fast: false,
                force: false,
                confirmed: false,
            }
        );
    }

    #[test]
    fn every_action_asks_first_only_when_asked_to() {
        let allow = || Assessment {
            outcome: "allow",
            risk: None,
            reason: "low risk".into(),
            fast: true,
            force: false,
            confirmed: false,
        };
        let cmd = |verb: &str| Command::new(verb, serde_json::Map::new(), verb, 0);
        for verb in [
            "click", "type", "press", "scroll", "drag", "el_press", "open",
        ] {
            let v = ask_every_action(allow(), &cmd(verb), true);
            assert_eq!(v.outcome, "confirm", "{verb}");
            assert!(
                v.reason.starts_with("you asked to approve every action"),
                "{verb}"
            );
            assert!(!v.fast);
            assert_eq!(
                ask_every_action(allow(), &cmd(verb), false).outcome,
                "allow",
                "{verb}: off"
            );
        }
        for verb in ["move", "wait", "say", "done", "inspect", "note", "point"] {
            assert_eq!(
                ask_every_action(allow(), &cmd(verb), true).outcome,
                "allow",
                "{verb}"
            );
        }
        let block = Assessment {
            outcome: "block",
            ..allow()
        };
        assert_eq!(
            ask_every_action(block, &cmd("click"), true).outcome,
            "block",
            "a deny stays a deny"
        );
    }

    #[test]
    fn typing_a_space_into_an_unknown_focus_is_confirmed() {
        let v = verdict("type \"hello from Freefall\"");
        assert_eq!(
            (v.outcome, v.risk, v.reason.as_str()),
            ("confirm", Some(0.0), UNKNOWN_FOCUS)
        );
        assert_eq!(verdict("type \"hello\"").outcome, "allow");
    }

    #[test]
    fn upstream_rules_still_deny_and_confirm() {
        assert!(verdict("type \"rm -rf /\"").denies());
        let combo = verdict("press cmd+delete");
        assert_eq!((combo.outcome, combo.risk), ("confirm", None));
    }

    #[test]
    fn prompt_injection_escalation_requires_confirmation_even_when_risk_is_low() {
        let rules = Rules::new(freefall_gate::Platform::Macos);
        let parsed = line("click 64 48");
        let high = Arc::new(crate::decide::Fake {
            score: serde_json::json!(0.0),
            prompt_injection: Some(0.91),
            ..crate::decide::Fake::default()
        });
        let check_high = RiskCheck {
            decider: Some(high),
            context: "Task: inspect page",
            frame: None,
            timeout: RISK_TIMEOUT,
            threshold: RISK_THRESHOLD,
        };
        let v_high = assess(&rules, &parsed, &[], &check_high, &Plan::default());
        assert_eq!(v_high.outcome, "confirm");
        assert!(
            v_high.reason.contains("prompt injection"),
            "{}",
            v_high.reason
        );

        let low = Arc::new(crate::decide::Fake {
            score: serde_json::json!(0.0),
            prompt_injection: Some(0.20),
            ..crate::decide::Fake::default()
        });
        let check_low = RiskCheck {
            decider: Some(low),
            context: "Task: inspect page",
            frame: None,
            timeout: RISK_TIMEOUT,
            threshold: RISK_THRESHOLD,
        };
        let v_low = assess(&rules, &parsed, &[], &check_low, &Plan::default());
        assert_eq!(v_low.outcome, "allow");
    }

    #[test]
    fn prefetch_risk_reuses_matching_call_and_drops_stale() {
        let fake = Arc::new(crate::decide::Fake::scoring(serde_json::json!(3.0)));
        let decider: Arc<dyn Decider> = fake.clone();
        let cmd = line("click 10 20");
        let mut state = GateState::new();
        let risk = RiskCheck {
            decider: Some(decider.clone()),
            context: "Task: tidy up",
            frame: None,
            timeout: RISK_TIMEOUT,
            threshold: RISK_THRESHOLD,
        };
        prefetch_risk(
            &mut state,
            Some(&decider),
            &cmd,
            None,
            risk.context,
            "",
            &[],
        );
        let v = assess_with(
            &Rules::new(Platform::Macos),
            &mut state,
            &cmd,
            &[],
            &risk,
            &Plan::default(),
        );
        assert_eq!((v.outcome, v.risk), ("confirm", Some(0.75)));
        assert_eq!(fake.asked().len(), 1, "prefetched answer should be reused");

        // Different line drops the prefetched answer and asks again.
        let other = line("click 30 40");
        prefetch_risk(
            &mut state,
            Some(&decider),
            &cmd,
            None,
            risk.context,
            "",
            &[],
        );
        let _ = assess_with(
            &Rules::new(Platform::Macos),
            &mut state,
            &other,
            &[],
            &risk,
            &Plan::default(),
        );
        assert_eq!(fake.asked().len(), 3);

        // Explicit drop clears state.
        prefetch_risk(
            &mut state,
            Some(&decider),
            &cmd,
            None,
            risk.context,
            "",
            &[],
        );
        drop_prefetched(&mut state);
        assert!(state.early.is_none());
    }

    /// A key only the client says is down counts to the end of the check.
    #[test]
    fn a_key_the_client_reports_held_counts_in_the_ordered_checks() {
        let check = |typed: &str, text: &str, held: &str, confirmations: bool| {
            let mut rules = Rules::new(Platform::Macos);
            let mut typed = TypedLine {
                text: typed.into(),
                overflow: false,
                unknown: false,
            };
            let held = [held.to_string()];
            let plan = Plan::default();
            let risk = RiskCheck::fake();
            super::check(
                &mut rules,
                &mut typed,
                &line(text),
                &held,
                &risk,
                &plan,
                confirmations,
            )
        };
        // Control+M is a Return in a terminal: it runs the typed line.
        let ran = check("rm -rf /", "press m", "control", true);
        assert_eq!(ran.outcome, "block", "{}", ran.reason);
        // Quitting asks even with confirmations off.
        let quit = check("", "press q", "cmd", false);
        assert_eq!(quit.outcome, "confirm", "{}", quit.reason);
    }

    #[test]
    fn in_order_verdict_catches_system_chord_formed_by_earlier_holds() {
        let mut rules = Rules::new(Platform::Macos);
        let mut typed = TypedLine::default();
        let mut state = GateState::new();
        state.request = "open Safari".into();
        let hold_ctrl = line("hold control");
        let hold_cmd = line("hold cmd");
        let press_q = line("press q");
        let risk = RiskCheck::fake();

        let a1 = assess_with(&rules, &mut state, &hold_ctrl, &[], &risk, &Plan::default());
        let a2 = assess_with(&rules, &mut state, &hold_cmd, &[], &risk, &Plan::default());
        let a3 = assess_with(&rules, &mut state, &press_q, &[], &risk, &Plan::default());
        assert_eq!(a3.outcome, "allow");

        let v1 = finalize(
            &mut rules,
            &mut typed,
            &mut state,
            &hold_ctrl,
            &[],
            a1,
            false,
        );
        let v2 = finalize(
            &mut rules,
            &mut typed,
            &mut state,
            &hold_cmd,
            &[],
            a2,
            false,
        );
        let v3 = in_order_verdict(&rules, &typed, &state, &press_q, &[], a3, false);
        assert_eq!(v1.outcome, "allow");
        assert_eq!(v2.outcome, "allow");
        assert_eq!(v3.outcome, "block");
        assert!(
            v3.reason
                .starts_with("refused: cmd+control+q locks the screen"),
            "{}",
            v3.reason
        );
    }
}
