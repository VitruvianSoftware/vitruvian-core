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

//! One line on its way to the client: what server/dispatch.py checks right
//! before sending (`WireSink.execute`), and which app a key line reaches.

use super::*;
use crate::open_links::{host, planner_link};
use crate::sends::{SendContext, SendKey};

/// `wait_for_frame_meta`: how long a frame's metadata is waited for.
const META_WAIT: Duration = Duration::from_millis(50);
/// A frame this new still shows what the model saw.
const STILL_FRESH_S: f64 = 1.5;
/// A client refused a line with `secure_field`: the focus is a password
/// field, or the client could not read it (it fails closed).
pub(super) const SECURE_FOCUS_REASON: &str =
    "always asks: credentials: the focused field is a password field, or could not be read";
const WAITING_FOR_FRAME: &str =
    "held: waiting for a fresh frame after the app resumed sending the screen";

/// One line between its command id and the client's answer.
pub(super) struct Going<'a> {
    pub cmd: &'a Command,
    pub frame: &'a Frame,
    pub cmd_id: String,
    pub target: Option<Value>,
    /// The overlay flies to the target while the gate decides.
    pub preview: bool,
    /// This command id went out to the client.
    pub sent: bool,
    /// The ring before the line went out (`changes0`, `seq0`): counted, not
    /// timed, for the no-change check.
    pub ring0: Option<(u64, u64)>,
    /// A `wait` that may end before its time: the client gets `wait 0`.
    pub ends_early: bool,
}

/// What the gate remembered before a line, to put back when it did not run.
pub(super) struct Before {
    pub held: BTreeSet<String>,
    typed: TypedLine,
    typed_in_task: bool,
}

impl Inner {
    /// `frame_hold`: the client holds frames, or `frame` (the newest when
    /// None) is from before a hold cleared. Counted, not timed: a capture can
    /// restart, and several frames can share a tick.
    pub(super) fn frame_hold(&self, frame: Option<u64>) -> bool {
        if self.frames_held.is_some() {
            return true;
        }
        let seq = frame.or_else(|| self.frames.last().map(|f| f.seq));
        self.holds > 0
            && seq
                .and_then(|seq| self.frame_info.get(&seq))
                .is_none_or(|i| i.after_hold != Some(self.holds))
    }

    /// `_frames_held_now`: the client holds frames, or the newest one is
    /// from before a hold or a stop.
    pub(super) fn frames_held_now(&self) -> bool {
        self.frames_held.is_some()
            || self.frames.last().is_some_and(|f| {
                self.fresh_after.is_some_and(|t| f.t <= t) || self.frame_hold(None)
            })
    }

    /// `held_message`.
    pub(super) fn held_message(&self) -> String {
        match &self.frames_held {
            Some((why, _)) => {
                format!("held: the app is not sending the screen ({why}); wait until it does")
            }
            None => WAITING_FOR_FRAME.into(),
        }
    }

    /// `fresh_front`: the front app the client reported after the last line
    /// that moved focus ran. With a target app the client names only that
    /// one, and None means another app is in front.
    fn fresh_front(&self) -> Option<String> {
        let name = self.state.get("frontmost_app")?.as_str()?;
        let after = self
            .state
            .get("ax_focus")
            .and_then(|f| f.get("after_cmd"))
            .and_then(Ordered::as_str);
        let fresh = match after {
            Some(id) => {
                let serial = cmd_serial(Some(id));
                self.focus_moved_serial <= serial && serial <= self.serial
            }
            None => match (self.state_t, self.focus_moved) {
                (Some(t), Some(moved)) => t > moved,
                (t, None) => t.is_some(),
                (None, Some(_)) => false,
            },
        };
        fresh.then(|| name.to_string())
    }
}

/// App text for the planner: one clean line, cut at 80 characters.
fn shown(name: Option<&str>) -> String {
    let name = name.map(|n| Value::String(n.into()));
    freefall_lines::elements::clean_text(name.as_ref())
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect()
}

pub(super) const TASK_COMMIT_ASK: &str = "This task will ";

fn re_i(pattern: &str) -> freefall_pycompat::re::PyRe {
    use freefall_pycompat::pattern::Flags;
    freefall_pycompat::re::PyRe::new(
        pattern,
        Flags {
            ignore_case: true,
            ..Flags::default()
        },
    )
}

fn commit_task_re() -> &'static freefall_pycompat::re::PyRe {
    static R: std::sync::OnceLock<freefall_pycompat::re::PyRe> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        re_i(
            r"\b(send|sends|submit|submits|reply|replies|respond|forward|post|publish|tweet|pay|pays|buy|purchase|order|checkout|check out|book|reserve|donate|subscribe|sign up|register|apply|envoyer|envoie|envoyez|répondre|réponds|transférer|payer|acheter|commander|enviar|envía|envia|responder|reenviar|pagar|comprar|pedir|senden|schick|schicke|absenden|antworte|weiterleiten|bezahlen|kaufen|bestellen)\b",
        )
    })
}

fn names_send_re() -> &'static freefall_pycompat::re::PyRe {
    static R: std::sync::OnceLock<freefall_pycompat::re::PyRe> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        re_i(r"\b(send\w*|sent|envo\w*|envi[aeo]\w*|envía\w*|mand[ae]\w*|schick\w*|absenden|senden|invia\w*)\b")
    })
}

fn pay_task_re() -> &'static freefall_pycompat::re::PyRe {
    static R: std::sync::OnceLock<freefall_pycompat::re::PyRe> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        re_i(
            r"\b(pay|pays|buy|purchase|order|checkout|check out|donate|subscribe|payer|acheter|commander|pagar|comprar|pedir|bezahlen|kaufen|bestellen)\b",
        )
    })
}

fn commit_kinds() -> &'static [(freefall_pycompat::re::PyRe, &'static str)] {
    static K: std::sync::OnceLock<Vec<(freefall_pycompat::re::PyRe, &'static str)>> =
        std::sync::OnceLock::new();
    K.get_or_init(|| {
        vec![
            (
                re_i(r"\b(reply|replies|respond|répondre|réponds|responder|antworte)\b"),
                "send a reply",
            ),
            (
                re_i(r"\b(forward|transférer|reenviar|weiterleiten)\b"),
                "forward a message",
            ),
            (
                re_i(r"\b(submit|submits|register|apply|sign up)\b"),
                "submit a form",
            ),
            (re_i(r"\b(post|publish|tweet)\b"), "post it"),
            (re_i(r"\b(book|reserve)\b"), "make a booking"),
        ]
    })
}

fn task_commit(task: &str, apps: &[Option<&str>]) -> Option<&'static str> {
    if commit_task_re().is_search(task) {
        for (re, kind) in commit_kinds() {
            if re.is_search(task) {
                return Some(kind);
            }
        }
        return names_send_re().is_search(task).then_some("send a message");
    }
    if names_send_re().is_search(task)
        && apps
            .iter()
            .flatten()
            .any(|a| crate::sends::mail_apps_re().is_search(a))
    {
        return Some("send a message");
    }
    None
}

/// `Brain._blind_commit_verdict`.
fn blind_commit_verdict(
    cmd: &Command,
    v: Assessment,
    plan: &Plan,
    apps: &[Option<&str>],
    confirmations: bool,
    st: &mut RunState,
) -> Assessment {
    if v.outcome != "allow"
        || !matches!(cmd.verb.as_str(), "click" | "double")
        || !cmd.args.contains_key("x")
    {
        return v;
    }
    let named = !plan.screen.is_empty();
    let (x, y) = (
        plan::arg_i64(cmd, "x").unwrap_or(0),
        plan::arg_i64(cmd, "y").unwrap_or(0),
    );
    if named && plan::smallest(plan.screen.iter(), x, y).is_some() {
        return v;
    }
    let task = &st.task;
    let pays = pay_task_re().is_search(task);
    if !pays {
        let typed_here = st.gate.typed_in_task
            || !freefall_pycompat::text::strip(&st.sends.typed_since_click).is_empty();
        let commit = if typed_here {
            None
        } else {
            task_commit(task, apps)
        };
        if let Some(commit) = commit
            && !st.commits_allowed.contains(commit)
        {
            if !confirmations {
                return v;
            }
            st.commits_allowed.insert(commit.to_string());
            let reason = format!(
                "{TASK_COMMIT_ASK}{commit}. Allow {} to do it?",
                crate::prompt::AGENT_NAME
            );
            return Assessment {
                outcome: "confirm",
                risk: v.risk,
                reason,
                fast: false,
                force: false,
                confirmed: false,
            };
        }
        let in_app = apps.iter().flatten().any(|a| {
            crate::sends::chat_apps_re().is_search(a) || crate::instant::is_browser(Some(a))
        });
        if !(typed_here && (commit_task_re().is_search(task) || in_app)) {
            return v;
        }
    }
    if !pays && !confirmations {
        return v;
    }
    let reason = if named {
        "no table element at this point: this click may press Send, Submit or Pay"
    } else {
        "no element table: this click may press Send, Submit or Pay"
    };
    Assessment {
        outcome: "confirm",
        risk: v.risk,
        reason: reason.into(),
        fast: false,
        force: pays,
        confirmed: false,
    }
}

/// `Brain._blind_commit_verdict` + `WireGate` (`assess`, `finalize`,
/// `send`, `recheck`) live in this module.
impl Session {
    pub(super) fn before(&self, st: &RunState) -> Before {
        Before {
            held: st.rules.held.clone(),
            typed: self.inner.lock().unwrap().typed.clone(),
            typed_in_task: st.gate.typed_in_task,
        }
    }

    /// `_restore_gate`: a line that did not run leaves the gate as it was.
    pub(super) fn restore(&self, before: &Before, st: &mut RunState) {
        st.rules.held = before.held.clone();
        st.gate.typed_in_task = before.typed_in_task;
        self.inner.lock().unwrap().typed = before.typed.clone();
    }

    /// Nor did a refused Return run the text typed before it.
    pub(super) fn restore_typed(&self, before: &Before) {
        let mut s = self.inner.lock().unwrap();
        if s.typed == Default::default() {
            s.typed = before.typed.clone();
        }
    }

    /// `_start_cmd`: a new command id, and where the line will act, so the
    /// overlay can fly there while the gate decides.
    pub(super) fn start_cmd(&self, going: &mut Going<'_>) {
        going.cmd_id = {
            let mut s = self.inner.lock().unwrap();
            s.serial += 1;
            format!("c_{:012}", s.serial)
        };
        going.sent = false;
        let mut started = Map::new();
        started.insert("cmd_id".into(), json!(going.cmd_id));
        if going.preview {
            started.insert("target".into(), going.target.clone().unwrap_or(Value::Null));
            started.insert("frame_seq".into(), json!(going.frame.seq));
        }
        self.emit("computer.safety.started", Value::Object(started));
    }

    /// It showed where it would act but never went out: the client takes the
    /// overlay back instead of leaving it on that target.
    pub(super) fn withdraw(&self, going: &Going<'_>) {
        if going.preview && !going.sent {
            self.emit(
                "computer.safety.finished",
                json!({ "cmd_id": going.cmd_id, "withdrawn": true }),
            );
        }
    }

    pub(super) fn finished(&self, cmd_id: &str, v: &Assessment) {
        self.emit(
            "computer.safety.finished",
            json!({ "cmd_id": cmd_id, "outcome": v.outcome, "risk": v.risk, "reason": v.reason }),
        );
    }

    /// `gate.assess`, then what asks even with confirmations off: Space or
    /// Return into a password field the client found, and a second send.
    pub(super) fn assess(
        &self,
        going: &Going<'_>,
        context: &str,
        plan: &Plan,
        sends: Option<&SendKey>,
        st: &mut RunState,
    ) -> Assessment {
        let cmd = going.cmd;
        let (mut typed, held, confirmations, ask_every) = {
            let mut s = self.inner.lock().unwrap();
            (
                std::mem::take(&mut s.typed),
                s.held_now(),
                s.confirmations,
                s.ask_every_action,
            )
        };
        let risk = RiskCheck {
            decider: Some(self.decider.clone()),
            context,
            frame: Some(going.frame),
            timeout: RISK_TIMEOUT,
            threshold: RISK_THRESHOLD,
        };
        let mut check = || {
            check_with(
                &mut st.rules,
                &mut typed,
                &mut st.gate,
                cmd,
                &held,
                &risk,
                plan,
                confirmations,
            )
        };
        // A decider over the network can take seconds: off the event loop
        // when the runtime has threads to spare.
        let v = match tokio::runtime::Handle::current().runtime_flavor() {
            tokio::runtime::RuntimeFlavor::MultiThread => tokio::task::block_in_place(check),
            _ => check(),
        };
        self.inner.lock().unwrap().typed = typed;
        let mut v = crate::safety::ask_every_action(v, cmd, ask_every);
        if v.denies() {
            return v;
        }
        let asks = |v: &Assessment, reason: String| Assessment {
            risk: v.risk,
            ..Assessment::ask(reason)
        };
        // `_secure_focus_asks`.
        if st.secure_focus
            && !v.denies()
            && crate::safety::presses_focus(&crate::safety::gate_command(cmd))
            && command_element(cmd).is_none()
        {
            if v.force {
                if !v.reason.starts_with("always asks: credentials") {
                    v = Assessment {
                        outcome: "confirm",
                        reason: format!("{SECURE_FOCUS_REASON}; {}", v.reason),
                        force: true,
                        ..v
                    };
                }
            } else {
                v = asks(&v, SECURE_FOCUS_REASON.into());
            }
        }
        // `_resend_verdict`: what already always asks keeps its reason first,
        // it is the stronger one.
        if let Some(reason) = sends.and_then(|key| st.sends.asks_again(st.turn_no, key)) {
            let reason = if v.force {
                format!("{}; {reason}", v.reason)
            } else {
                reason
            };
            v = asks(&v, reason);
        }
        let (front, target) = {
            let s = self.inner.lock().unwrap();
            (s.frontmost_app(), s.target_app.clone())
        };
        let notes_app = target.as_deref().or(front.as_deref());
        let opened = st.opened.clone();
        let apps = [notes_app, front.as_deref(), opened.as_deref()];
        blind_commit_verdict(cmd, v, plan, &apps, confirmations, st)
    }

    /// A line put back to be asked about: it counts again as typed text and
    /// held keys, or the lines after it would be judged without it. A "no"
    /// takes it back (`finalize`).
    pub(super) fn recheck(&self, cmd: &Command, v: Assessment, st: &mut RunState) -> Assessment {
        let mut s = self.inner.lock().unwrap();
        let (confirmations, held) = (s.confirmations, s.held_now());
        crate::safety::finalize(
            &mut st.rules,
            &mut s.typed,
            &mut st.gate,
            cmd,
            &held,
            v,
            confirmations,
        )
    }

    /// `SafetyGate.finalize`: live, a line the gate would ask about is asked
    /// about, and the user answers in the app. One they decline leaves the
    /// gate as it was.
    pub(super) async fn finalize(
        &self,
        going: &Going<'_>,
        mut v: Assessment,
        before: &Before,
        st: &mut RunState,
    ) -> Assessment {
        self.finished(&going.cmd_id, &v);
        if v.outcome != "confirm" || st.effective_mode() == "dry-run" {
            return v;
        }
        // Until the yes the line has not run: a task stopped while the
        // question is open must not leave the gate thinking it did.
        let ran = self.before(st);
        self.restore(before, st);
        if self
            .ask_user(going.cmd, &v, &going.cmd_id, &before.held)
            .await
        {
            self.restore(&ran, st);
            v.outcome = "allow";
            v.reason += " (confirmed by user)";
            v.confirmed = true;
        } else {
            v.outcome = "block";
            v.reason += " (not confirmed)";
        }
        v
    }

    /// Runs `f` with what tells a message being sent from other input
    /// (`_chat_context`): the apps in play, the task and the held keys.
    fn with_sends<T>(
        &self,
        st: &mut RunState,
        focused_now: &[Element],
        f: impl FnOnce(&mut crate::sends::Sends, &SendContext<'_>) -> T,
    ) -> T {
        let (platform, front, target) = {
            let s = self.inner.lock().unwrap();
            (s.platform, s.frontmost_app(), s.target_app.clone())
        };
        let ctx = SendContext {
            platform,
            notes_app: target.as_deref().or(front.as_deref()),
            front_app: front.as_deref(),
            opened: st.opened.as_deref(),
            task: &st.task,
            held: &st.rules.held,
            focused_now,
        };
        f(&mut st.sends, &ctx)
    }

    /// `_sends` and `_send_key`: what this line sends, and where to.
    pub(super) fn sends(
        &self,
        cmd: &Command,
        focused: &[Element],
        plan: &Plan,
        st: &mut RunState,
    ) -> Option<SendKey> {
        self.with_sends(st, focused, |sends, ctx| {
            sends.sends(ctx, cmd, focused, &plan.targets)
        })
    }

    /// `_note_typed` and `_sent`: what the line typed or sent, for the lines
    /// after it. One that was never answered may have sent.
    pub(super) fn note_sends(
        &self,
        cmd: &Command,
        focused: &[Element],
        key: Option<SendKey>,
        error: Option<&String>,
        st: &mut RunState,
    ) {
        if error.is_none() {
            let now = st.focused(self.client_focus().as_ref());
            self.with_sends(st, &now, |sends, ctx| {
                sends.note_typed(ctx, cmd, focused, key.is_some());
            });
        } else {
            // A failed line may have moved focus: the next Return counts.
            st.sends.in_opener.clear();
        }
        if let Some(key) = key
            && error.is_none_or(|e| e == rules::NO_ACKNOWLEDGEMENT)
        {
            st.sends.note_sent(st.turn_no, key);
        }
    }

    /// `link_front`: the app a one-dot name is judged against, only when the
    /// client's report of it is fresh.
    pub(super) fn link_front(&self, mode: &str) -> Option<String> {
        let s = self.inner.lock().unwrap();
        if mode == "background" {
            return s.target_app.clone();
        }
        let since = s.focus_moved.map(|moved| moved + FOCUS_REPORT_LAG);
        if s.state_t? < since.unwrap_or(s.state_t?) {
            return None;
        }
        let after = s.state.get("ax_focus").and_then(|f| f.get("after_cmd"));
        let after = cmd_serial(after.and_then(Ordered::as_str));
        if after < s.focus_moved_serial || after > s.serial {
            return None;
        }
        s.frontmost_app()
    }

    /// `refuses_link_after_not_found`: Drive, after `open "Name"` found no
    /// app, an `open` of a link stops the task until a line runs. When the
    /// name not found was itself a bare domain, its own site stays open.
    pub(super) fn link_after_not_found(&self, cmd: &Command, st: &RunState) -> bool {
        let effective = st.effective_mode();
        let Some((_, missed)) = st.not_found.as_ref().filter(|_| effective == "drive") else {
            return false;
        };
        if cmd.verb != "open" {
            return false;
        }
        let text = text_arg(cmd);
        let text = freefall_pycompat::text::strip(&text);
        let Some(link) = planner_link(text, self.link_front(effective).as_deref())
            .or_else(|| is_url_scheme(text).then(|| text.to_string()))
        else {
            return false;
        };
        let own_site = planner_link(missed, None)
            .is_some_and(|m| link.starts_with("https://") && host(&m) == host(&link));
        !own_site
    }

    /// `_turn`: the app the first turn plans for is the one key lines go to.
    /// Never left to the first report after the task's own input, which may
    /// already name an app that took focus meanwhile.
    pub(super) fn anchor_keys(&self, st: &mut RunState) {
        if !st.key_anchored {
            st.key_anchored = true;
            let s = self.inner.lock().unwrap();
            st.key_app = s.fresh_front().or_else(|| s.frontmost_app());
        }
    }

    /// `keys_elsewhere`: Drive, a press, type or key hold goes to the app in
    /// front. True (refuse the line) unless a fresh client report names the
    /// app this task types into. Only for clients that report the front app.
    pub(super) async fn keys_elsewhere(&self, cmd: &Command, st: &mut RunState) -> bool {
        st.keys_refused = false; // only this line's refusal counts
        let keys = ["type", "press"].contains(&cmd.verb.as_str())
            || (cmd.verb == "hold" && cmd.args.get("key").and_then(Value::as_str) != Some("mouse"));
        let (reports, target_app) = {
            let s = self.inner.lock().unwrap();
            (s.state.get("frontmost_app").is_some(), s.target_app.clone())
        };
        if !keys || !reports || st.effective_mode() != "drive" || st.platform != Platform::Macos {
            return false;
        }
        let expected = target_app.clone().or_else(|| st.key_app.clone());
        let deadline = Instant::now() + FOCUS_REPORT_LAG;
        loop {
            let front = self.inner.lock().unwrap().fresh_front();
            if let Some(front) = front
                && expected
                    .as_ref()
                    .is_none_or(|e| e.to_lowercase() == front.to_lowercase())
            {
                if target_app.is_none() {
                    st.key_app = Some(front);
                }
                return false;
            }
            if Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let front = shown(self.inner.lock().unwrap().frontmost_app().as_deref());
        let expected = shown(expected.as_deref());
        let line = &cmd.raw;
        st.feedback.push(
            if !expected.is_empty()
                && !front.is_empty()
                && front.to_lowercase() != expected.to_lowercase()
            {
                format!(
                    "{line} did not run: {front} is in front, not {expected}, so its keys would \
                     have gone to {front}. Write open \"{expected}\" to go back first, or open \
                     \"{front}\" if that is the app you need."
                )
            } else {
                format!(
                    "{line} did not run: the app in front is not known yet. Look at the screen, \
                     and open the app you mean before typing."
                )
            },
        );
        st.keys_refused = true;
        true
    }

    /// `_key_app_opened`: after an `open` ran, key lines go to what it
    /// brought up.
    pub(super) fn key_app_opened(&self, cmd: &Command, r: &CommandResult, st: &mut RunState) {
        if st.effective_mode() != "drive" {
            return;
        }
        let kind = r.observed.as_ref().and_then(|o| o.get("open"));
        st.key_app = if let Some(app) = opened_app(r) {
            Some(app)
        } else if kind.and_then(Value::as_str) == Some("app") {
            // A cold launch: the client names the app only once it is in the
            // running list. Expect the name asked for.
            Some(shown(Some(&text_arg(cmd)))).filter(|n| !n.is_empty())
        } else {
            None // a link or a folder: the next fresh report names the app
        };
    }

    /// The point was planned on a picture that no longer shows it (`stale`,
    /// after `wait_for_frame_meta`).
    async fn stale(&self, going: &Going<'_>) -> bool {
        let frame = going.frame;
        if !is_coord_verb(&going.cmd.verb) || going.cmd.verb == "inspect" {
            return false; // the client re-reads an element itself; a zoom posts no input
        }
        let look = || {
            let s = self.inner.lock().unwrap();
            let latest = s.frames.last().cloned()?;
            let info = |f: &Frame| s.frame_info.get(&f.seq).cloned().unwrap_or_default();
            let (ours, theirs) = (info(frame), info(&latest));
            Some((latest, ours, theirs))
        };
        let Some((latest, mut ours, mut theirs)) = look() else {
            return false;
        };
        if latest.seq == frame.seq {
            return false;
        }
        // A partial mapping is never compared with a complete one. Older
        // clients send no metadata for either frame.
        let end = Instant::now() + META_WAIT;
        while ours.meta_received != theirs.meta_received {
            if Instant::now() >= end {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
            match look() {
                Some((newest, a, b)) if newest.seq == latest.seq => (ours, theirs) = (a, b),
                _ => return true,
            }
        }
        // Clients map coordinates using the original frame. Even an identical
        // picture can now cover a different part of the desktop.
        if (frame.width, frame.height) != (latest.width, latest.height)
            || frame.display != latest.display
            || ours.scale != theirs.scale
            || ours.region != theirs.region
        {
            return true;
        }
        if self.now() - frame.t <= STILL_FRESH_S || frame.jpeg == latest.jpeg {
            return false;
        }
        let Some(at) = &going.target else {
            return false;
        };
        let start = |k: &str| at.get(k).and_then(Value::as_i64).unwrap_or(0);
        let (x, y) = (start("x"), start("y"));
        let (u, v) = (
            arg_i64(going.cmd, "x2").unwrap_or(x),
            arg_i64(going.cmd, "y2").unwrap_or(y),
        );
        let area = [x.min(u) - 8, y.min(v) - 8, x.max(u) + 9, y.max(v) + 9];
        !crate::crop::same_pixels(frame, &latest, area)
    }

    /// `WireSink.execute`: the last checks, then the line goes out, and the
    /// client's answer to it.
    pub(super) async fn send(
        &self,
        going: &mut Going<'_>,
        verdict: &Assessment,
        st: &mut RunState,
    ) -> Result<CommandResult, String> {
        let (cmd, frame) = (going.cmd, going.frame);
        going.ring0.get_or_insert_with(|| {
            let s = self.inner.lock().unwrap();
            (s.changes, s.frames.last().map_or(0, |f| f.seq))
        });
        if self.stale(going).await || self.keys_elsewhere(cmd, st).await {
            return Err("stale_target".into());
        }
        let int = |k: &str| arg_i64(cmd, k).unwrap_or(0);
        if cmd.verb == "inspect" {
            // The region flashes on screen while the model looks at it.
            self.emit(
                "ink.draw",
                json!({
                    "shape": "rect",
                    "params": { "x": int("x"), "y": int("y"), "w": int("w"), "h": int("h") },
                    "color": "#4285ff",
                    "ttl_ms": 1200,
                }),
            );
        }
        let effective_mode = st.effective_mode().to_string();
        if st.drive_grant.is_some() && !self.inner.lock().unwrap().consent {
            return Err("mode_unavailable: Drive is no longer allowed".into());
        }
        let mut item = json!({
            "cmd_id": going.cmd_id,
            "line": if going.ends_early { "wait 0" } else { cmd.raw.as_str() },
            "seq": frame.seq,
            "frame_seq": frame.seq,
            "mode": effective_mode,
        });
        if let Some((task_id, _)) = &st.drive_grant {
            item["task_id"] = json!(task_id);
        }
        if cmd.verb == "open"
            && effective_mode == "background"
            && self.inner.lock().unwrap().activate_open
        {
            item["activate"] = json!(true);
        }
        if cmd.verb == "copy" {
            // `copy` carries its picture, cut from the frame the model saw.
            let p = crop_png(frame, int("x"), int("y"), int("w"), int("h"))
                .ok_or("bad_command: nothing to copy in that region")?;
            item["image"] = json!({ "png": p.base64, "width": p.width, "height": p.height });
        }
        if verdict.confirmed {
            // The user said yes to this very line: the client types into a
            // password field only then.
            item["confirmed"] = json!(true);
        }
        if let Some(t) = &going.target {
            item["target"] = t.clone();
        }
        if ref_element(cmd).is_some() {
            // The client resolves #N in this table and re-reads the element
            // before acting.
            item["element"] = json!({ "table": cmd.args["table"], "n": cmd.args["el"] });
            if verdict.fast {
                // No click or keys at its centre if AX focus fails.
                item["ax_only"] = json!(true);
            }
        }
        self.label("Working");
        let (tx, rx) = oneshot::channel();
        {
            let mut s = self.inner.lock().unwrap();
            if cmd.verb != "release" && !st.let_go && s.frame_hold(Some(frame.seq)) {
                // A hold can arrive during the gate or a confirmation. Even
                // after recovery this line belongs to its pre-hold frame.
                return Err(s.held_message());
            }
            s.pending.insert(going.cmd_id.clone(), tx);
            s.sent_serial = cmd_serial(Some(&going.cmd_id));
            if st.let_go && cmd.verb == "move" {
                // Stays set if this wait is cut short (`_moving_back`).
                s.moving_back = Some(going.cmd_id.clone());
            }
        }
        going.sent = true;
        self.emit("computer.commands", json!({ "cmds": [item] }));
        let answer = tokio::time::timeout(ACK_TIMEOUT, rx).await;
        if st.let_go {
            self.inner.lock().unwrap().moving_back = None;
        }
        match answer {
            Ok(Ok(r)) if r.ok => Ok(r),
            Ok(Ok(r)) => Err(r
                .error
                .filter(|e| !e.is_empty())
                .unwrap_or_else(|| "refused by the app".into())),
            _ => {
                self.inner.lock().unwrap().pending.remove(&going.cmd_id);
                Err(rules::NO_ACKNOWLEDGEMENT.into())
            }
        }
    }
}

/// The app the client says an `open` brought up in Drive.
pub(super) fn opened_app(r: &CommandResult) -> Option<String> {
    r.observed
        .as_ref()?
        .get("opened_app")?
        .as_str()
        .filter(|a| freefall_pycompat::text::is_printable(a) && a.chars().count() <= 256)
        .map(String::from)
}
