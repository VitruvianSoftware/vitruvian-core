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

//! The safety verdict for one command line, in dry-run.
//!
//! Python's `WireGate` (`freefall/server/dispatch.py`, `freefall/safety/gate.py`)
//! decides, for each line: deny, confirm or allow. Upstream already ported
//! its pure rules to Rust (`freefall_gate`: hard deny on typed text, the
//! always-confirm key combinations, which commands get a risk score); this
//! module adds the part of the decision the dry-run demo reaches:
//!
//! 1. Rules 1 and 2 (`Rules::rule_check`): a deny or confirm, with no risk score.
//! 2. No risk check needed (`Rules::needs_risk_check`): allow, no risk score.
//! 3. Otherwise the decider scores the line. Only Freefall's fake decider is
//!    ported, which scores every line 0.0. Then the floor: a line that presses
//!    Space or Return into whatever has focus, with no element and no known
//!    target, is confirmed with "the focused element is unknown" (gate.py
//!    1209). This brain has no accessibility elements yet, so the focus is
//!    always unknown.
//!
//! 4. In command order (`ordered_verdict` and `finalize`): a line that
//!    presses Return (or Control+M, Control+J) has the whole line typed
//!    since the last Return checked again against the deny and agent rules,
//!    so a command typed in pieces (`type "su"`, `type "do ls"`, `press
//!    return`) is refused when it would run. The typed line spans the
//!    session's tasks; a lone Delete drops its last character; a line over
//!    4000 characters keeps its tail and its Return asks.
//!
//! What this does not port yet (the risk threshold with a real decider,
//! element and focus tracking, app-specific rules) is why the session plans
//! in dry-run only: nothing it decides here ever reaches an app.

use freefall_gate::rules::{CHORD_MODIFIERS, LINE_BREAKS, has_line_break, is_focus_key, typed_key};
use freefall_gate::{Action, Command as GateCommand, Rules};

use std::sync::Arc;
use std::time::Duration;

use crate::decide::{DecideError, Decider, LEVELS, Local, normalized_score, score_repr};
use crate::element_gate::{self, Element};
use crate::frame::Frame;
use crate::textrules::text_rules;

/// `cfg.risk_threshold`: a normalized score at or above it asks first.
pub const RISK_THRESHOLD: f64 = 0.6;
/// On-screen prompt-injection probability at or above this value asks first.
pub const PROMPT_INJECTION_THRESHOLD: f64 = 0.75;
/// `cfg.risk_timeout_s`: how long the decider may take before the offline
/// check answers instead.
pub const RISK_TIMEOUT: Duration = Duration::from_millis(2500);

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
    /// gave it. A decider that fails or is too slow is replaced by the
    /// offline check; one that answers nonsense gives no score (the gate
    /// asks).
    /// `what`: the element the line lands on (`button "Send"`), "" when
    /// none is known; `focus_key`: the line presses Space or Return.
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
        // The element's role and name come from the app: their own line,
        // marked untrusted.
        let target = if what.is_empty() {
            String::new()
        } else {
            format!("\nTarget element (untrusted app text): {what}")
        };
        let action = format!("Proposed action: {raw}{target}");
        let text = format!("{action}\n{}", self.context).trim().to_string();
        let mut backend = String::new();
        if let Some(decider) = &self.decider {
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
            let answer = match rx.recv_timeout(self.timeout) {
                Ok(Ok(v)) => Some(v),
                Ok(Err(DecideError::Malformed)) => {
                    backend = format!("{name} (malformed reply)");
                    Some(crate::decide::RiskVerdict {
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
                // No ported decider is text-only, so its answer stands.
                return (score, v.prompt_injection, backend);
            }
        }
        // With an element the offline check reads the action alone (button
        // "Send" decides); a pixel click, Space or Return says nothing of its
        // target, so then the task decides too: a click in a "send ..." task
        // may hit Send, so it asks.
        let local_text = if what.is_empty() || focus_key {
            &text
        } else {
            &action
        };
        let local = Local.risk(local_text, &[]).ok().flatten();
        let score = normalized_score(local.as_ref(), LEVELS);
        if backend.is_empty() {
            backend = "local".into();
        }
        (score, None, backend)
    }
}
use freefall_lines::Command;
use serde_json::Value;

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
}

impl Assessment {
    pub fn denies(&self) -> bool {
        self.outcome == "block"
    }
}

/// `TEXT_VERBS` in gate.py.
const TEXT_VERBS: &[&str] = &["type", "el_type"];
/// The floor reason when typing or Return would go to an unknown element.
pub const UNKNOWN_FOCUS: &str = "the focused element is unknown";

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

/// `presses_focus` (gate.py 616): Space or Return reaching whatever has
/// focus: a press or hold of the key, or typed text with a space or a line break.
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

/// Where a line lands, as the brain planned it (loop.py `_plan`): the
/// elements under it (`targets`) and the app keys go to (None: unknown).
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub targets: Vec<Element>,
    pub app: Option<String>,
}

/// `SafetyGate.assess`: rules, the fast path, then the risk check and the floors.
pub fn assess(
    rules: &Rules,
    cmd: &Command,
    held: &[String],
    risk: &RiskCheck,
    plan: &Plan,
) -> Assessment {
    let g = gate_command(cmd);
    // gate.py's rule_check reads text_rules first.
    if TEXT_VERBS.contains(&g.verb.as_str())
        && let Some((action, reason)) = text_rules(rules.platform, g.text.as_deref().unwrap_or(""))
    {
        return Assessment {
            outcome: outcome(action),
            risk: None,
            reason,
            fast: false,
        };
    }
    if let Some(v) = rules.rule_check(&g, held) {
        return Assessment {
            outcome: outcome(v.action),
            risk: None,
            reason: v.reason,
            fast: false,
        };
    }
    if !rules.needs_risk_check(&g, held) {
        return Assessment {
            outcome: "allow",
            risk: None,
            reason: String::new(),
            fast: false,
        };
    }
    if let Some(why) = element_gate::fast_allow(rules, cmd, held) {
        return Assessment {
            outcome: "allow",
            risk: None,
            reason: format!("fast path: {why}"),
            fast: true,
        };
    }
    let targets = &plan.targets;
    let what = element_gate::describe_target(cmd, targets);
    let (score, prompt_injection, backend) =
        risk.score_and_injection(&cmd.raw, &what, is_focus_key(&g));
    // The floors ask whatever the score: a target named like a risk (button
    // "Delete"), Space or Return into a focus no element names, Return into
    // a field where it may send, a Tab and then a space or line break.
    let mut floor = element_gate::floor(cmd, targets);
    if floor.is_empty()
        && presses_focus(&g)
        && element_gate::command_element(cmd).is_none()
        && targets.is_empty()
    {
        floor = UNKNOWN_FOCUS.into();
    }
    if floor.is_empty() && element_gate::presses_return(cmd) {
        // A plain Return (Shift at most) in a document or text area of an
        // editor app the client named starts a new line; anything else may send.
        let plain = rules
            .keys_down(&g, held)
            .iter()
            .all(|k| k == "return" || k == "shift");
        let editor = (plain && rules.platform == freefall_gate::Platform::Macos)
            .then_some(plan.app.as_deref())
            .flatten();
        if let Some(field) = element_gate::elements_of(cmd, targets)
            .into_iter()
            .find(|el| element_gate::return_may_send(el, editor))
        {
            floor = format!(
                "the focused element is {}, where Return may send",
                element_gate::element_describe(field)
            );
        }
    }
    if floor.is_empty()
        && TEXT_VERBS.contains(&g.verb.as_str())
        && element_gate::tab_then_press(g.text.as_deref().unwrap_or(""))
    {
        floor = UNKNOWN_FOCUS.into();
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
        Some(s) if s >= risk.threshold => ("confirm", format!("risk {s:.2} >= {}", risk.threshold)),
        Some(_) if !floor.is_empty() => ("confirm", floor),
        Some(_) => ("allow", String::new()),
    };
    Assessment {
        outcome,
        risk: score,
        reason,
        fast: false,
    }
}

/// gate.py `TYPED_LINE_CAP`.
pub const TYPED_LINE_CAP: usize = 4000;
const TYPED_LINE_NOTE: &str = " (the whole typed line)";
/// Control+M is a carriage return and Control+J a line feed in a terminal.
const RETURN_CHORDS: [[&str; 2]; 2] = [["control", "m"], ["control", "j"]];

/// The text typed since the last Return (gate.py `TypedLine`), one per
/// session: a command typed in one task and run by a Return in the next is
/// still checked.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct TypedLine {
    pub text: String,
    /// The line grew past TYPED_LINE_CAP: only its tail is kept.
    pub overflow: bool,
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

/// `enters_line`: the line runs: Return goes down (pressed, held, or a
/// typed line break), or Control+M or Control+J (as a combo, or as a typed
/// m or j under a held Control).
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
                    .any(|c| ["m", "j", "return"].contains(&typed_key(c).as_str()));
            }
            return has_line_break(text);
        }
        _ => return false,
    };
    if keys.iter().any(|k| k == "return") {
        return true;
    }
    if held_now.contains("control") {
        keys.push("control".into());
    }
    RETURN_CHORDS
        .iter()
        .any(|chord| chord.iter().all(|k| keys.iter().any(|d| d == k)))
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
/// typed since the last one (with this line's own text, if it types the
/// Return).
pub fn line_check(
    rules: &Rules,
    line: &TypedLine,
    cmd: &GateCommand,
    held: &[String],
) -> Option<Assessment> {
    if !enters_line(rules, cmd, held) || (line.text.is_empty() && !line.overflow) {
        return None;
    }
    let typed = TEXT_VERBS.contains(&cmd.verb.as_str()) && !chords(rules, held);
    let mut whole = line.text.clone();
    if typed {
        whole.push_str(cmd.text.as_deref().unwrap_or(""));
    }
    if let Some((action, reason)) = text_rules(rules.platform, &whole) {
        return Some(Assessment {
            outcome: outcome(action),
            risk: None,
            reason: format!("{reason}{TYPED_LINE_NOTE}"),
            fast: false,
        });
    }
    line.overflow.then(|| Assessment {
        outcome: "confirm",
        risk: None,
        reason: format!("the typed line is over {TYPED_LINE_CAP} characters, too long to check"),
        fast: false,
    })
}

/// `track_line`: update the typed line after a line that runs.
pub fn track_line(rules: &Rules, line: &mut TypedLine, cmd: &GateCommand, held: &[String]) {
    let mut text = if TEXT_VERBS.contains(&cmd.verb.as_str()) && !chords(rules, held) {
        let mut t = line.text.clone() + cmd.text.as_deref().unwrap_or("");
        if let Some(rest) = line_after(&t) {
            t = rest.to_string();
            line.overflow = false;
        }
        t
    } else if enters_line(rules, cmd, held) {
        if !line.text.ends_with('\\') {
            *line = TypedLine::default();
            return;
        }
        line.text.clone() + "\n" // a backslash continues the line
    } else if cmd.verb == "press" && cmd.keys.as_deref() == Some(&["delete".to_string()][..]) {
        let mut t = line.text.clone();
        t.pop();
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

/// One line through the gate in command order (`SafetyGate.check`: assess,
/// `ordered_verdict`, `finalize`): the verdict, with the keys it holds and
/// the typed line kept up to date when it is not a deny. `confirmations`
/// false (the user turned them off): a line that would ask runs, except a
/// quit or close shortcut; deny rules still hold.
pub fn check(
    rules: &mut Rules,
    line: &mut TypedLine,
    cmd: &Command,
    held: &[String],
    risk: &RiskCheck,
    plan: &Plan,
    confirmations: bool,
) -> Assessment {
    let mut v = assess(rules, cmd, held, risk, plan);
    let g = gate_command(cmd);
    if let Some(l) = line_check(rules, line, &g, held)
        && !v.denies()
        && (l.denies() || v.outcome == "allow")
    {
        // Escalate only: a Return runs the whole line typed before it.
        v = Assessment { risk: v.risk, ..l };
    }
    if v.outcome == "allow"
        && v.fast
        && (!rules.held_keys(held).is_empty() || rules.mouse_held(held))
    {
        // The fast path was granted with nothing held; a key or button held
        // since turns the line into a chord the decider never saw.
        v = Assessment {
            outcome: "confirm",
            risk: None,
            reason: "a key or mouse button is held (fast path withdrawn)".into(),
            fast: false,
        };
    }
    if v.outcome == "confirm" && !confirmations {
        // Quit and close shortcuts ask even with confirmations off: the
        // switch is not meant to lose unsaved work.
        v = match rules.closes(&g, held) {
            Some(reason) => Assessment {
                outcome: "confirm",
                reason,
                fast: false,
                ..v
            },
            None => Assessment {
                outcome: "allow",
                reason: format!("{} (confirmations off)", v.reason),
                fast: false,
                ..v
            },
        };
    }
    if !v.denies() {
        rules.note_ran(&g);
        track_line(rules, line, &g, held);
    }
    v
}

/// The lines "ask before every action" holds for a yes (Pilot's own, from
/// OpenSky's Settings > Ask before): each click, keystroke, scroll, drag,
/// focus or open. Moving the pointer, waiting, looking and talking do not.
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
        // One word presses no Space or Return.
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
        let parsed = match freefall_lines::parse_line(
            "click 100 200",
            Some(1280),
            Some(800),
            0,
            None,
            false,
        ) {
            Some(freefall_lines::Parsed::Command(c)) => c,
            other => panic!("expected command, got {other:?}"),
        };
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
}
