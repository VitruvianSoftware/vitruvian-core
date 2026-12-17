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

//! One client's session: what Python's `freefall/server/session.py`,
//! `server/dispatch.py` and `brain/loop.py` do for a dry-run task, event for
//! event. `tests/dry_run_parity.rs` replays a session recorded from the
//! Python brain and requires the same events.
//!
//! Ported so far: the handshake, frames, client state, one planner turn of a
//! typed task (parse, gate, dispatch, wait for each result, clock report),
//! the done check, the task list and the label. Dry-run only: a client that
//! asks for another mode is refused with `dry_run_only` (see safety.rs).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use freefall_gate::{Platform, Rules};
use freefall_lines::commands::is_coord_verb;
use freefall_lines::{Command, LineParser, Parsed};
use freefall_protocol::brain::{ClientEvent, CommandResult, Incoming, SessionCreate, encode_brain};
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::frame::{Frame, KIND_FRAME, jpeg_size, parse_header};
use crate::planner::Planner;
use crate::safety::{Assessment, assess};

/// What `session.created` calls this brain.
pub const BRAIN: &str = "vitruvian-pilot/rust";
/// Python's `MUTATING` (`freefall/commands.py` 88): lines that change something.
const MUTATING: &[&str] = &[
    "click", "double", "drag", "type", "press", "hold", "scroll", "open", "copy", "el_press",
    "el_type", "el_focus",
];
/// Frames the session keeps (`ring_size`).
const RING: usize = 8;
/// How long a command may wait for its result (dispatch.py 312).
const ACK_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a task waits for the first frame.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(10);
/// The fake decider's answer to "is the task done?"; Python finishes unless
/// the answer is strictly below `done_threshold` (0.5).
const FAKE_DONE_ANSWER: f64 = 0.5;
const DONE_THRESHOLD: f64 = 0.5;

/// A task in the session's list, as `task.updated` describes it.
#[derive(Debug, Clone)]
struct Task {
    id: i64,
    title: String,
    state: &'static str,
    notes: Vec<String>,
    user: bool,
}

struct Inner {
    id: String,
    created: bool,
    label: String,
    display: u32,
    frames: Vec<Frame>,
    held: Vec<String>,
    tasks: Vec<Task>,
    serial: u64,
    pending: HashMap<String, oneshot::Sender<CommandResult>>,
    job: Option<tokio::task::JoinHandle<()>>,
}

/// Why a client message was not taken.
#[derive(Debug, Clone, PartialEq)]
pub struct Rejected {
    /// The session cannot go on (a refused mode, no session.create first).
    pub ends_session: bool,
    pub why: String,
}

impl Rejected {
    fn ends(why: impl Into<String>) -> Rejected {
        Rejected {
            ends_session: true,
            why: why.into(),
        }
    }
    fn skipped(why: impl Into<String>) -> Rejected {
        Rejected {
            ends_session: false,
            why: why.into(),
        }
    }
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

pub struct Session {
    inner: Mutex<Inner>,
    out: mpsc::UnboundedSender<String>,
    clock: Instant,
    planner: Arc<dyn Planner>,
    frame_arrived: Notify,
}

/// A 32-character random hex string, like Python's `uuid4().hex`.
pub fn random_hex() -> String {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("the OS random source");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Python's `ms`: seconds to milliseconds, rounded to 0.1.
fn ms(seconds: f64) -> f64 {
    (seconds * 10_000.0).round() / 10.0
}

impl Session {
    /// A session whose brain events go to `out` as JSON text frames.
    pub fn new(planner: Arc<dyn Planner>, out: mpsc::UnboundedSender<String>) -> Arc<Session> {
        Arc::new(Session {
            inner: Mutex::new(Inner {
                id: format!("s_{}", random_hex()),
                created: false,
                label: "Listening".into(),
                display: 0,
                frames: vec![],
                held: vec![],
                tasks: vec![],
                serial: 0,
                pending: HashMap::new(),
                job: None,
            }),
            out,
            clock: Instant::now(),
            planner,
            frame_arrived: Notify::new(),
        })
    }

    pub fn id(&self) -> String {
        self.inner.lock().unwrap().id.clone()
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    fn emit(&self, kind: &str, data: Value) {
        let session = self.id();
        let text = encode_brain(
            kind,
            &format!("evt_{}", random_hex()),
            &session,
            self.now(),
            &data,
        )
        .unwrap_or_else(|e| panic!("the brain built a bad {kind} event: {e}"));
        // The client may have gone; the session then just stops being heard.
        let _ = self.out.send(text);
    }

    /// `label`: sent only when it changes.
    fn label(&self, label: &str) {
        let changed = {
            let mut s = self.inner.lock().unwrap();
            if s.label == label {
                false
            } else {
                s.label = label.into();
                if label == "Listening" {
                    s.held.clear();
                }
                true
            }
        };
        if changed {
            self.emit("computer.label.updated", json!({ "label": label }));
        }
    }

    /// One text frame from the client.
    pub fn receive_text(self: &Arc<Self>, text: &str) -> Result<(), Rejected> {
        let incoming = Incoming::parse(text).map_err(Rejected::skipped)?;
        let created = self.inner.lock().unwrap().created;
        match incoming.event {
            ClientEvent::SessionCreate(data) => self.create(data),
            _ if !created => Err(Rejected::ends("the first event must be session.create")),
            ClientEvent::FrameMeta(meta) => {
                let mut s = self.inner.lock().unwrap();
                if let Some(f) = s.frames.iter_mut().find(|f| f.seq == meta.seq)
                    && let Some(d) = meta.display
                {
                    f.display = d;
                }
                Ok(())
            }
            ClientEvent::ClientState(state) => {
                self.inner.lock().unwrap().held = state.held;
                Ok(())
            }
            ClientEvent::InputTextAppend(input) => {
                self.start(input.text).map_err(Rejected::skipped)
            }
            ClientEvent::CommandResults(results) => {
                let mut s = self.inner.lock().unwrap();
                for r in results.results {
                    if let Some(tx) = s.pending.remove(&r.cmd_id) {
                        let _ = tx.send(r);
                    }
                }
                Ok(())
            }
            ClientEvent::InputNack(nack) => {
                // Esc twice: stop the task. Nothing is posted in dry-run, but a
                // stop must stop planning too.
                if serde_json::to_value(nack.scope).ok() == Some(json!("escape")) {
                    self.stop_job();
                }
                Ok(())
            }
            other => Err(Rejected::skipped(format!(
                "{} is not handled by this brain yet",
                other.kind()
            ))),
        }
    }

    /// One binary frame from the client: a screen frame.
    pub fn receive_binary(&self, msg: &[u8]) -> Result<(), Rejected> {
        let (header, payload) = parse_header(msg).map_err(Rejected::skipped)?;
        if header.kind != KIND_FRAME {
            return Err(Rejected::skipped(
                "only screen frames are handled by this brain yet",
            ));
        }
        let (width, height) = jpeg_size(payload).map_err(Rejected::skipped)?;
        {
            let mut s = self.inner.lock().unwrap();
            if !s.created {
                return Err(Rejected::ends("the first event must be session.create"));
            }
            let seq = u64::from(header.seq);
            if s.frames.last().is_some_and(|f| seq <= f.seq) {
                return Err(Rejected::skipped("invalid frame kind or sequence"));
            }
            let frame = Frame {
                seq,
                t: self.now(),
                width,
                height,
                display: s.display,
                jpeg: payload.to_vec(),
            };
            s.frames.push(frame);
            if s.frames.len() > RING {
                s.frames.remove(0);
            }
        }
        self.frame_arrived.notify_waiters();
        Ok(())
    }

    fn create(&self, data: SessionCreate) -> Result<(), Rejected> {
        let wants =
            |m: &freefall_protocol::Mode| serde_json::to_value(m).ok() != Some(json!("dry-run"));
        if wants(&data.mode) || data.modes.iter().any(wants) {
            self.emit(
                "error",
                json!({
                    "code": "dry_run_only",
                    "message": "Vitruvian Pilot's Rust brain plans in dry-run only for now",
                }),
            );
            return Err(Rejected::ends("refused a mode other than dry-run"));
        }
        let session = {
            let mut s = self.inner.lock().unwrap();
            if s.created {
                return Err(Rejected::skipped("session.create came twice"));
            }
            s.created = true;
            s.display = data
                .displays
                .as_ref()
                .and_then(|d| d.first())
                .map_or(0, |d| d.id);
            s.id.clone()
        };
        self.emit(
            "session.created",
            json!({
                "session": session,
                "brain": BRAIN,
                "provider": self.planner.provider(),
                "decider": "fake",
                "voice_local": false,
            }),
        );
        // Sent as is, not through `label`: the session starts Listening.
        self.emit("computer.label.updated", json!({ "label": "Listening" }));
        Ok(())
    }

    fn start(self: &Arc<Self>, text: String) -> Result<(), String> {
        let task = {
            let mut s = self.inner.lock().unwrap();
            if s.job.as_ref().is_some_and(|j| !j.is_finished()) {
                return Err("a task is already running; this brain runs one at a time".into());
            }
            let id = s.tasks.len() as i64 + 1;
            s.tasks.push(Task {
                id,
                title: text.clone(),
                state: "active",
                notes: vec![],
                user: true,
            });
            id
        };
        let me = Arc::clone(self);
        let job = tokio::spawn(async move { me.plan(task, text).await });
        self.inner.lock().unwrap().job = Some(job);
        Ok(())
    }

    fn stop_job(&self) {
        let (job, active) = {
            let mut s = self.inner.lock().unwrap();
            let active = s
                .tasks
                .iter()
                .rev()
                .find(|t| t.state == "active")
                .map(|t| t.id);
            (s.job.take(), active)
        };
        if let Some(j) = job {
            j.abort();
        }
        if let Some(id) = active {
            self.finish_task(id, "stopped", "stopped");
        }
    }

    fn describe(&self, id: i64) -> Value {
        let s = self.inner.lock().unwrap();
        let t = s.tasks.iter().find(|t| t.id == id).expect("a known task");
        let notes: Vec<&String> = t.notes.iter().rev().take(10).rev().collect();
        json!({
            "task_id": t.id,
            "title": t.title,
            "state": t.state,
            "notes": notes,
            "origin": if t.user { "user" } else { "model" },
        })
    }

    fn finish_task(&self, id: i64, state: &'static str, note: &str) {
        {
            let mut s = self.inner.lock().unwrap();
            if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
                t.notes.push(note.into());
                t.state = state;
            }
        }
        self.emit("task.updated", self.describe(id));
        self.label("Listening");
    }

    async fn newest_frame(&self) -> Option<Frame> {
        let deadline = tokio::time::Instant::now() + FIRST_FRAME_TIMEOUT;
        loop {
            let waiting = self.frame_arrived.notified();
            if let Some(f) = self.inner.lock().unwrap().frames.last().cloned() {
                return Some(f);
            }
            if tokio::time::timeout_at(deadline, waiting).await.is_err() {
                return None;
            }
        }
    }

    /// One task: Python's `Session.plan` and one turn of `Brain._run`.
    async fn plan(self: Arc<Self>, task: i64, title: String) {
        self.emit("task.updated", self.describe(task));
        self.label("Thinking");
        let Some(frame) = self.newest_frame().await else {
            return self.finish_task(task, "stopped", "no screen frame arrived");
        };
        let request_t = self.now();
        let reply = self.planner.plan(&title, &frame);
        let headers_t = self.now();
        let mut parser = LineParser::new(
            Some(frame.width.into()),
            Some(frame.height.into()),
            "pixels",
            None,
            false,
        )
        .expect("pixels needs no frame size");
        let mut lines: Vec<Command> = vec![];
        for parsed in parser.feed(&reply).into_iter().chain(parser.flush()) {
            // Rejected lines and prose go back to the model on its next turn,
            // which this brain does not take yet.
            if let Parsed::Command(c) = parsed {
                let done = c.verb == "done";
                lines.push(c);
                if done {
                    break;
                }
            }
        }
        // The fake model's reply arrives in one go, so every line starts and
        // ends at the moment its text came.
        let (line_start_t, line_done_t) = (headers_t, headers_t);
        let mut rules = Rules::new(Platform::Macos);
        let mut summary = None;
        for cmd in &lines {
            let held = self.inner.lock().unwrap().held.clone();
            let verdict = assess(&rules, cmd, &held);
            let Some(posted_t) = self.dispatch(cmd, &frame, &verdict).await else {
                if verdict.denies() {
                    continue;
                }
                return self.finish_task(
                    task,
                    "stopped",
                    "the client did not acknowledge a command",
                );
            };
            rules.note_ran(&crate::safety::gate_command(cmd));
            self.emit(
                "clock.report",
                json!({
                    "cmd_id": self.inner.lock().unwrap().serial_id(),
                    "obs": ms(request_t - frame.t),
                    "net": ms(headers_t - request_t),
                    "inf": ms(line_start_t - headers_t),
                    "line": ms(line_done_t - line_start_t),
                    "disp": ms(posted_t - line_done_t),
                    "app": null,
                    "fb": null,
                }),
            );
            if cmd.verb == "done" {
                let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
                summary = Some(if text.is_empty() {
                    "done".to_string()
                } else {
                    text.to_string()
                });
            }
        }
        match summary {
            Some(s) if FAKE_DONE_ANSWER >= DONE_THRESHOLD => self.finish_task(task, "done", &s),
            _ => self.finish_task(task, "stopped", "the planner did not finish in one turn"),
        }
    }

    /// `SessionBrain._dispatch`: safety events, then the command, then its
    /// result. Returns when the client acknowledged it (the session clock
    /// then), or None when the line was denied or not acknowledged.
    async fn dispatch(&self, cmd: &Command, frame: &Frame, verdict: &Assessment) -> Option<f64> {
        let cmd_id = {
            let mut s = self.inner.lock().unwrap();
            s.serial += 1;
            s.serial_id()
        };
        let target = target(cmd, frame);
        let mut started = Map::new();
        started.insert("cmd_id".into(), json!(cmd_id));
        if MUTATING.contains(&cmd.verb.as_str())
            && cmd.verb != "copy"
            && let Some(t) = &target
        {
            started.insert("target".into(), t.clone());
            started.insert("frame_seq".into(), json!(frame.seq));
        }
        self.emit("computer.safety.started", Value::Object(started));
        self.emit(
            "computer.safety.finished",
            json!({ "cmd_id": cmd_id, "outcome": verdict.outcome, "risk": verdict.risk, "reason": verdict.reason }),
        );
        if verdict.denies() {
            return None;
        }
        if cmd.verb == "say" {
            let text = cmd.args.get("text").and_then(Value::as_str).unwrap_or("");
            self.emit("say", json!({ "text": text }));
        }
        self.label("Working");
        let mut item = json!({
            "cmd_id": cmd_id,
            "line": cmd.raw,
            "seq": frame.seq,
            "frame_seq": frame.seq,
            "mode": "dry-run",
        });
        if let Some(t) = target {
            item["target"] = t;
        }
        let (tx, rx) = oneshot::channel();
        self.inner
            .lock()
            .unwrap()
            .pending
            .insert(cmd_id.clone(), tx);
        self.emit("computer.commands", json!({ "cmds": [item] }));
        match tokio::time::timeout(ACK_TIMEOUT, rx).await {
            Ok(Ok(result)) if result.ok => Some(self.now()),
            _ => {
                self.inner.lock().unwrap().pending.remove(&cmd_id);
                None
            }
        }
    }

    /// The client went away: stop planning.
    pub fn close(&self) {
        if let Some(j) = self.inner.lock().unwrap().job.take() {
            j.abort();
        }
    }
}

impl Inner {
    /// `c_000000000001`: the current command's id.
    fn serial_id(&self) -> String {
        format!("c_{:012}", self.serial)
    }
}

/// dispatch.py `target`: where a coordinate line points, on which display.
fn target(cmd: &Command, frame: &Frame) -> Option<Value> {
    if !is_coord_verb(&cmd.verb) {
        return None;
    }
    let a = &cmd.args;
    let x = a
        .get("x")
        .or_else(|| a.get("x1"))
        .cloned()
        .unwrap_or(Value::Null);
    let y = a
        .get("y")
        .or_else(|| a.get("y1"))
        .cloned()
        .unwrap_or(Value::Null);
    Some(json!({ "x": x, "y": y, "display": frame.display }))
}
