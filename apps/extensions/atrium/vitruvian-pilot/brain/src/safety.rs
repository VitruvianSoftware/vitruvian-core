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

use crate::textrules::text_rules;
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
}

impl Assessment {
    pub fn denies(&self) -> bool {
        self.outcome == "block"
    }
}

/// The score Freefall's fake decider gives every `score` question.
pub const FAKE_DECIDER_SCORE: f64 = 0.0;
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

/// `SafetyGate.assess` with the fake decider: rules, then the risk check.
pub fn assess(rules: &Rules, cmd: &Command, held: &[String]) -> Assessment {
    let g = gate_command(cmd);
    // gate.py's rule_check reads text_rules first; the crate's has only the
    // plain deny rule, so the continuation and agent rules go first here.
    if TEXT_VERBS.contains(&g.verb.as_str())
        && let Some((action, reason)) = text_rules(rules.platform, g.text.as_deref().unwrap_or(""))
    {
        return Assessment {
            outcome: outcome(action),
            risk: None,
            reason: reason.into(),
        };
    }
    if let Some(v) = rules.rule_check(&g, held) {
        return Assessment {
            outcome: outcome(v.action),
            risk: None,
            reason: v.reason,
        };
    }
    if !rules.needs_risk_check(&g, held) {
        return Assessment {
            outcome: "allow",
            risk: None,
            reason: String::new(),
        };
    }
    let risk = Some(FAKE_DECIDER_SCORE);
    if presses_focus(&g) {
        return Assessment {
            outcome: "confirm",
            risk,
            reason: UNKNOWN_FOCUS.into(),
        };
    }
    Assessment {
        outcome: "allow",
        risk,
        reason: String::new(),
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
        });
    }
    line.overflow.then(|| Assessment {
        outcome: "confirm",
        risk: None,
        reason: format!("the typed line is over {TYPED_LINE_CAP} characters, too long to check"),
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
/// the typed line kept up to date when it is not a deny.
pub fn check(
    rules: &mut Rules,
    line: &mut TypedLine,
    cmd: &Command,
    held: &[String],
) -> Assessment {
    let mut v = assess(rules, cmd, held);
    let g = gate_command(cmd);
    if let Some(l) = line_check(rules, line, &g, held)
        && !v.denies()
        && (l.denies() || v.outcome == "allow")
    {
        // Escalate only: a Return runs the whole line typed before it.
        v = Assessment { risk: v.risk, ..l };
    }
    if !v.denies() {
        rules.note_ran(&g);
        track_line(rules, line, &g, held);
    }
    v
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
        assess(&Rules::new(Platform::Macos), &line(text), &[])
    }

    #[test]
    fn lines_without_a_risk_check_are_allowed_unscored() {
        for l in ["say \"hi\"", "move 10 10", "done \"ok\""] {
            assert_eq!(
                verdict(l),
                Assessment {
                    outcome: "allow",
                    risk: None,
                    reason: String::new()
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
                reason: String::new()
            }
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
}
