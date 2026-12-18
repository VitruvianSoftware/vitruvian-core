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
//! (`fixtures/gate.json`, written by `fixtures/record_gate.py` from the
//! pinned Python brain): sequences of lines checked one after another by one
//! gate (the fake decider, dry-run), so what was typed before a Return and
//! the keys held carry from line to line; and the deny and agent rules on
//! single texts. Every verdict, reason and risk must match.

use std::path::PathBuf;

use freefall_gate::{Platform, Rules};
use freefall_lines::{Parsed, parse_line};
use pilot_brain::safety::{Plan, RiskCheck, TypedLine, check};
use pilot_brain::textrules::text_rules;
use serde_json::{Value, json};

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
    assert!(seqs.len() >= 60, "the fixture lost sequences");
    let off = seqs.iter().filter(|q| q["confirmations"] == false).count();
    assert!(off >= 19, "only {off} sequences with confirmations off");
    let mut checked = 0;
    for (n, seq) in seqs.iter().enumerate() {
        let mut rules = Rules::new(platform(seq["platform"].as_str().unwrap()));
        let mut line = TypedLine::default();
        for (i, v) in seq["verdicts"].as_array().unwrap().iter().enumerate() {
            let text = v["line"].as_str().unwrap();
            let cmd = match parse_line(text, Some(128), Some(96), 0, None, false) {
                Some(Parsed::Command(c)) => c,
                other => {
                    assert_eq!(
                        v["parsed"], false,
                        "sequence {n} line {i} {text:?}: {other:?}"
                    );
                    continue;
                }
            };
            let got = check(
                &mut rules,
                &mut line,
                &cmd,
                &[],
                &RiskCheck::fake(),
                &Plan::default(),
                seq["confirmations"].as_bool().unwrap_or(true),
            );
            let want = json!([
                outcome(v["action"].as_str().unwrap()),
                v["reason"],
                v["risk"]
            ]);
            assert_eq!(
                json!([got.outcome, got.reason, got.risk]),
                want,
                "sequence {n} ({}) line {i} {:.60?}",
                seq["platform"],
                text
            );
            checked += 1;
        }
    }
    assert!(checked >= 175, "only {checked} lines checked");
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
