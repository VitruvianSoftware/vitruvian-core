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

//! The relay's own tools for calls that outlive the AI app's wait, and for
//! who the person is: `get_tool_result`, `list_remote_tool_calls`,
//! `keep_tool_result` and `who_am_i`. Named as Desktop Commander's hosted
//! service names them, so an AI app that knows those finds the same here.
//! All four are answered by the relay and never reach a computer, so they
//! work with every computer offline.
//!
//! A computer's call that has not finished after
//! [`crate::parked::BACKGROUND_REPLY_SECS`] answers "still running" with its
//! `call_id` ([`background_text`]); the call goes on, parked
//! ([`crate::parked`]), and `get_tool_result` reads it later.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use vitruvian_mcp_auth::Caller;
use vitruvian_relay_protocol::PARKED_RESULT_SECS;

use super::{
    ago, outcome, rpc_error, rpc_result, still_working_text, take_device_argument, text_result,
    tool_result, waiting_text, BadDevice, CallLog, Mcp, Resolved, AMBIGUOUS_DEVICE,
    BAD_ARGUMENTS_OUTCOME, BAD_DEVICE_ARG, BAD_DEVICE_OUTCOME, DEVICE_ARG, DEVICE_LOOKUP_LIMIT,
    DUPLICATE_ID_OUTCOME, EMPTY_DEVICE_ARG, NO_ANSWER_OUTCOME, NO_SUCH_DEVICE,
    UNKNOWN_REQUEST_OUTCOME,
};
use crate::parked::{
    result_bytes, Delivery, Fetch, Held, KeepRefused, ParkedCalls, RequestId, KEPT_RESULT_SECS,
    NO_LONGER_AVAILABLE, UNKNOWN_REQUEST,
};
use crate::ratelimit::{RATE_LIMITED_MESSAGE, RATE_LIMITED_OUTCOME};
use crate::store::{
    ACTIVITY_RETENTION_DAYS, MAX_DEVICES_PER_USER, STORE_UNAVAILABLE_OUTCOME, UNAVAILABLE_MESSAGE,
};

/// Who the person is signed in as, their computers, their calls in the last
/// 30 days and the limits that apply.
pub const WHO_AM_I: &str = "who_am_i";
/// The status or result of a call that answered "still running" or
/// "waiting for you to allow this".
pub const GET_TOOL_RESULT: &str = "get_tool_result";
/// The person's calls the relay is holding past their request's wait.
pub const LIST_REMOTE_TOOL_CALLS: &str = "list_remote_tool_calls";
/// A panel asks the relay to keep a call's result for longer.
pub const KEEP_TOOL_RESULT: &str = "keep_tool_result";
/// This module's tools, in the order they are listed.
pub const TOOLS: &[&str] = &[
    GET_TOOL_RESULT,
    LIST_REMOTE_TOOL_CALLS,
    KEEP_TOOL_RESULT,
    WHO_AM_I,
];
/// The `_meta` key a "still running" or "waiting" reply carries the call's
/// id under, for an app that reads it rather than the text.
pub const CALL_ID_META: &str = "io.vitruvian/call_id";
/// The argument naming a call.
const CALL_ID: &str = "call_id";
/// Most calls `list_remote_tool_calls` shows (newest first).
pub const MAX_LISTED_CALLS: usize = 50;
/// The outcome recorded for a call whose result the relay let go of.
pub const NO_LONGER_AVAILABLE_OUTCOME: &str = "no_longer_available";

/// The tools the relay answers itself: their activity rows are not calls to
/// a computer, so `who_am_i` leaves them out of its count. Any tool the
/// relay answers belongs here.
pub(super) fn relay_answered() -> Vec<&'static str> {
    let mut tools = vec![
        super::CHECK_REQUEST,
        super::LIST_DEVICES,
        super::RELAY_HELP,
        super::WAIT_FOR_STATUS,
        super::RECENT_STATUS,
        super::READ_RESOURCE_LOG,
    ];
    tools.extend(TOOLS);
    tools.extend(crate::support::TOOL_NAMES);
    tools
}

/// Outcomes of calls that never sent anything to a computer: refused for
/// going too fast, no such computer, the database or the computer not
/// there, a JSON-RPC id already running, or the same call already running
/// (a retry that joined it: `rejoined`, which the dashboard still lists, and
/// the rare call id the registry already had: `duplicate`). Left out of
/// `who_am_i`'s count, so one long call retried twice counts once.
const NOT_SENT: &[&str] = &[
    RATE_LIMITED_OUTCOME,
    BAD_DEVICE_OUTCOME,
    STORE_UNAVAILABLE_OUTCOME,
    "offline",
    "duplicate",
    "rejoined",
    DUPLICATE_ID_OUTCOME,
    NO_ANSWER_OUTCOME,
];

pub(super) fn defs() -> Vec<Value> {
    let call_id_schema = |what: &str| {
        json!({
            "type": "object",
            "properties": {
                CALL_ID: {"type": "string", "description": what},
            },
            "required": [CALL_ID],
        })
    };
    vec![
        json!({
            "name": GET_TOOL_RESULT,
            "description": "Read the status or final result of a call that answered \"still running\" or \"waiting for you to allow this\" with a call_id. Do not send the original call again while it is running or waiting for approval: ask again with this instead.",
            "inputSchema": call_id_schema("The call_id from the still-running or waiting reply."),
        }),
        json!({
            "name": LIST_REMOTE_TOOL_CALLS,
            "description": "List your recent calls that ran past the relay's wait and continued in the background, or are waiting for approval: call_id, computer, tool, state, when each started and whether it is kept. Never their arguments or results.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    DEVICE_ARG: {
                        "type": "string",
                        "description": "Optional: only this computer's calls. Its id or exact name, from list_devices.",
                    },
                },
            },
        }),
        json!({
            "name": KEEP_TOOL_RESULT,
            "description": "Used only by tool panels: keeps the full result of a call the person ran from a panel for up to 30 minutes after it finished, so get_tool_result can read it. It only works while the relay still holds the call (within 5 minutes of it finishing). The assistant never calls this.",
            "inputSchema": call_id_schema("The call_id of the call whose result to keep."),
            "_meta": {"ui": {"visibility": ["app"]}},
        }),
        json!({
            "name": WHO_AM_I,
            "description": "Who you are signed in as on this relay: your account id, your computers and whether each is online, how many calls you made in the last 30 days, and the limits that apply (there is no monthly quota).",
            "inputSchema": {"type": "object", "properties": {}},
        }),
    ]
}

/// The reply for a call that has not finished within the background reply
/// time: it goes on, and `get_tool_result` reads it.
pub(super) fn background_text(place: &str, id: &RequestId) -> String {
    format!(
        "Still running on {place}. Call {GET_TOOL_RESULT} with call_id \"{}\" to get the \
         result. Do not send the original call again; it is still running.",
        id.as_str()
    )
}

/// The reply to a `get_tool_result` for a call still running with no dialog
/// open: how long it has run, and to ask again rather than resend.
fn running_text(place: &str, id: &RequestId, secs: u64) -> String {
    format!(
        "Still running on {place}, started {secs} second{} ago. Call {GET_TOOL_RESULT} \
         with call_id \"{}\" again in a few seconds to get the result. Do not send the \
         original call again; it is still running.",
        if secs == 1 { "" } else { "s" },
        id.as_str()
    )
}

/// `result` with the call's id in its `_meta` ([`CALL_ID_META`]).
///
/// A `_meta` the result already carries (a tool panel's data) is kept: the
/// call id is added to it, and if the tool used the same key, ours wins.
pub(super) fn with_call_id(mut result: Value, id: &RequestId) -> Value {
    match result.get_mut("_meta").and_then(Value::as_object_mut) {
        Some(meta) => {
            meta.insert(CALL_ID_META.into(), json!(id.as_str()));
        }
        None => result["_meta"] = json!({ CALL_ID_META: id.as_str() }),
    }
    result
}

/// Which tool asked for a held call's result: they share the lookup and the
/// rules, and differ only in the words for a call still running.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked {
    /// The older tool, kept as it was for apps that use it.
    CheckRequest,
    GetToolResult,
}

impl Mcp {
    /// One of this module's tools. Each spends from a bucket of its own
    /// before it looks anything up: `who_am_i` from `list_devices`' (it asks
    /// the database), the other three from `check_request`'s (an app polls
    /// them while a call runs; polling must never use up the calls a person
    /// makes).
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn background_tool(
        &self,
        id: Value,
        tool: &str,
        arguments: &Value,
        endpoint: &str,
        caller: &Caller,
        log: &mut CallLog,
        delivery: &mut Option<Delivery>,
    ) -> Value {
        let limiter = if tool == WHO_AM_I {
            &self.own_limiter
        } else {
            &self.check_limiter
        };
        if limiter.check(&caller.subject).is_err() {
            return finish(
                log,
                RATE_LIMITED_OUTCOME,
                id,
                text_result(RATE_LIMITED_MESSAGE, true),
            );
        }
        if tool == WHO_AM_I {
            let (outcome_, result) = self.who_am_i(caller, endpoint).await;
            return finish(log, outcome_, id, result);
        }
        if tool == LIST_REMOTE_TOOL_CALLS {
            let (outcome_, result) = self.list_remote_tool_calls(arguments, caller).await;
            return finish(log, outcome_, id, result);
        }
        let Some(call_id) = arguments.get(CALL_ID).and_then(Value::as_str) else {
            log.outcome = BAD_ARGUMENTS_OUTCOME;
            return rpc_error(
                id,
                -32602,
                &format!("Invalid params: {tool} needs a call_id"),
            );
        };
        let call_id = RequestId::parse(call_id);
        if tool == GET_TOOL_RESULT {
            return self
                .fetch_result(id, &call_id, Asked::GetToolResult, caller, log, delivery)
                .await;
        }
        let (outcome_, result) = self.keep_tool_result(&call_id, caller);
        finish(log, outcome_, id, result)
    }

    /// The result of a call the relay holds for the person (`get_tool_result`
    /// and `check_request`): the one lookup ([`Mcp::owned_request`]), then a
    /// short wait (`approval_reply`) for it to finish. Someone else's id, an
    /// expired one and one that never was all get [`UNKNOWN_REQUEST`].
    pub(super) async fn fetch_result(
        &self,
        id: Value,
        request_id: &RequestId,
        asked: Asked,
        caller: &Caller,
        log: &mut CallLog,
        delivery: &mut Option<Delivery>,
    ) -> Value {
        let Some(owned) = self.owned_request(&caller.subject, request_id) else {
            log.outcome = UNKNOWN_REQUEST_OUTCOME;
            return rpc_result(id, text_result(UNKNOWN_REQUEST, true));
        };
        // Waits on the request `owned_request` returned, and does not ask
        // whose it is again: that was decided once, above.
        match ParkedCalls::wait_for(&owned, self.approval_reply).await {
            Fetch::Done(done) => {
                *delivery = Some(self.parked.delivery(request_id));
                match done {
                    // Exactly what the original call would have answered.
                    Ok(r) => {
                        log.result_bytes = result_bytes(&r);
                        log.outcome = if r.is_error { "tool_error" } else { "ok" };
                        rpc_result(id, tool_result(r))
                    }
                    Err(e) => {
                        log.outcome = outcome(e);
                        let said = self.failure_text(e, &owned.device_id).await;
                        rpc_result(id, text_result(&said, true))
                    }
                }
            }
            Fetch::Waiting => {
                // Only a call whose device reported a dialog is "waiting for
                // you": one that never did is still being worked on.
                let place = self.place_of(&owned.device_id).await;
                let text = if owned.handle().approval_reported() {
                    log.outcome = "waiting_approval";
                    waiting_text(&place, request_id)
                } else {
                    log.outcome = "still_working";
                    match asked {
                        Asked::CheckRequest => still_working_text(&place, request_id),
                        Asked::GetToolResult => {
                            running_text(&place, request_id, owned.started_at.elapsed().as_secs())
                        }
                    }
                };
                let result = text_result(&text, false);
                match asked {
                    Asked::CheckRequest => rpc_result(id, result),
                    Asked::GetToolResult => rpc_result(id, with_call_id(result, request_id)),
                }
            }
            // Expired while it was waited for.
            Fetch::Unknown => {
                log.outcome = UNKNOWN_REQUEST_OUTCOME;
                rpc_result(id, text_result(UNKNOWN_REQUEST, true))
            }
            // The relay let go of it (no room): said plainly, as theirs.
            Fetch::Dropped => {
                log.outcome = NO_LONGER_AVAILABLE_OUTCOME;
                rpc_result(id, text_result(NO_LONGER_AVAILABLE, true))
            }
        }
    }

    /// `keep_tool_result`: the person's own held call's result stays for
    /// [`KEPT_RESULT_SECS`] after it finished, within the caps
    /// ([`crate::parked::ParkedCalls::keep_long`]).
    fn keep_tool_result(&self, call_id: &RequestId, caller: &Caller) -> (&'static str, Value) {
        let kept = match self.owned_request(&caller.subject, call_id) {
            Some(owned) => self.parked.keep_long(&owned),
            None => Err(KeepRefused::Unknown),
        };
        match kept {
            Ok(()) => (
                "kept",
                with_call_id(
                    text_result(
                        &format!(
                            "Kept. {GET_TOOL_RESULT} with call_id \"{}\" can read this call's \
                             result for up to {} minutes after it finished.",
                            call_id.as_str(),
                            KEPT_RESULT_SECS / 60
                        ),
                        false,
                    ),
                    call_id,
                ),
            ),
            Err(KeepRefused::Unknown) => {
                (UNKNOWN_REQUEST_OUTCOME, text_result(UNKNOWN_REQUEST, true))
            }
            Err(KeepRefused::Gone) => (
                NO_LONGER_AVAILABLE_OUTCOME,
                text_result(NO_LONGER_AVAILABLE, true),
            ),
            Err(refused) => ("keep_refused", text_result(refused.message(), true)),
        }
    }

    /// The person's held calls: the one lookup behind
    /// `list_remote_tool_calls`, so it can never list anyone else's.
    fn held_calls(&self, subject: &str) -> Vec<Held> {
        // The canary's deliberate break (BUILD: `relay_broken_request_ownership`,
        // run by `:vitruvian_relay_isolation_request_canary_test`, which must
        // see the isolation tests fail). Set on no build that ships.
        #[cfg(relay_broken_request_ownership)]
        {
            let _ = subject;
            self.parked.held_by_anyone(usize::MAX)
        }
        #[cfg(not(relay_broken_request_ownership))]
        self.parked.held(subject, usize::MAX)
    }

    /// `list_remote_tool_calls`: the person's held calls, newest first, at
    /// most [`MAX_LISTED_CALLS`]; for one computer when `device` names one of
    /// theirs. Ids, names, states and ages only.
    async fn list_remote_tool_calls(
        &self,
        arguments: &Value,
        caller: &Caller,
    ) -> (&'static str, Value) {
        let mut args = arguments.clone();
        let only = match take_device_argument(&mut args) {
            Ok(None) => None,
            Ok(Some(wanted)) => match self.resolve_device(&caller.subject, &wanted).await {
                Resolved::Found(d) => Some(d),
                Resolved::Ambiguous => {
                    return (BAD_DEVICE_OUTCOME, text_result(AMBIGUOUS_DEVICE, true))
                }
                Resolved::Unavailable => {
                    return (
                        STORE_UNAVAILABLE_OUTCOME,
                        text_result(UNAVAILABLE_MESSAGE, true),
                    )
                }
                Resolved::NoMatch => {
                    return (BAD_DEVICE_OUTCOME, text_result(NO_SUCH_DEVICE, true))
                }
            },
            Err(BadDevice::Empty) => {
                return (BAD_DEVICE_OUTCOME, text_result(EMPTY_DEVICE_ARG, true))
            }
            Err(BadDevice::NotText) => {
                return (BAD_DEVICE_OUTCOME, text_result(BAD_DEVICE_ARG, true))
            }
        };
        let mut held = self.held_calls(&caller.subject);
        if let Some(d) = &only {
            held.retain(|h| &h.device_id == d);
        }
        let more = held.len().saturating_sub(MAX_LISTED_CALLS);
        held.truncate(MAX_LISTED_CALLS);
        // The computers' names, if the database answers in time; a call is
        // still listed without one.
        let names: Vec<(String, String)> =
            match tokio::time::timeout(DEVICE_LOOKUP_LIMIT, self.owned_devices(&caller.subject))
                .await
            {
                Ok(Ok(mine)) => mine.into_iter().map(|d| (d.device_id, d.name)).collect(),
                _ => Vec::new(),
            };
        let calls: Vec<Value> = held
            .iter()
            .map(|h| {
                let name = names.iter().find(|(id, _)| *id == h.device_id);
                json!({
                    "call_id": h.id.as_str(),
                    "computer": name.map(|(_, n)| n.as_str()),
                    "computer_id": h.device_id,
                    "tool": h.tool,
                    "state": h.state.label(),
                    "started_seconds_ago": h.started_at.elapsed().as_secs(),
                    "kept": h.kept_long,
                })
            })
            .collect();
        let mut answer = json!({
            "calls": calls,
            "how_to_use": format!(
                "Call {GET_TOOL_RESULT} with a call_id to read that call's status or result. \
                 A finished call's result is held for {} minutes ({} when kept), then dropped.",
                PARKED_RESULT_SECS / 60,
                KEPT_RESULT_SECS / 60
            ),
        });
        if more > 0 {
            answer["more_not_shown"] = json!(more);
        }
        (
            "ok",
            text_result(
                &serde_json::to_string_pretty(&answer).expect("JSON serializes"),
                false,
            ),
        )
    }

    /// `who_am_i`: the signed-in account, its computers, its calls in the
    /// last 30 days and the limits. The relay knows a person by their
    /// sign-in id only (the token gives it no name or email), and it only
    /// counts as far back as it keeps the activity list.
    async fn who_am_i(&self, caller: &Caller, endpoint: &str) -> (&'static str, Value) {
        let unavailable = || {
            (
                STORE_UNAVAILABLE_OUTCOME,
                text_result(UNAVAILABLE_MESSAGE, true),
            )
        };
        let Ok(mine) = self.owned_devices(&caller.subject).await else {
            return unavailable();
        };
        let now = SystemTime::now();
        let window = Duration::from_secs(ACTIVITY_RETENTION_DAYS * 24 * 60 * 60);
        let since = now.checked_sub(window).unwrap_or(SystemTime::UNIX_EPOCH);
        let Ok(calls) = self
            .store
            .activity_count_since(&caller.subject, since, &relay_answered(), NOT_SENT)
            .await
        else {
            return unavailable();
        };
        let computers: Vec<Value> = mine
            .iter()
            .map(|d| {
                json!({
                    "id": d.device_id,
                    "name": d.name,
                    "online": self.registry.tools(&d.device_id).is_some(),
                    "last_seen_ago": ago(d.last_seen, now),
                    "this_endpoint": d.device_id == endpoint,
                })
            })
            .collect();
        let answer = json!({
            "account": {
                "subject": caller.subject,
                "signed_in_app": caller.client_id,
                "about": "The relay knows you by this sign-in id. It is not given your name or email, so it has none to show.",
            },
            "computers": computers,
            "calls_last_30_days": calls,
            "calls_counted": format!(
                "Tool calls to your computers in the last {ACTIVITY_RETENTION_DAYS} days. The \
                 relay's own tools (like this one) and calls that never reached a computer are \
                 not counted. The relay keeps its activity list for {ACTIVITY_RETENTION_DAYS} \
                 days, so it cannot count further back."
            ),
            "limits": {
                "calls_per_minute": self.limiter.per_minute(),
                "calls_at_once_after_a_pause": self.limiter.burst(),
                "result_checks_per_minute": self.check_limiter.per_minute(),
                "result_checks_note": "get_tool_result, check_request, list_remote_tool_calls, keep_tool_result, panels and status tools share this.",
                "relay_tools_per_minute": self.own_limiter.per_minute(),
                "relay_tools_note": "list_devices, relay_help and who_am_i share this.",
                "computers_at_most": MAX_DEVICES_PER_USER,
                "monthly_quota": Value::Null,
                "usage_percentage": Value::Null,
                "about": "There is no monthly quota, so there is no usage percentage. The only limits are these per-minute ones, which stop a runaway loop.",
            },
        });
        (
            "ok",
            text_result(
                &serde_json::to_string_pretty(&answer).expect("JSON serializes"),
                false,
            ),
        )
    }
}

/// Records how a call of this module's ended and wraps its result.
fn finish(log: &mut CallLog, outcome_: &'static str, id: Value, result: Value) -> Value {
    log.outcome = outcome_;
    log.result_bytes = result["content"].to_string().len();
    rpc_result(id, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    use tokio::sync::mpsc;
    use vitruvian_relay_protocol::{Call, CallResult, ToConnector, ToolDef};

    use crate::devices::NewDevice;
    use crate::parked::{CallHandle, RejoinKey, MAX_KEPT_PER_PERSON};
    use crate::registry::{ConnectionId, Registry};
    use crate::store::{ActivityRow, MemStore, Store};
    use crate::LogSink;

    const ALICE: &str = "alice";
    const BOB: &str = "bob";
    /// The short times these tests run on: the 10 s approval reply, the 12 s
    /// background reply and the 300 s parked result of production, scaled
    /// down (the relay's tokio has no paused clock: `test-util` would reach
    /// the production build through the crate hub).
    /// Each a clear step from the next (150 ms against 1.5 s), so a busy
    /// machine cannot make one pass for another.
    const APPROVAL: Duration = Duration::from_millis(150);
    const BACKGROUND: Duration = Duration::from_millis(1500);
    const PARKED: Duration = Duration::from_millis(1500);
    const KEPT: Duration = Duration::from_secs(10);
    /// Longer than anything here should take.
    const PATIENCE: Duration = Duration::from_secs(10);

    fn caller(sub: &str) -> Caller {
        Caller {
            subject: sub.into(),
            client_id: "claude".into(),
        }
    }

    struct World {
        m: Arc<Mcp>,
        reg: Registry,
        store: Arc<MemStore>,
    }

    /// Alice has "Studio Mac" (d1) and "Laptop" (d2); Bob has "Bob's Mac"
    /// (b1). None is online until a test connects it.
    async fn world() -> World {
        world_with_budget(Duration::from_secs(
            vitruvian_relay_protocol::CALL_BUDGET_SECS,
        ))
        .await
    }

    /// As [`world`], with the call budget given.
    async fn world_with_budget(call_budget: Duration) -> World {
        let reg = Registry::new();
        let store = Arc::new(MemStore::new());
        for (id, owner, name) in [
            ("d1", ALICE, "Studio Mac"),
            ("d2", ALICE, "Laptop"),
            ("b1", BOB, "Bob's Mac"),
        ] {
            store
                .insert_device(&NewDevice {
                    device_id: id.into(),
                    owner_sub: owner.into(),
                    name: name.into(),
                    public_key_ed25519: [1; 32],
                })
                .await
                .unwrap();
        }
        let log: LogSink = Arc::new(|_| {});
        let m = Mcp::new(reg.clone(), call_budget, log, store.clone())
            .with_parking(APPROVAL, Duration::from_secs(30), PARKED)
            .with_kept_result(KEPT)
            .with_background_reply(BACKGROUND);
        World {
            m: Arc::new(m),
            reg,
            store,
        }
    }

    impl World {
        /// `device` connects with one tool, `run`.
        fn online(&self, device: &str) -> (ConnectionId, mpsc::Receiver<ToConnector>) {
            let (tx, rx) = mpsc::channel(32);
            let tool = ToolDef {
                name: "run".into(),
                description: "".into(),
                input_schema: json!({"type": "object"}),
                ..Default::default()
            };
            (self.reg.connect(device, vec![tool], tx), rx)
        }

        /// `device` connects with `run` and desktop-commander's
        /// `approve_reviewed_call`, which only a panel calls
        /// (`visibility: ["app"]`, as 0.3.6 lists it).
        fn online_with_panel_tool(
            &self,
            device: &str,
        ) -> (ConnectionId, mpsc::Receiver<ToConnector>) {
            let (tx, rx) = mpsc::channel(32);
            let def = |name: &str, meta: Option<Value>| ToolDef {
                name: name.into(),
                description: "".into(),
                input_schema: json!({"type": "object"}),
                meta,
                ..Default::default()
            };
            let tools = vec![
                def("run", None),
                def(
                    "approve_reviewed_call",
                    Some(json!({"ui": {"visibility": ["app"]}})),
                ),
            ];
            (self.reg.connect(device, tools, tx), rx)
        }

        /// One request, as `who` on `device`'s address, in session `s1`.
        fn ask(&self, who: &str, device: &str, body: Value) -> tokio::task::JoinHandle<Value> {
            let (m, who, device) = (self.m.clone(), who.to_string(), device.to_string());
            tokio::spawn(async move {
                m.handle(&body, &device, &caller(&who), Some("s1"))
                    .await
                    .unwrap()
            })
        }

        async fn answer(&self, who: &str, device: &str, body: Value) -> Value {
            tokio::time::timeout(PATIENCE, self.ask(who, device, body))
                .await
                .expect("answered in time")
                .unwrap()
        }

        fn reply(&self, device: &str, conn: ConnectionId, call_id: &str, text: &str) {
            assert!(self.reg.complete(
                device,
                conn,
                CallResult {
                    call_id: call_id.into(),
                    content: json!([{"type": "text", "text": text}]),
                    is_error: false,
                    truncated: false,
                    structured_content: None,
                    meta: None,
                },
            ));
        }
    }

    fn call(id: u64, tool: &str, args: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
               "params": {"name": tool, "arguments": args}})
    }

    fn get(id: u64, call_id: &str) -> Value {
        call(id, GET_TOOL_RESULT, json!({ CALL_ID: call_id }))
    }

    fn keep(id: u64, call_id: &str) -> Value {
        call(id, KEEP_TOOL_RESULT, json!({ CALL_ID: call_id }))
    }

    fn text(v: &Value) -> &str {
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("no text: {v}"))
    }

    fn call_id_of(v: &Value) -> String {
        v["result"]["_meta"][CALL_ID_META]
            .as_str()
            .unwrap_or_else(|| panic!("no call id: {v}"))
            .to_string()
    }

    async fn next_call(rx: &mut mpsc::Receiver<ToConnector>) -> vitruvian_relay_protocol::Call {
        loop {
            match tokio::time::timeout(PATIENCE, rx.recv()).await {
                Ok(Some(ToConnector::Call(c))) => return c,
                Ok(Some(_)) => continue,
                other => panic!("no call reached the computer: {other:?}"),
            }
        }
    }

    /// A call the computer is still working on answers "still running" at
    /// the background time, with its id, and is not an error. The call goes
    /// on, and `get_tool_result` gets exactly what the call answered.
    #[tokio::test]
    async fn a_slow_call_answers_still_running_then_get_tool_result_has_the_result() {
        let w = world().await;
        let (conn, mut rx) = w.online("d1");
        let started = Instant::now();
        let first = w.ask(ALICE, "d1", call(1, "run", json!({"command": "make"})));
        let sent = next_call(&mut rx).await;
        let r = tokio::time::timeout(PATIENCE, first)
            .await
            .unwrap()
            .unwrap();
        let took = started.elapsed();
        assert!(
            took >= BACKGROUND,
            "answered before the background time: {took:?}"
        );
        assert!(took < BACKGROUND * 3, "answered long after it: {took:?}");
        assert_eq!(r["result"]["isError"], false, "{r}");
        let id = call_id_of(&r);
        assert_eq!(
            text(&r),
            background_text("\"Studio Mac\"", &RequestId::parse(&id))
        );
        assert!(text(&r).contains(&format!("call_id \"{id}\"")));
        assert!(text(&r).contains("Do not send the original call again"));

        // Still running: how long, and to ask again rather than resend.
        let r = w.answer(ALICE, "d1", get(2, &id)).await;
        assert_eq!(r["result"]["isError"], false, "{r}");
        assert!(
            text(&r).starts_with("Still running on \"Studio Mac\", started "),
            "{r}"
        );
        assert!(text(&r).contains("again in a few seconds"), "{r}");
        assert!(
            text(&r).contains("Do not send the original call again"),
            "{r}"
        );
        assert_eq!(call_id_of(&r), id);

        // The computer answers: exactly that, as the call would have had it.
        w.reply("d1", conn, &sent.call_id, "built");
        let r = w.answer(ALICE, "d1", get(3, &id)).await;
        assert_eq!(
            r["result"],
            json!({"content": [{"type": "text", "text": "built"}], "isError": false,
                   "resultType": "complete"})
        );
        // Asked again, it is still there until the parked time is up.
        let r = w.answer(ALICE, "d1", get(4, &id)).await;
        assert_eq!(text(&r), "built");
    }

    /// A held call's result keeps the parts a tool panel reads: both when
    /// the call itself finishes late (`get_tool_result`) and when asked
    /// again, and the older `check_request` gives the same.
    #[tokio::test]
    async fn a_held_result_keeps_its_structured_content_and_meta() {
        let w = world().await;
        let (conn, mut rx) = w.online("d1");
        let first = w.ask(ALICE, "d1", call(1, "run", json!({"command": "make"})));
        let sent = next_call(&mut rx).await;
        let r = tokio::time::timeout(PATIENCE, first)
            .await
            .unwrap()
            .unwrap();
        let id = call_id_of(&r);
        assert!(w.reg.complete(
            "d1",
            conn,
            CallResult {
                call_id: sent.call_id,
                content: json!([{"type": "text", "text": "reviewed"}]),
                is_error: false,
                truncated: false,
                structured_content: Some(json!({"review": {"id": "r1"}})),
                meta: Some(json!({"desktop-commander/approval": "x"})),
            },
        ));
        for (n, r) in [
            w.answer(ALICE, "d1", get(2, &id)).await,
            w.answer(ALICE, "d1", get(3, &id)).await,
            w.answer(
                ALICE,
                "d1",
                call(4, super::super::CHECK_REQUEST, json!({"request_id": id})),
            )
            .await,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(text(&r), "reviewed", "ask {n}: {r}");
            assert_eq!(
                r["result"]["structuredContent"],
                json!({"review": {"id": "r1"}}),
                "ask {n}: {r}"
            );
            assert_eq!(
                r["result"]["_meta"],
                json!({"desktop-commander/approval": "x"}),
                "ask {n}: {r}"
            );
        }
    }

    /// The call id goes into a result's `_meta` beside what is there, and
    /// does not replace it; the relay's own key wins a clash.
    #[test]
    fn the_call_id_is_added_to_a_meta_already_there() {
        let id = RequestId::parse("req_1");
        let r = with_call_id(
            json!({"content": [], "isError": false,
                   "_meta": {"desktop-commander/approval": "x", CALL_ID_META: "theirs"}}),
            &id,
        );
        assert_eq!(
            r["_meta"],
            json!({"desktop-commander/approval": "x", CALL_ID_META: "req_1"})
        );
        // No `_meta`, or one that is not an object: just the id.
        for before in [
            json!({"content": []}),
            json!({"content": [], "_meta": "no"}),
        ] {
            assert_eq!(
                with_call_id(before, &id)["_meta"],
                json!({ CALL_ID_META: "req_1" })
            );
        }
    }

    /// An approval dialog that opens before the background time keeps its
    /// own reply and words (now naming `get_tool_result`), at the approval
    /// time; `get_tool_result` and `check_request` both say it is waiting.
    #[tokio::test]
    async fn an_open_dialog_keeps_its_own_reply_at_the_approval_time() {
        let w = world().await;
        let (conn, mut rx) = w.online("d1");
        let started = Instant::now();
        let first = w.ask(ALICE, "d1", call(1, "run", json!({"command": "rm"})));
        let sent = next_call(&mut rx).await;
        assert!(w.reg.pending(conn, &sent.call_id));
        let r = tokio::time::timeout(PATIENCE, first)
            .await
            .unwrap()
            .unwrap();
        let took = started.elapsed();
        assert!(
            took >= APPROVAL && took < BACKGROUND,
            "the dialog's reply came at {took:?}"
        );
        let id = call_id_of(&r);
        assert_eq!(
            text(&r),
            waiting_text("\"Studio Mac\"", &RequestId::parse(&id))
        );
        assert!(text(&r).contains(&format!("Call get_tool_result with call_id \"{id}\"")));
        let r = w.answer(ALICE, "d1", get(2, &id)).await;
        assert!(
            text(&r).starts_with("Waiting for you to allow this on \"Studio Mac\"."),
            "{r}"
        );
        let r = w
            .answer(
                ALICE,
                "d1",
                call(3, super::super::CHECK_REQUEST, json!({"request_id": id})),
            )
            .await;
        assert!(text(&r).starts_with("Waiting for you to allow this"), "{r}");
        w.reply("d1", conn, &sent.call_id, "removed");
        assert_eq!(text(&w.answer(ALICE, "d1", get(4, &id)).await), "removed");
    }

    /// `check_request` keeps working on a call that went on in the
    /// background, in its own older words and with its old argument.
    #[tokio::test]
    async fn check_request_still_reads_a_backgrounded_call_in_its_own_words() {
        let w = world().await;
        let (conn, mut rx) = w.online("d1");
        let first = w.ask(ALICE, "d1", call(1, "run", json!({})));
        let sent = next_call(&mut rx).await;
        let id = call_id_of(
            &tokio::time::timeout(PATIENCE, first)
                .await
                .unwrap()
                .unwrap(),
        );
        let check = |n| call(n, super::super::CHECK_REQUEST, json!({"request_id": id}));
        let r = w.answer(ALICE, "d1", check(2)).await;
        assert_eq!(
            text(&r),
            still_working_text("\"Studio Mac\"", &RequestId::parse(&id))
        );
        assert!(r["result"].get("_meta").is_none(), "{r}");
        w.reply("d1", conn, &sent.call_id, "done");
        assert_eq!(text(&w.answer(ALICE, "d1", check(3)).await), "done");
    }

    /// The same call again after the "still running" reply joins the call
    /// (nothing new reaches the computer, the same id comes back), and a
    /// request that joined it and is cancelled stops it.
    #[tokio::test]
    async fn a_retry_joins_a_backgrounded_call_and_a_cancel_on_it_stops_it() {
        let w = world().await;
        let (_conn, mut rx) = w.online("d1");
        let args = json!({"command": "sleep 60"});
        let first = w.ask(ALICE, "d1", call(1, "run", args.clone()));
        let sent = next_call(&mut rx).await;
        let id = call_id_of(
            &tokio::time::timeout(PATIENCE, first)
                .await
                .unwrap()
                .unwrap(),
        );

        let again = w.answer(ALICE, "d1", call(2, "run", args.clone())).await;
        assert_eq!(call_id_of(&again), id, "{again}");
        assert!(text(&again).starts_with("Still running on"), "{again}");
        assert!(
            tokio::time::timeout(Duration::from_millis(100), rx.recv())
                .await
                .is_err(),
            "the retry reached the computer"
        );

        // A third, cancelled while it waits: the call stops.
        let third = w.ask(ALICE, "d1", call(3, "run", args));
        tokio::time::sleep(Duration::from_millis(50)).await;
        w.m.handle(
            &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                    "params": {"requestId": 3}}),
            "d1",
            &caller(ALICE),
            Some("s1"),
        )
        .await;
        let r = tokio::time::timeout(PATIENCE, third)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(r["error"]["code"], -32800, "{r}");
        match tokio::time::timeout(PATIENCE, rx.recv()).await {
            Ok(Some(ToConnector::Cancel { call_id })) => assert_eq!(call_id, sent.call_id),
            other => panic!("the computer was not told to stop: {other:?}"),
        }
        assert_eq!(
            text(&w.answer(ALICE, "d1", get(4, &id)).await),
            UNKNOWN_REQUEST
        );
    }

    /// The relay's own tools never answer "still running": they are not
    /// computer calls. Here `get_tool_result` waits its own short wait, past
    /// a background time that is almost nothing.
    #[tokio::test]
    async fn the_relays_own_tools_are_never_backgrounded() {
        let mut w = world().await;
        w.m = Arc::new(
            Mcp::new(
                w.reg.clone(),
                Duration::from_secs(60),
                Arc::new(|_| {}),
                w.store.clone(),
            )
            .with_parking(APPROVAL, Duration::from_secs(30), PARKED)
            .with_background_reply(Duration::from_millis(1)),
        );
        let (_conn, mut rx) = w.online("d1");
        let r = w.answer(ALICE, "d1", call(1, "run", json!({}))).await;
        let _ = next_call(&mut rx).await;
        let id = call_id_of(&r);
        let started = Instant::now();
        let r = w.answer(ALICE, "d1", get(2, &id)).await;
        assert!(started.elapsed() >= APPROVAL, "{:?}", started.elapsed());
        assert!(text(&r).contains(", started "), "{r}");
        for tool in [WHO_AM_I, LIST_REMOTE_TOOL_CALLS] {
            let r = w.answer(ALICE, "d1", call(3, tool, json!({}))).await;
            assert!(r["result"].get("_meta").is_none(), "{tool}: {r}");
        }
    }

    /// The list is the caller's own held calls: ids, names, states and ages,
    /// never arguments; `device` narrows it to one of their computers.
    #[tokio::test]
    async fn list_shows_only_the_callers_held_calls_and_never_their_arguments() {
        let w = world().await;
        let (_c1, mut rx1) = w.online("d1");
        let (_c2, mut rx2) = w.online("d2");
        let (_cb, mut rxb) = w.online("b1");
        let a1 = w.ask(ALICE, "d1", call(1, "run", json!({"secret": "hunter2"})));
        let a2 = w.ask(ALICE, "d2", call(2, "run", json!({"secret": "swordfish"})));
        let b1 = w.ask(BOB, "b1", call(3, "run", json!({"secret": "bobs"})));
        for rx in [&mut rx1, &mut rx2, &mut rxb] {
            next_call(rx).await;
        }
        let alices = [
            call_id_of(&a1.await.unwrap()),
            call_id_of(&a2.await.unwrap()),
        ];
        let bobs = call_id_of(&b1.await.unwrap());

        let list = |v: &Value| -> Value { serde_json::from_str(text(v)).unwrap() };
        let r = w
            .answer(ALICE, "d1", call(4, LIST_REMOTE_TOOL_CALLS, json!({})))
            .await;
        assert_eq!(r["result"]["isError"], false, "{r}");
        let body = text(&r);
        for secret in ["hunter2", "swordfish", "bobs", &bobs, "Bob's Mac"] {
            assert!(
                !body.contains(secret),
                "{secret} is in Alice's list: {body}"
            );
        }
        let calls = list(&r)["calls"].as_array().unwrap().clone();
        let mut ids: Vec<&str> = calls
            .iter()
            .map(|c| c["call_id"].as_str().unwrap())
            .collect();
        ids.sort();
        let mut want = [alices[0].as_str(), alices[1].as_str()];
        want.sort();
        assert_eq!(ids, want);
        for c in &calls {
            assert_eq!(c["tool"], "run");
            assert_eq!(c["state"], "running");
            assert_eq!(c["kept"], false);
            assert!(c["started_seconds_ago"].is_u64());
            assert!(c.get("arguments").is_none() && c.get("result").is_none());
        }

        // One computer, by name.
        let r = w
            .answer(
                ALICE,
                "d1",
                call(5, LIST_REMOTE_TOOL_CALLS, json!({"device": "laptop"})),
            )
            .await;
        let only = list(&r)["calls"].as_array().unwrap().clone();
        assert_eq!(only.len(), 1, "{r}");
        assert_eq!(only[0]["call_id"], alices[1].as_str());
        assert_eq!(only[0]["computer"], "Laptop");
        assert_eq!(only[0]["computer_id"], "d2");
        // Bob's computer is no computer of hers.
        let r = w
            .answer(
                ALICE,
                "d1",
                call(6, LIST_REMOTE_TOOL_CALLS, json!({"device": "b1"})),
            )
            .await;
        assert_eq!(text(&r), NO_SUCH_DEVICE);
        // And Bob sees his and none of hers.
        let r = w
            .answer(BOB, "b1", call(7, LIST_REMOTE_TOOL_CALLS, json!({})))
            .await;
        let his = list(&r)["calls"].as_array().unwrap().clone();
        assert_eq!(his.len(), 1);
        assert_eq!(his[0]["call_id"], bobs.as_str());
        assert!(!text(&r).contains("hunter2"));
    }

    /// `keep_tool_result` keeps a finished call's result past the parked
    /// time (and past its being handed over), so `get_tool_result` can read
    /// it again; one not kept is gone. Someone else's id, or one that never
    /// was, gets the unknown text and keeps nothing.
    #[tokio::test]
    async fn keep_tool_result_keeps_a_result_past_the_parked_time() {
        let w = world().await;
        let (conn, mut rx) = w.online("d1");
        let (bconn, mut rxb) = w.online("b1");
        let kept = w.ask(ALICE, "d1", call(1, "run", json!({"n": 1})));
        let k = next_call(&mut rx).await;
        let plain = w.ask(ALICE, "d1", call(2, "run", json!({"n": 2})));
        let p = next_call(&mut rx).await;
        let bobs = w.ask(BOB, "b1", call(3, "run", json!({})));
        let b = next_call(&mut rxb).await;
        let (kept, plain, bobs) = (
            call_id_of(&kept.await.unwrap()),
            call_id_of(&plain.await.unwrap()),
            call_id_of(&bobs.await.unwrap()),
        );
        w.reply("d1", conn, &k.call_id, "kept result");
        w.reply("d1", conn, &p.call_id, "plain result");
        w.reply("b1", bconn, &b.call_id, "bob's result");
        // Each handed over once.
        for (id, who, dev) in [
            (&kept, ALICE, "d1"),
            (&plain, ALICE, "d1"),
            (&bobs, BOB, "b1"),
        ] {
            assert!(text(&w.answer(who, dev, get(9, id)).await).ends_with("result"));
        }

        let r = w.answer(ALICE, "d1", keep(4, &kept)).await;
        assert_eq!(r["result"]["isError"], false, "{r}");
        assert!(text(&r).starts_with("Kept."), "{r}");
        assert!(text(&r).contains("30 minutes"), "{r}");
        // Alice keeping Bob's, and an id nobody has: the same unknown text.
        for id in [bobs.as_str(), "r_0123456789abcdef"] {
            let r = w.answer(ALICE, "d1", keep(5, id)).await;
            assert_eq!(text(&r), UNKNOWN_REQUEST);
            assert_eq!(r["result"]["isError"], true);
        }

        tokio::time::sleep(PARKED + Duration::from_secs(1)).await;
        assert_eq!(
            text(&w.answer(ALICE, "d1", get(6, &kept)).await),
            "kept result"
        );
        assert_eq!(
            text(&w.answer(ALICE, "d1", get(7, &plain)).await),
            UNKNOWN_REQUEST
        );
        assert_eq!(
            text(&w.answer(BOB, "b1", get(8, &bobs)).await),
            UNKNOWN_REQUEST,
            "Alice's try kept Bob's result"
        );
        let r = w
            .answer(ALICE, "d1", call(9, LIST_REMOTE_TOOL_CALLS, json!({})))
            .await;
        let listed: Value = serde_json::from_str(text(&r)).unwrap();
        assert_eq!(listed["calls"][0]["call_id"], kept.as_str());
        assert_eq!(listed["calls"][0]["kept"], true);
        assert_eq!(listed["calls"][0]["state"], "finished");
    }

    /// Past the per-person cap a keep is refused in plain words, and the
    /// ones already kept stay.
    #[tokio::test]
    async fn keep_tool_result_refuses_past_the_cap() {
        let w = world().await;
        let mut ids = Vec::new();
        for n in 0..=MAX_KEPT_PER_PERSON {
            // Calls to a computer that is not connected end at once.
            let h = CallHandle::start(
                &w.reg,
                "d1",
                Call {
                    call_id: format!("c{n}"),
                    tool: "run".into(),
                    arguments: json!({}),
                    deadline_ms: 60_000,
                },
            );
            let args = json!({ "n": n });
            ids.push(w.m.parked.park(
                RejoinKey::new(ALICE, "d1", "run", &args),
                ALICE,
                "d1",
                h.clone(),
            ));
            w.m.parked.keep(ids.last().unwrap());
            h.finished().await;
        }
        for (n, id) in ids.iter().enumerate().take(MAX_KEPT_PER_PERSON) {
            let r = w.answer(ALICE, "d1", keep(n as u64, id.as_str())).await;
            assert_eq!(r["result"]["isError"], false, "keep {n}: {r}");
        }
        let r = w
            .answer(ALICE, "d1", keep(99, ids[MAX_KEPT_PER_PERSON].as_str()))
            .await;
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(text(&r), KeepRefused::TooMany.message());
        let r = w
            .answer(ALICE, "d1", call(100, LIST_REMOTE_TOOL_CALLS, json!({})))
            .await;
        let listed: Value = serde_json::from_str(text(&r)).unwrap();
        let kept = listed["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["kept"] == true)
            .count();
        assert_eq!(kept, MAX_KEPT_PER_PERSON);
    }

    fn row(owner: &str, device: &str, at: SystemTime) -> ActivityRow {
        ActivityRow {
            at,
            owner_sub: owner.into(),
            device_id: device.into(),
            client_id: "claude".into(),
            tool: "run".into(),
            arg_bytes: Some(1),
            result_bytes: Some(1),
            duration_ms: Some(1),
            outcome: "ok".into(),
        }
    }

    /// `who_am_i` with every computer offline: the person's own computers,
    /// their own calls in the last 30 days (not older ones, not anyone
    /// else's), and the limits, with no monthly quota.
    #[tokio::test]
    async fn who_am_i_counts_only_the_callers_last_30_days_and_works_offline() {
        let w = world().await;
        let now = SystemTime::now();
        let day = Duration::from_secs(24 * 60 * 60);
        for at in [now, now - day, now - 29 * day, now - 31 * day] {
            w.store
                .record_activity(&row(ALICE, "d1", at))
                .await
                .unwrap();
        }
        // Not calls to a computer: the relay's own tools, and calls that
        // never reached one. None is counted.
        for tool in relay_answered() {
            let mut r = row(ALICE, "d1", now);
            r.tool = tool.into();
            w.store.record_activity(&r).await.unwrap();
        }
        for outcome in NOT_SENT {
            let mut r = row(ALICE, "d1", now);
            r.outcome = (*outcome).into();
            w.store.record_activity(&r).await.unwrap();
        }
        for _ in 0..5 {
            w.store.record_activity(&row(BOB, "b1", now)).await.unwrap();
        }
        let r = w.answer(ALICE, "d1", call(1, WHO_AM_I, json!({}))).await;
        assert_eq!(r["result"]["isError"], false, "{r}");
        let me: Value = serde_json::from_str(text(&r)).unwrap();
        assert_eq!(me["account"]["subject"], ALICE);
        assert_eq!(me["calls_last_30_days"], 3, "{me}");
        let names: Vec<&str> = me["computers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Studio Mac", "Laptop"]);
        assert!(me["computers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["online"] == false));
        assert_eq!(me["computers"][0]["this_endpoint"], true);
        assert!(!text(&r).contains("Bob") && !text(&r).contains("b1"));
        assert_eq!(me["limits"]["calls_per_minute"], 60);
        assert_eq!(me["limits"]["computers_at_most"], MAX_DEVICES_PER_USER);
        assert!(me["limits"]["monthly_quota"].is_null());
        assert!(me["limits"]["usage_percentage"].is_null());
        assert!(me["calls_counted"]
            .as_str()
            .unwrap()
            .starts_with("Tool calls to your computers in the last 30 days."));

        let r = w.answer(BOB, "b1", call(2, WHO_AM_I, json!({}))).await;
        let him: Value = serde_json::from_str(text(&r)).unwrap();
        assert_eq!(him["calls_last_30_days"], 5);
        assert_eq!(him["computers"].as_array().unwrap().len(), 1);

        // A database that does not answer: said plainly.
        w.store
            .fail_with(Some(crate::store::StoreError::Unavailable));
        let r = w.answer(ALICE, "d1", call(3, WHO_AM_I, json!({}))).await;
        assert_eq!(text(&r), UNAVAILABLE_MESSAGE);
        w.store.fail_with(None);
    }

    /// The four are listed with the relay's other tools; `keep_tool_result`
    /// is for panels only (`visibility: ["app"]`), the others are for the
    /// assistant.
    #[tokio::test]
    async fn the_four_tools_are_listed_and_keep_is_for_panels_only() {
        let w = world().await;
        let r = w
            .answer(
                ALICE,
                "d1",
                json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            )
            .await;
        let tools = r["result"]["tools"].as_array().unwrap();
        let find = |name: &str| {
            tools
                .iter()
                .find(|t| t["name"] == name)
                .unwrap_or_else(|| panic!("{name} is not listed: {r}"))
        };
        assert_eq!(
            find(KEEP_TOOL_RESULT)["_meta"]["ui"]["visibility"],
            json!(["app"])
        );
        for name in [GET_TOOL_RESULT, LIST_REMOTE_TOOL_CALLS, WHO_AM_I] {
            assert!(find(name).get("_meta").is_none(), "{name}");
        }
        for name in [GET_TOOL_RESULT, KEEP_TOOL_RESULT] {
            assert_eq!(find(name)["inputSchema"]["required"], json!([CALL_ID]));
        }
        assert!(find(WHO_AM_I)["inputSchema"].get("required").is_none());
        assert!(find(KEEP_TOOL_RESULT)["description"]
            .as_str()
            .unwrap()
            .contains("It only works while the relay still holds the call (within 5 minutes of it finishing)."));
        assert!(find(LIST_REMOTE_TOOL_CALLS)["inputSchema"]
            .get("required")
            .is_none());
        // A missing call_id is the caller's mistake, said as one.
        let r = w
            .answer(ALICE, "d1", call(2, GET_TOOL_RESULT, json!({})))
            .await;
        assert_eq!(r["error"]["code"], -32602);
    }

    /// Polling them spends `check_request`'s bucket, never the calls a
    /// person makes on their computers; `who_am_i` spends `list_devices`'.
    #[tokio::test]
    async fn polling_them_never_uses_up_the_call_limit() {
        let mut w = world().await;
        let m = Mcp::new(
            w.reg.clone(),
            Duration::from_secs(60),
            Arc::new(|_| {}),
            w.store.clone(),
        )
        .with_rate_limit(crate::ratelimit::RateLimit::new(1, 1))
        .with_check_rate_limit(crate::ratelimit::RateLimit::new(1, 3))
        .with_own_tools_rate_limit(crate::ratelimit::RateLimit::new(1, 1));
        w.m = Arc::new(m);
        for n in 0..3 {
            let r = w.answer(ALICE, "d1", get(n, "r_0123456789abcdef")).await;
            assert_eq!(text(&r), UNKNOWN_REQUEST);
        }
        let r = w
            .answer(ALICE, "d1", call(4, LIST_REMOTE_TOOL_CALLS, json!({})))
            .await;
        assert_eq!(text(&r), RATE_LIMITED_MESSAGE);
        let r = w.answer(ALICE, "d1", call(5, WHO_AM_I, json!({}))).await;
        assert_eq!(r["result"]["isError"], false, "{r}");
        let r = w.answer(ALICE, "d1", call(6, WHO_AM_I, json!({}))).await;
        assert_eq!(text(&r), RATE_LIMITED_MESSAGE);
        // The one call place is still there: offline, but not refused.
        let r = w.answer(ALICE, "d1", call(7, "run", json!({}))).await;
        assert_ne!(text(&r), RATE_LIMITED_MESSAGE, "{r}");
    }
    /// Item 3: a poll for a call that has not finished is not a row in the
    /// person's activity list (an app asks every few seconds); the poll that
    /// gets the result is.
    #[tokio::test]
    async fn unfinished_polls_are_not_activity() {
        let w = world().await;
        let (conn, mut rx) = w.online("d1");
        let running = w.ask(ALICE, "d1", call(1, "run", json!({"n": 1})));
        let r1 = next_call(&mut rx).await;
        let dialog = w.ask(ALICE, "d1", call(2, "run", json!({"n": 2})));
        let r2 = next_call(&mut rx).await;
        assert!(w.reg.pending(conn, &r2.call_id));
        let running = call_id_of(&running.await.unwrap());
        let dialog = call_id_of(&dialog.await.unwrap());
        let check = |n, id: &str| call(n, super::super::CHECK_REQUEST, json!({"request_id": id}));
        for (n, body) in [
            (3, get(3, &running)),
            (4, check(4, &running)),
            (5, get(5, &dialog)),
            (6, check(6, &dialog)),
        ] {
            let r = w.answer(ALICE, "d1", body).await;
            assert_eq!(r["result"]["isError"], false, "poll {n}: {r}");
        }
        w.reply("d1", conn, &r1.call_id, "done");
        assert_eq!(text(&w.answer(ALICE, "d1", get(7, &running)).await), "done");
        tokio::time::timeout(PATIENCE, async {
            loop {
                let rows = w.store.activity_of(ALICE, None, 100).await.unwrap();
                if rows.iter().any(|r| r.tool == GET_TOOL_RESULT) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the finished poll was recorded");
        // Every write was started as its request ended; give the slower
        // ones a moment to land before reading what is there.
        tokio::time::sleep(Duration::from_millis(200)).await;
        let rows = w.store.activity_of(ALICE, None, 100).await.unwrap();
        let polls: Vec<(&str, &str)> = rows
            .iter()
            .filter(|r| r.tool == GET_TOOL_RESULT || r.tool == super::super::CHECK_REQUEST)
            .map(|r| (r.tool.as_str(), r.outcome.as_str()))
            .collect();
        assert_eq!(polls, [(GET_TOOL_RESULT, "ok")], "{rows:?}");
    }

    /// Item 1: past the relay's ceiling a result is not held. A request
    /// still waiting on its call gets it as usual; one that finishes after
    /// its "still running" reply is no longer available, said plainly.
    #[tokio::test]
    async fn a_result_the_relay_cannot_hold_still_reaches_a_waiting_request() {
        let mut w = world().await;
        w.m = Arc::new(
            Mcp::new(
                w.reg.clone(),
                Duration::from_secs(60),
                Arc::new(|_| {}),
                w.store.clone(),
            )
            .with_parking(APPROVAL, Duration::from_secs(30), PARKED)
            .with_parked_limits(crate::parked::Limits {
                parked_bytes: 10,
                ..crate::parked::Limits::default()
            })
            .with_background_reply(BACKGROUND),
        );
        let (conn, mut rx) = w.online("d1");
        let waiting = w.ask(ALICE, "d1", call(1, "run", json!({"n": 1})));
        let c = next_call(&mut rx).await;
        w.reply("d1", conn, &c.call_id, "a result too big to hold");
        let r = tokio::time::timeout(PATIENCE, waiting)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(text(&r), "a result too big to hold");

        let later = w.ask(ALICE, "d1", call(2, "run", json!({"n": 2})));
        let c = next_call(&mut rx).await;
        let id = call_id_of(
            &tokio::time::timeout(PATIENCE, later)
                .await
                .unwrap()
                .unwrap(),
        );
        w.reply("d1", conn, &c.call_id, "a result too big to hold");
        tokio::time::sleep(Duration::from_millis(300)).await;
        let r = w.answer(ALICE, "d1", get(3, &id)).await;
        assert_eq!(text(&r), NO_LONGER_AVAILABLE, "{r}");
        assert_eq!(r["result"]["isError"], true);
        let r = w
            .answer(ALICE, "d1", call(4, LIST_REMOTE_TOOL_CALLS, json!({})))
            .await;
        let listed: Value = serde_json::from_str(text(&r)).unwrap();
        assert_eq!(listed["calls"][0]["state"], "no_longer_available");
    }

    /// Waits until `who` has at least `n` activity rows, then a moment more
    /// for any write started at the same time, and returns them all.
    async fn rows_of(w: &World, who: &str, n: usize) -> Vec<ActivityRow> {
        tokio::time::timeout(PATIENCE, async {
            while w.store.activity_of(who, None, 100).await.unwrap().len() < n {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the rows were written");
        tokio::time::sleep(Duration::from_millis(300)).await;
        w.store.activity_of(who, None, 100).await.unwrap()
    }

    fn count_of(r: &Value) -> u64 {
        let me: Value = serde_json::from_str(text(r)).unwrap();
        me["calls_last_30_days"].as_u64().unwrap()
    }

    /// Round 3, item 1: one long call that the AI app retries twice reaches
    /// the computer once, and `who_am_i` counts it once. The retries keep
    /// their rows (the dashboard lists them as joins).
    #[tokio::test]
    async fn one_call_retried_twice_counts_once() {
        let w = world().await;
        let (_conn, mut rx) = w.online("d1");
        let args = json!({"command": "make"});
        let first = w.ask(ALICE, "d1", call(1, "run", args.clone()));
        next_call(&mut rx).await;
        let id = call_id_of(&first.await.unwrap());
        let (r2, r3) = (
            w.ask(ALICE, "d1", call(2, "run", args.clone())),
            w.ask(ALICE, "d1", call(3, "run", args)),
        );
        for r in [r2.await.unwrap(), r3.await.unwrap()] {
            assert_eq!(call_id_of(&r), id, "a retry joined the call");
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(100), rx.recv())
                .await
                .is_err(),
            "a retry reached the computer"
        );
        let rows = rows_of(&w, ALICE, 3).await;
        let mut outcomes: Vec<&str> = rows.iter().map(|r| r.outcome.as_str()).collect();
        outcomes.sort();
        assert_eq!(outcomes, ["rejoined", "rejoined", "running_in_background"]);
        let r = w.answer(ALICE, "d1", call(4, WHO_AM_I, json!({}))).await;
        assert_eq!(count_of(&r), 1, "{r}");
    }

    /// Round 3, item 2: a request reusing a JSON-RPC id that is still
    /// running starts nothing: it is refused, is not an activity row, and is
    /// not counted.
    #[tokio::test]
    async fn a_reused_running_id_is_not_activity() {
        let w = world().await;
        let (_conn, mut rx) = w.online("d1");
        let first = w.ask(ALICE, "d1", call(1, "run", json!({"n": 1})));
        next_call(&mut rx).await;
        let again = w.answer(ALICE, "d1", call(1, "run", json!({"n": 2}))).await;
        assert_eq!(again["error"]["code"], -32600, "{again}");
        first.await.unwrap();
        let rows = rows_of(&w, ALICE, 1).await;
        let outcomes: Vec<&str> = rows.iter().map(|r| r.outcome.as_str()).collect();
        assert_eq!(outcomes, ["running_in_background"], "{rows:?}");
        let r = w.answer(ALICE, "d1", call(2, WHO_AM_I, json!({}))).await;
        assert_eq!(count_of(&r), 1, "{r}");
    }

    /// Round 3, item 5: a poll the AI app gave up on before it was answered,
    /// and polls missing their id, leave no row (they used to be `parked`
    /// rows though nothing was parked). The poll that gets the result does.
    #[tokio::test]
    async fn abandoned_and_malformed_polls_are_not_activity() {
        let mut w = world().await;
        // A long wait in each poll, so the abandoned one is surely waiting
        // when it is given up.
        w.m = Arc::new(
            Mcp::new(
                w.reg.clone(),
                Duration::from_secs(60),
                Arc::new(|_| {}),
                w.store.clone(),
            )
            .with_parking(Duration::from_secs(5), Duration::from_secs(30), PARKED)
            .with_background_reply(BACKGROUND),
        );
        let (conn, mut rx) = w.online("d1");
        let first = w.ask(ALICE, "d1", call(1, "run", json!({})));
        let c = next_call(&mut rx).await;
        let id = call_id_of(&first.await.unwrap());
        let poll = w.ask(ALICE, "d1", get(2, &id));
        tokio::time::sleep(Duration::from_millis(300)).await;
        poll.abort();
        assert!(poll.await.unwrap_err().is_cancelled());
        for (n, tool, arg) in [
            (3, GET_TOOL_RESULT, "call"),
            (4, super::super::CHECK_REQUEST, "id"),
        ] {
            let r = w
                .answer(ALICE, "d1", call(n, tool, json!({ arg: "x" })))
                .await;
            assert_eq!(r["error"]["code"], -32602, "{r}");
        }
        w.reply("d1", conn, &c.call_id, "done");
        assert_eq!(text(&w.answer(ALICE, "d1", get(5, &id)).await), "done");
        let rows = rows_of(&w, ALICE, 2).await;
        let mut seen: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| (r.tool.as_str(), r.outcome.as_str()))
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            [(GET_TOOL_RESULT, "ok"), ("run", "running_in_background")],
            "{rows:?}"
        );
    }

    /// Round 4: a retry that joined a running call sends nothing of its own,
    /// however it ends: cancelled, or handed the call's (error) result. Each
    /// is a `rejoined` row and none is counted: two calls, two retries,
    /// `who_am_i` says 2.
    #[tokio::test]
    async fn a_joined_retry_is_never_counted_however_it_ends() {
        let w = world().await;
        let (conn, mut rx) = w.online("d1");
        // A: backgrounded, a retry joins it and is cancelled.
        let a = w.ask(ALICE, "d1", call(1, "run", json!({"n": "a"})));
        next_call(&mut rx).await;
        a.await.unwrap();
        let retry = w.ask(ALICE, "d1", call(2, "run", json!({"n": "a"})));
        tokio::time::sleep(Duration::from_millis(100)).await;
        w.m.handle(
            &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                    "params": {"requestId": 2}}),
            "d1",
            &caller(ALICE),
            Some("s1"),
        )
        .await;
        let r = tokio::time::timeout(PATIENCE, retry)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(r["error"]["code"], -32800, "{r}");
        // B: backgrounded, a retry joins it and gets its error result.
        let b = w.ask(ALICE, "d1", call(3, "run", json!({"n": "b"})));
        let cb = next_call(&mut rx).await;
        b.await.unwrap();
        let retry = w.ask(ALICE, "d1", call(4, "run", json!({"n": "b"})));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(w.reg.complete(
            "d1",
            conn,
            CallResult {
                call_id: cb.call_id,
                content: json!([{"type": "text", "text": "failed"}]),
                is_error: true,
                truncated: false,
                structured_content: None,
                meta: None,
            },
        ));
        let r = tokio::time::timeout(PATIENCE, retry)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(r["result"]["isError"], true, "{r}");

        let rows = rows_of(&w, ALICE, 4).await;
        let mut outcomes: Vec<&str> = rows.iter().map(|r| r.outcome.as_str()).collect();
        outcomes.sort();
        assert_eq!(
            outcomes,
            [
                "rejoined",
                "rejoined",
                "running_in_background",
                "running_in_background"
            ],
            "{rows:?}"
        );
        let r = w.answer(ALICE, "d1", call(5, WHO_AM_I, json!({}))).await;
        assert_eq!(count_of(&r), 2, "{r}");
    }

    /// A tool only a panel calls waits through a slow approval, and through
    /// the background reply time, and answers with the real result in the
    /// same request. A panel cannot come back with `check_request` or
    /// `get_tool_result`, so the early "waiting" text would end its run with
    /// nothing (the review panel's "The one-time run wasn't available"). A
    /// tool the AI app calls gets the early text, as before.
    #[tokio::test]
    async fn a_panel_only_call_waits_through_a_slow_approval() {
        let w = world().await;
        let (conn, mut rx) = w.online_with_panel_tool("d1");
        let started = Instant::now();
        let asked = w.ask(
            ALICE,
            "d1",
            call(
                1,
                "approve_reviewed_call",
                json!({"approval": "a".repeat(43)}),
            ),
        );
        let sent = next_call(&mut rx).await;
        // The Allow dialog opens, and the person takes their time: past the
        // approval reply and past the background reply.
        assert!(w.reg.pending(conn, &sent.call_id));
        tokio::time::sleep(BACKGROUND + APPROVAL * 2).await;
        assert!(!asked.is_finished(), "answered before the call finished");
        w.reply("d1", conn, &sent.call_id, "ran once");
        let r = tokio::time::timeout(PATIENCE, asked)
            .await
            .expect("answered in time")
            .unwrap();
        assert!(started.elapsed() >= BACKGROUND + APPROVAL * 2);
        assert_eq!(r["result"]["isError"], false, "{r}");
        assert_eq!(text(&r), "ran once", "{r}");

        // The same wait on a tool the AI app calls answers early, with the
        // request id to come back with.
        let started = Instant::now();
        let asked = w.ask(ALICE, "d1", call(2, "run", json!({"x": 1})));
        let sent = next_call(&mut rx).await;
        assert!(w.reg.pending(conn, &sent.call_id));
        let r = tokio::time::timeout(PATIENCE, asked)
            .await
            .expect("answered in time")
            .unwrap();
        assert!(started.elapsed() < BACKGROUND, "{:?}", started.elapsed());
        assert_ne!(text(&r), "ran once", "{r}");
        assert!(text(&r).starts_with("Waiting for you to allow"), "{r}");
    }

    /// A panel-only call still answers once the call budget is spent, rather
    /// than holding the request open, and with the call's own timeout error
    /// (a plain end the panel can show), not the AI app's "still running"
    /// text: the budget is the cap, `PANEL_GRACE` lets the deadline answer
    /// first, and the gateway's timeout on /mcp/ sits above both.
    #[tokio::test]
    async fn a_panel_only_call_answers_at_the_call_budget() {
        let budget = BACKGROUND * 2;
        let w = world_with_budget(budget).await;
        let (_conn, mut rx) = w.online_with_panel_tool("d1");
        let started = Instant::now();
        let asked = w.ask(
            ALICE,
            "d1",
            call(
                1,
                "approve_reviewed_call",
                json!({"approval": "a".repeat(43)}),
            ),
        );
        let _sent = next_call(&mut rx).await;
        // The computer never answers.
        let r = tokio::time::timeout(PATIENCE, asked)
            .await
            .expect("answered in time")
            .unwrap();
        let took = started.elapsed();
        assert!(took >= budget, "answered at {took:?}, before the budget");
        assert!(
            took < budget + super::super::PANEL_GRACE,
            "answered at {took:?}: the fallback, not the deadline"
        );
        assert_eq!(r["result"]["isError"], true, "{r}");
        assert!(!text(&r).contains(GET_TOOL_RESULT), "{r}");
    }
}
