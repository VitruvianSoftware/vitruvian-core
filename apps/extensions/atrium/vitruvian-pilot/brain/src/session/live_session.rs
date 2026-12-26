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

//! Live mode in the session (Freefall's `server/session.py` `live_start`,
//! `live_stop`, `live_act`, `live_turn`, `ax_query`, `emit_media`).
//!
//! `live.start` picks the model: the one the app that started the brain
//! names, else the brain's own (`--live`); without either Live is off and
//! the client gets a `live.state` saying so. A client other than the app
//! gets only what the brain's settings allow. The chosen model's company
//! may stand in when it cannot connect (a model out of quota), never
//! another company. Every line the model acts with goes through the same
//! parser, safety gate, mode and Drive consent as a typed task, holding the
//! session's one acting turn.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

use super::{DRY_RUN_ONLY, Inner, Refused, Session, scripted};
use crate::egress;
use crate::frame::Frame;
use crate::live::agent::{Host, LiveAgent, Turn};
use crate::live::resolve::{AxSource, Grounder, Resolver};
use crate::live::{BackendOptions, BoxFuture, LiveSettings, fallbacks, make_backend, split_spec};
use crate::prompt::Platform;
use crate::providers::redact;

/// The media kind of the agent's voice (brain to client).
pub const KIND_VOICE: u8 = 3;
/// The media kind of the client's microphone.
pub const KIND_AUDIO: u8 = 2;
/// What `live.state` says when nothing turns Live on.
pub const LIVE_OFF: &str = "Live mode is off: no Live provider is set (start the brain with \
--live <provider>, or set FREEFALL_LIVE)";
/// Live vendor -> (company, Keychain account) for "Live needs a ... key".
pub const LIVE_KEYS: &[(&str, (&str, &str))] = &[
    ("gemini-live", ("Gemini", "GEMINI_API_KEY")),
    ("openai-realtime", ("OpenAI", "OPENAI_API_KEY")),
    ("realtime", ("OpenAI", "OPENAI_API_KEY")),
    ("openai", ("OpenAI", "OPENAI_API_KEY")),
];

/// One line for the app when Live does not start. A missing key says which
/// key and where to add it; anything else keeps the error, scrubbed.
pub fn live_start_reason(err: &str, spec: &str, secrets: &[String]) -> String {
    let vendor = if spec.contains(':') {
        split_spec(spec).0
    } else {
        spec.trim().to_lowercase()
    };
    if let Some((_, (company, account))) = LIVE_KEYS.iter().find(|(v, _)| *v == vendor)
        && err.starts_with("no ")
        && err.contains("API key")
    {
        return format!(
            "Live needs a {company} API key: add one in Settings > Models ({account}), then turn Live on again"
        );
    }
    redact::error_line(err, secrets, 300)
}

/// How long `ax.query` waits for the client (`request(..., 2.0)`).
const AX_TIMEOUT: Duration = Duration::from_secs(2);

/// The session's live state.
#[derive(Default)]
pub(super) struct Slot {
    pub(super) agent: Option<Arc<LiveAgent>>,
    /// A start is connecting.
    starting: bool,
    start_task: Option<AbortHandle>,
    /// Start attempts so far: a late end of an older Live is reported only
    /// when no newer attempt came since (public #1374).
    starts: u64,
    /// A stop came while a start was connecting.
    stop_requested: bool,
}

/// Aborts a spawned task when dropped: a cancelled tool's batch stops with it.
struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Lets go of the acting turn when a Live batch ends (finished or
/// stopped), and shows Listening again, unless a Stop took the turn first.
struct TurnGuard {
    session: Weak<Session>,
    serial: u64,
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        let Some(s) = self.session.upgrade() else {
            return;
        };
        let mine = {
            let mut i = s.inner.lock().unwrap();
            let mine = i.live_turn == Some(self.serial);
            if mine {
                i.live_turn = None;
            }
            mine
        };
        if mine {
            s.label("Listening");
        }
    }
}

impl Session {
    /// What Live may use in this session (the brain's settings).
    pub fn set_live(&self, settings: LiveSettings) {
        *self.live_settings.lock().unwrap() = settings;
    }

    /// Where binary media to the client goes (the agent's voice). None:
    /// nowhere.
    pub fn set_media_out(&self, out: Option<tokio::sync::mpsc::UnboundedSender<Vec<u8>>>) {
        *self.media_out.lock().unwrap() = out;
    }

    /// The live agent, while Live is on.
    pub fn live_agent(&self) -> Option<Arc<LiveAgent>> {
        self.live.lock().unwrap().agent.clone()
    }

    /// `emit_media`: a binary frame to the client, with the media header.
    pub(super) fn emit_media(&self, kind: u8, payload: &[u8]) {
        if payload.is_empty() {
            return;
        }
        let Some(out) = self.media_out.lock().unwrap().clone() else {
            return;
        };
        let seq = self
            .media_seq
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let mut msg = Vec::with_capacity(crate::frame::HEADER_LEN + payload.len());
        msg.push(kind);
        msg.extend(self.now().to_be_bytes());
        msg.extend(seq.to_be_bytes());
        msg.extend_from_slice(payload);
        let _ = out.send(msg);
    }

    /// The client's microphone, while Live is on. False: not taken (no Live).
    pub(super) fn live_audio(&self, payload: &[u8]) -> Result<bool, String> {
        let Some(agent) = self.live_agent() else {
            return Ok(false);
        };
        if !payload.len().is_multiple_of(2) {
            return Err("invalid PCM16".into());
        }
        let was_overrun = agent.audio_overrun();
        agent.feed_audio(payload.to_vec());
        if agent.audio_overrun() && !was_overrun {
            self.emit(
                "error",
                json!({"code": "audio", "message": "Live lost audio. Check before retrying."}),
            );
        }
        Ok(true)
    }

    /// `live.start`, connecting off the receive loop.
    pub(super) fn begin_live_start(self: &Arc<Self>, provider: Option<String>, speak: bool) {
        {
            let mut slot = self.live.lock().unwrap();
            if slot.agent.is_some() || slot.starting {
                return;
            }
            // Before any await or refusal: this attempt reports for itself.
            slot.starts += 1;
            slot.starting = true;
            slot.stop_requested = false;
        }
        let me = Arc::clone(self);
        let task = tokio::spawn(async move { me.live_start(provider, speak).await });
        let mut slot = self.live.lock().unwrap();
        if slot.starting {
            slot.start_task = Some(task.abort_handle());
        }
    }

    async fn live_start(self: Arc<Self>, provider: Option<String>, speak: bool) {
        let agent = self.live_connect(provider, speak).await;
        let stop_now = {
            let mut slot = self.live.lock().unwrap();
            slot.starting = false;
            slot.start_task = None;
            slot.agent.clone_from(&agent);
            slot.stop_requested
        };
        let Some(agent) = agent else { return };
        let backend = agent.backend();
        eprintln!("pilot-brain: Live on ({})", backend.name());
        self.emit(
            "live.state",
            json!({"on": true, "provider": backend.name(), "fps": backend.max_fps(), "audio_rate": 24000}),
        );
        // Listening tells clients to drop pending commands and release held input.
        let busy = self.inner.lock().unwrap().idle().is_err();
        if !busy {
            self.label("Listening");
        }
        if stop_now {
            self.live_stop(Some(&agent), true, false, None).await;
        }
    }

    /// Refuses `live.start`, saying why in `live.state` (and the log).
    fn refuse_live(&self, provider: Option<&str>, error: &str) {
        eprintln!("pilot-brain: refused live.start: {error}");
        let mut data = json!({"on": false, "error": error});
        if let Some(p) = provider {
            data["provider"] = json!(p);
        }
        self.emit("live.state", data);
    }

    /// The model this `live.start` may use, connected; None after a
    /// refusal the client was told about.
    async fn live_connect(&self, provider: Option<String>, speak: bool) -> Option<Arc<LiveAgent>> {
        let settings = self.live_settings.lock().unwrap().clone();
        let secrets = redact::configured_secrets(
            settings.env.0.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        );
        let clean = |t: &str| redact::error_line(t, &secrets, 300);
        let (owner, stt) = {
            let s = self.inner.lock().unwrap();
            (s.owner, s.stt.clone())
        };
        let provider = provider.filter(|p| !p.trim().is_empty());
        let choices = egress::Choices {
            live_provider: settings.provider.clone().unwrap_or_default(),
            env: settings.env.clone(),
            ..egress::Choices::default()
        };
        // The app that started the brain sends the user's Live choice; any
        // other client picks only what the brain's settings allow.
        let spec = match (&provider, owner, &settings.provider) {
            (Some(p), true, _) => p.trim().to_string(),
            (Some(p), false, Some(_)) => {
                match egress::check(egress::Kind::LiveProvider, Some(p), &choices) {
                    Ok(spec) => spec,
                    Err(e) => {
                        let shown: String = p.chars().take(256).collect();
                        self.refuse_live(Some(&clean(&shown)), &e);
                        return None;
                    }
                }
            }
            (_, _, Some(own)) if provider.is_none() => own.clone(),
            _ => {
                let shown: Option<String> = provider
                    .as_ref()
                    .map(|p| clean(&p.chars().take(256).collect::<String>()));
                self.refuse_live(shown.as_deref(), LIVE_OFF);
                return None;
            }
        };
        if split_spec(&stt).0 == "whisper-local" && split_spec(&spec).0 != "fake" {
            // Live streams the microphone to its model; "voice stays on
            // this Mac" rules that out.
            self.refuse_live(
                Some(&clean(&spec)),
                "Voice stays on this Mac is on: Live mode would stream your voice to its model",
            );
            return None;
        }
        // The chosen model first, then the same company's fallbacks. A
        // client other than the app gets a fallback only when the brain's
        // settings allow it too.
        let mut candidates = vec![spec.clone()];
        for alt in fallbacks(&spec) {
            if owner || egress::check(egress::Kind::LiveProvider, Some(&alt), &choices).is_ok() {
                candidates.push(alt);
            }
        }
        let options = BackendOptions {
            silence_ms: settings.silence_ms,
            speak,
        };
        let mut first_reason = String::new();
        for (n, candidate) in candidates.iter().enumerate() {
            let attempt = match make_backend(candidate, &settings.env, options) {
                Err(e) => Err(e),
                Ok(backend) => {
                    let agent = self.make_agent(Arc::clone(&backend), speak, &settings);
                    match agent.start().await {
                        Ok(()) => Ok(agent),
                        Err(e) => {
                            // The original startup error is what is said.
                            backend.close().await;
                            Err(e)
                        }
                    }
                }
            };
            match attempt {
                Ok(agent) => {
                    if n > 0 {
                        eprintln!(
                            "pilot-brain: Live: {} did not connect; using {} (same company)",
                            clean(&spec),
                            agent.backend().name()
                        );
                    }
                    return Some(agent);
                }
                Err(e) => {
                    let reason = live_start_reason(&e, candidate, &secrets);
                    eprintln!(
                        "pilot-brain: Live startup failed ({}): {reason}",
                        clean(candidate)
                    );
                    if first_reason.is_empty() {
                        first_reason = reason;
                    }
                }
            }
        }
        self.emit(
            "live.state",
            json!({"on": false, "provider": clean(&spec), "error": first_reason}),
        );
        None
    }

    fn make_agent(
        &self,
        backend: Arc<dyn crate::live::Backend>,
        speak: bool,
        settings: &LiveSettings,
    ) -> Arc<LiveAgent> {
        let host: Weak<dyn Host> = self.me.clone();
        let source: Arc<dyn AxSource> = Arc::new(SessionAx {
            session: self.me.clone(),
        });
        let grounder = settings.grounder.as_ref().and_then(|spec| {
            match crate::providers::Model::from_spec(spec, &settings.env) {
                Ok(m) => Some(Grounder::new(spec, Arc::new(m))),
                Err(e) => {
                    eprintln!("pilot-brain: no Live grounder: {e}");
                    None
                }
            }
        });
        let windows = self.inner.lock().unwrap().platform == Platform::Windows;
        LiveAgent::new(
            host,
            backend,
            Resolver::new(source, grounder).with_decider(Arc::clone(&self.decider)),
            Some(Arc::clone(&self.decider)),
            speak,
            windows,
        )
    }

    /// `live.stop` (and Esc twice), off the receive loop.
    pub(super) fn begin_live_stop(self: &Arc<Self>) {
        {
            let mut slot = self.live.lock().unwrap();
            if slot.agent.is_none() {
                // Nothing on: a stop during a start ends it once connected.
                if slot.starting {
                    slot.stop_requested = true;
                }
                return;
            }
        }
        let me = Arc::clone(self);
        tokio::spawn(async move { me.live_stop(None, true, false, None).await });
    }

    /// `live_stop`: Live ends; `expected` (when given) is the agent meant,
    /// so a late end of an older one never stops its replacement.
    pub async fn live_stop(
        &self,
        expected: Option<&Arc<LiveAgent>>,
        notify: bool,
        disconnected: bool,
        reason: Option<&str>,
    ) {
        let (agent, starts) = {
            let mut slot = self.live.lock().unwrap();
            let current = slot
                .agent
                .as_ref()
                .is_some_and(|a| expected.is_none_or(|e| Arc::ptr_eq(a, e)));
            if slot.starting && expected.is_none() {
                slot.stop_requested = true;
            }
            (if current { slot.agent.take() } else { None }, slot.starts)
        };
        let Some(agent) = agent else { return };
        agent.close().await;
        let secrets = {
            let settings = self.live_settings.lock().unwrap();
            redact::configured_secrets(settings.env.0.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        };
        eprintln!(
            "pilot-brain: Live off: {}",
            redact::redact(&agent.summary().to_string(), &secrets)
        );
        let report = {
            let slot = self.live.lock().unwrap();
            // A replacement may have started (and even ended) meanwhile:
            // then this old end is not news.
            notify && slot.agent.is_none() && slot.starts == starts
        };
        if report {
            let mut data = json!({"on": false, "provider": agent.backend().name()});
            let why = reason.filter(|r| !r.is_empty()).or(if disconnected {
                Some("live session closed")
            } else {
                None
            });
            if let Some(why) = why {
                data["error"] = json!(why);
            }
            self.emit("live.state", data);
        }
    }

    /// Stop cancels Live's running tools too (not the `task stop` call
    /// doing the stopping).
    pub(super) fn live_cancel_tools(&self) {
        if let Some(agent) = self.live_agent() {
            agent.cancel_tools();
        }
    }

    /// The client went away: Live ends without a word.
    pub(super) fn live_close(&self) {
        let (agent, start) = {
            let mut slot = self.live.lock().unwrap();
            slot.stop_requested = true;
            (slot.agent.take(), slot.start_task.take())
        };
        if let Some(t) = start {
            t.abort();
        }
        if let Some(agent) = agent
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            rt.spawn(async move { agent.close().await });
        }
    }

    /// `ax_query`: the actionable elements of the session's target app (the
    /// frontmost app without one), in frame pixels; None when the client
    /// cannot answer or does not in time.
    async fn ax_query(&self) -> Option<Vec<Map<String, Value>>> {
        let r = self.query_client(false, AX_TIMEOUT).await?;
        Some(
            r.elements
                .iter()
                .filter_map(|e| match serde_json::to_value(e) {
                    Ok(Value::Object(m)) => Some(m),
                    _ => None,
                })
                .collect(),
        )
    }

    /// The client's `ax.result`.
    pub(super) fn ax_result(&self, r: freefall_protocol::brain::AxResult) {
        let tx = self.inner.lock().unwrap().ax_pending.remove(&r.query_id);
        if let Some(tx) = tx {
            let _ = tx.send(r);
        }
    }
}

impl Inner {
    /// A frame that must never reach a live model: the client holds frames,
    /// or it is from before a hold cleared.
    fn live_holds(&self, f: &Frame) -> bool {
        self.frames_held.is_some() || self.hold_ended.is_some_and(|end| f.t <= end)
    }
}

impl Host for Session {
    fn now(&self) -> f64 {
        Session::now(self)
    }

    fn emit(&self, kind: &str, data: Value) {
        Session::emit(self, kind, data);
    }

    fn emit_voice(&self, pcm: &[u8]) {
        self.emit_media(KIND_VOICE, pcm);
    }

    fn newest_frame(&self) -> Option<Frame> {
        self.inner.lock().unwrap().frames.last().cloned()
    }

    fn next_frame(&self, after: u64, timeout: Duration) -> BoxFuture<'_, Option<Frame>> {
        Box::pin(async move {
            let deadline = tokio::time::Instant::now() + timeout;
            loop {
                let waiting = self.frame_arrived.notified();
                if let Some(f) = self
                    .inner
                    .lock()
                    .unwrap()
                    .frames
                    .last()
                    .filter(|f| f.seq > after)
                {
                    return Some(f.clone());
                }
                if tokio::time::timeout_at(deadline, waiting).await.is_err() {
                    return None;
                }
            }
        })
    }

    fn frame_after(&self, t: f64, timeout: Duration) -> BoxFuture<'_, Option<Frame>> {
        Box::pin(async move {
            let deadline = tokio::time::Instant::now() + timeout;
            loop {
                let waiting = self.frame_arrived.notified();
                if let Some(f) = self.inner.lock().unwrap().frames.last().filter(|f| f.t > t) {
                    return Some(f.clone());
                }
                if tokio::time::timeout_at(deadline, waiting).await.is_err() {
                    return None;
                }
            }
        })
    }

    fn holding_frames(&self) -> bool {
        self.inner.lock().unwrap().frames_held.is_some()
    }

    fn frame_held(&self, f: &Frame) -> bool {
        self.inner.lock().unwrap().live_holds(f)
    }

    /// `live_turn`: the batch runs as the session's job, so a typed task,
    /// an instant command, an MCP act, a delegate or another batch is busy
    /// until it ends, and Stop ends it.
    fn run_turn(&self, batch: BoxFuture<'static, Value>) -> BoxFuture<'_, Turn> {
        Box::pin(async move {
            let (go, gone) = oneshot::channel::<()>();
            let (done, result) = oneshot::channel::<Value>();
            let serial = {
                let mut s = self.inner.lock().unwrap();
                s.live_turns += 1;
                s.live_turns
            };
            let guard = TurnGuard {
                session: self.me.clone(),
                serial,
            };
            let job = tokio::spawn(async move {
                let _guard = guard;
                if gone.await.is_ok() {
                    let _ = done.send(batch.await);
                }
            });
            let abort = job.abort_handle();
            let mut job = Some(job);
            let busy = {
                let mut s = self.inner.lock().unwrap();
                if s.idle().is_err() {
                    true
                } else {
                    s.job = job.take();
                    s.live_turn = Some(serial);
                    false
                }
            };
            if busy {
                if let Some(j) = job {
                    j.abort();
                }
                return Turn::Busy;
            }
            // The tool was cancelled (the provider, a barge-in): the batch
            // stops with it, before its next line.
            let _stops_with_the_tool = AbortOnDrop(abort);
            let _ = go.send(());
            match result.await {
                Ok(v) => Turn::Ran(v),
                Err(_) => Turn::Stopped,
            }
        })
    }

    /// `live_act`: lines through the same path as MCP act (the safety gate,
    /// the mode, Drive consent), on a fresh frame. A scripted model acts
    /// only where a scripted planner may.
    fn live_act(&self, lines: Vec<String>) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async move {
            let scripted_model = self
                .live_agent()
                .is_some_and(|a| scripted(&a.backend().name()));
            {
                let s = self.inner.lock().unwrap();
                if let Err(e) = s.validate_mode(&s.mode) {
                    return vec![format!("refused: {e}")];
                }
                if scripted_model && !s.scripted_ok(&s.mode) {
                    return vec![format!("denied: {DRY_RUN_ONLY}")];
                }
                // The last frame may be stale: nothing acts on it.
                if let Err(e) = s.held() {
                    return vec![e];
                }
            }
            let out = match self.direct(lines).await {
                Ok(Value::Array(items)) => items
                    .into_iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect(),
                Ok(_) => vec![],
                Err(e) => vec![e],
            };
            self.label("Listening");
            out
        })
    }

    fn delegate(&self, text: &str) -> Result<(i64, String), String> {
        let me = self.me.upgrade().ok_or("the session is gone")?;
        match me.start(text.to_string(), false) {
            Ok(()) => {
                let s = self.inner.lock().unwrap();
                let id = s.current.ok_or("the task did not start")?;
                let state = Session::describe(&s, id)["state"]
                    .as_str()
                    .unwrap_or("active")
                    .to_string();
                Ok((id, state))
            }
            Err(Refused::Busy(why)) => Err(format!("busy: {why}")),
            Err(Refused::Invalid) => Err("the task cannot start in this mode".into()),
            Err(Refused::DryRunOnly) => Err(DRY_RUN_ONLY.into()),
        }
    }

    fn wait_task(&self, task: i64) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            loop {
                let running = {
                    let s = self.inner.lock().unwrap();
                    s.current == Some(task) && s.job.as_ref().is_some_and(|j| !j.is_finished())
                };
                if !running {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
    }

    fn cancel_delegate(&self, task: i64) {
        let job = {
            let mut s = self.inner.lock().unwrap();
            if s.current != Some(task) {
                return;
            }
            s.stopped.insert(task);
            s.tasks.done(task);
            s.current = None;
            s.job.take()
        };
        if let Some(j) = job {
            j.abort();
        }
        self.publish_tasks();
        self.label("Listening");
    }

    fn describe_task(&self, task: i64) -> Option<Value> {
        let s = self.inner.lock().unwrap();
        s.tasks.get(task).map(|_| Session::describe(&s, task))
    }

    fn add_task(&self, text: &str) -> i64 {
        let id = self.inner.lock().unwrap().tasks.add(text, false).id;
        self.publish_tasks();
        id
    }

    fn recent_tasks(&self, n: usize) -> Vec<Value> {
        let s = self.inner.lock().unwrap();
        let list = s.tasks.list();
        list[list.len().saturating_sub(n)..]
            .iter()
            .map(|t| Session::describe(&s, t.id))
            .collect()
    }

    fn stop(&self) {
        Session::stop(self);
    }

    fn ended(&self, agent: &Arc<LiveAgent>, reason: Option<String>) {
        let Some(me) = self.me.upgrade() else { return };
        let agent = Arc::clone(agent);
        tokio::spawn(async move {
            me.live_stop(Some(&agent), true, true, reason.as_deref())
                .await
        });
    }

    fn fastlane_tool(&self) -> Option<crate::live::ToolSpec> {
        let cfg = self.fastlane.lock().unwrap().clone();
        crate::fastlane::live_tool_spec(&cfg)
    }

    fn fastlane_prompt(&self) -> Option<String> {
        let cfg = self.fastlane.lock().unwrap().clone();
        crate::fastlane::live_prompt_line(&cfg)
    }

    fn fastlane(
        &self,
        kind: String,
        target: String,
        input: Option<String>,
    ) -> BoxFuture<'_, Value> {
        Box::pin(async move {
            let cmd = match kind.as_str() {
                "web_search" => crate::fastlane::PlannerFastLaneCmd::WebSearch { query: target },
                "web_fetch" => crate::fastlane::PlannerFastLaneCmd::WebFetch { url: target },
                "shortcut" => crate::fastlane::PlannerFastLaneCmd::Shortcut {
                    name: target,
                    input,
                },
                "mcp" => crate::fastlane::PlannerFastLaneCmd::Mcp {
                    server_id: target,
                    request: input.unwrap_or_default(),
                },
                other => {
                    return json!({"ok": false, "error": format!("unknown fast-lane kind '{other}'")});
                }
            };
            match self.execute_inline_fastlane(&cmd).await {
                Ok(output) => json!({"ok": true, "output": output}),
                Err(why) => json!({"ok": false, "error": why}),
            }
        })
    }
}

/// The session as the resolver reads it.
struct SessionAx {
    session: Weak<Session>,
}

impl AxSource for SessionAx {
    fn query(&self) -> BoxFuture<'_, Option<Vec<Map<String, Value>>>> {
        Box::pin(async move {
            let s = self.session.upgrade()?;
            s.ax_query().await
        })
    }

    fn table(&self) -> Option<freefall_lines::elements::ElementTable> {
        let s = self.session.upgrade()?;
        let i = s.inner.lock().unwrap();
        // Only a client bound to one app pushes tables (session.create
        // target_app); they wake a pending lookup.
        i.target_app.as_ref()?;
        i.elements.latest.clone()
    }

    fn seq(&self) -> u64 {
        self.session
            .upgrade()
            .and_then(|s| s.inner.lock().unwrap().frames.last().map(|f| f.seq))
            .unwrap_or(0)
    }

    fn changed_after(&self, seq: u64) -> bool {
        let Some(s) = self.session.upgrade() else {
            return false;
        };
        let i = s.inner.lock().unwrap();
        i.frames
            .iter()
            .any(|f| f.seq > seq && i.frame_info.get(&f.seq).is_some_and(|info| info.changed))
    }

    fn arrival(&self, delay: Duration) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let Some(s) = self.session.upgrade() else {
                return;
            };
            tokio::select! {
                _ = s.frame_arrived.notified() => {}
                _ = s.table_arrived.notified() => {}
                _ = tokio::time::sleep(delay) => {}
            }
        })
    }

    fn newest(&self) -> Option<Frame> {
        let s = self.session.upgrade()?;
        s.inner.lock().unwrap().frames.last().cloned()
    }
}
