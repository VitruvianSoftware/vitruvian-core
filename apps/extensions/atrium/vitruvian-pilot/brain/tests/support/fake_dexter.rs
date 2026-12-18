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

//! The recorder's scripted dexter-server (fixtures/record_pointer_lane.py's
//! `FakeDexter`), ported for the Rust tests: answers each requested frame
//! with the next scripted step, and keeps what it saw.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use pilot_brain::point::msgpack::{self, Value as Mp};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as WsMessage;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn int(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

/// A Python value from msgpack (the server's view of a message).
fn to_json(v: &Mp) -> Value {
    match v {
        Mp::Nil => Value::Null,
        Mp::Bool(b) => json!(b),
        Mp::Int(i) => json!(*i as i64),
        Mp::Float(f) => json!(f),
        Mp::Str(s) => json!(s),
        Mp::Bin(b) => json!(hex(b)),
        Mp::Array(a) => Value::Array(a.iter().map(to_json).collect()),
        Mp::Map(m) => Value::Object(
            m.iter()
                .map(|(k, v)| {
                    let Mp::Str(k) = k else { panic!("a str key") };
                    (k.clone(), to_json(v))
                })
                .collect(),
        ),
        Mp::Ext(..) => Value::Null,
    }
}

fn pack(kind: &str, fields: Vec<(&str, Mp)>) -> Vec<u8> {
    let mut items = vec![("type", Mp::Str(kind.into()))];
    items.extend(fields);
    msgpack::pack(&Mp::map(items))
}

fn mp(v: &Value) -> Mp {
    match v {
        Value::Null => Mp::Nil,
        Value::Bool(b) => Mp::Bool(*b),
        Value::Number(n) if n.is_i64() => Mp::Int(n.as_i64().unwrap().into()),
        Value::Number(n) => Mp::Float(n.as_f64().unwrap()),
        Value::String(s) => Mp::Str(s.clone()),
        Value::Array(a) => Mp::Array(a.iter().map(mp).collect()),
        Value::Object(o) => Mp::Map(o.iter().map(|(k, v)| (Mp::Str(k.clone()), mp(v))).collect()),
    }
}

/// What the scripted server saw.
#[derive(Default)]
pub struct Seen {
    pub messages: Vec<(String, Value)>,
    pub obs: Vec<Value>,
    pub sizes: BTreeSet<(u32, u32)>,
    pub authorization: Option<String>,
}

/// The recorder's `FakeDexter`, ported.
pub async fn serve(steps: Vec<(Value, Value)>, server: Value) -> (u16, Arc<Mutex<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let out = seen.clone();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let auth = Arc::new(Mutex::new(None));
        let a = auth.clone();
        let mut ws = tokio_tungstenite::accept_hdr_async(
            tcp,
            move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, resp| {
                *a.lock().unwrap() = req
                    .headers()
                    .get("authorization")
                    .map(|v| v.to_str().unwrap().to_string());
                Ok(resp)
            },
        )
        .await
        .unwrap();
        seen.lock().unwrap().authorization = auth.lock().unwrap().clone();
        let mut steps = std::collections::VecDeque::from(steps);
        let mut views = 0;
        let config = json!({
            "protocol_version": 106,
            "control_hz": 30,
            "image_schedule": {"request_stride": 4, "images_per_request": 1, "image_stride": 1,
                "image_on_every_capture": server.get("every_capture").cloned().unwrap_or(json!(true))},
            "play": {"button_threshold": 0.5, "cursor_deadzone": 0.0, "scroll_threshold": 0.5, "scroll_gain": 1.0},
            "combine": {"name": server.get("combine").cloned().unwrap_or(json!("play_steps")), "numbers": {}},
            "model": "dexter-1-0.8b",
            "allowed_features": [],
        });
        while let Some(Ok(m)) = ws.next().await {
            let WsMessage::Binary(data) = m else { continue };
            let raw = msgpack::unpack(&data).unwrap();
            let Mp::Map(items) = &raw else {
                panic!("a map")
            };
            let kind = match raw.get("type") {
                Some(Mp::Str(k)) => k.clone(),
                _ => panic!("a type"),
            };
            let shown = Mp::Map(
                items
                    .iter()
                    .filter(|(k, _)| *k != Mp::Str("frame".into()))
                    .cloned()
                    .collect(),
            );
            let frame_size = |raw: &Mp| match raw.get("frame") {
                Some(Mp::Bin(b)) => {
                    let i = image::load_from_memory(b).unwrap();
                    (i.width(), i.height())
                }
                _ => panic!("a frame"),
            };
            if kind == "obs" {
                seen.lock().unwrap().obs.push(to_json(&shown));
            } else {
                seen.lock()
                    .unwrap()
                    .messages
                    .push((kind.clone(), to_json(&shown)));
            }
            let sid = || raw.get("session_id").cloned().unwrap_or(Mp::Nil);
            let reply = match kind.as_str() {
                "config" => {
                    let Mp::Map(c) = mp(&config) else {
                        unreachable!()
                    };
                    let mut fields: Vec<(&str, Mp)> = vec![];
                    let owned: Vec<(String, Mp)> = c
                        .into_iter()
                        .map(|(k, v)| {
                            (
                                if let Mp::Str(k) = k {
                                    k
                                } else {
                                    unreachable!()
                                },
                                v,
                            )
                        })
                        .collect();
                    for (k, v) in &owned {
                        fields.push((k.as_str(), v.clone()));
                    }
                    Some(pack("server_config", fields))
                }
                "view" => {
                    views += 1;
                    if views
                        <= server
                            .get("refuse_views")
                            .and_then(Value::as_i64)
                            .unwrap_or(0)
                    {
                        Some(pack(
                            "view_refused",
                            vec![("reason", Mp::Str(format!("no {views}")))],
                        ))
                    } else {
                        let c = server
                            .get("capture")
                            .cloned()
                            .unwrap_or(json!([50, 40, 300, 220]));
                        let c: Vec<i64> = c.as_array().unwrap().iter().map(int).collect();
                        let rect = Mp::map(vec![
                            ("x", Mp::Int(c[0].into())),
                            ("y", Mp::Int(c[1].into())),
                            ("w", Mp::Int(c[2].into())),
                            ("h", Mp::Int(c[3].into())),
                        ]);
                        Some(pack("view_set", vec![("capture", rect)]))
                    }
                }
                "warmup" => {
                    let s = frame_size(&raw);
                    seen.lock().unwrap().sizes.insert(s);
                    Some(pack("warmup_done", vec![]))
                }
                "session_begin" => Some(pack("session_ready", vec![("session_id", sid())])),
                "session_end" => Some(pack("session_ended", vec![("session_id", sid())])),
                "obs" => {
                    let s = frame_size(&raw);
                    seen.lock().unwrap().sizes.insert(s);
                    let fid = match raw.get("frame_id") {
                        Some(Mp::Int(i)) => *i as i64,
                        _ => panic!("a frame id"),
                    };
                    ws.send(WsMessage::Binary(pack(
                        "obs_ack",
                        vec![("session_id", sid()), ("frame_id", Mp::Int(fid.into()))],
                    )))
                    .await
                    .ok();
                    if server.get("keepalive") == Some(&json!(true)) {
                        ws.send(WsMessage::Binary(pack("keepalive", vec![])))
                            .await
                            .ok();
                    }
                    let requested = raw.get("request") == Some(&Mp::Bool(true));
                    match (requested, steps.pop_front()) {
                        (true, Some((rows, status))) if requested => {
                            let rows = mp(&rows);
                            match status.as_str() {
                                Some("!other_session") => Some(pack(
                                    "actions",
                                    vec![
                                        ("session_id", Mp::Str("someone_else".into())),
                                        ("rows", rows),
                                        ("first_frame_id", Mp::Int((fid + 2).into())),
                                        ("read_frame_id", Mp::Int(fid.into())),
                                        ("inference_ms", Mp::Float(1.0)),
                                    ],
                                )),
                                Some("!view_set") => Some(pack(
                                    "view_set",
                                    vec![(
                                        "capture",
                                        Mp::map(vec![
                                            ("x", Mp::Int(0)),
                                            ("y", Mp::Int(0)),
                                            ("w", Mp::Int(1)),
                                            ("h", Mp::Int(1)),
                                        ]),
                                    )],
                                )),
                                _ => {
                                    let mut fields = vec![
                                        ("session_id", sid()),
                                        ("rows", rows),
                                        ("first_frame_id", Mp::Int((fid + 2).into())),
                                        ("read_frame_id", Mp::Int(fid.into())),
                                        ("inference_ms", Mp::Float(12.5)),
                                    ];
                                    if let Some(s) = status.as_str() {
                                        fields.push(("step_status", Mp::Str(s.into())));
                                    }
                                    Some(pack("actions", fields))
                                }
                            }
                        }
                        (false, Some(step)) => {
                            steps.push_front(step);
                            None
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(r) = reply {
                ws.send(WsMessage::Binary(r)).await.ok();
            }
        }
    });
    (port, out)
}
