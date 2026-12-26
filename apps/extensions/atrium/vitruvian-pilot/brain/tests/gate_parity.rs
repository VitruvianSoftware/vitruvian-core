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

//! The safety gate in command order against Freefall's Python gate
//! (`fixtures/gate.json`, written by `fixtures/record_gate.py`).

use std::path::PathBuf;
use std::sync::Arc;

use freefall_gate::{Platform, Rules};
use freefall_lines::{Command, Parsed, parse_line};
use pilot_brain::decide::{Decider, Fake, Local};
use pilot_brain::safety::{
    GateState, Plan, RISK_THRESHOLD, RISK_TIMEOUT, RiskCheck, TypedLine, assess_with, check_with,
    finalize,
};
use pilot_brain::textrules::text_rules;
use serde_json::{Value, json};

#[path = "support/brand.rs"]
mod brand;
use brand::branded_value;

fn fixture() -> Value {
    let path = PathBuf::from(std::env::var("GATE").expect("GATE points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn platform(name: &str) -> Platform {
    Platform::parse(name).expect("a platform")
}

/// Python's verdict action as `computer.safety.finished` words it.
fn outcome(action: &str) -> &str {
    if action == "deny" { "block" } else { action }
}

#[test]
fn line_sequences_get_pythons_verdicts() {
    let f = fixture();
    let seqs = f["sequences"].as_array().unwrap();
    assert!(
        seqs.len() >= 90,
        "the fixture lost sequences: {}",
        seqs.len()
    );
    let off = seqs.iter().filter(|q| q["confirmations"] == false).count();
    assert!(off >= 19, "only {off} sequences with confirmations off");
    let mut checked = 0;
    for (n, seq) in seqs.iter().enumerate() {
        let mut rules = Rules::new(platform(seq["platform"].as_str().unwrap()));
        let mut line = TypedLine::default();
        let mut state = GateState::new();
        state.untasked = seq["untasked"].as_bool().unwrap_or(false);
        let confirmations = seq["confirmations"].as_bool().unwrap_or(true);
        let context = seq["context"].as_str().unwrap_or("");
        let request = seq["request"].as_str().map(String::from);
        let app = seq["app"].as_str().map(String::from);
        let streamed = seq["streamed"].as_bool().unwrap_or(false);
        let decider: Arc<dyn Decider> = if seq["decider"].as_str() == Some("local") {
            Arc::new(Local)
        } else {
            Arc::new(Fake::default())
        };
        let risk = RiskCheck {
            decider: Some(decider),
            context,
            frame: None,
            timeout: RISK_TIMEOUT,
            threshold: RISK_THRESHOLD,
        };
        let plan = Plan {
            app,
            request,
            ..Plan::default()
        };
        let entries = seq["verdicts"].as_array().unwrap();
        let cmds: Vec<Option<Command>> = entries
            .iter()
            .map(|v| {
                let text = v["line"].as_str().unwrap();
                match parse_line(text, Some(128), Some(96), 0, None, false) {
                    Some(Parsed::Command(c)) => Some(c),
                    other => {
                        assert_eq!(v["parsed"], false, "sequence {n} {text:?}: {other:?}");
                        None
                    }
                }
            })
            .collect();

        if streamed {
            let assessed: Vec<_> = cmds
                .iter()
                .map(|c| {
                    c.as_ref()
                        .map(|cmd| assess_with(&rules, &mut state, cmd, &[], &risk, &plan))
                })
                .collect();
            for (i, ((cmd, av), v)) in cmds.iter().zip(assessed).zip(entries).enumerate() {
                let (Some(cmd), Some(av)) = (cmd, av) else {
                    continue;
                };
                let got = finalize(
                    &mut rules,
                    &mut line,
                    &mut state,
                    cmd,
                    &[],
                    av,
                    confirmations,
                );
                let mut want = json!([
                    outcome(v["action"].as_str().unwrap()),
                    v["reason"],
                    v["risk"]
                ]);
                branded_value(&mut want);
                assert_eq!(
                    json!([got.outcome, got.reason, got.risk]),
                    want,
                    "sequence {n} ({}) streamed line {i} {:.60?}",
                    seq["platform"],
                    v["line"]
                );
                if let Some(force) = v.get("force").and_then(Value::as_bool) {
                    assert_eq!(got.force, force, "sequence {n} line {i} force");
                }
                checked += 1;
            }
        } else {
            for (i, (cmd, v)) in cmds.iter().zip(entries).enumerate() {
                let Some(cmd) = cmd else {
                    continue;
                };
                let got = check_with(
                    &mut rules,
                    &mut line,
                    &mut state,
                    cmd,
                    &[],
                    &risk,
                    &plan,
                    confirmations,
                );
                let mut want = json!([
                    outcome(v["action"].as_str().unwrap()),
                    v["reason"],
                    v["risk"]
                ]);
                branded_value(&mut want);
                assert_eq!(
                    json!([got.outcome, got.reason, got.risk]),
                    want,
                    "sequence {n} ({}) line {i} {:.60?}",
                    seq["platform"],
                    v["line"]
                );
                if let Some(force) = v.get("force").and_then(Value::as_bool) {
                    assert_eq!(got.force, force, "sequence {n} line {i} force");
                }
                checked += 1;
            }
        }
    }
    assert!(checked >= 220, "only {checked} lines checked");
}

#[test]
fn text_rules_match_pythons() {
    let f = fixture();
    let texts = f["texts"].as_array().unwrap();
    assert!(texts.len() >= 60, "the fixture lost texts");
    for t in texts {
        let text = t["text"].as_str().unwrap();
        let got = text_rules(platform(t["platform"].as_str().unwrap()), text)
            .map(|(a, r)| json!([a.as_str(), r]));
        assert_eq!(
            got.unwrap_or(Value::Null),
            t["rule"],
            "{} {text:?}",
            t["platform"]
        );
    }
}
