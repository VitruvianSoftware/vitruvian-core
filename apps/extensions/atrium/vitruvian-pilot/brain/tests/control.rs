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

//! The owner-only control channel end to end: a brain the app started, the
//! app's session over a real WebSocket, and MCP requests over the control
//! socket reaching that session (observe, act, tasks, run_task, stop...).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use pilot_brain::control::{self, Hub, Refusal};
use pilot_brain::owner::{self, APP_ROLE, Owner};
use pilot_brain::planner::Scripted;
use pilot_brain::server::Options;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

const TOKEN: &str = "test-owner-token-00000000000000000000000000000000";

/// A short, fresh `~/.freefall` stand-in: unix socket paths are limited
/// to 104 bytes, so not under Bazel's long temp folder.
fn freefall_dir(name: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .filter(|p| p.as_os_str().len() < 60)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let home = base.join(format!("pbi-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    home.join(".freefall")
}

/// The app's brain on loopback, its control socket in `dir`. Returns the
/// WebSocket URL and the socket path.
async fn brain(dir: &std::path::Path, owner: bool, replies: &[&str]) -> (String, PathBuf) {
    let hub = Hub::new();
    let path = control::socket_path(dir, 0).unwrap();
    let listener = control::bind(&path).unwrap();
    tokio::spawn(control::serve(listener, hub.clone()));
    let ws = pilot_brain::server::bind(0).await.unwrap();
    let addr = ws.local_addr().unwrap();
    let options = Options {
        owner: owner.then(|| Arc::new(Owner::new(TOKEN.into()))),
        hub: Some(hub),
        ..Options::default()
    };
    tokio::spawn(pilot_brain::server::serve_configured(
        ws,
        Arc::new(Scripted::new(replies)),
        Arc::new(pilot_brain::decide::Fake::default()),
        "fake",
        options,
    ));
    (
        format!("ws://{addr}{}", freefall_protocol::SESSION_PATH),
        path,
    )
}

fn frame(seq: u32) -> Message {
    let img = image::RgbImage::from_pixel(128, 96, image::Rgb([255, 255, 255]));
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&img)
        .unwrap();
    let mut msg = vec![1u8];
    msg.extend(0.5f64.to_be_bytes());
    msg.extend(seq.to_be_bytes());
    msg.extend(jpeg);
    Message::Binary(msg)
}

/// The app: its session.create (proving the owner token when `owner`),
/// then every command answered as a dry-run client answers it. Returns a
/// sender for more messages and the events the brain sent.
async fn app(
    url: &str,
    owner: bool,
) -> (
    mpsc::UnboundedSender<Message>,
    mpsc::UnboundedReceiver<Value>,
) {
    app_offering(url, owner, &["dry-run", "background"]).await
}

/// `app`, for a client that offers `modes` (and gives no Drive consent).
async fn app_offering(
    url: &str,
    owner: bool,
    modes: &[&str],
) -> (
    mpsc::UnboundedSender<Message>,
    mpsc::UnboundedReceiver<Value>,
) {
    let (ws, _) = connect_async(url).await.unwrap();
    let (mut sink, mut source) = ws.split();
    let nonce = "n".repeat(40);
    let mut data = json!({"client": "test",
        "displays": [{"id": 1, "width_pt": 128, "height_pt": 96, "scale": 1, "origin": [0, 0]}],
        "modes": modes, "mode": "dry-run"});
    if owner {
        data["owner_nonce"] = json!(nonce);
        data["owner_proof"] = json!(owner::proof(TOKEN, APP_ROLE, &nonce));
    }
    let create = json!({"type": "session.create", "id": "evt_c0", "ts": 0.1, "data": data});
    sink.send(Message::Text(create.to_string())).await.unwrap();
    let (out, mut more) = mpsc::unbounded_channel::<Message>();
    let (events, heard) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        let mut session = String::new();
        loop {
            tokio::select! {
                msg = more.recv() => match msg {
                    Some(msg) => {
                        if sink.send(msg).await.is_err() { return; }
                    }
                    // The test let go of the app: it disconnects.
                    None => {
                        let _ = sink.close().await;
                        return;
                    }
                },
                msg = source.next() => {
                    let Some(Ok(Message::Text(t))) = msg else { return };
                    let ev: Value = serde_json::from_str(&t).unwrap();
                    if ev["type"] == "session.created" {
                        session = ev["data"]["session"].as_str().unwrap().to_string();
                    }
                    if ev["type"] == "computer.commands" {
                        let results: Vec<Value> = ev["data"]["cmds"].as_array().unwrap().iter()
                            .map(|c| json!({"cmd_id": c["cmd_id"], "ok": true, "at": 0.3,
                                            "observed": {"via": "dry-run"}}))
                            .collect();
                        let reply = json!({"type": "computer.command.results", "id": "evt_r",
                            "session": session, "ts": 0.3, "data": {"results": results}});
                        if sink.send(Message::Text(reply.to_string())).await.is_err() { return; }
                    }
                    if events.send(ev).is_err() { return; }
                }
            }
        }
    });
    (out, heard)
}

async fn until(heard: &mut mpsc::UnboundedReceiver<Value>, kind: &str) -> Value {
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), heard.recv())
            .await
            .expect("the brain went quiet")
            .expect("the session ended");
        if ev["type"] == kind {
            return ev;
        }
    }
}

/// One control request, as `pilot-brain mcp` sends it.
async fn ask(path: &std::path::Path, op: &str, args: Value) -> Result<Value, Refusal> {
    let path = path.to_path_buf();
    let op = op.to_string();
    let args: Map<String, Value> = args.as_object().cloned().unwrap_or_default();
    tokio::task::spawn_blocking(move || control::request(&path, &op, args))
        .await
        .unwrap()
}

fn error(text: &str) -> Result<Value, Refusal> {
    Err(Refusal::Error(text.into()))
}

#[tokio::test(flavor = "multi_thread")]
async fn mcp_requests_reach_the_apps_session() {
    let dir = freefall_dir("app");
    let (url, path) = brain(&dir, true, &["done \"opened\""]).await;
    // Before the app connects there is no session to reach.
    assert_eq!(ask(&path, "tasks", json!({})).await, Err(Refusal::Offline));
    let (to_brain, mut heard) = app(&url, true).await;
    let created = until(&mut heard, "session.created").await;
    assert!(created["data"]["owner_proof"].is_string(), "{created}");
    to_brain.send(frame(1)).unwrap();

    let seen = ask(&path, "observe", json!({})).await.unwrap();
    assert_eq!(seen["seq"], 1);
    assert_eq!(seen["mode"], "dry-run");
    assert_eq!(seen["label"], "Listening");
    assert_eq!(seen["tasks"], json!([]));
    let jpeg = seen["jpeg"].as_str().unwrap();
    assert!(jpeg.starts_with("/9j/"), "a base64 JPEG: {}", &jpeg[..8]);

    // Direct commands go through the parser and the gate to the client.
    let ran = ask(&path, "act", json!({"lines": ["click 10 20"]}))
        .await
        .unwrap();
    let ran = ran.as_array().unwrap();
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert!(
        ran[0].as_str().unwrap().starts_with("click 10 20"),
        "{ran:?}"
    );
    let sent = until(&mut heard, "computer.commands").await;
    assert_eq!(sent["data"]["cmds"][0]["line"], "click 10 20", "{sent}");
    assert_eq!(
        ask(&path, "act", json!({"lines": ["not a command"]})).await,
        error("invalid command batch")
    );
    assert_eq!(
        ask(&path, "act", json!({"lines": []})).await,
        error("need a frame and at least one command")
    );
    // Acts make no tasks.
    assert_eq!(ask(&path, "tasks", json!({})).await, Ok(json!([])));

    // Modes: only those the app offers, Drive only with its consent.
    assert_eq!(
        ask(&path, "set_mode", json!({"mode": "drive"})).await,
        error("mode unavailable on this client")
    );
    assert_eq!(
        ask(&path, "set_mode", json!({"mode": "guide"})).await,
        error("mode unavailable on this client")
    );
    assert_eq!(
        ask(
            &path,
            "run_task",
            json!({"text": "drive it", "mode": "drive"})
        )
        .await,
        error("mode unavailable on this client")
    );
    assert_eq!(
        ask(&path, "run_task", json!({"text": "  "})).await,
        error("empty task")
    );

    // A task started over MCP is the model's, never the user's.
    let task = ask(&path, "run_task", json!({"text": "summarize this page"}))
        .await
        .unwrap();
    assert_eq!(task["origin"], "model", "{task}");
    assert_eq!(task["title"], "summarize this page");
    let id = task["task_id"].as_i64().unwrap();
    assert!(id > 100_000, "an id from this session's block: {id}");
    let finished = loop {
        let t = ask(&path, "task_status", json!({"id": id})).await.unwrap();
        if t["state"] != "active" {
            break t;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(finished["state"], "done", "{finished}");
    assert_eq!(finished["outcome"], "completed", "{finished}");
    assert_eq!(
        ask(&path, "task_status", json!({"id": 1})).await,
        error("unknown task: not started in this app session")
    );
    let tasks = ask(&path, "tasks", json!({})).await.unwrap();
    assert_eq!(tasks.as_array().unwrap().len(), 1, "{tasks}");
    assert_eq!(tasks[0]["task_id"], id);

    // A provider other than the brain's own is refused, never swapped.
    let other = ask(
        &path,
        "run_task",
        json!({"text": "x", "provider": "openai:gpt-6"}),
    )
    .await;
    assert!(
        matches!(&other, Err(Refusal::Error(e)) if e.contains("is not allowed")),
        "{other:?}"
    );

    assert_eq!(
        ask(&path, "set_mode", json!({"mode": "background"})).await,
        Ok(json!({"mode": "background"}))
    );
    assert_eq!(
        ask(&path, "set_mode", json!({"mode": "dry-run"})).await,
        Ok(json!({"mode": "dry-run"}))
    );

    // After a stop, the screen is shown again only from a newer frame.
    assert_eq!(
        ask(&path, "stop", json!({})).await,
        Ok(json!({"stopped": true}))
    );
    let waiting = {
        let path = path.clone();
        tokio::spawn(async move { ask(&path, "observe", json!({})).await })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!waiting.is_finished(), "observe waits for a fresh frame");
    to_brain.send(frame(2)).unwrap();
    let seen = waiting.await.unwrap().unwrap();
    assert_eq!(seen["seq"], 2);

    // decide asks the brain's decider, predicate and score questions.
    let answers = ask(
        &path,
        "decide",
        json!({"questions": [
            {"name": "dialog", "kind": "predicate", "instructions": "Is a dialog open?"},
            {"name": "risk", "kind": "score", "instructions": "How risky?", "levels": 5},
        ]}),
    )
    .await
    .unwrap();
    assert_eq!(answers[0]["name"], "dialog");
    assert_eq!(answers[0]["probability"], 0.5);
    assert_eq!(answers[0]["backend"], "fake");
    assert_eq!(answers[1]["score"], 0.0);
    assert_eq!(answers[1]["probability"], Value::Null);
    assert_eq!(
        ask(&path, "nope", json!({})).await,
        error("unknown operation")
    );

    // The MCP server's own bridge reaches the same session.
    let bridge = pilot_brain::mcp::SocketBridge::new(dir.clone(), vec![0]);
    let r = tokio::task::spawn_blocking(move || {
        pilot_brain::mcp::call_tool(&bridge, "pilot_observe", &Map::new())
    })
    .await
    .unwrap();
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["content"][1]["mimeType"], "image/jpeg");

    // The app goes away: MCP clients hear Pilot is not running.
    drop(to_brain);
    drop(heard);
    let mut offline = false;
    for _ in 0..100 {
        if ask(&path, "tasks", json!({})).await == Err(Refusal::Offline) {
            offline = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(offline, "the closed session is no longer reached");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_never_drives_without_the_apps_consent() {
    let dir = freefall_dir("consent");
    let (url, path) = brain(&dir, true, &["done \"x\""]).await;
    let (_to_brain, mut heard) = app_offering(&url, true, &["dry-run", "drive"]).await;
    until(&mut heard, "session.created").await;
    let refused = error("drive requires explicit app consent");
    assert_eq!(
        ask(
            &path,
            "run_task",
            json!({"text": "click it", "mode": "drive"})
        )
        .await,
        refused
    );
    assert_eq!(
        ask(&path, "set_mode", json!({"mode": "drive"})).await,
        refused
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_interrupts_an_act_waiting_on_the_client() {
    let dir = freefall_dir("stop");
    let (url, path) = brain(&dir, true, &[]).await;
    // A client that never answers commands: the act waits for it.
    let (ws, _) = connect_async(&url).await.unwrap();
    let (mut sink, mut source) = ws.split();
    let nonce = "m".repeat(40);
    let create = json!({"type": "session.create", "id": "evt_c0", "ts": 0.1, "data": {
        "client": "test", "displays": [{"id": 1, "width_pt": 128, "height_pt": 96, "scale": 1, "origin": [0, 0]}],
        "modes": ["dry-run"], "mode": "dry-run",
        "owner_nonce": nonce, "owner_proof": owner::proof(TOKEN, APP_ROLE, &nonce)}});
    sink.send(Message::Text(create.to_string())).await.unwrap();
    sink.send(frame(1)).await.unwrap();
    tokio::spawn(async move { while source.next().await.is_some() {} });
    // Wait until the session is reachable.
    let mut ready = false;
    for _ in 0..100 {
        if ask(&path, "observe", json!({})).await.is_ok() {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(ready);
    let acting = {
        let path = path.clone();
        tokio::spawn(async move { ask(&path, "act", json!({"lines": ["click 1 1"]})).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        ask(&path, "set_mode", json!({"mode": "dry-run"})).await,
        error("busy, stop the active task first"),
        "an act owns the session"
    );
    assert_eq!(
        ask(&path, "stop", json!({})).await,
        Ok(json!({"stopped": true}))
    );
    assert_eq!(acting.await.unwrap(), error("interrupted"));
    drop(sink);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_sessions_are_not_guessed_between() {
    // A brain started by hand (no owner) serves any local client: with two,
    // control does not pick one.
    let dir = freefall_dir("two");
    let (url, path) = brain(&dir, false, &[]).await;
    let (_a, mut heard_a) = app(&url, false).await;
    until(&mut heard_a, "session.created").await;
    let (_b, mut heard_b) = app(&url, false).await;
    until(&mut heard_b, "session.created").await;
    assert_eq!(
        ask(&path, "tasks", json!({})).await,
        error("connect only one app for MCP control")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_never_gets_a_session_to_be_reached() {
    let dir = freefall_dir("stranger");
    let (url, path) = brain(&dir, true, &[]).await;
    let (_tx, mut heard) = app(&url, false).await;
    // Refused at session.create: nothing is heard, and control stays offline.
    assert!(
        tokio::time::timeout(Duration::from_secs(2), heard.recv())
            .await
            .map_or(true, |ev| ev.is_none()),
        "the stranger got a session"
    );
    assert_eq!(ask(&path, "tasks", json!({})).await, Err(Refusal::Offline));
}
