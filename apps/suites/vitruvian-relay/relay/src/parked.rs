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

//! Calls that outlive the AI app's wait. Claude gives up on a `tools/call`
//! after about 15 s and sends the same call again; an approval dialog can
//! take longer than that. So a call runs on its own task, not inside the
//! HTTP request, and this table is how a request finds it again:
//!
//! - an identical request (same person, device, tool and arguments) while
//!   the call is open, or finished but not yet handed to anyone, joins it
//!   instead of starting a second one;
//! - a request id given out with the "waiting" or "still running" reply
//!   (the `call_id`) lets the person fetch the result with the relay's
//!   `get_tool_result` tool (or the older `check_request`).
//!
//! Every call is entered here as it starts (so a retry can find it), and
//! leaves again when its answer is handed over, unless it was parked: its
//! request went away, or its id was given out. Parked results are kept for
//! `result_ttl` after they finish, then dropped; a result a panel asked the
//! relay to keep (`keep_tool_result`) for `kept_ttl`, within the caps below.
//! The sweeper wakes at the next expiry (and at least every second while
//! anything is held), so nothing outlives its time by more than that.
//!
//! Memory is bounded per person and across the relay ([`Limits`]): a
//! person over their cap loses their own oldest results (those already
//! handed over first), never anyone else's; past the relay-wide ceiling a
//! newly finished result is simply not held (a request still waiting on it
//! gets it as usual; a later `get_tool_result` hears it is no longer
//! available).
//!
//! A cancel stops a call only when no other request is on it and nobody
//! asked to keep it: cancelling a request that joined a backgrounded call
//! that was not kept (`keep_tool_result`) still stops that call; one that
//! was kept goes on, and the cancelled request only lets go.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::Duration;

use ring::digest;
use serde_json::Value;
use tokio::sync::watch;
use tokio::task::AbortHandle;
// The clock tokio's timers read: the call path's `sleep_until` takes it.
use tokio::time::Instant;
use vitruvian_relay_protocol::{Call, CallResult, MAX_FRAME_BYTES};

use crate::random_id;
use crate::registry::{CallError, Registry};

/// What a call came to: the device's result, or why there is none.
pub type Outcome = Result<CallResult, CallError>;

/// The text for a request id that is unknown, expired or someone else's.
/// One text for all three, so an id says nothing about whose it is.
pub const UNKNOWN_REQUEST: &str =
    "That request has finished or expired. Send the original request again.";

/// How long a request waits for a computer's call before it answers "still
/// running" with the call's id (`get_tool_result` fetches the result). Under
/// the ~15 s after which Claude gives up on a call and sends it again, and
/// above the approval reply (10 s), so a dialog that opens in time keeps its
/// own reply.
pub const BACKGROUND_REPLY_SECS: u64 = 12;
// Checked as the relay is built: above the approval reply, under Claude's ~15 s.
const _: () = assert!(
    BACKGROUND_REPLY_SECS > vitruvian_relay_protocol::APPROVAL_REPLY_SECS
        && BACKGROUND_REPLY_SECS < 15
);

/// How long a result a panel asked the relay to keep (`keep_tool_result`)
/// stays after the call finished, instead of `PARKED_RESULT_SECS`.
pub const KEPT_RESULT_SECS: u64 = 1800;

/// Most results one person can have kept for the longer time at once. A
/// panel keeps the result of something the person ran from it by hand; ten
/// within half an hour is plenty, and the cap stops a loop from piling them
/// up.
pub const MAX_KEPT_PER_PERSON: usize = 10;

/// Most bytes of kept results one person can hold: two results of the
/// largest size a computer can send ([`MAX_FRAME_BYTES`], 4 MiB).
pub const MAX_KEPT_BYTES_PER_PERSON: usize = 2 * MAX_FRAME_BYTES;

/// Most bytes of kept results across everyone: a quarter of the relay pod's
/// 128 MiB memory limit (deploy/chart/values.yaml; the gitops values do not
/// change it, and there is one replica), so kept results can never starve
/// the calls themselves. Past it a keep is refused; nobody else's result is
/// ever dropped to make room.
pub const MAX_KEPT_BYTES: usize = 32 * 1024 * 1024;

/// What a kept call still running counts as until it finishes, when its real
/// size is checked against the caps (and its keep let go if it is over).
/// Small, so a few long panel runs do not use up the room on a guess.
pub const RUNNING_KEEP_RESERVE: usize = 64 * 1024;

/// Most bytes of ordinary held results (finished, not kept by a panel) one
/// person can have: four of the largest results. Past it their own oldest
/// go, those already handed over first.
pub const MAX_PARKED_BYTES_PER_PERSON: usize = 4 * MAX_FRAME_BYTES;

/// Most bytes of ordinary held results across everyone: another quarter of
/// the pod's 128 MiB. With the kept results' quarter, held content stays
/// under half the pod, leaving the rest for calls in flight and the relay
/// itself. Past it a newly finished result is not held.
pub const MAX_PARKED_BYTES: usize = 32 * 1024 * 1024;

/// What `get_tool_result` says of a call whose result the relay did not
/// hold (its room was full) or let go (the person was over their cap).
pub const NO_LONGER_AVAILABLE: &str =
    "That call's result is no longer available. Send the original call again if you still need it.";

/// The memory caps (production: the constants above; tests: smaller).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub kept_per_person: usize,
    pub kept_bytes_per_person: usize,
    pub kept_bytes: usize,
    pub running_keep_reserve: usize,
    pub parked_bytes_per_person: usize,
    pub parked_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            kept_per_person: MAX_KEPT_PER_PERSON,
            kept_bytes_per_person: MAX_KEPT_BYTES_PER_PERSON,
            kept_bytes: MAX_KEPT_BYTES,
            running_keep_reserve: RUNNING_KEEP_RESERVE,
            parked_bytes_per_person: MAX_PARKED_BYTES_PER_PERSON,
            parked_bytes: MAX_PARKED_BYTES,
        }
    }
}

/// The longest the sweeper sleeps while anything is held.
const SWEEP_AT_MOST_EVERY: Duration = Duration::from_secs(1);

/// What a keep is refused with. Plain words, and what to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepRefused {
    /// The id is unknown, expired or someone else's (the caller says
    /// [`UNKNOWN_REQUEST`]).
    Unknown,
    /// The person already has [`MAX_KEPT_PER_PERSON`] kept.
    TooMany,
    /// It would take the person past [`MAX_KEPT_BYTES_PER_PERSON`].
    TooBigForYou,
    /// It would take the relay past [`MAX_KEPT_BYTES`].
    RelayFull,
    /// The relay no longer holds the result ([`NO_LONGER_AVAILABLE`]).
    Gone,
}

impl KeepRefused {
    pub fn message(self) -> &'static str {
        match self {
            KeepRefused::Unknown => UNKNOWN_REQUEST,
            KeepRefused::TooMany => "Keeping this result is not available right now: you already have 10 results kept, the most for one person. One frees up 30 minutes after it finished.",
            KeepRefused::TooBigForYou => "Keeping this result is not available right now: your kept results already take the room one person has (8 MiB). One frees up 30 minutes after it finished.",
            KeepRefused::RelayFull => "Keeping this result is not available right now. Try again in a few minutes; until then it is held for the usual 5 minutes.",
            KeepRefused::Gone => NO_LONGER_AVAILABLE,
        }
    }
}

/// Identifies "the same call again": a hash of the person, the device, the
/// tool and the arguments (keys sorted, so key order does not matter).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RejoinKey([u8; 32]);

impl RejoinKey {
    pub fn new(subject: &str, device_id: &str, tool: &str, arguments: &Value) -> Self {
        let mut ctx = digest::Context::new(&digest::SHA256);
        // Each part length-prefixed: no choice of parts can read as another.
        for part in [subject, device_id, tool, &canonical_json(arguments)] {
            ctx.update(&(part.len() as u64).to_be_bytes());
            ctx.update(part.as_bytes());
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(ctx.finish().as_ref());
        RejoinKey(key)
    }
}

/// `v` as JSON text with every object's keys in sorted order, recursively.
pub fn canonical_json(v: &Value) -> String {
    fn write(v: &Value, out: &mut String) {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                out.push('{');
                for (i, k) in keys.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String(k.clone()).to_string());
                    out.push(':');
                    write(&m[k], out);
                }
                out.push('}');
            }
            Value::Array(a) => {
                out.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(x, out);
                }
                out.push(']');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut out = String::new();
    write(v, &mut out);
    out
}

/// `r_` and 16 lowercase hex characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestId(String);

impl RequestId {
    fn mint() -> Self {
        RequestId(format!("r_{}", &random_id()[..16]))
    }

    /// An id as a caller wrote it (not checked: an unknown one is simply
    /// not in the table).
    pub fn parse(s: &str) -> Self {
        RequestId(s.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A result's size as JSON text: its content plus the `structuredContent`
/// and `_meta` it carries.
pub fn result_bytes(r: &CallResult) -> usize {
    let len = |v: &serde_json::Value| v.to_string().len();
    len(&r.content) + r.structured_content.as_ref().map_or(0, len) + r.meta.as_ref().map_or(0, len)
}

/// How a call ended, and when.
#[derive(Debug)]
pub struct Finished {
    pub result: Outcome,
    pub at: Instant,
    /// The result's size as JSON text (0 for a failure): what a kept result
    /// counts against the caps. Measured once, as the call ends.
    pub bytes: usize,
}

impl Finished {
    fn new(result: Outcome) -> Self {
        let bytes = result.as_ref().map_or(0, result_bytes);
        Finished {
            result,
            at: Instant::now(),
            bytes,
        }
    }
}

struct Inner {
    request_id: OnceLock<RequestId>,
    /// The tool called (as the call was sent), for the list of held calls.
    tool: String,
    approval: watch::Receiver<bool>,
    done: watch::Receiver<Option<Arc<Finished>>>,
    /// Requests waiting on the call right now.
    attached: AtomicUsize,
    /// Stops the call's task; none for a stand-in ([`CallHandle::stand_in`]).
    abort: Option<AbortHandle>,
}

/// A call running on its own task. Cheap to clone; every clone is the same
/// call.
#[derive(Clone)]
pub struct CallHandle {
    inner: Arc<Inner>,
}

impl CallHandle {
    /// Starts `call` on `device_id`, on a task of its own: the request that
    /// started it can go away and the call carries on. One request is
    /// attached to it.
    pub fn start(registry: &Registry, device_id: &str, call: Call) -> CallHandle {
        let (approval_tx, approval) = watch::channel(false);
        let (done_tx, done) = watch::channel(None);
        let (registry, device_id) = (registry.clone(), device_id.to_string());
        let tool = call.tool.clone();
        let task = tokio::spawn(async move {
            let result = registry
                .call_watching(&device_id, call, Some(approval_tx))
                .await;
            let _ = done_tx.send(Some(Arc::new(Finished::new(result))));
        });
        CallHandle {
            inner: Arc::new(Inner {
                request_id: OnceLock::new(),
                tool,
                approval,
                done,
                attached: AtomicUsize::new(1),
                abort: Some(task.abort_handle()),
            }),
        }
    }

    /// What the table keeps of a call once it lets go of its result: the
    /// same id, tool and end time, an empty failure in place of the content
    /// (so nothing big stays in memory through the table), and nothing to
    /// stop. A request still holding the call's own handle still gets the
    /// real result.
    fn stand_in(&self, at: Instant) -> CallHandle {
        let request_id = OnceLock::new();
        if let Some(id) = self.request_id() {
            let _ = request_id.set(id.clone());
        }
        let (_, approval) = watch::channel(self.approval_reported());
        let (_, done) = watch::channel(Some(Arc::new(Finished {
            result: Err(CallError::Disconnected),
            at,
            bytes: 0,
        })));
        CallHandle {
            inner: Arc::new(Inner {
                request_id,
                tool: self.inner.tool.clone(),
                approval,
                done,
                attached: AtomicUsize::new(0),
                abort: None,
            }),
        }
    }

    /// The id given when the call was parked.
    pub fn request_id(&self) -> Option<&RequestId> {
        self.inner.request_id.get()
    }

    /// Resolves when the call has ended.
    pub async fn finished(&self) -> Arc<Finished> {
        let mut rx = self.inner.done.clone();
        let seen = rx
            .wait_for(|v| v.is_some())
            .await
            .ok()
            .and_then(|v| v.clone());
        seen.unwrap_or_else(|| {
            // The task ended without an answer: it was stopped.
            Arc::new(Finished::new(Err(CallError::Disconnected)))
        })
    }

    /// Resolves when the device reports an approval dialog open for the
    /// call; never, for a call that ends without one.
    pub async fn approval_open(&self) {
        let mut rx = self.inner.approval.clone();
        let open = rx.wait_for(|open| *open).await.is_ok();
        if !open {
            std::future::pending::<()>().await;
        }
    }

    /// Whether the device has reported an approval dialog open for the
    /// call. A call that never has is not waiting for the person.
    pub fn approval_reported(&self) -> bool {
        *self.inner.approval.borrow()
    }

    /// The call's end, if it has ended.
    pub fn peek(&self) -> Option<Arc<Finished>> {
        self.inner.done.borrow().clone()
    }

    fn attach(&self) {
        self.inner.attached.fetch_add(1, Ordering::SeqCst);
    }

    /// A request stops waiting and leaves the call running. The count
    /// of requests still attached.
    pub fn detach(&self) -> usize {
        self.inner
            .attached
            .fetch_sub(1, Ordering::SeqCst)
            .saturating_sub(1)
    }

    /// Stops the call (the device is told to cancel it).
    fn stop(&self) {
        if let Some(abort) = &self.inner.abort {
            abort.abort();
        }
    }
}

struct Entry {
    subject: String,
    device_id: String,
    key: RejoinKey,
    handle: CallHandle,
    /// When the call was made.
    started_at: Instant,
    /// Its request went away, or its id was given out: it stays until its
    /// result expires, even once delivered.
    kept: bool,
    /// A panel asked for it to be kept (`keep_tool_result`): it stays for
    /// `kept_ttl` after it finished rather than `result_ttl`, and counts
    /// against the caps on kept results.
    kept_long: bool,
    delivered: bool,
    /// It finished and was counted against the caps ([`Table::settle`]).
    settled: bool,
    /// The relay let go of its result (no room); `handle` is a stand-in.
    dropped: bool,
}

impl Entry {
    /// What the entry counts against the caps on kept results: its result's
    /// size once it has one, a small reserve until then.
    fn reserved_bytes(&self, limits: &Limits) -> usize {
        self.handle
            .peek()
            .map_or(limits.running_keep_reserve, |f| f.bytes)
    }

    /// An ordinary held result: finished and counted, not kept by a panel,
    /// not let go. What the parked caps count.
    fn holds_content(&self) -> bool {
        self.settled && !self.dropped && !self.kept_long
    }

    fn finished_at(&self) -> Option<Instant> {
        self.handle.peek().map(|f| f.at)
    }
}

/// Where a held call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldState {
    Running,
    WaitingForApproval,
    Finished,
    FinishedWithError,
    /// Finished, and the relay let go of its result ([`NO_LONGER_AVAILABLE`]).
    NoLongerAvailable,
}

impl HeldState {
    pub fn label(self) -> &'static str {
        match self {
            HeldState::Running => "running",
            HeldState::WaitingForApproval => "waiting_for_approval",
            HeldState::Finished => "finished",
            HeldState::FinishedWithError => "finished_with_error",
            HeldState::NoLongerAvailable => "no_longer_available",
        }
    }
}

/// One call the relay is holding for a person, as `list_remote_tool_calls`
/// shows it: never its arguments or its result.
#[derive(Debug, Clone)]
pub struct Held {
    pub id: RequestId,
    pub device_id: String,
    pub tool: String,
    pub state: HeldState,
    pub started_at: Instant,
    /// A panel asked for it to be kept for the longer time.
    pub kept_long: bool,
}

#[derive(Default)]
struct Table {
    by_id: HashMap<RequestId, Entry>,
    /// The newest call for each key.
    by_key: HashMap<RejoinKey, RequestId>,
}

impl Table {
    fn remove(&mut self, id: &RequestId) {
        if let Some(e) = self.by_id.remove(id) {
            if self.by_key.get(&e.key) == Some(id) {
                self.by_key.remove(&e.key);
            }
        }
    }

    /// Drops results that have been kept past `ttl` (`kept_ttl` for the ones
    /// a panel asked to keep).
    fn sweep(&mut self, now: Instant, ttl: Duration, kept_ttl: Duration) {
        let expired: Vec<RequestId> = self
            .by_id
            .iter()
            .filter(|(_, e)| {
                let ttl = if e.kept_long { kept_ttl } else { ttl };
                e.handle
                    .peek()
                    .is_some_and(|f| now.saturating_duration_since(f.at) >= ttl)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.remove(&id);
        }
    }

    /// When the next result is due to go, if any is held.
    fn next_expiry(&self, ttl: Duration, kept_ttl: Duration) -> Option<Instant> {
        self.by_id
            .values()
            .filter_map(|e| {
                let ttl = if e.kept_long { kept_ttl } else { ttl };
                e.finished_at().map(|at| at + ttl)
            })
            .min()
    }

    /// Counts every call that finished since the last time against the
    /// caps, oldest first:
    ///
    /// 1. a kept one whose real size takes its person or the relay past the
    ///    kept caps loses its keep (and is held the usual time);
    /// 2. a person over [`Limits::parked_bytes_per_person`] loses their own
    ///    oldest results, those already handed over first, then the rest;
    /// 3. past [`Limits::parked_bytes`] across everyone, the new result is
    ///    not held. Nobody else's is let go to make room.
    fn settle(&mut self, limits: &Limits) {
        let mut fresh: Vec<(Instant, RequestId)> = self
            .by_id
            .iter()
            .filter(|(_, e)| !e.settled)
            .filter_map(|(id, e)| e.finished_at().map(|at| (at, id.clone())))
            .collect();
        fresh.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1 .0.cmp(&b.1 .0)));
        for (_, id) in fresh {
            let Some(e) = self.by_id.get(&id) else {
                continue;
            };
            let (subject, bytes, kept_long) =
                (e.subject.clone(), e.reserved_bytes(limits), e.kept_long);
            if kept_long {
                let (mut theirs, mut all) = (0, 0);
                for (other_id, o) in &self.by_id {
                    if o.kept_long && *other_id != id {
                        // In finish order: a peer counted already is at its
                        // real size; one still to be counted (even if it
                        // ended a moment later) at the running reserve, so
                        // the call that ended first is judged first.
                        let b = if o.settled {
                            o.reserved_bytes(limits)
                        } else {
                            limits.running_keep_reserve
                        };
                        all += b;
                        if o.subject == subject {
                            theirs += b;
                        }
                    }
                }
                if theirs + bytes > limits.kept_bytes_per_person || all + bytes > limits.kept_bytes
                {
                    self.by_id.get_mut(&id).expect("looked up above").kept_long = false;
                }
            }
            let e = self.by_id.get_mut(&id).expect("looked up above");
            e.settled = true;
            if e.kept_long {
                continue;
            }
            // 2. The person's own, oldest handed-over first. This one is a
            // candidate too once it has been handed over (a request already
            // has it, so nothing is lost); never while a request may still
            // be waiting for it.
            loop {
                let theirs: Vec<(&RequestId, &Entry)> = self
                    .by_id
                    .iter()
                    .filter(|(_, o)| o.subject == subject && o.holds_content())
                    .collect();
                let total: usize = theirs.iter().map(|(_, o)| o.reserved_bytes(limits)).sum();
                if total <= limits.parked_bytes_per_person {
                    break;
                }
                let victim = theirs
                    .iter()
                    .filter(|(vid, o)| **vid != id || o.delivered)
                    .min_by_key(|(vid, o)| (!o.delivered, o.finished_at(), vid.0.clone()))
                    .map(|(vid, _)| (*vid).clone());
                match victim {
                    Some(v) => self.let_go(&v),
                    None => break,
                }
            }
            // 3. The relay's ceiling: this one is not held.
            let all: usize = self
                .by_id
                .values()
                .filter(|o| o.holds_content())
                .map(|o| o.reserved_bytes(limits))
                .sum();
            if all > limits.parked_bytes {
                self.let_go(&id);
            }
        }
    }

    /// Lets go of an entry's result: the entry stays (so its owner hears
    /// "no longer available", not "unknown") with a stand-in for the call.
    fn let_go(&mut self, id: &RequestId) {
        if let Some(e) = self.by_id.get_mut(id) {
            let at = e.finished_at().unwrap_or_else(Instant::now);
            e.handle = e.handle.stand_in(at);
            e.dropped = true;
            e.kept_long = false;
        }
    }

    fn insert(
        &mut self,
        key: RejoinKey,
        subject: &str,
        device_id: &str,
        handle: CallHandle,
    ) -> RequestId {
        let id = RequestId::mint();
        let _ = handle.inner.request_id.set(id.clone());
        self.by_key.insert(key.clone(), id.clone());
        self.by_id.insert(
            id.clone(),
            Entry {
                subject: subject.to_string(),
                device_id: device_id.to_string(),
                key,
                handle,
                started_at: Instant::now(),
                kept: false,
                kept_long: false,
                delivered: false,
                settled: false,
                dropped: false,
            },
        );
        id
    }

    /// The call a request with `key` joins, if there is one: not yet handed
    /// over, inside the window, and not a call that failed before the
    /// device answered (a retry should try again, not hear the failure
    /// twice).
    fn rejoinable(&self, key: &RejoinKey, now: Instant, window: Duration) -> Option<&Entry> {
        let e = self.by_id.get(self.by_key.get(key)?)?;
        let fresh = now.saturating_duration_since(e.started_at) < window;
        let usable = !e.dropped && e.handle.peek().is_none_or(|f| f.result.is_ok());
        (!e.delivered && fresh && usable).then_some(e)
    }
}

/// A request id that is the caller's (see [`ParkedCalls::owned`]).
///
/// Only `ParkedCalls::find` may build one, after the ownership check:
/// [`ParkedCalls::wait_for`] hands over the result without asking who is
/// asking, so a hand-made `Owned` would skip the check. The fields are
/// private to this module for that reason; keep it that way.
pub struct Owned {
    pub id: RequestId,
    /// The device the request was made on.
    pub device_id: String,
    /// When the call was made.
    pub started_at: Instant,
    /// The relay let go of its result ([`NO_LONGER_AVAILABLE`]).
    pub dropped: bool,
    handle: CallHandle,
}

impl Owned {
    pub fn handle(&self) -> &CallHandle {
        &self.handle
    }
}

/// A result on its way to the AI app. It counts as handed over (never
/// joined again, and dropped from the table unless parked) only when
/// [`Delivery::commit`] is called, which the HTTP layer does once the
/// response carrying it has been written out. A response that never gets
/// that far (the AI app is gone) is dropped uncommitted, and the result stays
/// for the app's retry.
pub struct Delivery {
    parked: ParkedCalls,
    id: RequestId,
}

impl Delivery {
    pub fn commit(self) {
        self.parked.mark_delivered(&self.id);
    }
}

/// What `take` found.
#[derive(Debug)]
pub enum Fetch {
    Done(Outcome),
    Waiting,
    Unknown,
    /// The caller's call, whose result the relay let go of.
    Dropped,
}

/// What a request got from [`ParkedCalls::join_or_park`].
pub struct Joined {
    pub handle: CallHandle,
    pub request_id: RequestId,
    /// It joined a call another request started.
    pub rejoined: bool,
}

/// How long the sweeper sleeps: until the next result is due to go, and at
/// most [`SWEEP_AT_MOST_EVERY`] or the parked time, whichever is shorter
/// (so a result that ends meanwhile is never missed by more than that). At
/// least 10 ms, so it never spins.
fn next_wake(t: &Table, now: Instant, ttl: Duration, kept_ttl: Duration) -> Instant {
    // Never longer than the shortest time a result is held either, so one
    // that finishes just after a wake is not kept long past its time.
    let latest = now + SWEEP_AT_MOST_EVERY.min(ttl);
    let due = t
        .next_expiry(ttl, kept_ttl)
        .map_or(latest, |at| at.min(latest));
    due.max(now + Duration::from_millis(10))
}

/// The calls that can be rejoined or fetched. Cheap to clone.
#[derive(Clone)]
pub struct ParkedCalls {
    table: Arc<Mutex<Table>>,
    rejoin_window: Duration,
    result_ttl: Duration,
    /// How long a result a panel asked to keep stays ([`KEPT_RESULT_SECS`]).
    kept_ttl: Duration,
    limits: Limits,
    sweeper: Arc<Once>,
}

impl ParkedCalls {
    pub fn new(rejoin_window: Duration, result_ttl: Duration) -> Self {
        ParkedCalls {
            table: Arc::new(Mutex::new(Table::default())),
            rejoin_window,
            result_ttl,
            kept_ttl: Duration::from_secs(KEPT_RESULT_SECS),
            limits: Limits::default(),
            sweeper: Arc::new(Once::new()),
        }
    }

    /// Replaces the memory caps (tests). Before the first entry.
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Replaces how long a kept result stays (tests). Before the first
    /// entry: the sweeper reads it when it starts.
    pub fn with_kept_ttl(mut self, kept_ttl: Duration) -> Self {
        self.kept_ttl = kept_ttl;
        self
    }

    /// Never starts the sweeper (tests that must see what happens without
    /// it).
    #[cfg(test)]
    fn without_sweeper(self) -> Self {
        self.sweeper.call_once(|| {});
        self
    }

    /// Drops what has expired and counts what has finished against the
    /// caps. Under the table's lock, as every caller holds.
    fn sweep(&self, t: &mut Table) {
        t.sweep(Instant::now(), self.result_ttl, self.kept_ttl);
        t.settle(&self.limits);
    }

    /// Counts `handle`'s result against the caps as soon as the call ends,
    /// rather than at the next look at the table.
    fn settle_when_done(&self, handle: CallHandle) {
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let parked = self.clone();
        rt.spawn(async move {
            handle.finished().await;
            drop(handle);
            let mut t = parked.table.lock().unwrap();
            parked.sweep(&mut t);
        });
    }

    /// Starts the task that drops results when they expire even if nobody
    /// asks again. Started on the first entry, not in `new`, so it is
    /// always inside the runtime that serves requests whatever built this.
    fn ensure_sweeper(&self) {
        self.sweeper.call_once(|| {
            let Ok(rt) = tokio::runtime::Handle::try_current() else {
                return;
            };
            let (weak, ttl, kept_ttl, limits) = (
                Arc::downgrade(&self.table),
                self.result_ttl,
                self.kept_ttl,
                self.limits,
            );
            rt.spawn(async move {
                let mut wake = Instant::now() + SWEEP_AT_MOST_EVERY.min(ttl);
                loop {
                    tokio::time::sleep_until(wake).await;
                    let Some(table) = weak.upgrade() else { break };
                    let mut t = table.lock().unwrap();
                    t.sweep(Instant::now(), ttl, kept_ttl);
                    t.settle(&limits);
                    wake = next_wake(&t, Instant::now(), ttl, kept_ttl);
                }
            });
        });
    }

    /// Enters `call` so a retry can find it and returns its request id.
    pub fn park(
        &self,
        key: RejoinKey,
        subject: &str,
        device_id: &str,
        call: CallHandle,
    ) -> RequestId {
        self.ensure_sweeper();
        let mut t = self.table.lock().unwrap();
        self.sweep(&mut t);
        self.settle_when_done(call.clone());
        t.insert(key, subject, device_id, call)
    }

    /// The call an identical request joins: unfinished, or finished with
    /// the device's answer and not yet handed over, within
    /// `REJOIN_WINDOW_SECS`. The caller is counted as attached to it.
    pub fn rejoin(&self, key: &RejoinKey) -> Option<CallHandle> {
        let mut t = self.table.lock().unwrap();
        let now = Instant::now();
        self.sweep(&mut t);
        let handle = t.rejoinable(key, now, self.rejoin_window)?.handle.clone();
        handle.attach();
        Some(handle)
    }

    /// Whether an identical request would join a call now: the same test as
    /// [`ParkedCalls::rejoin`] and [`ParkedCalls::join_or_park`] make, but
    /// nothing is attached. For deciding whether a request starts anything.
    pub fn would_rejoin(&self, key: &RejoinKey) -> bool {
        let mut t = self.table.lock().unwrap();
        let now = Instant::now();
        self.sweep(&mut t);
        t.rejoinable(key, now, self.rejoin_window).is_some()
    }

    /// [`ParkedCalls::rejoin`], or else enter the call `start` makes, as one
    /// step: two identical requests at once start one call between them.
    pub fn join_or_park(
        &self,
        key: RejoinKey,
        subject: &str,
        device_id: &str,
        start: impl FnOnce() -> CallHandle,
    ) -> Joined {
        self.ensure_sweeper();
        let mut t = self.table.lock().unwrap();
        let now = Instant::now();
        self.sweep(&mut t);
        if let Some(e) = t.rejoinable(&key, now, self.rejoin_window) {
            let handle = e.handle.clone();
            handle.attach();
            let request_id = handle
                .request_id()
                .cloned()
                .expect("a parked call has an id");
            return Joined {
                handle,
                request_id,
                rejoined: true,
            };
        }
        let handle = start();
        self.settle_when_done(handle.clone());
        let request_id = t.insert(key, subject, device_id, handle.clone());
        Joined {
            handle,
            request_id,
            rejoined: false,
        }
    }

    /// The request `id` if it is `subject`'s: the one lookup behind
    /// everything that names a request by id. Someone else's id, an expired
    /// one and one that never was are all `None`.
    pub fn owned(&self, subject: &str, id: &RequestId) -> Option<Owned> {
        self.find(id, |e| e.subject == subject)
    }

    /// The canary's break of [`ParkedCalls::owned`] (see `Mcp::owned_request`):
    /// the request whoever it belongs to. Exists only in that build.
    #[cfg(relay_broken_request_ownership)]
    pub fn owned_by_anyone(&self, id: &RequestId) -> Option<Owned> {
        self.find(id, |_| true)
    }

    fn find(&self, id: &RequestId, wanted: impl Fn(&Entry) -> bool) -> Option<Owned> {
        let mut t = self.table.lock().unwrap();
        self.sweep(&mut t);
        match t.by_id.get(id) {
            Some(e) if wanted(e) => Some(Owned {
                id: id.clone(),
                device_id: e.device_id.clone(),
                started_at: e.started_at,
                dropped: e.dropped,
                handle: e.handle.clone(),
            }),
            _ => None,
        }
    }

    /// `subject`'s calls the relay is holding past their request's wait
    /// (parked: answered "waiting" or "still running", or their request went
    /// away), newest first, at most `limit`. The one lookup behind
    /// `list_remote_tool_calls`; nobody else's is ever looked at.
    pub fn held(&self, subject: &str, limit: usize) -> Vec<Held> {
        self.list(|e| e.subject == subject, limit)
    }

    /// The canary's break of [`ParkedCalls::held`] (see `Mcp::held_calls`):
    /// everyone's. Exists only in that build.
    #[cfg(relay_broken_request_ownership)]
    pub fn held_by_anyone(&self, limit: usize) -> Vec<Held> {
        self.list(|_| true, limit)
    }

    fn list(&self, wanted: impl Fn(&Entry) -> bool, limit: usize) -> Vec<Held> {
        let mut t = self.table.lock().unwrap();
        self.sweep(&mut t);
        let mut held: Vec<Held> = t
            .by_id
            .iter()
            .filter(|(_, e)| e.kept && wanted(e))
            .map(|(id, e)| {
                let state = match e.handle.peek() {
                    Some(_) if e.dropped => HeldState::NoLongerAvailable,
                    Some(f) if matches!(&f.result, Ok(r) if !r.is_error) => HeldState::Finished,
                    Some(_) => HeldState::FinishedWithError,
                    None if e.handle.approval_reported() => HeldState::WaitingForApproval,
                    None => HeldState::Running,
                };
                Held {
                    id: id.clone(),
                    device_id: e.device_id.clone(),
                    tool: e.handle.inner.tool.clone(),
                    state,
                    started_at: e.started_at,
                    kept_long: e.kept_long,
                }
            })
            .collect();
        // Newest first; of two made at the same instant, by id, so the order
        // is the same every time.
        held.sort_by(|a, b| {
            b.started_at
                .cmp(&a.started_at)
                .then_with(|| a.id.as_str().cmp(b.id.as_str()))
        });
        held.truncate(limit);
        held
    }

    /// Keeps the result of a call already checked to be the caller's (by
    /// `Mcp::owned_request`, the one check) for `kept_ttl` after it finishes,
    /// and past its being handed over, so `get_tool_result` can read it
    /// again. Checked against the caps and set as one step, under the
    /// table's lock, so two keeps at once cannot both take the last room.
    /// Past a cap it is refused; nothing already kept is dropped for it.
    /// Keeping one already kept is fine and changes nothing.
    pub fn keep_long(&self, owned: &Owned) -> Result<(), KeepRefused> {
        let mut t = self.table.lock().unwrap();
        self.sweep(&mut t);
        let Some(e) = t.by_id.get(&owned.id) else {
            // Expired, or cancelled, since it was looked up.
            return Err(KeepRefused::Unknown);
        };
        if e.dropped {
            return Err(KeepRefused::Gone);
        }
        if e.kept_long {
            return Ok(());
        }
        let limits = &self.limits;
        let this = e.reserved_bytes(limits);
        let (mut theirs, mut their_bytes, mut all_bytes) = (0, 0, 0);
        for other in t.by_id.values().filter(|o| o.kept_long) {
            let bytes = other.reserved_bytes(limits);
            all_bytes += bytes;
            if other.subject == e.subject {
                theirs += 1;
                their_bytes += bytes;
            }
        }
        if theirs >= limits.kept_per_person {
            return Err(KeepRefused::TooMany);
        }
        if their_bytes + this > limits.kept_bytes_per_person {
            return Err(KeepRefused::TooBigForYou);
        }
        if all_bytes + this > limits.kept_bytes {
            return Err(KeepRefused::RelayFull);
        }
        let e = t.by_id.get_mut(&owned.id).expect("looked up above");
        e.kept_long = true;
        // Not dropped when handed over, either.
        e.kept = true;
        Ok(())
    }

    /// The result of request `id`, for `subject`, waiting up to `wait` for it.
    /// Taking does not hand the result over (see [`Delivery`]): that is for
    /// whoever sends it.
    pub async fn take(&self, subject: &str, id: &RequestId, wait: Duration) -> Fetch {
        match self.owned(subject, id) {
            Some(owned) => Self::wait_for(&owned, wait).await,
            None => Fetch::Unknown,
        }
    }

    /// The result of a request already checked to be the caller's (by
    /// `Mcp::owned_request`, the one check), waiting up to `wait` for it. It
    /// does not look at who is asking: that was decided before.
    pub async fn wait_for(owned: &Owned, wait: Duration) -> Fetch {
        if owned.dropped {
            return Fetch::Dropped;
        }
        let finished = match owned.handle.peek() {
            Some(f) => f,
            None => match tokio::time::timeout(wait, owned.handle.finished()).await {
                Ok(f) => f,
                Err(_) => return Fetch::Waiting,
            },
        };
        Fetch::Done(finished.result.clone())
    }

    /// A [`Delivery`] for `id`: commit it once the answer has been written.
    pub fn delivery(&self, id: &RequestId) -> Delivery {
        Delivery {
            parked: self.clone(),
            id: id.clone(),
        }
    }

    /// The answer has gone to a request: the call is not rejoined again.
    /// Dropped from the table unless it was parked.
    pub fn mark_delivered(&self, id: &RequestId) {
        let mut t = self.table.lock().unwrap();
        let Some(e) = t.by_id.get_mut(id) else { return };
        e.delivered = true;
        if !e.kept {
            t.remove(id);
        }
    }

    /// The call stays until its result expires: its request went away, or
    /// its id was given out.
    pub fn keep(&self, id: &RequestId) {
        if let Some(e) = self.table.lock().unwrap().by_id.get_mut(id) {
            e.kept = true;
        }
    }

    /// A request cancelled its wait. The call is stopped, and forgotten,
    /// unless another request has joined it or a panel asked to keep it
    /// (`keep_tool_result`): then the request only lets go. So cancelling a
    /// request that joined a backgrounded call nobody kept still stops that
    /// call. Under the table's lock all the way, as joining is: a request
    /// cannot join a call that is about to be stopped.
    pub fn cancel(&self, id: &RequestId, handle: &CallHandle) {
        let mut t = self.table.lock().unwrap();
        if handle.detach() > 0 {
            return;
        }
        if t.by_id.get(id).is_some_and(|e| e.kept_long) {
            return;
        }
        handle.stop();
        t.remove(id);
    }

    /// Entries held (tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.table.lock().unwrap().by_id.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::sync::mpsc;
    use vitruvian_relay_protocol::ToConnector;

    #[test]
    fn canonical_json_sorts_keys_at_every_depth() {
        let a = json!({"b": 1, "a": {"y": [1, {"d": 1, "c": 2}], "x": null}});
        let b = json!({"a": {"x": null, "y": [1, {"c": 2, "d": 1}]}, "b": 1});
        assert_eq!(canonical_json(&a), canonical_json(&b));
        assert_eq!(
            canonical_json(&a),
            r#"{"a":{"x":null,"y":[1,{"c":2,"d":1}]},"b":1}"#
        );
        // Order inside an array is meaning, not noise.
        assert_ne!(
            canonical_json(&json!([1, 2])),
            canonical_json(&json!([2, 1]))
        );
    }

    #[test]
    fn a_key_names_person_device_tool_and_arguments() {
        let k = |s: &str, d: &str, t: &str, a: Value| RejoinKey::new(s, d, t, &a);
        let base = k("alice", "d1", "run", json!({"a": 1, "b": 2}));
        assert_eq!(base, k("alice", "d1", "run", json!({"b": 2, "a": 1})));
        assert_ne!(base, k("bob", "d1", "run", json!({"a": 1, "b": 2})));
        assert_ne!(base, k("alice", "d2", "run", json!({"a": 1, "b": 2})));
        assert_ne!(base, k("alice", "d1", "walk", json!({"a": 1, "b": 2})));
        assert_ne!(base, k("alice", "d1", "run", json!({"a": 1, "b": 3})));
        // Moving a character between two parts is a different call.
        assert_ne!(
            k("alice", "d1", "run", json!({})),
            k("alice", "d", "1run", json!({}))
        );
    }

    #[test]
    fn request_ids_are_r_and_sixteen_lowercase_hex() {
        for _ in 0..50 {
            let id = RequestId::mint();
            let s = id.as_str();
            assert_eq!(s.len(), 18, "{s}");
            assert!(s.starts_with("r_"), "{s}");
            assert!(
                s[2..]
                    .bytes()
                    .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')),
                "{s}"
            );
        }
        assert_ne!(RequestId::mint(), RequestId::mint());
    }

    fn registry() -> (
        Registry,
        crate::registry::ConnectionId,
        mpsc::Receiver<ToConnector>,
    ) {
        let reg = Registry::new();
        let (tx, rx) = mpsc::channel(64);
        let conn = reg.connect("d1", vec![], tx);
        (reg, conn, rx)
    }

    fn call(id: &str) -> Call {
        Call {
            call_id: id.into(),
            tool: "t".into(),
            arguments: json!({}),
            deadline_ms: 60_000,
        }
    }

    fn key(n: u32) -> RejoinKey {
        RejoinKey::new("alice", "d1", "t", &json!({"n": n}))
    }

    fn result(id: &str) -> CallResult {
        CallResult {
            call_id: id.into(),
            content: json!([{"type": "text", "text": "ok"}]),
            is_error: false,
            truncated: false,
            structured_content: None,
            meta: None,
        }
    }

    /// A kept result counts against the caps by everything it holds, not
    /// only its content.
    #[test]
    fn a_finished_result_counts_its_structured_content_and_meta() {
        let plain = Finished::new(Ok(result("c"))).bytes;
        assert_eq!(
            plain,
            json!([{"type": "text", "text": "ok"}]).to_string().len()
        );
        let mut with = result("c");
        with.structured_content = Some(json!({"k": "x".repeat(100)}));
        with.meta = Some(json!({"k": "y".repeat(200)}));
        let counted = Finished::new(Ok(with)).bytes;
        assert_eq!(counted, plain + 100 + 8 + 200 + 8);
        assert_eq!(Finished::new(Err(CallError::Disconnected)).bytes, 0);
    }

    fn parked(window_ms: u64, ttl_ms: u64) -> ParkedCalls {
        ParkedCalls::new(
            Duration::from_millis(window_ms),
            Duration::from_millis(ttl_ms),
        )
    }

    #[tokio::test]
    async fn an_open_call_is_joined_and_a_delivered_one_is_not() {
        let (reg, _conn, _rx) = registry();
        let parked = parked(120_000, 300_000);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        let id = parked.park(key(1), "alice", "d1", h.clone());
        let joined = parked.rejoin(&key(1)).expect("an open call is joined");
        assert_eq!(joined.request_id(), Some(&id));
        assert!(parked.rejoin(&key(2)).is_none(), "another call is not");
        assert!(
            parked
                .rejoin(&RejoinKey::new("bob", "d1", "t", &json!({"n": 1})))
                .is_none(),
            "another person's is not"
        );
        // Handed over: never joined again, and (not parked) not kept.
        parked.mark_delivered(&id);
        assert!(parked.rejoin(&key(1)).is_none());
        assert_eq!(parked.len(), 0);
    }

    #[tokio::test]
    async fn a_finished_undelivered_call_is_joined_unless_it_failed() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        parked.park(key(1), "alice", "d1", h.clone());
        let ToConnector::Call(c) = rx.recv().await.unwrap() else {
            panic!()
        };
        reg.complete("d1", conn, result(&c.call_id));
        h.finished().await;
        assert!(parked.rejoin(&key(1)).is_some(), "the answer is still ours");
        // A call that failed before the device answered is retried afresh.
        let h2 = CallHandle::start(&reg, "nowhere", call("c2"));
        parked.park(key(2), "alice", "nowhere", h2.clone());
        h2.finished().await;
        assert!(parked.rejoin(&key(2)).is_none());
    }

    #[tokio::test]
    async fn the_rejoin_window_ends() {
        let (reg, _conn, _rx) = registry();
        let parked = parked(50, 300_000);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        parked.park(key(1), "alice", "d1", h);
        assert!(parked.rejoin(&key(1)).is_some());
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(parked.rejoin(&key(1)).is_none());
    }

    #[tokio::test]
    async fn identical_requests_at_once_start_one_call() {
        let (reg, _conn, _rx) = registry();
        let parked = parked(120_000, 300_000);
        let started = AtomicUsize::new(0);
        let start = || {
            started.fetch_add(1, Ordering::SeqCst);
            CallHandle::start(&reg, "d1", call(&random_id()))
        };
        let a = parked.join_or_park(key(1), "alice", "d1", start);
        let b = parked.join_or_park(key(1), "alice", "d1", start);
        assert_eq!(started.load(Ordering::SeqCst), 1);
        assert!(!a.rejoined && b.rejoined);
        assert_eq!(a.request_id, b.request_id);
    }

    #[tokio::test]
    async fn take_is_for_the_owner_and_waits_up_to_the_wait() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        let id = parked.park(key(1), "alice", "d1", h);
        // Its id was given out, as a waiting reply does.
        parked.keep(&id);
        let wait = Duration::from_millis(30);
        assert!(matches!(
            parked.take("alice", &id, wait).await,
            Fetch::Waiting
        ));
        // Bob's try with Alice's id, and a made-up id, look the same.
        assert!(matches!(
            parked.take("bob", &id, wait).await,
            Fetch::Unknown
        ));
        assert!(matches!(
            parked
                .take("alice", &RequestId::parse("r_0000000000000000"), wait)
                .await,
            Fetch::Unknown
        ));
        let ToConnector::Call(c) = rx.recv().await.unwrap() else {
            panic!()
        };
        reg.complete("d1", conn, result(&c.call_id));
        match parked.take("alice", &id, wait).await {
            Fetch::Done(Ok(r)) => assert_eq!(r.content[0]["text"], "ok"),
            other => panic!("{other:?}"),
        }
        // Taking is not handing over: a retry still joins until the answer
        // has been written out. Then it is no longer joined, still fetchable.
        assert!(parked.rejoin(&key(1)).is_some());
        parked.delivery(&id).commit();
        assert!(parked.rejoin(&key(1)).is_none());
        assert!(matches!(
            parked.take("alice", &id, wait).await,
            Fetch::Done(_)
        ));
    }

    #[tokio::test]
    async fn a_delivery_dropped_uncommitted_leaves_the_result_for_the_retry() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        let id = parked.park(key(1), "alice", "d1", h.clone());
        let ToConnector::Call(c) = rx.recv().await.unwrap() else {
            panic!()
        };
        reg.complete("d1", conn, result(&c.call_id));
        h.finished().await;
        // The answer was handed to a socket that never got it out.
        drop(parked.delivery(&id));
        assert!(parked.rejoin(&key(1)).is_some());
        parked.delivery(&id).commit();
        assert!(parked.rejoin(&key(1)).is_none());
        assert_eq!(parked.len(), 0, "an unparked call leaves with its delivery");
    }

    #[tokio::test]
    async fn only_the_owner_gets_a_request_and_its_device() {
        let (reg, _conn, _rx) = registry();
        let parked = parked(120_000, 300_000);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        let id = parked.park(key(1), "alice", "d1", h);
        let mine = parked.owned("alice", &id).expect("the owner's");
        assert_eq!(mine.device_id, "d1");
        assert!(parked.owned("bob", &id).is_none());
        assert!(parked
            .owned("alice", &RequestId::parse("r_0000000000000000"))
            .is_none());
    }

    #[test]
    fn the_sweeper_starts_inside_the_runtime_whatever_built_the_table() {
        // Built outside any runtime, as `App::new` could be.
        let parked = parked(120_000, 100);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (reg, conn, mut rx) = registry();
            let h = CallHandle::start(&reg, "d1", call("c1"));
            let id = parked.park(key(1), "alice", "d1", h.clone());
            parked.keep(&id);
            let ToConnector::Call(c) = rx.recv().await.unwrap() else {
                panic!()
            };
            reg.complete("d1", conn, result(&c.call_id));
            h.finished().await;
            assert_eq!(parked.len(), 1);
            // Nobody asks again: the sweeper alone drops it.
            tokio::time::sleep(Duration::from_millis(400)).await;
            assert_eq!(parked.len(), 0);
        });
    }

    /// A request joining a call while another cancels it: the call is never
    /// stopped under the one that joined. (A stress run: the race it guards
    /// needs a thread to be preempted between two steps, so this cannot make
    /// it happen on demand; before `cancel` held the table's lock throughout
    /// it failed within a few hundred rounds.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_cancel_never_stops_a_call_another_request_just_joined() {
        let (reg, _conn, _rx) = registry();
        let parked = parked(120_000, 300_000);
        for n in 0..400 {
            let h = CallHandle::start(&reg, "d1", call(&format!("c{n}")));
            let k = key(1000 + n);
            let id = parked.park(k.clone(), "alice", "d1", h.clone());
            let (p2, k2) = (parked.clone(), k.clone());
            let joiner = tokio::spawn(async move { p2.rejoin(&k2) });
            let (p3, h3, id3) = (parked.clone(), h.clone(), id.clone());
            let canceller = tokio::spawn(async move { p3.cancel(&id3, &h3) });
            let joined = joiner.await.unwrap();
            canceller.await.unwrap();
            if let Some(j) = joined {
                for _ in 0..5 {
                    tokio::task::yield_now().await;
                }
                assert!(
                    !j.inner.abort.as_ref().unwrap().is_finished(),
                    "round {n}: the call was stopped under the request that joined it"
                );
                parked.cancel(&id, &j);
            }
        }
    }

    #[tokio::test]
    async fn a_kept_result_is_dropped_after_its_ttl() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 100);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        let id = parked.park(key(1), "alice", "d1", h.clone());
        parked.keep(&id);
        let ToConnector::Call(c) = rx.recv().await.unwrap() else {
            panic!()
        };
        reg.complete("d1", conn, result(&c.call_id));
        h.finished().await;
        let wait = Duration::from_millis(10);
        assert!(matches!(
            parked.take("alice", &id, wait).await,
            Fetch::Done(_)
        ));
        // Gone by itself (the sweeper), not only when asked.
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(parked.len(), 0);
        assert!(matches!(
            parked.take("alice", &id, wait).await,
            Fetch::Unknown
        ));
    }

    #[tokio::test]
    async fn cancel_stops_the_call_unless_another_request_joined() {
        let (reg, _conn, mut rx) = registry();
        let parked = parked(120_000, 300_000);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        let id = parked.park(key(1), "alice", "d1", h.clone());
        let ToConnector::Call(c) = rx.recv().await.unwrap() else {
            panic!()
        };
        let other = parked.rejoin(&key(1)).unwrap();
        parked.cancel(&id, &h);
        assert!(reg.in_flight("d1"), "the second request still wants it");
        parked.cancel(&id, &other);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), rx.recv())
                .await
                .unwrap(),
            Some(ToConnector::Cancel { call_id: c.call_id })
        );
        assert_eq!(parked.len(), 0);
    }

    // ------------------------------------------------- kept results (panels)

    /// A call that ended at once: finished, with a failure and no bytes.
    async fn finished_call(parked: &ParkedCalls, reg: &Registry, who: &str, n: u32) -> Owned {
        let h = CallHandle::start(reg, "nowhere", call(&format!("{who}-{n}")));
        let key = RejoinKey::new(who, "nowhere", "t", &json!({"n": n}));
        let id = parked.park(key, who, "nowhere", h.clone());
        parked.keep(&id);
        h.finished().await;
        parked.owned(who, &id).expect("just parked")
    }

    /// A call that runs until the test ends.
    fn running_call(parked: &ParkedCalls, reg: &Registry, who: &str, n: u32) -> Owned {
        let h = CallHandle::start(reg, "d1", call(&format!("{who}-run-{n}")));
        let key = RejoinKey::new(who, "d1", "t", &json!({"run": n}));
        let id = parked.park(key, who, "d1", h);
        parked.keep(&id);
        parked.owned(who, &id).expect("just parked")
    }

    /// The production times, read at chosen instants: a kept result is still
    /// there past the 300 s a parked one gets, and gone at 30 minutes.
    #[tokio::test]
    async fn a_kept_result_outlives_the_parked_time_and_then_goes() {
        let (reg, _conn, _rx) = registry();
        let parked = ParkedCalls::new(
            Duration::from_secs(vitruvian_relay_protocol::REJOIN_WINDOW_SECS),
            Duration::from_secs(vitruvian_relay_protocol::PARKED_RESULT_SECS),
        );
        let kept = finished_call(&parked, &reg, "alice", 1).await;
        let plain = finished_call(&parked, &reg, "alice", 2).await;
        parked.keep_long(&kept).unwrap();
        let ended = kept
            .handle()
            .peek()
            .unwrap()
            .at
            .max(plain.handle().peek().unwrap().at);
        let (ttl, kept_ttl) = (
            Duration::from_secs(vitruvian_relay_protocol::PARKED_RESULT_SECS),
            Duration::from_secs(KEPT_RESULT_SECS),
        );
        let mut t = parked.table.lock().unwrap();
        t.sweep(ended + ttl + Duration::from_secs(1), ttl, kept_ttl);
        assert!(t.by_id.contains_key(&kept.id), "kept: still there at 301 s");
        assert!(!t.by_id.contains_key(&plain.id), "not kept: gone at 301 s");
        t.sweep(ended + kept_ttl - Duration::from_secs(1), ttl, kept_ttl);
        assert!(t.by_id.contains_key(&kept.id), "kept: still there at 29:59");
        t.sweep(ended + kept_ttl, ttl, kept_ttl);
        assert!(!t.by_id.contains_key(&kept.id), "kept: gone at 30 minutes");
    }

    /// A kept result is still there after it was handed over once, so a
    /// panel can read it again; and keeping a call nobody parked makes it
    /// stay past its delivery too.
    #[tokio::test]
    async fn a_kept_result_stays_after_it_is_handed_over() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000);
        let h = CallHandle::start(&reg, "d1", call("c1"));
        // Not parked: its request is still waiting on it.
        let id = parked.park(key(1), "alice", "d1", h.clone());
        let owned = parked.owned("alice", &id).unwrap();
        parked.keep_long(&owned).unwrap();
        let ToConnector::Call(c) = rx.recv().await.unwrap() else {
            panic!()
        };
        reg.complete("d1", conn, result(&c.call_id));
        h.finished().await;
        parked.delivery(&id).commit();
        let wait = Duration::from_millis(10);
        assert!(matches!(
            parked.take("alice", &id, wait).await,
            Fetch::Done(Ok(_))
        ));
        parked.delivery(&id).commit();
        assert!(matches!(
            parked.take("alice", &id, wait).await,
            Fetch::Done(Ok(_))
        ));
        // Handed over: never joined again, kept or not.
        assert!(parked.rejoin(&key(1)).is_none());
    }

    #[tokio::test]
    async fn keeping_is_capped_per_person_and_never_drops_anyone_elses() {
        let (reg, _conn, _rx) = registry();
        let parked = parked(120_000, 300_000);
        // Ten small results each, then the eleventh is refused.
        let mut alices = Vec::new();
        for n in 0..MAX_KEPT_PER_PERSON as u32 {
            let o = finished_call(&parked, &reg, "alice", n).await;
            assert_eq!(parked.keep_long(&o), Ok(()), "keep {n}");
            alices.push(o);
        }
        let eleventh = finished_call(&parked, &reg, "alice", 99).await;
        assert_eq!(parked.keep_long(&eleventh), Err(KeepRefused::TooMany));
        // Keeping one already kept is fine, and counts once.
        assert_eq!(parked.keep_long(&alices[0]), Ok(()));
        // Bob's own count is his.
        let bobs = finished_call(&parked, &reg, "bob", 1).await;
        assert_eq!(parked.keep_long(&bobs), Ok(()));

        // A running call counts as a small reserve, not the largest result:
        // at the production caps one person can keep ten running at once.
        let carol: Vec<Owned> = (0..MAX_KEPT_PER_PERSON as u32)
            .map(|n| running_call(&parked, &reg, "carol", n))
            .collect();
        for (n, o) in carol.iter().enumerate() {
            assert_eq!(parked.keep_long(o), Ok(()), "carol {n}");
        }
    }

    /// Small caps, to see each one refuse: per person by bytes, then the
    /// relay's, and nothing already kept is let go for it.
    #[tokio::test]
    async fn the_byte_caps_refuse_and_never_drop_anyone_elses() {
        let (reg, _conn, _rx) = registry();
        let reserve = 100;
        let parked = parked(120_000, 300_000).with_limits(Limits {
            running_keep_reserve: reserve,
            kept_bytes_per_person: 3 * reserve,
            kept_bytes: 7 * reserve,
            ..Limits::default()
        });
        let carol: Vec<Owned> = (0..4)
            .map(|n| running_call(&parked, &reg, "carol", n))
            .collect();
        for o in &carol[..3] {
            assert_eq!(parked.keep_long(o), Ok(()));
        }
        assert_eq!(parked.keep_long(&carol[3]), Err(KeepRefused::TooBigForYou));
        for who in ["dan", "erin"] {
            for n in 0..2 {
                let o = running_call(&parked, &reg, who, n);
                assert_eq!(parked.keep_long(&o), Ok(()), "{who} {n}");
            }
        }
        let fay = running_call(&parked, &reg, "fay", 0);
        assert_eq!(parked.keep_long(&fay), Err(KeepRefused::RelayFull));
        let t = parked.table.lock().unwrap();
        assert_eq!(t.by_id.values().filter(|e| e.kept_long).count(), 7);
        assert!(!t.by_id[&fay.id].kept_long);
    }

    /// A content of about `n` bytes as JSON text.
    fn sized(call_id: &str, n: usize) -> CallResult {
        CallResult {
            call_id: call_id.into(),
            content: json!([{"type": "text", "text": "x".repeat(n)}]),
            is_error: false,
            truncated: false,
            structured_content: None,
            meta: None,
        }
    }

    /// One of `who`'s calls on d1, parked with its id given out, and the
    /// computer's side of it.
    async fn parked_call(
        parked: &ParkedCalls,
        reg: &Registry,
        rx: &mut mpsc::Receiver<ToConnector>,
        who: &str,
        n: u32,
    ) -> (RequestId, CallHandle, String) {
        let h = CallHandle::start(reg, "d1", call(&format!("{who}-p{n}")));
        let id = parked.park(
            RejoinKey::new(who, "d1", "t", &json!({"p": n})),
            who,
            "d1",
            h.clone(),
        );
        parked.keep(&id);
        let ToConnector::Call(c) = rx.recv().await.unwrap() else {
            panic!()
        };
        (id, h, c.call_id)
    }

    /// Ends a parked call with a result of about `n` bytes and lets the
    /// table count it.
    async fn end(
        parked: &ParkedCalls,
        reg: &Registry,
        conn: crate::registry::ConnectionId,
        h: &CallHandle,
        call_id: &str,
        n: usize,
    ) {
        reg.complete("d1", conn, sized(call_id, n));
        h.finished().await;
        let mut t = parked.table.lock().unwrap();
        parked.sweep(&mut t);
    }

    fn let_go(parked: &ParkedCalls, who: &str, id: &RequestId) -> bool {
        parked.owned(who, id).expect("still known").dropped
    }

    /// Item 1: a person over their cap loses their own oldest results,
    /// those already handed over first, then the rest; never anyone else's.
    #[tokio::test]
    async fn a_person_over_their_cap_loses_their_own_oldest_handed_over_first() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000).with_limits(Limits {
            parked_bytes_per_person: 2500,
            ..Limits::default()
        });
        let (bob, bh, bc) = parked_call(&parked, &reg, &mut rx, "bob", 0).await;
        end(&parked, &reg, conn, &bh, &bc, 2000).await;
        let mut alice = Vec::new();
        for n in 0..5 {
            alice.push(parked_call(&parked, &reg, &mut rx, "alice", n).await);
        }
        // r0 handed over, r1 not, r2 handed over: the third takes her past
        // 2500, and r0 (oldest handed over) goes.
        for (n, deliver) in [(0, true), (1, false), (2, true)] {
            let (id, h, c) = &alice[n];
            end(&parked, &reg, conn, h, c, 1000).await;
            if deliver {
                parked.delivery(id).commit();
            }
        }
        assert!(
            let_go(&parked, "alice", &alice[0].0),
            "r0, oldest handed over"
        );
        assert!(!let_go(&parked, "alice", &alice[1].0));
        assert!(!let_go(&parked, "alice", &alice[2].0));
        // r3, not handed over: r2 (handed over) goes before the older r1.
        end(&parked, &reg, conn, &alice[3].1, &alice[3].2, 1000).await;
        assert!(
            let_go(&parked, "alice", &alice[2].0),
            "handed over goes first"
        );
        assert!(!let_go(&parked, "alice", &alice[1].0));
        // r4: none handed over left; the oldest, r1, goes.
        end(&parked, &reg, conn, &alice[4].1, &alice[4].2, 1000).await;
        assert!(let_go(&parked, "alice", &alice[1].0), "then the oldest");
        assert!(!let_go(&parked, "alice", &alice[3].0));
        assert!(!let_go(&parked, "alice", &alice[4].0));
        // Bob's, bigger than any of hers, was never touched.
        assert!(!let_go(&parked, "bob", &bob));
        assert!(matches!(
            parked.take("bob", &bob, Duration::from_millis(10)).await,
            Fetch::Done(Ok(_))
        ));
        // What she lost says so, rather than "unknown".
        assert!(matches!(
            parked
                .take("alice", &alice[0].0, Duration::from_millis(10))
                .await,
            Fetch::Dropped
        ));
        assert_eq!(
            parked.held("alice", 10)[4].state,
            HeldState::NoLongerAvailable
        );
    }

    /// Item 1: past the relay's ceiling a newly finished result is not held;
    /// those already held, anyone's, stay. A request still waiting on the
    /// call gets its result all the same.
    #[tokio::test]
    async fn past_the_relay_ceiling_a_new_result_is_not_held() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000).with_limits(Limits {
            parked_bytes: 2500,
            ..Limits::default()
        });
        let (a, ah, ac) = parked_call(&parked, &reg, &mut rx, "alice", 0).await;
        let (b, bh, bc) = parked_call(&parked, &reg, &mut rx, "bob", 0).await;
        let (c, ch, cc) = parked_call(&parked, &reg, &mut rx, "carol", 0).await;
        end(&parked, &reg, conn, &ah, &ac, 1000).await;
        end(&parked, &reg, conn, &bh, &bc, 1000).await;
        end(&parked, &reg, conn, &ch, &cc, 1000).await;
        assert!(!let_go(&parked, "alice", &a));
        assert!(!let_go(&parked, "bob", &b));
        assert!(let_go(&parked, "carol", &c), "the new one is not held");
        // Its own handle (what a waiting request holds) still has it.
        assert!(ch.finished().await.result.is_ok());
        assert!(matches!(
            parked.take("carol", &c, Duration::from_millis(10)).await,
            Fetch::Dropped
        ));
        // And a retry starts afresh rather than joining what is gone.
        assert!(parked
            .rejoin(&RejoinKey::new("carol", "d1", "t", &json!({"p": 0})))
            .is_none());
        // A keep cannot bring it back.
        let owned = parked.owned("carol", &c).unwrap();
        assert_eq!(parked.keep_long(&owned), Err(KeepRefused::Gone));
    }

    /// Item 1: with the result counted as soon as the call ends, the caps
    /// hold without anyone looking at the table, and without the sweeper.
    #[tokio::test]
    async fn a_result_is_counted_as_soon_as_its_call_ends() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000)
            .with_limits(Limits {
                parked_bytes: 500,
                ..Limits::default()
            })
            .without_sweeper();
        let (id, h, c) = parked_call(&parked, &reg, &mut rx, "alice", 0).await;
        reg.complete("d1", conn, sized(&c, 1000));
        h.finished().await;
        tokio::time::timeout(Duration::from_secs(5), async {
            while !parked.table.lock().unwrap().by_id[&id].dropped {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("counted without a lookup");
    }

    /// Item 2: a kept call is checked at its real size when it ends; over
    /// the cap, it loses only its keep and is held the usual time.
    #[tokio::test]
    async fn a_kept_call_over_the_cap_when_it_ends_loses_only_its_keep() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000).with_limits(Limits {
            running_keep_reserve: 10,
            kept_bytes_per_person: 1500,
            ..Limits::default()
        });
        let (one, h1, c1) = parked_call(&parked, &reg, &mut rx, "alice", 0).await;
        let (two, h2, c2) = parked_call(&parked, &reg, &mut rx, "alice", 1).await;
        let (bobs, hb, cb) = parked_call(&parked, &reg, &mut rx, "bob", 0).await;
        for (who, id) in [("alice", &one), ("alice", &two), ("bob", &bobs)] {
            let o = parked.owned(who, id).unwrap();
            assert_eq!(parked.keep_long(&o), Ok(()), "running: a small reserve");
        }
        end(&parked, &reg, conn, &h1, &c1, 1000).await;
        end(&parked, &reg, conn, &hb, &cb, 1000).await;
        end(&parked, &reg, conn, &h2, &c2, 1000).await;
        let t = parked.table.lock().unwrap();
        assert!(t.by_id[&one].kept_long, "the first fits");
        assert!(t.by_id[&bobs].kept_long, "Bob's is his own room");
        let e = &t.by_id[&two];
        assert!(!e.kept_long, "the second is over: its keep goes");
        assert!(e.kept && !e.dropped, "and it is still held, the usual time");
    }

    /// Item 5: a cancel on a request that joined a kept call only lets go;
    /// the call goes on and stays. An unkept one is still stopped (above).
    #[tokio::test]
    async fn a_cancel_never_stops_a_kept_call() {
        let (reg, _conn, mut rx) = registry();
        let parked = parked(120_000, 300_000);
        let (id, h, _c) = parked_call(&parked, &reg, &mut rx, "alice", 0).await;
        // Its first request let go (as a "still running" reply does).
        h.detach();
        parked
            .keep_long(&parked.owned("alice", &id).unwrap())
            .unwrap();
        let joined = parked
            .rejoin(&RejoinKey::new("alice", "d1", "t", &json!({"p": 0})))
            .unwrap();
        parked.cancel(&id, &joined);
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
        assert!(!h.inner.abort.as_ref().unwrap().is_finished(), "stopped");
        assert!(parked.owned("alice", &id).is_some(), "forgotten");
        assert!(reg.in_flight("d1"));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), rx.recv())
                .await
                .is_err(),
            "the computer was told to cancel"
        );
    }

    /// Item 6: the sweeper sleeps until the next expiry, at most a second.
    /// At the production times a result is due at exactly 300 s (1800 s
    /// kept) after it ended, and the sweeper is never more than 1 s away.
    #[tokio::test]
    async fn the_sweeper_wakes_at_the_next_expiry_and_at_least_every_second() {
        let (reg, _conn, _rx) = registry();
        let parked = ParkedCalls::new(
            Duration::from_secs(vitruvian_relay_protocol::REJOIN_WINDOW_SECS),
            Duration::from_secs(vitruvian_relay_protocol::PARKED_RESULT_SECS),
        );
        let (ttl, kept_ttl) = (parked.result_ttl, parked.kept_ttl);
        let now = Instant::now();
        {
            let t = parked.table.lock().unwrap();
            assert_eq!(
                next_wake(&t, now, ttl, kept_ttl),
                now + SWEEP_AT_MOST_EVERY,
                "empty"
            );
        }
        let plain = finished_call(&parked, &reg, "alice", 1).await;
        let at = plain.handle().peek().unwrap().at;
        let t = parked.table.lock().unwrap();
        assert_eq!(t.next_expiry(ttl, kept_ttl), Some(at + ttl));
        // Far from it: a second at most.
        assert_eq!(next_wake(&t, at, ttl, kept_ttl), at + SWEEP_AT_MOST_EVERY);
        // Close to it: exactly then.
        let close = at + ttl - Duration::from_millis(300);
        assert_eq!(next_wake(&t, close, ttl, kept_ttl), at + ttl);
        drop(t);
        parked.keep_long(&plain).unwrap();
        let t = parked.table.lock().unwrap();
        assert_eq!(t.next_expiry(ttl, kept_ttl), Some(at + kept_ttl));
    }

    /// Item 6, on the clock: with a 2 s parked time, a result is gone within
    /// a moment of it, not at the next of the old ttl-sized sleeps (4 s).
    #[tokio::test]
    async fn a_parked_result_goes_within_a_moment_of_its_time() {
        let (reg, _conn, _rx) = registry();
        let ttl = Duration::from_secs(2);
        let parked = ParkedCalls::new(Duration::from_secs(120), ttl);
        let o = finished_call(&parked, &reg, "alice", 1).await;
        let at = o.handle().peek().unwrap().at;
        tokio::time::sleep_until(at + ttl - Duration::from_millis(200)).await;
        assert_eq!(parked.len(), 1, "gone early");
        tokio::time::sleep_until(at + ttl + Duration::from_millis(600)).await;
        // `len` does not sweep: only the sweeper can have taken it.
        assert_eq!(parked.len(), 0, "outlived its time");
    }

    /// The caps' plain words say the numbers the caps are.
    #[test]
    fn the_refusals_name_the_caps() {
        assert!(KeepRefused::TooMany
            .message()
            .contains(&MAX_KEPT_PER_PERSON.to_string()));
        assert!(KeepRefused::TooBigForYou
            .message()
            .contains(&format!("{} MiB", MAX_KEPT_BYTES_PER_PERSON >> 20)));
        assert!(KeepRefused::TooMany
            .message()
            .contains(&format!("{} minutes", KEPT_RESULT_SECS / 60)));
        assert_eq!(KeepRefused::Unknown.message(), UNKNOWN_REQUEST);
        // Every refusal reads the same way; the relay-wide one says nothing
        // about anyone else's load.
        for r in [
            KeepRefused::TooMany,
            KeepRefused::TooBigForYou,
            KeepRefused::RelayFull,
        ] {
            assert!(
                r.message()
                    .starts_with("Keeping this result is not available right now"),
                "{r:?}"
            );
        }
        assert_eq!(
            KeepRefused::RelayFull.message(),
            "Keeping this result is not available right now. Try again in a few minutes; until then it is held for the usual 5 minutes."
        );
        assert_eq!(BACKGROUND_REPLY_SECS, 12);
        assert_eq!(KEPT_RESULT_SECS, 1800);
    }

    /// Two keeps at once for the last place: exactly one gets it. (A stress
    /// run, as for the cancel race above: the check and the set are one step
    /// under the table's lock.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn two_keeps_at_once_never_both_take_the_last_place() {
        let (reg, _conn, _rx) = registry();
        for round in 0..50 {
            let parked = parked(120_000, 300_000);
            for n in 0..(MAX_KEPT_PER_PERSON as u32 - 1) {
                let o = finished_call(&parked, &reg, "alice", n).await;
                parked.keep_long(&o).unwrap();
            }
            let a = finished_call(&parked, &reg, "alice", 100).await;
            let b = finished_call(&parked, &reg, "alice", 101).await;
            let (p1, p2) = (parked.clone(), parked.clone());
            let ta = tokio::spawn(async move { p1.keep_long(&a) });
            let tb = tokio::spawn(async move { p2.keep_long(&b) });
            let got = [ta.await.unwrap(), tb.await.unwrap()];
            assert_eq!(
                got.iter().filter(|r| r.is_ok()).count(),
                1,
                "round {round}: {got:?}"
            );
            assert!(got.contains(&Err(KeepRefused::TooMany)), "round {round}");
        }
    }

    /// A keep and a cancel at once: whichever wins, the table agrees with it
    /// (a kept call is never stopped; a stopped one is never left kept).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_keep_racing_a_cancel_never_leaves_a_stopped_call_kept() {
        let (reg, _conn, _rx) = registry();
        let parked = parked(120_000, 300_000);
        for n in 0..200 {
            let h = CallHandle::start(&reg, "d1", call(&format!("k{n}")));
            // A person each round: kept calls stay, and one person's cap
            // would soon refuse the keep.
            let who = format!("p{n}");
            let id = parked.park(key(5000 + n), &who, "d1", h.clone());
            let owned = parked.owned(&who, &id).unwrap();
            let p1 = parked.clone();
            let keeper = tokio::spawn(async move { p1.keep_long(&owned) });
            let (p2, id2) = (parked.clone(), id.clone());
            let canceller = tokio::spawn(async move { p2.cancel(&id2, &h) });
            let kept = keeper.await.unwrap();
            canceller.await.unwrap();
            match kept {
                // The keep came first: the cancel only let go, and the call
                // goes on, still held.
                Ok(()) => assert!(parked.owned(&who, &id).is_some(), "round {n}"),
                // The cancel came first: the call is stopped and gone.
                Err(KeepRefused::Unknown) => {
                    assert!(parked.owned(&who, &id).is_none(), "round {n}")
                }
                other => panic!("round {n}: {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn held_lists_only_the_persons_parked_calls_newest_first() {
        let (reg, conn, mut rx) = registry();
        let parked = parked(120_000, 300_000);
        let start = |who: &str, n: u32, tool: &str| {
            let mut c = call(&format!("{who}{n}"));
            c.tool = tool.into();
            let h = CallHandle::start(&reg, "d1", c);
            let id = parked.park(
                RejoinKey::new(who, "d1", tool, &json!({"n": n})),
                who,
                "d1",
                h.clone(),
            );
            (id, h)
        };
        let (running, _) = start("alice", 1, "start_process");
        parked.keep(&running);
        tokio::time::sleep(Duration::from_millis(3)).await;
        let (dialog, _) = start("alice", 2, "write_file");
        parked.keep(&dialog);
        tokio::time::sleep(Duration::from_millis(3)).await;
        let (done, done_h) = start("alice", 3, "read_file");
        parked.keep(&done);
        // Still attached to its request, never parked: not held.
        let (waiting, _) = start("alice", 4, "list_directory");
        let (bobs, _) = start("bob", 1, "start_process");
        parked.keep(&bobs);
        // All five reached the computer.
        for _ in 0..5 {
            let ToConnector::Call(_) = rx.recv().await.unwrap() else {
                panic!()
            };
        }
        assert!(reg.pending(conn, "alice2"));
        reg.complete("d1", conn, result("alice3"));
        done_h.finished().await;

        let held = parked.held("alice", 10);
        let ids: Vec<&RequestId> = held.iter().map(|h| &h.id).collect();
        assert_eq!(ids, [&done, &dialog, &running], "newest first, only hers");
        assert!(!ids.contains(&&waiting) && !ids.contains(&&bobs));
        let states: Vec<&str> = held.iter().map(|h| h.state.label()).collect();
        assert_eq!(states, ["finished", "waiting_for_approval", "running"]);
        let tools: Vec<&str> = held.iter().map(|h| h.tool.as_str()).collect();
        assert_eq!(tools, ["read_file", "write_file", "start_process"]);
        assert!(held.iter().all(|h| h.device_id == "d1" && !h.kept_long));
        assert_eq!(parked.held("alice", 1).len(), 1, "capped");
        assert_eq!(parked.held("bob", 10)[0].id, bobs);
        assert!(parked.held("carol", 10).is_empty());
        // A failed call reads as finished with an error.
        let failed = finished_call(&parked, &reg, "dan", 1).await;
        assert_eq!(
            parked.held("dan", 10)[0].state,
            HeldState::FinishedWithError
        );
        assert_eq!(parked.held("dan", 10)[0].id, failed.id);
    }

    // ---------------------------------------------- round 3: settle order

    /// One of `who`'s calls on d1 put straight in the table, parked: no
    /// watcher counts it when it ends and no sweeper runs, so a test decides
    /// when `settle` sees it.
    async fn table_call(
        parked: &ParkedCalls,
        reg: &Registry,
        rx: &mut mpsc::Receiver<ToConnector>,
        who: &str,
        n: u32,
    ) -> (RequestId, CallHandle, String) {
        let h = CallHandle::start(reg, "d1", call(&format!("{who}-t{n}")));
        let id = parked.table.lock().unwrap().insert(
            RejoinKey::new(who, "d1", "t", &json!({"t": n})),
            who,
            "d1",
            h.clone(),
        );
        parked.keep(&id);
        let ToConnector::Call(c) = rx.recv().await.unwrap() else {
            panic!()
        };
        (id, h, c.call_id)
    }

    async fn ended(
        reg: &Registry,
        conn: crate::registry::ConnectionId,
        h: &CallHandle,
        call_id: &str,
        n: usize,
    ) {
        reg.complete("d1", conn, sized(call_id, n));
        h.finished().await;
    }

    /// Item 3: two kept calls end before either is counted, together over
    /// the cap. The one that ended first keeps its keep; the second loses it.
    /// Both for one person's cap and, across two people, the relay's.
    #[tokio::test]
    async fn in_one_batch_the_kept_call_that_ended_first_keeps_its_keep() {
        let reserve = 10;
        for (second, limits) in [
            (
                "alice",
                Limits {
                    running_keep_reserve: reserve,
                    kept_bytes_per_person: 1500,
                    ..Limits::default()
                },
            ),
            (
                "bob",
                Limits {
                    running_keep_reserve: reserve,
                    kept_bytes: 1500,
                    ..Limits::default()
                },
            ),
        ] {
            let (reg, conn, mut rx) = registry();
            let parked = parked(120_000, 300_000).with_limits(limits);
            let (a, ah, ac) = table_call(&parked, &reg, &mut rx, "alice", 0).await;
            let (b, bh, bc) = table_call(&parked, &reg, &mut rx, second, 1).await;
            parked
                .keep_long(&parked.owned("alice", &a).unwrap())
                .unwrap();
            parked
                .keep_long(&parked.owned(second, &b).unwrap())
                .unwrap();
            ended(&reg, conn, &ah, &ac, 1000).await;
            ended(&reg, conn, &bh, &bc, 1000).await;
            assert!(ah.peek().unwrap().at <= bh.peek().unwrap().at);
            let mut t = parked.table.lock().unwrap();
            t.settle(&limits);
            assert!(
                t.by_id[&a].kept_long,
                "{second}: the first to end keeps its keep"
            );
            assert!(!t.by_id[&b].kept_long, "{second}: the second loses it");
            assert!(
                t.by_id[&b].kept && !t.by_id[&b].dropped,
                "{second}: and is still held"
            );
        }
    }

    /// Item 4: a person at their cap with older results nobody has collected
    /// yet; a new one is handed over before it is counted. That one goes
    /// (its request has it), not an older one still waiting to be collected.
    #[tokio::test]
    async fn a_result_handed_over_before_it_is_counted_goes_before_one_not_yet_collected() {
        let (reg, conn, mut rx) = registry();
        let limits = Limits {
            parked_bytes_per_person: 2500,
            ..Limits::default()
        };
        let parked = parked(120_000, 300_000).with_limits(limits);
        let mut calls = Vec::new();
        for n in 0..3 {
            calls.push(table_call(&parked, &reg, &mut rx, "alice", n).await);
        }
        for (_, h, c) in &calls[..2] {
            ended(&reg, conn, h, c, 1000).await;
            parked.table.lock().unwrap().settle(&limits);
        }
        let (newest, h, c) = &calls[2];
        ended(&reg, conn, h, c, 1000).await;
        // A get_tool_result waiting on it hands it over before the count.
        parked.delivery(newest).commit();
        {
            let mut t = parked.table.lock().unwrap();
            t.settle(&limits);
            assert!(t.by_id[newest].dropped, "the handed-over one goes");
            assert!(
                !t.by_id[&calls[0].0].dropped,
                "the oldest, not yet collected, stays"
            );
            assert!(!t.by_id[&calls[1].0].dropped);
        }

        // One result over the cap on its own, nobody has collected it yet:
        // a request may be waiting for it, so it is not let go here.
        let (reg, conn, mut rx) = registry();
        let small = Limits {
            parked_bytes_per_person: 500,
            ..Limits::default()
        };
        let parked = super::ParkedCalls::new(Duration::from_secs(120), Duration::from_secs(300))
            .with_limits(small);
        let (only, h, c) = table_call(&parked, &reg, &mut rx, "alice", 9).await;
        ended(&reg, conn, &h, &c, 1000).await;
        let mut t = parked.table.lock().unwrap();
        t.settle(&small);
        assert!(!t.by_id[&only].dropped);
    }
}
