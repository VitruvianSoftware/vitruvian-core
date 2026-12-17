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
//! What this does not port yet (the risk threshold with a real decider,
//! element and focus tracking, app-specific rules) is why the session plans
//! in dry-run only: nothing it decides here ever reaches an app.

use freefall_gate::rules::{has_line_break, is_focus_key};
use freefall_gate::{Action, Command as GateCommand, Rules};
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

pub fn assess(rules: &Rules, cmd: &Command, held: &[String]) -> Assessment {
    let g = gate_command(cmd);
    if let Some(v) = rules.rule_check(&g, held) {
        let outcome = match v.action {
            Action::Deny => "block",
            Action::Confirm => "confirm",
            Action::Allow => "allow",
        };
        return Assessment {
            outcome,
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
