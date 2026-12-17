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

//! Differential test: the Rust brain against a session recorded from the
//! Python brain (`fixtures/dry_run_session.json`, written by
//! `fixtures/record_dry_run_session.py` from upstream at the pinned commit).
//!
//! The client side of the recording is replayed into a Rust session, each
//! recorded command result sent when the brain asks for that command, and the
//! brain's events must be the Python brain's, in order, field for field.
//! What may differ is only what differs between two runs of the Python brain
//! (ids, timestamps, the measured times in clock.report) and the brain's name.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use pilot_brain::planner::FakeDemo;
use pilot_brain::session::{BRAIN, Session};
use serde_json::{Value, json};
use tokio::sync::mpsc;

fn fixture() -> Value {
    let path = std::env::var("DRY_RUN_SESSION").expect("DRY_RUN_SESSION points at the fixture");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// What two runs of the Python brain share.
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

fn envelope(kind: &str, data: &Value, session: &str) -> String {
    json!({ "type": kind, "id": "evt_c", "session": session, "ts": 0.1, "data": data }).to_string()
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

async fn next(rx: &mut mpsc::UnboundedReceiver<String>) -> Value {
    let text = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .expect("the brain went quiet")
        .expect("the session hung up");
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn a_fake_dry_run_session_matches_the_python_brain() {
    let f = fixture();
    let client = f["client"].as_array().unwrap();
    let python: Vec<Value> = f["brain"]
        .as_array()
        .unwrap()
        .iter()
        .cloned()
        .map(normalize)
        .collect();

    let (tx, mut rx) = mpsc::unbounded_channel();
    let s = Session::new(Arc::new(FakeDemo), tx);
    let id = s.id();
    let mut results = client
        .iter()
        .filter(|c| c["type"] == "computer.command.results");
    for c in client
        .iter()
        .take_while(|c| c["type"] != "computer.command.results")
    {
        if let Some(b) = c.get("binary") {
            s.receive_binary(&binary(b)).unwrap();
        } else {
            s.receive_text(&envelope(c["type"].as_str().unwrap(), &c["data"], &id))
                .unwrap();
        }
    }

    let mut rust = vec![];
    while rust.len() < python.len() {
        let ev = next(&mut rx).await;
        if ev["type"] == "session.created" {
            assert_eq!(ev["data"]["brain"], json!(BRAIN), "the brain names itself");
            assert_eq!(ev["data"]["session"], json!(id));
        }
        if ev["type"] == "computer.commands" {
            let recorded = results
                .next()
                .expect("Python acknowledged as many commands");
            let cmd_id = &ev["data"]["cmds"][0]["cmd_id"];
            assert_eq!(
                &recorded["data"]["results"][0]["cmd_id"], cmd_id,
                "commands are numbered as in Python"
            );
            s.receive_text(&envelope(
                "computer.command.results",
                &recorded["data"],
                &id,
            ))
            .unwrap();
        }
        let ev = normalize(ev);
        let i = rust.len();
        assert_eq!(
            ev, python[i],
            "event {i} differs from the Python brain:\n rust   {ev}\n python {}",
            python[i]
        );
        rust.push(ev);
    }
    // Nothing more after the Python brain's last event.
    assert!(
        tokio::time::timeout(Duration::from_millis(200), rx.recv())
            .await
            .is_err(),
        "an extra event"
    );
}

#[tokio::test]
async fn a_mode_other_than_dry_run_is_refused() {
    let f = fixture();
    let mut create = f["client"][0]["data"].clone();
    create["mode"] = json!("drive");
    create["modes"] = json!(["dry-run", "drive"]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let s = Session::new(Arc::new(FakeDemo), tx);
    assert!(
        s.receive_text(&envelope("session.create", &create, &s.id()))
            .is_err()
    );
    let ev = next(&mut rx).await;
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

#[tokio::test]
async fn escape_stops_the_task() {
    let f = fixture();
    let client = f["client"].as_array().unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let s = Session::new(Arc::new(FakeDemo), tx);
    let id = s.id();
    for c in client
        .iter()
        .take_while(|c| c["type"] != "computer.command.results")
    {
        if let Some(b) = c.get("binary") {
            s.receive_binary(&binary(b)).unwrap();
        } else {
            s.receive_text(&envelope(c["type"].as_str().unwrap(), &c["data"], &id))
                .unwrap();
        }
    }
    // Wait for the first command, then press Esc twice instead of answering.
    while next(&mut rx).await["type"] != "computer.commands" {}
    let nack = json!({"scope": "escape", "cmd_ids": [], "released": []});
    s.receive_text(&envelope("computer.input.nack", &nack, &id))
        .unwrap();
    let stopped = next(&mut rx).await;
    assert_eq!(stopped["type"], "task.updated");
    assert_eq!(stopped["data"]["state"], "stopped");
    assert_eq!(next(&mut rx).await["data"]["label"], "Listening");
}
