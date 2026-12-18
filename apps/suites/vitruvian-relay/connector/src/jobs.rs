// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! vrelay's own diagnostics through the relay, read only.

//! Terminal commands that run in the background, by job id.
//!
//! A call through the relay has to finish within its budget (90 s), and the
//! answer is lost if the relay connection drops first. A long command (an
//! update, a build) needs neither: `job_start` starts it here in vrelay and
//! answers at once with a job id; `job_output` reads what it has printed so
//! far, and how it ended, as often as needed; `job_list` lists the jobs;
//! `job_cancel` stops one.
//!
//! What must hold, and what makes it hold:
//! - **A job never skips the rules or the Allow dialog.** Each job tool is
//!   decided by the rules exactly as its desktop-commander twin ([`twin`]):
//!   `job_start` as `start_process` with the same `command` and `shell`, so
//!   `prompts`, `no_prompt_commands`, "Allow for session", hidden tools and
//!   vrelay's guarded folders apply to it the same way. Hiding either name
//!   hides the job tool. That happens in the link, before any of this runs
//!   (`rules::Rules::decide`).
//! - **A job outlives a dropped relay connection.** Jobs belong to this
//!   vrelay process, not to a call or a connection, so a reconnect leaves
//!   them running, and output is read by byte offset: reading the same
//!   offset again (a retry after a drop) gives the same bytes.
//! - **A job does not outlive vrelay.** Each runs in its own process group,
//!   which is killed when vrelay stops ([`Jobs::kill_all_now`]).
//! - **Output and jobs are bounded.** Each job keeps the last
//!   [`BUFFER_CAP`] bytes of its output; one read returns at most
//!   [`MAX_READ`]. At most [`MAX_RUNNING`] run at once and [`MAX_KEPT`] are
//!   kept; a finished job is forgotten [`KEEP_FINISHED_SECS`] after it ends,
//!   and one still running after [`MAX_RUNTIME_SECS`] is stopped.

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::io::Read;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::Notify;
use vitruvian_relay_protocol::ToolDef;

use crate::bridge::BridgeOutput;
use crate::link::{StillWanted, Tools};

/// The prefix on every job tool.
pub const PREFIX: &str = "job_";
pub const START: &str = "job_start";
pub const OUTPUT: &str = "job_output";
pub const LIST: &str = "job_list";
pub const CANCEL: &str = "job_cancel";
/// Every job tool. Nothing else with [`PREFIX`] is listed or run.
pub const TOOLS: &[&str] = &[START, OUTPUT, LIST, CANCEL];

/// The desktop-commander tool the rules decide a job tool as. A job tool is
/// never easier to run than its twin: same decision, same dialog rules,
/// hidden when the twin is.
pub fn twin(tool: &str) -> Option<&'static str> {
    match tool {
        START => Some("start_process"),
        OUTPUT => Some("read_process_output"),
        LIST => Some("list_sessions"),
        CANCEL => Some("force_terminate"),
        _ => None,
    }
}

/// The output each job keeps: its last 1 MiB.
pub const BUFFER_CAP: usize = 1024 * 1024;
/// The most one `job_output` returns. Well under a frame (4 MiB).
pub const MAX_READ: usize = 256 * 1024;
/// Jobs running at once.
pub const MAX_RUNNING: usize = 8;
/// Jobs kept, running or finished. The oldest finished one makes room.
pub const MAX_KEPT: usize = 32;
/// How long a finished job's output is kept.
pub const KEEP_FINISHED_SECS: u64 = 60 * 60;
/// How long a job may run before it is stopped.
pub const MAX_RUNTIME_SECS: u64 = 12 * 60 * 60;
/// The longest a call waits for output or an end (`wait_seconds`).
pub const MAX_WAIT_SECS: u64 = 30;
/// How long `job_start` waits for early output when not told.
pub const DEFAULT_START_WAIT_SECS: u64 = 2;
/// Between SIGTERM and SIGKILL when a job is stopped.
pub const STOP_GRACE: Duration = Duration::from_secs(3);
/// After the command's own process ends, how long to wait for the rest of
/// its output (a child it left in the background can hold the pipe open).
const DRAIN_GRACE: Duration = Duration::from_secs(2);
/// Kept clear of the call's deadline, for the answer to get back.
const DEADLINE_MARGIN: Duration = Duration::from_secs(2);

/// The one text for an id that is unknown, expired or malformed.
pub const UNKNOWN_JOB: &str =
    "No such job: it has finished and expired, or vrelay has restarted since. job_list shows the jobs there are.";

/// How a job stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Running,
    /// Ended by itself, with this exit code.
    Exited(i32),
    /// Ended by a signal it was not sent by vrelay.
    Signalled(i32),
    /// Stopped by `job_cancel`, or for running past [`MAX_RUNTIME_SECS`].
    Stopped(String),
    /// Could not start (no such shell, say).
    FailedToStart(String),
}

impl State {
    fn name(&self) -> &'static str {
        match self {
            State::Running => "running",
            State::Exited(_) => "exited",
            State::Signalled(_) => "signalled",
            State::Stopped(_) => "stopped",
            State::FailedToStart(_) => "failed_to_start",
        }
    }

    pub fn is_running(&self) -> bool {
        *self == State::Running
    }
}

/// A job's output: the last [`BUFFER_CAP`] bytes, and how many came before.
#[derive(Debug, Default)]
pub struct Output {
    buf: VecDeque<u8>,
    /// Bytes printed before the first one kept.
    dropped: u64,
}

impl Output {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend(bytes);
        if self.buf.len() > BUFFER_CAP {
            let over = self.buf.len() - BUFFER_CAP;
            self.buf.drain(..over);
            self.dropped += over as u64;
        }
    }

    /// Every byte ever printed (kept or not): the offset after the last one.
    pub fn total(&self) -> u64 {
        self.dropped + self.buf.len() as u64
    }

    /// Up to `max` bytes from `offset`, cut back to a whole UTF-8 character
    /// where that is possible. Returns (the offset actually read from, the
    /// bytes). An offset before the kept part reads from its start; past
    /// the end reads nothing.
    pub fn read(&self, offset: u64, max: usize) -> (u64, Vec<u8>) {
        let from = offset.clamp(self.dropped, self.total());
        let i = (from - self.dropped) as usize;
        let end = (i + max).min(self.buf.len());
        let mut out: Vec<u8> = self.buf.range(i..end).copied().collect();
        if end < self.buf.len() {
            if let Err(e) = std::str::from_utf8(&out) {
                // Only an incomplete character at the very end is held back.
                if e.error_len().is_none() && e.valid_up_to() > 0 {
                    out.truncate(e.valid_up_to());
                }
            }
        }
        (from, out)
    }
}

struct Job {
    id: String,
    command: String,
    shell: String,
    pid: i32,
    /// Unix seconds.
    started: u64,
    /// Unix seconds, once it is no longer running.
    ended: Option<u64>,
    state: State,
    /// Why vrelay stopped it, once it has asked: wins over the signal it died of.
    stopping: Option<String>,
    /// Its process has been waited for: its pid, and so its group id, may
    /// now be another process's, so it is never signalled again.
    reaped: bool,
    out: Output,
}

struct Entry {
    job: Mutex<Job>,
    /// Woken on new output and when the job ends.
    changed: Notify,
}

type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// Every job of this vrelay. Cheap to clone; clones share the jobs.
#[derive(Clone)]
pub struct Jobs {
    inner: Arc<Mutex<BTreeMap<String, Arc<Entry>>>>,
    clock: Clock,
    default_shell: String,
}

impl Jobs {
    /// Jobs started with `default_shell` when a call names none.
    pub fn new(clock: Clock, default_shell: String) -> Jobs {
        Jobs {
            inner: Arc::new(Mutex::new(BTreeMap::new())),
            clock,
            default_shell,
        }
    }

    /// The shell a terminal command uses here when none is named: the
    /// person's own (`$SHELL`), as desktop-commander does, else zsh (macOS)
    /// or sh.
    pub fn system_shell() -> String {
        match std::env::var("SHELL") {
            Ok(s) if s.starts_with('/') => s,
            _ if cfg!(target_os = "macos") => "/bin/zsh".into(),
            _ => "/bin/sh".into(),
        }
    }

    fn get(&self, id: &str) -> Option<Arc<Entry>> {
        self.inner.lock().unwrap().get(id).cloned()
    }

    /// Forgets finished jobs past [`KEEP_FINISHED_SECS`] and stops running
    /// ones past [`MAX_RUNTIME_SECS`]. Run on every call and once a minute.
    pub fn sweep(&self) {
        let now = (self.clock)();
        let mut too_long = Vec::new();
        self.inner.lock().unwrap().retain(|_, e| {
            let j = e.job.lock().unwrap();
            match j.ended {
                Some(t) => now.saturating_sub(t) < KEEP_FINISHED_SECS,
                None => {
                    if now.saturating_sub(j.started) >= MAX_RUNTIME_SECS {
                        too_long.push(e.clone());
                    }
                    true
                }
            }
        });
        for e in too_long {
            request_stop(
                &e,
                &format!("ran longer than {} hours", MAX_RUNTIME_SECS / 3600),
            );
        }
    }

    /// Starts `command` with `shell -c`. Refused when [`MAX_RUNNING`] jobs
    /// run already.
    pub fn start(&self, command: &str, shell: Option<&str>) -> Result<String, String> {
        self.sweep();
        let shell = shell.unwrap_or(&self.default_shell).to_string();
        let id = new_id();
        {
            let mut all = self.inner.lock().unwrap();
            let running = all
                .values()
                .filter(|e| e.job.lock().unwrap().state.is_running())
                .count();
            if running >= MAX_RUNNING {
                return Err(format!(
                    "{MAX_RUNNING} jobs are running already; wait for one to end or stop one with {CANCEL}"
                ));
            }
            // Room for one more: forget the oldest finished jobs.
            while all.len() >= MAX_KEPT {
                let oldest = all
                    .iter()
                    .filter_map(|(k, e)| e.job.lock().unwrap().ended.map(|t| (t, k.clone())))
                    .min();
                match oldest {
                    Some((_, k)) => {
                        all.remove(&k);
                    }
                    None => break,
                }
            }
        }
        let mut cmd = Command::new(&shell);
        cmd.arg("-c")
            .arg(command)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Its own group: a stop reaches everything it started, and a
            // signal to vrelay's group does not.
            .process_group(0);
        let now = (self.clock)();
        let mut job = Job {
            id: id.clone(),
            command: command.to_string(),
            shell: shell.clone(),
            pid: 0,
            started: now,
            ended: None,
            state: State::Running,
            stopping: None,
            reaped: false,
            out: Output::default(),
        };
        let spawned = cmd.spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                job.state = State::FailedToStart(format!("could not start {shell}: {e}"));
                job.ended = Some(now);
                let entry = Arc::new(Entry {
                    job: Mutex::new(job),
                    changed: Notify::new(),
                });
                self.inner.lock().unwrap().insert(id.clone(), entry);
                return Ok(id);
            }
        };
        job.pid = child.id() as i32;
        let entry = Arc::new(Entry {
            job: Mutex::new(job),
            changed: Notify::new(),
        });
        self.inner.lock().unwrap().insert(id.clone(), entry.clone());

        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        for pipe in [
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let e = entry.clone();
            let tx = done_tx.clone();
            std::thread::spawn(move || {
                pump(pipe, &e);
                let _ = tx.send(());
            });
        }
        drop(done_tx);
        let e = entry.clone();
        let clock = self.clock.clone();
        std::thread::spawn(move || {
            let status = child.wait();
            e.job.lock().unwrap().reaped = true;
            // The rest of its output, unless something it left behind holds
            // the pipes open.
            let until = Instant::now() + DRAIN_GRACE;
            for _ in 0..2 {
                let left = until.saturating_duration_since(Instant::now());
                if done_rx.recv_timeout(left).is_err() {
                    break;
                }
            }
            let mut j = e.job.lock().unwrap();
            j.state = match (&j.stopping, status) {
                (Some(why), _) => State::Stopped(why.clone()),
                (None, Ok(s)) => match (s.code(), s.signal()) {
                    (Some(c), _) => State::Exited(c),
                    (None, Some(sig)) => State::Signalled(sig),
                    (None, None) => State::Exited(-1),
                },
                (None, Err(err)) => State::Stopped(format!("could not wait for it: {err}")),
            };
            j.ended = Some(clock());
            drop(j);
            e.changed.notify_waiters();
        });
        Ok(id)
    }

    /// Waits until job `id` has output past `offset`, or has ended, or
    /// `until`. Unknown jobs return at once.
    pub async fn wait(&self, id: &str, offset: u64, until: Instant) {
        let Some(e) = self.get(id) else { return };
        loop {
            let notified = e.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let j = e.job.lock().unwrap();
                if !j.state.is_running() || j.out.total() > offset {
                    return;
                }
            }
            if tokio::time::timeout_at(tokio::time::Instant::from_std(until), notified)
                .await
                .is_err()
            {
                return;
            }
        }
    }

    /// Job `id`'s state and output from `offset`, as the tool returns it.
    pub fn report(&self, id: &str, offset: u64) -> Option<BridgeOutput> {
        let e = self.get(id)?;
        let j = e.job.lock().unwrap();
        let (from, bytes) = j.out.read(offset, MAX_READ);
        let next = from + bytes.len() as u64;
        let mut head = summary(&j);
        head["offset"] = json!(from);
        head["next_offset"] = json!(next);
        head["more_output"] = json!(next < j.out.total());
        head["output_dropped_before"] = json!(j.out.dropped);
        if offset < from {
            head["note"] = json!(format!(
                "bytes {offset} to {from} are no longer kept (only the last {BUFFER_CAP} are); read from {from}"
            ));
        }
        Some(two_part(head, String::from_utf8_lossy(&bytes).into_owned()))
    }

    /// Every job, newest first.
    pub fn list(&self) -> Vec<Value> {
        let all: Vec<Arc<Entry>> = self.inner.lock().unwrap().values().cloned().collect();
        let mut out: Vec<(u64, Value)> = all
            .iter()
            .map(|e| {
                let j = e.job.lock().unwrap();
                (j.started, summary(&j))
            })
            .collect();
        out.sort_by_key(|x| std::cmp::Reverse(x.0));
        out.into_iter().map(|(_, v)| v).collect()
    }

    /// Asks job `id` to stop (SIGTERM to its group, SIGKILL after
    /// [`STOP_GRACE`]) and waits for it, until `until` at most. False for an
    /// unknown job.
    pub async fn cancel(&self, id: &str, until: Instant) -> bool {
        let Some(e) = self.get(id) else { return false };
        if request_stop(&e, "stopped with job_cancel") {
            let grace = (Instant::now() + STOP_GRACE).min(until);
            self.wait_ended(&e, grace).await;
            let still = e.job.lock().unwrap().state.is_running();
            if still {
                signal_group(&e, libc::SIGKILL);
                self.wait_ended(&e, until).await;
            }
        }
        true
    }

    async fn wait_ended(&self, e: &Entry, until: Instant) {
        loop {
            let notified = e.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if !e.job.lock().unwrap().state.is_running() {
                return;
            }
            if tokio::time::timeout_at(tokio::time::Instant::from_std(until), notified)
                .await
                .is_err()
            {
                return;
            }
        }
    }

    /// Kills every running job's process group now (vrelay is stopping).
    pub fn kill_all_now(&self) {
        let all: Vec<Arc<Entry>> = self.inner.lock().unwrap().values().cloned().collect();
        for e in all {
            let mut j = e.job.lock().unwrap();
            if j.state.is_running() {
                j.stopping.get_or_insert_with(|| "vrelay stopped".into());
                drop(j);
                signal_group(&e, libc::SIGKILL);
            }
        }
    }

    /// Runs one job tool. `None`: not started, as `wanted` said no.
    pub async fn run(
        &self,
        tool: &str,
        args: &Value,
        deadline: Instant,
        wanted: StillWanted,
    ) -> Option<BridgeOutput> {
        self.sweep();
        let latest = deadline
            .checked_sub(DEADLINE_MARGIN)
            .unwrap_or(deadline)
            .max(Instant::now());
        let wait_until = |secs: u64| (Instant::now() + Duration::from_secs(secs)).min(latest);
        Some(match tool {
            START => {
                let command = match args.get("command").and_then(Value::as_str) {
                    Some(c) if !c.trim().is_empty() => c,
                    _ => return Some(BridgeOutput::error("command is required")),
                };
                let shell = match args.get("shell") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) if !s.is_empty() => Some(s.as_str()),
                    _ => return Some(BridgeOutput::error("shell must be a program's path")),
                };
                let wait = match wait_arg(args, DEFAULT_START_WAIT_SECS) {
                    Ok(w) => w,
                    Err(e) => return Some(BridgeOutput::error(e)),
                };
                // The last word on whether it still runs: a cancel or a drop
                // while the dialog was open means it never starts.
                if !wanted() {
                    return None;
                }
                match self.start(command, shell) {
                    Ok(id) => {
                        if wait > 0 {
                            self.wait_ended_or(&id, wait_until(wait)).await;
                        }
                        self.report(&id, 0)
                            .unwrap_or_else(|| BridgeOutput::error(UNKNOWN_JOB))
                    }
                    Err(e) => BridgeOutput::error(e),
                }
            }
            OUTPUT => {
                let Some(id) = args.get("job_id").and_then(Value::as_str) else {
                    return Some(BridgeOutput::error("job_id is required"));
                };
                let offset = match args.get("offset") {
                    None | Some(Value::Null) => 0,
                    Some(v) => match v.as_u64() {
                        Some(n) => n,
                        None => {
                            return Some(BridgeOutput::error(
                                "offset must be a whole number of bytes, 0 or more",
                            ))
                        }
                    },
                };
                let wait = match wait_arg(args, 0) {
                    Ok(w) => w,
                    Err(e) => return Some(BridgeOutput::error(e)),
                };
                if !wanted() {
                    return None;
                }
                if wait > 0 {
                    self.wait(id, offset, wait_until(wait)).await;
                }
                self.report(id, offset)
                    .unwrap_or_else(|| BridgeOutput::error(UNKNOWN_JOB))
            }
            LIST => {
                if !wanted() {
                    return None;
                }
                let jobs = self.list();
                let text =
                    serde_json::to_string_pretty(&json!({ "jobs": jobs })).unwrap_or_default();
                BridgeOutput {
                    content: json!([{"type": "text", "text": text}]),
                    is_error: false,
                    truncated: false,
                    structured_content: None,
                    meta: None,
                }
            }
            CANCEL => {
                let Some(id) = args.get("job_id").and_then(Value::as_str) else {
                    return Some(BridgeOutput::error("job_id is required"));
                };
                if !wanted() {
                    return None;
                }
                if !self.cancel(id, latest).await {
                    return Some(BridgeOutput::error(UNKNOWN_JOB));
                }
                let total = self
                    .get(id)
                    .map(|e| e.job.lock().unwrap().out.total())
                    .unwrap_or(0);
                // The state, and the last of its output.
                self.report(id, total.saturating_sub(4096))
                    .unwrap_or_else(|| BridgeOutput::error(UNKNOWN_JOB))
            }
            _ => refused(tool),
        })
    }

    /// Like [`wait`](Self::wait) for "ended" only.
    async fn wait_ended_or(&self, id: &str, until: Instant) {
        if let Some(e) = self.get(id) {
            self.wait_ended(&e, until).await;
        }
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        // The last handle: nothing could read these jobs any more.
        if Arc::strong_count(&self.inner) == 1 {
            self.kill_all_now();
        }
    }
}

/// Marks `e` as being stopped for `why` and sends SIGTERM to its group.
/// False if it was not running.
fn request_stop(e: &Entry, why: &str) -> bool {
    let mut j = e.job.lock().unwrap();
    if !j.state.is_running() {
        return false;
    }
    j.stopping.get_or_insert_with(|| why.to_string());
    drop(j);
    signal_group(e, libc::SIGTERM);
    true
}

fn signal_group(e: &Entry, sig: i32) {
    let j = e.job.lock().unwrap();
    // Only until reaped: after that the group id may be someone else's.
    if j.pid > 0 && !j.reaped {
        // SAFETY: kill(2) with a negative pid signals that process group.
        unsafe {
            libc::kill(-j.pid, sig);
        }
    }
}

/// Reads `pipe` into the job's output until it closes.
fn pump(mut pipe: Box<dyn Read + Send>, e: &Entry) {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                e.job.lock().unwrap().out.push(&buf[..n]);
                e.changed.notify_waiters();
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// `j_` and 16 lowercase hex characters, from the system's random source.
fn new_id() -> String {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 8];
    if ring::rand::SystemRandom::new().fill(&mut b).is_err() {
        // Never in practice; still unique within this process.
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        b = n.to_le_bytes();
    }
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("j_{hex}")
}

fn summary(j: &Job) -> Value {
    let mut v = json!({
        "job_id": j.id,
        "command": j.command,
        "shell": j.shell,
        "state": j.state.name(),
        "started_unix": j.started,
        "ended_unix": j.ended,
        "output_bytes": j.out.total(),
    });
    match &j.state {
        State::Exited(c) => v["exit_code"] = json!(c),
        State::Signalled(s) => v["signal"] = json!(s),
        State::Stopped(why) | State::FailedToStart(why) => v["reason"] = json!(why),
        State::Running => {}
    }
    v
}

/// A JSON summary, then the output as its own text.
fn two_part(head: Value, output: String) -> BridgeOutput {
    let head = serde_json::to_string_pretty(&head).unwrap_or_default();
    BridgeOutput {
        content: json!([
            {"type": "text", "text": head},
            {"type": "text", "text": output},
        ]),
        is_error: false,
        truncated: false,
        structured_content: None,
        meta: None,
    }
}

fn wait_arg(args: &Value, default: u64) -> Result<u64, String> {
    match args.get("wait_seconds") {
        None | Some(Value::Null) => Ok(default),
        Some(v) => match v.as_u64() {
            Some(n) if n <= MAX_WAIT_SECS => Ok(n),
            _ => Err(format!(
                "wait_seconds must be a whole number from 0 to {MAX_WAIT_SECS}"
            )),
        },
    }
}

fn refused(name: &str) -> BridgeOutput {
    BridgeOutput::error(format!(
        "{name} is not a job tool; the job tools are {}",
        TOOLS.join(", ")
    ))
}

/// The tool definitions the relay sees.
pub fn tool_defs() -> Vec<ToolDef> {
    let wait = |default: u64, what: &str| {
        json!({
            "type": "integer",
            "minimum": 0,
            "maximum": MAX_WAIT_SECS,
            "description": format!("Seconds to wait for {what} before answering (default {default}).")
        })
    };
    let id = json!({"type": "string", "description": "The id job_start returned (j_ and 16 hex characters)."});
    vec![
        ToolDef {
            name: START.into(),
            description: format!(
                "Start a terminal command in the background on this Mac and get a job id back at once. \
                 Use it for anything that may take more than a minute (builds, updates, downloads). \
                 It runs inside vrelay, so it keeps running, and keeps its output, if the relay \
                 connection drops; read it with {OUTPUT}. Asks first exactly as start_process does. \
                 stdin is closed; for an interactive program use start_process. Stops when vrelay \
                 stops, or after {} hours.",
                MAX_RUNTIME_SECS / 3600
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "The command line, run with `<shell> -c`."},
                    "shell": {"type": "string", "description": "The shell's path (default: your login shell)."},
                    "wait_seconds": wait(DEFAULT_START_WAIT_SECS, "it to finish"),
                },
                "required": ["command"],
                "additionalProperties": false
            }),
            ..Default::default()
        },
        ToolDef {
            name: OUTPUT.into(),
            description: format!(
                "A background job's state (running, exited with its exit code, stopped) and its \
                 output from a byte offset. Pass the next_offset from the last answer to get only \
                 new output; reading the same offset again gives the same bytes, so a retry after \
                 a dropped connection loses nothing. At most {} KiB per answer; the last {} KiB of \
                 output are kept.",
                MAX_READ / 1024,
                BUFFER_CAP / 1024
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "job_id": id.clone(),
                    "offset": {"type": "integer", "minimum": 0, "description": "Byte offset to read from (default 0)."},
                    "wait_seconds": wait(0, "new output or the end"),
                },
                "required": ["job_id"],
                "additionalProperties": false
            }),
            ..Default::default()
        },
        ToolDef {
            name: LIST.into(),
            description: format!(
                "This Mac's background jobs, newest first: id, command, state, exit code and \
                 output size. Finished jobs are listed for {} minutes.",
                KEEP_FINISHED_SECS / 60
            ),
            input_schema: json!({"type": "object", "properties": {}, "additionalProperties": false}),
            ..Default::default()
        },
        ToolDef {
            name: CANCEL.into(),
            description: format!(
                "Stop a background job and everything it started (SIGTERM, then SIGKILL after {} s).",
                STOP_GRACE.as_secs()
            ),
            input_schema: json!({
                "type": "object",
                "properties": {"job_id": id},
                "required": ["job_id"],
                "additionalProperties": false
            }),
            ..Default::default()
        },
    ]
}

/// The tools of `inner` and the job tools, as one list.
pub struct WithJobs<T> {
    inner: Arc<T>,
    jobs: Jobs,
}

impl<T> WithJobs<T> {
    pub fn new(inner: Arc<T>, jobs: Jobs) -> WithJobs<T> {
        WithJobs { inner, jobs }
    }
}

impl<T: Tools> Tools for WithJobs<T> {
    async fn list(&self) -> Vec<ToolDef> {
        // A tool from the other side with the prefix would be routed here.
        let mut all: Vec<ToolDef> = self
            .inner
            .list()
            .await
            .into_iter()
            .filter(|t| !t.name.starts_with(PREFIX))
            .collect();
        all.extend(tool_defs());
        all
    }

    fn call(
        &self,
        tool: &str,
        args: Value,
        deadline: Instant,
        wanted: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        let tool = tool.to_string();
        async move {
            if !tool.starts_with(PREFIX) {
                return self.inner.call(&tool, args, deadline, wanted).await;
            }
            if !TOOLS.contains(&tool.as_str()) {
                return Some(refused(&tool));
            }
            self.jobs.run(&tool, &args, deadline, wanted).await
        }
    }

    fn read_resource(
        &self,
        uri: &str,
        deadline: Instant,
    ) -> impl Future<Output = std::result::Result<Value, String>> + Send {
        self.inner.read_resource(uri, deadline)
    }
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
