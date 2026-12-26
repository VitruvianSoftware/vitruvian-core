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

//! `Session.call`: what an MCP client asks of the app's session through
//! the brain's owner-only control channel (`control`). observe, tasks,
//! task_status, set_mode, stop, run_task, act and decide, as Freefall's
//! Python session answers them. Every action goes through the same parser,
//! safety gate and mode as the app's own tasks; a task an MCP client starts
//! is the model's, never the user's, and Drive needs the app's consent.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use freefall_lines::{Parsed, parse_line};
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use super::{Inner, LineTimes, MODES, Platform, Refused, Session, TurnOutcome, ms, posts_input};
use crate::control::FAILED;
use crate::decide::{DecideError, Kind, Question};
use crate::egress;
use crate::element_gate::parser_elements;

/// Task ids MCP clients see: each session's block of `TASK_ID_BLOCK` ids in
/// a block chosen at random for the process (server/__init__.py
/// `_task_id_start`): an id from an earlier session or brain process never
/// names a newer task. Below 2**53, so JSON keeps them exact.
const TASK_ID_BLOCK: i64 = 100_000;
const TASK_ID_PREFIX_BITS: u32 = 35;
static PROCESS_TASK_BASE: OnceLock<i64> = OnceLock::new();
static SESSION_TASK_BLOCKS: AtomicI64 = AtomicI64::new(0);

/// The next session's MCP task id offset.
pub(super) fn task_base() -> i64 {
    let base = *PROCESS_TASK_BASE.get_or_init(|| {
        let mut b = [0u8; 8];
        getrandom::getrandom(&mut b).expect("the OS random source");
        let prefix = (u64::from_le_bytes(b) & ((1u64 << TASK_ID_PREFIX_BITS) - 1)) as i64;
        prefix * TASK_ID_BLOCK
    });
    base + SESSION_TASK_BLOCKS.fetch_add(1, Ordering::Relaxed) * TASK_ID_BLOCK
}

/// `fresh`'s wait for a frame newer than a stop.
const FRESH_WAIT: Duration = Duration::from_secs(5);

/// The context the risk check reads for direct commands (`raw`'s task).
const DIRECT_CONTEXT: &str = "Task: Direct commands\nRecent: ";

impl Inner {
    /// `turn_busy` / `idle`: a task or an MCP act owns the session.
    pub(super) fn idle(&self) -> Result<(), String> {
        if self.job.as_ref().is_some_and(|j| !j.is_finished()) {
            return Err("busy, stop the active task first".into());
        }
        Ok(())
    }

    /// `validate_mode`, in Python's words.
    pub(super) fn validate_mode(&self, mode: &str) -> Result<(), String> {
        if !MODES.contains(&mode) || !self.modes.iter().any(|m| m == mode) {
            return Err("mode unavailable on this client".into());
        }
        if mode == "drive" && !self.consent {
            return Err("drive requires explicit app consent".into());
        }
        Ok(())
    }

    /// `held_message`: frames held by the app, so nothing is shown, judged
    /// or acted on.
    pub(super) fn held(&self) -> Result<(), String> {
        match &self.frames_held {
            Some(_) => Err(self.held_message()),
            None => Ok(()),
        }
    }

    /// `describe_mcp`: `describe` plus `outcome`, with the MCP task id.
    fn describe_mcp(&self, id: i64) -> Value {
        let mut d = Session::describe(self, id);
        let outcome = match d["state"].as_str() {
            Some("stopped") => json!("stopped"),
            Some("done") if self.asked.contains(&id) => json!("needs_input"),
            Some("done") => json!("completed"),
            _ => Value::Null,
        };
        d["task_id"] = json!(self.mcp_task_base + id);
        d["outcome"] = outcome;
        d
    }

    /// `describe` with the MCP task id (run_task's answer).
    fn describe_for_mcp(&self, id: i64) -> Value {
        let mut d = Session::describe(self, id);
        d["task_id"] = json!(self.mcp_task_base + id);
        d
    }
}

/// An argument as a string, or None when absent or null; Err when it is
/// something else.
fn opt_str(args: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(FAILED.into()),
    }
}

impl Session {
    /// `Session.call(op, **args)`: Ok is the control channel's `value`, Err
    /// its `error`.
    pub async fn call(
        self: &Arc<Self>,
        op: &str,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        if matches!(op, "act" | "observe" | "decide") {
            // MCP: the newest frame may be stale, so nothing is shown,
            // judged or acted on.
            self.inner.lock().unwrap().held()?;
        }
        match op {
            "observe" => self.observe().await,
            "tasks" => Ok(self.mcp_tasks()),
            "task_status" => {
                let id = args.get("id").and_then(Value::as_i64).ok_or(FAILED)?;
                let s = self.inner.lock().unwrap();
                let local = id - s.mcp_task_base;
                if !(1..TASK_ID_BLOCK).contains(&local) || s.tasks.get(local).is_none() {
                    // Ids are unique per session and per brain process:
                    // this one is from an earlier session or brain (or
                    // none at all), never another task.
                    return Err("unknown task: not started in this app session".into());
                }
                Ok(s.describe_mcp(local))
            }
            "set_mode" => {
                let mode = args.get("mode").and_then(Value::as_str).unwrap_or("");
                let mut s = self.inner.lock().unwrap();
                s.idle()?;
                s.validate_mode(mode)?;
                s.mode = mode.into();
                Ok(json!({ "mode": mode }))
            }
            "stop" => {
                self.stop();
                Ok(json!({ "stopped": true }))
            }
            "run_task" => self.run_task(args),
            "act" => {
                let lines = match args.get("lines") {
                    Some(Value::Array(items)) => items
                        .iter()
                        .map(|l| l.as_str().map(String::from))
                        .collect::<Option<Vec<String>>>()
                        .ok_or_else(|| {
                            "invalid command batch: every line must be a string".to_string()
                        })?,
                    _ => return Err(FAILED.into()),
                };
                self.act(lines).await
            }
            "decide" => self.decide(args).await,
            _ => Err("unknown operation".into()),
        }
    }

    fn mcp_tasks(&self) -> Value {
        let s = self.inner.lock().unwrap();
        Value::Array(
            s.tasks
                .list()
                .iter()
                .map(|t| s.describe_mcp(t.id))
                .collect(),
        )
    }

    /// `fresh`: after a stop, wait (up to 5 s) for a frame from after it.
    pub(super) async fn fresh(&self) -> Result<(), String> {
        let deadline = tokio::time::Instant::now() + FRESH_WAIT;
        let holds = self.inner.lock().unwrap().holds;
        loop {
            let waiting = self.frame_arrived.notified();
            {
                let mut s = self.inner.lock().unwrap();
                s.held()?;
                // A hold and its clear can both land during the wait, back to
                // back: it refuses the action all the same.
                if s.holds != holds {
                    return Err(s.held_message());
                }
                let after = s.fresh_after;
                if !s.frame_hold(None)
                    && after.is_none_or(|t| s.frames.last().is_some_and(|f| f.t > t))
                {
                    s.fresh_after = None;
                    return Ok(());
                }
            }
            if tokio::time::Instant::now() >= deadline {
                return Err("waiting for a fresh frame".into());
            }
            // Woken by a frame; re-checked at least every 100 ms, so a
            // hold that lands meanwhile is seen.
            let _ = tokio::time::timeout(Duration::from_millis(100), waiting).await;
        }
    }

    async fn observe(&self) -> Result<Value, String> {
        if self.first_frame().await.is_none() {
            return Err("no screen frame".into());
        }
        self.fresh().await?;
        let (f, label, mode) = {
            let s = self.inner.lock().unwrap();
            let f = s.frames.last().cloned().ok_or("no screen frame")?;
            (f, s.label.clone(), s.mode.clone())
        };
        Ok(json!({
            "jpeg": base64::engine::general_purpose::STANDARD.encode(&f.jpeg),
            "seq": f.seq,
            "label": label,
            "mode": mode,
            "tasks": self.mcp_tasks(),
        }))
    }

    /// `run_task`: a task as the model's (never the user's), in `mode` or
    /// the session's mode, which it then keeps.
    fn run_task(self: &Arc<Self>, args: &Map<String, Value>) -> Result<Value, String> {
        let text = match args.get("text") {
            Some(Value::String(t)) => t.clone(),
            _ => return Err(FAILED.into()),
        };
        let mode = opt_str(args, "mode")?;
        // The caller names where frames go only within what the user chose
        // (public #957): anything else is refused, never swapped. This brain
        // plans with one model and one decider, so those are the choices.
        let choices = egress::Choices {
            provider: self.planner.provider().to_string(),
            decider: self.decider_spec.clone(),
            ..egress::Choices::default()
        };
        for (kind, key, own) in [
            (egress::Kind::Provider, "provider", self.planner.provider()),
            (egress::Kind::Decider, "decider", self.decider_spec.as_str()),
        ] {
            if let Some(spec) = opt_str(args, key)? {
                let spec = egress::check(kind, Some(&spec), &choices).inspect_err(|e| {
                    eprintln!("pilot-brain: refused run_task: {e}");
                })?;
                if !spec.eq_ignore_ascii_case(own) {
                    return Err(format!(
                        "this brain runs every task with {key} {}; it cannot switch to {} for one task",
                        freefall_pycompat::text::repr(own),
                        freefall_pycompat::text::repr(&spec)
                    ));
                }
            }
        }
        let previous = {
            let mut s = self.inner.lock().unwrap();
            s.idle()?;
            if freefall_pycompat::text::strip(&text).is_empty() {
                return Err("empty task".into());
            }
            let mode = mode.unwrap_or_else(|| s.mode.clone());
            s.validate_mode(&mode)?;
            std::mem::replace(&mut s.mode, mode)
        };
        // An MCP client, not the user: the task's origin is "model".
        match self.start(text, false) {
            Ok(()) => {
                let s = self.inner.lock().unwrap();
                let id = s.current.ok_or(FAILED)?;
                Ok(s.describe_for_mcp(id))
            }
            Err(e) => {
                self.inner.lock().unwrap().mode = previous;
                Err(match e {
                    Refused::Busy(_) => "busy, stop the active task first".into(),
                    Refused::Invalid => "mode unavailable on this client".into(),
                    Refused::DryRunOnly => super::DRY_RUN_ONLY.into(),
                })
            }
        }
    }

    /// `act`: the lines run in order through the parser, the safety gate
    /// and the mode, as the session's own job (stop interrupts it).
    async fn act(self: &Arc<Self>, lines: Vec<String>) -> Result<Value, String> {
        let (go, gone) = oneshot::channel::<()>();
        let (done, result) = oneshot::channel();
        let me = Arc::clone(self);
        let job = tokio::spawn(async move {
            if gone.await.is_ok() {
                let _ = done.send(me.direct(lines).await);
            }
        });
        {
            let mut s = self.inner.lock().unwrap();
            let refused = s.idle().and_then(|()| s.validate_mode(&s.mode.clone()));
            if let Err(e) = refused {
                job.abort();
                return Err(e);
            }
            s.job = Some(job);
        }
        let _ = go.send(());
        let result = result.await;
        self.label("Listening");
        // Aborted by stop (or the app going away): Python's "interrupted".
        result.unwrap_or_else(|_| Err("interrupted".into()))
    }

    /// `Brain.raw`: direct commands on the newest frame. Ok: what ran, as
    /// the planner is told (`confirmed`).
    pub(super) async fn direct(&self, lines: Vec<String>) -> Result<Value, String> {
        self.fresh().await?;
        let (frame, platform, draw) = {
            let s = self.inner.lock().unwrap();
            (
                s.frames.last().cloned(),
                s.platform,
                s.capabilities.iter().any(|c| c == "draw"),
            )
        };
        let Some(frame) = frame.filter(|_| !lines.is_empty()) else {
            return Err("need a frame and at least one command".into());
        };
        if lines.len() > crate::live::agent::MAX_ACT_LINES {
            return Err(format!(
                "invalid command batch: {} lines; one act call takes at most {} and none ran",
                lines.len(),
                crate::live::agent::MAX_ACT_LINES
            ));
        }
        // The table read for this frame, as a planner turn waits for it.
        let table = self.table_for(frame.seq, frame.width, frame.height).await;
        let elements = table
            .as_ref()
            .filter(|t| !t.is_empty())
            .map(parser_elements);
        let mut commands = vec![];
        for line in &lines {
            let parsed = parse_line(
                line,
                Some(frame.width.into()),
                Some(frame.height.into()),
                0,
                elements.as_ref(),
                platform == Platform::Windows,
            );
            match parsed {
                Some(Parsed::Command(c)) if !line.contains(['\n', '\r']) => commands.push(c),
                _ => return Err("invalid command batch".into()),
            }
        }
        // Lines that post real input hold the acting lock (`raw`'s `acting`).
        let _acting = if posts_input(&self.mode()) {
            Some(self.acting().map_err(|e| e.message())?)
        } else {
            None
        };
        let mut st = self.run_state(platform);
        st.gate.untasked = true; // no task text stands behind these lines
        st.table_for = Some(frame.seq);
        st.one_by_one();
        let now = self.now();
        let times = LineTimes {
            request_t: now,
            headers_t: now,
            line_start_t: now,
            line_done_t: now,
        };
        let mut out = TurnOutcome::default();
        self.run_lines(
            &commands,
            &frame,
            table.as_ref(),
            draw,
            DIRECT_CONTEXT,
            times,
            &mut st,
            &mut out,
        )
        .await;
        // MCP act, Live act and Insert end here, then Listening: never
        // leave the mouse button down (`raw`'s `_let_go_bounded`).
        self.let_go_bounded(&mut st).await;
        let mut confirmed = st.confirmed;
        // A line this brain cannot run, or one the client never answered,
        // ends the batch: say so rather than drop it.
        if let Some(r) = out
            .end
            .filter(|r| r.status == "error" && !r.error.is_empty())
        {
            confirmed.push(format!("(stopped: {})", r.error));
        }
        Ok(json!(confirmed))
    }

    /// `decide`: predicate and score questions about the newest frame, put
    /// to the brain's decider, without acting. The menu bar shows Thinking
    /// meanwhile, not idle; a running task keeps its own label.
    async fn decide(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let questions = match args.get("questions") {
            Some(Value::Array(qs)) => qs
                .iter()
                .map(read_question)
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err(FAILED.into()),
        };
        let before = self.inner.lock().unwrap().label.clone();
        let thinking = before == "Listening";
        if thinking {
            self.label("Thinking");
        }
        let answers = self.answer_all(questions).await;
        if thinking && self.inner.lock().unwrap().label == "Thinking" {
            self.label(&before);
        }
        answers
    }

    async fn answer_all(&self, questions: Vec<(String, Kind, String)>) -> Result<Value, String> {
        self.fresh().await?;
        // `ring.latest()`: the newest frame.
        let images: Vec<crate::frame::Frame> = self
            .inner
            .lock()
            .unwrap()
            .frames
            .last()
            .cloned()
            .into_iter()
            .collect();
        let backend = self.decider.name();
        let mut out = vec![];
        for (name, kind, instructions) in questions {
            let decider = self.decider.clone();
            let images = images.clone();
            let started = std::time::Instant::now();
            let (n, i) = (name.clone(), instructions.clone());
            let raw = tokio::task::spawn_blocking(move || {
                let q = Question {
                    name: &n,
                    kind,
                    instructions: &i,
                };
                decider.answer(&q, "", &images)
            })
            .await
            .map_err(|_| FAILED.to_string())?;
            let value = match raw {
                Ok(Some(v)) => v,
                Ok(None) | Err(DecideError::Malformed) => {
                    return Err(format!("Incomplete decision answers: no answer for {name}"));
                }
                // A ValueError reaches the caller in its own words; any other
                // failure is "control request failed", as Python's hub says.
                Err(DecideError::Failed(why)) => {
                    return Err(why
                        .strip_prefix("ValueError: ")
                        .map_or_else(|| FAILED.to_string(), String::from));
                }
            };
            let (field, max) = match kind {
                Kind::Predicate => ("probability", 1.0),
                Kind::Score(levels) => ("score", f64::from(levels - 1)),
            };
            let number = value
                .as_f64()
                .filter(|x| value.is_number() && (0.0..=max).contains(x))
                .ok_or("Invalid decision value")?;
            let mut answer = json!({
                "name": name,
                "kind": match kind { Kind::Predicate => "predicate", Kind::Score(_) => "score" },
                "probability": null,
                "choice": null,
                "probabilities": null,
                "score": null,
                "latency_ms": ms(started.elapsed().as_secs_f64()),
                "backend": backend,
                "confidence": null,
            });
            answer[field] = json!(number);
            out.push(answer);
        }
        Ok(Value::Array(out))
    }
}

/// One `Decision` (mcp `Decision` / decide.base `Question`): name, kind,
/// instructions, and levels (2-10) for a score. Choice questions need a
/// decider that answers with an option, which this brain's deciders do not
/// do yet.
fn read_question(q: &Value) -> Result<(String, Kind, String), String> {
    let text = |k: &str| q.get(k).and_then(Value::as_str).map(String::from);
    let (Some(name), Some(kind), Some(instructions)) =
        (text("name"), text("kind"), text("instructions"))
    else {
        return Err(FAILED.into());
    };
    let kind = match kind.as_str() {
        "predicate" => Kind::Predicate,
        "score" => match q.get("levels").and_then(Value::as_u64) {
            Some(l @ 2..=10) => Kind::Score(l as u32),
            _ => return Err("a score question needs levels from 2 to 10".into()),
        },
        "choice" => {
            return Err(
                "choice questions are not supported by Vitruvian Pilot's brain yet; ask predicate or score questions"
                    .into(),
            );
        }
        _ => return Err(FAILED.into()),
    };
    Ok((name, kind, instructions))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_bases_are_separate_blocks_below_2_pow_53() {
        let (a, b) = (task_base(), task_base());
        assert_eq!(b - a, TASK_ID_BLOCK);
        assert!(a % TASK_ID_BLOCK == 0 && b + TASK_ID_BLOCK < (1i64 << 53));
    }

    #[test]
    fn questions_read_as_mcp_sends_them() {
        let q = |v: Value| read_question(&v);
        assert_eq!(
            q(json!({"name": "open", "kind": "predicate", "instructions": "Is a dialog open?"})),
            Ok(("open".into(), Kind::Predicate, "Is a dialog open?".into()))
        );
        assert_eq!(
            q(json!({"name": "r", "kind": "score", "instructions": "i", "levels": 3})),
            Ok(("r".into(), Kind::Score(3), "i".into()))
        );
        assert!(q(json!({"name": "r", "kind": "score", "instructions": "i"})).is_err());
        assert!(
            q(json!({"name": "r", "kind": "score", "instructions": "i", "levels": 11})).is_err()
        );
        assert!(
            q(json!({"name": "c", "kind": "choice", "instructions": "i", "options": ["a"]}))
                .unwrap_err()
                .contains("choice")
        );
        assert_eq!(
            q(json!({"name": "x", "kind": "maybe", "instructions": "i"})),
            Err(FAILED.into())
        );
    }
}
