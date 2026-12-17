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

//! Differential test: the Rust brain against sessions recorded from the
//! Python brain (`fixtures/scenarios/*.json`, written by
//! `fixtures/record_scenarios.py` from upstream at the pinned commit).
//!
//! For each scenario the client side is replayed into a Rust session with the
//! same scripted model replies: each recorded command result is sent when the
//! brain asks for that command (or Esc twice, where the scenario pressed it).
//! The brain must then send the Python brain's events, in order, field for
//! field, and send the model the Python brain's messages, turn for turn.
//!
//! Allowed to differ: what differs between two runs of the Python brain
//! (ids, timestamps, measured times, when the frame arrived on the session
//! clock), the brain's name, and the agent's name in the system prompt.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use pilot_brain::planner::Scripted;
use pilot_brain::prompt::AGENT_NAME;
use pilot_brain::pyjson::{Ordered, dumps};
use pilot_brain::session::{BRAIN, Session};
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// A field of an ordered object.
fn field<'a>(v: &'a Ordered, key: &str) -> &'a Ordered {
    match v {
        Ordered::Object(items) => {
            &items
                .iter()
                .find(|(k, _)| k == key)
                .unwrap_or_else(|| panic!("no {key}"))
                .1
        }
        other => panic!("not an object: {other:?}"),
    }
}

/// The recorded client events' data, keys in the order the client sent them:
/// the brain quotes the client's state to the model in that order.
fn client_data(raw: &str) -> Vec<String> {
    let file: Ordered = serde_json::from_str(raw).unwrap();
    let Ordered::Array(events) = field(&file, "client") else {
        panic!("client is a list")
    };
    events
        .iter()
        .map(|e| match e {
            Ordered::Object(items) => items
                .iter()
                .find(|(k, _)| k == "data")
                .map(|(_, d)| dumps(d))
                .unwrap_or_default(),
            _ => String::new(),
        })
        .collect()
}

fn scenarios() -> Vec<(String, Value)> {
    let dir = PathBuf::from(std::env::var("SCENARIOS").expect("SCENARIOS points at the fixtures"));
    let mut out: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| {
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            let raw = std::fs::read_to_string(&p).unwrap();
            let mut f: Value = serde_json::from_str(&raw).unwrap();
            f["client_data"] = json!(client_data(&raw));
            (name, f)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(
        out.len() >= 9,
        "the recorded scenarios are missing: {}",
        dir.display()
    );
    out
}

/// What two runs of the Python brain share.
/// How far apart two pictures of the same crop may be: the mean difference
/// per colour channel, 0-255. Pillow and the `image` crate decode JPEG the
/// same here, but scale (bicubic) and re-encode a zoom a little differently.
/// Measured on the recorded scenarios: copy 0.00 (1.14 when cut one pixel
/// off); zoom 0.72 (1.51 when cut one pixel off). Each tolerance sits between.
const COPY_TOLERANCE: f64 = 0.5;
const ZOOM_TOLERANCE: f64 = 1.1;

/// The mean per-channel difference of two encoded pictures of the same size.
fn pixel_distance(what: &str, a: &str, b: &str) -> f64 {
    let decode = |s: &str| {
        let bytes = base64::engine::general_purpose::STANDARD.decode(s).unwrap();
        image::load_from_memory(&bytes).unwrap().to_rgb8()
    };
    let (a, b) = (decode(a), decode(b));
    assert_eq!(a.dimensions(), b.dimensions(), "{what}: sizes differ");
    let total: u64 = a
        .as_raw()
        .iter()
        .zip(b.as_raw())
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    let d = total as f64 / a.as_raw().len() as f64;
    eprintln!("{what}: mean pixel difference {d:.2}");
    d
}

fn normalize(mut ev: Value) -> Value {
    let obj = ev.as_object_mut().unwrap();
    obj.remove("id");
    obj.remove("session");
    obj.remove("ts");
    let kind = obj["type"].as_str().unwrap().to_string();
    let data = obj.get_mut("data").unwrap();
    if kind == "session.created" {
        data["session"] = json!("<session>");
        data["brain"] = json!("<brain>");
    }
    if kind == "computer.commands" && data["cmds"][0].get("image").is_some() {
        data["cmds"][0]["image"]["png"] = json!("<png>"); // compared pixel by pixel
    }
    if kind == "clock.report" {
        for k in ["obs", "net", "inf", "line", "disp"] {
            assert!(
                data[k].is_number(),
                "clock.report {k} must be a number: {data}"
            );
            data[k] = json!("<ms>");
        }
    }
    ev
}

/// `captured at t=0.08s` is when the frame reached the brain.
fn without_frame_time(text: &str) -> String {
    match text.find("captured at t=") {
        Some(i) => {
            let rest = &text[i + "captured at t=".len()..];
            let end = rest.find('s').expect("a time in seconds");
            format!("{}captured at t=<t>{}", &text[..i], &rest[end..])
        }
        None => text.to_string(),
    }
}

fn python_calls(f: &Value) -> Vec<Value> {
    f["model_calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let messages: Vec<Value> = c["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| {
                    let mut content = m["content"].as_str().unwrap().to_string();
                    if m["role"] == "system" {
                        content = content.replacen(
                            "You are Freefall, ",
                            &format!("You are {AGENT_NAME}, "),
                            1,
                        );
                    }
                    json!({ "role": m["role"], "content": without_frame_time(&content) })
                })
                .collect();
            json!({ "messages": messages, "images": c["images"] })
        })
        .collect()
}

fn rust_calls(planner: &Scripted) -> Vec<Value> {
    planner
        .calls()
        .iter()
        .map(|c| {
            let messages: Vec<Value> = c
                .messages
                .iter()
                .map(|m| json!({ "role": m.role, "content": without_frame_time(&m.content) }))
                .collect();
            let images: Vec<Value> = c
                .images
                .iter()
                .map(|f| {
                    let mut i = json!({ "seq": f.seq, "width": f.width, "height": f.height, "label": f.label });
                    if !f.label.is_empty() {
                        i["jpeg_base64"] = json!(base64::engine::general_purpose::STANDARD.encode(&f.jpeg));
                    }
                    i
                })
                .collect();
            json!({ "messages": messages, "images": images })
        })
        .collect()
}

fn envelope(kind: &str, data: &Value, session: &str) -> String {
    json!({ "type": kind, "id": "evt_c", "session": session, "ts": 0.1, "data": data }).to_string()
}

/// An envelope whose data is JSON text, sent as is.
fn envelope_text(kind: &str, data: &str, session: &str) -> String {
    format!(
        r#"{{"type": "{kind}", "id": "evt_c", "session": "{session}", "ts": 0.1, "data": {data}}}"#
    )
}

fn binary(b: &Value) -> Vec<u8> {
    let mut msg = vec![b["kind"].as_u64().unwrap() as u8];
    msg.extend(b["ts"].as_f64().unwrap().to_be_bytes());
    msg.extend((b["seq"].as_u64().unwrap() as u32).to_be_bytes());
    msg.extend(
        base64::engine::general_purpose::STANDARD
            .decode(b["jpeg_base64"].as_str().unwrap())
            .unwrap(),
    );
    msg
}

async fn next(rx: &mut mpsc::UnboundedReceiver<String>, name: &str) -> Value {
    let text = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .unwrap_or_else(|_| panic!("{name}: the brain went quiet"))
        .expect("the session hung up");
    serde_json::from_str(&text).unwrap()
}

fn planner_for(f: &Value) -> Scripted {
    let sc = &f["scenario"];
    if sc["provider"] == "fake:demo" {
        return Scripted::demo();
    }
    let replies: Vec<&str> = sc["replies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap())
        .collect();
    Scripted::new(&replies)
}

async fn replay(name: &str, f: &Value) {
    let client = f["client"].as_array().unwrap();
    let python_raw = f["brain"].as_array().unwrap();
    let python: Vec<Value> = python_raw.iter().cloned().map(normalize).collect();
    let escape_at = f["scenario"]["escape_at"].as_u64();

    let planner = Arc::new(planner_for(f));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let s = Session::new(planner.clone(), tx);
    let id = s.id();
    let reactive =
        |c: &&Value| c["type"] == "computer.command.results" || c["type"] == "computer.input.nack";
    let mut results = client
        .iter()
        .filter(|c| c["type"] == "computer.command.results");
    let data = f["client_data"].as_array().unwrap();
    for (c, d) in client.iter().zip(data).filter(|(c, _)| !reactive(c)) {
        if let Some(b) = c.get("binary") {
            s.receive_binary(&binary(b)).unwrap();
        } else {
            s.receive_text(&envelope_text(
                c["type"].as_str().unwrap(),
                d.as_str().unwrap(),
                &id,
            ))
            .unwrap();
        }
    }

    let mut commands = 0;
    for (i, expected) in python.iter().enumerate() {
        let ev = next(&mut rx, name).await;
        if ev["type"] == "session.created" {
            assert_eq!(
                ev["data"]["brain"],
                json!(BRAIN),
                "{name}: the brain names itself"
            );
        }
        if ev["type"] == "computer.commands" {
            commands += 1;
            if escape_at == Some(commands) {
                let nack = json!({ "scope": "escape", "cmd_ids": [], "released": [] });
                s.receive_text(&envelope("computer.input.nack", &nack, &id))
                    .unwrap();
            } else {
                let recorded = results
                    .next()
                    .unwrap_or_else(|| panic!("{name}: Python answered fewer commands"));
                assert_eq!(
                    recorded["data"]["results"][0]["cmd_id"], ev["data"]["cmds"][0]["cmd_id"],
                    "{name}: commands are numbered as in Python"
                );
                s.receive_text(&envelope(
                    "computer.command.results",
                    &recorded["data"],
                    &id,
                ))
                .unwrap();
            }
        }
        if let Some(png) = ev["data"]["cmds"][0]["image"]["png"].as_str() {
            let theirs = python_raw[i]["data"]["cmds"][0]["image"]["png"]
                .as_str()
                .expect("Python copied a picture too");
            let d = pixel_distance(&format!("{name}: event {i} copy"), png, theirs);
            assert!(
                d <= COPY_TOLERANCE,
                "{name}: event {i}: the copied picture differs ({d:.2})"
            );
        }
        let ev = normalize(ev);
        assert_eq!(
            &ev, expected,
            "{name}: event {i} differs from the Python brain:\n rust   {ev}\n python {expected}"
        );
    }
    let extra = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await;
    assert!(
        extra.is_err(),
        "{name}: an event the Python brain did not send: {extra:?}"
    );

    let (rust, python) = (rust_calls(&planner), python_calls(f));
    assert_eq!(
        rust.len(),
        python.len(),
        "{name}: the Python brain asked the model {} times",
        python.len()
    );
    for (turn, (r, p)) in rust.iter().zip(&python).enumerate() {
        for (m, (rm, pm)) in r["messages"]
            .as_array()
            .unwrap()
            .iter()
            .zip(p["messages"].as_array().unwrap())
            .enumerate()
        {
            assert_eq!(
                rm,
                pm,
                "{name}: turn {} message {m} differs from the Python brain:\n--- rust\n{}\n--- python\n{}",
                turn + 1,
                rm["content"].as_str().unwrap(),
                pm["content"].as_str().unwrap()
            );
        }
        let (mut r, mut p) = (r.clone(), p.clone());
        let (ri, pi) = (
            r["images"].as_array_mut().unwrap(),
            p["images"].as_array_mut().unwrap(),
        );
        assert_eq!(
            ri.len(),
            pi.len(),
            "{name}: turn {} sends {} images in Python",
            turn + 1,
            pi.len()
        );
        for (k, (a, b)) in ri.iter_mut().zip(pi.iter_mut()).enumerate() {
            if let (Some(x), Some(y)) = (a.get("jpeg_base64"), b.get("jpeg_base64")) {
                let what = format!("{name}: turn {} image {}", turn + 1, k + 1);
                let d = pixel_distance(&what, x.as_str().unwrap(), y.as_str().unwrap());
                assert!(d <= ZOOM_TOLERANCE, "{what}: the zoom differs ({d:.2})");
            }
            a.as_object_mut().unwrap().remove("jpeg_base64");
            b.as_object_mut().unwrap().remove("jpeg_base64");
        }
        assert_eq!(r, p, "{name}: turn {} images differ", turn + 1);
    }
}

#[tokio::test]
async fn every_recorded_session_matches_the_python_brain() {
    for (name, f) in scenarios() {
        replay(&name, &f).await;
    }
}

#[tokio::test]
async fn a_mode_other_than_dry_run_is_refused() {
    let (_, f) = scenarios().into_iter().next().unwrap();
    let mut create = f["client"][0]["data"].clone();
    create["mode"] = json!("drive");
    create["modes"] = json!(["dry-run", "drive"]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let s = Session::new(Arc::new(Scripted::demo()), tx);
    assert!(
        s.receive_text(&envelope("session.create", &create, &s.id()))
            .is_err()
    );
    let ev = next(&mut rx, "refusal").await;
    assert_eq!(ev["type"], "error");
    assert_eq!(ev["data"]["code"], "dry_run_only");
    // Nothing is planned after a refusal.
    assert!(
        s.receive_text(&envelope(
            "input.text.append",
            &json!({"text": "hi"}),
            &s.id()
        ))
        .is_err()
    );
}
