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

//! The pointer pieces against the pinned Python (fixtures/record_pointer.py):
//! every client message byte for byte, server messages decoded or refused
//! with Python's message, gestures, lanes, URL parsing and checks, loopback
//! and choosing a pointer from its settings.

use pilot_brain::point::gestures::{self, Gesture, Lane, Row};
use pilot_brain::point::msgpack::{self, Value as Mp};
use pilot_brain::point::wire::{self, Message, Rect};
use pilot_brain::point::{self, urlsplit};
use serde_json::{Value, json};

fn fixture() -> Value {
    let path = std::env::var("POINTER").expect("POINTER points at the fixture");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Bytes as the recorder wrote them: hex, or past 4 KiB the first 16 bytes,
/// the length and a SHA-256.
fn digest(b: &[u8]) -> Value {
    use sha2::{Digest, Sha256};
    if b.len() <= 4096 {
        return json!(hex(b));
    }
    json!({ "head": hex(&b[..16]), "len": b.len(), "sha256": hex(&Sha256::digest(b)) })
}

/// A test value written short: {"repeat": text, "times": n}.
fn big(v: &Value) -> String {
    match v.get("repeat") {
        Some(r) => s(r).repeat(v["times"].as_u64().unwrap() as usize),
        None => s(v).to_string(),
    }
}

/// The recorder's typed msgpack value.
fn build(v: &Value) -> Mp {
    let a = v.as_array().unwrap();
    match s(&a[0]) {
        "int" => Mp::Int(s(&a[1]).parse().unwrap()),
        "str" => Mp::Str(s(&a[1]).into()),
        "bin" => Mp::Bin(unhex(s(&a[1]))),
        "float" => Mp::Float(a[1].as_f64().unwrap()),
        "nil" => Mp::Nil,
        "bool" => Mp::Bool(a[1] == true),
        "list" => Mp::Array(a[1].as_array().unwrap().iter().map(build).collect()),
        "map" => Mp::Map(
            a[1].as_array()
                .unwrap()
                .iter()
                .map(|kv| (build(&kv[0]), build(&kv[1])))
                .collect(),
        ),
        "str*" => Mp::Str(s(&a[1]).repeat(a[2].as_u64().unwrap() as usize)),
        "bin*" => Mp::Bin(unhex(s(&a[1])).repeat(a[2].as_u64().unwrap() as usize)),
        "list*" => Mp::Array(
            (0..a[1].as_u64().unwrap())
                .map(|i| Mp::Int(i.into()))
                .collect(),
        ),
        "map*" => Mp::Map(
            (0..a[1].as_u64().unwrap())
                .map(|i| (Mp::Str(format!("k{i}")), Mp::Int(i.into())))
                .collect(),
        ),
        other => panic!("{other}"),
    }
}

#[test]
fn msgpack_writes_as_python_writes() {
    let f = fixture();
    for c in f["pack"].as_array().unwrap() {
        let packed = msgpack::pack(&build(&c[0]));
        assert_eq!(
            digest(&packed),
            c[1],
            "pack {}",
            c[0].to_string().chars().take(80).collect::<String>()
        );
        // And reads back the same.
        assert_eq!(
            msgpack::unpack(&packed).map(|v| msgpack::pack(&v)),
            Ok(packed.clone())
        );
    }
}

fn rect(v: &Value) -> Rect {
    let n = |i: usize| v[i].as_i64().unwrap();
    Rect {
        x: n(0),
        y: n(1),
        w: n(2),
        h: n(3),
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

#[test]
fn client_messages_are_pythons_bytes() {
    let f = fixture();
    for c in f["encode"].as_array().unwrap() {
        let a = &c["args"];
        let got: Result<Vec<u8>, &str> = match s(&c["fn"]) {
            "config" => Ok(wire::config(s(&a[0]))),
            "view" => Ok(wire::view(rect(&a[0]), rect(&a[1]))),
            "warmup" => Ok(wire::warmup(&unhex(&big(&a[0])))),
            "session" => wire::session(s(&a[0]), s(&a[1])),
            "instruction" => wire::instruction(s(&a[0]), &big(&a[1]), a[2].as_i64().unwrap()),
            "obs" => {
                let state: Vec<f64> = a[2]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_f64().unwrap())
                    .collect();
                wire::obs(
                    s(&a[0]),
                    &unhex(&big(&a[1])),
                    &state,
                    a[3].as_i64().unwrap(),
                    a[4].as_f64().unwrap(),
                    a[5] == true,
                )
            }
            "keepalive" => Ok(wire::keepalive()),
            other => panic!("{other}"),
        };
        let got = match got {
            Ok(b) => json!({ "hex": digest(&b) }),
            Err(e) => json!({ "error": e }),
        };
        let want = json!({ "hex": c["hex"], "error": c["error"] });
        let want: serde_json::Map<String, Value> = want
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        assert_eq!(
            got,
            Value::Object(want),
            "{} {}",
            c["fn"],
            c["args"].to_string().chars().take(120).collect::<String>()
        );
    }
}

/// A float the way the recorder wrote it: a number, or {"f": repr} for
/// inf and nan.
fn num(x: f64) -> Value {
    if x.is_finite() {
        json!(x)
    } else {
        json!({ "f": pilot_brain::pyjson::py_float(x) })
    }
}

fn as_json(m: &Message) -> Value {
    let value = match m {
        Message::ServerConfig(c) => json!({
            "control_hz": c.control_hz, "request_stride": c.request_stride,
            "images_per_request": c.images_per_request, "image_stride": c.image_stride,
            "image_on_every_capture": c.image_on_every_capture, "button_threshold": c.button_threshold,
            "cursor_deadzone": c.cursor_deadzone, "scroll_threshold": c.scroll_threshold,
            "scroll_gain": c.scroll_gain, "combine": c.combine, "model": c.model,
        }),
        Message::ViewSet(r) => json!({ "x": r.x, "y": r.y, "w": r.w, "h": r.h }),
        Message::ViewRefused(why) => json!(why),
        Message::WarmupDone | Message::Keepalive => Value::Null,
        Message::SessionReady(sid) | Message::SessionEnded(sid) => json!(sid),
        Message::ObsAck(sid, n) => json!([sid, n]),
        Message::Actions(a) => json!({
            "session_id": a.session_id,
            "rows": a.rows.iter().map(|r| r.iter().map(|x| num(*x)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "first_frame_id": a.first_frame_id, "read_frame_id": a.read_frame_id,
            "inference_ms": num(a.inference_ms), "step_status": a.step_status,
        }),
    };
    json!({ "kind": m.kind(), "value": value })
}

#[test]
fn server_messages_decode_as_in_python() {
    let f = fixture();
    for c in f["decode"].as_array().unwrap() {
        let (data, binary) = match c.get("hex") {
            Some(h) => (unhex(s(h)), true),
            None => (b"keepalive".to_vec(), false),
        };
        let got = match wire::decode(&data, binary) {
            Ok(m) => as_json(&m),
            Err(e) => json!({ "error": e.0 }),
        };
        let mut want = c.as_object().unwrap().clone();
        want.remove("hex");
        want.remove("text");
        assert_eq!(
            got,
            Value::Object(want),
            "decode {}",
            c.get("hex").map_or("(text)", |h| s(h))
        );
    }
}

fn rows(v: &Value) -> Vec<Row> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let mut out = [0.0; 5];
            for (slot, x) in out.iter_mut().zip(r.as_array().unwrap()) {
                *slot = x.as_f64().unwrap();
            }
            out
        })
        .collect()
}

#[test]
fn gestures_and_lanes_match_python() {
    let f = fixture();
    for c in f["classify"].as_array().unwrap() {
        let a: Vec<f64> = c["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let g = gestures::classify(
            &rows(&c["rows"]),
            c["held"] == true,
            a.first().copied().unwrap_or(0.5),
            a.get(1).copied().unwrap_or(0.5),
            a.get(2).copied().unwrap_or(1.0),
        );
        assert_eq!(
            json!([g.kind, g.x, g.y, g.ticks]),
            c["gesture"],
            "classify {c}"
        );
    }
    for c in f["to_px"].as_array().unwrap() {
        let (x, y) = gestures::to_px(c[0].as_f64().unwrap(), c[1].as_f64().unwrap(), rect(&c[2]));
        assert_eq!(json!([x, y]), c[3], "to_px {c}");
    }
    for c in f["twice"].as_array().unwrap() {
        assert_eq!(
            json!(gestures::presses_twice(
                &rows(&c[0]),
                c[1].as_f64().unwrap()
            )),
            c[2],
            "twice {c}"
        );
    }
    for lane in f["lanes"].as_array().unwrap() {
        let mut l = Lane::new(Rect {
            x: 0,
            y: 0,
            w: 200,
            h: 100,
        });
        for step in lane["steps"].as_array().unwrap() {
            let g = &step["gesture"];
            let kind: &'static str = match s(&g[0]) {
                "move" => "move",
                "hold" => "hold",
                "release" => "release",
                "click" => "click",
                "double" => "double",
                "right" => "right",
                "scroll" => "scroll",
                other => panic!("{other}"),
            };
            let lines = l.lines(&Gesture {
                kind,
                x: g[1].as_f64().unwrap(),
                y: g[2].as_f64().unwrap(),
                ticks: g.get(3).and_then(Value::as_i64).unwrap_or(0),
            });
            assert_eq!(json!(lines), step["lines"], "lane step {g}");
            assert_eq!(
                json!(l.cursor.map(|(a, b)| [a, b])),
                step["cursor"],
                "cursor after {g}"
            );
            assert_eq!(
                json!(l.hold_from.map(|(a, b)| [a, b])),
                step["hold_from"],
                "hold after {g}"
            );
        }
        assert_eq!(json!(l.sent), lane["sent"]);
    }
}

#[test]
fn urls_hosts_and_pointer_specs_match_python() {
    let f = fixture();
    for c in f["urls"].as_array().unwrap() {
        let url = s(&c["url"]);
        let split = match urlsplit(url) {
            Ok(p) => json!({
                "scheme": p.scheme, "netloc": p.netloc, "path": p.path, "query": p.query,
                "fragment": p.fragment, "username": p.username(), "password": p.password(),
                "hostname": p.hostname(),
            }),
            Err(_) => json!("err"),
        };
        assert_eq!(split, c["split"], "urlsplit {url:?}");
        let check = match point::check_url(url) {
            Ok(u) => json!({ "ok": u }),
            Err(e) => json!({ "error": e.0 }),
        };
        assert_eq!(check, c["check"], "check_url {url:?}");
        // Python raises where urlsplit does; it only ever runs on a checked URL.
        if let Some(ok) = c["cleartext"].get("ok") {
            assert_eq!(
                json!(point::cleartext_remote(url)),
                *ok,
                "cleartext_remote {url:?}"
            );
        }
    }
    for c in f["hosts"].as_array().unwrap() {
        assert_eq!(
            json!(point::is_loopback(c[0].as_str())),
            c[1],
            "is_loopback {}",
            c[0]
        );
    }
    for c in f["specs"].as_array().unwrap() {
        let got = match point::get_pointer(
            s(&c["spec"]),
            s(&c["url"]),
            c["allow"] == true,
            s(&c["box"]),
        ) {
            Ok(None) => json!({ "ok": null }),
            Ok(Some(p)) => {
                json!({ "ok": { "url": p.url, "guard": p.guard.map(|(a, b, x, y)| [a, b, x, y]) } })
            }
            Err(e) => json!({ "error": e.0 }),
        };
        let mut want = serde_json::Map::new();
        for k in ["ok", "error"] {
            if let Some(v) = c.get(k) {
                want.insert(k.into(), v.clone());
            }
        }
        assert_eq!(got, Value::Object(want), "get_pointer {c}");
        if !point::pointer_off(s(&c["spec"])) {
            let got = match point::pointer_url(s(&c["spec"]), s(&c["url"]), c["allow"] == true) {
                Ok(u) => json!({ "ok": u }),
                Err(e) => json!({ "error": e.0 }),
            };
            assert_eq!(got, c["pointer_url"], "pointer_url {c}");
        }
    }
}
