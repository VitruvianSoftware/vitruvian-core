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

//! What the brain decides about drawing lines before they reach the client,
//! and what it makes of the client's `draw.event` reports, as Freefall's
//! Python brain does (`freefall/draw.py`, `brain/loop.py`). Upstream's
//! `freefall_lines::draw` parses the lines and keeps the drawing budget.

use freefall_lines::Command;
use serde_json::Value;

/// `MAX_STROKES_PER_TURN` (loop.py): mouse strokes (`drag`, `hold mouse`)
/// in one model turn.
pub const MAX_STROKES_PER_TURN: u32 = 6;
/// `MAX_STROKE_POINTS` (commands.py): `move` lines while the button is held.
pub const MAX_STROKE_POINTS: u32 = 40;

/// The client's message when a client without the `draw` capability is
/// asked for anything but the four v1 drawings (`_draw_refusal`).
pub const CANNOT_DRAW: &str = "this client cannot draw that; use say, point, or plain circle, arrow and highlight lines without labels, ids or options";

/// `point` with an instruction goes to the pointer lane, which this brain
/// does not have (as Python without `FREEFALL_POINTER`).
pub const NO_POINTER: &str = "point is unavailable here: it needs FREEFALL_POINTER and a client with a target app. Use click/move/scroll lines instead.";

/// `is_legacy`: one of the four v1 drawings with nothing new on it, which
/// every client draws.
pub fn is_legacy(cmd: &Command) -> bool {
    let keys: &[&str] = match cmd.verb.as_str() {
        "circle" => &["x", "y", "r"],
        "arrow" => &["x1", "y1", "x2", "y2"],
        "highlight" => &["x", "y", "w", "h"],
        "clear" => &[],
        _ => return false,
    };
    cmd.args.keys().all(|k| keys.contains(&k.as_str()))
}

/// `EVENT_KINDS`: what a client may report about the drawings.
const EVENT_KINDS: &[&str] = &["cleared", "dismissed", "moved", "paused", "resumed"];
/// At most this many ids in one report (session.py `draw_event`).
const MAX_EVENT_IDS: usize = 32;

/// A `draw.event` the session accepted.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawEvent {
    pub kind: String,
    pub ids: Vec<String>,
    pub by: String,
}

/// `_ID`: `[A-Za-z0-9_-]{1,24}`, the whole id.
fn id_ok(id: &str) -> bool {
    (1..=24).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// session.py `draw_event`'s checks, on the event's data as sent. Err: the
/// session answers it as a bad event.
pub fn read_event(data: &Value) -> Result<DrawEvent, &'static str> {
    let kind = data.get("kind").and_then(Value::as_str).unwrap_or("");
    let by = match data.get("by") {
        None => "user",
        Some(v) => v.as_str().unwrap_or(""),
    };
    if !EVENT_KINDS.contains(&kind) || !matches!(by, "user" | "client") {
        return Err("invalid draw event");
    }
    let ids = match data.get("ids") {
        None => vec![],
        Some(Value::Array(a)) if a.len() <= MAX_EVENT_IDS => {
            let mut ids = Vec::with_capacity(a.len());
            for v in a {
                match v.as_str() {
                    Some(s) if id_ok(s) => ids.push(s.to_string()),
                    _ => return Err("invalid draw ids"),
                }
            }
            ids
        }
        Some(_) => return Err("invalid draw ids"),
    };
    Ok(DrawEvent {
        kind: kind.to_string(),
        ids,
        by: by.to_string(),
    })
}

/// `feedback_line`: one planner feedback line for a `draw.event`.
pub fn feedback_line(ev: &DrawEvent) -> String {
    let names = if ev.ids.is_empty() {
        "a drawing".to_string()
    } else {
        ev.ids
            .iter()
            .map(|i| format!("@{i}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let user = ev.by == "user";
    match ev.kind.as_str() {
        "cleared" if user => {
            "The user cleared your drawings. Do not draw them again unless asked.".into()
        }
        "cleared" => "Your drawings were cleared.".into(),
        "dismissed" if !user => format!("The client removed {names}."),
        "dismissed" => format!("The user dismissed {names}. Do not draw it again unless asked."),
        "moved" => format!(
            "{names} moved with its window or element: the screen changed, look again before clicking."
        ),
        "paused" => "The user paused drawing: draw lines are not shown until they turn it back on. Answer with say.".into(),
        "resumed" => "Drawing is back on.".into(),
        other => format!("drawing event {other}"),
    }
}

/// One turn's mouse-drawing limits (loop.py `_stroke_limit`): strokes
/// (`drag`, `hold mouse`) and `move` lines while the button is held.
#[derive(Debug, Default)]
pub struct StrokeLimit {
    strokes: u32,
    points: u32,
    /// A line went past a limit: the rest of the turn is skipped.
    pub capped: bool,
}

impl StrokeLimit {
    pub fn new_turn(&mut self) {
        *self = StrokeLimit::default();
    }

    /// Why this line may not run, or None (it is counted). `mouse_held`:
    /// the button is down as the line runs. Once a line went past, every
    /// later line of the turn is skipped, except a release of what is held.
    pub fn check(&mut self, cmd: &Command, mouse_held: bool) -> Option<String> {
        let key = cmd.args.get("key").and_then(Value::as_str);
        if self.capped {
            if cmd.verb == "release" && (key != Some("mouse") || mouse_held) {
                return None;
            }
            return Some("an earlier line went past the drawing limit".into());
        }
        let hold_mouse = cmd.verb == "hold" && key == Some("mouse");
        if cmd.verb == "drag" || hold_mouse {
            if self.strokes >= MAX_STROKES_PER_TURN {
                return Some(format!(
                    "more than {MAX_STROKES_PER_TURN} strokes in one turn"
                ));
            }
            self.strokes += 1;
            if hold_mouse {
                self.points = 0;
            }
        } else if cmd.verb == "move" && mouse_held {
            if self.points >= MAX_STROKE_POINTS {
                return Some(format!(
                    "more than {MAX_STROKE_POINTS} move points in one stroke"
                ));
            }
            self.points += 1;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn draw_events_are_checked_as_python_checks_them() {
        let ok = read_event(&json!({"kind": "dismissed", "ids": ["a-1", "b_2"]})).unwrap();
        assert_eq!(ok.by, "user");
        assert_eq!(ok.ids, ["a-1", "b_2"]);
        for bad in [
            json!({"kind": "exploded"}),
            json!({"kind": "cleared", "by": "robot"}),
            json!({"kind": "cleared", "by": null}),
            json!({"kind": "dismissed", "ids": ["bad id!"]}),
            json!({"kind": "dismissed", "ids": "a"}),
            json!({"kind": "dismissed", "ids": [""]}),
            json!({"kind": "dismissed", "ids": ["x".repeat(25)]}),
            json!({"kind": "dismissed", "ids": vec!["a"; 33]}),
        ] {
            assert!(read_event(&bad).is_err(), "{bad}");
        }
        assert!(read_event(&json!({"kind": "dismissed", "ids": vec!["a"; 32]})).is_ok());
    }

    #[test]
    fn feedback_lines() {
        let ev = |kind: &str, ids: &[&str], by: &str| DrawEvent {
            kind: kind.into(),
            ids: ids.iter().map(|s| s.to_string()).collect(),
            by: by.into(),
        };
        assert_eq!(
            feedback_line(&ev("dismissed", &["x", "y"], "client")),
            "The client removed @x, @y."
        );
        assert_eq!(
            feedback_line(&ev("cleared", &[], "client")),
            "Your drawings were cleared."
        );
        assert_eq!(
            feedback_line(&ev("moved", &[], "client")),
            "a drawing moved with its window or element: the screen changed, look again before clicking."
        );
    }
}
