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

//! Risk scoring against Freefall's Python (`fixtures/risk.json`, written by
//! `fixtures/record_risk.py` from the pinned Python brain):
//!
//! - the offline keyword check on 86 texts (English and the other
//!   languages, fullwidth and math letters, lookalike Cyrillic, invisible
//!   characters, accents);
//! - the safety gate's verdict on a line, with a task context, under each
//!   kind of decider: none, scripted scores (in range, on the threshold,
//!   out of range, a boolean, a string), one that fails, one that answers
//!   malformed, one too slow, and the structured and OpenAI Decisions
//!   deciders against a stand-in server (good, fenced, prose, out-of-range
//!   and refused replies; HTTP errors), with what each request sent.
//!
//! Not replayed: Python's NaN and infinity scores, which only its
//! in-process fake decider can produce (JSON has neither, and the JSON
//! deciders reject them before the gate sees them).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use freefall_gate::{Platform, Rules};
use freefall_lines::{Parsed, parse_line};
use pilot_brain::decide::local::{risk_level, risky};
use pilot_brain::decide::{DecideError, Decider, Fake, Question, STEP_DONE, from_spec};
use pilot_brain::frame::Frame;
use pilot_brain::providers::Env;
use pilot_brain::safety::{Plan, RISK_THRESHOLD, RiskCheck, TypedLine, check};
use serde_json::{Value, json};

#[path = "support/vendor.rs"]
mod vendor;

fn fixture() -> Value {
    let path = PathBuf::from(std::env::var("RISK").expect("RISK points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_offline_check_reads_texts_as_python_does() {
    let f = fixture();
    let cases = f["local"].as_array().unwrap();
    assert!(cases.len() >= 80, "the fixture lost texts");
    for c in cases {
        let text = c["text"].as_str().unwrap();
        assert_eq!(json!(risky(text)), c["risky"], "risky({text:?})");
        assert_eq!(
            json!(risk_level(text, 5)),
            c["level"],
            "risk_level({text:?})"
        );
    }
}

/// A decider that fails, as Python's raising one.
struct Failing;
impl Decider for Failing {
    fn name(&self) -> String {
        "failing".into()
    }
    fn answer(&self, _: &Question, _: &str, _: &[Frame]) -> Result<Option<Value>, DecideError> {
        Err(DecideError::Failed("RuntimeError: down".into()))
    }
}

/// A decider that answers with nothing usable (`MalformedDecision`).
struct Malformed;
impl Decider for Malformed {
    fn name(&self) -> String {
        "nemo".into()
    }
    fn answer(&self, _: &Question, _: &str, _: &[Frame]) -> Result<Option<Value>, DecideError> {
        Err(DecideError::Malformed)
    }
}

/// A decider slower than the gate's time limit.
struct Slow;
impl Decider for Slow {
    fn name(&self) -> String {
        "fake".into()
    }
    fn answer(&self, _: &Question, _: &str, _: &[Frame]) -> Result<Option<Value>, DecideError> {
        std::thread::sleep(Duration::from_millis(500));
        Ok(Some(json!(0.0)))
    }
}

fn decider_for(kind: &str, port: u16) -> Option<Arc<dyn Decider>> {
    let mut env = BTreeMap::new();
    env.insert(
        "FREEFALL_OLLAMA_BASE_URL".into(),
        format!("http://127.0.0.1:{port}/v1"),
    );
    env.insert(
        "FREEFALL_OPENAI_BASE_URL".into(),
        format!("http://127.0.0.1:{port}/v1"),
    );
    env.insert("OPENAI_API_KEY".into(), "test-key-openai".into());
    let env = Env(env);
    let fake = |score: Value| -> Option<Arc<dyn Decider>> { Some(Arc::new(Fake::scoring(score))) };
    match kind {
        "none" => None,
        "fake:true" => fake(json!(true)),
        "fake:str2" => fake(json!("2")),
        k if k.starts_with("fake:") => fake(json!(k[5..].parse::<f64>().unwrap())),
        "failing" => Some(Arc::new(Failing)),
        "malformed" => Some(Arc::new(Malformed)),
        "slow" => Some(Arc::new(Slow)),
        "structured" => Some(Arc::from(
            from_spec("structured:ollama:qwen3-vl:8b", &env).unwrap(),
        )),
        "openai" => Some(Arc::from(from_spec("openai", &env).unwrap())),
        other => panic!("unknown decider {other}"),
    }
}

#[test]
fn the_gate_scores_risk_as_python_does() {
    let f = fixture();
    let (port, vendor) = vendor::serve();
    let mut checked = 0;
    for (n, case) in f["gate"].as_array().unwrap().iter().enumerate() {
        let kind = case["decider"].as_str().unwrap();
        if kind == "fake:nan" || kind == "fake:inf" {
            continue;
        }
        let line = case["line"].as_str().unwrap();
        let context = case["context"].as_str().unwrap();
        {
            let mut v = vendor.lock().unwrap();
            v.seen.clear();
            v.replies = case["replies"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        r["status"].as_u64().unwrap() as u16,
                        r["content_type"].as_str().unwrap().to_string(),
                        r["body"].as_str().unwrap().to_string(),
                    )
                })
                .collect();
        }
        let cmd = match parse_line(line, Some(128), Some(96), 0, None, false) {
            Some(Parsed::Command(c)) => c,
            other => panic!("{line}: {other:?}"),
        };
        let risk = RiskCheck {
            decider: decider_for(kind, port),
            context,
            frame: None,
            timeout: Duration::from_millis(250),
            threshold: RISK_THRESHOLD,
        };
        let got = check(
            &mut Rules::new(Platform::Macos),
            &mut TypedLine::default(),
            &cmd,
            &[],
            &risk,
            &Plan::default(),
            true,
        );
        let action = case["action"].as_str().unwrap();
        let want = json!([
            if action == "deny" { "block" } else { action },
            case["reason"],
            case["risk"]
        ]);
        let what = format!("case {n}: {kind} {line:?} in {:.24?}", context);
        assert_eq!(json!([got.outcome, got.reason, got.risk]), want, "{what}");
        let v = vendor.lock().unwrap();
        let python = case["requests"].as_array().unwrap();
        assert_eq!(v.seen.len(), python.len(), "{what}: requests");
        for (rust, py) in v.seen.iter().zip(python) {
            assert_eq!(rust.path, py["path"], "{what}: path");
            assert_eq!(rust.body, py["body"], "{what}: request body");
        }
        checked += 1;
    }
    assert!(checked >= 40, "only {checked} gate cases checked");
}

/// The done check's question, asked of each kind of decider with a
/// screenshot: the same probability as Python (None where Python's
/// `_decide` got an error or nothing usable), and the same request.
#[test]
fn the_done_check_asks_as_python_does() {
    use base64::Engine as _;
    let f = fixture();
    let (port, vendor) = vendor::serve();
    let jpeg = base64::engine::general_purpose::STANDARD
        .decode(f["jpeg_base64"].as_str().unwrap())
        .unwrap();
    let frame = Frame {
        seq: 7,
        t: 1.0,
        width: 128,
        height: 96,
        display: 1,
        jpeg,
        label: String::new(),
    };
    let mut checked = 0;
    for (n, case) in f["done"].as_array().unwrap().iter().enumerate() {
        let kind = case["decider"].as_str().unwrap();
        let text = case["text"].as_str().unwrap();
        {
            let mut v = vendor.lock().unwrap();
            v.seen.clear();
            v.replies = case["replies"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        r["status"].as_u64().unwrap() as u16,
                        r["content_type"].as_str().unwrap().to_string(),
                        r["body"].as_str().unwrap().to_string(),
                    )
                })
                .collect();
        }
        let decider: Arc<dyn Decider> = match kind {
            "local" => Arc::new(pilot_brain::decide::Local),
            "fake" => Arc::new(Fake::default()),
            k if k.starts_with("fake:") => Arc::new(Fake {
                done: json!(k[5..].parse::<f64>().unwrap()),
                ..Fake::default()
            }),
            k => decider_for(k, port).unwrap(),
        };
        let got = decider
            .answer(&STEP_DONE, text, std::slice::from_ref(&frame))
            .ok()
            .flatten()
            .and_then(|v| v.as_f64());
        let what = format!("done case {n}: {kind} {:.24?}", text);
        assert_eq!(json!(got), case["probability"], "{what}");
        let v = vendor.lock().unwrap();
        let python = case["requests"].as_array().unwrap();
        assert_eq!(v.seen.len(), python.len(), "{what}: requests");
        for (rust, py) in v.seen.iter().zip(python) {
            assert_eq!(rust.path, py["path"], "{what}: path");
            assert_eq!(rust.body, py["body"], "{what}: request body");
        }
        checked += 1;
    }
    assert!(checked >= 72, "only {checked} done cases checked");
}

#[test]
fn decider_specs() {
    let env = Env::default();
    for spec in [
        "local",
        "heuristic",
        "none",
        "fake",
        "openai",
        "openai:gpt-6-luna",
        "decisions",
    ] {
        assert!(from_spec(spec, &env).is_ok(), "{spec}");
    }
    assert_eq!(
        from_spec("openai:gpt-5", &env).err().as_deref(),
        Some("Decisions requires gpt-6-luna")
    );
    assert!(
        from_spec("jev", &env)
            .err()
            .unwrap()
            .contains("not available in Vitruvian Pilot yet")
    );
    assert!(
        from_spec("nope", &env)
            .err()
            .unwrap()
            .starts_with("unknown decider 'nope'")
    );
}
