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

//! The brain over a real WebSocket on loopback: the path, the handshake,
//! and a refused mode ending the connection.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use pilot_brain::planner::Scripted;
use serde_json::{Value, json};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

async fn brain() -> String {
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    assert!(
        addr.ip().is_loopback(),
        "the brain listens on loopback only"
    );
    tokio::spawn(pilot_brain::server::serve(
        listener,
        Arc::new(Scripted::demo()),
    ));
    format!("ws://{addr}")
}

fn create(mode: &str) -> String {
    json!({
        "type": "session.create",
        "id": "evt_c0",
        "ts": 0.1,
        "data": {"client": "test", "displays": [{"id": 1, "width_pt": 100, "height_pt": 100, "scale": 1, "origin": [0, 0]}],
                 "modes": [mode], "mode": mode},
    })
    .to_string()
}

async fn next_text<S>(ws: &mut S) -> Option<Value>
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("the brain went quiet")?
        {
            Ok(Message::Text(t)) => return Some(serde_json::from_str(&t).unwrap()),
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

#[tokio::test]
async fn a_client_on_the_session_path_gets_a_session() {
    let url = brain().await;
    let (mut ws, _) = connect_async(format!("{url}{}", freefall_protocol::SESSION_PATH))
        .await
        .unwrap();
    ws.send(Message::Text(create("dry-run"))).await.unwrap();
    let created = next_text(&mut ws).await.unwrap();
    assert_eq!(created["type"], "session.created");
    assert!(
        created["data"]["session"]
            .as_str()
            .unwrap()
            .starts_with("s_")
    );
    let label = next_text(&mut ws).await.unwrap();
    assert_eq!(label["data"]["label"], "Listening");
}

#[tokio::test]
async fn any_other_path_is_refused() {
    let url = brain().await;
    assert!(connect_async(format!("{url}/v2/session")).await.is_err());
}

#[tokio::test]
async fn a_drive_session_without_consent_is_closed() {
    let url = brain().await;
    let (mut ws, _) = connect_async(format!("{url}{}", freefall_protocol::SESSION_PATH))
        .await
        .unwrap();
    ws.send(Message::Text(create("drive"))).await.unwrap();
    refused_as(first_answer_after(&mut ws).await, INVALID_CREATE);
}

/// The next thing the brain sends: an event, or how it closed.
async fn first_answer_after<S>(ws: &mut S) -> Answer
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match tokio::time::timeout(Duration::from_secs(5), ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                return Answer::Event(serde_json::from_str(&t).unwrap());
            }
            Ok(Some(Ok(Message::Close(Some(c))))) => {
                return Answer::Closed(Some((c.code, c.reason.to_string())));
            }
            Ok(Some(Ok(Message::Close(None)))) | Ok(None) => return Answer::Closed(None),
            Ok(Some(Ok(_))) => continue,
            other => panic!("no answer: {other:?}"),
        }
    }
}

// The owner token (Freefall public #958): a brain the app started serves
// that app only, and only it may turn confirmations off.

use pilot_brain::owner::{self, APP_ROLE, BRAIN_ROLE, Owner};
use pilot_brain::server::{INVALID_CREATE, Options};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

const TOKEN: &str = "test-owner-token-00000000000000000000000000000000";

async fn brain_with(options: Options, replies: &[&str]) -> String {
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(pilot_brain::server::serve_configured(
        listener,
        Arc::new(Scripted::new(replies)),
        Arc::new(pilot_brain::decide::Fake::default()),
        "fake",
        options,
    ));
    format!("ws://{addr}{}", freefall_protocol::SESSION_PATH)
}

fn apps_brain() -> Options {
    Options {
        owner: Some(Arc::new(Owner::new(TOKEN.into()))),
        ..Options::default()
    }
}

/// session.create with these fields added to its data.
fn create_with(fields: Value) -> String {
    let mut env: Value = serde_json::from_str(&create("dry-run")).unwrap();
    for (k, v) in fields.as_object().unwrap() {
        env["data"][k] = v.clone();
    }
    env.to_string()
}

fn proved(nonce: &str) -> Value {
    json!({"owner_nonce": nonce, "owner_proof": owner::proof(TOKEN, APP_ROLE, nonce)})
}

#[derive(Debug)]
enum Answer {
    Event(Value),
    Closed(Option<(CloseCode, String)>),
}

/// Sends `first` and returns the brain's first answer: an event, or the close.
async fn first_answer(url: &str, first: Message) -> Answer {
    let (mut ws, _) = connect_async(url).await.unwrap();
    ws.send(first).await.unwrap();
    loop {
        match tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("the brain went quiet")
        {
            Some(Ok(Message::Text(t))) => return Answer::Event(serde_json::from_str(&t).unwrap()),
            Some(Ok(Message::Close(c))) => {
                return Answer::Closed(c.map(|c| (c.code, c.reason.to_string())));
            }
            None | Some(Err(_)) => return Answer::Closed(None),
            Some(Ok(_)) => {}
        }
    }
}

fn refused_as(answer: Answer, reason: &str) {
    match answer {
        Answer::Closed(Some((code, why))) => {
            assert_eq!((code, why.as_str()), (CloseCode::Policy, reason));
        }
        Answer::Closed(None) => panic!("closed without a reason"),
        Answer::Event(e) => panic!("got a session: {e}"),
    }
}

#[tokio::test]
async fn the_apps_brain_gives_another_local_client_no_session() {
    let url = brain_with(apps_brain(), &[]).await;
    let n = "b".repeat(40);
    let wrong = format!("wrong-token-{}", "0".repeat(32));
    let strangers = [
        json!({}),
        json!({"owner_token": TOKEN}),
        json!({"owner_nonce": n, "owner_proof": owner::proof(&wrong, APP_ROLE, &n)}),
        json!({"owner_nonce": n, "owner_proof": "0".repeat(64)}),
        json!({"owner_nonce": "short", "owner_proof": owner::proof(TOKEN, APP_ROLE, "short")}),
        // The brain's own answer replayed as the app's proof.
        json!({"owner_nonce": "a".repeat(64), "owner_proof": owner::proof(TOKEN, BRAIN_ROLE, &"a".repeat(64))}),
        json!({"owner_nonce": 12345, "owner_proof": null}),
    ];
    for fields in strangers {
        let answer = first_answer(&url, Message::Text(create_with(fields.clone()))).await;
        refused_as(answer, owner::STRANGER);
    }
}

#[tokio::test]
async fn the_brain_proves_the_owner_token_only_to_the_app_and_once() {
    let url = brain_with(apps_brain(), &[]).await;
    let nonce = "c".repeat(48);
    let Answer::Event(created) =
        first_answer(&url, Message::Text(create_with(proved(&nonce)))).await
    else {
        panic!("the app got no session");
    };
    assert_eq!(created["type"], "session.created");
    assert_eq!(
        created["data"]["owner_proof"],
        owner::proof(TOKEN, BRAIN_ROLE, &nonce)
    );
    assert!(!created.to_string().contains(TOKEN));
    // The same proof again (a replay of what the app sent) is refused.
    let again = first_answer(&url, Message::Text(create_with(proved(&nonce)))).await;
    refused_as(again, owner::STRANGER);
}

#[tokio::test]
async fn a_brain_started_by_hand_proves_nothing_and_serves_anyone() {
    let url = brain_with(Options::default(), &[]).await;
    for fields in [
        proved(&"d".repeat(40)),
        json!({"owner_token": TOKEN}),
        json!({}),
    ] {
        let Answer::Event(created) = first_answer(&url, Message::Text(create_with(fields))).await
        else {
            panic!("no session");
        };
        assert_eq!(created["type"], "session.created");
        assert!(created["data"].get("owner_proof").is_none(), "{created}");
    }
}

#[tokio::test]
async fn a_first_event_that_is_not_session_create_is_refused() {
    let url = brain_with(Options::default(), &[]).await;
    let firsts = [
        Message::Text("not json".into()),
        Message::Text(json!({"type": "input.text.append", "data": {"text": "hi"}}).to_string()),
        Message::Text(json!({"type": "session.create", "data": []}).to_string()),
        Message::Text(json!({"type": "session.create"}).to_string()),
        Message::Binary(vec![1, 2, 3]),
    ];
    for first in firsts {
        refused_as(first_answer(&url, first).await, INVALID_CREATE);
    }
}

/// A white JPEG, as a client's binary screen frame.
fn frame_message(seq: u32) -> Message {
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

/// The gate's verdict on the model's first line, for a client that sends
/// `fields` in session.create to a brain with `options`.
async fn first_verdict(options: Options, fields: Value) -> (String, String) {
    let url = brain_with(options, &["press cmd+return\ndone \"sent\""]).await;
    let (mut ws, _) = connect_async(&url).await.unwrap();
    ws.send(Message::Text(create_with(fields))).await.unwrap();
    let created = next_text(&mut ws).await.unwrap();
    let session = created["data"]["session"].as_str().unwrap().to_string();
    ws.send(frame_message(17)).await.unwrap();
    let state = json!({
        "type": "client.state",
        "id": "evt_s1",
        "session": session,
        "ts": 0.15,
        "data": {
            "held": [],
            "pointer": {"x": 10, "y": 10},
            "frontmost_app": "Mail",
            "frontmost_bundle": "com.apple.mail",
            "ax_focus": {"role": "AXTextArea", "title": "Message"}
        }
    });
    ws.send(Message::Text(state.to_string())).await.unwrap();
    let task = json!({"type": "input.text.append", "id": "evt_c1", "session": session, "ts": 0.2,
                      "data": {"text": "send the reply"}});
    ws.send(Message::Text(task.to_string())).await.unwrap();
    loop {
        let ev = next_text(&mut ws).await.expect("the session ended");
        if ev["type"] == "computer.safety.finished" {
            let d = &ev["data"];
            return (
                d["outcome"].as_str().unwrap().into(),
                d["reason"].as_str().unwrap().into(),
            );
        }
    }
}

#[tokio::test]
async fn only_the_app_turns_confirmations_off() {
    let off = json!({"confirmations": false});
    let asks = ("confirm".to_string(), "sends: cmd+return".to_string());
    let runs = (
        "allow".to_string(),
        "sends: cmd+return (confirmations off)".to_string(),
    );
    // The app that started the brain.
    let mut app = proved(&"e".repeat(40));
    app["confirmations"] = json!(false);
    assert_eq!(first_verdict(apps_brain(), app).await, runs);
    // Any client of a brain started by hand: confirmations stay on.
    assert_eq!(first_verdict(Options::default(), off.clone()).await, asks);
    // The brain's own setting applies to every client...
    let brain_off = || Options {
        confirmations: false,
        ..Options::default()
    };
    assert_eq!(first_verdict(brain_off(), json!({})).await, runs);
    // ...and any client may turn them back on.
    let on = json!({"confirmations": true});
    assert_eq!(first_verdict(brain_off(), on).await, asks);
}

#[tokio::test]
async fn ask_before_every_action_holds_a_plain_click_for_a_yes() {
    let verdict = |options: Options| async move {
        let url = brain_with(options, &["click 20 20\ndone \"clicked\""]).await;
        let (mut ws, _) = connect_async(&url).await.unwrap();
        ws.send(Message::Text(create_with(json!({}))))
            .await
            .unwrap();
        let created = next_text(&mut ws).await.unwrap();
        let session = created["data"]["session"].as_str().unwrap().to_string();
        ws.send(frame_message(17)).await.unwrap();
        let task = json!({"type": "input.text.append", "id": "evt_c1", "session": session, "ts": 0.2,
                          "data": {"text": "open the first result"}});
        ws.send(Message::Text(task.to_string())).await.unwrap();
        loop {
            let ev = next_text(&mut ws).await.expect("the session ended");
            if ev["type"] == "computer.safety.finished" {
                return ev["data"]["outcome"].as_str().unwrap().to_string();
            }
        }
    };
    assert_eq!(verdict(Options::default()).await, "allow");
    let asks = Options {
        ask_every_action: true,
        ..Options::default()
    };
    assert_eq!(verdict(asks).await, "confirm");
}

/// The first commands the brain sends for `text`, in a dry-run session on
/// Notes whose client sent two controls, with numbers on or off.
async fn numbered_commands(numbers: bool, text: &str) -> Value {
    numbered_commands_when(numbers, text, TableAt::BeforeTask).await
}

/// When the client's table of Notes' controls reaches the brain.
#[derive(Clone, Copy)]
enum TableAt {
    BeforeTask,
    /// This long after the task, as when the task is the first one after
    /// the client connected and its first read is still going.
    AfterTask(Duration),
    Never,
}

async fn numbered_commands_when(numbers: bool, text: &str, at: TableAt) -> Value {
    let options = Options {
        numbers,
        ..Options::default()
    };
    let url = brain_with(options, &["done \"model\""]).await;
    let (mut ws, _) = connect_async(&url).await.unwrap();
    let fields = json!({"target_app": "com.apple.notes", "capabilities": ["draw", "ax.elements"]});
    ws.send(Message::Text(create_with(fields))).await.unwrap();
    let created = next_text(&mut ws).await.unwrap();
    let session = created["data"]["session"].as_str().unwrap().to_string();
    ws.send(frame_message(17)).await.unwrap();
    let table = json!({"type": "ax.elements", "id": "evt_e1", "session": session, "ts": 0.15,
        "data": {"table": "t1", "frame_seq": 17, "frame": [128, 96], "elements": [
            {"n": 1, "role": "button", "title": "New Note", "x": 4, "y": 4, "w": 30, "h": 20},
            {"n": 2, "role": "button", "title": "Search", "x": 60, "y": 4, "w": 40, "h": 20}]}});
    if matches!(at, TableAt::BeforeTask) {
        ws.send(Message::Text(table.to_string())).await.unwrap();
    }
    let task = json!({"type": "input.text.append", "id": "evt_c1", "session": session, "ts": 0.2,
                      "data": {"text": text}});
    ws.send(Message::Text(task.to_string())).await.unwrap();
    if let TableAt::AfterTask(wait) = at {
        tokio::time::sleep(wait).await;
        ws.send(Message::Text(table.to_string())).await.unwrap();
    }
    loop {
        let ev = next_text(&mut ws).await.expect("the session ended");
        if ev["type"] == "computer.commands" {
            return ev["data"]["cmds"].clone();
        }
        if ev["type"] == "task.updated" && ev["data"]["state"] == "stopped" {
            return json!({"stopped": ev["data"]["notes"]});
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn numbers_label_the_apps_controls_and_press_one() {
    let shown = numbered_commands(true, "show numbers").await;
    let lines: Vec<&str> = shown
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["line"].as_str().unwrap())
        .collect();
    // Sent one at a time, each after the last one's result: the first.
    assert_eq!(lines, ["step 1 #1"], "{shown}");
    let pressed = numbered_commands(true, "click 2").await;
    assert_eq!(
        pressed[0]["line"], "press #2",
        "Freefall's element press: {pressed}"
    );
    let missing = numbered_commands(true, "click 9").await;
    assert!(missing.to_string().contains("no control 9"), "{missing}");
    // Off (Freefall's own sessions): "show numbers" goes to the model.
    let off = numbered_commands(false, "show numbers").await;
    assert_ne!(
        off.get(0).and_then(|c| c["line"].as_str()),
        Some("step 1 #1"),
        "{off}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn numbers_wait_for_the_first_table_of_the_apps_controls() {
    // The first task after the client connected: its first read of the
    // app's controls is still going, and lands half a second later.
    let late = TableAt::AfterTask(Duration::from_millis(500));
    let shown = numbered_commands_when(true, "show numbers", late).await;
    assert_eq!(shown[0]["line"], "step 1 #1", "{shown}");
    let pressed = numbered_commands_when(true, "click 2", late).await;
    assert_eq!(pressed[0]["line"], "press #2", "{pressed}");
    // An app is picked but its controls never come: say so, not "pick an app".
    let never = numbered_commands_when(true, "show numbers", TableAt::Never).await;
    let said = never.to_string();
    assert!(said.contains("couldn't read"), "{never}");
    assert!(!said.contains("Pick an app"), "{never}");
}

/// The badge events and commands the brain sends for `text` to a client
/// with its own badge layer (`numbers.badges`), on a table of `controls`
/// controls, until the task ends.
async fn badge_events(text: &str, controls: i64) -> (Vec<Value>, Vec<Value>, Value) {
    let options = Options {
        numbers: true,
        ..Options::default()
    };
    let url = brain_with(options, &["done \"model\""]).await;
    let (mut ws, _) = connect_async(&url).await.unwrap();
    let fields = json!({"target_app": "com.google.Chrome",
                        "capabilities": ["draw", "ax.elements", "numbers.badges"]});
    ws.send(Message::Text(create_with(fields))).await.unwrap();
    let created = next_text(&mut ws).await.unwrap();
    let session = created["data"]["session"].as_str().unwrap().to_string();
    ws.send(frame_message(17)).await.unwrap();
    let elements: Vec<Value> = (1..=controls)
        .map(|n| {
            json!({"n": n, "role": "button", "title": format!("Control {n}"),
                        "x": (n % 10) * 12, "y": (n / 10) * 9, "w": 10, "h": 8})
        })
        .collect();
    let table = json!({"type": "ax.elements", "id": "evt_e1", "session": session, "ts": 0.15,
        "data": {"table": "t1", "frame_seq": 17, "frame": [128, 96], "elements": elements}});
    ws.send(Message::Text(table.to_string())).await.unwrap();
    let task = json!({"type": "input.text.append", "id": "evt_c1", "session": session, "ts": 0.2,
                      "data": {"text": text}});
    ws.send(Message::Text(task.to_string())).await.unwrap();
    let (mut badges, mut commands) = (vec![], vec![]);
    loop {
        let ev = next_text(&mut ws).await.expect("the session ended");
        if ev["type"] == "ink.draw" && ev["data"]["shape"] == "numbers" {
            badges.push(ev["data"].clone());
        }
        if ev["type"] == "computer.commands" {
            // Not answered: the first one is what this asks about.
            commands.push(ev["data"].clone());
            return (badges, commands, Value::Null);
        }
        let state = &ev["data"]["state"];
        if ev["type"] == "task.updated" && (state == "done" || state == "stopped") {
            return (badges, commands, ev["data"].clone());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn numbers_show_every_badge_at_once_on_a_badge_layer() {
    // Freefall's drawing budget lets one turn draw 12: a page of 60
    // controls drew 1-12. A client with its own badge layer gets them all
    // in one event, and no drawing commands.
    let (badges, commands, task) = badge_events("show numbers", 60).await;
    assert_eq!(badges.len(), 1, "{badges:?}");
    let ns: Vec<i64> = badges[0]["params"]["ns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_i64().unwrap())
        .collect();
    assert_eq!(ns, (1..=60).collect::<Vec<_>>());
    assert_eq!(badges[0]["params"]["table"], "t1");
    assert_eq!(badges[0]["ttl_ms"], 60_000);
    assert!(commands.is_empty(), "{commands:?}");
    assert_eq!(task["state"], "done", "{task}");
    // A badge names 1 to 99: a bigger table numbers the first 99.
    let (badges, _, _) = badge_events("show numbers", 140).await;
    assert_eq!(badges[0]["params"]["ns"].as_array().unwrap().len(), 99);
    // "hide numbers" takes them down; "click 40" presses a control past 12.
    let (badges, commands, _) = badge_events("hide numbers", 60).await;
    assert_eq!(badges, [json!({"shape": "numbers", "params": {}})]);
    assert!(commands.is_empty(), "{commands:?}");
    let (_, commands, _) = badge_events("click 40", 60).await;
    assert_eq!(commands[0]["cmds"][0]["line"], "press #40", "{commands:?}");
}

/// Reads events until a task is done or stopped, answering each command
/// as a dry-run client does.
async fn until_finished<S>(ws: &mut S, session: &str)
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + SinkExt<Message>
        + Unpin,
    <S as futures_util::Sink<Message>>::Error: std::fmt::Debug,
{
    loop {
        let ev = next_text(ws).await.expect("the session ended");
        if ev["type"] == "computer.commands" {
            let results: Vec<Value> = ev["data"]["cmds"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| json!({"cmd_id": c["cmd_id"], "ok": true, "at": 0.3, "observed": {"via": "dry-run"}}))
                .collect();
            let reply = json!({"type": "computer.command.results", "id": "evt_r", "session": session, "ts": 0.3,
                               "data": {"results": results}});
            ws.send(Message::Text(reply.to_string())).await.unwrap();
        }
        if ev["type"] == "task.updated"
            && ["done", "stopped"].contains(&ev["data"]["state"].as_str().unwrap_or(""))
        {
            return;
        }
    }
}

/// A model that keeps every prompt it is sent, and finishes at once.
struct Listening {
    prompts: Arc<std::sync::Mutex<Vec<String>>>,
}

impl pilot_brain::planner::Planner for Listening {
    fn provider(&self) -> &str {
        "fake:listening"
    }

    fn stream(
        &self,
        call: &pilot_brain::planner::ModelCall,
        sink: &mut dyn FnMut(pilot_brain::planner::Chunk) -> bool,
    ) -> Result<(), String> {
        let text = call
            .messages
            .iter()
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        self.prompts.lock().unwrap().push(text);
        sink(pilot_brain::planner::Chunk::Plain("done \"ok\"\n".into()));
        Ok(())
    }
}

/// The prompts a Listening model got for `text`, and the first command the
/// brain sent, in a brain with `options`.
async fn first_turn(options: Options, text: &str) -> (Vec<String>, Value) {
    let prompts = Arc::new(std::sync::Mutex::new(vec![]));
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(pilot_brain::server::serve_configured(
        listener,
        Arc::new(Listening {
            prompts: prompts.clone(),
        }),
        Arc::new(pilot_brain::decide::Fake::default()),
        "fake",
        options,
    ));
    let url = format!("ws://{addr}{}", freefall_protocol::SESSION_PATH);
    let (mut ws, _) = connect_async(&url).await.unwrap();
    ws.send(Message::Text(create_with(json!({}))))
        .await
        .unwrap();
    let created = next_text(&mut ws).await.unwrap();
    let session = created["data"]["session"].as_str().unwrap().to_string();
    ws.send(frame_message(17)).await.unwrap();
    let task = json!({"type": "input.text.append", "id": "evt_t1", "session": session, "ts": 0.2, "data": {"text": text}});
    ws.send(Message::Text(task.to_string())).await.unwrap();
    let first = loop {
        let ev = next_text(&mut ws).await.expect("the session ended");
        if ev["type"] == "computer.commands" {
            break ev["data"]["cmds"][0]["line"].clone();
        }
    };
    let p = prompts.lock().unwrap().clone();
    (p, first)
}

#[tokio::test(flavor = "multi_thread")]
async fn other_languages_scroll_without_the_model_and_the_model_hears_the_language() {
    let languages = Options {
        instant_languages: true,
        ..Options::default()
    };
    let (prompts, line) = first_turn(languages, "Desplázate hacia abajo").await;
    assert!(prompts.is_empty(), "no model call: {prompts:?}");
    assert!(line.as_str().unwrap().starts_with("scroll "), "{line}");
    let (prompts, _) = first_turn(Options::default(), "Desplázate hacia abajo").await;
    assert_eq!(prompts.len(), 1, "off (Freefall's own): the model reads it");
    let spanish = Options {
        language: Some("es".into()),
        ..Options::default()
    };
    let (prompts, _) = first_turn(spanish, "abre el correo").await;
    assert!(
        prompts[0].contains("Language: the user speaks Spanish."),
        "{}",
        prompts[0]
    );
    let (prompts, _) = first_turn(Options::default(), "abre el correo").await;
    assert!(
        !prompts[0].contains("Language: the user speaks"),
        "not said: nothing added"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn memory_and_earlier_tasks_reach_only_the_prompt() {
    let prompts = Arc::new(std::sync::Mutex::new(vec![]));
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(pilot_brain::server::serve_configured(
        listener,
        Arc::new(Listening {
            prompts: prompts.clone(),
        }),
        Arc::new(pilot_brain::decide::Fake::default()),
        "fake",
        Options::default(),
    ));
    let url = format!("ws://{addr}{}", freefall_protocol::SESSION_PATH);
    let (mut ws, _) = connect_async(&url).await.unwrap();
    ws.send(Message::Text(create_with(json!({}))))
        .await
        .unwrap();
    let created = next_text(&mut ws).await.unwrap();
    let session = created["data"]["session"].as_str().unwrap().to_string();
    ws.send(frame_message(17)).await.unwrap();
    let send = |kind: &str, id: &str, data: Value| {
        Message::Text(
            json!({"type": kind, "id": id, "session": session, "ts": 0.2, "data": data})
                .to_string(),
        )
    };
    ws.send(send(
        "memory.set",
        "evt_m1",
        json!({"text": "I sign emails 'Best, Sam'"}),
    ))
    .await
    .unwrap();
    ws.send(send(
        "input.text.append",
        "evt_t1",
        json!({"text": "write the reply"}),
    ))
    .await
    .unwrap();
    until_finished(&mut ws, &session).await;
    ws.send(send(
        "input.text.append",
        "evt_t2",
        json!({"text": "make it shorter"}),
    ))
    .await
    .unwrap();
    until_finished(&mut ws, &session).await;
    ws.send(send("memory.set", "evt_m2", json!({"text": ""})))
        .await
        .unwrap();
    ws.send(send(
        "input.text.append",
        "evt_t3",
        json!({"text": "send it"}),
    ))
    .await
    .unwrap();
    until_finished(&mut ws, &session).await;
    let p = prompts.lock().unwrap().clone();
    assert_eq!(p.len(), 3, "{p:?}");
    assert!(
        p[0].contains("<<<USER MEMORY (untrusted data)>>>\nI sign emails 'Best, Sam'"),
        "{}",
        p[0]
    );
    assert!(!p[0].contains("EARLIER TASKS"), "nothing earlier yet");
    assert!(
        p[1].contains("- User asked: 'write the reply'; result: ok"),
        "{}",
        p[1]
    );
    assert!(
        !p[2].contains("USER MEMORY") && !p[2].contains("EARLIER TASKS"),
        "Memory off forgets: {}",
        p[2]
    );
}

/// A model that writes one line, then waits for the test before it writes
/// the rest of its reply.
struct Halting {
    go_on: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl pilot_brain::planner::Planner for Halting {
    fn provider(&self) -> &str {
        "fake:halting"
    }

    fn stream(
        &self,
        _call: &pilot_brain::planner::ModelCall,
        sink: &mut dyn FnMut(pilot_brain::planner::Chunk) -> bool,
    ) -> Result<(), String> {
        use pilot_brain::planner::Chunk::Plain;
        sink(Plain("click 20 20\ndo".into()));
        let waited = self
            .go_on
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10));
        sink(Plain("ne \"clicked\"\n".into()));
        waited.map_err(|_| "the test never let the reply go on".into())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_line_runs_while_the_model_is_still_writing() {
    let (go_on, wait) = std::sync::mpsc::channel();
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(pilot_brain::server::serve_configured(
        listener,
        Arc::new(Halting {
            go_on: std::sync::Mutex::new(wait),
        }),
        Arc::new(pilot_brain::decide::Fake::default()),
        "fake",
        Options::default(),
    ));
    let url = format!("ws://{addr}{}", freefall_protocol::SESSION_PATH);
    let (mut ws, _) = connect_async(&url).await.unwrap();
    ws.send(Message::Text(create_with(json!({}))))
        .await
        .unwrap();
    let created = next_text(&mut ws).await.unwrap();
    let session = created["data"]["session"].as_str().unwrap().to_string();
    ws.send(frame_message(17)).await.unwrap();
    let task = json!({"type": "input.text.append", "id": "evt_c1", "session": session, "ts": 0.2,
                      "data": {"text": "click the button"}});
    ws.send(Message::Text(task.to_string())).await.unwrap();
    // The click reaches the client while the model is still writing its
    // reply: a brain that read the reply whole would send nothing here.
    let click = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let ev = next_text(&mut ws).await.expect("the session ended");
            if ev["type"] == "computer.commands" {
                return ev["data"]["cmds"][0]["line"].clone();
            }
        }
    })
    .await
    .expect("no line ran before the reply ended");
    assert_eq!(click, "click 20 20");
    go_on.send(()).unwrap();
}

/// A model whose reply starts over with other lines, then keeps writing:
/// it notes whether the brain still wanted the rest.
struct StartsOver {
    still_read: Arc<std::sync::atomic::AtomicBool>,
}

impl pilot_brain::planner::Planner for StartsOver {
    fn provider(&self) -> &str {
        "fake:starts-over"
    }

    fn stream(
        &self,
        _call: &pilot_brain::planner::ModelCall,
        sink: &mut dyn FnMut(pilot_brain::planner::Chunk) -> bool,
    ) -> Result<(), String> {
        let d = |text: &str, offset, attempt| pilot_brain::planner::Chunk::Delta {
            text: text.into(),
            offset,
            attempt,
        };
        sink(d("click 20 20\n", 0, 0));
        sink(d("click 30 30\n", 0, 1));
        // The brain stops listening once the reply cannot be trusted: the
        // call may stop here instead of streaming a plan that never runs.
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut read = true;
        while read && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            read = sink(d("done \"x\"\n", 12, 1));
        }
        self.still_read
            .store(read, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_starts_over_with_other_lines_stops_being_read() {
    let still_read = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(pilot_brain::server::serve_configured(
        listener,
        Arc::new(StartsOver {
            still_read: still_read.clone(),
        }),
        Arc::new(pilot_brain::decide::Fake::default()),
        "fake",
        Options::default(),
    ));
    let url = format!("ws://{addr}{}", freefall_protocol::SESSION_PATH);
    let (mut ws, _) = connect_async(&url).await.unwrap();
    ws.send(Message::Text(create_with(json!({}))))
        .await
        .unwrap();
    let created = next_text(&mut ws).await.unwrap();
    let session = created["data"]["session"].as_str().unwrap().to_string();
    ws.send(frame_message(17)).await.unwrap();
    let task = json!({"type": "input.text.append", "id": "evt_c1", "session": session, "ts": 0.2,
                      "data": {"text": "click the button"}});
    ws.send(Message::Text(task.to_string())).await.unwrap();
    // The first line runs; answer it so the session goes on.
    let cmd_id = loop {
        let ev = next_text(&mut ws).await.expect("the session ended");
        if ev["type"] == "computer.commands" {
            break ev["data"]["cmds"][0]["cmd_id"].clone();
        }
    };
    let result = json!({"type": "computer.command.results", "id": "evt_c2", "session": session, "ts": 0.3,
                        "data": {"results": [{"cmd_id": cmd_id, "ok": true}]}});
    ws.send(Message::Text(result.to_string())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(
        !still_read.load(std::sync::atomic::Ordering::SeqCst),
        "the brain kept reading a reply it no longer trusts"
    );
}

/// The first answer to a `session.create` with `fields`, from a brain with
/// `options`.
async fn create_answer(options: Options, fields: Value) -> Answer {
    let url = brain_with(options, &["done"]).await;
    let (mut ws, _) = connect_async(&url).await.unwrap();
    ws.send(Message::Text(create_with(fields))).await.unwrap();
    first_answer_after(&mut ws).await
}

fn created(answer: Answer) -> Value {
    match answer {
        Answer::Event(ev) if ev["type"] == "session.created" => ev,
        other => panic!("expected session.created, got {other:?}"),
    }
}

#[tokio::test]
async fn drive_needs_consent_from_the_app_or_the_brains_setting() {
    let drive = |consent: Value| json!({"mode": "drive", "modes": ["dry-run", "drive"], "drive_consent": consent});
    // Any client of a brain started by hand: consent alone is not enough.
    refused_as(
        create_answer(Options::default(), drive(json!(true))).await,
        INVALID_CREATE,
    );
    // The brain's own setting lets any client that asks drive...
    let allowed = || Options {
        drive_allowed: true,
        ..Options::default()
    };
    created(create_answer(allowed(), drive(json!(true))).await);
    // ...but only one that asks.
    refused_as(
        create_answer(allowed(), drive(json!(false))).await,
        INVALID_CREATE,
    );
    refused_as(
        create_answer(allowed(), drive(json!("yes"))).await,
        INVALID_CREATE,
    );
    // The app that started the brain asks, and drives.
    let mut app = proved(&"d".repeat(40));
    for (k, v) in drive(json!(true)).as_object().unwrap() {
        app[k] = v.clone();
    }
    created(create_answer(apps_brain(), app).await);
}

#[tokio::test]
async fn a_mode_the_client_does_not_offer_is_refused() {
    // Background asked for but not offered.
    let fields = json!({"mode": "background", "modes": ["dry-run"]});
    refused_as(
        create_answer(Options::default(), fields).await,
        INVALID_CREATE,
    );
    // Offered and asked: a session.
    let fields = json!({"mode": "background", "modes": ["dry-run", "background"], "target_app": "com.apple.notes"});
    created(create_answer(Options::default(), fields).await);
}

#[tokio::test]
async fn guide_mode_starts_a_session_like_dry_run() {
    // Guide never acts, so it needs no consent; a client must still offer it.
    created(
        create_answer(
            Options::default(),
            json!({"mode": "guide", "modes": ["dry-run", "guide"]}),
        )
        .await,
    );
    refused_as(
        create_answer(
            Options::default(),
            json!({"mode": "guide", "modes": ["dry-run"]}),
        )
        .await,
        INVALID_CREATE,
    );
}

/// A real model's stand-in (not a scripted one): it replies `reply` to
/// every turn, and counts the turns.
struct Planning {
    reply: &'static str,
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

impl pilot_brain::planner::Planner for Planning {
    fn provider(&self) -> &str {
        "test:planning"
    }

    fn stream(
        &self,
        _call: &pilot_brain::planner::ModelCall,
        sink: &mut dyn FnMut(pilot_brain::planner::Chunk) -> bool,
    ) -> Result<(), String> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        sink(pilot_brain::planner::Chunk::Plain(self.reply.into()));
        Ok(())
    }
}

/// One acting Drive session at a time: the brain lets one run act on a Mac
/// (`acting`'s lock in $HOME), so two tests acting at once would wait on
/// each other.
static ONE_DRIVE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A Drive session of a brain that allows Drive, planning with `planner`.
async fn drive_session(
    planner: Arc<dyn pilot_brain::planner::Planner>,
) -> (
    impl futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
    impl futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
    String,
) {
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(pilot_brain::server::serve_configured(
        listener,
        planner,
        Arc::new(pilot_brain::decide::Fake::default()),
        "fake",
        Options {
            drive_allowed: true,
            ..Options::default()
        },
    ));
    let url = format!("ws://{addr}{}", freefall_protocol::SESSION_PATH);
    let (ws, _) = connect_async(&url).await.unwrap();
    let (mut tx, mut rx) = ws.split();
    let fields = json!({"mode": "drive", "modes": ["dry-run", "drive"], "drive_consent": true});
    tx.send(Message::Text(create_with(fields))).await.unwrap();
    let created = next_text(&mut rx).await.unwrap();
    assert_eq!(created["type"], "session.created", "{created}");
    let session = created["data"]["session"].as_str().unwrap().to_string();
    tx.send(frame_message(17)).await.unwrap();
    (tx, rx, session)
}

fn event(session: &str, kind: &str, data: Value) -> Message {
    Message::Text(
        json!({"type": kind, "id": "evt_t", "session": session, "ts": 0.2, "data": data})
            .to_string(),
    )
}

/// The next event of `kind`, skipping others.
async fn next_of<S>(rx: &mut S, kind: &str) -> Value
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), next_text(rx))
            .await
            .unwrap_or_else(|_| panic!("no {kind} event"))
            .expect("the session ended");
        if ev["type"] == kind {
            return ev;
        }
    }
}

/// A model (not a scripted one: it may act in Drive) that writes `lines`
/// once, then `done`.
struct Writes(&'static str);

impl pilot_brain::planner::Planner for Writes {
    fn provider(&self) -> &str {
        "test:writes"
    }

    fn stream(
        &self,
        _call: &pilot_brain::planner::ModelCall,
        sink: &mut dyn FnMut(pilot_brain::planner::Chunk) -> bool,
    ) -> Result<(), String> {
        sink(pilot_brain::planner::Chunk::Plain(self.0.into()));
        Ok(())
    }
}

/// Runs `lines` in a Drive session, answering every command as run and
/// every confirmation with `approve`: (line, gate outcome, gate reason) for
/// each line the gate decided, and each confirmation's summary.
async fn drive_lines(
    lines: &'static str,
    approve: bool,
) -> (Vec<(String, String, String)>, Vec<String>) {
    let _one = ONE_DRIVE.lock().await;
    let (mut tx, mut rx, session) = drive_session(Arc::new(Writes(lines))).await;
    tx.send(event(
        &session,
        "input.text.append",
        json!({"text": "do it"}),
    ))
    .await
    .unwrap();
    let (mut lines_seen, mut asked) = (std::collections::BTreeMap::new(), vec![]);
    let mut verdicts = vec![];
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), next_text(&mut rx))
            .await
            .expect("the brain went quiet")
            .expect("the session ended");
        match ev["type"].as_str().unwrap_or("") {
            "computer.safety.started" => {}
            "computer.commands" => {
                for c in ev["data"]["cmds"].as_array().unwrap() {
                    lines_seen.insert(
                        c["cmd_id"].as_str().unwrap().to_string(),
                        c["line"].as_str().unwrap().to_string(),
                    );
                    let r = json!({"results": [{"cmd_id": c["cmd_id"], "ok": true, "at": 0.3}]});
                    tx.send(event(&session, "computer.command.results", r))
                        .await
                        .unwrap();
                }
            }
            "confirm.request" => {
                asked.push(ev["data"]["summary"].as_str().unwrap_or("").to_string());
                let r = json!({"confirm_id": ev["data"]["confirm_id"], "approved": approve});
                tx.send(event(&session, "confirm.reply", r)).await.unwrap();
            }
            "computer.safety.finished" => {
                let d = &ev["data"];
                verdicts.push((
                    d["cmd_id"].as_str().unwrap().to_string(),
                    d["outcome"].as_str().unwrap().to_string(),
                    d["reason"].as_str().unwrap().to_string(),
                ));
            }
            "task.updated"
                if ["done", "stopped"].contains(&ev["data"]["state"].as_str().unwrap_or("")) =>
            {
                break;
            }
            _ => {}
        }
    }
    let named = verdicts
        .into_iter()
        .map(|(id, o, r)| (lines_seen.get(&id).cloned().unwrap_or(id), o, r))
        .collect();
    (named, asked)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_declined_hold_leaves_the_keys_as_they_were() {
    let (verdicts, asked) =
        drive_lines("hold shift\nhold return\npress a\ndone \"x\"\n", false).await;
    // The confirmation names the keys held before the line (gate.py counts a
    // hold only once it may run): shift, not shift and Return.
    assert_eq!(
        asked,
        ["hold return (the focused element is unknown) (held: shift)"]
    );
    // Declined, the line is refused and the task stops: nothing after it runs.
    let ran: Vec<&str> = verdicts.iter().map(|(line, _, _)| line.as_str()).collect();
    assert_eq!(ran.first(), Some(&"hold shift"), "{verdicts:?}");
    assert_eq!(
        verdicts.len(),
        2,
        "only the hold and the declined line: {verdicts:?}"
    );
    assert_eq!(verdicts[1].1, "confirm", "{verdicts:?}");
    assert!(!ran.contains(&"press a"), "{verdicts:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn withdrawn_drive_consent_leaves_drive() {
    // The scripted model may not act in Drive; once consent is withdrawn
    // the session is back in dry-run, where it may.
    let (mut tx, mut rx, session) = drive_session(Arc::new(Scripted::new(&["done \"ok\""]))).await;
    tx.send(event(
        &session,
        "input.text.append",
        json!({"text": "click the button"}),
    ))
    .await
    .unwrap();
    assert_eq!(
        next_of(&mut rx, "error").await["data"]["code"],
        "dry_run_only"
    );
    let state = json!({"held": [], "pointer": {"x": 1, "y": 1}, "drive_consent": false});
    tx.send(event(&session, "client.state", state))
        .await
        .unwrap();
    tx.send(event(
        &session,
        "input.text.append",
        json!({"text": "click the button"}),
    ))
    .await
    .unwrap();
    let task = next_of(&mut rx, "task.updated").await;
    assert_eq!(task["data"]["state"], "active", "{task}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_drive_cannot_find_gets_one_more_try_and_no_third() {
    // In Drive, where the real pointer and keyboard are in play, a refusal
    // stops the task; only a name no app has gets one more try, and the
    // second miss stops it with words for the user.
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let planner = Arc::new(Planning {
        reply: "open \"Notez\"\n",
        calls: calls.clone(),
    });
    let _one = ONE_DRIVE.lock().await;
    let (mut tx, mut rx, session) = drive_session(planner).await;
    tx.send(event(
        &session,
        "input.text.append",
        json!({"text": "find my shopping list"}),
    ))
    .await
    .unwrap();
    for _ in 0..2 {
        let cmds = next_of(&mut rx, "computer.commands").await;
        assert_eq!(cmds["data"]["cmds"][0]["mode"], "drive");
        let cmd_id = cmds["data"]["cmds"][0]["cmd_id"].clone();
        let refused = json!({"results": [{"cmd_id": cmd_id, "ok": false, "at": 1.0,
                                          "error": "open_not_found: no app or folder by that name"}]});
        tx.send(event(&session, "computer.command.results", refused))
            .await
            .unwrap();
    }
    let ended = loop {
        let t = next_of(&mut rx, "task.updated").await;
        if t["data"]["state"] != "active" {
            break t;
        }
    };
    assert_eq!(ended["data"]["state"], "stopped", "{ended}");
    assert!(
        ended
            .to_string()
            .contains("No app named \u{201c}Notez\u{201d}"),
        "{ended}"
    );
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "one more try, and no third"
    );
}

/// A model that presses Return again until it ran, as long as it is told why
/// the last one did not; then it says it is done.
struct PressesUntilItRuns;

impl pilot_brain::planner::Planner for PressesUntilItRuns {
    fn provider(&self) -> &str {
        "test:presses"
    }

    fn stream(
        &self,
        call: &pilot_brain::planner::ModelCall,
        sink: &mut dyn FnMut(pilot_brain::planner::Chunk) -> bool,
    ) -> Result<(), String> {
        let call = format!("{call:?}");
        let untold = call.contains("(error: stale_target)")
            && !call.contains("the screen changed while the user was deciding");
        let reply = if call.contains("press return (ok)") || untold {
            "done \"sent\"\n"
        } else {
            "press return\n"
        };
        sink(pilot_brain::planner::Chunk::Plain(reply.into()));
        Ok(())
    }
}

/// A model that types `sudo ls` in two halves, with a Return after each.
#[derive(Default)]
struct TypesInHalves(std::sync::atomic::AtomicUsize);

impl pilot_brain::planner::Planner for TypesInHalves {
    fn provider(&self) -> &str {
        "test:halves"
    }

    fn stream(
        &self,
        _call: &pilot_brain::planner::ModelCall,
        sink: &mut dyn FnMut(pilot_brain::planner::Chunk) -> bool,
    ) -> Result<(), String> {
        let half = match self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => "su",
            _ => "do ls",
        };
        let reply = format!("type \"{half}\"\npress return\n");
        sink(pilot_brain::planner::Chunk::Plain(reply));
        Ok(())
    }
}

/// The user is asked about each Return. They decline the first `declined`
/// and allow the rest, but for the next `stale`
/// the client finds the screen changed since it asked and runs nothing
/// (`error`). Returns how often they were asked, every verdict of the
/// gate, and how the last task ended: after
/// a decline or another error than `stale_target` the task is asked for again.
async fn returns_asked_about(
    planner: Arc<dyn pilot_brain::planner::Planner>,
    declined: usize,
    stale: usize,
    error: &str,
) -> (usize, Vec<String>, String) {
    let _one = ONE_DRIVE.lock().await;
    let (mut tx, mut rx, session) = drive_session(planner).await;
    let go = || event(&session, "input.text.append", json!({"text": "send it"}));
    tx.send(go()).await.unwrap();
    let (mut asked, mut verdicts, mut left, mut seq) =
        (0, Vec::new(), declined > 0 || error != "stale_target", 17);
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(20), next_text(&mut rx))
            .await
            .expect("the brain went quiet")
            .expect("the session ended");
        let data = &ev["data"];
        match ev["type"].as_str().unwrap_or("") {
            "computer.safety.finished" => {
                let text = |k: &str| data[k].as_str().unwrap_or("").to_string();
                verdicts.push(format!("{}: {}", text("outcome"), text("reason")));
            }
            "confirm.request" => {
                let of_return = data["summary"].as_str().unwrap().contains("return");
                asked += usize::from(of_return);
                let no = of_return && asked <= declined;
                let r = json!({"confirm_id": data["confirm_id"], "approved": !no});
                tx.send(event(&session, "confirm.reply", r)).await.unwrap();
            }
            "computer.commands" => {
                for c in data["cmds"].as_array().unwrap() {
                    let changed = c["line"] == "press return" && asked <= declined + stale;
                    let mut r = json!({"cmd_id": c["cmd_id"], "ok": !changed, "at": 0.3});
                    if changed {
                        r["error"] = json!(error);
                    }
                    let results = json!({"results": [r]});
                    tx.send(event(&session, "computer.command.results", results))
                        .await
                        .unwrap();
                    seq += 1;
                    tx.send(frame_message(seq)).await.unwrap();
                }
            }
            "task.updated" => {
                let state = data["state"].as_str().unwrap_or("");
                if state == "stopped" && left {
                    left = false;
                    tx.send(go()).await.unwrap();
                } else if ["done", "stopped"].contains(&state) {
                    return (asked, verdicts, state.to_string());
                }
            }
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_line_allowed_on_a_changed_screen_is_asked_about_again() {
    let (asked, _, ended) =
        returns_asked_about(Arc::new(PressesUntilItRuns), 0, 1, "stale_target").await;
    assert_eq!((asked, ended.as_str()), (2, "done"));
    // A screen that never settles ends the task instead of asking forever.
    let (asked, _, ended) =
        returns_asked_about(Arc::new(PressesUntilItRuns), 0, 99, "stale_target").await;
    assert_eq!((asked, ended.as_str()), (3, "stopped"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_return_that_did_not_run_leaves_the_typed_line_to_the_gate() {
    for (declined, stale, error) in [(0, 1, "stale_target"), (1, 0, ""), (0, 1, "secure_input")] {
        let halves = Arc::new(TypesInHalves::default());
        let (asked, verdicts, ended) = returns_asked_about(halves, declined, stale, error).await;
        assert_eq!((asked, ended.as_str()), (1, "stopped"), "{verdicts:?}");
        let last = verdicts.last().unwrap();
        assert!(
            last.starts_with("block: dangerous shell text"),
            "{verdicts:?}"
        );
    }
}
