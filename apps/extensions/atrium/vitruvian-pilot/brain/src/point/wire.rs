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

//! The dexter-server wire (protocol 106): Freefall's `point/wire.py`.
//!
//! msgpack maps over one WebSocket, each with a "type". Client to server:
//! config, view, warmup, session_begin, instruction, obs, session_end,
//! keepalive. Server to client: server_config, view_set, view_refused,
//! warmup_done, session_ready, obs_ack, actions, session_ended. Reading is
//! strict, with Python's checks in Python's order and its messages: a bad or
//! hostile server cannot inject odd values.

use freefall_pycompat::text;

use super::msgpack::{self, Value};
use crate::pyjson::py_float;

pub const PROTOCOL_VERSION: i128 = 106;
/// x, y (0..1 of the capture), left, right, scroll.
pub const STATE_WIDTH: usize = 5;
pub const ROW_WIDTH: usize = 5;
pub const ROW_FIELDS: [&str; ROW_WIDTH] = ["x", "y", "left", "right", "scroll"];
pub const STEP_STATUSES: &[&str] = &["none", "complete", "impossible"];
pub const MAX_ROWS: usize = 64;
/// Past this scroll gain one step stops being a gesture; the client posts Int32 wheel lines.
pub const MAX_SCROLL_GAIN: f64 = 100.0;

/// The server sent something this client does not accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError(pub String);

fn bad<T>(msg: impl Into<String>) -> Result<T, WireError> {
    Err(WireError(msg.into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl Rect {
    fn to_map(self) -> Value {
        Value::map(vec![
            ("x", Value::Int(self.x.into())),
            ("y", Value::Int(self.y.into())),
            ("w", Value::Int(self.w.into())),
            ("h", Value::Int(self.h.into())),
        ])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServerConfig {
    pub control_hz: i64,
    pub request_stride: i64,
    pub images_per_request: i64,
    pub image_stride: i64,
    pub image_on_every_capture: bool,
    pub button_threshold: f64,
    pub cursor_deadzone: f64,
    pub scroll_threshold: f64,
    pub scroll_gain: f64,
    pub combine: String,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Actions {
    pub session_id: String,
    pub rows: Vec<[f64; ROW_WIDTH]>,
    pub first_frame_id: i64,
    pub read_frame_id: i64,
    pub inference_ms: f64,
    pub step_status: Option<String>,
}

/// One server message.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    ServerConfig(ServerConfig),
    ViewSet(Rect),
    ViewRefused(String),
    WarmupDone,
    Keepalive,
    SessionReady(String),
    SessionEnded(String),
    ObsAck(String, i64),
    Actions(Actions),
}

impl Message {
    pub fn kind(&self) -> &'static str {
        match self {
            Message::ServerConfig(_) => "server_config",
            Message::ViewSet(_) => "view_set",
            Message::ViewRefused(_) => "view_refused",
            Message::WarmupDone => "warmup_done",
            Message::Keepalive => "keepalive",
            Message::SessionReady(_) => "session_ready",
            Message::SessionEnded(_) => "session_ended",
            Message::ObsAck(..) => "obs_ack",
            Message::Actions(_) => "actions",
        }
    }
}

// ------------------------------------------------------------------- encode

fn pack(kind: &str, fields: Vec<(&str, Value)>) -> Vec<u8> {
    let mut items = vec![("type", Value::Str(kind.into()))];
    items.extend(fields);
    msgpack::pack(&Value::map(items))
}

pub fn config(package_version: &str) -> Vec<u8> {
    pack(
        "config",
        vec![
            ("protocol_version", Value::Int(PROTOCOL_VERSION)),
            ("package_version", Value::Str(package_version.into())),
            ("platform", Value::Str("macos".into())),
            ("features", Value::Array(vec![])),
        ],
    )
}

pub fn view(display: Rect, wanted: Rect) -> Vec<u8> {
    pack(
        "view",
        vec![("display", display.to_map()), ("wanted", wanted.to_map())],
    )
}

pub fn warmup(jpeg: &[u8]) -> Vec<u8> {
    pack("warmup", vec![("frame", Value::Bin(jpeg.to_vec()))])
}

/// `SESSION_ID`: `^[A-Za-z0-9_-]{1,64}$`.
pub fn session_id_ok(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `session_begin` or `session_end`.
pub fn session(kind: &str, session_id: &str) -> Result<Vec<u8>, &'static str> {
    if !["session_begin", "session_end"].contains(&kind) || !session_id_ok(session_id) {
        return Err("bad session message");
    }
    Ok(pack(
        kind,
        vec![("session_id", Value::Str(session_id.into()))],
    ))
}

pub fn instruction(session_id: &str, text: &str, frame_id: i64) -> Result<Vec<u8>, &'static str> {
    if text::strip(text).is_empty() {
        return Err("blank instruction");
    }
    Ok(pack(
        "instruction",
        vec![
            ("session_id", Value::Str(session_id.into())),
            ("text", Value::Str(text.into())),
            ("frame_id", Value::Int(frame_id.into())),
        ],
    ))
}

pub fn obs(
    session_id: &str,
    jpeg: &[u8],
    state: &[f64],
    frame_id: i64,
    t: f64,
    request: bool,
) -> Result<Vec<u8>, &'static str> {
    if state.len() != STATE_WIDTH {
        return Err("state needs 5 values");
    }
    Ok(pack(
        "obs",
        vec![
            ("session_id", Value::Str(session_id.into())),
            ("frame", Value::Bin(jpeg.to_vec())),
            (
                "state",
                Value::Array(state.iter().map(|v| Value::Float(*v)).collect()),
            ),
            ("frame_id", Value::Int(frame_id.into())),
            ("t", Value::Float(t)),
            ("request", Value::Bool(request)),
        ],
    ))
}

pub fn keepalive() -> Vec<u8> {
    pack("keepalive", vec![])
}

// ------------------------------------------------------------------- decode

/// Python's `repr` of a decoded value, for the messages that quote one.
pub fn repr(v: &Value) -> String {
    match v {
        Value::Nil => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => py_float(*f),
        Value::Str(s) => text::repr(s),
        Value::Bin(b) => {
            let mut out = String::from("b'");
            for &c in b {
                match c {
                    b'\\' => out.push_str("\\\\"),
                    b'\'' => out.push_str("\\'"),
                    b'\t' => out.push_str("\\t"),
                    b'\n' => out.push_str("\\n"),
                    b'\r' => out.push_str("\\r"),
                    0x20..=0x7e => out.push(c as char),
                    _ => out.push_str(&format!("\\x{c:02x}")),
                }
            }
            out.push('\'');
            out
        }
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(repr).collect::<Vec<_>>().join(", ")
        ),
        Value::Map(items) => format!(
            "{{{}}}",
            items
                .iter()
                .map(|(k, v)| format!("{}: {}", repr(k), repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Ext(t, data) => format!(
            "ExtType(code={t}, data={})",
            repr(&Value::Bin(data.clone()))
        ),
    }
}

/// Which Python type a field must be.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Int,
    Num,
    Str,
    Dict,
    List,
    Bool,
}

/// `_field`: the value under `name` when it has the right type.
fn field<'a>(raw: &'a Value, name: &str, kind: Kind) -> Result<&'a Value, WireError> {
    let (Value::Map(_), Some(v)) = (raw, raw.get(name)) else {
        return bad(format!("missing field '{name}'"));
    };
    let ok = match kind {
        Kind::Int => matches!(v, Value::Int(_)),
        Kind::Num => matches!(v, Value::Int(_) | Value::Float(_) | Value::Bool(_)),
        Kind::Str => matches!(v, Value::Str(_)),
        Kind::Dict => matches!(v, Value::Map(_)),
        Kind::List => matches!(v, Value::Array(_)),
        Kind::Bool => matches!(v, Value::Bool(_)),
    };
    if !ok {
        return bad(format!("field '{name}' has the wrong type"));
    }
    Ok(v)
}

/// `_int`, between `low` and `high`.
fn int(raw: &Value, name: &str, low: i128, high: i128) -> Result<i64, WireError> {
    let Value::Int(v) = field(raw, name, Kind::Int)? else {
        unreachable!()
    };
    if !(low..=high).contains(v) {
        return bad(format!("field '{name}' out of range"));
    }
    Ok(*v as i64)
}

const SAFE: i128 = 1 << 53;

fn int53(raw: &Value, name: &str) -> Result<i64, WireError> {
    int(raw, name, -SAFE, SAFE)
}

/// `_num`: a finite number (an int is read as a float).
fn num(raw: &Value, name: &str) -> Result<f64, WireError> {
    let x = match field(raw, name, Kind::Num)? {
        Value::Int(i) => *i as f64,
        Value::Float(f) if f.is_finite() => *f,
        _ => return bad(format!("field '{name}' must be a finite number")),
    };
    Ok(x)
}

/// `_level`: a 0..1 level (or -1..1 for signed `scroll`).
fn level(value: &Value, name: &str) -> Result<f64, WireError> {
    let x = match value {
        Value::Int(i) => *i as f64,
        Value::Float(f) if f.is_finite() => *f,
        _ => return bad(format!("field '{name}' must be a finite number")),
    };
    let (low, low_str) = if name == "scroll" {
        (-1.0, "-1")
    } else {
        (0.0, "0")
    };
    if !(low..=1.0).contains(&x) {
        return bad(format!(
            "field '{name}' must be {low_str}..1, not {}",
            repr(value)
        ));
    }
    Ok(x)
}

/// `_unit`: a 0..1 numeric field inside a map.
fn unit(raw: &Value, name: &str) -> Result<f64, WireError> {
    let value = num(raw, name)?;
    level(&Value::Float(value), name)
}

/// `_gain`: a scroll gain in 0..=MAX_SCROLL_GAIN.
fn gain(raw: &Value, name: &str) -> Result<f64, WireError> {
    let value = num(raw, name)?;
    if !(0.0..=MAX_SCROLL_GAIN).contains(&value) {
        return bad(format!(
            "field '{name}' must be 0..100, not {}",
            py_float(value)
        ));
    }
    Ok(value)
}

fn str_field(raw: &Value, name: &str) -> Result<String, WireError> {
    match field(raw, name, Kind::Str)? {
        Value::Str(s) => Ok(s.clone()),
        _ => unreachable!(),
    }
}

fn rect(raw: &Value) -> Result<Rect, WireError> {
    let lim = 1 << 20;
    let r = Rect {
        x: int(raw, "x", -lim, lim)?,
        y: int(raw, "y", -lim, lim)?,
        w: int(raw, "w", -lim, lim)?,
        h: int(raw, "h", -lim, lim)?,
    };
    if r.w < 1 || r.h < 1 {
        return bad("rect needs a positive size");
    }
    Ok(r)
}

fn session_id(raw: &Value) -> Result<String, WireError> {
    let sid = str_field(raw, "session_id")?;
    if !session_id_ok(&sid) {
        return bad("bad session id");
    }
    Ok(sid)
}

/// `decode`: one server message (`binary`: it came as a binary frame).
pub fn decode(data: &[u8], binary: bool) -> Result<Message, WireError> {
    if !binary {
        return bad("expected a binary message");
    }
    let raw = msgpack::unpack(data).map_err(|_| WireError("not msgpack".into()))?;
    let kind = str_field(&raw, "type")?;
    Ok(match kind.as_str() {
        "server_config" => {
            let pv = raw.get("protocol_version");
            let speaks = match pv {
                Some(Value::Int(i)) => *i == PROTOCOL_VERSION,
                Some(Value::Float(f)) => *f == PROTOCOL_VERSION as f64,
                _ => false,
            };
            if !speaks {
                return bad(format!(
                    "server speaks protocol {}, this client {PROTOCOL_VERSION}",
                    pv.map_or("None".to_string(), repr)
                ));
            }
            let sched = field(&raw, "image_schedule", Kind::Dict)?;
            let play = field(&raw, "play", Kind::Dict)?;
            let combine = field(&raw, "combine", Kind::Dict)?;
            let model = match raw.get("model") {
                Some(Value::Str(s)) => Some(s.clone()),
                _ => None,
            };
            Message::ServerConfig(ServerConfig {
                control_hz: int(&raw, "control_hz", 1, 240)?,
                request_stride: int(sched, "request_stride", 1, 1000)?,
                images_per_request: int(sched, "images_per_request", 1, 1000)?,
                image_stride: int(sched, "image_stride", 1, 1000)?,
                image_on_every_capture: matches!(
                    field(sched, "image_on_every_capture", Kind::Bool)?,
                    Value::Bool(true)
                ),
                button_threshold: unit(play, "button_threshold")?,
                cursor_deadzone: unit(play, "cursor_deadzone")?,
                scroll_threshold: unit(play, "scroll_threshold")?,
                scroll_gain: gain(play, "scroll_gain")?,
                combine: str_field(combine, "name")?,
                model,
            })
        }
        "view_set" => Message::ViewSet(rect(field(&raw, "capture", Kind::Dict)?)?),
        "view_refused" => {
            Message::ViewRefused(text::prefix(&str_field(&raw, "reason")?, 300).to_string())
        }
        "warmup_done" => Message::WarmupDone,
        "keepalive" => Message::Keepalive,
        "session_ready" => Message::SessionReady(session_id(&raw)?),
        "session_ended" => Message::SessionEnded(session_id(&raw)?),
        "obs_ack" => Message::ObsAck(session_id(&raw)?, int53(&raw, "frame_id")?),
        "actions" => {
            let Value::Array(rows) = field(&raw, "rows", Kind::List)? else {
                unreachable!()
            };
            if rows.is_empty() || rows.len() > MAX_ROWS {
                return bad("actions need 1 to 64 rows");
            }
            let mut parsed = vec![];
            for row in rows {
                let Value::Array(vals) = row else {
                    return bad("an action row needs 5 values");
                };
                if vals.len() != ROW_WIDTH {
                    return bad("an action row needs 5 values");
                }
                let mut out = [0.0; ROW_WIDTH];
                for ((slot, v), field_name) in out.iter_mut().zip(vals).zip(ROW_FIELDS) {
                    *slot = level(v, field_name)?;
                }
                parsed.push(out);
            }
            let status = match raw.get("step_status") {
                None | Some(Value::Nil) => None,
                Some(Value::Str(s)) if STEP_STATUSES.contains(&s.as_str()) => Some(s.clone()),
                Some(other) => return bad(format!("unknown step_status {}", repr(other))),
            };
            let out = Actions {
                session_id: session_id(&raw)?,
                rows: parsed,
                first_frame_id: int53(&raw, "first_frame_id")?,
                read_frame_id: int53(&raw, "read_frame_id")?,
                inference_ms: num(&raw, "inference_ms")?,
                step_status: status,
            };
            if out.first_frame_id <= out.read_frame_id {
                return bad("first_frame_id must be after read_frame_id");
            }
            Message::Actions(out)
        }
        other => return bad(format!("unexpected message {}", text::repr(other))),
    })
}
