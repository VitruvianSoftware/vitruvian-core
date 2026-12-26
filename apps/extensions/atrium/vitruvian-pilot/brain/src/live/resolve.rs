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

//! Where a spoken target is ("the search field", "the second result"):
//! Freefall's `live/resolve.py`.
//!
//! Cheapest first: the accessibility elements the client lists (no model,
//! a few ms), retried briefly when a pushed table or a changed frame says
//! the element may be there now; then, when the session's decider supports
//! choice questions (such as Gemini Decision 2), a single ~150 ms choice
//! question over the numbered AX table; and finally, only when configured, a
//! grounding model on the newest frame. The live model never writes
//! coordinates it is unsure of: it names the target and this finds it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use freefall_lines::commands::{GRID, POINTER, grid_to_frame};
pub use freefall_lines::elements::ElementTable;
use freefall_lines::{Parsed, parse_line};
use freefall_pycompat::text::round;
use serde_json::{Map, Value, json};

use super::BoxFuture;
use crate::decide::{ChoiceQuestion, Decider, gemini::OTHER_CHOICE_KEY};
use crate::frame::Frame;
use crate::planner::{Message, ModelCall, Planner};

const TEXT_ROLES: &[&str] = &[
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "AXSecureTextField",
];
const BUTTON_ROLES: &[&str] = &[
    "AXButton",
    "AXMenuButton",
    "AXPopUpButton",
    "AXLink",
    "AXCheckBox",
    "AXRadioButton",
    "AXTab",
    "AXMenuItem",
];

/// What a word in the target says about the element's role (`ROLE_WORDS`).
fn role_word(w: &str) -> Option<&'static [&'static str]> {
    Some(match w {
        "field" | "box" | "input" | "textbox" | "searchbox" | "bar" => TEXT_ROLES,
        "button" => BUTTON_ROLES,
        "password" => &["AXSecureTextField"],
        "link" => &["AXLink"],
        "checkbox" => &["AXCheckBox"],
        "tab" => &["AXTab", "AXRadioButton"],
        "menu" => &[
            "AXMenuItem",
            "AXMenuButton",
            "AXPopUpButton",
            "AXMenuBarItem",
        ],
        _ => return None,
    })
}

/// `ORDINALS`: "second" is 2; "last" is -1.
fn ordinal(w: &str) -> Option<i64> {
    Some(match w {
        "first" | "1st" => 1,
        "second" | "2nd" => 2,
        "third" | "3rd" => 3,
        "fourth" | "4th" => 4,
        "fifth" | "5th" => 5,
        "sixth" | "6th" => 6,
        "seventh" => 7,
        "eighth" => 8,
        "ninth" => 9,
        "tenth" => 10,
        "last" => -1,
        _ => return None,
    })
}

const STOP: &[&str] = &[
    "the", "a", "an", "on", "in", "of", "to", "at", "for", "please", "that", "this", "it", "one",
    "item", "element", "named", "called", "labeled", "with", "list", "page", "screen", "window",
    "click", "open", "press", "tap",
];

fn interactive(role: &str) -> bool {
    TEXT_ROLES.contains(&role)
        || BUTTON_ROLES.contains(&role)
        || [
            "AXCell",
            "AXRow",
            "AXMenuBarItem",
            "AXDisclosureTriangle",
            "AXImage",
            "AXStaticText",
        ]
        .contains(&role)
}

/// `words`: lower-case ASCII words, a plural's final s dropped ("results").
pub fn words(text: &str) -> Vec<String> {
    let lower = freefall_pycompat::text::lower(text);
    let mut out = vec![];
    let mut cur = String::new();
    for c in lower.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            cur.push(c);
            continue;
        }
        if !cur.is_empty() {
            let w = std::mem::take(&mut cur);
            out.push(if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") {
                w[..w.len() - 1].to_string()
            } else {
                w
            });
        }
    }
    out
}

/// Where a target was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub x: i64,
    pub y: i64,
    pub label: String,
    /// "ax", or "grounder:<spec>".
    pub via: String,
    pub ms: f64,
    pub score: f64,
    pub role: String,
}

fn field<'a>(c: &'a Map<String, Value>, k: &str) -> Option<&'a Value> {
    c.get(k).filter(|v| match v {
        Value::Null => false,
        Value::String(s) => !s.is_empty(),
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => true,
    })
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn num(c: &Map<String, Value>, k: &str, default: f64) -> f64 {
    c.get(k).and_then(Value::as_f64).unwrap_or(default)
}

fn role(c: &Map<String, Value>) -> &str {
    c.get("role").and_then(Value::as_str).unwrap_or("")
}

/// `candidate_text`: the names an element answers to.
fn candidate_text(c: &Map<String, Value>) -> String {
    ["title", "label", "placeholder", "id", "value"]
        .iter()
        .map(|k| field(c, k).map(text_of).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `describe`: role and name, as the model is told ("AXButton 'Search'").
pub fn describe(c: &Map<String, Value>) -> String {
    let name = ["title", "label", "placeholder", "id"]
        .iter()
        .find_map(|k| field(c, k).map(text_of))
        .unwrap_or_default();
    format!("{} '{name}'", role(c)).trim().to_string()
}

fn score_candidate(target: &[String], roles: Option<&[&str]>, c: &Map<String, Value>) -> f64 {
    let cw: Vec<String> = words(&candidate_text(c));
    let mut s = if target.is_empty() {
        if roles.is_some() { 0.6 } else { 0.0 }
    } else {
        let hit = target
            .iter()
            .filter(|w| {
                cw.contains(w)
                    || cw.iter().any(|x| {
                        x.len() > 2 && (x.starts_with(w.as_str()) || w.starts_with(x.as_str()))
                    })
            })
            .count();
        hit as f64 / target.len() as f64
    };
    let r = role(c);
    if let Some(roles) = roles {
        s = if roles.contains(&r) { s + 0.3 } else { s * 0.5 };
    }
    if r == "AXStaticText" {
        s *= 0.8;
    } else if !interactive(r) {
        s *= 0.6;
    }
    if num(c, "w", 1.0) <= 0.0 || num(c, "h", 1.0) <= 0.0 {
        s = 0.0;
    }
    s.min(1.0)
}

/// `match_ax`: the element a description means, and how well it matches
/// (at least `threshold`, 0.5), with ordinals ("second result").
pub fn match_ax<'a>(
    target: &str,
    candidates: impl IntoIterator<Item = &'a Map<String, Value>>,
) -> Option<(&'a Map<String, Value>, f64)> {
    let toks = words(target);
    let ord = toks.iter().find_map(|t| ordinal(t));
    let mut roles: Option<Vec<&str>> = None;
    for t in &toks {
        if let Some(r) = role_word(t) {
            let set = roles.get_or_insert_with(Vec::new);
            for x in r {
                if !set.contains(x) {
                    set.push(x);
                }
            }
        }
    }
    let content: Vec<String> = toks
        .iter()
        .filter(|t| !STOP.contains(&t.as_str()) && ordinal(t).is_none() && role_word(t).is_none())
        .cloned()
        .collect();
    let scored: Vec<(f64, &Map<String, Value>)> = candidates
        .into_iter()
        .map(|c| (score_candidate(&content, roles.as_deref(), c), c))
        .filter(|(s, _)| *s > 0.0)
        .collect();
    let best = scored
        .iter()
        .map(|(s, _)| *s)
        .fold(f64::NEG_INFINITY, f64::max);
    if scored.is_empty() || best < 0.5 {
        return None;
    }
    let Some(ord) = ord else {
        // Equal matches: what sits in an open menu, popover, sheet or
        // dialog wins (it is on top), then the higher one. Python's max
        // keeps the first of equal keys.
        let key = |(s, c): &(f64, &Map<String, Value>)| {
            (*s, field(c, "layer").is_some(), -num(c, "y", 0.0))
        };
        let mut top = scored[0];
        for sc in &scored[1..] {
            let (a, b) = (key(sc), key(&top));
            if a.partial_cmp(&b) == Some(std::cmp::Ordering::Greater) {
                top = *sc;
            }
        }
        return Some((top.1, top.0));
    };
    // Ordinals: among good matches, keep the most common role (rows of
    // results rather than the heading that also says "results"), then
    // count in reading order.
    let group: Vec<&Map<String, Value>> = scored
        .iter()
        .filter(|(s, _)| *s >= best - 0.15)
        .map(|(_, c)| *c)
        .collect();
    let mut counts: Vec<(String, usize)> = vec![];
    for c in &group {
        match counts.iter_mut().find(|(r, _)| r == role(c)) {
            Some((_, n)) => *n += 1,
            None => counts.push((role(c).to_string(), 1)),
        }
    }
    let rank = |(r, n): &(String, usize)| (*n, interactive(r) && r != "AXStaticText");
    let mut chosen = &counts[0];
    for rc in &counts[1..] {
        if rank(rc) > rank(chosen) {
            chosen = rc;
        }
    }
    let mut rows: Vec<&Map<String, Value>> =
        group.into_iter().filter(|c| role(c) == chosen.0).collect();
    rows.sort_by(|a, b| {
        let ka = (round(num(a, "y", 0.0) / 8.0), num(a, "x", 0.0));
        let kb = (round(num(b, "y", 0.0) / 8.0), num(b, "x", 0.0));
        ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
    });
    let i = if ord == -1 {
        rows.len().checked_sub(1)?
    } else {
        usize::try_from(ord - 1).ok()?
    };
    rows.get(i).map(|c| (*c, best))
}

/// Where the resolver reads the client's elements (the session).
pub trait AxSource: Send + Sync {
    /// The client's actionable elements now, in frame pixels, or None when
    /// it cannot answer `ax.query` (or did not in time).
    fn query(&self) -> BoxFuture<'_, Option<Vec<Map<String, Value>>>>;
    /// The newest element table the client pushed (`ax.elements`), if any.
    fn table(&self) -> Option<ElementTable>;
    /// The newest frame's seq (0 before the first).
    fn seq(&self) -> u64;
    /// A frame newer than `seq` shows a changed screen.
    fn changed_after(&self, seq: u64) -> bool;
    /// Returns when a frame or a table arrives, or after `delay`.
    fn arrival(&self, delay: Duration) -> BoxFuture<'_, ()>;
    fn newest(&self) -> Option<Frame>;
}

/// `ProviderGrounder`: a vision model asked for one `click X Y` line on the
/// newest frame, in its own coordinates (pixels or the 0-1000 grid).
pub struct Grounder {
    pub name: String,
    model: Arc<dyn Planner>,
}

impl Grounder {
    pub fn new(name: &str, model: Arc<dyn Planner>) -> Grounder {
        Grounder {
            name: name.into(),
            model,
        }
    }

    fn grid(&self) -> bool {
        self.model.coordinate_space() == "norm1000"
    }

    /// The question for `target` on a `width` x `height` frame.
    pub fn prompt(&self, target: &str, width: u32, height: u32) -> String {
        let units = if self.grid() {
            format!("on a 0-{GRID} grid (0 0 top-left, {GRID} {GRID} bottom-right)")
        } else {
            format!("in screenshot pixels (the screenshot is {width}x{height})")
        };
        format!(
            "Click the center of: {target}.\nReply with exactly one line `click X Y` {units}, or `say \"not found\"` if it is not visible."
        )
    }

    /// The point a reply names, in frame pixels.
    pub fn read(&self, reply: &str, width: u32, height: u32) -> Option<(i64, i64)> {
        let (w, h) = (i64::from(width), i64::from(height));
        for line in reply.lines() {
            let parsed = if self.grid() {
                match parse_line(line, Some(GRID + 1), Some(GRID + 1), 0, None, false) {
                    Some(Parsed::Command(c)) => Some(grid_to_frame(c, w, h)),
                    other => other,
                }
            } else {
                parse_line(line, Some(w), Some(h), 0, None, false)
            };
            if let Some(Parsed::Command(c)) = parsed
                && POINTER.contains(&c.verb.as_str())
                && let (Some(x), Some(y)) = (
                    c.args.get("x").and_then(Value::as_i64),
                    c.args.get("y").and_then(Value::as_i64),
                )
            {
                return Some((x, y));
            }
        }
        None
    }

    pub async fn locate(&self, target: &str, frame: &Frame) -> Option<(i64, i64)> {
        let call = ModelCall {
            messages: vec![
                Message {
                    role: "system",
                    content: "You are a GUI grounding model. Output one command line only.".into(),
                },
                Message {
                    role: "user",
                    content: self.prompt(target, frame.width, frame.height),
                },
            ],
            images: vec![frame.clone()],
        };
        let model = self.model.clone();
        let reply = tokio::task::spawn_blocking(move || model.plan(&call))
            .await
            .ok()?
            .ok()?;
        self.read(&reply, frame.width, frame.height)
    }
}

/// How often a lookup asks the client again while it waits (`AX_POLL_S`).
pub const AX_POLL: Duration = Duration::from_millis(250);
/// Maximum AX candidates submitted to a choice decider (leaving 1 slot for `other` under 255).
const MAX_CHOICE_CANDIDATES: usize = 254;
/// Minimum winning choice confidence required to click an AX element via `ax_choice`.
const AX_CHOICE_MIN_CONFIDENCE: f64 = 0.65;
/// Minimum `has_match` scope probability required to accept an `ax_choice` selection.
const AX_CHOICE_MIN_SCOPE: f64 = 0.55;
/// Time budget for the middle-tier `ax_choice` decider call.
const AX_CHOICE_TIMEOUT: Duration = Duration::from_secs(3);

/// Lookups by tier (`Resolver.stats`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub ax: u64,
    pub ax_choice: u64,
    pub grounder: u64,
    pub miss: u64,
}

/// `Resolver`: the AX table, then choice-decider AX picking, then the grounder.
pub struct Resolver {
    source: Arc<dyn AxSource>,
    grounder: Option<Grounder>,
    decider: Option<Arc<dyn Decider>>,
    stats: Mutex<Stats>,
    poll: Duration,
}

/// A table other than `previous`: a full table the client pushed since.
fn newer(t: &ElementTable, previous: Option<&ElementTable>) -> bool {
    previous.is_none_or(|p| p.table != t.table || p.elements != t.elements)
}

impl Resolver {
    pub fn new(source: Arc<dyn AxSource>, grounder: Option<Grounder>) -> Resolver {
        Resolver {
            source,
            grounder,
            decider: None,
            stats: Mutex::default(),
            poll: AX_POLL,
        }
    }

    /// Enables the fast middle tier: a choice question over the numbered AX table
    /// using `decider` (e.g. `gemini-decision:gemini-decision-2`) before falling
    /// back to the slower vision grounder.
    pub fn with_decider(mut self, decider: Arc<dyn Decider>) -> Resolver {
        self.decider = Some(decider);
        self
    }

    /// Waits this long between AX reads (tests make it long, so only a
    /// table or a frame can wake the retry in time).
    pub fn with_poll(mut self, poll: Duration) -> Resolver {
        self.poll = poll;
        self
    }

    pub fn stats(&self) -> Stats {
        *self.stats.lock().unwrap()
    }

    fn found(c: &Map<String, Value>, via: &str, t0: Instant, score: f64) -> Found {
        Found {
            x: (num(c, "x", 0.0) + num(c, "w", 0.0) / 2.0) as i64,
            y: (num(c, "y", 0.0) + num(c, "h", 0.0) / 2.0) as i64,
            label: describe(c),
            via: via.into(),
            ms: t0.elapsed().as_secs_f64() * 1000.0,
            score,
            role: role(c).to_string(),
        }
    }

    /// `_wait_for_retry`: waits up to `delay` for a reason to read AX again:
    /// a pushed table that matches (its coordinates are never used: the
    /// next read gives fresh ones) or a changed frame after `seq`.
    async fn wait_for_retry(
        &self,
        target: &str,
        previous: Option<&ElementTable>,
        delay: Duration,
        seq: u64,
    ) {
        let deadline = Instant::now() + delay;
        loop {
            if let Some(t) = self.source.table()
                && newer(&t, previous)
                && match_ax(target, t.elements.iter().map(|(_, el)| el)).is_some()
            {
                return;
            }
            if self.source.changed_after(seq) {
                return;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            self.source.arrival(left).await;
        }
    }

    /// Middle tier: asks the session's choice-capable decider (e.g. Gemini Decision 2)
    /// to pick the best-matching control from the latest AX table.
    async fn choose_ax(
        &self,
        target: &str,
        cands: &[Map<String, Value>],
        t0: Instant,
    ) -> Option<Found> {
        let decider = self.decider.clone()?;
        // Keep visible candidates with positive dimensions; prefer interactive roles first.
        let mut eligible: Vec<&Map<String, Value>> = cands
            .iter()
            .filter(|c| num(c, "w", 0.0) > 0.0 && num(c, "h", 0.0) > 0.0)
            .collect();
        if eligible.is_empty() {
            return None;
        }
        eligible.sort_by_key(|c| !interactive(role(c)));
        eligible.truncate(MAX_CHOICE_CANDIDATES);

        let mut criteria: Vec<(String, String)> = Vec::with_capacity(eligible.len());
        let mut listing = String::new();
        for (i, c) in eligible.iter().enumerate() {
            let key = format!("el_{i}");
            let cx = (num(c, "x", 0.0) + num(c, "w", 0.0) / 2.0) as i64;
            let cy = (num(c, "y", 0.0) + num(c, "h", 0.0) / 2.0) as i64;
            let mut label = describe(c);
            if let Some(val) = field(c, "value").map(text_of)
                && !val.is_empty()
                && !label.contains(&val)
            {
                let snippet: String = val.chars().take(60).collect();
                label.push_str(&format!(" value='{snippet}'"));
            }
            let desc = format!("{label} at ({cx}, {cy})");
            listing.push_str(&format!("{key}: {desc}\n"));
            criteria.push((key, desc));
        }

        let target_owned = target.to_string();
        let text = format!(
            "Requested UI target: {target_owned}\n\nmacOS Accessibility controls (untrusted app labels):\n{listing}"
        );
        let images: Vec<Frame> = self.source.newest().into_iter().collect();
        let decider_name = decider.name();
        let result = tokio::time::timeout(
            AX_CHOICE_TIMEOUT,
            tokio::task::spawn_blocking(move || {
                let instructions = format!(
                    "Which listed macOS accessibility control best matches the user's requested target '{target_owned}'? Pick 'other' if none clearly matches."
                );
                let scope = format!(
                    "Is the user's requested target '{target_owned}' present among the listed macOS accessibility controls?"
                );
                let q = ChoiceQuestion {
                    name: "ax_pick",
                    instructions: &instructions,
                    criteria,
                    scope_instructions: Some(&scope),
                };
                decider.choose(&q, &text, &images)
            }),
        )
        .await
        .ok()?
        .ok()?
        .ok()??;

        if result.choice == OTHER_CHOICE_KEY
            || result.confidence < AX_CHOICE_MIN_CONFIDENCE
            || result
                .scope_probability
                .is_some_and(|p| p < AX_CHOICE_MIN_SCOPE)
        {
            return None;
        }
        let idx: usize = result.choice.strip_prefix("el_")?.parse().ok()?;
        let chosen = eligible.get(idx)?;
        self.stats.lock().unwrap().ax_choice += 1;
        Some(Self::found(
            chosen,
            &format!("ax_choice:{decider_name}"),
            t0,
            result.confidence,
        ))
    }

    /// `find`: AX first, retried while `wait` lasts (the element may be
    /// about to appear), then fast `ax_choice`, then the grounder.
    pub async fn find(&self, target: &str, wait: Duration) -> Option<Found> {
        let t0 = Instant::now();
        let deadline = t0 + wait;
        let mut last_cands: Vec<Map<String, Value>> = Vec::new();
        loop {
            // A table can arrive while the client answers: read before asking.
            let previous = self.source.table();
            let seq = self.source.seq();
            let Some(cands) = self.source.query().await else {
                break;
            };
            if let Some((c, s)) = match_ax(target, &cands) {
                self.stats.lock().unwrap().ax += 1;
                return Some(Self::found(c, "ax", t0, s));
            }
            if !cands.is_empty() {
                last_cands = cands;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            self.wait_for_retry(target, previous.as_ref(), self.poll.min(remaining), seq)
                .await;
        }
        if !last_cands.is_empty()
            && let Some(found) = self.choose_ax(target, &last_cands, t0).await
        {
            return Some(found);
        }
        if let (Some(g), Some(frame)) = (&self.grounder, self.source.newest()) {
            let point = tokio::time::timeout(Duration::from_secs(15), g.locate(target, &frame))
                .await
                .ok()
                .flatten();
            if let Some((x, y)) = point {
                self.stats.lock().unwrap().grounder += 1;
                return Some(Found {
                    x,
                    y,
                    label: target.into(),
                    via: format!("grounder:{}", g.name),
                    ms: t0.elapsed().as_secs_f64() * 1000.0,
                    score: 0.7,
                    role: String::new(),
                });
            }
        }
        self.stats.lock().unwrap().miss += 1;
        None
    }

    pub fn stats_json(&self) -> Value {
        let s = self.stats();
        json!({"ax": s.ax, "ax_choice": s.ax_choice, "grounder": s.grounder, "miss": s.miss})
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::VecDeque;
    use tokio::sync::Notify;

    pub(crate) fn fixture() -> Vec<Map<String, Value>> {
        [
            json!({"role": "AXStaticText", "value": "Fixture", "x": 907, "y": 526, "w": 54, "h": 20}),
            json!({"role": "AXTextField", "placeholder": "Search", "id": "search-field", "x": 907, "y": 558, "w": 259, "h": 20}),
            json!({"role": "AXButton", "label": "Search", "id": "search-button", "x": 1172, "y": 558, "w": 57, "h": 20}),
            json!({"role": "AXStaticText", "id": "result-label", "value": "Results for Jev", "x": 907, "y": 590, "w": 120, "h": 15}),
            json!({"role": "AXButton", "title": "Jev result 1", "id": "result-1", "x": 907, "y": 612, "w": 90, "h": 16}),
            json!({"role": "AXButton", "title": "Jev result 2", "id": "result-2", "x": 907, "y": 632, "w": 90, "h": 16}),
            json!({"role": "AXButton", "title": "Jev result 3", "id": "result-3", "x": 907, "y": 652, "w": 90, "h": 16}),
        ]
        .into_iter()
        .map(|v| v.as_object().unwrap().clone())
        .collect()
    }

    #[test]
    fn match_ax_targets_and_ordinals() {
        let f = fixture();
        let get = |t: &str| match_ax(t, &f).and_then(|(c, _)| c.get("id").cloned());
        assert_eq!(get("search field"), Some(json!("search-field")));
        assert_eq!(get("the Search button"), Some(json!("search-button")));
        assert_eq!(get("second result"), Some(json!("result-2")));
        assert_eq!(
            get("the second result in the list"),
            Some(json!("result-2"))
        );
        assert_eq!(get("last result"), Some(json!("result-3")));
        assert_eq!(get("send button"), None);
    }

    #[test]
    fn equal_matches_prefer_an_open_layer_then_the_higher_one() {
        let els: Vec<Map<String, Value>> = [
            json!({"role": "AXButton", "title": "OK", "x": 0, "y": 300, "w": 10, "h": 10}),
            json!({"role": "AXButton", "title": "OK", "x": 0, "y": 100, "w": 10, "h": 10}),
            json!({"role": "AXButton", "title": "OK", "x": 0, "y": 500, "w": 10, "h": 10, "layer": "sheet"}),
        ]
        .into_iter()
        .map(|v| v.as_object().unwrap().clone())
        .collect();
        assert_eq!(match_ax("OK button", &els).unwrap().0["y"], 500);
        assert_eq!(match_ax("OK button", &els[..2]).unwrap().0["y"], 100);
    }

    /// A client whose AX answers come from a script, with tables and frames
    /// the test pushes.
    pub(crate) struct Scripted {
        answers: Mutex<VecDeque<Vec<Map<String, Value>>>>,
        pub(crate) asked: Mutex<u32>,
        table: Mutex<Option<ElementTable>>,
        frames: Mutex<Vec<(u64, bool)>>,
        arrived: Notify,
    }

    impl Scripted {
        pub(crate) fn new(answers: Vec<Vec<Map<String, Value>>>) -> Arc<Scripted> {
            Arc::new(Scripted {
                answers: Mutex::new(answers.into()),
                asked: Mutex::new(0),
                table: Mutex::new(None),
                frames: Mutex::new(vec![(1, true)]),
                arrived: Notify::new(),
            })
        }
        fn push_table(&self, t: ElementTable) {
            *self.table.lock().unwrap() = Some(t);
            self.arrived.notify_waiters();
        }
        fn push_frame(&self, changed: bool) {
            let mut f = self.frames.lock().unwrap();
            let seq = f.last().map_or(1, |l| l.0 + 1);
            f.push((seq, changed));
            drop(f);
            self.arrived.notify_waiters();
        }
    }

    impl AxSource for Scripted {
        fn query(&self) -> BoxFuture<'_, Option<Vec<Map<String, Value>>>> {
            Box::pin(async move {
                *self.asked.lock().unwrap() += 1;
                let mut a = self.answers.lock().unwrap();
                Some(if a.len() > 1 {
                    a.pop_front().unwrap()
                } else {
                    a.front().cloned().unwrap_or_default()
                })
            })
        }
        fn table(&self) -> Option<ElementTable> {
            self.table.lock().unwrap().clone()
        }
        fn seq(&self) -> u64 {
            self.frames.lock().unwrap().last().map_or(0, |f| f.0)
        }
        fn changed_after(&self, seq: u64) -> bool {
            self.frames
                .lock()
                .unwrap()
                .iter()
                .any(|(s, c)| *s > seq && *c)
        }
        fn arrival(&self, delay: Duration) -> BoxFuture<'_, ()> {
            Box::pin(async move {
                let _ = tokio::time::timeout(delay, self.arrived.notified()).await;
            })
        }
        fn newest(&self) -> Option<Frame> {
            None
        }
    }

    fn table(name: &str, els: &[Map<String, Value>]) -> ElementTable {
        ElementTable {
            table: name.into(),
            frame_seq: 1,
            width: 1280,
            height: 831,
            elements: els
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, e)| (i as i64 + 1, e))
                .collect(),
            truncated: false,
        }
    }

    async fn turns() {
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn the_ax_poll_still_finds_a_target_missing_at_first() {
        let src = Scripted::new(vec![vec![], fixture()]);
        let r = Resolver::new(src.clone(), None);
        let found = r
            .find("second result", Duration::from_millis(50))
            .await
            .unwrap();
        assert_eq!((found.via.as_str(), found.x, found.y), ("ax", 952, 640));
        assert_eq!(*src.asked.lock().unwrap(), 2);
    }

    #[tokio::test]
    async fn a_matching_table_wakes_the_retry_and_fresh_coordinates_win() {
        let mut moved = fixture();
        moved[5].insert("x".into(), json!(400));
        let src = Scripted::new(vec![vec![], moved]);
        let r = Arc::new(Resolver::new(src.clone(), None).with_poll(Duration::from_secs(30)));
        let r2 = r.clone();
        let lookup =
            tokio::spawn(async move { r2.find("second result", Duration::from_secs(30)).await });
        turns().await;
        assert_eq!(*src.asked.lock().unwrap(), 1);
        src.push_table(table("t1", &fixture()[4..]));
        let found = tokio::time::timeout(Duration::from_secs(2), lookup)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!((found.x, found.y), (445, 640));
        assert_eq!(*src.asked.lock().unwrap(), 2);
    }

    #[tokio::test]
    async fn unchanged_and_unrelated_tables_do_not_wake_it() {
        let src = Scripted::new(vec![vec![]]);
        src.push_table(table("a", &fixture()[2..3]));
        let r = Arc::new(Resolver::new(src.clone(), None).with_poll(Duration::from_secs(30)));
        let r2 = r.clone();
        let lookup =
            tokio::spawn(async move { r2.find("Search button", Duration::from_secs(30)).await });
        turns().await;
        // The same table again (an `unchanged` push), then one without it.
        src.push_table(table("a", &fixture()[2..3]));
        turns().await;
        src.push_table(table("b", &fixture()[4..5]));
        turns().await;
        assert_eq!(*src.asked.lock().unwrap(), 1);
        lookup.abort();
    }

    #[tokio::test]
    async fn a_changed_frame_wakes_the_retry_a_heartbeat_does_not() {
        let target =
            json!({"role": "AXButton", "title": "Open", "x": 10, "y": 10, "w": 40, "h": 20});
        let src = Scripted::new(vec![
            vec![],
            vec![],
            vec![target.as_object().unwrap().clone()],
        ]);
        let r = Arc::new(Resolver::new(src.clone(), None).with_poll(Duration::from_secs(30)));
        let r2 = r.clone();
        let lookup =
            tokio::spawn(async move { r2.find("Open button", Duration::from_secs(30)).await });
        turns().await;
        assert_eq!(*src.asked.lock().unwrap(), 1);
        src.push_frame(false); // a heartbeat: the same screen
        turns().await;
        assert_eq!(*src.asked.lock().unwrap(), 1);
        src.push_frame(true);
        turns().await;
        assert_eq!(*src.asked.lock().unwrap(), 2);
        src.push_frame(true);
        let found = tokio::time::timeout(Duration::from_secs(1), lookup)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(found.via, "ax");
        assert_eq!(*src.asked.lock().unwrap(), 3);
    }

    struct Stub {
        space: &'static str,
        reply: &'static str,
        prompt: Mutex<String>,
    }

    impl Planner for Stub {
        fn provider(&self) -> &str {
            "stub"
        }
        fn coordinate_space(&self) -> &str {
            self.space
        }
        fn stream(
            &self,
            call: &ModelCall,
            sink: &mut dyn FnMut(crate::planner::Chunk) -> bool,
        ) -> Result<(), String> {
            *self.prompt.lock().unwrap() = call.messages.last().unwrap().content.clone();
            sink(crate::planner::Chunk::Plain(self.reply.to_string()));
            Ok(())
        }
    }

    #[tokio::test]
    async fn the_grounder_follows_the_model_coordinate_space() {
        let frame = Frame {
            seq: 1,
            t: 0.0,
            width: 1000,
            height: 800,
            display: 0,
            jpeg: vec![],
            label: String::new(),
        };
        let grid = Arc::new(Stub {
            space: "norm1000",
            reply: "click 500 500",
            prompt: Mutex::default(),
        });
        let g = Grounder::new("grid", grid.clone());
        assert_eq!(g.locate("Search", &frame).await, Some((500, 400)));
        assert!(grid.prompt.lock().unwrap().contains("0-1000 grid"));
        let px = Arc::new(Stub {
            space: "pixels",
            reply: "click 500 500",
            prompt: Mutex::default(),
        });
        let g = Grounder::new("px", px.clone());
        assert_eq!(g.locate("Search", &frame).await, Some((500, 500)));
        assert!(px.prompt.lock().unwrap().contains("1000x800"));
        let none = Arc::new(Stub {
            space: "pixels",
            reply: "say \"not found\"",
            prompt: Mutex::default(),
        });
        assert_eq!(
            Grounder::new("n", none).locate("Search", &frame).await,
            None
        );
    }

    #[tokio::test]
    async fn ax_choice_middle_tier_resolves_ambiguous_target_and_tracks_stats() {
        let els: Vec<Map<String, Value>> = [
            json!({"role": "AXButton", "title": "Compose", "x": 100, "y": 40, "w": 80, "h": 24}),
            json!({"role": "AXButton", "title": "Archive", "x": 200, "y": 40, "w": 80, "h": 24}),
        ]
        .into_iter()
        .map(|v| v.as_object().unwrap().clone())
        .collect();
        let src = Scripted::new(vec![els]);
        let decider = Arc::new(crate::decide::Fake {
            choice: Some(crate::decide::ChoiceAnswer {
                choice: "el_0".into(),
                confidence: 0.91,
                scope_probability: Some(0.95),
            }),
            ..crate::decide::Fake::default()
        });
        let r = Resolver::new(src, None).with_decider(decider);
        // "write a new email" does not match "Compose" via literal tokens in match_ax.
        let found = r
            .find("write a new email", Duration::ZERO)
            .await
            .expect("ax_choice should resolve Compose");
        assert_eq!((found.x, found.y), (140, 52));
        assert_eq!(found.via, "ax_choice:fake");
        assert_eq!(r.stats().ax_choice, 1);
        assert_eq!(r.stats_json()["ax_choice"], 1);
    }

    #[tokio::test]
    async fn ax_choice_rejects_other_or_low_confidence_without_false_click() {
        let els: Vec<Map<String, Value>> =
            [json!({"role": "AXButton", "title": "Compose", "x": 100, "y": 40, "w": 80, "h": 24})]
                .into_iter()
                .map(|v| v.as_object().unwrap().clone())
                .collect();
        let src_other = Scripted::new(vec![els.clone()]);
        let d_other = Arc::new(crate::decide::Fake {
            choice: Some(crate::decide::ChoiceAnswer {
                choice: "other".into(),
                confidence: 0.95,
                scope_probability: Some(0.9),
            }),
            ..crate::decide::Fake::default()
        });
        let r_other = Resolver::new(src_other, None).with_decider(d_other);
        assert!(
            r_other
                .find("nonexistent button", Duration::ZERO)
                .await
                .is_none()
        );
        assert_eq!(r_other.stats().ax_choice, 0);
        assert_eq!(r_other.stats().miss, 1);

        let src_low = Scripted::new(vec![els]);
        let d_low = Arc::new(crate::decide::Fake {
            choice: Some(crate::decide::ChoiceAnswer {
                choice: "el_0".into(),
                confidence: 0.40,
                scope_probability: Some(0.9),
            }),
            ..crate::decide::Fake::default()
        });
        let r_low = Resolver::new(src_low, None).with_decider(d_low);
        assert!(
            r_low
                .find("ambiguous target", Duration::ZERO)
                .await
                .is_none()
        );
        assert_eq!(r_low.stats().ax_choice, 0);
    }

    #[tokio::test]
    async fn password_target_matches_secure_text_field() {
        let els: Vec<Map<String, Value>> = [json!({
            "role": "AXSecureTextField",
            "placeholder": "Enter password",
            "x": 100,
            "y": 40,
            "w": 160,
            "h": 24,
        })]
        .into_iter()
        .map(|v| v.as_object().unwrap().clone())
        .collect();
        let r = Resolver::new(Scripted::new(vec![els]), None);
        let found = r
            .find("password field", Duration::ZERO)
            .await
            .expect("should resolve AXSecureTextField");
        assert_eq!((found.x, found.y, found.via.as_str()), (180, 52, "ax"));
    }
}
