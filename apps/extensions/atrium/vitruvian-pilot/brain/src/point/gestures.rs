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

//! Dexter step rows to Freefall command lines: `point/gestures.py`.
//!
//! A Dexter step is a few mouse rows 33 ms apart, aimed at one cursor target:
//! (x, y) in 0..1 of the capture, left and right button levels, and a scroll
//! level. `classify` reads back the gesture the model chose (move, hold,
//! click, double click, right click, scroll); `Lane` turns gestures into
//! ordinary lines (`move`, `click`, `double`, `click X Y right`, `scroll`,
//! `drag`), which go through the safety gate and the client like any
//! planner line. A hold is never sent as a raw button press: it becomes one
//! `drag` when Dexter lets go (a `click` if it did not move), so a run that
//! stops mid-hold leaves no button down.

use freefall_pycompat::text::round;

use super::wire::{ROW_WIDTH, Rect};

/// Smaller moves are not worth a command.
pub const MOVE_MIN_PX: i64 = 3;
/// A hold released closer than this is a click.
pub const DRAG_MIN_PX: i64 = 4;
/// One wheel line in Freefall's scroll grammar.
pub const SCROLL_PX: i64 = 40;
/// One step's scroll limit: past this it is not a gesture, and the client posts Int32.
pub const MAX_SCROLL_TICKS: i64 = 500;

pub type Row = [f64; ROW_WIDTH];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gesture {
    /// move | hold | release | click | double | right | scroll
    pub kind: &'static str,
    /// 0..1 of the capture.
    pub x: f64,
    pub y: f64,
    /// Scroll: + up, - down (wheel lines).
    pub ticks: i64,
}

/// `classify`: the gesture one step's rows perform, given whether left was
/// held before.
pub fn classify(
    rows: &[Row],
    held: bool,
    button_threshold: f64,
    scroll_threshold: f64,
    scroll_gain: f64,
) -> Gesture {
    let last = rows.last().expect("a step has rows");
    let (x, y) = (last[0], last[1]);
    let g = |kind, ticks| Gesture { kind, x, y, ticks };
    let left: Vec<bool> = rows.iter().map(|r| r[2] > button_threshold).collect();
    if rows.iter().any(|r| r[3] > button_threshold) {
        return g("right", 0);
    }
    let scroll: f64 = rows
        .iter()
        .map(|r| r[4])
        .filter(|s| s.abs() >= scroll_threshold)
        .sum::<f64>()
        * scroll_gain;
    if scroll != 0.0 {
        // int(): toward zero; a fraction still scrolls one line.
        let t = scroll.trunc() as i64;
        let ticks = (if t != 0 {
            t
        } else if scroll > 0.0 {
            1
        } else {
            -1
        })
        .clamp(-MAX_SCROLL_TICKS, MAX_SCROLL_TICKS);
        return g("scroll", ticks);
    }
    let presses = std::iter::once(held)
        .chain(left[..left.len() - 1].iter().copied())
        .zip(left.iter().copied())
        .filter(|(before, now)| *now && !*before)
        .count();
    if presses >= 2 {
        return g("double", 0);
    }
    if left.iter().all(|l| *l) {
        return g("hold", 0);
    }
    if held {
        return g("release", 0);
    }
    if left[0] || presses > 0 {
        return g("click", 0);
    }
    g("move", 0)
}

/// `to_px`: 0..1 of the capture to frame pixels (Dexter's own rule).
pub fn to_px(x: f64, y: f64, capture: Rect) -> (i64, i64) {
    let px = round(capture.x as f64 + x.clamp(0.0, 1.0) * capture.w as f64);
    let py = round(capture.y as f64 + y.clamp(0.0, 1.0) * capture.h as f64);
    (
        px.min(capture.x + capture.w - 1),
        py.min(capture.y + capture.h - 1),
    )
}

/// Gestures to command lines, with the hold and last-commanded point.
#[derive(Debug, Clone)]
pub struct Lane {
    pub capture: Rect,
    /// The last commanded point, frame px.
    pub cursor: Option<(i64, i64)>,
    pub hold_from: Option<(i64, i64)>,
    pub sent: Vec<String>,
}

impl Lane {
    pub fn new(capture: Rect) -> Lane {
        Lane {
            capture,
            cursor: None,
            hold_from: None,
            sent: vec![],
        }
    }

    pub fn held(&self) -> bool {
        self.hold_from.is_some()
    }

    pub fn lines(&mut self, g: &Gesture) -> Vec<String> {
        let (mut x, mut y) = to_px(g.x, g.y, self.capture);
        let mut out = vec![];
        if g.kind == "hold" {
            if self.hold_from.is_none() {
                self.hold_from = Some((x, y));
            }
        } else if g.kind == "release" {
            let (sx, sy) = self.hold_from.take().unwrap_or((x, y));
            if (sx - x).abs() + (sy - y).abs() < DRAG_MIN_PX {
                x = sx;
                y = sy;
                out.push(format!("click {x} {y}"));
            } else {
                out.push(format!("drag {sx} {sy} {x} {y}"));
            }
        } else if self.held() {
            // Dexter changed its mind: nothing was pressed, drop the hold.
            self.hold_from = None;
        }
        match g.kind {
            "click" => out.push(format!("click {x} {y}")),
            "double" => out.push(format!("double {x} {y}")),
            "right" => out.push(format!("click {x} {y} right")),
            "scroll" => out.push(format!("scroll {x} {y} 0 {}", -g.ticks * SCROLL_PX)),
            "move" => {
                let far = self
                    .cursor
                    .is_none_or(|(lx, ly)| (lx - x).abs() + (ly - y).abs() >= MOVE_MIN_PX);
                if far {
                    out.push(format!("move {x} {y}"));
                }
            }
            _ => {}
        }
        // Pending holds and small moves leave the last commanded point alone.
        if !out.is_empty() {
            self.cursor = Some((x, y));
        }
        self.sent.extend(out.iter().cloned());
        out
    }
}

/// `presses_twice`: a double click; wait for the whole step before asking
/// again.
pub fn presses_twice(rows: &[Row], threshold: f64) -> bool {
    [2, 3].iter().any(|&col| {
        let down: Vec<bool> = rows.iter().map(|r| r[col] >= threshold).collect();
        std::iter::once(false)
            .chain(down[..down.len().saturating_sub(1)].iter().copied())
            .zip(down.iter().copied())
            .filter(|(before, now)| *now && !*before)
            .count()
            >= 2
    })
}
