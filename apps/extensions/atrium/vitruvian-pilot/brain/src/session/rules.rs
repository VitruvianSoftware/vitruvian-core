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

//! loop.py's rules around a turn's lines: what a repeated or refused line
//! means, when a run is stuck, and how long to wait for the screen.

use super::*;
use crate::sends::RETURN_KEYS;
use crate::settle::{self, Next, SeenFrame, Signals, StepWait, Stepper, WaitRule};
use freefall_gate::rules::has_line_break;

/// Turns in a row that change nothing on screen before a run stops as stuck
/// (`STILL_TURNS_LIMIT`).
const STILL_TURNS_LIMIT: u32 = 3;
/// Verbs whose effect shows on screen when they work (`STILL_VERBS`).
const STILL_VERBS: [&str; 5] = ["click", "double", "drag", "scroll", "el_press"];
/// A say with a wait at least this long narrates a wait (`STILL_SAY_WAIT_MS`).
const STILL_SAY_WAIT_MS: f64 = 1000.0;
/// Seconds in which the same address is not opened again (`OPEN_AGAIN_S`).
const OPEN_AGAIN_S: f64 = 30.0;
/// Copies of one line in one reply on a still screen (`SAME_LINE_LIMIT`).
pub(super) const SAME_LINE_LIMIT: u32 = 8;
const SAME_LINE_QUIET_S: f64 = 1.0;
/// `SAME_LINE_VERBS`.
pub(super) const SAME_LINE_VERBS: [&str; 6] =
    ["click", "double", "drag", "scroll", "open", "el_press"];
/// `REJECTED_FEEDBACK`: never "the user interrupted" for the model's own line.
pub(super) const REJECTED_FEEDBACK: &str =
    "Your last line was rejected and did not run; re-check the screen before acting.";
/// `NO_ACKNOWLEDGEMENT`: sent, but the client did not say whether it ran.
pub(super) const NO_ACKNOWLEDGEMENT: &str = "sent_without_acknowledgement";
/// `_release_held_keys`: the reason its lines are allowed.
const RELEASE_AFTER_REFUSAL: &str = "release held key after refused shortcut";

/// Why a line was skipped as a repeat, without asking or sending it.
pub(super) enum Skip {
    /// The last two turns ran these actions. `launch`: it presses the app
    /// search shortcut, so the rest of the reply is skipped with it.
    Repeat { launch: bool },
    /// The address opened this many seconds ago.
    OpenAgain(f64),
    /// The same line again and again in one reply, on a still screen.
    SameLine,
}

/// `open_address`: an `open` address as one key. Scheme and host are case
/// insensitive, and one trailing slash is dropped; the path keeps its case.
pub(super) fn open_address(text: &str) -> String {
    let t = freefall_pycompat::text::strip(text);
    let scheme = t
        .char_indices()
        .take_while(|(i, c)| {
            c.is_ascii_alphabetic()
                || (*i > 0 && (c.is_ascii_digit() || matches!(c, '+' | '.' | '-')))
        })
        .count();
    if scheme == 0 || t.as_bytes().get(scheme) != Some(&b':') {
        return t.to_string();
    }
    let after = &t[scheme + 1..];
    let start = scheme + 1 + if after.starts_with("//") { 2 } else { 0 };
    let host_end = t[start..]
        .find(['/', '?', '#'])
        .map_or(t.len(), |i| start + i);
    let rest = &t[host_end..];
    let rest = if rest == "/" { "" } else { rest };
    format!("{}{rest}", t[..host_end].to_lowercase())
}

impl RunState {
    /// `_opens_app_search`: this line presses the app search shortcut.
    fn opens_app_search(&self, cmd: &Command) -> bool {
        cmd.verb == "press"
            && self.rules.held.is_empty()
            && crate::sends::opens_app_search(self.platform, &keys(cmd))
    }

    /// `_repeats`: record an action line; true when the last two turns ran
    /// these same actions and this turn is starting a third copy.
    fn repeats(&self, cmd: &Command, out: &mut TurnOutcome) -> bool {
        let written = cmd.as_written().to_string();
        out.actions.push(written.clone());
        out.action_verbs.push(cmd.verb.clone());
        if cmd.verb == "type" || cmd.verb == "el_type" {
            let text = text_arg(cmd);
            out.typed = true;
            out.submits = has_line_break(&text) || text.contains(['\t', '\u{19}']);
            out.typed_texts.push(text);
        } else if out.typed
            && cmd.verb == "press"
            && keys(cmd)
                .iter()
                .any(|k| k == "tab" || RETURN_KEYS.contains(&k.as_str()))
        {
            out.submits = true;
        }
        if self.opens_app_search(cmd) {
            out.launches = true;
        }
        if self.repeat_streak < 1 {
            return false;
        }
        let n = out.actions.len();
        self.prev_actions.get(..n) == Some(&out.actions[..])
            || out.repeat_tail.as_deref() == Some(&written)
    }

    /// `_opened_again`: seconds since this address opened, when that was the
    /// last acting line that ran. Dry run opens nothing, so it never skips.
    fn opened_again(&self, cmd: &Command, now: f64) -> Option<f64> {
        let text = text_arg(cmd);
        if self.mode == "dry-run" || !is_url_scheme(freefall_pycompat::text::strip(&text)) {
            return None;
        }
        let (address, at) = self.last_open_url.as_ref()?;
        let ago = now - at;
        (*address == open_address(&text) && (0.0..OPEN_AGAIN_S).contains(&ago)).then_some(ago)
    }

    /// `_same_line_stuck`: one more copy of the line this reply has run
    /// SAME_LINE_LIMIT times in a row while the screen showed no change.
    fn same_line_stuck(
        &self,
        cmd: &Command,
        changes: u64,
        now: f64,
        out: &mut TurnOutcome,
    ) -> bool {
        if self.mode == "dry-run" || self.mode == "guide" || self.turn_no < 1 {
            return false;
        }
        let written = cmd.as_written();
        match &mut out.same_line {
            Some(s) if s.line == written && s.changes == changes => {
                if s.count >= SAME_LINE_LIMIT && now - s.since >= SAME_LINE_QUIET_S {
                    return true;
                }
                s.count += 1;
            }
            other => {
                *other = Some(SameLine {
                    line: written.to_string(),
                    changes,
                    since: now,
                    count: 1,
                });
            }
        }
        false
    }

    /// The guards that skip a line before the gate is asked, in order.
    pub(super) fn skip(
        &self,
        cmd: &Command,
        changes: u64,
        now: f64,
        out: &mut TurnOutcome,
    ) -> Option<Skip> {
        let counts =
            MUTATING.contains(&cmd.verb.as_str()) || draw_lines::is_any_draw_verb(&cmd.verb);
        if !self.let_go && counts && self.repeats(cmd, out) {
            return Some(Skip::Repeat {
                launch: self.opens_app_search(cmd),
            });
        }
        if cmd.verb == "open"
            && let Some(ago) = self.opened_again(cmd, now)
        {
            return Some(Skip::OpenAgain(ago));
        }
        if !self.let_go
            && SAME_LINE_VERBS.contains(&cmd.verb.as_str())
            && self.same_line_stuck(cmd, changes, now, out)
        {
            return Some(Skip::SameLine);
        }
        out.repeat_tail = None;
        None
    }

    /// `_ended_unrefused`: the refusals in a row start over once an earlier
    /// turn ran a line and ended without a refusal after the last one.
    fn ended_unrefused(&mut self) {
        if self
            .ran_turn_no
            .is_some_and(|ran| self.refused_turn_no < ran && ran < self.turn_no)
        {
            self.recoveries = 0;
        }
    }

    /// `_count_refusal`: a refused line; the refusals in a row before it.
    pub(super) fn count_refusal(&mut self) -> u32 {
        if self.turn_no >= 1 {
            self.ended_unrefused();
            self.refused_turn_no = self.turn_no;
        }
        self.recoveries
    }

    /// An acting line ran: the refusals before it start over once its turn
    /// ends unrefused.
    pub(super) fn note_line_ran(&mut self) {
        if self.turn_no >= 1 {
            self.ended_unrefused();
            self.ran_turn_no = Some(self.turn_no);
        } else {
            self.recoveries = 0;
        }
        self.refused_line = None;
        self.not_found = None;
    }

    /// Lines a caller wrote, not a model's turn (`raw`): nothing read the app
    /// when a turn started, so it stays unknown, and each line reads the
    /// newest element table.
    pub(super) fn one_by_one(&mut self) {
        self.direct = true;
        self.plan_app = None;
        self.plan_app_lost = true;
    }

    /// What this replay leaves for the planner (`carry_sends`,
    /// `carry_not_found`), after `completed` of its steps ran.
    pub(super) fn hand_off(&mut self, completed: usize) -> super::Handoff {
        super::Handoff {
            completed,
            carried: super::Carried {
                sends: std::mem::take(&mut self.sends),
                not_found: self.not_found.take(),
                guess: self.guess.take(),
            },
        }
    }

    /// `_repeats_typing`: this turn typed exactly what the last turn that
    /// acted typed, with the same actions around it, and did not leave the
    /// field. No progress, whatever the screen shows (public #1313).
    pub(super) fn repeats_typing(&self, out: &TurnOutcome) -> bool {
        out.typed && !out.submits && out.actions == self.prev_actions
    }
}

/// What one turn left behind, for the guards after it.
pub(super) struct After {
    /// The screen changed during the turn (counted, not timed).
    pub moved: bool,
    /// The client's element table changed since the turn started.
    pub table_moved: bool,
}

/// `_after_repeat`: the repeat guards, then the no-progress guard. The run's
/// end when it is stuck.
pub(super) fn after_repeat(
    st: &mut RunState,
    out: &TurnOutcome,
    after: &After,
) -> Option<RunResult> {
    if let Some(stuck) = repeat_check(st, out, after.moved) {
        st.prev_turn_lines = Some(out.lines.clone());
        return Some(stuck);
    }
    still_check(st, out, after)
}

/// `_repeat_check`: update the repeat streak, warn on the first repeat, and
/// end a run whose turn only tried to repeat itself.
fn repeat_check(st: &mut RunState, out: &TurnOutcome, moved: bool) -> Option<RunResult> {
    let acts = &out.actions;
    st.retyped = false;
    if acts.is_empty() {
        // A refused line is never an action, so a planner that keeps writing
        // one (`press cmd+space` in Background) used every turn and ended as
        // max_turns with nothing sent (public #1226): three such turns stop.
        if st.refused_turn && st.mode != "guide" {
            st.refused_streak += 1;
            if st.refused_streak >= REFUSED_TURNS_LIMIT {
                let mut r = RunResult::new("stuck");
                r.error = format!(
                    "{REFUSED_STUCK} in {} turns in a row, so nothing ran",
                    st.refused_streak
                );
                return Some(r);
            }
        }
        return None; // a turn without actions neither repeats nor resets
    }
    st.refused_streak = 0;
    if out.open_again_skips == acts.len() {
        // The page is open, so this is no failed batch: no repeat warning.
        // Twice in a row, the model is not moving on.
        st.open_again_streak += 1;
        if st.open_again_streak >= 2 {
            let mut r = RunResult::new("stuck");
            r.error = clip(&format!(
                "the page was already open, and opening it again was skipped in 2 turns in a row: {}",
                acts.join("; ")
            ));
            r.stuck_reason = "the page was already open, and the model kept asking to open it \
                              again instead of finishing."
                .into();
            return Some(r);
        }
        return None;
    }
    st.open_again_streak = 0;
    // A changed screen does not excuse the same batch when the model said
    // done for it in both turns, when it only draws (a drawing is its own
    // change), when it types the same text again, or when it launches an app
    // from the app search (one more window every time, public #2997).
    let done = out.done.is_some();
    let drawn_only = acts.iter().all(|a| {
        let verb = a.split(' ').next().unwrap_or("");
        draw_lines::is_draw_verb(verb) || draw_lines::DRAW_ALIASES.iter().any(|(k, _)| *k == verb)
    });
    st.retyped = st.repeats_typing(out);
    let counted = *acts == st.prev_actions
        && (!moved || (st.prev_done && done) || drawn_only || st.retyped || out.launches);
    if counted {
        st.repeat_streak += 1;
    } else if !out.blocked.is_empty()
        && out.typed
        && !out.submits
        && out.typed_texts == st.prev_typed_texts
    {
        // The guard cut this turn short as a third copy, and the model
        // reworded a line around the skip but typed the same text again:
        // still the same attempt, so the streak stays (public #95).
        st.repeat_reworded = true;
    } else {
        st.repeat_streak = 0;
        st.repeat_reworded = false;
    }
    st.prev_actions = acts.clone();
    st.prev_typed_texts = out.typed_texts.clone();
    st.prev_done = done;
    if out.blocked.len() == acts.len() {
        let mut r = RunResult::new("stuck");
        r.error = clip(&format!(
            "skipped a third attempt at the same actions: {}",
            out.blocked.join("; ")
        ));
        if out.typed {
            r.stuck_reason = if st.repeat_reworded {
                // Copies ran in the reworded turns too: no count to give.
                "the same text was typed again in several turns, one of them reworded, without \
                 finishing the task, so it was not typed once more (the field may now hold it more \
                 than once). Check the field."
            } else {
                "the same text was typed in 2 turns in a row without finishing the task, so it was \
                 not typed a third time (the field may now hold it twice). Check the field."
            }
            .into();
        }
        return Some(r);
    }
    if counted && st.repeat_streak == 1 {
        st.feedback.push(format!(
            "You wrote exactly the same actions as last turn: {}. They did not finish the task. Do something \
             different, or say what is blocking you. The same actions again will be skipped.",
            acts.join("; ")
        ));
    }
    None
}

/// `_still_check`: the no-progress guard. Guide acts on nothing, and dry
/// run's actions change nothing by design, so there only the same say again
/// counts.
fn still_check(st: &mut RunState, out: &TurnOutcome, after: &After) -> Option<RunResult> {
    let prev = st.prev_turn_lines.replace(out.lines.clone());
    if st.mode == "guide" {
        return None;
    }
    if after.moved || after.table_moved {
        st.still_streak = 0;
        return None;
    }
    let mut verbs = out
        .action_verbs
        .iter()
        .filter(|v| !draw_lines::is_any_draw_verb(v))
        .peekable();
    let acted = verbs.peek().is_some();
    if acted && st.mode == "dry-run" {
        return None; // its actions post nothing: neither counts nor resets
    }
    if verbs.any(|v| !STILL_VERBS.contains(&v.as_str())) {
        // A key, typing or an open can land in an app behind the window in
        // front (Background) and show nowhere: maybe progress.
        st.still_streak = 0;
        return None;
    }
    let said_again = out.actions.is_empty()
        && out.verbs.contains("say")
        && prev.as_ref() == Some(&out.lines)
        && out.wait_ms < STILL_SAY_WAIT_MS;
    if !(acted || said_again) {
        return None; // a wait, a look, a drawing or a new question
    }
    st.still_streak += 1;
    if st.still_streak >= STILL_TURNS_LIMIT {
        let what = if out.actions.is_empty() {
            "the same say line again".to_string()
        } else {
            out.actions.join("; ")
        };
        let mut r = RunResult::new("stuck");
        r.error = clip(&format!(
            "{} turns in a row changed nothing on screen: {what}",
            st.still_streak
        ));
        r.stuck_reason = format!(
            "the last {} turns changed nothing on screen, so the task stopped instead of trying \
             more of the same. Check the screen, then ask again in other words.",
            st.still_streak
        );
        if let Some(claim) = &out.done {
            // The model said done and it was refused: keep its claim, marked
            // unverified.
            r.summary = claim.clone();
            r.stuck_reason = format!("{} Not verified: {}", r.stuck_reason, redacted_claim(claim))
                .chars()
                .take(280)
                .collect();
        }
        return Some(r);
    }
    if st.still_streak == STILL_TURNS_LIMIT - 1 {
        st.feedback.push(format!(
            "Your last {} turns changed nothing on screen. Do something that changes the screen, \
             write done if the task is already finished, or say what is blocking you. One more turn \
             that changes nothing ends the task as stuck.",
            st.still_streak
        ));
    }
    None
}

fn clip(text: &str) -> String {
    text.chars().take(300).collect()
}

/// Who judges whether the screen is ready (`WaitJudge`).
pub(super) enum Judge {
    /// `LocalJudge`: the frames and the element table alone.
    Local,
    /// `DecisionJudge`: three questions about the newest frame, one request
    /// per frame. Holds the last frame asked about and its answers.
    Decision(Option<(u64, [Option<f64>; 3])>),
}

impl Session {
    /// The ring's frames as the act-or-wait rules read them.
    fn seen_frames(&self) -> Vec<SeenFrame> {
        let s = self.inner.lock().unwrap();
        s.frames
            .iter()
            .map(|f| {
                let info = s.frame_info.get(&f.seq).cloned().unwrap_or_default();
                SeenFrame {
                    seq: f.seq,
                    t: f.t,
                    captured: info.captured,
                    client_ts: Some(info.client_ts),
                    width: f.width,
                    height: f.height,
                    changed: info.changed,
                    changed_rect: info
                        .changed_rect
                        .map(|r| r.into_iter().map(|n| n as f64).collect()),
                    windows: info.windows,
                }
            })
            .collect()
    }

    /// `ActOrWait.wait`: hold the next step while the screen is not ready,
    /// within `rule`'s limits. A stop aborts the whole task, this included.
    pub(super) async fn act_or_wait(
        &self,
        since: f64,
        client_t: Option<f64>,
        rule: &WaitRule,
        mut judge: Judge,
    ) -> StepWait {
        let mut step = Stepper::new(rule, since, client_t, self.now(), &self.seen_frames());
        loop {
            let frames = self.seen_frames();
            let now = self.now();
            let mut next = step.next(now, false, &frames);
            if next == Next::Look {
                let table = frames.last().and_then(|f| {
                    let s = self.inner.lock().unwrap();
                    s.elements
                        .for_frame(i64::from(f.width), i64::from(f.height))
                        .cloned()
                });
                let view = step.view(now, &frames, table.as_ref(), false);
                let signals = match &mut judge {
                    Judge::Local => settle::local_look(&view),
                    Judge::Decision(asked) => {
                        let left = view.deadline.map_or(f64::MAX, |d| d - now);
                        self.judge_screen(frames.last().map(|f| f.seq), asked, left)
                            .await
                    }
                };
                next = step.looked(self.now(), &view, &signals, settle::QUIET_S);
            }
            match next {
                Next::End(wait) => return wait,
                Next::Reaction { until } => {
                    let left = Duration::from_secs_f64((until - self.now()).max(0.0));
                    let hit = self.wait_change_after(since, left, client_t).await;
                    let seen = hit
                        .and_then(|(_, seq)| self.seen_frames().into_iter().find(|f| f.seq == seq));
                    step.reacted(seen);
                }
                Next::WakeAt(at) => self.next_frame_or(frames.last().map(|f| f.seq), at).await,
                Next::Look => {}
            }
        }
    }

    /// `DecisionJudge.look`. A failed request is never a "no": the step
    /// waits for the next frame, and this one is not asked about again.
    async fn judge_screen(
        &self,
        newest: Option<u64>,
        asked: &mut Option<(u64, [Option<f64>; 3])>,
        left: f64,
    ) -> Signals {
        let Some(seq) = newest else {
            return Signals::default();
        };
        let signals = |a: [Option<f64>; 3], asks| Signals {
            loading: a[0],
            opening: a[1],
            other_acting: a[2],
            asks,
            ..Signals::default()
        };
        if let Some((s, a)) = asked
            && *s == seq
        {
            return signals(*a, 0);
        }
        const QUESTIONS: [crate::decide::Question; 3] = [
            crate::decide::PAGE_LOADING,
            crate::decide::SHEET_OPENING,
            crate::decide::AGENT_ACTING,
        ];
        let budget = Duration::from_secs_f64(left.clamp(0.01, 60.0));
        let got = tokio::time::timeout(budget, self.ask_about_screen(&QUESTIONS, ""))
            .await
            .ok()
            .flatten();
        let answers = match got {
            Some((a, _)) => [a[0], a[1], a[2]],
            None => [Some(1.0), None, None],
        };
        *asked = Some((seq, answers));
        signals(answers, 1)
    }

    /// `_next_frame_or`: until a frame newer than `seq`, or `at`. Always
    /// yields once, so a look due at once never spins.
    async fn next_frame_or(&self, seq: Option<u64>, at: f64) {
        tokio::task::yield_now().await;
        let end = tokio::time::Instant::now() + Duration::from_secs_f64((at - self.now()).max(0.0));
        loop {
            let arrived = self.frame_arrived.notified();
            tokio::pin!(arrived);
            arrived.as_mut().enable();
            let newest = self.inner.lock().unwrap().frames.last().map(|f| f.seq);
            if newest > seq {
                return;
            }
            if tokio::time::timeout_at(end, arrived).await.is_err() {
                return;
            }
        }
    }

    /// `_wait_line`, once the client answered `wait 0`: the planner's own
    /// wait, at most `ms`, ended early only when the screen changed twice
    /// since the step's last action and then stayed still.
    pub(super) async fn wait_line(&self, ms: f64, st: &RunState) {
        let now = self.now();
        let last = st.last_dispatch.filter(|(t, _)| *t >= st.step_start_t);
        let (since, client_t) = last.unwrap_or((now, None));
        let rule = settle::wait_line_rule(ms / 1000.0);
        self.act_or_wait(since, client_t, &rule, Judge::Local).await;
    }

    /// `_release_held_keys`: after the first refused line of a turn, let go
    /// of the keys the agent holds, so a split `hold cmd` + refused
    /// `press space` never leaves a modifier down. A held mouse button is
    /// left alone: letting go blindly could click what is under the pointer.
    pub(super) async fn release_held_keys(&self, st: &mut RunState, frame: &Frame) {
        let held: Vec<String> = st
            .rules
            .held
            .iter()
            .filter(|k| *k != "mouse")
            .cloned()
            .collect();
        let was = (st.let_go, st.let_go_reason);
        for key in held {
            let line = format!("release {key}");
            let Some(Parsed::Command(cmd)) =
                freefall_lines::commands::parse_line(&line, None, None, 0, None, false)
            else {
                continue;
            };
            (st.let_go, st.let_go_reason) = (true, RELEASE_AFTER_REFUSAL);
            let now = self.now();
            let times = LineTimes {
                request_t: now,
                headers_t: now,
                line_start_t: now,
                line_done_t: now,
            };
            let mut out = TurnOutcome::default();
            Box::pin(self.run_lines(
                std::slice::from_ref(&cmd),
                frame,
                None,
                false,
                "",
                times,
                st,
                &mut out,
            ))
            .await;
        }
        (st.let_go, st.let_go_reason) = was;
    }

    /// `held_back`: a line that did not run because the client holds its
    /// pictures: the brain kept it, or the client refused it meanwhile.
    pub(super) fn held_back(&self, error: &str, frame: Option<&Frame>) -> bool {
        error.starts_with("held:")
            || (["stale_target", "off_target_window"].contains(&error)
                && self.inner.lock().unwrap().frame_hold(frame.map(|f| f.seq)))
    }

    /// `posted_nothing`: a refusal after which the app has surely done
    /// nothing with the line.
    pub(super) fn posted_nothing(&self, error: &str, mode: &str) -> bool {
        self.held_back(error, None) || crate::modes::recoverable(error, mode).is_some()
    }

    /// Whether a frame newer than `seq` came within five seconds.
    pub(super) async fn newer_frame(&self, seq: u64) -> bool {
        self.next_frame_or(Some(seq), self.now() + 5.0).await;
        self.inner
            .lock()
            .unwrap()
            .frames
            .last()
            .is_some_and(|f| f.seq > seq)
    }
}

#[cfg(test)]
mod tests {
    use super::open_address;

    #[test]
    fn one_page_has_one_address() {
        for (a, b) in [
            ("https://www.youtube.com", "https://WWW.YouTube.com/"),
            (" HTTPS://a.dev/x ", "https://a.dev/x"),
            ("mailto:A@B.c", "MAILTO:a@b.C"),
        ] {
            assert_eq!(open_address(a), open_address(b));
        }
        assert_ne!(
            open_address("https://a.dev/X"),
            open_address("https://a.dev/x")
        );
        assert_ne!(
            open_address("https://a.dev/?q"),
            open_address("https://a.dev/")
        );
        assert_eq!(open_address("Notes"), "Notes");
        assert_eq!(open_address("9p:x"), "9p:x");
    }
}
