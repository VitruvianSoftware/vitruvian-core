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
//! (`fixtures/element_gate.json`, written by `fixtures/record_element_gate.py`):
//! 392 lines parsed against one element table (element lines, clicks onto
//! elements, Space, Return and spaced typing into planned focus, in four
//! apps) through the gate in command order, each with Python's verdict,
//! reason, risk and fast path. The table holds the cases that ask: targets
//! named like a risk in several languages, by title, id, help text or
//! ancestor; OK in a "Delete ...?" dialog beside Cancel and Abbrechen;
//! fields where Return may send next to search and address fields, notes,
//! code editors, chat boxes and terminals; and field names the fast path
//! must refuse (credentials, cards, digits, mixed or uncovered scripts).

use std::path::PathBuf;

use freefall_gate::{Platform, Rules};
use freefall_lines::elements::parse_table;
use freefall_lines::{Parsed, parse_line};
use pilot_brain::element_gate::parser_elements;
use pilot_brain::safety::{Plan, RiskCheck, TypedLine, check};
use serde_json::{Value, json};

fn fixture() -> Value {
    let path =
        PathBuf::from(std::env::var("ELEMENT_GATE").expect("ELEMENT_GATE points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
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
        };
        let held: Vec<String> = case["held"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|k| k.as_str().unwrap().to_string())
            .collect();
        let got = check(&mut rules, &mut typed, &cmd, &held, &risk, &plan, true);
        let action = case["action"].as_str().unwrap();
        let want = json!([
            if action == "deny" { "block" } else { action },
            case["reason"],
            case["risk"],
            case["fast"]
        ]);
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
