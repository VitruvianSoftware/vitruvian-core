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

//! The safety gate's element checks against Freefall's Python
//! (`fixtures/element_gate.json`, written by `fixtures/record_element_gate.py`).

use std::path::PathBuf;
use std::sync::Arc;

use freefall_gate::{Platform, Rules};
use freefall_lines::elements::parse_table;
use freefall_lines::{Parsed, parse_line};
use pilot_brain::decide::{Decider, Fake, Local};
use pilot_brain::element_gate::{Element, parser_elements};
use pilot_brain::safety::{
    GateState, Plan, RISK_THRESHOLD, RISK_TIMEOUT, RiskCheck, TypedLine, check, check_with,
};
use serde_json::{Value, json};

#[path = "support/brand.rs"]
mod brand;
use brand::branded_value;

fn fixture() -> Value {
    let path =
        PathBuf::from(std::env::var("ELEMENT_GATE").expect("ELEMENT_GATE points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn objs(v: &Value) -> Vec<Element> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|item| item.as_object().expect("element object").clone())
        .collect()
}

#[test]
fn element_lines_get_pythons_verdicts() {
    let f = fixture();
    let table = parse_table(f["table"].as_object().unwrap()).expect("a valid table");
    let elements = parser_elements(&table);
    let cases = f["cases"].as_array().unwrap();
    assert!(cases.len() >= 380, "the fixture lost cases");
    let parse = |line: &str| match parse_line(line, Some(150), Some(60), 0, Some(&elements), false)
    {
        Some(Parsed::Command(c)) => Some(c),
        _ => None,
    };
    let mut asked = 0;
    for case in cases {
        let line = case["line"].as_str().unwrap();
        let Some(cmd) = parse(line) else {
            assert_eq!(case["parsed"], false, "{line}: Python parsed it");
            continue;
        };
        assert_eq!(cmd.verb, case["verb"], "{line}: verb");
        let mut rules = Rules::new(Platform::Macos);
        let mut typed = TypedLine::default();
        let risk = RiskCheck {
            context: "Task: tidy up\nRecent: ",
            ..RiskCheck::fake()
        };
        for b in case["before"].as_array().into_iter().flatten() {
            let b = parse(b.as_str().unwrap()).expect("a line");
            check(
                &mut rules,
                &mut typed,
                &b,
                &[],
                &risk,
                &Plan::default(),
                true,
            );
        }
        let plan = Plan {
            targets: case["targets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|n| table.get(n.as_i64().unwrap()).expect("an element").clone())
                .collect(),
            app: case["app"].as_str().map(String::from),
            ..Plan::default()
        };
        let held: Vec<String> = case["held"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|k| k.as_str().unwrap().to_string())
            .collect();
        let got = check(&mut rules, &mut typed, &cmd, &held, &risk, &plan, true);
        let action = case["action"].as_str().unwrap();
        let mut want = json!([
            if action == "deny" { "block" } else { action },
            case["reason"],
            case["risk"],
            case["fast"]
        ]);
        branded_value(&mut want);
        assert_eq!(
            json!([got.outcome, got.reason, got.risk, got.fast]),
            want,
            "{line} targets={} app={} held={}",
            case["targets"],
            case["app"],
            case["held"]
        );
        asked += usize::from(got.outcome == "confirm");
    }
    assert!(asked >= 100, "only {asked} lines asked");
}

#[test]
fn extra_element_gate_rules_match_pythons() {
    let f = fixture();
    let extra = f["extra_cases"]
        .as_array()
        .expect("extra_cases present in element_gate.json");
    assert!(
        extra.len() >= 100,
        "expected >= 100 extra cases, got {}",
        extra.len()
    );
    for (idx, case) in extra.iter().enumerate() {
        let plat = Platform::parse(case["platform"].as_str().unwrap()).expect("platform");
        let confirmations = case["confirmations"].as_bool().unwrap_or(true);
        let mut rules = Rules::new(plat);
        let mut typed = TypedLine::default();
        let mut state = GateState::new();
        state.fast_path = case["fast_path"].as_bool().unwrap_or(true);
        state.untasked = case["untasked"].as_bool().unwrap_or(false);
        state.target_app = case["target_app"].as_str().map(String::from);
        let decider: Arc<dyn Decider> = if case["decider"].as_str() == Some("local") {
            Arc::new(Local)
        } else {
            Arc::new(Fake::default())
        };
        let context = case["context"].as_str().unwrap_or("");
        let risk = RiskCheck {
            decider: Some(decider),
            context,
            frame: None,
            timeout: RISK_TIMEOUT,
            threshold: RISK_THRESHOLD,
        };
        let els = case["elements"].as_array().unwrap();
        let parsed_table = (!els.is_empty()).then(|| {
            let mut m = serde_json::Map::new();
            m.insert("table".into(), json!("e1"));
            m.insert("frame_seq".into(), json!(1));
            m.insert("frame".into(), json!([150, 120]));
            m.insert("elements".into(), json!(els));
            parse_table(&m).expect("valid extra table")
        });
        let p_els = parsed_table.as_ref().map(parser_elements);
        let parse =
            |line: &str| match parse_line(line, Some(150), Some(120), 0, p_els.as_ref(), false) {
                Some(Parsed::Command(c)) => Some(c),
                _ => None,
            };
        for b in case["before"].as_array().into_iter().flatten() {
            let b = parse(b.as_str().unwrap()).expect("before line");
            check_with(
                &mut rules,
                &mut typed,
                &mut state,
                &b,
                &[],
                &risk,
                &Plan::default(),
                confirmations,
            );
        }
        let line = case["line"].as_str().unwrap();
        let Some(cmd) = parse(line) else {
            assert_eq!(
                case["parsed"], false,
                "extra[{idx}] {line}: Python parsed it"
            );
            continue;
        };
        let plan = Plan {
            targets: objs(&case["targets"]),
            app: case["app"].as_str().map(String::from),
            target_app: case["target_app"].as_str().map(String::from),
            under: case["under"].as_str().unwrap_or("").into(),
            screen: objs(&case["screen"]),
            offscreen: objs(&case["offscreen"]),
            focus: objs(&case["focus"]),
            blind: case["blind"].as_str().unwrap_or("").into(),
            request: case["request"].as_str().map(String::from),
            no_fast: false,
            untasked: case["untasked"].as_bool().unwrap_or(false),
        };
        let held: Vec<String> = case["held"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|k| k.as_str().unwrap().to_string())
            .collect();
        let got = check_with(
            &mut rules,
            &mut typed,
            &mut state,
            &cmd,
            &held,
            &risk,
            &plan,
            confirmations,
        );
        let action = case["action"].as_str().unwrap();
        let mut want = json!([
            if action == "deny" { "block" } else { action },
            case["reason"],
            case["risk"],
            case["fast"],
            case["force"]
        ]);
        branded_value(&mut want);
        assert_eq!(
            json!([got.outcome, got.reason, got.risk, got.fast, got.force]),
            want,
            "extra[{idx}] {line:?} plat={plat:?} app={} req={}",
            case["app"],
            case["request"]
        );
    }
}
