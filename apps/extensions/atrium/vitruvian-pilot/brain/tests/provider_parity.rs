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

//! The model adapters against Freefall's Python ones
//! (`fixtures/providers.json`, written by `fixtures/record_providers.py`
//! from the pinned Python brain). A local server stands in for each vendor
//! and answers with the reply Python was given; the Rust adapter must send
//! the same request (path, headers that matter, JSON body) and make the same
//! text or error of the reply.
//!
//! Allowed to differ: the user agent, and OpenRouter's app title
//! ("Vitruvian Pilot", not "Freefall"). Unported vendors (realtime, live,
//! computer use, Vercel, ChatGPT sign-in) are refused by name.

use std::collections::BTreeMap;
use std::path::PathBuf;

use base64::Engine as _;
use pilot_brain::activity::{self, CallTiming};
use pilot_brain::frame::Frame;
use pilot_brain::planner::{Message, ModelCall, Planner};
use pilot_brain::providers::redact::{
    configured_secrets, describe_error, error_line, redact_provider_text, redact_value,
};
use pilot_brain::providers::{Env, Model, check_base_url};
use serde_json::Value;

fn fixture() -> Value {
    let path = PathBuf::from(std::env::var("PROVIDERS").expect("PROVIDERS points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[path = "support/vendor.rs"]
mod vendor;
use vendor::serve;

fn call(jpeg: &[u8]) -> ModelCall {
    ModelCall {
        messages: vec![
            Message {
                role: "system",
                content: "SYSTEM PROMPT".into(),
            },
            Message {
                role: "user",
                content: "Task: click the button\nTurn 1 of 6.".into(),
            },
        ],
        images: vec![Frame {
            seq: 17,
            t: 0.0,
            width: 16,
            height: 12,
            display: 1,
            jpeg: jpeg.to_vec(),
            label: String::new(),
        }],
    }
}

/// The headers a vendor reads; the user agent and connection details are
/// the HTTP client's own.
const HEADERS: [&str; 6] = [
    "authorization",
    "x-api-key",
    "anthropic-version",
    "x-goog-api-key",
    "content-type",
    "x-title",
];

#[test]
fn every_recorded_model_call_matches_the_python_adapter() {
    let f = fixture();
    let jpeg = base64::engine::general_purpose::STANDARD
        .decode(f["image_jpeg_base64"].as_str().unwrap())
        .unwrap();
    let (port, vendor) = serve();
    let cases = f["cases"].as_array().unwrap();
    assert!(cases.len() >= 30, "the fixture lost cases");
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let spec = case["spec"].as_str().unwrap();
        let v = case["vendor"].as_str().unwrap();
        let mut env = BTreeMap::new();
        env.insert(
            format!("FREEFALL_{}_BASE_URL", v.to_uppercase().replace('-', "_")),
            format!("http://127.0.0.1:{port}/v1"),
        );
        if let Some(key_env) = case["key_env"].as_str()
            && key_env != "-"
        {
            env.insert(key_env.to_string(), format!("test-key-{v}"));
        }
        {
            let mut vd = vendor.lock().unwrap();
            vd.seen.clear();
            vd.replies = case["replies"]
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
        let model = Model::from_spec(spec, &Env(env)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            model.provider(),
            case["provider_name"],
            "{name}: provider name"
        );
        assert_eq!(
            model.coordinate_space(),
            case["coordinate_space"],
            "{name}: coordinate space"
        );
        let got = model.plan(&call(&jpeg));

        let vd = vendor.lock().unwrap();
        let python = case["requests"].as_array().unwrap();
        assert_eq!(vd.seen.len(), python.len(), "{name}: number of requests");
        for (i, (rust, py)) in vd.seen.iter().zip(python).enumerate() {
            assert_eq!(rust.method, py["method"], "{name}: request {i} method");
            assert_eq!(rust.path, py["path"], "{name}: request {i} path");
            for h in HEADERS {
                let want = py["headers"][h].as_str();
                let want = if h == "x-title" && want == Some("Freefall") {
                    Some("Vitruvian Pilot")
                } else {
                    want
                };
                assert_eq!(
                    rust.headers.get(h).map(String::as_str),
                    want,
                    "{name}: request {i} header {h}"
                );
            }
            assert_eq!(rust.body, py["body"], "{name}: request {i} body");
        }
        assert!(vd.replies.is_empty(), "{name}: replies left unread");
        let want = match case["error"].as_str() {
            Some(e) => Err(e.to_string()),
            None => Ok(case["deltas"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d.as_str().unwrap())
                .collect::<String>()),
        };
        assert_eq!(got, want, "{name}: what the reply became");
        if let Some(want_cost) = case.get("cost_usd").filter(|v| !v.is_null()) {
            assert_eq!(
                model.take_cost_usd(),
                want_cost.as_f64(),
                "{name}: usage.cost"
            );
        }
    }
}

#[test]
fn provider_specs_are_read_as_python_reads_them() {
    let f = fixture();
    for case in f["spec_errors"].as_array().unwrap() {
        let spec = case["spec"].as_str().unwrap();
        let got = Model::from_spec(spec, &Env::default()).err();
        match case["error"].as_str() {
            Some(e) => {
                // Freefall 0.3 raises ConfigError where 0.2 raised ValueError.
                let want = e
                    .strip_prefix("ConfigError: ")
                    .or_else(|| e.strip_prefix("ValueError: "))
                    .unwrap();
                assert_eq!(got.as_deref(), Some(want), "{spec}");
            }
            // Python accepts `codex:` (the ChatGPT plan) and finds Codex at
            // the first call; Pilot looks for it as the model is made, so
            // with no HOME it says what is missing, never that the vendor
            // is unknown or not ported.
            None if spec.starts_with("vercel:") => {
                assert!(got.is_none(), "{spec}: {got:?}");
            }
            None if spec.starts_with("codex:") || spec.starts_with("chatgpt:") => {
                if let Some(e) = got {
                    assert!(
                        !e.contains("unknown provider")
                            && !e.contains("not available in Vitruvian Pilot"),
                        "{spec}: {e}"
                    );
                }
            }
            // Vendors Pilot has not ported are refused by name.
            None => {
                let got = got.unwrap_or_else(|| panic!("{spec}: an unported vendor was accepted"));
                assert!(
                    got.contains("is not available in Vitruvian Pilot yet"),
                    "{spec}: {got}"
                );
            }
        }
    }
}

#[test]
fn base_urls_that_would_leak_a_key_are_refused_as_in_python() {
    let f = fixture();
    for case in f["base_urls"].as_array().unwrap() {
        let url = case["url"].as_str().unwrap();
        let got = check_base_url("openai", url, false).err();
        assert_eq!(got.as_deref(), case["error"].as_str(), "{url}");
    }
    assert_eq!(
        check_base_url("openai", "http://example.com/v1", true),
        Ok(())
    );
}

#[test]
fn errors_are_scrubbed_as_in_python() {
    let f = fixture();
    let env: Vec<(String, String)> = f["redact_env"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
        .collect();
    let secrets = configured_secrets(env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    let cases = f["redact"].as_array().unwrap();
    assert!(cases.len() >= 20, "the fixture lost cases");
    for case in cases {
        let text = case["text"].as_str().unwrap();
        assert_eq!(
            redact_provider_text(text, &secrets),
            case["provider_text"].as_str().unwrap(),
            "redact_provider_text({text:?})"
        );
        // error_text(RuntimeError(text)) is "RuntimeError: " + the line.
        let want = case["error_text"].as_str().unwrap();
        if let Some(line) = want.strip_prefix("RuntimeError: ") {
            assert_eq!(
                error_line(text, &secrets, 300 - "RuntimeError: ".len()),
                line,
                "error_text({text:?})"
            );
        } else {
            assert_eq!(error_line(text, &secrets, 300), "", "error_text({text:?})");
        }
    }
    if let Some(cases) = f.get("describe_error").and_then(Value::as_array) {
        for case in cases {
            let got = describe_error(
                case["type"].as_str().unwrap(),
                case["msg"].as_str().unwrap(),
                &secrets,
                case["limit"].as_u64().unwrap() as usize,
                case["with_type"].as_bool().unwrap(),
            );
            assert_eq!(got, case["out"].as_str().unwrap(), "describe_error({case})");
        }
    }
    if let Some(cases) = f.get("redact_value").and_then(Value::as_array) {
        for case in cases {
            assert_eq!(
                redact_value(&case["value"], &secrets),
                case["out"],
                "redact_value({case})"
            );
        }
    }
}

#[test]
fn activity_records_match_python() {
    let f = fixture();
    let Some(cases) = f.get("activity").and_then(Value::as_array) else {
        return;
    };
    assert!(cases.len() >= 8, "{} activity cases", cases.len());
    for case in cases {
        let timing = CallTiming {
            input_tokens: case["input_tokens"].as_u64(),
            output_tokens: case["output_tokens"].as_u64(),
            cost_usd: case["cost_usd"].as_f64(),
        };
        let cmd_ids: Vec<&str> = case["cmd_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap())
            .collect();
        let got = activity::model_call(
            case["source"].as_str().unwrap(),
            case["provider_name"].as_str().unwrap(),
            Some(&timing),
            case["images"].as_u64().unwrap() as usize,
            case["task_id"].as_str(),
            case["turn"].as_u64().map(|t| t as u32),
            &cmd_ids,
        )
        .unwrap();
        assert_eq!(got, case["out"], "activity({case})");
    }
}

/// Pilot's own vendors (Freefall's Vercel adapter; OpenSky's TrustedRouter
/// and Azure OpenAI): Chat Completions at each one's address, with its key.
#[test]
fn the_gateways_pilot_adds_are_reached_with_their_own_keys() {
    let jpeg = base64::engine::general_purpose::STANDARD
        .decode(fixture()["image_jpeg_base64"].as_str().unwrap())
        .unwrap();
    let (port, vendor) = serve();
    let reply = "data: {\"choices\":[{\"delta\":{\"content\":\"press esc\"}}]}\n\ndata: [DONE]\n\n";
    for (spec, base_env, base, key_env, path, auth) in [
        (
            "vercel:google/gemini-3.1-flash-lite",
            "FREEFALL_VERCEL_BASE_URL",
            "/v1",
            "AI_GATEWAY_API_KEY",
            "/v1/chat/completions",
            "Bearer k",
        ),
        (
            "trustedrouter:qwen/qwen3-vl",
            "FREEFALL_TRUSTEDROUTER_BASE_URL",
            "/v1",
            "TRUSTEDROUTER_API_KEY",
            "/v1/chat/completions",
            "Bearer k",
        ),
        (
            "azure:gpt-6-luna",
            "FREEFALL_AZURE_BASE_URL",
            "",
            "AZURE_OPENAI_API_KEY",
            "/openai/v1/chat/completions",
            "Bearer k",
        ),
    ] {
        let mut env = BTreeMap::new();
        env.insert(
            base_env.to_string(),
            format!("http://127.0.0.1:{port}{base}"),
        );
        env.insert(key_env.to_string(), "k".to_string());
        {
            let mut vd = vendor.lock().unwrap();
            vd.seen.clear();
            vd.replies = [(200, "text/event-stream".to_string(), reply.to_string())].into();
        }
        let model =
            Model::from_spec(spec, &Env(env.clone())).unwrap_or_else(|e| panic!("{spec}: {e}"));
        assert_eq!(
            model.plan(&call(&jpeg)).as_deref(),
            Ok("press esc"),
            "{spec}"
        );
        let vd = vendor.lock().unwrap();
        let seen = &vd.seen[0];
        assert_eq!(seen.path, path, "{spec}");
        assert_eq!(
            seen.headers.get("authorization").map(String::as_str),
            Some(auth),
            "{spec}"
        );
        assert_eq!(
            seen.body["model"],
            spec.split_once(':').unwrap().1,
            "{spec}"
        );
        assert_eq!(
            seen.headers.get("api-key").map(String::as_str),
            spec.starts_with("azure:").then_some("k"),
            "{spec}: Azure's own key header"
        );
        drop(vd);
        // No key: refused before anything is sent, naming the variable.
        env.remove(key_env);
        let err = Model::from_spec(spec, &Env(env))
            .unwrap()
            .plan(&call(&jpeg))
            .unwrap_err();
        assert!(err.contains(key_env), "{spec}: {err}");
    }
    let azure = Model::from_spec("azure:gpt-6-luna", &Env(BTreeMap::new()))
        .err()
        .unwrap();
    assert!(azure.contains("FREEFALL_AZURE_BASE_URL"), "{azure}");
}
