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

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use pilot_brain::frame::Frame;
use pilot_brain::planner::{Message, ModelCall, Planner};
use pilot_brain::providers::redact::{configured_secrets, error_line, redact_provider_text};
use pilot_brain::providers::{Env, Model, check_base_url};
use serde_json::Value;

fn fixture() -> Value {
    let path = PathBuf::from(std::env::var("PROVIDERS").expect("PROVIDERS points at the fixture"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[derive(Debug)]
struct Seen {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Value,
}

#[derive(Default)]
struct Vendor {
    replies: VecDeque<(u16, String, String)>,
    seen: Vec<Seen>,
}

/// A vendor on 127.0.0.1: each request is kept and answered with the next
/// canned reply, then the connection closes.
fn serve() -> (u16, Arc<Mutex<Vendor>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let vendor = Arc::new(Mutex::new(Vendor::default()));
    let shared = vendor.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let mut reader = BufReader::new(conn.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut parts = first.split_whitespace();
            let method = parts.next().unwrap_or("").to_string();
            let path = parts.next().unwrap_or("").to_string();
            let mut headers = BTreeMap::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end();
                if line.is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                }
            }
            let length: usize = headers
                .get("content-length")
                .map_or(0, |l| l.parse().unwrap());
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let reply = {
                let mut v = shared.lock().unwrap();
                v.seen.push(Seen {
                    method,
                    path,
                    headers,
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                });
                v.replies.pop_front().expect("a reply for every request")
            };
            let (status, ctype, body) = reply;
            let head = format!(
                "HTTP/1.1 {status} Reply\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = conn.write_all(head.as_bytes());
            let _ = conn.write_all(body.as_bytes());
        }
    });
    (port, vendor)
}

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
                let want = e.strip_prefix("ValueError: ").unwrap();
                assert_eq!(got.as_deref(), Some(want), "{spec}");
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
}
