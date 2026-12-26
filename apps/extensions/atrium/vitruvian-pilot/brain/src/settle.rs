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

//! Act-or-wait settling rules, ported from Freefall's `brain/settle.py` and
//! `capture/ring.py` (`shows_after`). Pure state machine driven by a caller
//! clock: no sleeps, threads, or I/O.

use std::collections::BTreeSet;

use freefall_lines::Command;
use freefall_lines::elements::ElementTable;
use serde_json::Value;

pub const QUIET_S: f64 = 0.3;
pub const OPEN_S: f64 = 0.35;
pub const SETTLE_EXTRA_S: f64 = 1.0;
pub const WAIT_THRESHOLD: f64 = 0.7;
pub const UNSURE: f64 = 0.3;
pub const CARET_PX: f64 = 4.0;
pub const SPINNER_SHARE: f64 = 0.01;
pub const SPINNER_REPEATS: usize = 3;
pub const BUSY_ROLES: &[&str] = &[
    "AXBusyIndicator",
    "AXProgressIndicator",
    "progress bar",
    "progressbar",
    "busy",
];
pub const STOP_POLL_S: f64 = 0.05;
pub const WAIT_LINE_QUIET_S: f64 = 0.6;
pub const QUESTIONS: [&str; 3] = ["loading", "opening", "other_acting"];
pub const EARLY_END_OK: &[&str] = &[
    "el_press",
    "el_type",
    "el_focus",
    "say",
    "answer",
    "el_answer",
    "done",
    "note",
    "task",
    "wait",
];
pub const MAX_EARLY_WAITS: usize = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct SeenFrame {
    pub seq: u64,
    pub t: f64,
    pub captured: Option<f64>,
    pub client_ts: Option<f64>,
    pub width: u32,
    pub height: u32,
    pub changed: bool,
    pub changed_rect: Option<Vec<f64>>,
    pub windows: Option<u32>,
}

/// `ring.shows_after`: whether frame `f` shows the screen after an action
/// posted at session time `t` (and client clock `client_t`, if known).
pub fn shows_after(f: &SeenFrame, t: f64, client_t: Option<f64>) -> bool {
    if let Some(ct) = client_t {
        if let Some(captured) = f.captured.filter(|v| v.is_finite()) {
            return captured > ct;
        }
        if let Some(client_ts) = f.client_ts.filter(|v| v.is_finite())
            && client_ts < ct
        {
            return false;
        }
    }
    f.t > t
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signals {
    pub loading: Option<f64>,
    pub opening: Option<f64>,
    pub other_acting: Option<f64>,
    pub asks: u32,
    pub cost_s: f64,
}

impl Signals {
    pub fn items(&self) -> [(&'static str, Option<f64>); 3] {
        [
            ("loading", self.loading),
            ("opening", self.opening),
            ("other_acting", self.other_acting),
        ]
    }
}

#[derive(Clone, Debug)]
pub struct View<'a> {
    pub since: f64,
    pub now: f64,
    pub frames: &'a [SeenFrame],
    pub table: Option<&'a ElementTable>,
    pub other_acting: bool,
    pub churn: Option<Vec<[f64; 4]>>,
    pub before: Option<SeenFrame>,
    pub deadline: Option<f64>,
    pub client_t: Option<f64>,
}

impl<'a> View<'a> {
    pub fn newest(&self) -> Option<&'a SeenFrame> {
        self.frames.last()
    }

    pub fn after(&self, f: &SeenFrame) -> bool {
        shows_after(f, self.since, self.client_t)
    }

    pub fn churn_areas(&self) -> Vec<[f64; 4]> {
        match &self.churn {
            Some(c) => c.clone(),
            None => churn_areas(self.frames, self.since, self.client_t),
        }
    }

    pub fn frame_before(&self) -> Option<SeenFrame> {
        if let Some(b) = &self.before {
            return Some(b.clone());
        }
        self.frames
            .iter()
            .rev()
            .find(|f| !self.after(f))
            .cloned()
    }
}

fn rect(f: &SeenFrame) -> Option<&[f64]> {
    let r = f.changed_rect.as_deref()?;
    if r.is_empty() || (r.len() == 4 && r.iter().all(|v| v.is_finite())) {
        Some(r)
    } else {
        None
    }
}

fn rect4(f: &SeenFrame) -> Option<[f64; 4]> {
    let r = rect(f)?;
    (r.len() == 4).then(|| [r[0], r[1], r[2], r[3]])
}

fn inside(r: &[f64; 4], area: &[f64; 4], margin: f64) -> bool {
    let [x, y, w, h] = *r;
    let [ax, ay, aw, ah] = *area;
    x >= ax - margin && y >= ay - margin && x + w <= ax + aw + margin && y + h <= ay + ah + margin
}

fn caret(r: &[f64; 4]) -> bool {
    r[2].min(r[3]) <= CARET_PX
}

/// Areas that changed at least twice before `since` at the same place
/// (excluding carets and areas covering half the frame or more).
pub fn churn_areas(frames: &[SeenFrame], since: f64, client_t: Option<f64>) -> Vec<[f64; 4]> {
    let rects: Vec<[f64; 4]> = frames
        .iter()
        .filter(|f| !shows_after(f, since, client_t) && f.changed)
        .filter_map(|f| {
            let r = rect4(f)?;
            (!caret(&r) && r[2] * r[3] < 0.5 * f64::from(f.width) * f64::from(f.height)).then_some(r)
        })
        .collect();
    rects
        .iter()
        .enumerate()
        .filter(|(i, r)| {
            rects[..*i]
                .iter()
                .any(|o| inside(r, o, 8.0) || inside(o, r, 8.0))
        })
        .map(|(_, r)| *r)
        .collect()
}

/// Changed frames after `since` that move the screen (not a caret or churn).
pub fn real_changes(view: &View) -> Vec<SeenFrame> {
    let churn = view.churn_areas();
    let mut out = Vec::new();
    for f in view.frames {
        if !f.changed || !view.after(f) {
            continue;
        }
        if let Some(r) = rect4(f)
            && (caret(&r) || churn.iter().any(|a| inside(&r, a, 8.0)))
        {
            continue;
        }
        out.push(f.clone());
    }
    out
}

/// When the screen counts as still again, or `None` when it already is.
pub fn changing_until(view: &View, quiet_s: f64) -> Option<f64> {
    let changes = real_changes(view);
    let last = changes.last()?;
    let still_at = last.t + quiet_s;
    (still_at > view.now).then_some(still_at)
}

fn small_square(f: &SeenFrame) -> Option<[f64; 4]> {
    let r = rect4(f)?;
    if caret(&r) || r[2] * r[3] > SPINNER_SHARE * f64::from(f.width) * f64::from(f.height) {
        return None;
    }
    let ratio = r[2] / r[3];
    (0.5..=2.0).contains(&ratio).then_some(r)
}

/// The newest change is a small square changing repeatedly in the last second.
pub fn is_spinner(view: &View) -> bool {
    let recent: Vec<&SeenFrame> = view
        .frames
        .iter()
        .filter(|f| f.changed && rect4(f).is_some() && f.t > view.now - 1.0 && view.after(f))
        .collect();
    let Some(last) = recent.last() else {
        return false;
    };
    let Some(r) = small_square(last) else {
        return false;
    };
    let same = recent
        .iter()
        .filter_map(|f| small_square(f))
        .filter(|o| inside(o, &r, 8.0) || inside(&r, o, 8.0))
        .count();
    same >= SPINNER_REPEATS
}

fn overlaps(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// A busy or progress indicator in the accessibility table that moved recently.
pub fn busy_table(view: &View) -> bool {
    let (Some(table), Some(newest)) = (view.table, view.newest()) else {
        return false;
    };
    if table.frame_seq < 0 || (table.frame_seq as u64) < newest.seq {
        return false;
    }
    let moved: Vec<[f64; 4]> = view
        .frames
        .iter()
        .filter(|f| f.changed && f.t > view.now - 1.0 && view.after(f))
        .filter_map(rect4)
        .collect();
    for (_, el) in &table.elements {
        let Some(role) = el.get("role").and_then(Value::as_str) else {
            continue;
        };
        if !BUSY_ROLES.contains(&role) {
            continue;
        }
        let num = |k: &str| el.get(k).and_then(Value::as_f64);
        if let (Some(x), Some(y), Some(w), Some(h)) = (num("x"), num("y"), num("w"), num("h")) {
            let b = [x, y, w, h];
            if moved.iter().any(|r| overlaps(&b, r)) {
                return true;
            }
        }
    }
    false
}

/// The newest frame has a different window count than before the step, within `OPEN_S`.
pub fn window_opened(view: &View) -> bool {
    let (Some(before), Some(newest)) = (view.frame_before(), view.newest()) else {
        return false;
    };
    if !view.after(newest) {
        return false;
    }
    let (Some(w0), Some(w1)) = (before.windows, newest.windows) else {
        return false;
    };
    w0 != w1 && view.now - newest.t < OPEN_S
}

/// `LocalJudge.look`: cheap local signals with no model call.
pub fn local_look(view: &View) -> Signals {
    Signals {
        loading: Some(if busy_table(view) || is_spinner(view) {
            1.0
        } else {
            0.0
        }),
        opening: Some(if window_opened(view) { 1.0 } else { 0.0 }),
        other_acting: Some(if view.other_acting { 1.0 } else { 0.0 }),
        asks: 0,
        cost_s: 0.0,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub act: bool,
    pub reason: String,
    pub wake_at: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct StepPlan {
    pub quiet_s: f64,
    pub threshold: f64,
    pub unsure: f64,
    pub rechecked: BTreeSet<&'static str>,
}

impl Default for StepPlan {
    fn default() -> Self {
        Self {
            quiet_s: QUIET_S,
            threshold: WAIT_THRESHOLD,
            unsure: UNSURE,
            rechecked: BTreeSet::new(),
        }
    }
}

impl StepPlan {
    pub fn still(&self, view: &View) -> Option<f64> {
        changing_until(view, self.quiet_s)
    }

    pub fn decide(&mut self, view: &View, signals: &Signals, recheck_s: f64) -> Decision {
        for (name, p) in signals.items() {
            if let Some(prob) = p
                && prob >= self.threshold
            {
                let mut wake = view.now + recheck_s;
                if name == "opening"
                    && let Some(newest) = view.newest()
                    && newest.t + OPEN_S > view.now
                {
                    wake = wake.min(newest.t + OPEN_S);
                }
                return Decision {
                    act: false,
                    reason: name.to_string(),
                    wake_at: Some(wake),
                };
            }
        }
        for (name, p) in signals.items() {
            if let Some(prob) = p
                && prob >= self.unsure
                && !self.rechecked.contains(name)
            {
                self.rechecked.insert(name);
                return Decision {
                    act: false,
                    reason: format!("unsure:{name}"),
                    wake_at: Some(view.now + recheck_s),
                };
            }
        }
        Decision {
            act: true,
            reason: "settled".to_string(),
            wake_at: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WaitRule {
    pub react_s: f64,
    pub cap_s: f64,
    pub need_reaction: bool,
    pub trust_first: bool,
    pub min_changes: usize,
    pub quiet_s: Option<f64>,
}

/// `settle_rule`: arguments after a turn.
pub fn settle_rule(react_s: f64) -> WaitRule {
    WaitRule {
        react_s,
        cap_s: react_s + SETTLE_EXTRA_S,
        need_reaction: true,
        trust_first: true,
        min_changes: 1,
        quiet_s: None,
    }
}

/// `early_wait_rule`: arguments when the overlapped check says not ready.
pub fn early_wait_rule() -> WaitRule {
    WaitRule {
        react_s: 0.0,
        cap_s: SETTLE_EXTRA_S + QUIET_S,
        need_reaction: false,
        trust_first: false,
        min_changes: 0,
        quiet_s: None,
    }
}

/// `wait_line_rule`: arguments for a planner's `wait MS` line.
pub fn wait_line_rule(cap_s: f64) -> WaitRule {
    let quiet = QUIET_S.max(WAIT_LINE_QUIET_S.min(cap_s / 4.0));
    WaitRule {
        react_s: cap_s,
        cap_s,
        need_reaction: false,
        trust_first: false,
        min_changes: 2,
        quiet_s: Some(quiet),
    }
}

/// A `wait MS` line may end early only when every line after it is known and
/// in `EARLY_END_OK`.
pub fn may_end_early(after: Option<&[Command]>) -> bool {
    let Some(lines) = after else {
        return false;
    };
    !lines.is_empty() && lines.iter().all(|c| EARLY_END_OK.contains(&c.verb.as_str()))
}

/// First of `(page_loading, sheet_opening, agent_acting)` at or above `threshold`.
pub fn wait_reason(answers: &[(&str, Option<f64>)], threshold: f64) -> Option<&'static str> {
    for (name, p) in answers {
        let mapped = match *name {
            "page_loading" => "loading",
            "sheet_opening" => "opening",
            "agent_acting" => "other_acting",
            _ => continue,
        };
        if let Some(prob) = p
            && *prob >= threshold
        {
            return Some(mapped);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepWait {
    pub waited_s: f64,
    pub reason: String,
    pub changed: Option<SeenFrame>,
    pub looks: u32,
    pub asks: u32,
    pub waits: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Reaction { until: f64 },
    WakeAt(f64),
    Look,
    End(StepWait),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Start,
    WaitingReaction,
    CheckReaction,
    Loop,
}

/// Synchronous state machine mirroring `ActOrWait.wait`.
pub struct Stepper {
    since: f64,
    client_t: Option<f64>,
    t0: f64,
    deadline: f64,
    react: f64,
    need_reaction: bool,
    trust_first: bool,
    min_changes: usize,
    churn: Vec<[f64; 4]>,
    before: Option<SeenFrame>,
    plan: StepPlan,
    phase: Phase,
    first: bool,
    changed: Option<SeenFrame>,
    looks: u32,
    asks: u32,
    waits: Vec<String>,
}

impl Stepper {
    pub fn new(
        rule: &WaitRule,
        since: f64,
        client_t: Option<f64>,
        now: f64,
        frames: &[SeenFrame],
    ) -> Self {
        Self::with_config(rule, since, client_t, now, frames, QUIET_S, WAIT_THRESHOLD)
    }

    pub fn with_config(
        rule: &WaitRule,
        since: f64,
        client_t: Option<f64>,
        now: f64,
        frames: &[SeenFrame],
        quiet_s: f64,
        threshold: f64,
    ) -> Self {
        let quiet = rule.quiet_s.unwrap_or(quiet_s);
        let before = frames
            .iter()
            .rev()
            .find(|f| !shows_after(f, since, client_t))
            .cloned();
        let churn = churn_areas(frames, since, client_t);
        Self {
            since,
            client_t,
            t0: now,
            deadline: now + rule.cap_s,
            react: rule.react_s.min(rule.cap_s),
            need_reaction: rule.need_reaction,
            trust_first: rule.trust_first,
            min_changes: rule.min_changes,
            churn,
            before,
            plan: StepPlan {
                quiet_s: quiet,
                threshold,
                unsure: UNSURE,
                rechecked: BTreeSet::new(),
            },
            phase: Phase::Start,
            first: false,
            changed: None,
            looks: 0,
            asks: 0,
            waits: Vec::new(),
        }
    }

    pub fn reacted(&mut self, frame: Option<SeenFrame>) {
        self.changed = frame;
        self.phase = Phase::CheckReaction;
    }

    pub fn view<'a>(
        &self,
        now: f64,
        frames: &'a [SeenFrame],
        table: Option<&'a ElementTable>,
        other_acting: bool,
    ) -> View<'a> {
        View {
            since: self.since,
            now,
            frames,
            table,
            other_acting,
            churn: Some(self.churn.clone()),
            before: self.before.clone(),
            deadline: Some(self.deadline),
            client_t: self.client_t,
        }
    }

    pub fn next(&mut self, now: f64, stopped: bool, frames: &[SeenFrame]) -> Next {
        if self.phase == Phase::Start {
            if self.react > 0.0 {
                self.phase = Phase::WaitingReaction;
                return Next::Reaction {
                    until: self.t0 + self.react,
                };
            }
            self.phase = Phase::CheckReaction;
        }
        if self.phase == Phase::WaitingReaction {
            return Next::Reaction {
                until: self.t0 + self.react,
            };
        }
        if self.phase == Phase::CheckReaction {
            if stopped {
                return Next::End(self.finish(now, "stopped"));
            }
            if self.changed.is_none() && self.need_reaction {
                return Next::End(self.finish(now, "no_change"));
            }
            self.first = self.trust_first && self.changed.is_some();
            self.phase = Phase::Loop;
        }
        if stopped {
            return Next::End(self.finish(now, "stopped"));
        }
        if now >= self.deadline {
            return Next::End(self.finish(now, "cap"));
        }
        let view = self.view(now, frames, None, false);
        let mut changes = real_changes(&view);
        if let Some(ch) = &self.changed
            && !changes.contains(ch)
        {
            changes.push(ch.clone());
        }
        if changes.len() < self.min_changes {
            if self.waits.last().map(String::as_str) != Some("reaction") {
                self.waits.push("reaction".to_string());
            }
            return Next::WakeAt(self.deadline);
        }
        if !self.first
            && let Some(still_at) = self.plan.still(&view)
        {
            if self.waits.last().map(String::as_str) != Some("changing") {
                self.waits.push("changing".to_string());
            }
            return Next::WakeAt(still_at.min(self.deadline));
        }
        Next::Look
    }

    pub fn looked(
        &mut self,
        now: f64,
        view: &View,
        signals: &Signals,
        recheck_s: f64,
    ) -> Next {
        self.looks += 1;
        self.asks += signals.asks;
        let d = self.plan.decide(view, signals, recheck_s);
        if d.act {
            return Next::End(self.finish(now, "settled"));
        }
        self.first = false;
        self.waits.push(d.reason);
        Next::WakeAt(d.wake_at.unwrap_or(self.deadline).min(self.deadline))
    }

    fn finish(&self, now: f64, reason: &str) -> StepWait {
        StepWait {
            waited_s: now - self.t0,
            reason: reason.to_string(),
            changed: self.changed.clone(),
            looks: self.looks,
            asks: self.asks,
            waits: self.waits.clone(),
        }
    }
}
