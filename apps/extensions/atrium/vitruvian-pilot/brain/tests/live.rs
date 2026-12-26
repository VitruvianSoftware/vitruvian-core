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

//! Live mode end to end: a session with the offline fake backend, as the
//! app drives it (Freefall's `tests/test_live.py` and its neighbours, the
//! ones that use the fake backend). Nothing here reaches the network.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use pilot_brain::live::LiveEvent;
use pilot_brain::live::LiveSettings;
use pilot_brain::live::fake::FakeBackend;
use pilot_brain::planner::Scripted;
use pilot_brain::server::Options;
use pilot_brain::session::Session;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

fn fixture() -> Value {
    json!([
        {"role": "AXStaticText", "value": "Fixture", "x": 907, "y": 526, "w": 54, "h": 20},
        {"role": "AXTextField", "placeholder": "Search", "id": "search-field", "x": 907, "y": 558, "w": 259, "h": 20},
        {"role": "AXButton", "label": "Search", "id": "search-button", "x": 1172, "y": 558, "w": 57, "h": 20},
        {"role": "AXStaticText", "id": "result-label", "value": "Results for Jev", "x": 907, "y": 590, "w": 120, "h": 15},
        {"role": "AXButton", "title": "Jev result 1", "id": "result-1", "x": 907, "y": 612, "w": 90, "h": 16},
        {"role": "AXButton", "title": "Jev result 2", "id": "result-2", "x": 907, "y": 632, "w": 90, "h": 16},
        {"role": "AXButton", "title": "Jev result 3", "id": "result-3", "x": 907, "y": 652, "w": 90, "h": 16},
    ])
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([0, 0, 0]));
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new(&mut out)
        .encode_image(&img)
        .unwrap();
    out
}

fn media(kind: u8, seq: u32, payload: &[u8]) -> Vec<u8> {
    let mut msg = vec![kind];
    msg.extend(0.5f64.to_be_bytes());
    msg.extend(seq.to_be_bytes());
    msg.extend_from_slice(payload);
    msg
}

/// `tone`: a 220 Hz sine, PCM16 at 24 kHz.
fn tone(seconds: f64) -> Vec<u8> {
    (0..(seconds * 24_000.0) as usize)
        .flat_map(|i| {
            let v =
                0.3 * 32767.0 * (2.0 * std::f64::consts::PI * 220.0 * i as f64 / 24_000.0).sin();
            (v as i16).to_le_bytes()
        })
        .collect()
}

fn silence(seconds: f64) -> Vec<u8> {
    vec![0; (seconds * 24_000.0) as usize * 2]
}

fn envelope(kind: &str, data: Value) -> String {
    json!({"type": kind, "id": "evt_t", "ts": 0.2, "data": data}).to_string()
}

fn create(modes: &[&str], mode: &str) -> String {
    envelope(
        "session.create",
        json!({"client": "test",
               "displays": [{"id": 1, "width_pt": 1280, "height_pt": 831, "scale": 1, "origin": [0, 0]}],
               "modes": modes, "mode": mode, "capabilities": ["ax.query"]}),
    )
}

/// A session driven directly, as the server drives it, with a fake client
/// that answers `ax.query` with the FixtureApp table and every command as a
/// dry-run client does (unless told to hold them).
struct App {
    session: Arc<Session>,
    events: mpsc::UnboundedReceiver<Value>,
    voice: mpsc::UnboundedReceiver<Vec<u8>>,
}

impl App {
    fn new(live: LiveSettings, owner: bool, modes: &[&str], mode: &str, ack: bool) -> App {
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let (media_tx, voice) = mpsc::unbounded_channel::<Vec<u8>>();
        let session = Session::with_decider(
            Arc::new(Scripted::demo()),
            Arc::new(pilot_brain::decide::Fake::default()),
            "fake",
            tx,
        );
        session.set_live(live);
        session.set_media_out(Some(media_tx));
        if owner {
            session.set_owner(Some("0".repeat(64)));
        }
        session.receive_text(&create(modes, mode)).unwrap();
        session
            .receive_binary(&media(1, 1, &jpeg(1280, 831)))
            .unwrap();
        let (events_tx, events) = mpsc::unbounded_channel::<Value>();
        let s = Arc::clone(&session);
        tokio::spawn(async move {
            while let Some(text) = rx.recv().await {
                let ev: Value = serde_json::from_str(&text).unwrap();
                match ev["type"].as_str() {
                    Some("ax.query") => {
                        let q = ev["data"]["query_id"].clone();
                        let _ = s.receive_text(&envelope(
                            "ax.result",
                            json!({"query_id": q, "elements": fixture()}),
                        ));
                    }
                    Some("computer.commands") if ack => {
                        let results: Vec<Value> = ev["data"]["cmds"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|c| json!({"cmd_id": c["cmd_id"], "ok": true, "at": 0.3}))
                            .collect();
                        let _ = s.receive_text(&envelope(
                            "computer.command.results",
                            json!({"results": results}),
                        ));
                    }
                    _ => {}
                }
                if events_tx.send(ev).is_err() {
                    return;
                }
            }
        });
        App {
            session,
            events,
            voice,
        }
    }

    fn send(&self, kind: &str, data: Value) {
        let _ = self.session.receive_text(&envelope(kind, data));
    }

    /// The next event of `kind`, skipping the others.
    async fn next(&mut self, kind: &str) -> Value {
        loop {
            let ev = tokio::time::timeout(Duration::from_secs(5), self.events.recv())
                .await
                .unwrap_or_else(|_| panic!("no {kind}"))
                .expect("the session ended");
            if ev["type"] == kind {
                return ev["data"].clone();
            }
        }
    }

    fn fake(&self) -> Arc<pilot_brain::live::agent::LiveAgent> {
        self.session.live_agent().expect("Live is on")
    }

    async fn results(&self, n: usize) -> Vec<(String, Value)> {
        for _ in 0..500 {
            let r = backend(&self.fake()).results();
            if r.len() >= n {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the model got {:?}", backend(&self.fake()).results());
    }
}

fn backend(agent: &pilot_brain::live::agent::LiveAgent) -> &FakeBackend {
    agent
        .backend()
        .as_any()
        .downcast_ref::<FakeBackend>()
        .expect("the fake backend")
}

fn settings(provider: &str) -> LiveSettings {
    LiveSettings {
        provider: Some(provider.into()),
        ..LiveSettings::default()
    }
}

fn dry() -> (&'static [&'static str], &'static str) {
    (&["dry-run"], "dry-run")
}

#[tokio::test]
async fn live_is_off_unless_a_provider_is_set() {
    let (modes, mode) = dry();
    let mut app = App::new(LiveSettings::default(), false, modes, mode, true);
    app.send("live.start", json!({}));
    let state = app.next("live.state").await;
    assert_eq!(state["on"], false);
    assert!(
        state["error"]
            .as_str()
            .unwrap()
            .starts_with("Live mode is off"),
        "{state}"
    );
    // A client other than the app cannot turn it on by naming one, even the fake.
    app.send("live.start", json!({"provider": "fake:fixture"}));
    let state = app.next("live.state").await;
    assert_eq!(state["on"], false);
    assert!(app.session.live_agent().is_none());
}

#[tokio::test]
async fn the_app_names_the_users_choice_and_a_missing_key_says_so() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fixture"), true, modes, mode, true);
    app.send(
        "live.start",
        json!({"provider": "gemini-live:gemini-4-live"}),
    );
    let state = app.next("live.state").await;
    assert_eq!(state["on"], false);
    assert_eq!(state["provider"], "gemini-live:gemini-4-live");
    assert!(
        state["error"].as_str().unwrap().contains("GEMINI_API_KEY"),
        "{state}"
    );
    assert!(
        state["error"]
            .as_str()
            .unwrap()
            .starts_with("Live needs a Gemini API key: add one in Settings > Models"),
        "{state}"
    );
    // The session stays available: the brain's own provider then starts.
    app.send("live.start", json!({}));
    let state = app.next("live.state").await;
    assert_eq!(
        state,
        json!({"on": true, "provider": "fake:fixture", "fps": 1.0, "audio_rate": 24000})
    );
}

#[tokio::test]
async fn another_client_gets_only_what_the_brain_allows() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fixture"), false, modes, mode, true);
    app.send(
        "live.start",
        json!({"provider": "openai-realtime:gpt-realtime-2.1"}),
    );
    let state = app.next("live.state").await;
    assert_eq!(state["on"], false);
    assert!(
        state["error"].as_str().unwrap().contains("is not allowed"),
        "{state}"
    );
    app.send("live.start", json!({"provider": "fake:fixture"}));
    assert_eq!(app.next("live.state").await["on"], true);
}

#[tokio::test]
async fn a_model_that_cannot_connect_falls_back_within_its_company() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fail"), false, modes, mode, true);
    app.send("live.start", json!({}));
    let state = app.next("live.state").await;
    assert_eq!(
        (state["on"].clone(), state["provider"].clone()),
        (json!(true), json!("fake:fixture"))
    );
}

#[tokio::test]
async fn the_voice_reaches_the_client_only_when_it_asked() {
    for speak in [
        json!({}),
        json!({"speak": false}),
        json!({"speak": null}),
        json!({"speak": true}),
    ] {
        let (modes, mode) = dry();
        let mut app = App::new(settings("fake:fixture"), false, modes, mode, true);
        app.send("live.start", speak.clone());
        assert_eq!(app.next("live.state").await["on"], true);
        backend(&app.fake()).push(LiveEvent::AudioOut(b"\x01\x02".repeat(8)));
        backend(&app.fake()).push(LiveEvent::TranscriptOut("Done.".into()));
        assert_eq!(
            app.next("live.transcript").await,
            json!({"role": "agent", "text": "Done.", "final": false})
        );
        let voiced = speak["speak"] == true;
        match app.voice.try_recv() {
            Ok(frame) => {
                assert!(voiced, "{speak}");
                assert_eq!(frame[0], 3);
                assert_eq!(frame.len(), 13 + 16);
                assert_eq!(&frame[13..], b"\x01\x02".repeat(8).as_slice());
            }
            Err(_) => assert!(!voiced, "{speak}"),
        }
    }
}

#[tokio::test]
async fn a_provider_disconnect_releases_live_for_a_restart() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fixture"), false, modes, mode, true);
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
    backend(&app.fake()).push(LiveEvent::Closed);
    let off = app.next("live.state").await;
    assert_eq!(
        off,
        json!({"on": false, "provider": "fake:fixture", "error": "live session closed"})
    );
    assert!(app.session.live_agent().is_none());
    app.send("live.stop", json!({})); // a late client stop: no second notice
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
}

#[tokio::test]
async fn esc_twice_ends_live_and_audio_goes_only_to_it() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fixture"), false, modes, mode, true);
    // Without Live the microphone is not this brain's.
    assert!(
        app.session
            .receive_binary(&media(2, 1, &tone(0.04)))
            .is_err()
    );
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
    app.session
        .receive_binary(&media(2, 2, &tone(0.04)))
        .unwrap();
    assert!(
        app.session
            .receive_binary(&media(2, 3, &[1, 2, 3]))
            .is_err(),
        "odd PCM16"
    );
    for _ in 0..100 {
        if app.fake().audio_s() > 0.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(app.fake().audio_s() > 0.0);
    app.send(
        "computer.input.nack",
        json!({"scope": "escape", "cmd_ids": [], "released": []}),
    );
    assert_eq!(
        app.next("live.state").await,
        json!({"on": false, "provider": "fake:fixture"})
    );
}

#[tokio::test]
async fn the_fixture_request_acts_through_the_gate() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fixture"), false, modes, mode, true);
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
    let (system, tools) = backend(&app.fake()).connected_with();
    assert!(system.starts_with("You are Vitruvian Pilot"));
    assert_eq!(tools, ["act", "find", "check", "say", "draw", "task"]);
    // Utterance one, a pause, utterance two, a pause: as a microphone sends them.
    let mut seq = 10;
    for chunk in [tone(0.6), silence(0.5), tone(0.6), silence(0.5)] {
        for part in chunk.chunks(1920) {
            seq += 1;
            app.session.receive_binary(&media(2, seq, part)).unwrap();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let results = app.results(3).await;
    let acts: Vec<&Value> = results
        .iter()
        .filter(|(n, _)| n == "act")
        .map(|(_, r)| r)
        .collect();
    assert_eq!(acts.len(), 2, "{results:?}");
    assert!(acts.iter().all(|a| a["ok"] == true), "{results:?}");
    assert!(
        acts[0]["done"][0]
            .as_str()
            .unwrap()
            .starts_with("click 1036 568"),
        "{acts:?}"
    );
    assert_eq!(acts[0]["done"][1], "type \"Jev\" (ok)");
    assert!(
        acts[1]["done"][0]
            .as_str()
            .unwrap()
            .starts_with("click 952 640"),
        "{acts:?}"
    );
    let check = results
        .iter()
        .find(|(n, _)| n == "check")
        .map(|(_, r)| r.clone());
    assert_eq!(
        check,
        Some(json!({"ok": true, "answer": "yes", "probability": 0.5}))
    );
    // What the client saw: the user talking, then the commands, in dry-run.
    let mut lines = vec![];
    while lines.len() < 4 {
        let cmds = app.next("computer.commands").await;
        for c in cmds["cmds"].as_array().unwrap() {
            assert_eq!(c["mode"], "dry-run");
            lines.push(c["line"].as_str().unwrap().to_string());
        }
    }
    assert_eq!(
        lines,
        [
            "click 1036 568",
            "type \"Jev\"",
            "press enter",
            "click 952 640"
        ]
    );
    app.send("live.stop", json!({}));
    assert_eq!(app.next("live.state").await["on"], false);
}

#[tokio::test]
async fn a_scripted_model_acts_only_where_a_scripted_planner_may() {
    let mut app = App::new(
        settings("fake:fixture"),
        false,
        &["dry-run", "background"],
        "background",
        true,
    );
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
    backend(&app.fake()).push(LiveEvent::ToolCall {
        call_id: "c1".into(),
        name: "act".into(),
        args: json!({"lines": ["press enter"]}),
    });
    let (_, result) = app.results(1).await.remove(0);
    assert_eq!(result["ok"], false);
    assert!(
        result["error"]
            .as_str()
            .unwrap()
            .starts_with("denied: The Demo model is scripted"),
        "{result}"
    );
}

#[tokio::test]
async fn nothing_acts_on_a_frame_while_the_client_holds_frames() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fixture"), false, modes, mode, true);
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
    app.send(
        "client.state",
        json!({"held": [], "pointer": {"x": 1, "y": 1}, "frames_held": "password field"}),
    );
    backend(&app.fake()).push(LiveEvent::ToolCall {
        call_id: "c1".into(),
        name: "act".into(),
        args: json!({"lines": ["press enter"]}),
    });
    let (_, result) = app.results(1).await.remove(0);
    assert_eq!(result["ok"], false);
    assert!(
        result["error"].as_str().unwrap().starts_with("held:"),
        "{result}"
    );
}

#[tokio::test]
async fn a_batch_holds_the_turn_and_stop_frees_it() {
    let (modes, mode) = dry();
    // The client never answers the command: the batch waits inside its line.
    let mut app = App::new(settings("fake:fixture"), false, modes, mode, false);
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
    backend(&app.fake()).push(LiveEvent::ToolCall {
        call_id: "a1".into(),
        name: "act".into(),
        args: json!({"lines": ["press escape", "press tab"]}),
    });
    app.next("computer.commands").await;
    // A typed request and an MCP-style act are busy until it ends.
    let typed = app.session.receive_text(&envelope(
        "input.text.append",
        json!({"text": "scroll down"}),
    ));
    assert!(typed.is_err(), "{typed:?}");
    let delegated = {
        backend(&app.fake()).push(LiveEvent::ToolCall {
            call_id: "t1".into(),
            name: "task".into(),
            args: json!({"op": "delegate", "text": "research cats"}),
        });
        app.results(1).await.remove(0)
    };
    assert_eq!(delegated.0, "task");
    assert!(
        delegated.1["error"].as_str().unwrap().starts_with("busy"),
        "{delegated:?}"
    );
    app.send(
        "computer.input.nack",
        json!({"scope": "user-input", "cmd_ids": [], "released": []}),
    );
    let results = app.results(2).await;
    assert_eq!(
        results[1],
        (
            "act".into(),
            json!({"ok": false, "cancelled": true, "error": "stopped by the user"})
        )
    );
    // The turn is free again: a typed instant command runs.
    app.session
        .receive_binary(&media(1, 2, &jpeg(1280, 831)))
        .unwrap();
    app.session
        .receive_text(&envelope(
            "input.text.append",
            json!({"text": "scroll down"}),
        ))
        .unwrap();
}

#[tokio::test]
async fn a_delegated_task_ends_with_a_note_and_live_ending_stops_one() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fixture"), false, modes, mode, true);
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
    backend(&app.fake()).push(LiveEvent::ToolCall {
        call_id: "t1".into(),
        name: "task".into(),
        args: json!({"op": "delegate", "text": "scroll down"}),
    });
    let (_, r) = app.results(1).await.remove(0);
    assert_eq!(
        (r["ok"].clone(), r["state"].clone()),
        (json!(true), json!("active")),
        "{r}"
    );
    let task = app.next("task.updated").await;
    assert_eq!(task["origin"], "model");
    for _ in 0..300 {
        if !backend(&app.fake()).texts().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let notes = backend(&app.fake()).texts();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("[Vitruvian Pilot note] Delegated task #1 ended (done)"),
        "{notes:?}"
    );

    // A delegated task still running when Live ends stops with it.
    let mut app = App::new(settings("fake:fixture"), false, modes, mode, false);
    app.send("live.start", json!({}));
    assert_eq!(app.next("live.state").await["on"], true);
    backend(&app.fake()).push(LiveEvent::ToolCall {
        call_id: "t1".into(),
        name: "task".into(),
        args: json!({"op": "delegate", "text": "scroll down"}),
    });
    app.next("computer.commands").await;
    app.send("live.stop", json!({}));
    // Live's end and the task's stop, in either order.
    let (mut off, mut stopped) = (false, false);
    while !(off && stopped) {
        let ev = tokio::time::timeout(Duration::from_secs(5), app.events.recv())
            .await
            .expect("Live and its task end")
            .unwrap();
        off |= ev["type"] == "live.state" && ev["data"]["on"] == false;
        stopped |= ev["type"] == "task.updated" && ev["data"]["state"] == "stopped";
    }
    let typed = app
        .session
        .receive_text(&envelope("input.text.append", json!({"text": "scroll up"})));
    assert!(typed.is_ok(), "the session is free again: {typed:?}");
}

#[tokio::test]
async fn over_the_websocket_the_app_hears_and_acts() {
    let listener = pilot_brain::server::bind(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(pilot_brain::server::serve_configured(
        listener,
        Arc::new(Scripted::demo()),
        Arc::new(pilot_brain::decide::Fake::default()),
        "fake",
        Options {
            live: settings("fake:fixture"),
            ..Options::default()
        },
    ));
    let url = format!("ws://{addr}{}", freefall_protocol::SESSION_PATH);
    let (ws, _) = connect_async(url).await.unwrap();
    let (mut sink, mut source) = ws.split();
    sink.send(Message::Text(create(&["dry-run"], "dry-run")))
        .await
        .unwrap();
    sink.send(Message::Binary(media(1, 1, &jpeg(1280, 831))))
        .await
        .unwrap();
    sink.send(Message::Text(envelope(
        "live.start",
        json!({"speak": true}),
    )))
    .await
    .unwrap();
    let mut seq = 10;
    let mut sent_audio = false;
    let mut lines: Vec<String> = vec![];
    let mut heard = vec![];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while lines.len() < 4 {
        let msg = tokio::time::timeout_at(deadline, source.next())
            .await
            .expect("the brain went quiet")
            .unwrap()
            .unwrap();
        let Message::Text(t) = msg else { continue };
        let ev: Value = serde_json::from_str(&t).unwrap();
        let session = ev["session"].clone();
        match ev["type"].as_str().unwrap() {
            "live.state" => {
                assert_eq!(ev["data"]["on"], true, "{ev}");
                if !sent_audio {
                    sent_audio = true;
                    for chunk in [tone(0.6), silence(0.5), tone(0.6), silence(0.5)] {
                        for part in chunk.chunks(1920) {
                            seq += 1;
                            sink.send(Message::Binary(media(2, seq, part)))
                                .await
                                .unwrap();
                        }
                    }
                }
            }
            "live.activity" | "live.transcript" => heard.push(ev["data"].clone()),
            "ax.query" => {
                let reply = json!({"type": "ax.result", "id": "evt_ax", "session": session, "ts": 0.3,
                    "data": {"query_id": ev["data"]["query_id"], "elements": fixture()}});
                sink.send(Message::Text(reply.to_string())).await.unwrap();
            }
            "computer.commands" => {
                let mut results = vec![];
                for c in ev["data"]["cmds"].as_array().unwrap() {
                    lines.push(c["line"].as_str().unwrap().into());
                    results.push(json!({"cmd_id": c["cmd_id"], "ok": true, "at": 0.3}));
                }
                let reply = json!({"type": "computer.command.results", "id": "evt_r", "session": session,
                    "ts": 0.3, "data": {"results": results}});
                sink.send(Message::Text(reply.to_string())).await.unwrap();
            }
            _ => {}
        }
    }
    assert_eq!(
        lines,
        [
            "click 1036 568",
            "type \"Jev\"",
            "press enter",
            "click 952 640"
        ]
    );
    assert!(
        heard.contains(&json!({"who": "user", "active": true})),
        "{heard:?}"
    );
    assert!(
        heard.contains(&json!({"role": "user", "text": "(utterance 1)", "final": true})),
        "{heard:?}"
    );
    sink.send(Message::Text(envelope("live.stop", json!({}))))
        .await
        .unwrap();
    loop {
        let msg = tokio::time::timeout_at(deadline, source.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Message::Text(t) = msg {
            let ev: Value = serde_json::from_str(&t).unwrap();
            if ev["type"] == "live.state" {
                assert_eq!(ev["data"], json!({"on": false, "provider": "fake:fixture"}));
                break;
            }
        }
    }
}

// ---- the real backends against a provider stand-in on loopback ----------

use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

/// One connection to the stand-in: the request it opened with (path,
/// headers), what the brain sends, and a way to answer.
struct Conn {
    path: String,
    header: Option<String>,
    got: mpsc::UnboundedReceiver<Value>,
    say: mpsc::UnboundedSender<Option<Value>>,
}

impl Conn {
    async fn next(&mut self) -> Value {
        tokio::time::timeout(Duration::from_secs(5), self.got.recv())
            .await
            .expect("the brain sent nothing")
            .expect("the brain closed the socket")
    }

    /// The next message the brain sends that `pick` takes.
    async fn until(&mut self, pick: impl Fn(&Value) -> bool) -> Value {
        loop {
            let m = self.next().await;
            if pick(&m) {
                return m;
            }
        }
    }

    fn send(&self, v: Value) {
        self.say.send(Some(v)).unwrap();
    }
}

/// A WebSocket server on loopback that hands each connection to the test.
/// `header` is the one it records (the key).
async fn stand_in(header: &'static str) -> (u16, mpsc::UnboundedReceiver<Conn>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (conns, accepted) = mpsc::unbounded_channel::<Conn>();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let seen: Arc<std::sync::Mutex<(String, Option<String>)>> = Arc::default();
            let record = seen.clone();
            let callback = move |req: &Request, resp: Response| {
                let path = req.uri().to_string();
                let h = req
                    .headers()
                    .get(header)
                    .and_then(|v| v.to_str().ok())
                    .map(String::from);
                *record.lock().unwrap() = (path, h);
                Ok(resp)
            };
            let Ok(ws) = tokio_tungstenite::accept_hdr_async(stream, callback).await else {
                continue;
            };
            let (mut sink, mut source) = ws.split();
            let (got_tx, got) = mpsc::unbounded_channel::<Value>();
            let (say, mut said) = mpsc::unbounded_channel::<Option<Value>>();
            let (path, h) = seen.lock().unwrap().clone();
            let _ = conns.send(Conn {
                path,
                header: h,
                got,
                say,
            });
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        out = said.recv() => match out {
                            Some(Some(v)) => { if sink.send(Message::Text(v.to_string())).await.is_err() { return } }
                            _ => { let _ = sink.close().await; return }
                        },
                        msg = source.next() => match msg {
                            Some(Ok(Message::Text(t))) => { let _ = got_tx.send(serde_json::from_str(&t).unwrap()); }
                            Some(Ok(_)) => {}
                            _ => return,
                        },
                    }
                }
            });
        }
    });
    (port, accepted)
}

async fn accept(conns: &mut mpsc::UnboundedReceiver<Conn>) -> Conn {
    tokio::time::timeout(Duration::from_secs(5), conns.recv())
        .await
        .expect("the brain did not connect")
        .unwrap()
}

fn live_env(pairs: &[(&str, String)]) -> LiveSettings {
    LiveSettings {
        env: pilot_brain::providers::Env(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        ),
        ..LiveSettings::default()
    }
}

const KEY: &str = "test-live-key-0123456789abcdef";

#[tokio::test]
async fn gemini_live_sets_up_answers_calls_and_resumes_after_go_away() {
    let (port, mut conns) = stand_in("x-goog-api-key").await;
    let mut live = live_env(&[
        ("GEMINI_API_KEY", KEY.into()),
        (
            "FREEFALL_GEMINI_BASE_URL",
            format!("http://127.0.0.1:{port}/v1beta"),
        ),
    ]);
    live.provider = Some("gemini-live:gemini-live-1".into());
    let (modes, mode) = dry();
    let mut app = App::new(live, false, modes, mode, true);
    app.send("live.start", json!({"speak": true}));
    let mut c = accept(&mut conns).await;
    assert_eq!(
        c.path,
        "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
    );
    assert_eq!(c.header.as_deref(), Some(KEY));
    let setup = c.next().await;
    let s = &setup["setup"];
    assert_eq!(s["model"], "models/gemini-live-1");
    assert_eq!(s["sessionResumption"], json!({}));
    assert_eq!(
        s["realtimeInputConfig"]["automaticActivityDetection"]["silenceDurationMs"],
        300
    );
    let names: Vec<&str> = s["tools"][0]["functionDeclarations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["act", "find", "check", "say", "draw", "task"]);
    assert!(
        s["systemInstruction"]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("You are Vitruvian Pilot")
    );
    c.send(json!({"setupComplete": {}}));
    assert_eq!(
        app.next("live.state").await,
        json!({"on": true, "provider": "gemini-live:gemini-live-1", "fps": 1.0, "audio_rate": 24000})
    );
    // The screen goes in as video, the microphone at 16 kHz.
    let video = c.until(|m| m["realtimeInput"].get("video").is_some()).await;
    assert_eq!(video["realtimeInput"]["video"]["mimeType"], "image/jpeg");
    app.session
        .receive_binary(&media(2, 5, &tone(0.06)))
        .unwrap();
    let audio = c.until(|m| m["realtimeInput"].get("audio").is_some()).await;
    assert_eq!(
        audio["realtimeInput"]["audio"]["mimeType"],
        "audio/pcm;rate=16000"
    );
    // A call, its answer; the voice and the transcript reach the client.
    c.send(json!({"toolCall": {"functionCalls": [{"id": "c1", "name": "say", "args": {"text": "hello"}}]}}));
    assert_eq!(app.next("say").await, json!({"text": "hello"}));
    let answer = c.until(|m| m.get("toolResponse").is_some()).await;
    assert_eq!(
        answer["toolResponse"]["functionResponses"][0],
        json!({"id": "c1", "name": "say", "response": {"ok": true}})
    );
    c.send(json!({"serverContent": {"modelTurn": {"parts": [{"inlineData": {"mimeType": "audio/pcm", "data": "AQIDBA=="}}]},
        "outputTranscription": {"text": "Hi."}, "turnComplete": true}}));
    assert_eq!(app.next("live.transcript").await["text"], "Hi.");
    let voice = tokio::time::timeout(Duration::from_secs(2), app.voice.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((voice[0], &voice[13..]), (3, &[1u8, 2, 3, 4][..]));
    // goAway with a handle: a new socket resumes the same session.
    c.send(json!({"sessionResumptionUpdate": {"resumable": true, "newHandle": "h1"}}));
    c.send(json!({"goAway": {"timeLeft": "10s"}}));
    // The next read rotates: the old socket gets one more message.
    c.send(json!({"serverContent": {"outputTranscription": {"text": "..."}}}));
    let mut c2 = accept(&mut conns).await;
    let resumed = c2.next().await;
    assert_eq!(
        resumed["setup"]["sessionResumption"],
        json!({"handle": "h1"})
    );
    c2.send(json!({"setupComplete": {}}));
    c2.send(json!({"toolCall": {"functionCalls": [{"id": "c2", "name": "say", "args": {"text": "again"}}]}}));
    assert_eq!(app.next("say").await, json!({"text": "again"}));
    // A call the server delivers again after the rotation runs once.
    c2.send(json!({"toolCall": {"functionCalls": [{"id": "c2", "name": "say", "args": {"text": "again"}}]}}));
    let again = c2.until(|m| m.get("toolResponse").is_some()).await;
    assert_eq!(again["toolResponse"]["functionResponses"][0]["id"], "c2");
    app.send("live.stop", json!({}));
    let mut events = vec![];
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(5), app.events.recv())
            .await
            .unwrap()
            .unwrap();
        events.push(ev.to_string());
        if ev["type"] == "live.state" {
            assert_eq!(
                ev["data"],
                json!({"on": false, "provider": "gemini-live:gemini-live-1"})
            );
            break;
        }
    }
    assert_eq!(
        events.iter().filter(|e| e.contains("\"say\"")).count(),
        0,
        "said once: {events:?}"
    );
    assert!(!events.iter().any(|e| e.contains(KEY)));
}

#[tokio::test]
async fn gemini_live_without_setup_says_why_and_never_shows_the_key() {
    let (port, mut conns) = stand_in("x-goog-api-key").await;
    let mut live = live_env(&[
        ("GEMINI_API_KEY", KEY.into()),
        (
            "FREEFALL_GEMINI_BASE_URL",
            format!("http://127.0.0.1:{port}/v1beta"),
        ),
    ]);
    live.provider = Some("gemini-live:gemini-4-live".into());
    let (modes, mode) = dry();
    let mut app = App::new(live, false, modes, mode, true);
    app.send("live.start", json!({}));
    let mut c = accept(&mut conns).await;
    c.next().await;
    c.send(json!({"error": {"code": 403, "status": format!("PERMISSION_DENIED for key {KEY}")}}));
    let state = app.next("live.state").await;
    assert_eq!(state["on"], false);
    let error = state["error"].as_str().unwrap();
    assert!(
        error.contains("Gemini Live setup error: PERMISSION_DENIED"),
        "{error}"
    );
    assert!(!state.to_string().contains(KEY), "{state}");
}

#[tokio::test]
async fn openai_realtime_updates_the_session_and_answers_calls() {
    let (port, mut conns) = stand_in("authorization").await;
    let mut live = live_env(&[
        ("OPENAI_API_KEY", KEY.into()),
        (
            "FREEFALL_OPENAI_BASE_URL",
            format!("http://127.0.0.1:{port}/v1"),
        ),
    ]);
    live.provider = Some("openai-realtime:gpt-realtime-2.1".into());
    let (modes, mode) = dry();
    let mut app = App::new(live, false, modes, mode, true);
    app.send("live.start", json!({}));
    let mut c = accept(&mut conns).await;
    assert_eq!(c.path, "/v1/realtime?model=gpt-realtime-2.1");
    assert_eq!(c.header.as_deref(), Some(format!("Bearer {KEY}").as_str()));
    let update = c.next().await;
    assert_eq!(update["type"], "session.update");
    assert_eq!(update["session"]["output_modalities"], json!(["text"]));
    assert_eq!(
        update["session"]["audio"]["input"]["turn_detection"]["type"],
        "server_vad"
    );
    assert_eq!(
        app.next("live.state").await["provider"],
        "openai-realtime:gpt-realtime-2.1"
    );
    let image = c.until(|m| m["type"] == "conversation.item.create").await;
    assert_eq!(image["item"]["id"], "img_000001");
    assert!(
        image["item"]["content"][0]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/jpeg;base64,")
    );
    c.send(json!({"type": "input_audio_buffer.speech_started"}));
    assert_eq!(
        app.next("live.activity").await,
        json!({"who": "user", "active": true})
    );
    c.send(json!({"type": "response.output_item.done", "item": {"type": "function_call", "status": "completed",
        "call_id": "c1", "name": "find", "arguments": "{\"target\": \"second result\"}"}}));
    let output = c
        .until(|m| {
            m["type"] == "conversation.item.create" && m["item"]["type"] == "function_call_output"
        })
        .await;
    assert_eq!(output["item"]["call_id"], "c1");
    let result: Value = serde_json::from_str(output["item"]["output"].as_str().unwrap()).unwrap();
    assert_eq!(
        result,
        json!({"ok": true, "found": true, "ref": "t1", "label": "AXButton 'Jev result 2'", "via": "ax"})
    );
    assert_eq!(c.next().await, json!({"type": "response.create"}));
    // The provider hangs up: Live ends and says so.
    c.say.send(None).unwrap();
    assert_eq!(
        app.next("live.state").await,
        json!({"on": false, "provider": "openai-realtime:gpt-realtime-2.1", "error": "live session closed"})
    );
}

#[tokio::test]
async fn openai_missing_key_says_where_to_add_it() {
    let (modes, mode) = dry();
    let mut app = App::new(settings("fake:fixture"), true, modes, mode, true);
    app.send(
        "live.start",
        json!({"provider": "openai-realtime:gpt-realtime-2.1"}),
    );
    let state = app.next("live.state").await;
    assert_eq!(state["on"], false);
    assert_eq!(
        state["error"],
        "Live needs a OpenAI API key: add one in Settings > Models (OPENAI_API_KEY), then turn Live on again"
    );
}

#[tokio::test]
async fn openai_cancelled_tool_omits_response_create() {
    use pilot_brain::live::{BackendOptions, make_backend};
    let (port, mut conns) = stand_in("authorization").await;
    let env = pilot_brain::providers::Env(
        [
            ("OPENAI_API_KEY".to_string(), KEY.into()),
            (
                "FREEFALL_OPENAI_BASE_URL".to_string(),
                format!("http://127.0.0.1:{port}/v1"),
            ),
        ]
        .into(),
    );
    let b = make_backend(
        "openai-realtime:gpt-realtime-2.1",
        &env,
        BackendOptions {
            silence_ms: 300,
            speak: true,
        },
    )
    .unwrap();
    let connect = tokio::spawn({
        let b = Arc::clone(&b);
        async move { b.connect("sys", &[]).await }
    });
    let mut c = accept(&mut conns).await;
    let update = c.next().await;
    assert_eq!(
        update["session"]["audio"]["input"]["noise_reduction"],
        json!({"type": "far_field"})
    );
    connect.await.unwrap().unwrap();
    b.send_tool_result("c1", "act", &json!({"ok": true}))
        .await
        .unwrap();
    assert_eq!(c.next().await["type"], "conversation.item.create");
    assert_eq!(c.next().await["type"], "response.create");
    b.send_tool_result(
        "c2",
        "act",
        &json!({"ok": false, "cancelled": true, "error": "stopped by the user"}),
    )
    .await
    .unwrap();
    assert_eq!(c.next().await["type"], "conversation.item.create");
    b.send_tool_result("c3", "act", &json!({"ok": false, "error": "denied"}))
        .await
        .unwrap();
    assert_eq!(c.next().await["type"], "conversation.item.create");
    assert_eq!(c.next().await["type"], "response.create");
    b.close().await;
}

/// A minimal backend whose send_audio / send_frame can fail or return false.
struct FailingBackend {
    fail_audio: bool,
    fail_frame: bool,
    skip_frame: bool,
    closed: std::sync::atomic::AtomicBool,
}

impl pilot_brain::live::Backend for FailingBackend {
    fn name(&self) -> String {
        "fake:failing".into()
    }
    fn model(&self) -> String {
        "failing".into()
    }
    fn max_fps(&self) -> f64 {
        10.0
    }
    fn audio_rate(&self) -> u32 {
        24_000
    }
    fn prefers_crops(&self) -> bool {
        false
    }
    fn connect<'a>(
        &'a self,
        _system: &'a str,
        _tools: &'a [pilot_brain::live::ToolSpec],
    ) -> pilot_brain::live::BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
    fn send_audio<'a>(
        &'a self,
        _pcm: &'a [u8],
        _rate: u32,
    ) -> pilot_brain::live::BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            if self.fail_audio {
                Err("provider socket closed".into())
            } else {
                Ok(())
            }
        })
    }
    fn send_frame<'a>(
        &'a self,
        _frame: &'a pilot_brain::live::LiveFrame,
        _note: &'a str,
    ) -> pilot_brain::live::BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            if self.fail_frame {
                Err("provider socket closed".into())
            } else {
                Ok(!self.skip_frame)
            }
        })
    }
    fn send_text<'a>(&'a self, _text: &'a str) -> pilot_brain::live::BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
    fn send_tool_result<'a>(
        &'a self,
        _call_id: &'a str,
        _name: &'a str,
        _result: &'a Value,
    ) -> pilot_brain::live::BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
    fn next_event(&self) -> pilot_brain::live::BoxFuture<'_, LiveEvent> {
        Box::pin(async move {
            while !self.closed.load(std::sync::atomic::Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            LiveEvent::Closed
        })
    }
    fn close(&self) -> pilot_brain::live::BoxFuture<'_, ()> {
        Box::pin(async move {
            self.closed.store(true, std::sync::atomic::Ordering::Relaxed);
        })
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

struct MiniHost {
    t0: std::time::Instant,
    ended: std::sync::Mutex<Option<Option<String>>>,
    frames: std::sync::Mutex<Vec<pilot_brain::frame::Frame>>,
    arrived: tokio::sync::Notify,
}

impl pilot_brain::live::agent::Host for MiniHost {
    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }
    fn emit(&self, _kind: &str, _data: Value) {}
    fn emit_voice(&self, _pcm: &[u8]) {}
    fn newest_frame(&self) -> Option<pilot_brain::frame::Frame> {
        self.frames.lock().unwrap().last().cloned()
    }
    fn next_frame(
        &self,
        after: u64,
        timeout: Duration,
    ) -> pilot_brain::live::BoxFuture<'_, Option<pilot_brain::frame::Frame>> {
        Box::pin(async move {
            let deadline = tokio::time::Instant::now() + timeout;
            loop {
                let w = self.arrived.notified();
                if let Some(f) = self
                    .frames
                    .lock()
                    .unwrap()
                    .last()
                    .filter(|f| f.seq > after)
                {
                    return Some(f.clone());
                }
                if tokio::time::timeout_at(deadline, w).await.is_err() {
                    return None;
                }
            }
        })
    }
    fn frame_after(
        &self,
        _t: f64,
        _timeout: Duration,
    ) -> pilot_brain::live::BoxFuture<'_, Option<pilot_brain::frame::Frame>> {
        Box::pin(async { None })
    }
    fn holding_frames(&self) -> bool {
        false
    }
    fn frame_held(&self, _f: &pilot_brain::frame::Frame) -> bool {
        false
    }
    fn run_turn(
        &self,
        batch: pilot_brain::live::BoxFuture<'static, Value>,
    ) -> pilot_brain::live::BoxFuture<'_, pilot_brain::live::agent::Turn> {
        Box::pin(async move { pilot_brain::live::agent::Turn::Ran(batch.await) })
    }
    fn live_act(&self, lines: Vec<String>) -> pilot_brain::live::BoxFuture<'_, Vec<String>> {
        Box::pin(async move { lines.into_iter().map(|l| format!("{l} (ok)")).collect() })
    }
    fn delegate(&self, _text: &str) -> Result<(i64, String), String> {
        Err("no".into())
    }
    fn wait_task(&self, _task: i64) -> pilot_brain::live::BoxFuture<'_, ()> {
        Box::pin(async {})
    }
    fn cancel_delegate(&self, _task: i64) {}
    fn describe_task(&self, _task: i64) -> Option<Value> {
        None
    }
    fn add_task(&self, _text: &str) -> i64 {
        1
    }
    fn recent_tasks(&self, _n: usize) -> Vec<Value> {
        vec![]
    }
    fn stop(&self) {}
    fn ended(&self, _agent: &Arc<pilot_brain::live::agent::LiveAgent>, reason: Option<String>) {
        *self.ended.lock().unwrap() = Some(reason);
    }
}

struct EmptyAx;

impl pilot_brain::live::resolve::AxSource for EmptyAx {
    fn query(&self) -> pilot_brain::live::BoxFuture<'_, Option<Vec<serde_json::Map<String, Value>>>> {
        Box::pin(async { None })
    }
    fn table(&self) -> Option<pilot_brain::live::resolve::ElementTable> {
        None
    }
    fn seq(&self) -> u64 {
        0
    }
    fn changed_after(&self, _seq: u64) -> bool {
        false
    }
    fn arrival(&self, _delay: Duration) -> pilot_brain::live::BoxFuture<'_, ()> {
        Box::pin(async {})
    }
    fn newest(&self) -> Option<pilot_brain::frame::Frame> {
        None
    }
}

#[tokio::test]
async fn pump_send_failures_end_live_with_a_reason_and_skip_does_not() {
    use pilot_brain::live::agent::{Host, LiveAgent};
    use pilot_brain::live::resolve::Resolver;

    // Audio send failure.
    let host = Arc::new(MiniHost {
        t0: std::time::Instant::now(),
        ended: std::sync::Mutex::new(None),
        frames: std::sync::Mutex::new(vec![]),
        arrived: tokio::sync::Notify::new(),
    });
    let h: Arc<dyn Host> = host.clone();
    let fb = Arc::new(FailingBackend {
        fail_audio: true,
        fail_frame: false,
        skip_frame: false,
        closed: std::sync::atomic::AtomicBool::new(false),
    });
    let a = LiveAgent::new(
        Arc::downgrade(&h),
        fb,
        Resolver::new(
            Arc::new(EmptyAx),
            None,
        ),
        None,
        false,
        false,
    );
    a.start().await.unwrap();
    a.feed_audio(tone(0.05));
    for _ in 0..100 {
        if host.ended.lock().unwrap().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        *host.ended.lock().unwrap(),
        Some(Some("Live stopped: audio could not be sent".into()))
    );
    a.close().await;

    // Frame send failure.
    let host = Arc::new(MiniHost {
        t0: std::time::Instant::now(),
        ended: std::sync::Mutex::new(None),
        frames: std::sync::Mutex::new(vec![pilot_brain::frame::Frame {
            seq: 1,
            t: 0.1,
            width: 64,
            height: 64,
            display: 0,
            jpeg: jpeg(64, 64),
            label: String::new(),
        }]),
        arrived: tokio::sync::Notify::new(),
    });
    let h: Arc<dyn Host> = host.clone();
    let fb = Arc::new(FailingBackend {
        fail_audio: false,
        fail_frame: true,
        skip_frame: false,
        closed: std::sync::atomic::AtomicBool::new(false),
    });
    let a = LiveAgent::new(
        Arc::downgrade(&h),
        fb,
        Resolver::new(
            Arc::new(EmptyAx),
            None,
        ),
        None,
        false,
        false,
    );
    a.start().await.unwrap();
    host.arrived.notify_waiters();
    for _ in 0..100 {
        if host.ended.lock().unwrap().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        *host.ended.lock().unwrap(),
        Some(Some("Live stopped: screen could not be sent".into()))
    );
    a.close().await;

    // send_frame returning Ok(false) is not an error.
    let host = Arc::new(MiniHost {
        t0: std::time::Instant::now(),
        ended: std::sync::Mutex::new(None),
        frames: std::sync::Mutex::new(vec![pilot_brain::frame::Frame {
            seq: 1,
            t: 0.1,
            width: 64,
            height: 64,
            display: 0,
            jpeg: jpeg(64, 64),
            label: String::new(),
        }]),
        arrived: tokio::sync::Notify::new(),
    });
    let h: Arc<dyn Host> = host.clone();
    let fb = Arc::new(FailingBackend {
        fail_audio: false,
        fail_frame: false,
        skip_frame: true,
        closed: std::sync::atomic::AtomicBool::new(false),
    });
    let a = LiveAgent::new(
        Arc::downgrade(&h),
        fb,
        Resolver::new(
            Arc::new(EmptyAx),
            None,
        ),
        None,
        false,
        false,
    );
    a.start().await.unwrap();
    host.arrived.notify_waiters();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(host.ended.lock().unwrap().is_none());
    a.close().await;
}

#[tokio::test]
async fn direct_act_refuses_oversized_and_non_string_batches() {
    let (modes, mode) = dry();
    let app = App::new(LiveSettings::default(), false, modes, mode, true);
    let too_many: Vec<Value> = (0..13)
        .map(|i| json!(format!("click {} 10", 10 + i)))
        .collect();
    let err = app
        .session
        .call(
            "act",
            json!({"lines": too_many}).as_object().unwrap(),
        )
        .await
        .unwrap_err();
    assert!(
        err.contains("at most 12") && err.contains("13 lines") && err.contains("none ran"),
        "{err}"
    );
    let non_str = app
        .session
        .call(
            "act",
            json!({"lines": ["click 10 10", 42]}).as_object().unwrap(),
        )
        .await
        .unwrap_err();
    assert!(non_str.contains("every line must be a string"), "{non_str}");
}
