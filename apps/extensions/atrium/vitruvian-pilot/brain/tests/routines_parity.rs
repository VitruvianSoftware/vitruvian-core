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

//! Routines against the pinned Python answers (fixtures/record_routines.py):
//! name keys, search words, goals, search fields, reading steps, routines
//! and catalogs, matching "run <name>", resolving steps on an element
//! table, recording a task's lines, and the handoff hint.

use freefall_lines::elements::{ElementStore, ElementTable};
use freefall_lines::{Command, LineParser, Parsed};
use pilot_brain::element_gate::parser_elements;
use pilot_brain::routines::{self, Recording, Routine, Step};
use serde_json::{Value, json};

fn fixture() -> Value {
    let path = std::env::var("ROUTINES").expect("ROUTINES points at the fixture");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn table(wire: &Value) -> ElementTable {
    let mut store = ElementStore::default();
    store.receive(wire.as_object().unwrap()).unwrap();
    store.latest.unwrap()
}

fn or_err<T>(r: Result<T, routines::Invalid>, f: impl FnOnce(T) -> Value) -> Value {
    r.map_or(json!("err"), f)
}

#[test]
fn keys_words_goals_and_fields_match_python() {
    let f = fixture();
    for c in f["keys"].as_array().unwrap() {
        assert_eq!(routines::key(c[0].as_str().unwrap()), c[1], "key {}", c[0]);
    }
    for c in f["words"].as_array().unwrap() {
        let got = or_err(routines::word(c[0].as_str().unwrap(), Some(&c[1])), |w| {
            json!(w)
        });
        assert_eq!(got, c[2], "word {} {}", c[0], c[1]);
    }
    for c in f["goals"].as_array().unwrap() {
        let got = routines::valid_goal(c[0].as_str().unwrap(), c[1].as_str().unwrap());
        assert_eq!(json!(got), c[2], "goal {} {}", c[0], c[1]);
    }
    for c in f["fields"].as_array().unwrap() {
        let got = routines::search_field(c[0].as_object().unwrap());
        assert_eq!(json!(got), c[1], "field {}", c[0]);
    }
}

#[test]
fn steps_routines_and_catalogs_read_as_python_reads_them() {
    let f = fixture();
    let request = f["request"].as_str().unwrap();
    for c in f["steps"].as_array().unwrap() {
        let got = or_err(Step::read(&c[0], request), |s| s.payload());
        assert_eq!(got, c[1], "step {}", c[0]);
    }
    for c in f["routines"].as_array().unwrap() {
        let got = or_err(Routine::read(&c[0]), |r| r.payload());
        assert_eq!(got, c[1], "routine {}", c[0]);
    }
    for c in f["catalogs"].as_array().unwrap() {
        let got = or_err(routines::catalog(&c[0]), |cat| {
            json!(
                cat.iter()
                    .map(|(k, r)| (k.clone(), r.payload()))
                    .collect::<serde_json::Map<_, _>>()
            )
        });
        assert_eq!(got, c[1], "catalog {}", c[0]);
    }
}

#[test]
fn run_names_match_as_in_python() {
    let f = fixture();
    let cat = routines::catalog(&f["match_catalog"]).unwrap();
    for c in f["matches"].as_array().unwrap() {
        let got =
            routines::matching(&cat, c[0].as_str().unwrap(), c[1] == true).map(Routine::payload);
        assert_eq!(json!(got), c[2], "match {} exact={}", c[0], c[1]);
    }
}

#[test]
fn steps_resolve_on_the_table_as_in_python() {
    let f = fixture();
    let request = f["request"].as_str().unwrap();
    let full = table(&f["table"]);
    let truncated = table(&f["truncated_table"]);
    for c in f["resolves"].as_array().unwrap() {
        let step = Step::read(&c[0], request).unwrap();
        let t = if c[1] == "full" { &full } else { &truncated };
        let got = step
            .resolve(t, request, false)
            .map(|cmd| json!({ "verb": cmd.verb, "raw": cmd.raw }));
        assert_eq!(json!(got), c[2], "resolve {} on the {} table", c[0], c[1]);
    }
}

fn parse(line: &str, t: &ElementTable) -> Command {
    let mut p = LineParser::new(
        Some(640),
        Some(400),
        "pixels",
        Some(parser_elements(t)),
        false,
    )
    .unwrap();
    match p
        .feed(&format!("{line}\n"))
        .into_iter()
        .chain(p.flush())
        .next()
    {
        Some(Parsed::Command(c)) => c,
        other => panic!("{line}: {other:?}"),
    }
}

#[test]
fn recordings_match_python() {
    let f = fixture();
    let t = table(&f["table"]);
    for r in f["recordings"].as_array().unwrap() {
        let mut rec = Recording::new(r["request"].as_str().unwrap(), "Mail");
        let lines = r["lines"].as_array().unwrap();
        for (line, hit) in lines.iter().zip(r["hits"].as_array().unwrap()) {
            let cmd = parse(line.as_str().unwrap(), &t);
            let hit = hit.as_i64().map(|n| {
                t.elements
                    .iter()
                    .find(|(m, _)| *m == n)
                    .map(|(_, el)| el.clone())
                    .unwrap()
            });
            rec.acknowledge(&cmd, hit);
        }
        let case = format!("recording {}", r["lines"]);
        let steps: Vec<Value> = rec.steps.iter().map(Step::payload).collect();
        assert_eq!(json!(steps), r["steps"], "{case}: steps");
        assert_eq!(json!(rec.eligible), r["eligible"], "{case}: eligible");
        assert_eq!(
            json!(rec.candidate("done").map(|c| c.payload())),
            r["done"],
            "{case}: done"
        );
        assert_eq!(
            json!(rec.candidate("stopped").map(|c| c.payload())),
            r["stopped"],
            "{case}: stopped"
        );
    }
}

#[test]
fn handoff_hints_match_python() {
    let f = fixture();
    let routine = Routine::read(&f["handoff_routine"]).unwrap();
    for c in f["handoffs"].as_array().unwrap() {
        let completed = c[0]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.is_null())
            .count();
        assert_eq!(
            routines::handoff(&routine, completed),
            c[1],
            "handoff after {}",
            c[0]
        );
    }
}
