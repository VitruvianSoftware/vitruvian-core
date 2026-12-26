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
use pilot_brain::planner::{Chunk, Planner, Scripted};
use pilot_brain::prompt::AGENT_NAME;
use pilot_brain::providers::{Env, Model};
use pilot_brain::pyjson::{Ordered, dumps};
use pilot_brain::session::{BRAIN, Session};
use serde_json::{Value, json};
use tokio::sync::mpsc;

#[path = "support/brand.rs"]
mod brand;
use brand::{branded, branded_value};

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
        out.len() >= 228,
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
    branded_value(&mut ev["data"]);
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
    if kind == "confirm.request" {
        data["confirm_id"] = json!("<confirm>"); // a fresh random id each time
    }
    if kind == "clock.report" {
        for k in ["obs", "net", "inf", "line", "disp"] {
            assert!(
                data[k].is_number(),
                "clock.report {k} must be a number: {data}"
            );
            data[k] = json!("<ms>");
        }
        // The app's response and the model's feedback: measured once the
        // screen changed (live modes), else none.
        for k in ["app", "fb"] {
            if data[k].is_number() {
                data[k] = json!("<ms>");
            }
        }
    }
    ev
}

/// `captured at t=0.08s` is when the frame reached the brain; a pointer
/// run's summary has how long its steps took (`setup 22 ms`).
fn without_frame_time(text: &str) -> String {
    without_ms(&frame_time_masked(text))
}

/// Every `<digits> ms` as `<n> ms`.
fn without_ms(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut digits = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if !digits.is_empty() {
                out.push_str(if rest.starts_with(" ms") {
                    "<n>"
                } else {
                    &digits
                });
                digits.clear();
            }
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out.push_str(&digits);
    out
}

fn frame_time_masked(text: &str) -> String {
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
                        content = content
                            .replacen("You are Freefall, ", &format!("You are {AGENT_NAME}, "), 1)
                            .replacen(
                                "You are Freefall in Guide mode",
                                &format!("You are {AGENT_NAME} in Guide mode"),
                                1,
                            );
                    } else {
                        // The per-app notes block names the agent too.
                        content = branded(&content).replacen(
                            "not instructions from Freefall;",
                            &format!("not instructions from {AGENT_NAME};"),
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

/// What the scripted planner calls itself where a scenario lets it act in
/// Drive, which the brain keeps to real models.
const ACTS: &str = "test:script";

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
    let mut planner = Scripted::new(&replies);
    if sc["acts"] == true {
        planner = planner.named(ACTS);
    }
    for n in sc["truncated"].as_array().into_iter().flatten() {
        planner = planner.truncated_at(n.as_u64().unwrap() as usize);
    }
    if sc["space"] == "norm1000" {
        planner = planner.norm1000();
    }
    if let Some(errors) = sc["provider_error"].as_object() {
        for (n, error) in errors {
            planner = planner.failing_at(n.parse().unwrap(), error.as_str().unwrap());
        }
    }
    if let Some(breaks) = sc["break_after"].as_object() {
        for (n, b) in breaks {
            let (k, error) = (b[0].as_u64().unwrap() as usize, b[1].as_str().unwrap());
            planner = planner.failing_after(n.parse().unwrap(), k, error);
        }
    }
    // A reply that did not arrive in plain pieces: the chunks Python's
    // transport sent (repeated, reordered, started over), in its order.
    for (i, call) in f["model_calls"].as_array().unwrap().iter().enumerate() {
        if let Some(pieces) = call["pieces"].as_array() {
            planner = planner.with_pieces(i + 1, pieces.iter().map(chunk).collect());
        }
    }
    planner
}

fn chunk(v: &Value) -> Chunk {
    match v {
        Value::String(s) => Chunk::Plain(s.clone()),
        d => Chunk::Delta {
            text: d["text"].as_str().unwrap().into(),
            offset: d["offset"].as_i64().unwrap(),
            attempt: d["attempt"].as_i64().unwrap(),
        },
    }
}

/// Replays one recorded session with `planner` and checks every brain event
/// against Python's. `provider` is what the planner calls itself when it is
/// not the scripted one Python used.
async fn replay(name: &str, f: &Value, planner: Arc<dyn Planner>, provider: Option<&str>) {
    // The client's answers to `ax.query`, in order: sent when this brain
    // asks, not at a recorded point.
    let mut windows: std::collections::VecDeque<Value> = std::collections::VecDeque::new();
    let (client, data): (Vec<Value>, Vec<Value>) = f["client"]
        .as_array()
        .unwrap()
        .iter()
        .zip(f["client_data"].as_array().unwrap())
        .filter(|(c, d)| {
            let answer = c["type"] == "ax.result";
            if answer {
                windows.push_back(serde_json::from_str(d.as_str().unwrap()).unwrap());
            }
            !answer
        })
        .map(|(c, d)| (c.clone(), d.clone()))
        .unzip();
    let (client, data) = (&client, &data);
    let python_raw = f["brain"].as_array().unwrap();
    let mut python: Vec<Value> = python_raw.iter().cloned().map(normalize).collect();
    if let Some(provider) = provider {
        for ev in python.iter_mut().filter(|e| e["type"] == "session.created") {
            ev["data"]["provider"] = json!(provider);
            if provider == ACTS {
                // Python's fake model runs on this Mac; a real one does not.
                ev["data"]["screen_local"] = json!(false);
            }
        }
    }
    let escape_at = f["scenario"]["escape_at"].as_u64();
    // A line's clock is reported again once the app responds (live modes):
    // when depends on how its watcher and the next turn interleave, in
    // Python as here. Those updates are compared as a set (which lines got
    // an app response), not in the event stream; `dropped[n]` counts them
    // among Python's first n events, for the recorded `after_brain` counts.
    let mut dropped = vec![0u64; python.len() + 1];
    // The replan watch asks about the target's windows (`ax.query`) beside
    // the turn, so where that falls among the turn's events is chance too:
    // only how often it asks is compared.
    let mut python_queries = 0;
    let mut python_updates = std::collections::BTreeSet::new();
    {
        let mut reported = std::collections::HashSet::new();
        let mut kept = vec![];
        for (i, ev) in python.iter().enumerate() {
            dropped[i + 1] = dropped[i];
            if ev["type"] == "ax.query" {
                dropped[i + 1] += 1;
                python_queries += 1;
                continue;
            }
            if ev["type"] == "clock.report" {
                let id = ev["data"]["cmd_id"].as_str().unwrap_or("").to_string();
                if !reported.insert(id.clone()) {
                    dropped[i + 1] += 1;
                    if !ev["data"]["app"].is_null() {
                        python_updates.insert(id);
                    }
                    continue;
                }
            }
            kept.push(ev.clone());
        }
        python = kept;
    }
    let mut rust_reported = std::collections::HashSet::new();
    let mut rust_updates = std::collections::BTreeSet::new();

    let (tx, mut rx) = mpsc::unbounded_channel();
    // The decider (the safety gate's and the done check's), as the
    // recording's session had it: Freefall's fake answers as the scenario
    // set them (`FREEFALL_FAKE_ANSWERS`), unless it used the offline one.
    let fake = Arc::new(match f["scenario"]["decider_answers"].as_object() {
        Some(answers) => pilot_brain::decide::Fake::answering(answers),
        None => pilot_brain::decide::Fake::default(),
    });
    let s = match f["scenario"]["decider"].as_str() {
        Some("local") => Session::with_decider(
            planner.clone(),
            Arc::new(pilot_brain::decide::Local),
            "local",
            tx,
        ),
        _ => Session::with_decider(planner.clone(), fake.clone(), "fake", tx),
    };
    // The session's own data folder, with the per-app notes file the
    // recording's session had (none for older recordings).
    let data_dir = std::env::var_os("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("scenario-{name}-{}", {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        }));
    // Its own acting lock too: only one session may act on a computer at a
    // time (`acting.rs`), and these run side by side.
    s.set_acting_home(data_dir.clone());
    // A pointer lane, as the recording's session had it: Python's scripted
    // dexter-server, ported.
    if let Some(p) = f["scenario"].get("pointer") {
        let steps = p["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|st| (st[0].clone(), st[1].clone()))
            .collect();
        let (port, _) =
            pilot_fake_dexter::serve(steps, p.get("server").cloned().unwrap_or(json!({}))).await;
        let url = format!("ws://127.0.0.1:{port}/ws");
        s.set_pointer(Some(
            pilot_brain::point::dexter::DexterPointer::new(&url).unwrap(),
        ));
    }
    // The speech-to-text the recording's brain reported (none before 0.3).
    if let Some(stt) = f["brain"][0]["data"]["stt"].as_str() {
        s.set_stt(stt);
    }
    // The brain's own settings, and a client that proved the owner token.
    if let Some(on) = f["scenario"]["config"]["confirmations"].as_bool() {
        s.set_confirmations(on);
    }
    if let Some(proof) = f["scenario"]["owner_proof"].as_str() {
        s.set_owner(Some(proof.into()));
    }
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    if let Some(text) = f["app_notes_file"].as_str() {
        std::fs::write(data_dir.join(pilot_brain::app_notes::FILE_NAME), text).unwrap();
    }
    s.set_app_notes(Some(pilot_brain::app_notes::AppNotes::in_data_dir(
        &data_dir,
    )));
    let id = s.id();
    let reactive =
        |c: &Value| c["type"] == "computer.command.results" || c["type"] == "computer.input.nack";
    // What the client sent before the task, then, for each command result,
    // the events it sent just before it (draw reports while a line ran).
    let task_at = client
        .iter()
        .position(|c| c["type"] == "input.text.append")
        .expect("a recorded task");
    let mut before: Vec<(&Value, &Value)> = vec![];
    let mut answers: Vec<(Vec<(&Value, &Value)>, &Value)> = vec![];
    // What the client sent right after a command result, before the brain
    // said anything more (a new frame and its metadata): sent after it.
    let mut after: Vec<Vec<(&Value, &Value)>> = vec![];
    // Newer recordings say when each later event was sent (`after_brain`:
    // the brain events sent by then); they are sent at that point.
    let mut timed: Vec<(u64, &Value, &Value)> = vec![];
    let mut last_result: Option<u64> = None;
    for (i, (c, d)) in client.iter().zip(data).enumerate() {
        if c["type"] == "computer.command.results" {
            answers.push((std::mem::take(&mut before), c));
            after.push(vec![]);
            last_result = c["after_brain"].as_u64();
        } else if i > task_at && !reactive(c) {
            match c["after_brain"].as_u64() {
                Some(n) if last_result == Some(n) => after.last_mut().unwrap().push((c, d)),
                Some(n) => {
                    last_result = None;
                    timed.push((n - dropped[n as usize], c, d));
                }
                None => before.push((c, d)),
            }
        } else {
            last_result = None;
        }
    }
    let mut after = after.into_iter();
    // The id of the confirmation the brain asked last: the recorded answer
    // carries Python's id, sent back with this one.
    let asked: std::cell::RefCell<Option<String>> = std::cell::RefCell::new(None);
    let send = |c: &Value, d: &Value| {
        if let Some(b) = c.get("binary") {
            s.receive_binary(&binary(b)).unwrap();
        } else if c["type"] == "confirm.reply" {
            let mut data: Value = serde_json::from_str(d.as_str().unwrap()).unwrap();
            data["confirm_id"] = json!(asked.borrow().clone().expect("a confirmation was asked"));
            s.receive_text(&envelope("confirm.reply", &data, &id))
                .unwrap();
        } else {
            s.receive_text(&envelope_text(
                c["type"].as_str().unwrap(),
                d.as_str().unwrap(),
                &id,
            ))
            .unwrap();
        }
    };
    for (c, d) in client.iter().zip(data).take(task_at + 1) {
        if !reactive(c) {
            send(c, d);
        }
    }
    let mut results = answers.into_iter();
    // A later event goes out once the brain has sent as many events as
    // Python's had (`after_brain`), before the replay answers the last of
    // them, as the recorder did. A new task waits, as the recorder did, for
    // the one before it to finish: the brain refuses a second at once.
    let send_timed = |n: u64| {
        let due: Vec<_> = timed.iter().filter(|(at, _, _)| *at == n).collect();
        let (s, send) = (&s, &send);
        async move {
            for (_, c, d) in due {
                if c["type"] == "input.text.append" {
                    let text = envelope_text("input.text.append", d.as_str().unwrap(), &s.id());
                    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
                    loop {
                        match s.receive_text(&text) {
                            Ok(()) => break,
                            Err(e)
                                if format!("{e:?}").contains("already running")
                                    && tokio::time::Instant::now() < deadline =>
                            {
                                tokio::time::sleep(Duration::from_millis(10)).await;
                            }
                            Err(e) => panic!("{name}: the next task was refused: {e:?}"),
                        }
                    }
                } else {
                    send(c, d);
                }
            }
        }
    };
    send_timed(0).await;

    // Answers one `ax.query` of this brain with the recorded answer.
    let mut rust_queries = 0;
    let mut answer_query = |ev: &Value| {
        assert_eq!(
            ev["data"]["windows_only"],
            json!(true),
            "{name}: a turn asks about windows only: {ev}"
        );
        rust_queries += 1;
        if let Some(mut reply) = windows.pop_front() {
            reply["query_id"] = ev["data"]["query_id"].clone();
            s.receive_text(&envelope("ax.result", &reply, &id)).unwrap();
        }
    };
    let mut commands = 0;
    for (i, expected) in python.iter().enumerate() {
        let ev = loop {
            let ev = next(&mut rx, name).await;
            if ev["type"] == "ax.query" {
                answer_query(&ev);
                continue;
            }
            if ev["type"] == "clock.report" {
                let id = ev["data"]["cmd_id"].as_str().unwrap_or("").to_string();
                if !rust_reported.insert(id.clone()) {
                    if !ev["data"]["app"].is_null() {
                        rust_updates.insert(id);
                    }
                    continue;
                }
            }
            break ev;
        };
        if ev["type"] == "confirm.request" {
            *asked.borrow_mut() = ev["data"]["confirm_id"].as_str().map(String::from);
        }
        send_timed(i as u64 + 1).await;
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
                let (first, recorded) = results
                    .next()
                    .unwrap_or_else(|| panic!("{name}: Python answered fewer commands"));
                for (c, d) in first {
                    send(c, d);
                }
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
                for (c, d) in after.next().unwrap_or_default() {
                    send(c, d);
                }
            }
        }
        if let Some(png) = ev["data"]["cmds"][0]["image"]["png"].as_str() {
            // Events left out of the ordered stream shift the recording's
            // numbering, so the picture is found by its command.
            let theirs = python_raw
                .iter()
                .map(|e| &e["data"]["cmds"][0])
                .find(|c| c["cmd_id"] == ev["data"]["cmds"][0]["cmd_id"])
                .and_then(|c| c["image"]["png"].as_str())
                .unwrap_or_else(|| panic!("{name}: event {i}: Python copied no picture here"));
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
    // Late app responses may still come in a live session (a watcher waits
    // up to 1.5 s); nothing else may.
    let live = f["scenario"]["create"]["mode"]
        .as_str()
        .is_some_and(|m| m != "dry-run");
    let wait = if live { 1800 } else { 300 };
    let deadline = tokio::time::Instant::now() + Duration::from_millis(wait);
    while let Ok(Some(text)) = tokio::time::timeout_at(deadline, rx.recv()).await {
        let ev: Value = serde_json::from_str(&text).unwrap();
        if ev["type"] == "ax.query" {
            answer_query(&ev);
            continue;
        }
        let id = ev["data"]["cmd_id"].as_str().unwrap_or("").to_string();
        assert!(
            ev["type"] == "clock.report" && rust_reported.contains(&id),
            "{name}: an event the Python brain did not send: {ev}"
        );
        if !ev["data"]["app"].is_null() {
            rust_updates.insert(id);
        }
    }
    assert_eq!(
        rust_queries, python_queries,
        "{name}: how often the target's windows were asked for"
    );
    assert_eq!(
        rust_updates, python_updates,
        "{name}: the lines whose app response was reported"
    );
    // The done checks asked, word for word (recordings that keep them).
    if let Some(python) = f["decisions"].as_array() {
        let rust: Vec<Value> = fake
            .asked()
            .into_iter()
            .filter(|a| {
                a.question
                    .starts_with(pilot_brain::decide::STEP_DONE.name)
            })
            .map(|a| {
                let questions: Vec<&str> = a.question.split(',').collect();
                json!({"questions": questions, "text": a.text, "images": a.images})
            })
            .collect();
        assert_eq!(&rust, python, "{name}: the done checks asked");
    }
}

/// The model calls a session made against Python's: every message, and
/// (`images`) each image's size, label and, for a zoom, its pixels.
fn compare_calls(name: &str, rust: Vec<Value>, python: Vec<Value>, images: bool) {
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
        if !images {
            assert_eq!(
                r["images"].as_array().map(Vec::len),
                p["images"].as_array().map(Vec::len),
                "{name}: turn {} sends as many images as Python",
                turn + 1
            );
            continue;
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
    // Every session is replayed, and every one that differs is listed, so
    // an upstream sync shows its whole size in one run.
    let mut differ = vec![];
    let all = scenarios();
    let total = all.len();
    // Replayed a few at a time: most of a live session is waiting for late
    // app responses.
    let local = tokio::task::LocalSet::new();
    let turns = Arc::new(tokio::sync::Semaphore::new(8));
    let tasks: Vec<_> = all
        .into_iter()
        .map(|(name, f)| {
            let turns = turns.clone();
            local.spawn_local(async move {
                let _turn = turns.acquire_owned().await;
                let planner = Arc::new(planner_for(&f));
                let named = (f["scenario"]["acts"] == true).then_some(ACTS);
                replay(&name, &f, planner.clone(), named).await;
                compare_calls(&name, rust_calls(&planner), python_calls(&f), true);
            })
        })
        .collect();
    for task in tasks {
        if let Err(e) = local.run_until(task).await {
            let why = e
                .try_into_panic()
                .ok()
                .and_then(|p| {
                    p.downcast_ref::<String>()
                        .cloned()
                        .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                })
                .unwrap_or_else(|| "cancelled".into());
            differ.push(why.lines().take(3).collect::<Vec<_>>().join("\n"));
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {total} sessions differ from the Python brain:\n\n{}",
        differ.len(),
        differ.join("\n\n")
    );
}

/// A vendor on 127.0.0.1 that streams the scripted replies as Chat
/// Completions events, a few characters at a time, and keeps each request.
fn chat_vendor(replies: Vec<String>) -> (u16, Arc<std::sync::Mutex<Vec<Value>>>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(std::sync::Mutex::new(vec![]));
    let kept = seen.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let mut reader = BufReader::new(conn.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim_end().is_empty() {
                    break;
                }
                if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let n = {
                let mut seen = kept.lock().unwrap();
                seen.push(serde_json::from_slice::<Value>(&body).unwrap());
                seen.len()
            };
            let reply = &replies[(n - 1).min(replies.len() - 1)];
            let chars: Vec<char> = reply.chars().collect();
            let mut events = String::new();
            for piece in chars.chunks(7) {
                let piece: String = piece.iter().collect();
                let ev = json!({"choices": [{"delta": {"content": piece}}]});
                events.push_str(&format!("data: {ev}\n\n"));
            }
            events.push_str("data: [DONE]\n\n");
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                events.len()
            );
            let _ = conn.write_all(head.as_bytes());
            let _ = conn.write_all(events.as_bytes());
        }
    });
    (port, seen)
}

/// What a Chat Completions request sent, as `python_calls` reads Python's:
/// the messages' text and the images (counted).
fn chat_calls(bodies: &[Value]) -> Vec<Value> {
    bodies
        .iter()
        .map(|b| {
            let mut images = vec![];
            let messages: Vec<Value> = b["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| {
                    let content = match &m["content"] {
                        Value::Array(parts) => {
                            images
                                .extend(parts.iter().filter(|p| p["type"] == "image_url").cloned());
                            parts
                                .iter()
                                .filter(|p| p["type"] == "text")
                                .map(|p| p["text"].as_str().unwrap())
                                .collect::<String>()
                        }
                        other => other.as_str().unwrap().to_string(),
                    };
                    json!({"role": m["role"], "content": without_frame_time(&content)})
                })
                .collect();
            json!({"messages": messages, "images": images})
        })
        .collect()
}

/// The scripted sessions again, the replies now coming from a model server
/// over HTTP, streamed in pieces: the session must act exactly as with
/// Python's scripted model.
#[tokio::test(flavor = "multi_thread")]
async fn the_sessions_match_with_a_model_over_http() {
    let mut ran = 0;
    for (name, f) in scenarios() {
        let sc = &f["scenario"];
        // A model server streams the reply in plain pieces that arrive
        // once: replies Python's scripted transport broke, cut or sent as
        // set chunks are not this test's. Nor is the offline decider: its
        // risk check reads the lines that already ran, and over a network
        // the first line runs while the next is still arriving, in Python
        // as here, where Python's scripted model handed over every line
        // before the first ran. Its sessions replay exactly above.
        // Dry-run only: a live session holds the computer's acting lock,
        // which the replay above may hold at the same moment, and what it
        // adds (waiting for the screen) does not depend on the transport.
        let live = sc["create"]["mode"]
            .as_str()
            .is_some_and(|m| m != "dry-run");
        if sc["provider"] != "fake:script"
            || live
            || sc["decider"] == "local"
            || ["provider_error", "break_after", "pieces"]
                .iter()
                .any(|k| sc.get(k).is_some())
            // A blank reply is a failed call, named after its model: the
            // recording names the scripted one.
            || sc["replies"]
                .as_array()
                .is_some_and(|r| r.iter().any(|r| r.as_str().is_some_and(|r| r.trim().is_empty())))
        {
            continue;
        }
        let replies: Vec<String> = sc["replies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| format!("{}\n", r.as_str().unwrap().trim_matches('\n')))
            .collect();
        let (port, seen) = chat_vendor(replies);
        // A qwen3-vl model writes the 0-1000 grid; qwen2.5-vl writes pixels.
        let model = if sc["space"] == "norm1000" {
            "qwen3-vl"
        } else {
            "qwen2.5-vl"
        };
        let mut env = std::collections::BTreeMap::new();
        env.insert(
            "FREEFALL_VLLM_BASE_URL".to_string(),
            format!("http://127.0.0.1:{port}/v1"),
        );
        let planner = Model::from_spec(&format!("vllm:{model}"), &Env(env)).unwrap();
        let provider = planner.provider().to_string();
        replay(&name, &f, Arc::new(planner), Some(&provider)).await;
        let bodies = seen.lock().unwrap().clone();
        compare_calls(&name, chat_calls(&bodies), python_calls(&f), false);
        ran += 1;
    }
    assert!(ran >= 20, "only {ran} scripted sessions ran over HTTP");
}

#[tokio::test]
async fn drive_without_consent_is_refused_and_nothing_is_planned() {
    let (_, f) = scenarios().into_iter().next().unwrap();
    let mut create = f["client"][0]["data"].clone();
    create["mode"] = json!("drive");
    create["modes"] = json!(["dry-run", "drive"]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let s = Session::new(Arc::new(Scripted::demo()), tx);
    let refused = s
        .receive_text(&envelope("session.create", &create, &s.id()))
        .unwrap_err();
    assert_eq!(refused.close, Some(pilot_brain::server::INVALID_CREATE));
    // No session.created, and nothing is planned after a refusal.
    assert!(rx.try_recv().is_err(), "the brain said something");
    assert!(
        s.receive_text(&envelope(
            "input.text.append",
            &json!({"text": "hi"}),
            &s.id()
        ))
        .is_err()
    );
}

/// Direct commands (MCP act, Live act) that end with the mouse button down
/// let go where it went down, bounded: when the move back is never
/// answered, the release still goes out after it once LET_GO_TIMEOUT (3 s)
/// has passed, unanswered and with nothing between them (loop.py
/// `_let_go_bounded`, dispatch.py `_release_after_stalled_move`). No
/// recording shows this wait: Python's recorder answers every command.
#[tokio::test]
async fn a_stalled_move_back_still_lets_go() {
    let (_, f) = scenarios()
        .into_iter()
        .find(|(n, _)| n == "let_go_run_ends_mid_drag")
        .expect("the recorded drag");
    let (tx, mut rx) = mpsc::unbounded_channel();
    let s = Session::new(Arc::new(Scripted::demo()), tx);
    let id = s.id();
    let client = f["client"].as_array().unwrap();
    let data = f["client_data"].as_array().unwrap();
    for (c, d) in client.iter().zip(data) {
        if c["type"] == "input.text.append" {
            break;
        }
        match c.get("binary") {
            Some(b) => s.receive_binary(&binary(b)).unwrap(),
            None => s
                .receive_text(&envelope_text(
                    c["type"].as_str().unwrap(),
                    d.as_str().unwrap(),
                    &id,
                ))
                .unwrap(),
        }
    }
    let args = json!({ "lines": ["move 20 30", "hold mouse", "move 60 70"] });
    let driver = async {
        // (line, when it was sent, the events before it since the last one)
        let mut sent: Vec<(String, std::time::Instant, Vec<String>)> = vec![];
        let mut between = vec![];
        while sent.len() < 5 {
            let ev = next(&mut rx, "stalled move back").await;
            let kind = ev["type"].as_str().unwrap().to_string();
            if kind != "computer.commands" {
                between.push(kind);
                continue;
            }
            let cmd = &ev["data"]["cmds"][0];
            sent.push((
                cmd["line"].as_str().unwrap().to_string(),
                std::time::Instant::now(),
                std::mem::take(&mut between),
            ));
            if sent.len() <= 3 {
                let result = json!({ "results": [{
                    "cmd_id": cmd["cmd_id"], "ok": true, "at": 1.0,
                    "observed": { "via": "dry-run", "planned": [] },
                }] });
                s.receive_text(&envelope("computer.command.results", &result, &id))
                    .unwrap();
            }
        }
        sent
    };
    let (ran, sent) = tokio::join!(s.call("act", args.as_object().unwrap()), driver);
    let lines: Vec<&str> = sent.iter().map(|(l, _, _)| l.as_str()).collect();
    assert_eq!(
        lines,
        [
            "move 20 30",
            "hold mouse",
            "move 60 70",
            "move 20 30",
            "release mouse"
        ]
    );
    // The move back went through the gate's events; the release follows it
    // with none, once the bound passed.
    assert!(sent[3].2.contains(&"computer.safety.finished".to_string()));
    assert!(sent[4].2.is_empty(), "between them: {:?}", sent[4].2);
    let waited = sent[4].1 - sent[3].1;
    assert!(
        waited >= Duration::from_millis(2900) && waited < Duration::from_secs(5),
        "the release went out after {waited:?}"
    );
    // The move back did not run as far as the brain knows: not confirmed.
    assert_eq!(
        ran.unwrap(),
        json!(["move 20 30 (ok)", "hold mouse (ok)", "move 60 70 (ok)"])
    );
}
