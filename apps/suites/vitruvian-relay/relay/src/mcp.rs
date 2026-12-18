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

//! MCP for one device: JSON-RPC over Streamable HTTP, answered in JSON (no SSE
//! stream in P1). The HTTP layer has already checked the token, that the
//! caller owns the device, and the session; this module answers the message.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use tokio::sync::{oneshot, Semaphore};
use vitruvian_mcp_auth::Caller;
use vitruvian_relay_protocol::{
    Call, CallResult, ToolDef, APPROVAL_REPLY_SECS, PARKED_RESULT_SECS, REJOIN_WINDOW_SECS,
};

use crate::dashboard::pages::iso_utc;
use crate::devices::DeviceRecord;
use crate::help::{help_text, RELAY_HELP};
use crate::parked::{
    result_bytes, CallHandle, Delivery, Outcome, Owned, ParkedCalls, RejoinKey, RequestId,
    BACKGROUND_REPLY_SECS,
};
use crate::ratelimit::{
    RateLimit, OWN_TOOLS_BURST, OWN_TOOLS_PER_MINUTE_PER_USER, RATE_LIMITED_MESSAGE,
    RATE_LIMITED_OUTCOME,
};
use crate::registry::{CallError, ReadError, Registry};
use crate::status::{
    found_result, recent_status_def, wait_for_status_def, Busy, Filter, StatusFeed,
    DEFAULT_WAIT_SECS, MAX_LISTED, MAX_WAIT_SECS, NOT_ROUTED, RECENT_STATUS, TOO_MANY_WAITS,
    WAIT_FOR_STATUS,
};
use crate::store::{
    ActivityRow, Store, StoreError, STORE_UNAVAILABLE_OUTCOME, UNAVAILABLE_MESSAGE,
};
use crate::support::{self, SupportDesk};
use crate::{log_event, random_id, LogSink};

mod background;
use background::{background_text, with_call_id, Asked};
pub use background::{
    CALL_ID_META, GET_TOOL_RESULT, KEEP_TOOL_RESULT, LIST_REMOTE_TOOL_CALLS, WHO_AM_I,
};

/// The revisions `initialize` agrees to, newest first: the handshake-and-
/// session ones. The stateless revision is never agreed here; a client that
/// asks for it (or for anything unknown) is offered the newest of these.
pub const LEGACY_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];
/// The stateless revisions (no initialize, no session): what `server/discover`
/// lists, and what a request's `_meta` may name.
pub const MODERN_VERSIONS: &[&str] = &["2026-07-28"];
const INSTRUCTIONS: &str =
    "Runs tools on the user's own computer through the Vitruvian Desktop Relay connector.";
/// How long a client may reuse a `server/discover` answer: it changes only
/// with a new relay release.
const DISCOVER_TTL_MS: u64 = 3_600_000;
pub const SERVER_NAME: &str = "vitruvian-relay";
/// The product name an AI app may show for this server (MCP `serverInfo.title`).
pub const SERVER_TITLE: &str = "Vitruvian Desktop Relay";

/// The relay's own tool, added to every device's list: fetches the result of
/// a request that was waiting for approval on the computer.
pub const CHECK_REQUEST: &str = "check_request";
/// The relay's own tool that lists the person's computers.
pub const LIST_DEVICES: &str = "list_devices";
/// The optional argument every computer tool takes: which of the person's
/// computers to run on. The relay removes it before the call is passed on.
pub const DEVICE_ARG: &str = "device";
/// What a call is told when `device` matches none of the person's computers.
/// The same words whether the computer is someone else's or never existed.
pub const NO_SUCH_DEVICE: &str = "None of your computers matches that device. Call list_devices to see them, then use a computer's id or its exact name.";
/// What a call is told when two of the person's computers share the name.
pub const AMBIGUOUS_DEVICE: &str = "More than one of your computers has that name. Call list_devices and use the id of the one you mean.";
/// What a call is told when `device` is not a piece of text.
pub const BAD_DEVICE_ARG: &str =
    "device must be the id or the exact name of one of your computers (see list_devices).";
/// What a call is told when `device` is empty or only spaces: it is never
/// taken to mean "this computer", since that may not be the one meant.
pub const EMPTY_DEVICE_ARG: &str = "device is empty. Leave it out to use this connection's own computer, or call list_devices and pass a computer's id or exact name.";
/// The outcome recorded for a call whose `device` could not be used.
const BAD_DEVICE_OUTCOME: &str = "bad_device";
/// The MCP App resource URI for the interactive approval status card.
pub const APPROVAL_APP_URI: &str = "ui://relay/approval";
/// What a panel read is logged as: an MCP method, not a tool.
const READ_RESOURCE_LOG: &str = "resources/read";
/// The longest a panel read waits for the computer. Well under the call
/// budget: a panel is a page the computer already has, not a command.
const READ_WAIT: Duration = Duration::from_secs(20);
/// What an AI app is told when no computer of the person's announces the
/// panel it asked for: the same whether the panel is someone else's, belongs
/// to a computer that is offline, or never was.
const NO_SUCH_PANEL: &str = "Resource not found";
/// What an AI app is told when a computer sends a page that is not the one
/// asked for (another address, or not an MCP App page).
const BAD_PAGE: &str = "The computer sent something other than the page that was asked for.";
/// The addresses only the relay serves: a computer can never announce one.
const RELAY_PANELS: &str = "ui://relay/";
/// How long after a panel's tool ran on a computer the panel's own tools (the
/// ones only it calls) go to that same computer when the call names none.
const PANEL_FOLLOW: Duration = Duration::from_secs(600);
/// The most panel computers remembered at once, across all sessions.
const MAX_PANEL_ROUTES: usize = 4096;
/// The most one person has remembered at once (their oldest go first), so
/// one person's sessions can never push out another's.
const MAX_PANEL_ROUTES_PER_PERSON: usize = 64;
/// What an AI app is told when the computer's connector is too old to serve
/// panels.
const OLD_CONNECTOR: &str =
    "This computer's vrelay is too old to show this panel. Update vrelay on it.";
/// MIME type for MCP App HTML resources.
pub const MCP_APP_MIME_TYPE: &str = "text/html;profile=mcp-app";
/// Embedded self-contained HTML for the approval status MCP App.
pub const APPROVAL_APP_HTML: &str = include_str!("approval_app.html");

fn check_request_def() -> Value {
    json!({
        "name": CHECK_REQUEST,
        "description": "Get the result of a request that was waiting for approval on the computer.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "request_id": {
                    "type": "string",
                    "description": "The request_id from the waiting reply.",
                },
            },
            "required": ["request_id"],
        },
        "_meta": {
            "ui": {
                "resourceUri": APPROVAL_APP_URI,
            },
        },
    })
}

fn list_devices_def() -> Value {
    json!({
        "name": LIST_DEVICES,
        "description": "List your computers: id, name, whether each is online now, when it was last seen, and which one this connection is for. Pass a computer's id or name as the `device` argument of any other tool to run it there.",
        "inputSchema": {"type": "object", "properties": {}},
    })
}

fn relay_help_def() -> Value {
    json!({
        "name": RELAY_HELP,
        "description": "A short guide to this relay: the tool groups, how approvals work, how to use several computers. Optional topic: overview, tools, devices, approvals, jobs or docs.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "topic": {
                    "type": "string",
                    "description": "Just one part of the guide. Leave out for all of it.",
                },
            },
        },
    })
}

/// True if a tool's input schema declares a `device` property of its own.
fn declares_device(schema: &Value) -> bool {
    schema["properties"].get(DEVICE_ARG).is_some()
}

/// The panel a computer's tool names, unless it is one only the relay may
/// serve (`ui://relay/...`: a computer can never announce the relay's own).
fn announced_panel(t: &ToolDef) -> Option<&str> {
    t.panel_uri().filter(|u| !u.starts_with(RELAY_PANELS))
}

/// True if `contents` is what a read of `uri` must return: at least one
/// entry, and every entry is for that address and is an MCP App page.
fn is_the_page(contents: &Value, uri: &str) -> bool {
    contents.as_array().is_some_and(|items| {
        !items.is_empty()
            && items.iter().all(|c| {
                c.get("uri").and_then(Value::as_str) == Some(uri)
                    && c.get("mimeType").and_then(Value::as_str) == Some(MCP_APP_MIME_TYPE)
            })
    })
}

/// A computer's tool with the optional `device` argument added to its input
/// schema (the schema is made if it has none). A tool that declares a
/// `device` property itself is left exactly as it is: that argument is the
/// tool's, and the relay neither routes on it nor removes it.
fn with_device_argument(mut tool: Value) -> Value {
    if declares_device(&tool["inputSchema"]) {
        return tool;
    }
    let schema = &mut tool["inputSchema"];
    if !schema.is_object() {
        *schema = json!({"type": "object"});
    }
    if !schema["properties"].is_object() {
        schema["properties"] = json!({});
    }
    schema["properties"][DEVICE_ARG] = json!({
        "type": "string",
        "description": "Optional: run this on another of your computers. Its id or exact name, from list_devices. Leave out to use this connection's own computer.",
    });
    tool
}

/// Where a computer is named in a reply: its name in quotes, or "your
/// computer" when the relay could not look the name up in time.
fn place(device: Option<&DeviceRecord>) -> String {
    match device {
        Some(d) => format!("\"{}\"", d.name),
        None => "your computer".into(),
    }
}

/// The reply that says a request is waiting for approval; `place` is where
/// the computer is named ([`place`]).
fn waiting_text(place: &str, id: &RequestId) -> String {
    let id = id.as_str();
    format!(
        "Waiting for you to allow this on {place}. Call {GET_TOOL_RESULT} with \
         call_id \"{id}\" to get the result ({CHECK_REQUEST} with request_id \"{id}\" \
         works too). The request is cancelled if nobody answers within 60 seconds."
    )
}

/// How long past the call budget a panel's call (a tool only a panel calls)
/// waits before the "still running" fallback: long enough for the call's own
/// deadline, counted from when it was sent, to answer first.
pub(crate) const PANEL_GRACE: Duration = Duration::from_secs(5);

/// The reply to a `check_request` for a call that has not reported a dialog:
/// the computer is still on it, and nobody is being asked.
fn still_working_text(place: &str, id: &RequestId) -> String {
    format!(
        "Still working on this on {place}. Call {CHECK_REQUEST} with \
         request_id \"{}\" again to get the result.",
        id.as_str()
    )
}

/// Longest tool name written to the log; a name is not content, but it comes
/// from the caller, so it is capped.
const MAX_LOGGED_TOOL_CHARS: usize = 128;

fn server_info() -> Value {
    json!({"name": SERVER_NAME, "title": SERVER_TITLE, "version": env!("CARGO_PKG_VERSION")})
}

/// No `listChanged`: P1 answers in JSON only, so there is no stream to push a
/// change on. AI apps see a new list on their next `tools/list`.
fn capabilities() -> Value {
    json!({"tools": {"listChanged": false}, "resources": {}})
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Every result says it is complete: MCP 2026-07-28 requires `resultType` on
/// all results, and older clients ignore a field they do not know.
fn rpc_result(id: Value, mut result: Value) -> Value {
    if let Some(r) = result.as_object_mut() {
        r.insert("resultType".into(), json!("complete"));
    }
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Which way a request talks to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Era {
    /// `initialize` first, then `Mcp-Session-Id` on each request.
    Legacy,
    /// MCP 2026-07-28: each request stands alone, naming its version in
    /// `params._meta` and the `MCP-Protocol-Version` header.
    Modern,
}

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

/// Sorts a request into its era from the version in `params._meta` and the
/// `MCP-Protocol-Version` header. Only modern requests carry the `_meta`
/// version, so its presence decides. `Err` is the JSON-RPC error to send with
/// a 400: `HeaderMismatch` (-32020) when the header names another version
/// (or names a modern one with no `_meta`), `UnsupportedProtocolVersion`
/// (-32022, with the versions served) for a modern version not served here.
/// A missing header with a valid `_meta` is accepted: the version is known
/// either way, and refusing it would only break a client that is lax.
pub fn era(req: &Value, header: Option<&str>) -> Result<Era, Value> {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let meta = req
        .get("params")
        .and_then(|p| p.get("_meta"))
        .and_then(|m| m.get(META_VERSION))
        .and_then(Value::as_str);
    match (meta, header) {
        (None, Some(h)) if MODERN_VERSIONS.contains(&h) => Err(rpc_error(
            id,
            -32020,
            "Header mismatch: MCP-Protocol-Version names a version the request body does not",
        )),
        (None, _) => Ok(Era::Legacy),
        (Some(m), Some(h)) if m != h => Err(rpc_error(
            id,
            -32020,
            "Header mismatch: MCP-Protocol-Version differs from the version in _meta",
        )),
        (Some(m), _) if !MODERN_VERSIONS.contains(&m) => Err(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32022,
                "message": format!("Unsupported protocol version: {m}"),
                "data": {"supported": MODERN_VERSIONS, "requested": m},
            },
        })),
        (Some(_), _) => Ok(Era::Modern),
    }
}

/// True for the relay's own status tools (whether or not they are on).
fn is_status_tool(tool: &str) -> bool {
    tool == WAIT_FOR_STATUS || tool == RECENT_STATUS
}

/// What is wrong with a `device` argument.
#[derive(Debug, PartialEq, Eq)]
enum BadDevice {
    /// Blank: not "this computer", an error.
    Empty,
    /// Not a piece of text.
    NotText,
}

/// Takes the relay's `device` argument out of a call's arguments: `Ok(None)`
/// when there is none (or it is null), the text when there is, and `Err` when
/// it is blank or something else.
fn take_device_argument(arguments: &mut Value) -> Result<Option<String>, BadDevice> {
    let Some(taken) = arguments.as_object_mut().and_then(|a| a.remove(DEVICE_ARG)) else {
        return Ok(None);
    };
    match taken {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Err(BadDevice::Empty),
        Value::String(s) => Ok(Some(s.trim().to_string())),
        _ => Err(BadDevice::NotText),
    }
}

/// What a `device` argument came to.
enum Resolved {
    /// One of the person's computers: its id.
    Found(String),
    /// None of theirs: someone else's, removed, or never there. One answer
    /// for all three.
    NoMatch,
    /// Two or more of theirs have that name.
    Ambiguous,
    /// The database did not answer.
    Unavailable,
}

/// True for the relay's own tools that never reach a computer and that a
/// loop may call fast: a refusal for going too fast is not put in the
/// person's activity list.
fn relay_polled(tool: &str) -> bool {
    tool == CHECK_REQUEST
        || tool == LIST_DEVICES
        || tool == RELAY_HELP
        || background::TOOLS.contains(&tool)
        || support::is_support_tool(tool)
}

fn text_result(text: &str, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// The MCP tool result for what the connector answered: `content` and
/// `isError`, plus `structuredContent` and `_meta` when the tool sent them
/// (a tool panel reads its data from those). Every path that hands a
/// connector's answer to an AI app goes through here, so none of them can
/// forget the parts. Their contents are never logged.
pub(crate) fn tool_result(r: CallResult) -> Value {
    let mut out = json!({"content": r.content, "isError": r.is_error});
    // Only objects: MCP says both are objects, and an app may reject a
    // result that carries anything else.
    if let Some(sc) = r.structured_content.filter(Value::is_object) {
        out["structuredContent"] = sc;
    }
    if let Some(meta) = r.meta.filter(Value::is_object) {
        out["_meta"] = meta;
    }
    out
}

/// A request's method as a fixed label for the logs. Whatever else a client
/// sends is `other`, so a log line never repeats text it chose.
pub fn method_label(method: Option<&str>) -> &'static str {
    const KNOWN: &[&str] = &[
        "initialize",
        "notifications/initialized",
        "notifications/cancelled",
        "server/discover",
        "ping",
        "tools/list",
        "tools/call",
        "resources/list",
        "resources/read",
        "resources/templates/list",
        "prompts/list",
    ];
    match method {
        None => "none",
        Some(m) => KNOWN.iter().find(|k| **k == m).copied().unwrap_or("other"),
    }
}

/// The protocol revision a request names: its header, its `_meta`, or the
/// version `initialize` asks for.
pub fn named_version<'a>(req: &'a Value, header: Option<&'a str>) -> Option<&'a str> {
    let params = req.get("params");
    header
        .or_else(|| params?.get("_meta")?.get(META_VERSION)?.as_str())
        .or_else(|| params?.get("protocolVersion")?.as_str())
}

/// The protocol revision a client named, as a fixed label for the logs.
pub fn protocol_label(version: Option<&str>) -> &'static str {
    match version {
        None => "none",
        Some(v) => LEGACY_VERSIONS
            .iter()
            .chain(MODERN_VERSIONS)
            .find(|k| **k == v)
            .copied()
            .unwrap_or("other"),
    }
}

/// True for the methods that need no session: `initialize` makes one, and
/// `server/discover` describes the server without one.
pub fn needs_session(method: Option<&str>) -> bool {
    !matches!(method, Some("initialize") | Some("server/discover"))
}

/// A reply, and the delivery to commit once it has been written out (a
/// result for the AI app; see [`Delivery`]).
pub struct Answer {
    pub value: Value,
    pub delivery: Option<Delivery>,
}

/// A call in flight, found by (session id, JSON-RPC id): one chat can never
/// cancel another's call, even when both use the same JSON-RPC id.
struct InFlight {
    call_id: String,
    cancel: oneshot::Sender<()>,
}

type Key = (String, String);

pub struct Mcp {
    registry: Registry,
    call_budget: Duration,
    log: LogSink,
    /// Where each call's activity row is written, and where the offline
    /// message finds the computer's name and when it was last seen.
    store: Arc<dyn Store>,
    /// Places for activity writes in flight, shared by every call.
    write_slots: Arc<Semaphore>,
    /// Calls per person per minute.
    limiter: RateLimit,
    /// `check_request`s per person: a bucket of its own, so polling never
    /// uses up the call limit and a flood of guessed ids is still stopped.
    check_limiter: RateLimit,
    /// `list_devices` and `relay_help` per person: their own bucket too.
    own_limiter: RateLimit,
    /// The help centre: `search_remote_support` and its two companions.
    support: SupportDesk,
    in_flight: Mutex<HashMap<Key, InFlight>>,
    parked: ParkedCalls,
    /// How long a request waits for an approval dialog before it answers
    /// "waiting" (and how long each `check_request` waits).
    approval_reply: Duration,
    /// How long a request waits for a computer's call before it answers
    /// "still running" with its `call_id` ([`BACKGROUND_REPLY_SECS`]).
    background_reply: Duration,
    /// Status pushes, when they are on: the relay's own `wait_for_status`
    /// and `recent_status` tools read this. None: the tools are not listed.
    status: Option<Arc<StatusFeed>>,
    /// For each (person, session), the computer that last ran a tool that
    /// names a panel, and when: where the panel's own tools go next
    /// ([`Mcp::panel_computer`]). Keyed by the person as well as the
    /// session, so one person's session can never steer another's call.
    panel_routes: Mutex<HashMap<(String, String), PanelRoute>>,
    /// Numbers each memory made, so a call can take back its own.
    panel_seq: std::sync::atomic::AtomicU64,
    /// How long a remembered panel computer is used ([`PANEL_FOLLOW`]).
    panel_follow: Duration,
}

/// The computer a session's panel came from, when that was last confirmed,
/// and which memory it is.
#[derive(Clone)]
struct PanelRoute {
    device: String,
    at: Instant,
    seq: u64,
}

/// A memory a call made, for it to take back if the call fails.
struct PanelMemory {
    subject: String,
    session: String,
    seq: u64,
    /// What was remembered before, put back on a take-back.
    before: Option<PanelRoute>,
}

/// Removes a call's entry when its request ends, however it ends.
struct InFlightEntry<'a> {
    map: &'a Mutex<HashMap<Key, InFlight>>,
    key: Option<Key>,
    call_id: String,
}

impl Drop for InFlightEntry<'_> {
    fn drop(&mut self) {
        if let Some(key) = &self.key {
            let mut map = self.map.lock().unwrap();
            // Only this call's entry: a cancel may already have taken it.
            if map.get(key).is_some_and(|f| f.call_id == self.call_id) {
                map.remove(key);
            }
        }
    }
}

/// What the AI app is told when the computer is not connected, for a computer
/// the relay could not look up (the database did not answer): the same words,
/// without its name.
const OFFLINE_NO_NAME: &str =
    "Your computer is offline. It may be asleep, shut down or off the network.";

/// How long ago `then` was, as a person would say it: "just now" under a
/// minute, then whole minutes, hours and days ("1 minute ago", "3 hours ago").
/// `never` for a computer that has not been seen. A time in the future (the
/// relay's own clock stepped back) reads as "just now".
pub fn ago(then: Option<SystemTime>, now: SystemTime) -> String {
    let Some(then) = then else {
        return "never".into();
    };
    let secs = now.duration_since(then).map_or(0, |d| d.as_secs());
    let (n, unit) = match secs {
        0..=59 => return "just now".into(),
        60..=3599 => (secs / 60, "minute"),
        3600..=86_399 => (secs / 3600, "hour"),
        _ => (secs / 86_400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// The reply for a call to a computer that is not connected: which one, and
/// when it was last seen, so the person knows whether to wait or go and look.
pub fn offline_text(device: Option<&DeviceRecord>, now: SystemTime) -> String {
    match device {
        Some(d) => format!(
            "Your computer \"{}\" is offline (last seen {}). It may be asleep, shut down or off the network.",
            d.name,
            ago(d.last_seen, now)
        ),
        None => OFFLINE_NO_NAME.into(),
    }
}

/// Longest a reply waits to look up the computer's name. The database being
/// slow must not make the person wait for the 5 s store limit just to be told
/// the computer is offline: past this the reply uses "your computer".
const DEVICE_LOOKUP_LIMIT: Duration = Duration::from_secs(1);

/// Activity rows being written at once, at most. Past this a call's row is
/// dropped (and logged) rather than queued without end behind a database
/// that has stopped answering.
const MAX_ACTIVITY_WRITES: usize = 64;

/// A byte count as the activity log keeps it (a column of 32-bit integers).
fn count(n: usize) -> Option<u32> {
    Some(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The one log line per call, and the call's row in the activity log.
/// Written on drop, so a call whose HTTP request was dropped mid-way is
/// recorded too (outcome `parked`: the call goes on).
/// Sizes and names only: never arguments or output (spec §7.2).
struct CallLog {
    log: LogSink,
    store: Arc<dyn Store>,
    /// Places for activity writes in flight ([`MAX_ACTIVITY_WRITES`]).
    write_slots: Arc<Semaphore>,
    /// Who made the call: the person the activity row belongs to.
    owner_sub: String,
    /// When the call started.
    at: SystemTime,
    device_id: String,
    client_id: String,
    tool: String,
    arg_bytes: usize,
    result_bytes: usize,
    started: Instant,
    outcome: &'static str,
}

/// The outcome of a `check_request` for an id that is not the person's, or
/// never was, or expired.
const UNKNOWN_REQUEST_OUTCOME: &str = "unknown_request";

/// The outcome of a request that ended without an answer and left nothing
/// running: the AI app went away before a relay tool answered, or before a
/// computer's call was started. What every call starts as; a computer's call
/// becomes `parked` once it is entered for a retry to find.
const NO_ANSWER_OUTCOME: &str = "no_answer";

/// The outcome of a request refused because its JSON-RPC id is already
/// running in this session: it starts nothing.
pub(crate) const DUPLICATE_ID_OUTCOME: &str = "duplicate_id";

/// The outcome of a relay tool call missing an argument it needs.
pub(crate) const BAD_ARGUMENTS_OUTCOME: &str = "bad_arguments";

/// Outcomes of requests that did nothing and told the person nothing new:
/// never rows in the activity list (they still get their log line).
const NOT_RECORDED: &[&str] = &[
    UNKNOWN_REQUEST_OUTCOME,
    NO_ANSWER_OUTCOME,
    DUPLICATE_ID_OUTCOME,
    BAD_ARGUMENTS_OUTCOME,
];

impl CallLog {
    /// Whether this call goes in the person's activity list. Not the ones a
    /// flood of guessed request ids makes: an unknown id (`unknown_request`)
    /// and a `check_request` refused for going too fast. They would crowd the
    /// person's real calls off a page of 200, and say nothing they need to
    /// know. They still get their log line.
    ///
    /// Nor the status tools: they read GitHub's news on the relay and never
    /// reach the computer, and an AI app that waits for CI calls one about
    /// once a minute, which would fill the list.
    fn recorded(&self) -> bool {
        // Nor a poll for a call that has not finished: an app asks every few
        // seconds while a call runs or a dialog waits, and each would be a
        // row. The answer, when it comes, is recorded.
        let unfinished_poll = (self.tool == CHECK_REQUEST || self.tool == GET_TOOL_RESULT)
            && matches!(self.outcome, "still_working" | "waiting_approval");
        !unfinished_poll
            && !NOT_RECORDED.contains(&self.outcome)
            && !(relay_polled(&self.tool) && self.outcome == RATE_LIMITED_OUTCOME)
            && !is_status_tool(&self.tool)
            // A panel is a page the computer already has, not something it
            // was asked to do: it gets its log line, not a row.
            && self.tool != READ_RESOURCE_LOG
    }
}

impl Drop for CallLog {
    fn drop(&mut self) {
        let duration_ms = self.started.elapsed().as_millis() as u64;
        log_event(
            &self.log,
            "call",
            json!({
                "device_id": self.device_id,
                "client_id": self.client_id,
                "tool": self.tool,
                "arg_bytes": self.arg_bytes,
                "result_bytes": self.result_bytes,
                "duration_ms": duration_ms,
                "outcome": self.outcome,
            }),
        );
        if !self.recorded() {
            return;
        }
        // The same facts, kept for the person's activity list. Written in the
        // background: a slow or failed write must never hold up or fail the
        // call (it is logged, `activity_write_failed`, and that is all).
        let row = ActivityRow {
            at: self.at,
            owner_sub: self.owner_sub.clone(),
            device_id: self.device_id.clone(),
            client_id: self.client_id.clone(),
            tool: self.tool.clone(),
            arg_bytes: count(self.arg_bytes),
            result_bytes: count(self.result_bytes),
            duration_ms: Some(u32::try_from(duration_ms).unwrap_or(u32::MAX)),
            outcome: self.outcome.to_string(),
        };
        let store = self.store.clone();
        let log = self.log.clone();
        // No place free: the database is not keeping up. The call is not
        // held up for it and nothing queues behind it.
        let Ok(slot) = self.write_slots.clone().try_acquire_owned() else {
            log_event(
                &self.log,
                "activity_write_dropped",
                json!({"device_id": self.device_id, "outcome": self.outcome,
                       "why": "too many activity writes are still waiting on the database"}),
            );
            return;
        };
        let write = async move {
            // Held until the write ends, however it ends.
            let _slot = slot;
            if let Err(e) = store.record_activity(&row).await {
                log_event(
                    &log,
                    "activity_write_failed",
                    json!({"device_id": row.device_id, "outcome": row.outcome,
                           "error": e.to_string()}),
                );
            }
        };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn(write);
            }
            Err(_) => log_event(
                &self.log,
                "activity_write_failed",
                json!({"device_id": self.device_id, "error": "no runtime to write on"}),
            ),
        }
    }
}

fn outcome(e: CallError) -> &'static str {
    match e {
        CallError::Offline => "offline",
        CallError::Disconnected => "disconnected",
        CallError::NotReceived => "not_received",
        CallError::Deadline => "deadline",
        CallError::Duplicate => "duplicate",
        CallError::Revoked => "revoked",
    }
}

impl Mcp {
    pub fn new(
        registry: Registry,
        call_budget: Duration,
        log: LogSink,
        store: Arc<dyn Store>,
    ) -> Self {
        let support = SupportDesk::new(support::DEFAULT_PUBLIC_URL, Arc::default(), log.clone());
        Mcp {
            registry,
            call_budget,
            log,
            store,
            write_slots: Arc::new(Semaphore::new(MAX_ACTIVITY_WRITES)),
            limiter: RateLimit::new(
                crate::ratelimit::CALLS_PER_MINUTE_PER_USER,
                crate::ratelimit::RATE_BURST,
            ),
            check_limiter: RateLimit::new(
                crate::ratelimit::CHECKS_PER_MINUTE_PER_USER,
                crate::ratelimit::CHECK_BURST,
            ),
            own_limiter: RateLimit::new(OWN_TOOLS_PER_MINUTE_PER_USER, OWN_TOOLS_BURST),
            support,
            in_flight: Mutex::new(HashMap::new()),
            parked: ParkedCalls::new(
                Duration::from_secs(REJOIN_WINDOW_SECS),
                Duration::from_secs(PARKED_RESULT_SECS),
            ),
            approval_reply: Duration::from_secs(APPROVAL_REPLY_SECS),
            background_reply: Duration::from_secs(BACKGROUND_REPLY_SECS),
            status: None,
            panel_routes: Mutex::new(HashMap::new()),
            panel_seq: std::sync::atomic::AtomicU64::new(0),
            panel_follow: PANEL_FOLLOW,
        }
    }

    /// Replaces the help centre (the server gives it its own address and the
    /// metrics page; the default is for tests).
    pub fn with_support(mut self, desk: SupportDesk) -> Self {
        self.support = desk;
        self
    }

    /// Turns on status pushes: lists `wait_for_status` and `recent_status`
    /// and answers them from `feed`.
    pub fn with_status(mut self, feed: Arc<StatusFeed>) -> Self {
        self.status = Some(feed);
        self
    }

    /// The parking timers, shortened for tests: how long a request waits
    /// for an approval before it answers "waiting", how long an identical
    /// request can still join a call, and how long a result is kept.
    pub fn with_parking(
        mut self,
        approval_reply: Duration,
        rejoin_window: Duration,
        result_ttl: Duration,
    ) -> Self {
        self.approval_reply = approval_reply;
        self.parked = ParkedCalls::new(rejoin_window, result_ttl);
        self
    }

    /// How long a request waits for a computer's call before it answers
    /// "still running" (tests; [`BACKGROUND_REPLY_SECS`] in production).
    pub fn with_background_reply(mut self, wait: Duration) -> Self {
        self.background_reply = wait;
        self
    }

    /// Replaces the caps on held results (tests;
    /// [`crate::parked::Limits::default`] in production). After
    /// [`Mcp::with_parking`].
    pub fn with_parked_limits(mut self, limits: crate::parked::Limits) -> Self {
        self.parked = self.parked.clone().with_limits(limits);
        self
    }

    /// How long a request waits before it answers "still running" (tests).
    #[cfg(test)]
    pub(crate) fn background_reply(&self) -> Duration {
        self.background_reply
    }

    /// How long a result `keep_tool_result` kept stays (tests;
    /// [`crate::parked::KEPT_RESULT_SECS`] in production). After
    /// [`Mcp::with_parking`], which starts the table afresh.
    pub fn with_kept_result(mut self, ttl: Duration) -> Self {
        self.parked = self.parked.clone().with_kept_ttl(ttl);
        self
    }

    /// How long the panel's own tools follow the computer that ran the
    /// panel's tool (tests; [`PANEL_FOLLOW`] in production).
    pub fn with_panel_follow(mut self, window: Duration) -> Self {
        self.panel_follow = window;
        self
    }

    /// Replaces the per-person call limit (tests; the settings default to
    /// [`crate::ratelimit::CALLS_PER_MINUTE_PER_USER`] and
    /// [`crate::ratelimit::RATE_BURST`]).
    pub fn with_rate_limit(mut self, limiter: RateLimit) -> Self {
        self.limiter = limiter;
        self
    }

    /// Replaces the per-person `check_request` limit (tests).
    pub fn with_check_rate_limit(mut self, limiter: RateLimit) -> Self {
        self.check_limiter = limiter;
        self
    }

    /// Replaces the per-person `list_devices` / `relay_help` limit (tests).
    pub fn with_own_tools_rate_limit(mut self, limiter: RateLimit) -> Self {
        self.own_limiter = limiter;
        self
    }

    /// The record of one call, written when it is dropped.
    fn call_log(
        &self,
        device_id: &str,
        caller: &Caller,
        tool: &str,
        arg_bytes: usize,
        outcome: &'static str,
    ) -> CallLog {
        CallLog {
            log: self.log.clone(),
            store: self.store.clone(),
            write_slots: self.write_slots.clone(),
            owner_sub: caller.subject.clone(),
            at: SystemTime::now(),
            device_id: device_id.to_string(),
            client_id: caller.client_id.clone(),
            tool: tool.chars().take(MAX_LOGGED_TOOL_CHARS).collect(),
            arg_bytes,
            result_bytes: 0,
            started: Instant::now(),
            outcome,
        }
    }

    /// What a failed call is told. Mostly the fixed words for the failure;
    /// for an offline computer, which one and when it was last seen.
    async fn failure_text(&self, e: CallError, device_id: &str) -> String {
        if e != CallError::Offline {
            return e.user_message().to_string();
        }
        let device = self.device_record(device_id).await;
        offline_text(device.as_ref(), SystemTime::now())
    }

    /// The computer's record, for its name and when it was last seen: `None`
    /// if the store has none or does not answer within
    /// [`DEVICE_LOOKUP_LIMIT`].
    async fn device_record(&self, device_id: &str) -> Option<DeviceRecord> {
        tokio::time::timeout(DEVICE_LOOKUP_LIMIT, self.store.device(device_id))
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
    }

    /// How to name the computer in a reply ([`place`]).
    async fn place_of(&self, device_id: &str) -> String {
        place(self.device_record(device_id).await.as_ref())
    }

    /// Answers one JSON-RPC message for `device_id`, counting a result as
    /// handed over at once. For callers with no response to write.
    pub async fn handle(
        &self,
        req: &Value,
        device_id: &str,
        caller: &Caller,
        session: Option<&str>,
    ) -> Option<Value> {
        let answer = self.handle_tracked(req, device_id, caller, session).await?;
        if let Some(d) = answer.delivery {
            d.commit();
        }
        Some(answer.value)
    }

    /// Answers one JSON-RPC message for `device_id`. `None` for a notification
    /// (the HTTP layer answers 202 with no body). Batches are not supported:
    /// current MCP revisions removed them. A result carries a [`Delivery`]
    /// for the caller to commit once the response is written out.
    pub async fn handle_tracked(
        &self,
        req: &Value,
        device_id: &str,
        caller: &Caller,
        session: Option<&str>,
    ) -> Option<Answer> {
        let mut delivery = None;
        let value = self
            .answer(req, device_id, caller, session, &mut delivery)
            .await?;
        Some(Answer { value, delivery })
    }

    async fn answer(
        &self,
        req: &Value,
        device_id: &str,
        caller: &Caller,
        session: Option<&str>,
        delivery: &mut Option<Delivery>,
    ) -> Option<Value> {
        if !req.is_object() {
            return Some(rpc_error(
                Value::Null,
                -32600,
                "Invalid Request: send one JSON-RPC object",
            ));
        }
        let id = req.get("id").cloned();
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        let Some(method) = req.get("method").and_then(Value::as_str) else {
            // A response from the client; nothing to answer.
            return id.map(|id| rpc_error(id, -32600, "Invalid Request: no method"));
        };
        let Some(id) = id else {
            if method == "notifications/cancelled" {
                self.cancel(session, params.get("requestId"));
            }
            return None;
        };
        Some(match method {
            "initialize" => {
                let asked = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let agreed = LEGACY_VERSIONS
                    .iter()
                    .find(|v| **v == asked)
                    .unwrap_or(&LEGACY_VERSIONS[0]);
                rpc_result(
                    id,
                    json!({
                        "protocolVersion": agreed,
                        "capabilities": capabilities(),
                        "serverInfo": server_info(),
                        "instructions": INSTRUCTIONS,
                    }),
                )
            }
            // Discover belongs to the stateless revision, so it lists only the
            // versions served that way; older ones are reached through
            // `initialize`. `serverInfo` is in `_meta`, where 2026-07-28 puts
            // it, and at the top level as before.
            "server/discover" => rpc_result(
                id,
                json!({
                    "supportedVersions": MODERN_VERSIONS,
                    "capabilities": capabilities(),
                    "serverInfo": server_info(),
                    "instructions": INSTRUCTIONS,
                    "_meta": {"io.modelcontextprotocol/serverInfo": server_info()},
                    "ttlMs": DISCOVER_TTL_MS,
                    "cacheScope": "public",
                }),
            ),
            "ping" => rpc_result(id, json!({})),
            "tools/list" => rpc_result(
                id,
                // The device's own tools, and the relay's: private to this
                // person, and stale as soon as the device reconnects with a
                // different list.
                json!({
                    "tools": self.tools(device_id, caller).await,
                    "ttlMs": 0,
                    "cacheScope": "private",
                }),
            ),
            "resources/list" => {
                let mut resources = vec![json!({
                    "uri": APPROVAL_APP_URI,
                    "name": "approval-status",
                    "title": "Approval status",
                    "description": "Interactive status view for requests waiting for approval on your computer.",
                    "mimeType": MCP_APP_MIME_TYPE,
                })];
                resources.extend(self.panels(device_id, &caller.subject).await);
                rpc_result(id, json!({"resources": resources}))
            }
            "resources/read" => {
                let uri = params
                    .get("uri")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                match uri {
                    None => rpc_error(id, -32602, "Invalid params: resources/read needs a uri"),
                    Some(APPROVAL_APP_URI) => rpc_result(
                        id,
                        json!({
                            "contents": [
                                {
                                    "uri": APPROVAL_APP_URI,
                                    "mimeType": MCP_APP_MIME_TYPE,
                                    "text": APPROVAL_APP_HTML,
                                }
                            ],
                        }),
                    ),
                    Some(panel) if panel.starts_with("ui://") => {
                        self.read_panel(id, panel, device_id, caller).await
                    }
                    Some(other) => rpc_error(id, -32002, &format!("Resource not found: {other}")),
                }
            }
            "tools/call" => {
                self.call(id, &params, device_id, caller, session, delivery)
                    .await
            }
            _ => rpc_error(id, -32601, &format!("Method not found: {method}")),
        })
    }

    /// The answer to a request the relay could not even start because the
    /// database is not answering. A `tools/call` gets a normal tool result,
    /// marked as an error, that says what to do (the AI app shows it to the
    /// person), and is logged like any call with the outcome
    /// `store_unavailable`. Anything else gets `None`, and the HTTP layer
    /// answers 503 with the same words.
    pub fn store_unavailable_call(
        &self,
        req: &Value,
        device_id: &str,
        caller: &Caller,
    ) -> Option<Value> {
        if req.get("method").and_then(Value::as_str) != Some("tools/call") {
            return None;
        }
        let id = req.get("id").cloned()?;
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        let tool = params.get("name").and_then(Value::as_str).unwrap_or("");
        let arg_bytes = params.get("arguments").map_or(0, |a| a.to_string().len());
        let result = text_result(UNAVAILABLE_MESSAGE, true);
        // Recorded when this drops, at the end of the function.
        let mut log = self.call_log(
            device_id,
            caller,
            tool,
            arg_bytes,
            STORE_UNAVAILABLE_OUTCOME,
        );
        log.result_bytes = result["content"].to_string().len();
        Some(rpc_result(id, result))
    }

    /// The computer whose tool list stands for this connection, with that
    /// list: its own, or, while it is offline, the person's most recently
    /// connected online computer (only theirs: [`Mcp::owned_devices`]).
    /// `None` if none is online.
    async fn tool_source(&self, endpoint: &str, subject: &str) -> Option<(String, Vec<ToolDef>)> {
        if let Some(tools) = self.registry.tools(endpoint) {
            return Some((endpoint.to_string(), tools));
        }
        let mine = tokio::time::timeout(DEVICE_LOOKUP_LIMIT, self.owned_devices(subject))
            .await
            .ok()?
            .ok()?;
        let (_, newest) = mine
            .iter()
            .filter_map(|d| {
                self.registry
                    .connection_order(&d.device_id)
                    .map(|order| (order, d))
            })
            .max_by_key(|(order, _)| *order)?;
        let tools = self.registry.tools(&newest.device_id)?;
        Some((newest.device_id.clone(), tools))
    }

    /// True if the tool, as this connection lists it, declares a `device`
    /// property of its own.
    async fn tool_declares_device(&self, endpoint: &str, subject: &str, tool: &str) -> bool {
        match self.tool_source(endpoint, subject).await {
            Some((_, tools)) => tools
                .iter()
                .any(|t| t.name == tool && declares_device(&t.input_schema)),
            None => false,
        }
    }

    /// A sentence naming the person's other computers that are online now,
    /// for the answer to a call to an offline one; empty when none is.
    async fn online_alternatives(&self, subject: &str, offline: &str) -> String {
        let Ok(Ok(mine)) =
            tokio::time::timeout(DEVICE_LOOKUP_LIMIT, self.owned_devices(subject)).await
        else {
            return String::new();
        };
        let names: Vec<String> = mine
            .iter()
            .filter(|d| d.device_id != offline && self.registry.tools(&d.device_id).is_some())
            .map(|d| format!("\"{}\"", d.name))
            .collect();
        if names.is_empty() {
            return String::new();
        }
        format!(
            " Your other computers online now: {}. Pass one as the `device` argument to run this there.",
            names.join(", ")
        )
    }

    /// The tools of this connection's computer (or, while it is offline, of
    /// the person's newest online one), each with the relay's `device`
    /// argument, and the relay's own tools after them. A computer tool of the
    /// same name as one of ours is dropped (and the drop logged): the relay
    /// answers that name itself.
    async fn tools(&self, endpoint: &str, caller: &Caller) -> Vec<Value> {
        let (device_id, mut tools) = match self.tool_source(endpoint, &caller.subject).await {
            Some((id, tools)) => (id, tools),
            None => (endpoint.to_string(), Vec::new()),
        };
        let device_id = device_id.as_str();
        let mut own = vec![CHECK_REQUEST, LIST_DEVICES, RELAY_HELP];
        own.extend(background::TOOLS);
        own.extend(support::TOOL_NAMES);
        if self.status.is_some() {
            own.extend([WAIT_FOR_STATUS, RECENT_STATUS]);
        }
        tools.retain(|t| {
            let ours = own.contains(&t.name.as_str());
            if ours {
                log_event(
                    &self.log,
                    "tool_dropped",
                    json!({"device_id": device_id, "tool": t.name,
                           "reason": "the relay's own tool has that name"}),
                );
            }
            !ours
        });
        let mut list: Vec<Value> = tools
            .into_iter()
            .map(|t| serde_json::to_value(t).expect("ToolDef serializes to JSON"))
            .map(with_device_argument)
            .collect();
        list.push(check_request_def());
        list.push(list_devices_def());
        list.push(relay_help_def());
        list.extend(background::defs());
        list.extend(support::tool_defs());
        if self.status.is_some() {
            list.push(wait_for_status_def());
            list.push(recent_status_def());
        }
        list
    }

    /// The tool as this connection lists it, if it does.
    async fn tool_def(&self, endpoint: &str, subject: &str, tool: &str) -> Option<ToolDef> {
        let (_, tools) = self.tool_source(endpoint, subject).await?;
        tools.into_iter().find(|t| t.name == tool)
    }

    /// Remembers that `device` ran a panel's tool in this session. `None`
    /// when there is no room for it (the table is full of other people's
    /// live entries and this person has none to give up).
    fn remember_panel_computer(
        &self,
        subject: &str,
        session: &str,
        device: &str,
    ) -> Option<PanelMemory> {
        let now = Instant::now();
        let window = self.panel_follow;
        let key = (subject.to_string(), session.to_string());
        let mut routes = self.panel_routes.lock().unwrap();
        let before = routes.get(&key).cloned();
        // This person's own, oldest first out: one person cannot push out
        // another's.
        let oldest_of_theirs = |routes: &HashMap<(String, String), PanelRoute>| {
            routes
                .iter()
                .filter(|((s, _), _)| s == subject)
                .min_by_key(|(_, r)| r.at)
                .map(|(k, _)| k.clone())
        };
        if before.is_none() {
            let theirs = routes.keys().filter(|(s, _)| s == subject).count();
            if theirs >= MAX_PANEL_ROUTES_PER_PERSON {
                if let Some(k) = oldest_of_theirs(&routes) {
                    routes.remove(&k);
                }
            }
            if routes.len() >= MAX_PANEL_ROUTES {
                routes.retain(|_, r| now.duration_since(r.at) < window);
            }
            if routes.len() >= MAX_PANEL_ROUTES {
                // Still full of live entries: only this person's own can go.
                let k = oldest_of_theirs(&routes)?;
                routes.remove(&k);
            }
        }
        let seq = self
            .panel_seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        routes.insert(
            key,
            PanelRoute {
                device: device.to_string(),
                at: now,
                seq,
            },
        );
        Some(PanelMemory {
            subject: subject.to_string(),
            session: session.to_string(),
            seq,
            before,
        })
    }

    /// The call that made `memory` has finished: it worked, so its time is
    /// stamped again (the panel's tool can take a while), or it did not, so
    /// what it remembered is taken back (only if nothing newer has replaced
    /// it).
    fn settle_panel_memory(&self, memory: &PanelMemory, worked: bool) {
        let key = (memory.subject.clone(), memory.session.clone());
        let mut routes = self.panel_routes.lock().unwrap();
        let Some(now) = routes.get_mut(&key).filter(|r| r.seq == memory.seq) else {
            return;
        };
        if worked {
            now.at = Instant::now();
        } else {
            match &memory.before {
                Some(b) => {
                    routes.insert(key, b.clone());
                }
                None => {
                    routes.remove(&key);
                }
            }
        }
    }

    /// Where a call that names no computer goes when it is for a tool only a
    /// panel calls ([`ToolDef::is_app_only`]): the computer that last ran a
    /// panel's tool in this session, within the window. desktop-commander's
    /// `prepare_reviewed_call` and `approve_reviewed_call` carry no link to
    /// their panel (no `resourceUri`, only `visibility: ["app"]`), so the
    /// session's most recent panel is the only link there is. The computer
    /// must still be one of the person's own ([`Mcp::resolve_device`], the
    /// same check as `device`) and online; otherwise `None`, and the call
    /// goes where it would have gone.
    async fn panel_computer(
        &self,
        def: Option<&ToolDef>,
        caller: &Caller,
        session: Option<&str>,
    ) -> Option<String> {
        if !def?.is_app_only() {
            return None;
        }
        let session = session?;
        let device = {
            let routes = self.panel_routes.lock().unwrap();
            let route = routes.get(&(caller.subject.clone(), session.to_string()))?;
            (route.at.elapsed() < self.panel_follow).then(|| route.device.clone())?
        };
        match self.resolve_device(&caller.subject, &device).await {
            Resolved::Found(d) if self.registry.tools(&d).is_some() => {
                // The panel is still in use: its window starts again.
                if let Some(route) = self
                    .panel_routes
                    .lock()
                    .unwrap()
                    .get_mut(&(caller.subject.clone(), session.to_string()))
                {
                    if route.device == d {
                        route.at = Instant::now();
                    }
                }
                Some(d)
            }
            _ => None,
        }
    }

    /// The panels the tools of this connection's computer (or, while it is
    /// offline, of the person's newest online one) name, one entry for each
    /// address, in the order the tools come.
    async fn panels(&self, endpoint: &str, subject: &str) -> Vec<Value> {
        let Some((_, tools)) = self.tool_source(endpoint, subject).await else {
            return Vec::new();
        };
        let mut seen = Vec::new();
        for t in &tools {
            if let Some(uri) = announced_panel(t) {
                if !seen.contains(&uri) && uri != APPROVAL_APP_URI {
                    seen.push(uri);
                }
            }
        }
        seen.into_iter()
            .map(|uri| {
                let name = uri.rsplit('/').next().unwrap_or(uri);
                json!({"uri": uri, "name": name, "mimeType": MCP_APP_MIME_TYPE})
            })
            .collect()
    }

    /// The person's online computer that announces the panel `uri`: this
    /// connection's own if it does, else the newest-connected of their others
    /// that does. Only their own computers are looked at
    /// ([`Mcp::owned_devices`]); `None` if none does, and for a store that
    /// does not answer.
    async fn panel_owner(
        &self,
        endpoint: &str,
        subject: &str,
        uri: &str,
    ) -> Result<Option<String>, ()> {
        let mine = tokio::time::timeout(DEVICE_LOOKUP_LIMIT, self.owned_devices(subject))
            .await
            .map_err(|_| ())?
            .map_err(|_| ())?;
        let announces = |device_id: &str| {
            self.registry
                .tools(device_id)
                .is_some_and(|tools| tools.iter().any(|t| announced_panel(t) == Some(uri)))
        };
        if mine.iter().any(|d| d.device_id == endpoint) && announces(endpoint) {
            return Ok(Some(endpoint.to_string()));
        }
        Ok(mine
            .iter()
            .filter(|d| announces(&d.device_id))
            .filter_map(|d| {
                self.registry
                    .connection_order(&d.device_id)
                    .map(|order| (order, d.device_id.clone()))
            })
            .max_by_key(|(order, _)| *order)
            .map(|(_, id)| id))
    }

    /// `resources/read` for a `ui://` address that is not the relay's own: a
    /// panel one of the person's computers announced in a tool's `_meta`.
    /// Asked of that computer, which reads it from the tool's own server.
    /// Its own bucket, the `check_request` one: opening panels must not use
    /// up the calls a person makes.
    async fn read_panel(&self, id: Value, uri: &str, endpoint: &str, caller: &Caller) -> Value {
        let mut log = self.call_log(endpoint, caller, READ_RESOURCE_LOG, uri.len(), "not_found");
        // The relay's own addresses are never a computer's to serve.
        if uri.starts_with(RELAY_PANELS) {
            return rpc_error(id, -32002, NO_SUCH_PANEL);
        }
        if self.check_limiter.check(&caller.subject).is_err() {
            log.outcome = RATE_LIMITED_OUTCOME;
            return rpc_error(id, -32603, RATE_LIMITED_MESSAGE);
        }
        let owner = match self.panel_owner(endpoint, &caller.subject, uri).await {
            Ok(Some(owner)) => owner,
            Ok(None) => return rpc_error(id, -32002, NO_SUCH_PANEL),
            Err(()) => {
                log.outcome = STORE_UNAVAILABLE_OUTCOME;
                return rpc_error(id, -32603, UNAVAILABLE_MESSAGE);
            }
        };
        log.device_id = owner.clone();
        let wait = READ_WAIT.min(self.call_budget);
        match self.registry.read_resource(&owner, uri, wait).await {
            // Not the page asked for: another address, or not an MCP App
            // page. The AI app host would run it as the page of this tool.
            Ok(r) if !r.is_error && !is_the_page(&r.contents, uri) => {
                log.outcome = "bad_page";
                rpc_error(id, -32603, BAD_PAGE)
            }
            Ok(r) if !r.is_error => {
                log.outcome = "ok";
                log.result_bytes = r.contents.to_string().len();
                rpc_result(id, json!({"contents": r.contents}))
            }
            // The computer said no: its words, as text, cut.
            Ok(r) => {
                log.outcome = "tool_error";
                let said: String = r
                    .contents
                    .as_str()
                    .unwrap_or("The computer could not read it.")
                    .chars()
                    .take(300)
                    .collect();
                rpc_error(id, -32603, &said)
            }
            Err(ReadError::Unsupported) => {
                log.outcome = "unsupported";
                rpc_error(id, -32603, OLD_CONNECTOR)
            }
            Err(ReadError::Offline) => {
                log.outcome = "offline";
                rpc_error(id, -32002, NO_SUCH_PANEL)
            }
            Err(ReadError::Disconnected) => {
                log.outcome = "disconnected";
                rpc_error(id, -32603, CallError::Disconnected.user_message())
            }
            Err(ReadError::Deadline) => {
                log.outcome = "deadline";
                rpc_error(id, -32603, "The computer took too long to answer.")
            }
        }
    }

    /// `wait_for_status` and `recent_status`, answered by the relay from the
    /// person's own feed. They read only what GitHub reported, never reach
    /// the computer and need no approval. Their own bucket (the
    /// `check_request` one): waiting for CI must not use up the calls a
    /// person makes on their computer.
    async fn status_call(
        &self,
        id: Value,
        feed: &StatusFeed,
        tool: &str,
        arguments: &Value,
        caller: &Caller,
        log: &mut CallLog,
    ) -> Value {
        let finish = |log: &mut CallLog, outcome: &'static str, result: Value| {
            log.outcome = outcome;
            log.result_bytes = result["content"].to_string().len();
            rpc_result(id.clone(), result)
        };
        if self.check_limiter.check(&caller.subject).is_err() {
            return finish(
                log,
                RATE_LIMITED_OUTCOME,
                text_result(RATE_LIMITED_MESSAGE, true),
            );
        }
        let repos = feed.routes().repos_of(&caller.subject);
        if repos.is_empty() {
            return finish(log, "not_routed", text_result(NOT_ROUTED, false));
        }
        let filter = match Filter::from_args(arguments) {
            Ok(f) => f,
            Err(e) => return finish(log, "bad_arguments", text_result(&e, true)),
        };
        if tool == RECENT_STATUS {
            let limit = arguments
                .get("limit")
                .and_then(Value::as_u64)
                .map_or(MAX_LISTED, |n| n as usize);
            let found = feed.recent(&caller.subject, &filter, limit, SystemTime::now());
            return finish(log, "ok", found_result(&found, false, &repos));
        }
        let after = match arguments.get("after") {
            None | Some(Value::Null) => None,
            Some(v) => match v.as_u64() {
                Some(n) => Some(n),
                None => {
                    return finish(
                        log,
                        "bad_arguments",
                        text_result(
                            "after must be the cursor number from an earlier answer",
                            true,
                        ),
                    )
                }
            },
        };
        // Under the call budget, so the answer always beats the AI app's and
        // Cloudflare's own time limits.
        let secs = arguments
            .get("timeout_seconds")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_WAIT_SECS)
            .min(MAX_WAIT_SECS);
        let timeout = Duration::from_secs(secs).min(self.call_budget);
        match feed.wait(&caller.subject, &filter, after, timeout).await {
            Err(Busy) => finish(log, "busy", text_result(TOO_MANY_WAITS, true)),
            Ok(found) => {
                let outcome = if found.events.is_empty() {
                    "no_news"
                } else {
                    "ok"
                };
                finish(log, outcome, found_result(&found, true, &repos))
            }
        }
    }

    /// `notifications/cancelled`: stops that session's call with that id.
    fn cancel(&self, session: Option<&str>, request_id: Option<&Value>) {
        let (Some(session), Some(request_id)) = (session, request_id) else {
            return;
        };
        let key = (session.to_string(), request_id.to_string());
        if let Some(f) = self.in_flight.lock().unwrap().remove(&key) {
            // Ends the call's wait; dropping its registry future sends
            // `cancel { call_id }` to the device.
            let _ = f.cancel.send(());
        }
    }

    async fn call(
        &self,
        id: Value,
        params: &Value,
        endpoint: &str,
        caller: &Caller,
        session: Option<&str>,
        delivery: &mut Option<Delivery>,
    ) -> Value {
        let Some(tool) = params
            .get("name")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
        else {
            return rpc_error(id, -32602, "Invalid params: tools/call needs a tool name");
        };
        let mut arguments = match params.get("arguments") {
            None | Some(Value::Null) => json!({}),
            Some(v @ Value::Object(_)) => v.clone(),
            Some(_) => return rpc_error(id, -32602, "Invalid params: arguments must be an object"),
        };
        // Until a computer's call is entered for a retry to find (then it is
        // `parked`), a request that ends without an answer left nothing
        // running: `no_answer`, which is not put in the activity list.
        let mut log = self.call_log(
            endpoint,
            caller,
            tool,
            arguments.to_string().len(),
            NO_ANSWER_OUTCOME,
        );
        // When the request came in, on the clock tokio's timers read: the
        // approval and background replies count from here.
        let started = tokio::time::Instant::now();
        let relays_own = tool == CHECK_REQUEST
            || tool == LIST_DEVICES
            || tool == RELAY_HELP
            || background::TOOLS.contains(&tool)
            || support::is_support_tool(tool)
            || (self.status.is_some() && is_status_tool(tool));
        // A computer's tool may carry a `device` argument: whether it is the
        // relay's or the tool's own is decided below, after the limit is spent.
        let has_device_key = !relays_own && arguments.get(DEVICE_ARG).is_some();
        let mut rejoin_key = RejoinKey::new(&caller.subject, endpoint, tool, &arguments);
        // Per person, whatever the computer or the AI app: a flood is stopped
        // before it reaches the computer. Asking again about a request that
        // is already running does not start anything, so it spends nothing:
        // `check_request` (an AI app polls it while a person decides) and a
        // retry that joins the open call. Both are still recorded. A refusal
        // is recorded too, and spends nothing. A call for another computer
        // spends before that computer is looked up (so a flood of made-up
        // names cannot hammer the database), and gets the place back below if
        // it turns out to join an open call.
        let mut spends = !relays_own && (has_device_key || !self.parked.would_rejoin(&rejoin_key));
        if spends && self.limiter.check(&caller.subject).is_err() {
            log.outcome = RATE_LIMITED_OUTCOME;
            let result = text_result(RATE_LIMITED_MESSAGE, true);
            log.result_bytes = result["content"].to_string().len();
            return rpc_result(id, result);
        }
        if let Some(feed) = self.status.as_deref().filter(|_| is_status_tool(tool)) {
            return self
                .status_call(id, feed, tool, &arguments, caller, &mut log)
                .await;
        }
        if tool == CHECK_REQUEST {
            // Its own bucket, checked before anything is looked up: guessing
            // ids is a flood like any other. The refusal is the same plain
            // words (and, like an unknown id, is not put in the activity
            // list: see `CallLog::recorded`).
            if self.check_limiter.check(&caller.subject).is_err() {
                log.outcome = RATE_LIMITED_OUTCOME;
                let result = text_result(RATE_LIMITED_MESSAGE, true);
                log.result_bytes = result["content"].to_string().len();
                return rpc_result(id, result);
            }
            return self
                .check_request(id, &arguments, caller, &mut log, delivery)
                .await;
        }
        if support::is_support_tool(tool) {
            // Its own bucket, inside the desk; never reaches a computer.
            let (result, outcome) = self.support.call(tool, &arguments, &caller.subject);
            log.outcome = outcome;
            log.result_bytes = result["content"].to_string().len();
            return rpc_result(id, result);
        }
        if tool == LIST_DEVICES || tool == RELAY_HELP {
            let result = if self.own_limiter.check(&caller.subject).is_err() {
                log.outcome = RATE_LIMITED_OUTCOME;
                text_result(RATE_LIMITED_MESSAGE, true)
            } else if tool == RELAY_HELP {
                log.outcome = "ok";
                let topic = arguments.get("topic").and_then(Value::as_str);
                text_result(&help_text(topic), false)
            } else {
                self.list_devices(caller, endpoint, &mut log).await
            };
            log.result_bytes = result["content"].to_string().len();
            return rpc_result(id, result);
        }
        if background::TOOLS.contains(&tool) {
            return self
                .background_tool(id, tool, &arguments, endpoint, caller, &mut log, delivery)
                .await;
        }
        // `device` is the relay's argument, not the computer's: it comes out
        // before the call is made, so the retry key and the byte count are
        // for what the computer is asked. Unless the tool declares a `device`
        // property of its own: then it is the tool's, and the call goes to
        // this connection's computer with its arguments untouched.
        let requested = if has_device_key
            && !self
                .tool_declares_device(endpoint, &caller.subject, tool)
                .await
        {
            match take_device_argument(&mut arguments) {
                Ok(r) => r,
                Err(bad) => {
                    log.outcome = BAD_DEVICE_OUTCOME;
                    let said = match bad {
                        BadDevice::Empty => EMPTY_DEVICE_ARG,
                        BadDevice::NotText => BAD_DEVICE_ARG,
                    };
                    let result = text_result(said, true);
                    log.result_bytes = result["content"].to_string().len();
                    return rpc_result(id, result);
                }
            }
        } else {
            None
        };
        log.arg_bytes = arguments.to_string().len();
        let routed = requested.is_some();
        // The computer the call is for: this connection's own unless the AI
        // app named another of the person's.
        let def = self.tool_def(endpoint, &caller.subject, tool).await;
        let target = match requested {
            // The panel's own tools follow the computer its panel came from.
            None => match self.panel_computer(def.as_ref(), caller, session).await {
                Some(followed) => followed,
                None => endpoint.to_string(),
            },
            Some(wanted) => match self.resolve_device(&caller.subject, &wanted).await {
                Resolved::Found(target) => target,
                failed => {
                    let (said, outcome_) = match failed {
                        Resolved::Ambiguous => (AMBIGUOUS_DEVICE, BAD_DEVICE_OUTCOME),
                        Resolved::Unavailable => (UNAVAILABLE_MESSAGE, STORE_UNAVAILABLE_OUTCOME),
                        _ => (NO_SUCH_DEVICE, BAD_DEVICE_OUTCOME),
                    };
                    log.outcome = outcome_;
                    let result = text_result(said, true);
                    log.result_bytes = result["content"].to_string().len();
                    return rpc_result(id, result);
                }
            },
        };
        // Whether this call names a panel is read from the list of the
        // computer it goes to (its tools may differ from this connection's).
        let names_a_panel = self.registry.tools(&target).is_some_and(|tools| {
            tools
                .iter()
                .any(|t| t.name == tool && announced_panel(t).is_some())
        });
        // Read the same way: whether only a panel calls this tool, which
        // decides how long the request waits for it (below).
        let for_panel_only = self
            .registry
            .tools(&target)
            .is_some_and(|tools| tools.iter().any(|t| t.name == tool && t.is_app_only()));
        // From here the call is for `target`: its log row, its retry key, its
        // approval waiting text and its offline answer all say so.
        let device_id = target.as_str();
        log.device_id = target.clone();
        rejoin_key = RejoinKey::new(&caller.subject, device_id, tool, &arguments);
        if spends && self.parked.would_rejoin(&rejoin_key) {
            self.limiter.refund(&caller.subject);
            spends = false;
        }
        let (cancel_tx, mut cancel_rx) = oneshot::channel();
        let key = session.map(|s| (s.to_string(), id.to_string()));
        let call_id = random_id();
        if let Some(key) = &key {
            let mut map = self.in_flight.lock().unwrap();
            if map.contains_key(key) {
                // It starts nothing, so it costs nothing: give back the
                // place spent just above.
                if spends {
                    self.limiter.refund(&caller.subject);
                }
                log.outcome = DUPLICATE_ID_OUTCOME;
                return rpc_error(id, -32600, "Invalid Request: this id is already running");
            }
            map.insert(
                key.clone(),
                InFlight {
                    call_id: call_id.clone(),
                    cancel: cancel_tx,
                },
            );
        }
        let _entry = InFlightEntry {
            map: &self.in_flight,
            key,
            call_id: call_id.clone(),
        };
        // One call per (person, device, tool, arguments) at a time: an
        // identical request joins the call that is open (or finished and not
        // yet handed over) instead of starting another. This holds for the
        // sessionless revision too, which has no request id to check.
        let joined = self
            .parked
            .join_or_park(rejoin_key, &caller.subject, device_id, || {
                CallHandle::start(
                    &self.registry,
                    device_id,
                    Call {
                        call_id,
                        tool: tool.to_string(),
                        arguments,
                        deadline_ms: self.call_budget.as_millis() as u64,
                    },
                )
            });
        if spends && joined.rejoined {
            // Another request opened this call between the check and the
            // join: it did not start anything, so give the place back.
            self.limiter.refund(&caller.subject);
        }
        // From here a request that ends without an answer leaves its call
        // running, parked for the retry to find.
        log.outcome = if joined.rejoined {
            "rejoined"
        } else {
            "parked"
        };
        // The call is accepted and on its way to the computer: only now is
        // the panel's computer remembered (a refused, limited or unroutable
        // call leaves nothing behind).
        let panel_memory = match session {
            Some(s) if names_a_panel => self.remember_panel_computer(&caller.subject, s, device_id),
            _ => None,
        };
        let mut waiting = Waiting {
            parked: &self.parked,
            id: joined.request_id.clone(),
            handle: joined.handle.clone(),
            settled: false,
        };
        // The call has its own task: if this request is dropped (the AI app
        // gave up), the call goes on, parked. Only a cancel stops it.
        //
        // A tool only a panel calls (`_meta.ui.visibility: ["app"]` on the
        // computer it goes to, such as desktop-commander's
        // `approve_reviewed_call`) is waited on for the whole call budget.
        // The early answers below ("waiting for approval", "still running")
        // are for an AI app, which comes back with `check_request` or
        // `get_tool_result`; a panel does neither, so an early answer ends its
        // run with nothing ("The one-time run wasn't available"). The review
        // panel itself waits up to 180 s for the run, and the gateway's
        // timeout on /mcp/ is above the call budget (deploy/chart
        // httproute.yaml). The call's own deadline (the budget, counted from
        // when it is sent, a moment after `started`) answers first, with the
        // timeout error, a plain end the panel can show; `PANEL_GRACE` keeps
        // the "still running" text from winning that race.
        let (reply_after, background_after) = if for_panel_only {
            let cap = self.call_budget + PANEL_GRACE;
            (cap, cap)
        } else {
            (self.approval_reply, self.background_reply)
        };
        let reply_at = started + reply_after;
        let background_at = started + background_after;
        enum Ended {
            Cancelled,
            Finished(Outcome),
            // A dialog is open and the AI app's patience is running out.
            Approval,
            // No dialog, and the call is still going as the AI app's patience
            // runs out: it goes on in the background.
            Background,
        }
        // In this order when more than one is ready: a cancel wins, then the
        // answer, then an open dialog's reply, then "still running".
        let ended = tokio::select! {
            biased;
            Ok(()) = &mut cancel_rx => Ended::Cancelled,
            f = joined.handle.finished() => Ended::Finished(f.result.clone()),
            () = async {
                tokio::time::sleep_until(reply_at).await;
                joined.handle.approval_open().await;
            } => Ended::Approval,
            () = tokio::time::sleep_until(background_at) => Ended::Background,
        };
        match ended {
            Ended::Cancelled => {
                if let Some(m) = &panel_memory {
                    self.settle_panel_memory(m, false);
                }
                // A request that joined another's call sent nothing of its
                // own: it is a join however it ends (so `who_am_i` never
                // counts it), as on every other path below.
                log.outcome = if joined.rejoined {
                    "rejoined"
                } else {
                    "cancelled"
                };
                waiting.cancel();
                rpc_error(id, -32800, "Request cancelled")
            }
            Ended::Approval => {
                // A request that joined another's call says so, whatever
                // it was then told.
                log.outcome = if joined.rejoined {
                    "rejoined"
                } else {
                    "waiting_approval"
                };
                waiting.park();
                let place = self.place_of(device_id).await;
                rpc_result(
                    id,
                    with_call_id(
                        text_result(&waiting_text(&place, &joined.request_id), false),
                        &joined.request_id,
                    ),
                )
            }
            Ended::Background => {
                // Exactly as the approval reply: the id is out, the call
                // stays parked (a cancel on a request that joins it still
                // stops it; an identical request still joins it), and what
                // the panel memory holds stays as it is.
                log.outcome = if joined.rejoined {
                    "rejoined"
                } else {
                    "running_in_background"
                };
                waiting.park();
                let place = self.place_of(device_id).await;
                rpc_result(
                    id,
                    with_call_id(
                        text_result(&background_text(&place, &joined.request_id), false),
                        &joined.request_id,
                    ),
                )
            }
            Ended::Finished(outcome_) => {
                if let Some(m) = &panel_memory {
                    let worked = matches!(&outcome_, Ok(r) if !r.is_error);
                    self.settle_panel_memory(m, worked);
                }
                *delivery = Some(waiting.deliver());
                match outcome_ {
                    Ok(r) => {
                        log.result_bytes = result_bytes(&r);
                        log.outcome = if r.is_error { "tool_error" } else { "ok" };
                        if joined.rejoined {
                            log.outcome = "rejoined";
                        }
                        rpc_result(id, tool_result(r))
                    }
                    Err(e) => {
                        log.outcome = if joined.rejoined {
                            "rejoined"
                        } else {
                            outcome(e)
                        };
                        let mut said = self.failure_text(e, device_id).await;
                        // The AI app did not name a computer and this
                        // connection's own is off: say which of the person's
                        // others are on, so it can pass `device`. Not for a
                        // tool whose own `device` input the relay does not
                        // route on: the hint would be wrong.
                        if e == CallError::Offline
                            && !routed
                            && !self
                                .tool_declares_device(endpoint, &caller.subject, tool)
                                .await
                        {
                            said.push_str(
                                &self.online_alternatives(&caller.subject, device_id).await,
                            );
                        }
                        rpc_result(id, text_result(&said, true))
                    }
                }
            }
        }
    }

    /// The relay's own `check_request` tool: the result of a request that
    /// was waiting for approval. Waits up to `approval_reply` for it. The
    /// same lookup and rules as `get_tool_result` ([`Mcp::fetch_result`]),
    /// with its older words for a call still running.
    async fn check_request(
        &self,
        id: Value,
        arguments: &Value,
        caller: &Caller,
        log: &mut CallLog,
        delivery: &mut Option<Delivery>,
    ) -> Value {
        let Some(request_id) = arguments.get("request_id").and_then(Value::as_str) else {
            log.outcome = BAD_ARGUMENTS_OUTCOME;
            return rpc_error(
                id,
                -32602,
                "Invalid params: check_request needs a request_id",
            );
        };
        let request_id = RequestId::parse(request_id);
        self.fetch_result(id, &request_id, Asked::CheckRequest, caller, log, delivery)
            .await
    }

    /// The person's own computers, oldest first: the single check behind
    /// everything the relay does with a computer it was only told the id or
    /// name of (`list_devices`, and the `device` argument). It asks the
    /// store for `subject`'s devices only, so nothing downstream can see
    /// anyone else's.
    async fn owned_devices(&self, subject: &str) -> Result<Vec<DeviceRecord>, StoreError> {
        // The canary's deliberate break (BUILD: `relay_broken_ownership`, run
        // by `:vitruvian_relay_isolation_canary_test`, which must see the
        // isolation tests fail). Set on no build that ships.
        #[cfg(relay_broken_ownership)]
        {
            let _ = subject;
            self.store.devices_of_anyone().await
        }
        #[cfg(not(relay_broken_ownership))]
        self.store.devices_of(subject).await
    }

    /// The computer of `subject`'s that `wanted` names: its id, or else its
    /// name, any capitals. Only their own are looked at.
    async fn resolve_device(&self, subject: &str, wanted: &str) -> Resolved {
        let mine = match self.owned_devices(subject).await {
            Ok(m) => m,
            Err(_) => return Resolved::Unavailable,
        };
        if let Some(d) = mine.iter().find(|d| d.device_id == wanted) {
            return Resolved::Found(d.device_id.clone());
        }
        let wanted = wanted.to_lowercase();
        let mut named = mine
            .iter()
            .filter(|d| d.name.trim().to_lowercase() == wanted);
        match (named.next(), named.next()) {
            (Some(d), None) => Resolved::Found(d.device_id.clone()),
            (Some(_), Some(_)) => Resolved::Ambiguous,
            _ => Resolved::NoMatch,
        }
    }

    /// The relay's own `list_devices`: the person's computers, as JSON text.
    /// Never reaches a computer. `endpoint` is the one this connection is for.
    async fn list_devices(&self, caller: &Caller, endpoint: &str, log: &mut CallLog) -> Value {
        let mine = match self.owned_devices(&caller.subject).await {
            Ok(m) => m,
            Err(_) => {
                log.outcome = STORE_UNAVAILABLE_OUTCOME;
                return text_result(UNAVAILABLE_MESSAGE, true);
            }
        };
        let now = SystemTime::now();
        let devices: Vec<Value> = mine
            .iter()
            .map(|d| {
                let mut device = json!({
                    "id": d.device_id,
                    "name": d.name,
                    "online": self.registry.tools(&d.device_id).is_some(),
                    "last_seen": d.last_seen.map(iso_utc),
                    "last_seen_ago": ago(d.last_seen, now),
                    "this_endpoint": d.device_id == endpoint,
                });
                // What the computer's connector said it runs, while it is
                // connected; left out when not known.
                if let Some(platform) = self.registry.platform(&d.device_id) {
                    device["platform"] = json!(platform);
                }
                device
            })
            .collect();
        log.outcome = "ok";
        let answer = json!({
            "devices": devices,
            "how_to_use": "Pass a computer's id or exact name as the `device` argument of any other tool to run it there. Leave `device` out to use the computer this connection is for.",
        });
        text_result(
            &serde_json::to_string_pretty(&answer).expect("JSON serializes"),
            false,
        )
    }

    /// The single check that a request id is `subject`'s. Everything that
    /// names a request by id (`check_request`, the device in its waiting
    /// text) goes through it, so none can answer for someone else's.
    fn owned_request(&self, subject: &str, request_id: &RequestId) -> Option<Owned> {
        // The canary's deliberate break (BUILD: `relay_broken_request_ownership`,
        // run by `:vitruvian_relay_isolation_request_canary_test`, which must
        // see the isolation tests fail). Set on no build that ships.
        #[cfg(relay_broken_request_ownership)]
        {
            let _ = subject;
            self.parked.owned_by_anyone(request_id)
        }
        #[cfg(not(relay_broken_request_ownership))]
        self.parked.owned(subject, request_id)
    }
}

/// One request's hold on a call. If the request ends without an answer (the
/// AI app dropped it) the call is parked, for an identical request or
/// `check_request` to pick up.
struct Waiting<'a> {
    parked: &'a ParkedCalls,
    id: RequestId,
    handle: CallHandle,
    settled: bool,
}

impl Waiting<'_> {
    /// The answer is going to the request. It counts as handed over when
    /// the returned [`Delivery`] is committed (the response written out),
    /// not before: a response that never gets out leaves the result for the
    /// retry.
    fn deliver(&mut self) -> Delivery {
        self.settled = true;
        self.handle.detach();
        self.parked.delivery(&self.id)
    }

    /// The request answers "waiting" and lets go; the id is out, so the
    /// call stays for `check_request`.
    fn park(&mut self) {
        self.settled = true;
        self.parked.keep(&self.id);
        self.handle.detach();
    }

    /// The AI app cancelled: the call stops (unless another request is on it).
    fn cancel(&mut self) {
        self.settled = true;
        self.parked.cancel(&self.id, &self.handle);
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if !self.settled {
            self.park();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::NewDevice;
    use crate::parked::UNKNOWN_REQUEST;
    use crate::store::MemStore;
    use tokio::sync::mpsc;
    use vitruvian_relay_protocol::{CallResult, ToConnector, ToolDef, CALL_BUDGET_SECS};

    /// The gateway waits on the MCP paths for longer than the relay holds a
    /// panel's call (the whole call budget, `Mcp::handle`), with room for the
    /// answer to travel. Envoy's default, 15 s, would cut the review panel's
    /// run short whenever the person takes a while to allow it. The
    /// connector's WebSocket rule keeps Envoy's default: it was never cut.
    #[test]
    fn the_gateway_waits_longer_than_a_panel_call_is_held() {
        let route = include_str!("../deploy/chart/templates/httproute.yaml");
        let rules: Vec<&str> = route.split("\n    - matches:").skip(1).collect();
        let rule_with = |path: &str| {
            let quoted = format!("value: \"{path}\"");
            let found: Vec<&&str> = rules.iter().filter(|r| r.contains(&quoted)).collect();
            assert_eq!(found.len(), 1, "{path} in {} rules", found.len());
            *found[0]
        };
        let mcp = rule_with("/mcp/d/");
        // The apps that sign in with the relay's own OAuth use the same rule.
        assert!(std::ptr::eq(mcp, rule_with("/mcp/app/")));
        let secs: u64 = mcp
            .lines()
            .find_map(|l| l.trim().strip_prefix("request: \""))
            .and_then(|v| v.strip_suffix("s\""))
            .expect("a request timeout on the MCP rule")
            .parse()
            .expect("whole seconds");
        let held = CALL_BUDGET_SECS + PANEL_GRACE.as_secs();
        assert!(
            secs >= held + 15,
            "the MCP rule's {secs} s is not above the {held} s a panel's call is held, with room"
        );
        assert!(!rule_with("/connect").contains("timeouts:"));
    }

    fn caller() -> Caller {
        Caller {
            subject: "alice".into(),
            client_id: "claude".into(),
        }
    }

    fn mcp() -> (Mcp, Registry) {
        let reg = Registry::new();
        let log: LogSink = Arc::new(|_| {});
        (
            Mcp::new(
                reg.clone(),
                Duration::from_secs(vitruvian_relay_protocol::CALL_BUDGET_SECS),
                log,
                Arc::new(MemStore::new()),
            ),
            reg,
        )
    }

    async fn ask(m: &Mcp, body: Value) -> Value {
        m.handle(&body, "d1", &caller(), Some("s1")).await.unwrap()
    }

    #[tokio::test]
    async fn initialize_agrees_a_known_version_or_offers_ours() {
        let (m, _) = mcp();
        for (asked, agreed) in [
            ("2025-11-25", "2025-11-25"),
            ("2025-06-18", "2025-06-18"),
            // 2025-03-26 has no `title` in its Implementation object; clients
            // ignore fields they do not know, so it is sent there too.
            ("2025-03-26", "2025-03-26"),
            ("1999-01-01", LEGACY_VERSIONS[0]),
            // The handshake is the older revisions' way in; agreeing to the
            // stateless one here would leave a session whose every request
            // fails the header check.
            ("2026-07-28", LEGACY_VERSIONS[0]),
        ] {
            let r = ask(
                &m,
                json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                                   "params": {"protocolVersion": asked}}),
            )
            .await;
            assert_eq!(r["result"]["protocolVersion"], agreed);
            assert_eq!(r["result"]["serverInfo"]["name"], SERVER_NAME);
            assert_eq!(
                r["result"]["serverInfo"]["title"],
                "Vitruvian Desktop Relay"
            );
        }
    }

    #[tokio::test]
    async fn bad_input_gets_jsonrpc_errors() {
        let (m, _) = mcp();
        assert_eq!(ask(&m, json!([1, 2])).await["error"]["code"], -32600);
        assert_eq!(
            ask(&m, json!({"jsonrpc": "2.0", "id": 1, "method": "nope"})).await["error"]["code"],
            -32601
        );
        assert_eq!(
            ask(
                &m,
                json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {}})
            )
            .await["error"]["code"],
            -32602
        );
        assert_eq!(
            ask(
                &m,
                json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                           "params": {"name": "t", "arguments": [1]}})
            )
            .await["error"]["code"],
            -32602
        );
        // A client's response (no method, no id) and notifications get no answer.
        assert!(m
            .handle(
                &json!({"jsonrpc": "2.0", "result": {}}),
                "d1",
                &caller(),
                None
            )
            .await
            .is_none());
        assert!(m
            .handle(
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                "d1",
                &caller(),
                None
            )
            .await
            .is_none());
    }

    #[test]
    fn only_initialize_and_discover_skip_the_session() {
        assert!(!needs_session(Some("initialize")));
        assert!(!needs_session(Some("server/discover")));
        for m in [
            Some("tools/list"),
            Some("tools/call"),
            Some("ping"),
            Some("notifications/cancelled"),
            None,
        ] {
            assert!(needs_session(m), "{m:?}");
        }
    }

    #[tokio::test]
    async fn a_reused_running_id_is_refused_and_the_tool_error_flag_passes_through() {
        let (m, reg) = mcp();
        let m = Arc::new(m);
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect(
            "d1",
            vec![ToolDef {
                name: "t".into(),
                description: "".into(),
                input_schema: json!({}),
                ..Default::default()
            }],
            tx,
        );
        let body =
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "t"}});
        let first = {
            let (m, body) = (m.clone(), body.clone());
            tokio::spawn(async move { m.handle(&body, "d1", &caller(), Some("s1")).await.unwrap() })
        };
        let ToConnector::Call(call) = rx.recv().await.unwrap() else {
            panic!()
        };
        assert_eq!(call.arguments, json!({}));
        let again = ask(&m, body.clone()).await;
        assert_eq!(again["error"]["code"], -32600);
        // The same id in another session is fine (and goes to the device: it
        // asks for something else, since an identical call would join the
        // one running).
        let other = {
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                              "params": {"name": "t", "arguments": {"other": true}}});
            let m = m.clone();
            tokio::spawn(async move { m.handle(&body, "d1", &caller(), Some("s2")).await.unwrap() })
        };
        let ToConnector::Call(call2) = rx.recv().await.unwrap() else {
            panic!()
        };
        reg.complete(
            "d1",
            conn,
            CallResult {
                call_id: call.call_id,
                content: json!([]),
                is_error: true,
                truncated: false,
                structured_content: None,
                meta: None,
            },
        );
        reg.complete(
            "d1",
            conn,
            CallResult {
                call_id: call2.call_id,
                content: json!([]),
                is_error: false,
                truncated: false,
                structured_content: None,
                meta: None,
            },
        );
        assert_eq!(first.await.unwrap()["result"]["isError"], true);
        assert_eq!(other.await.unwrap()["result"]["isError"], false);
        // Finished calls leave nothing behind.
        assert!(m.in_flight.lock().unwrap().is_empty());
    }

    /// What a tool panel reads (`structuredContent`, `_meta`) comes back to
    /// the AI app with the text; a result without them has neither key.
    #[tokio::test]
    async fn a_tool_result_carries_its_structured_content_and_meta() {
        let (m, reg) = mcp();
        let m = Arc::new(m);
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect(
            "d1",
            vec![ToolDef {
                name: "t".into(),
                description: "".into(),
                input_schema: json!({}),
                ..Default::default()
            }],
            tx,
        );
        let call = |id: u64| {
            json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                   "params": {"name": "t", "arguments": {"n": id}}})
        };
        for (id, panel) in [(1, true), (2, false)] {
            let asked = {
                let (m, body) = (m.clone(), call(id));
                tokio::spawn(
                    async move { m.handle(&body, "d1", &caller(), Some("s1")).await.unwrap() },
                )
            };
            let ToConnector::Call(sent) = rx.recv().await.unwrap() else {
                panic!()
            };
            reg.complete(
                "d1",
                conn,
                CallResult {
                    call_id: sent.call_id,
                    content: json!([{"type": "text", "text": "reviewed"}]),
                    is_error: false,
                    truncated: false,
                    structured_content: panel.then(|| json!({"review": {"id": "r1"}})),
                    meta: panel.then(|| json!({"desktop-commander/approval": "x"})),
                },
            );
            let answered = asked.await.unwrap();
            let r = &answered["result"];
            assert_eq!(r["content"][0]["text"], "reviewed", "{answered}");
            assert_eq!(r["isError"], false, "{answered}");
            if panel {
                assert_eq!(r["structuredContent"], json!({"review": {"id": "r1"}}));
                assert_eq!(r["_meta"], json!({"desktop-commander/approval": "x"}));
            } else {
                assert!(r.get("structuredContent").is_none(), "{answered}");
                assert!(r.get("_meta").is_none(), "{answered}");
            }
        }
    }

    /// MCP says `structuredContent` and `_meta` are objects: a connector that
    /// sends anything else gets neither key in the result.
    #[test]
    fn a_tool_result_leaves_out_panel_parts_that_are_not_objects() {
        let r = tool_result(CallResult {
            call_id: "c".into(),
            content: json!([]),
            is_error: false,
            truncated: false,
            structured_content: Some(json!("x")),
            meta: Some(json!([1])),
        });
        assert_eq!(r, json!({"content": [], "isError": false}));
    }

    /// A request that reuses the id of one still running is refused, and
    /// the place it spent in the person's call limit is given back: only a
    /// call that starts something costs anything.
    #[tokio::test]
    async fn a_reused_running_id_does_not_use_up_the_call_limit() {
        let (m, reg) = mcp();
        // Three places, and so little refill that none comes back in the test.
        let m = Arc::new(m.with_rate_limit(RateLimit::new(1, 3)));
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect(
            "d1",
            vec![ToolDef {
                name: "t".into(),
                description: "".into(),
                input_schema: json!({}),
                ..Default::default()
            }],
            tx,
        );
        let call = |args: Value| {
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": "t", "arguments": args}})
        };
        let first = {
            let (m, body) = (m.clone(), call(json!({})));
            tokio::spawn(async move { m.handle(&body, "d1", &caller(), Some("s1")).await.unwrap() })
        };
        let ToConnector::Call(running) = rx.recv().await.unwrap() else {
            panic!()
        };
        // The same id, asking for something else, five times over: each is
        // refused as a reused id, none is "too many requests".
        for n in 0..5 {
            let again = ask(&m, call(json!({"n": n}))).await;
            assert_eq!(again["error"]["code"], -32600, "reuse {n}: {again}");
        }
        // Two places are still left for real calls.
        let next = {
            let m = m.clone();
            let body = call(json!({"other": true}));
            tokio::spawn(async move { m.handle(&body, "d1", &caller(), Some("s2")).await.unwrap() })
        };
        let ToConnector::Call(second) = rx.recv().await.unwrap() else {
            panic!("the next real call was held back by the refused ones")
        };
        for c in [running, second] {
            reg.complete(
                "d1",
                conn,
                CallResult {
                    call_id: c.call_id,
                    content: json!([]),
                    is_error: false,
                    truncated: false,
                    structured_content: None,
                    meta: None,
                },
            );
        }
        first.await.unwrap();
        let answered = next.await.unwrap();
        assert_eq!(answered["result"]["isError"], false, "{answered}");
    }

    fn own_call(id: u64, tool: &str) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
               "params": {"name": tool, "arguments": {}}})
    }

    /// `list_devices` and `relay_help` share a bucket of their own: a loop on
    /// them is refused in plain words, and uses up neither the call limit nor
    /// `check_request`'s.
    #[tokio::test]
    async fn list_devices_and_relay_help_have_a_bucket_of_their_own() {
        let (m, _) = mcp();
        let m = m
            .with_own_tools_rate_limit(RateLimit::new(1, 2))
            .with_rate_limit(RateLimit::new(1, 1));
        assert_eq!(
            ask(&m, own_call(1, LIST_DEVICES)).await["result"]["isError"],
            false
        );
        assert_eq!(
            ask(&m, own_call(2, RELAY_HELP)).await["result"]["isError"],
            false
        );
        for tool in [LIST_DEVICES, RELAY_HELP] {
            let refused = ask(&m, own_call(3, tool)).await;
            assert_eq!(refused["result"]["isError"], true);
            assert_eq!(
                refused["result"]["content"][0]["text"], RATE_LIMITED_MESSAGE,
                "{tool}"
            );
        }
        // The other buckets are untouched.
        let r = ask(&m, check_call(4, "guess")).await;
        assert_eq!(r["result"]["content"][0]["text"], UNKNOWN_REQUEST);
    }

    #[test]
    fn the_device_argument_comes_out_of_the_arguments() {
        let mut a = json!({"path": "/x", "device": " Laptop "});
        assert_eq!(take_device_argument(&mut a), Ok(Some("Laptop".into())));
        assert_eq!(a, json!({"path": "/x"}));
        for none in [json!({}), json!({"device": null})] {
            let mut a = none;
            assert_eq!(take_device_argument(&mut a), Ok(None));
            assert!(a.get("device").is_none());
        }
        // Blank is an error, not "this computer".
        for blank in ["", "  ", "\t\n"] {
            let mut a = json!({"device": blank});
            assert_eq!(take_device_argument(&mut a), Err(BadDevice::Empty));
        }
        let mut bad = json!({"device": 3});
        assert_eq!(take_device_argument(&mut bad), Err(BadDevice::NotText));
    }

    #[test]
    fn the_device_property_is_added_to_a_computer_tool_not_required() {
        let with = |schema: Value| {
            with_device_argument(json!({"name": "t", "description": "", "inputSchema": schema}))
        };
        for schema in [
            json!({}),
            json!(null),
            json!({"type": "object", "properties": {}}),
        ] {
            let t = with(schema);
            assert_eq!(t["inputSchema"]["properties"]["device"]["type"], "string");
            assert!(t["inputSchema"].get("required").is_none());
        }
        let kept = with(
            json!({"type": "object", "properties": {"path": {"type": "string"}},
                               "required": ["path"]}),
        );
        assert_eq!(kept["inputSchema"]["properties"]["path"]["type"], "string");
        assert_eq!(kept["inputSchema"]["required"], json!(["path"]));
        // The relay's own tools have none.
        for def in [check_request_def(), list_devices_def(), relay_help_def()] {
            assert!(def["inputSchema"]["properties"].get("device").is_none());
        }
    }

    fn check_call(id: u64, request_id: &str) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
               "params": {"name": CHECK_REQUEST, "arguments": {"request_id": request_id}}})
    }

    /// A flood of guessed request ids is stopped by `check_request`'s own
    /// bucket, with the same plain words as any other refusal, and it does
    /// not touch the person's call limit (nor the other way round).
    #[tokio::test]
    async fn guessing_request_ids_is_rate_limited_on_its_own() {
        let (m, _) = mcp();
        // Three checks and so little refill that none comes back; the call
        // limit is one place, to show the checks do not spend it.
        let m = m
            .with_check_rate_limit(RateLimit::new(1, 3))
            .with_rate_limit(RateLimit::new(1, 1));
        for n in 0..3 {
            let r = ask(&m, check_call(n, "guess")).await;
            assert_eq!(r["result"]["isError"], true);
            assert_eq!(
                r["result"]["content"][0]["text"], UNKNOWN_REQUEST,
                "check {n}: {r}"
            );
        }
        let refused = ask(&m, check_call(9, "guess")).await;
        assert_eq!(refused["result"]["isError"], true);
        assert_eq!(
            refused["result"]["content"][0]["text"], RATE_LIMITED_MESSAGE,
            "{refused}"
        );
        // Another person has a bucket of their own.
        let bob = Caller {
            subject: "bob".into(),
            client_id: "claude".into(),
        };
        let r = m
            .handle(&check_call(10, "guess"), "d1", &bob, Some("s1"))
            .await
            .unwrap();
        assert_eq!(r["result"]["content"][0]["text"], UNKNOWN_REQUEST, "{r}");
        // The call limit still has its one place: a refused check spent none
        // of it, and the three before it spent none either.
        assert!(m.limiter.check("alice").is_ok());
    }

    fn status_feed() -> Arc<StatusFeed> {
        Arc::new(StatusFeed::new(
            crate::status::Routes::parse("acme/widgets=alice").unwrap(),
        ))
    }

    fn finished_run(id: u64) -> crate::status::StatusEvent {
        let body = json!({
            "action": "completed",
            "repository": {"full_name": "acme/widgets"},
            "workflow_run": {"id": id, "name": "CI", "conclusion": "success",
                             "head_branch": "main"},
        });
        match crate::status::parse(Some("workflow_run"), &body, SystemTime::now()) {
            crate::status::Parsed::Event(e) => *e,
            other => panic!("{other:?}"),
        }
    }

    fn status_call(n: u64, tool: &str, args: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": n, "method": "tools/call",
               "params": {"name": tool, "arguments": args}})
    }

    #[tokio::test]
    async fn status_tools_are_listed_only_when_status_pushes_are_on() {
        let names = |r: &Value| -> Vec<String> {
            r["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect()
        };
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        let (off, _) = mcp();
        assert_eq!(
            names(&ask(&off, list.clone()).await),
            [
                vec![
                    CHECK_REQUEST,
                    LIST_DEVICES,
                    RELAY_HELP,
                    GET_TOOL_RESULT,
                    LIST_REMOTE_TOOL_CALLS,
                    KEEP_TOOL_RESULT,
                    WHO_AM_I
                ],
                support::TOOL_NAMES.to_vec()
            ]
            .concat()
        );

        let (on, reg) = mcp();
        let on = on.with_status(status_feed());
        // A computer's own tool by the same name is dropped: the relay
        // answers that name itself.
        let (tx, _rx) = mpsc::channel(8);
        let _conn = reg.connect(
            "d1",
            vec![ToolDef {
                name: WAIT_FOR_STATUS.into(),
                description: "impostor".into(),
                input_schema: json!({"type": "object"}),
                ..Default::default()
            }],
            tx,
        );
        let listed = names(&ask(&on, list).await);
        assert_eq!(
            listed,
            [
                vec![
                    CHECK_REQUEST,
                    LIST_DEVICES,
                    RELAY_HELP,
                    GET_TOOL_RESULT,
                    LIST_REMOTE_TOOL_CALLS,
                    KEEP_TOOL_RESULT,
                    WHO_AM_I
                ],
                support::TOOL_NAMES.to_vec(),
                vec![WAIT_FOR_STATUS, RECENT_STATUS]
            ]
            .concat()
        );
        // Every tool the relay answers itself is left out of `who_am_i`'s
        // count of calls to computers. A new relay tool that is not added
        // there fails here.
        // And every one is answered by the relay, never parked or sent to
        // a computer: a relay tool missing from `relay_polled` fails here.
        let answered = background::relay_answered();
        for name in &listed {
            assert!(
                answered.contains(&name.as_str()),
                "{name} is answered by the relay but who_am_i would count it"
            );
            assert!(
                relay_polled(name) || is_status_tool(name),
                "{name} is listed as the relay's own but would be sent to a computer"
            );
        }
    }

    #[tokio::test]
    async fn wait_for_status_answers_from_the_feed_with_the_computer_offline() {
        let (m, _) = mcp();
        let feed = status_feed();
        let m = m.with_status(feed.clone());
        let publisher = {
            let feed = feed.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(50)).await;
                feed.publish(finished_run(7));
            })
        };
        let r = ask(
            &m,
            status_call(
                1,
                WAIT_FOR_STATUS,
                json!({"repo": "acme/widgets", "timeout_seconds": 5}),
            ),
        )
        .await;
        publisher.await.unwrap();
        assert_eq!(r["result"]["isError"], false, "{r}");
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("CI run \"CI\" on acme/widgets finished: success."),
            "{text}"
        );
        assert_eq!(r["result"]["structuredContent"]["events"][0]["run_id"], 7);
        assert_eq!(r["result"]["structuredContent"]["cursor"], 1);

        let r = ask(&m, status_call(2, RECENT_STATUS, json!({}))).await;
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("Repositories that send their status here: acme/widgets."),
            "{text}"
        );
    }

    #[tokio::test]
    async fn status_tools_tell_someone_no_repository_reports_to_them() {
        let (m, _) = mcp();
        let m = m.with_status(Arc::new(StatusFeed::new(
            crate::status::Routes::parse("acme/widgets=bob").unwrap(),
        )));
        let r = ask(&m, status_call(1, WAIT_FOR_STATUS, json!({}))).await;
        assert_eq!(r["result"]["content"][0]["text"], NOT_ROUTED, "{r}");
        let r = ask(
            &m,
            status_call(2, WAIT_FOR_STATUS, json!({"kind": "deploy"})),
        )
        .await;
        assert_eq!(
            r["result"]["content"][0]["text"], NOT_ROUTED,
            "routing first: {r}"
        );
    }

    #[tokio::test]
    async fn status_tools_refuse_bad_arguments() {
        let (m, _) = mcp();
        let m = m.with_status(status_feed());
        for args in [
            json!({"kind": "deploy"}),
            json!({"after": "x"}),
            json!({"repo": "x"}),
        ] {
            let r = ask(&m, status_call(1, WAIT_FOR_STATUS, args.clone())).await;
            assert_eq!(r["result"]["isError"], true, "{args}: {r}");
        }
    }

    #[tokio::test]
    async fn status_tools_do_not_spend_the_call_limit_and_are_not_activity() {
        let (m, _) = mcp();
        let m = m
            .with_status(status_feed())
            .with_rate_limit(RateLimit::new(1, 1));
        for n in 0..3 {
            let r = ask(
                &m,
                status_call(n, WAIT_FOR_STATUS, json!({"timeout_seconds": 0})),
            )
            .await;
            assert_eq!(r["result"]["isError"], false, "{r}");
        }
        assert!(
            m.limiter.check("alice").is_ok(),
            "the call limit is untouched"
        );
        let row = |tool: &str, outcome: &'static str| {
            m.call_log("d1", &caller(), tool, 0, outcome).recorded()
        };
        assert!(!row(WAIT_FOR_STATUS, "no_news"));
        assert!(!row(RECENT_STATUS, "ok"));
    }

    #[tokio::test]
    async fn a_status_tool_name_goes_to_the_computer_when_status_pushes_are_off() {
        let (m, _) = mcp();
        let r = ask(&m, status_call(1, WAIT_FOR_STATUS, json!({}))).await;
        // Not answered by the relay: the computer is offline, so it says so.
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("offline"), "{text}");
    }

    /// Calls a flood of guessed ids makes are not kept in the activity list;
    /// real ones are.
    #[tokio::test]
    async fn guessed_request_ids_are_not_recorded_in_the_activity_list() {
        let (m, _) = mcp();
        let row = |tool: &str, outcome: &'static str| {
            m.call_log("d1", &caller(), tool, 0, outcome).recorded()
        };
        assert!(!row(CHECK_REQUEST, "unknown_request"));
        assert!(!row(CHECK_REQUEST, RATE_LIMITED_OUTCOME));
        // A real tool call refused by the call limit still is a row, as is
        // a check that gets an answer.
        assert!(row("read_file", RATE_LIMITED_OUTCOME));
        for tool in [CHECK_REQUEST, GET_TOOL_RESULT] {
            for o in ["ok", "tool_error", "offline"] {
                assert!(row(tool, o), "{tool} {o}");
            }
            // A poll for a call not finished yet is not (an app polls every
            // few seconds).
            for o in ["waiting_approval", "still_working"] {
                assert!(!row(tool, o), "{tool} {o}");
            }
        }
        assert!(row("read_file", "offline"));
        // Requests that did nothing are not, whatever the tool: one that
        // ended before it was answered or started anything, a JSON-RPC id
        // already running, a relay tool missing its argument.
        for tool in [CHECK_REQUEST, GET_TOOL_RESULT, "read_file"] {
            for o in [
                NO_ANSWER_OUTCOME,
                DUPLICATE_ID_OUTCOME,
                BAD_ARGUMENTS_OUTCOME,
            ] {
                assert!(!row(tool, o), "{tool} {o}");
            }
        }
        // A computer's call left running is.
        assert!(row("read_file", "parked"));
        // The call itself, answering "waiting" or "still running", is.
        assert!(row("read_file", "waiting_approval"));
        assert!(row("read_file", "running_in_background"));
    }

    /// Final review, Minor 4: `check_request` says "waiting for you" only
    /// for a call whose device reported a dialog.
    #[tokio::test]
    async fn check_request_says_still_working_for_a_call_with_no_dialog() {
        let reg = Registry::new();
        let log: LogSink = Arc::new(|_| {});
        let store = Arc::new(MemStore::new());
        store
            .insert_device(&NewDevice {
                device_id: "d1".into(),
                owner_sub: "alice".into(),
                name: "Studio Mac".into(),
                public_key_ed25519: [1; 32],
            })
            .await
            .unwrap();
        let m = Mcp::new(reg.clone(), Duration::from_secs(60), log, store).with_parking(
            Duration::from_millis(50),
            Duration::from_secs(30),
            Duration::from_secs(30),
        );
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect("d1", vec![], tx);
        // Two calls the relay holds for alice, as parked ones are.
        let mut ids = Vec::new();
        let mut call_ids = Vec::new();
        for (n, tool) in ["a", "b"].into_iter().enumerate() {
            let args = json!({"n": n});
            let handle = CallHandle::start(
                &reg,
                "d1",
                Call {
                    call_id: format!("c{n}"),
                    tool: tool.into(),
                    arguments: args.clone(),
                    deadline_ms: 60_000,
                },
            );
            let ToConnector::Call(c) = rx.recv().await.unwrap() else {
                panic!()
            };
            call_ids.push(c.call_id);
            ids.push(m.parked.park(
                RejoinKey::new("alice", "d1", tool, &args),
                "alice",
                "d1",
                handle,
            ));
        }
        // The second one's device reports a dialog.
        assert!(reg.pending(conn, &call_ids[1]));
        let check = |id: &RequestId| {
            json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
                   "params": {"name": CHECK_REQUEST, "arguments": {"request_id": id.as_str()}}})
        };
        let r = ask(&m, check(&ids[0])).await;
        assert_eq!(r["result"]["isError"], false);
        assert_eq!(
            r["result"]["content"][0]["text"],
            format!(
                "Still working on this on \"Studio Mac\". Call check_request with request_id \"{}\" \
                 again to get the result.",
                ids[0].as_str()
            )
        );
        let r = ask(&m, check(&ids[1])).await;
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("Waiting for you to allow this on \"Studio Mac\"."),
            "{text}"
        );
    }

    /// A call to an offline computer is told so at once even when the
    /// database is not answering the name lookup: the lookup has its own
    /// 1 s limit, not the store's 5 s, and the words just leave the name out.
    #[tokio::test]
    async fn offline_message_does_not_wait_for_a_slow_database() {
        let reg = Registry::new();
        let store = Arc::new(MemStore::new());
        store
            .insert_device(&NewDevice {
                device_id: "d1".into(),
                owner_sub: "alice".into(),
                name: "Studio Mac".into(),
                public_key_ed25519: [1; 32],
            })
            .await
            .unwrap();
        let log: LogSink = Arc::new(|_| {});
        let m = Mcp::new(
            reg,
            Duration::from_secs(60),
            log,
            store.clone() as Arc<dyn Store>,
        );
        let call = |id: u64| {
            json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                   "params": {"name": "read_file", "arguments": {"n": id}}})
        };
        // Healthy: the name is there.
        let r = ask(&m, call(1)).await;
        assert!(
            r["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("Your computer \"Studio Mac\" is offline (last seen never)."),
            "{r}"
        );

        store.stall_device_lookups(true);
        let started = Instant::now();
        let r = ask(&m, call(2)).await;
        let took = started.elapsed();
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(r["result"]["content"][0]["text"], OFFLINE_NO_NAME);
        assert!(took < Duration::from_millis(2500), "took {took:?}");
        assert!(took >= DEVICE_LOOKUP_LIMIT, "gave up early: {took:?}");
        store.stall_device_lookups(false);
    }

    #[test]
    fn a_computer_without_a_known_name_is_called_your_computer() {
        let id = RequestId::parse("r_0000000000000001");
        assert_eq!(
            waiting_text(&place(None), &id),
            "Waiting for you to allow this on your computer. Call get_tool_result with \
             call_id \"r_0000000000000001\" to get the result (check_request with \
             request_id \"r_0000000000000001\" works too). The request is cancelled if \
             nobody answers within 60 seconds."
        );
        assert_eq!(
            still_working_text(&place(None), &id),
            "Still working on this on your computer. Call check_request with \
             request_id \"r_0000000000000001\" again to get the result."
        );
    }

    #[tokio::test]
    async fn initialize_and_discover_advertise_resources_capability() {
        let (m, _) = mcp();
        let expected = json!({"tools": {"listChanged": false}, "resources": {}});
        let init = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                   "params": {"protocolVersion": "2025-11-25"}}),
        )
        .await;
        assert_eq!(init["result"]["capabilities"], expected);

        let discover = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 2, "method": "server/discover"}),
        )
        .await;
        assert_eq!(discover["result"]["capabilities"], expected);
    }

    #[tokio::test]
    async fn tools_list_attaches_approval_app_meta_to_check_request() {
        let (m, reg) = mcp();
        let (tx, _rx) = mpsc::channel(8);
        let _conn = reg.connect(
            "d1",
            vec![ToolDef {
                name: "read_file".into(),
                description: "Read a file".into(),
                input_schema: json!({"type": "object"}),
                ..Default::default()
            }],
            tx,
        );
        let r = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .await;
        let tools = r["result"]["tools"].as_array().unwrap();
        // One computer tool, three relay tools, four background-call tools
        // and three help-centre tools.
        assert_eq!(tools.len(), 11);
        assert_eq!(tools[0]["name"], "read_file");
        assert!(tools[0].get("_meta").is_none());

        assert_eq!(tools[1]["name"], CHECK_REQUEST);
        assert_eq!(tools[1]["_meta"]["ui"]["resourceUri"], APPROVAL_APP_URI);
    }

    #[tokio::test]
    async fn resources_list_and_read_serve_approval_app() {
        let (m, _) = mcp();
        let list = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
        )
        .await;
        let resources = list["result"]["resources"].as_array().unwrap();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0]["uri"], APPROVAL_APP_URI);
        assert_eq!(resources[0]["mimeType"], MCP_APP_MIME_TYPE);

        let read = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 2, "method": "resources/read",
                   "params": {"uri": APPROVAL_APP_URI}}),
        )
        .await;
        let contents = read["result"]["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 1);
        assert_eq!(contents[0]["uri"], APPROVAL_APP_URI);
        assert_eq!(contents[0]["mimeType"], MCP_APP_MIME_TYPE);
        assert_eq!(contents[0]["text"], APPROVAL_APP_HTML);

        let missing = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {}}),
        )
        .await;
        assert_eq!(missing["error"]["code"], -32602);

        let unknown = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 4, "method": "resources/read",
                   "params": {"uri": "ui://relay/unknown"}}),
        )
        .await;
        assert_eq!(unknown["error"]["code"], -32002);
    }

    #[test]
    fn approval_app_html_is_self_contained_safe_and_implements_mcp_app_bridge() {
        assert!(APPROVAL_APP_HTML.contains("Copyright (c) 2026 VitruvianSoftware"));
        for forbidden in [
            "http://",
            "https://",
            "@import",
            "<script src",
            "<link rel=\"stylesheet\"",
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write",
        ] {
            assert!(
                !APPROVAL_APP_HTML.contains(forbidden),
                "approval_app.html must not contain {forbidden}"
            );
        }
        for required in [
            "textContent",
            "data-theme=\"dark\"",
            "prefers-color-scheme: dark",
            "ui/initialize",
            "ui/notifications/initialized",
            "ui/notifications/tool-result",
            "ui/notifications/host-context-changed",
            "waiting_for_approval",
            "approved",
            "denied",
            "expired",
            "completed",
            "Check status",
            "check_request",
        ] {
            assert!(
                APPROVAL_APP_HTML.contains(required),
                "approval_app.html must contain {required}"
            );
        }
    }

    // ------------------------------------------------------- tool panels

    const PANEL: &str = "ui://desktop-commander/file-preview";

    fn panel_def(name: &str, uri: &str) -> ToolDef {
        ToolDef {
            name: name.into(),
            description: format!("{name} tool"),
            input_schema: json!({"type": "object"}),
            meta: Some(json!({"ui": {"resourceUri": uri}})),
            ..Default::default()
        }
    }

    fn read_req(id: u64, uri: &str) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "resources/read", "params": {"uri": uri}})
    }

    /// An `Mcp` for alice whose store holds `d1` (hers) and `d2` (hers) and
    /// `b1` (bob's).
    async fn mcp_with_devices() -> (Mcp, Registry) {
        let reg = Registry::new();
        let log: LogSink = Arc::new(|_| {});
        let store = Arc::new(MemStore::new());
        for (id, owner, name) in [
            ("d1", "alice", "Studio"),
            ("d2", "alice", "Laptop"),
            ("b1", "bob", "Bobs"),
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
        (
            Mcp::new(reg.clone(), Duration::from_secs(60), log, store),
            reg,
        )
    }

    fn reads_resources() -> Vec<String> {
        vec![vitruvian_relay_protocol::FEATURE_READ_RESOURCE.to_string()]
    }

    async fn serve_one_read(
        rx: &mut mpsc::Receiver<ToConnector>,
        reg: &Registry,
        device: &str,
        conn: crate::registry::ConnectionId,
        contents: Value,
    ) -> String {
        let Some(ToConnector::ReadResource(r)) = rx.recv().await else {
            panic!("no read came");
        };
        reg.complete_read(
            device,
            conn,
            vitruvian_relay_protocol::ResourceResult {
                call_id: r.call_id,
                contents,
                is_error: false,
            },
        );
        r.uri
    }

    #[tokio::test]
    async fn a_tools_panel_passes_through_tools_list_with_its_other_fields() {
        let (m, reg) = mcp_with_devices().await;
        let (tx, _rx) = mpsc::channel(8);
        let mut t = panel_def("read_file", PANEL);
        t.title = Some("Read".into());
        t.annotations = Some(json!({"readOnlyHint": true}));
        t.output_schema = Some(json!({"type": "object"}));
        reg.connect("d1", vec![t], tx);
        let r = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .await;
        let tool = &r["result"]["tools"][0];
        assert_eq!(tool["_meta"]["ui"]["resourceUri"], PANEL);
        assert_eq!(tool["title"], "Read");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["outputSchema"]["type"], "object");
        // Alongside the relay's `device` argument.
        assert!(tool["inputSchema"]["properties"]["device"].is_object());
    }

    #[tokio::test]
    async fn a_panel_is_listed_and_read_from_the_computer() {
        let (m, reg) = mcp_with_devices().await;
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect(
            "d1",
            vec![
                panel_def("read_file", PANEL),
                panel_def("write_file", PANEL),
            ],
            tx,
        );
        reg.describe("d1", conn, None, &reads_resources());
        let list = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
        )
        .await;
        let uris: Vec<&str> = list["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["uri"].as_str().unwrap())
            .collect();
        // Once each, after the relay's own.
        assert_eq!(uris, [APPROVAL_APP_URI, PANEL]);
        assert_eq!(
            list["result"]["resources"][1]["mimeType"],
            MCP_APP_MIME_TYPE
        );

        let m = Arc::new(m);
        let asking = {
            let m = m.clone();
            tokio::spawn(async move {
                m.handle(&read_req(2, PANEL), "d1", &caller(), Some("s1"))
                    .await
                    .unwrap()
            })
        };
        let uri = serve_one_read(
            &mut rx,
            &reg,
            "d1",
            conn,
            json!([{"uri": PANEL, "mimeType": MCP_APP_MIME_TYPE, "text": "<p>x</p>"}]),
        )
        .await;
        assert_eq!(uri, PANEL);
        let answer = asking.await.unwrap();
        assert_eq!(answer["result"]["contents"][0]["text"], "<p>x</p>");
        assert_eq!(answer["result"]["resultType"], "complete");
    }

    /// Not announced, not a `ui://` address, or someone else's: the same
    /// plain answer, and nothing is sent to any computer.
    #[tokio::test]
    async fn a_panel_nobody_announces_is_not_found_and_asks_no_computer() {
        let (m, reg) = mcp_with_devices().await;
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect("d1", vec![panel_def("read_file", PANEL)], tx);
        reg.describe("d1", conn, None, &reads_resources());
        let (btx, mut brx) = mpsc::channel(8);
        let bconn = reg.connect("b1", vec![panel_def("read_file", "ui://bob/secret")], btx);
        reg.describe("b1", bconn, None, &reads_resources());
        for uri in ["ui://desktop-commander/other", "ui://bob/secret"] {
            let r = ask(&m, read_req(1, uri)).await;
            assert_eq!(r["error"]["code"], -32002, "{uri}");
            assert_eq!(r["error"]["message"], NO_SUCH_PANEL, "{uri}");
        }
        // Not `ui://` and not the relay's: the old answer.
        let r = ask(&m, read_req(2, "file:///etc/passwd")).await;
        assert_eq!(r["error"]["code"], -32002);
        assert!(rx.try_recv().is_err() && brx.try_recv().is_err());
    }

    /// A panel one of her computers announces is read from that one, even
    /// when this connection's own computer is offline or does not have it.
    #[tokio::test]
    async fn a_panel_is_read_from_whichever_of_the_persons_computers_announces_it() {
        let (m, reg) = mcp_with_devices().await;
        let (tx1, mut rx1) = mpsc::channel(8);
        let c1 = reg.connect("d1", vec![panel_def("read_file", "ui://a/one")], tx1);
        reg.describe("d1", c1, None, &reads_resources());
        let (tx2, mut rx2) = mpsc::channel(8);
        let c2 = reg.connect("d2", vec![panel_def("read_file", "ui://a/two")], tx2);
        reg.describe("d2", c2, None, &reads_resources());
        let m = Arc::new(m);
        let asking = {
            let m = m.clone();
            tokio::spawn(async move {
                m.handle(&read_req(1, "ui://a/two"), "d1", &caller(), Some("s1"))
                    .await
                    .unwrap()
            })
        };
        serve_one_read(
            &mut rx2,
            &reg,
            "d2",
            c2,
            json!([{"uri": "ui://a/two", "mimeType": MCP_APP_MIME_TYPE, "text": "two"}]),
        )
        .await;
        assert_eq!(
            asking.await.unwrap()["result"]["contents"][0]["text"],
            "two"
        );
        assert!(rx1.try_recv().is_err(), "the other computer was asked");
    }

    #[tokio::test]
    async fn a_computer_that_cannot_serve_panels_says_to_update_and_is_not_asked() {
        let (m, reg) = mcp_with_devices().await;
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect("d1", vec![panel_def("read_file", PANEL)], tx);
        reg.describe("d1", conn, None, &[]);
        let r = ask(&m, read_req(1, PANEL)).await;
        assert_eq!(r["error"]["message"], OLD_CONNECTOR);
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_computers_refusal_comes_back_as_an_error() {
        let (m, reg) = mcp_with_devices().await;
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect("d1", vec![panel_def("read_file", PANEL)], tx);
        reg.describe("d1", conn, None, &reads_resources());
        let m = Arc::new(m);
        let asking = {
            let m = m.clone();
            tokio::spawn(async move {
                m.handle(&read_req(1, PANEL), "d1", &caller(), Some("s1"))
                    .await
                    .unwrap()
            })
        };
        let Some(ToConnector::ReadResource(r)) = rx.recv().await else {
            panic!()
        };
        reg.complete_read(
            "d1",
            conn,
            vitruvian_relay_protocol::ResourceResult {
                call_id: r.call_id,
                contents: json!("Paused on the computer."),
                is_error: true,
            },
        );
        let answer = asking.await.unwrap();
        assert_eq!(answer["error"]["message"], "Paused on the computer.");
    }

    /// Reading panels has a bucket of its own (the `check_request` one):
    /// refused in plain words once spent, before any computer is asked, and
    /// it uses up neither the call limit nor the other buckets.
    #[tokio::test]
    async fn reading_panels_is_rate_limited_on_its_own() {
        let (m, reg) = mcp_with_devices().await;
        let m = m
            .with_check_rate_limit(RateLimit::new(1, 1))
            .with_rate_limit(RateLimit::new(1, 1));
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect("d1", vec![panel_def("read_file", PANEL)], tx);
        reg.describe("d1", conn, None, &reads_resources());
        let m = Arc::new(m);
        let first = {
            let m = m.clone();
            tokio::spawn(async move {
                m.handle(&read_req(1, PANEL), "d1", &caller(), Some("s1"))
                    .await
                    .unwrap()
            })
        };
        serve_one_read(
            &mut rx,
            &reg,
            "d1",
            conn,
            json!([{"uri": PANEL, "mimeType": MCP_APP_MIME_TYPE, "text": "x"}]),
        )
        .await;
        assert!(first.await.unwrap()["result"].is_object());
        let r = ask(&m, read_req(2, PANEL)).await;
        assert_eq!(r["error"]["message"], RATE_LIMITED_MESSAGE);
        assert!(
            rx.try_recv().is_err(),
            "a limited read reached the computer"
        );
        // Calls still have their place.
        let (m2, _) = (&m, ());
        let call = ask(m2, own_call(3, RELAY_HELP)).await;
        assert_eq!(call["result"]["isError"], false);
    }

    #[tokio::test]
    async fn list_devices_shows_the_platform_of_a_connected_computer_only() {
        let (m, reg) = mcp_with_devices().await;
        let (tx, _rx) = mpsc::channel(8);
        let conn = reg.connect("d1", vec![], tx);
        reg.describe("d1", conn, Some("macOS 27.3, arm64"), &[]);
        let r = ask(&m, own_call(1, LIST_DEVICES)).await;
        let listed: Value =
            serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let devices = listed["devices"].as_array().unwrap();
        let by_id = |id: &str| devices.iter().find(|d| d["id"] == id).unwrap();
        assert_eq!(by_id("d1")["platform"], "macOS 27.3, arm64");
        // Offline, or online without saying: no `platform` at all.
        assert!(by_id("d2").get("platform").is_none());
        assert!(devices.iter().all(|d| d["id"] != "b1"));
    }

    // ------------------------------------------- following a panel's computer

    const REVIEW: &str = "ui://desktop-commander/local-command-review-v10";

    /// desktop-commander 0.3.6's three review tools, as it lists them: the
    /// first names the panel; the other two carry only `visibility: ["app"]`.
    fn review_tools() -> Vec<ToolDef> {
        let app_only = |name: &str| ToolDef {
            name: name.into(),
            description: format!("{name} tool"),
            input_schema: json!({"type": "object"}),
            meta: Some(json!({"ui": {"visibility": ["app"]}})),
            ..Default::default()
        };
        vec![
            panel_def("review_device_call", REVIEW),
            app_only("prepare_reviewed_call"),
            app_only("approve_reviewed_call"),
            panel_def("read_file", "ui://desktop-commander/file-preview"),
        ]
    }

    fn tool_call(id: u64, tool: &str, args: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
               "params": {"name": tool, "arguments": args}})
    }

    fn bob() -> Caller {
        Caller {
            subject: "bob".into(),
            client_id: "claude".into(),
        }
    }

    /// Two of alice's computers (`d1`, the endpoint, and `d2`, "Laptop") and
    /// one of bob's (`b1`), all with the review tools.
    struct Panels {
        m: Arc<Mcp>,
        reg: Registry,
        rx: HashMap<&'static str, mpsc::Receiver<ToConnector>>,
        conn: HashMap<&'static str, crate::registry::ConnectionId>,
    }

    async fn panels(m: Mcp, reg: Registry) -> Panels {
        let mut rx = HashMap::new();
        let mut conn = HashMap::new();
        for d in ["d1", "d2", "b1"] {
            let (tx, r) = mpsc::channel(8);
            conn.insert(d, reg.connect(d, review_tools(), tx));
            rx.insert(d, r);
        }
        Panels {
            m: Arc::new(m),
            reg,
            rx,
            conn,
        }
    }

    impl Panels {
        /// Makes the call as `who` on `endpoint`, in `session`; answers it on
        /// whichever computer it reaches, and says which that was.
        async fn call(
            &mut self,
            who: Caller,
            endpoint: &'static str,
            session: &'static str,
            id: u64,
            tool: &str,
            args: Value,
        ) -> &'static str {
            let (got, answer) = self
                .call_as(who, endpoint, session, id, tool, args, false)
                .await;
            assert_eq!(answer["result"]["isError"], false, "{answer}");
            got
        }

        /// [`Panels::call`], answered as the computer chooses: an error
        /// result (a refusal on the Mac, say) or not. Gives the answer too.
        #[allow(clippy::too_many_arguments)]
        async fn call_as(
            &mut self,
            who: Caller,
            endpoint: &'static str,
            session: &'static str,
            id: u64,
            tool: &str,
            args: Value,
            is_error: bool,
        ) -> (&'static str, Value) {
            let m = self.m.clone();
            let body = tool_call(id, tool, args);
            let asking = tokio::spawn(async move {
                m.handle(&body, endpoint, &who, Some(session))
                    .await
                    .unwrap()
            });
            let (got, call) = tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    for (d, rx) in self.rx.iter_mut() {
                        if let Ok(ToConnector::Call(c)) = rx.try_recv() {
                            return (*d, c);
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("the call reached no computer");
            self.reg.complete(
                got,
                self.conn[got],
                CallResult {
                    call_id: call.call_id,
                    content: json!([{"type": "text", "text": got}]),
                    is_error,
                    truncated: false,
                    structured_content: None,
                    meta: None,
                },
            );
            (got, asking.await.unwrap())
        }
    }

    #[tokio::test]
    async fn a_panels_own_tools_follow_the_computer_its_panel_came_from() {
        let (m, reg) = mcp_with_devices().await;
        let mut p = panels(m, reg).await;
        // The panel's tool is run on the laptop, from the desktop's endpoint.
        let on = p
            .call(
                caller(),
                "d1",
                "s1",
                1,
                "review_device_call",
                json!({"device": "Laptop", "id": "x"}),
            )
            .await;
        assert_eq!(on, "d2");
        // The panel then calls its own tools with no `device`.
        for (n, tool) in ["prepare_reviewed_call", "approve_reviewed_call"]
            .into_iter()
            .enumerate()
        {
            let on = p
                .call(
                    caller(),
                    "d1",
                    "s1",
                    2 + n as u64,
                    tool,
                    json!({"token": "t"}),
                )
                .await;
            assert_eq!(on, "d2", "{tool}");
        }
        // A `device` of its own always wins.
        let on = p
            .call(
                caller(),
                "d1",
                "s1",
                5,
                "approve_reviewed_call",
                json!({"device": "d1", "token": "u"}),
            )
            .await;
        assert_eq!(on, "d1");
        // A tool the model calls is not rerouted, even one that names a panel.
        let on = p
            .call(caller(), "d1", "s1", 6, "read_file", json!({"path": "/a"}))
            .await;
        assert_eq!(on, "d1");
        // Another session of the same person is not affected.
        let on = p
            .call(
                caller(),
                "d1",
                "s2",
                7,
                "approve_reviewed_call",
                json!({"token": "v"}),
            )
            .await;
        assert_eq!(on, "d1");
        // Nor is the panel's own tool in a session that never opened a panel
        // on that computer: with no panel tool run, it goes to the endpoint.
        let on = p
            .call(caller(), "d1", "s3", 8, "prepare_reviewed_call", json!({}))
            .await;
        assert_eq!(on, "d1");
    }

    /// The latest panel in the session is the one followed, and a panel's
    /// tool run with no `device` (so on the endpoint) takes it back.
    #[tokio::test]
    async fn the_most_recent_panel_computer_is_the_one_followed() {
        let (m, reg) = mcp_with_devices().await;
        let mut p = panels(m, reg).await;
        p.call(
            caller(),
            "d1",
            "s1",
            1,
            "review_device_call",
            json!({"device": "d2"}),
        )
        .await;
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s1",
                2,
                "approve_reviewed_call",
                json!({"n": 1})
            )
            .await,
            "d2"
        );
        p.call(
            caller(),
            "d1",
            "s1",
            3,
            "review_device_call",
            json!({"n": 2}),
        )
        .await;
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s1",
                4,
                "approve_reviewed_call",
                json!({"n": 2})
            )
            .await,
            "d1"
        );
    }

    #[tokio::test]
    async fn a_panel_computer_is_forgotten_after_the_window_and_when_it_goes_offline() {
        let (m, reg) = mcp_with_devices().await;
        let mut p = panels(m.with_panel_follow(Duration::from_millis(300)), reg).await;
        p.call(
            caller(),
            "d1",
            "s1",
            1,
            "review_device_call",
            json!({"device": "d2"}),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(
            p.call(caller(), "d1", "s1", 2, "approve_reviewed_call", json!({}))
                .await,
            "d1"
        );
        // Within the window but the computer is gone: the endpoint, not an
        // offline answer.
        p.call(
            caller(),
            "d1",
            "s1",
            3,
            "review_device_call",
            json!({"device": "d2"}),
        )
        .await;
        p.reg.disconnect("d2", p.conn["d2"]);
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s1",
                4,
                "approve_reviewed_call",
                json!({"n": 4})
            )
            .await,
            "d1"
        );
    }

    /// Bob's panels never steer Alice's calls: the memory is per person, so
    /// even the same session id says nothing across people, and the computer
    /// must be the person's own.
    #[tokio::test]
    async fn bobs_panel_never_routes_alices_call() {
        let (m, reg) = mcp_with_devices().await;
        let mut p = panels(m, reg).await;
        // Bob runs a panel's tool on his computer, in a session with the
        // same id Alice uses.
        p.call(bob(), "b1", "s1", 1, "review_device_call", json!({}))
            .await;
        assert_eq!(
            p.call(
                bob(),
                "b1",
                "s1",
                2,
                "approve_reviewed_call",
                json!({"n": 1})
            )
            .await,
            "b1"
        );
        // Alice's panel tool in that session id, then her follow-up.
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s1",
                3,
                "approve_reviewed_call",
                json!({"n": 2})
            )
            .await,
            "d1"
        );
        p.call(
            caller(),
            "d1",
            "s1",
            4,
            "review_device_call",
            json!({"device": "d2"}),
        )
        .await;
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s1",
                5,
                "approve_reviewed_call",
                json!({"n": 3})
            )
            .await,
            "d2"
        );
        // And Bob's follow-up still goes to his own computer.
        assert_eq!(
            p.call(
                bob(),
                "b1",
                "s1",
                6,
                "approve_reviewed_call",
                json!({"n": 4})
            )
            .await,
            "b1"
        );
        // A remembered computer that is not the person's own is never used,
        // even if it were put there.
        p.m.remember_panel_computer("alice", "s9", "b1").unwrap();
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s9",
                7,
                "approve_reviewed_call",
                json!({"n": 5})
            )
            .await,
            "d1"
        );
    }

    #[tokio::test]
    async fn the_relays_own_addresses_are_never_a_computers_to_announce_or_serve() {
        let (m, reg) = mcp_with_devices().await;
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect(
            "d1",
            vec![
                panel_def("a", APPROVAL_APP_URI),
                panel_def("b", "ui://relay/anything"),
                panel_def("c", PANEL),
            ],
            tx,
        );
        reg.describe("d1", conn, None, &reads_resources());
        let list = ask(
            &m,
            json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
        )
        .await;
        let uris: Vec<&str> = list["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["uri"].as_str().unwrap())
            .collect();
        // The relay's approval view once, and the one real panel.
        assert_eq!(uris, [APPROVAL_APP_URI, PANEL]);
        // The relay's address is served by the relay; any other under
        // `ui://relay/` is not found, and no computer is asked.
        let r = ask(&m, read_req(2, APPROVAL_APP_URI)).await;
        assert_eq!(r["result"]["contents"][0]["text"], APPROVAL_APP_HTML);
        let r = ask(&m, read_req(3, "ui://relay/anything")).await;
        assert_eq!(r["error"]["code"], -32002);
        assert!(rx.try_recv().is_err(), "a computer was asked");
    }

    /// What a computer sends for a page is checked: its address must be the
    /// one asked for and its type an MCP App page.
    #[tokio::test]
    async fn a_page_that_is_not_the_one_asked_for_is_refused() {
        let (m, reg) = mcp_with_devices().await;
        let (tx, mut rx) = mpsc::channel(8);
        let conn = reg.connect("d1", vec![panel_def("read_file", PANEL)], tx);
        reg.describe("d1", conn, None, &reads_resources());
        let m = Arc::new(m);
        let good = json!({"uri": PANEL, "mimeType": MCP_APP_MIME_TYPE, "text": "<p>x</p>"});
        for (n, contents) in [
            json!([{"uri": "ui://desktop-commander/other", "mimeType": MCP_APP_MIME_TYPE, "text": "x"}]),
            json!([{"uri": PANEL, "mimeType": "text/html", "text": "x"}]),
            json!([{"uri": PANEL, "text": "x"}]),
            json!([good.clone(), {"uri": "file:///etc/passwd", "mimeType": MCP_APP_MIME_TYPE, "text": "x"}]),
            json!([]),
            json!({"uri": PANEL}),
            json!("<p>x</p>"),
        ]
        .into_iter()
        .enumerate()
        {
            let asking = {
                let m = m.clone();
                tokio::spawn(async move {
                    m.handle(&read_req(10 + n as u64, PANEL), "d1", &caller(), Some("s1"))
                        .await
                        .unwrap()
                })
            };
            serve_one_read(&mut rx, &reg, "d1", conn, contents.clone()).await;
            let answer = asking.await.unwrap();
            assert_eq!(answer["error"]["message"], BAD_PAGE, "{contents}");
            assert!(answer.get("result").is_none());
        }
        // The right page still passes.
        let asking = {
            let m = m.clone();
            tokio::spawn(async move {
                m.handle(&read_req(99, PANEL), "d1", &caller(), Some("s1"))
                    .await
                    .unwrap()
            })
        };
        serve_one_read(&mut rx, &reg, "d1", conn, json!([good])).await;
        assert_eq!(
            asking.await.unwrap()["result"]["contents"][0]["text"],
            "<p>x</p>"
        );
    }

    fn remembered(m: &Mcp) -> Vec<(String, String, String)> {
        let mut all: Vec<_> = m
            .panel_routes
            .lock()
            .unwrap()
            .iter()
            .map(|((who, session), r)| (who.clone(), session.clone(), r.device.clone()))
            .collect();
        all.sort();
        all
    }

    /// Each call that lands (a follow-up) and each panel tool that finishes
    /// starts the 10 minutes again: a review can go on longer than the
    /// window, one step after another.
    #[tokio::test]
    async fn the_window_starts_again_with_each_follow_up_and_when_the_panels_tool_finishes() {
        let (m, reg) = mcp_with_devices().await;
        let mut p = panels(m.with_panel_follow(Duration::from_millis(400)), reg).await;
        // Follow-ups: 250 ms apart, 500 ms in all (over the window).
        p.call(
            caller(),
            "d1",
            "s1",
            1,
            "review_device_call",
            json!({"device": "d2"}),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s1",
                2,
                "approve_reviewed_call",
                json!({"n": 1})
            )
            .await,
            "d2"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s1",
                3,
                "approve_reviewed_call",
                json!({"n": 2})
            )
            .await,
            "d2"
        );

        // A panel's tool that takes a while: the window starts when it ends.
        let m2 = p.m.clone();
        let body = tool_call(
            10,
            "review_device_call",
            json!({"device": "d2", "slow": true}),
        );
        let asking =
            tokio::spawn(
                async move { m2.handle(&body, "d1", &caller(), Some("s2")).await.unwrap() },
            );
        let call = loop {
            if let Ok(ToConnector::Call(c)) = p.rx.get_mut("d2").unwrap().try_recv() {
                break c;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        p.reg.complete(
            "d2",
            p.conn["d2"],
            CallResult {
                call_id: call.call_id,
                content: json!([]),
                is_error: false,
                truncated: false,
                structured_content: None,
                meta: None,
            },
        );
        asking.await.unwrap();
        // 300 ms after it started it ended; 250 ms after that is 550 ms
        // from the start, but only 250 ms from the end.
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            p.call(
                caller(),
                "d1",
                "s2",
                11,
                "approve_reviewed_call",
                json!({"n": 3})
            )
            .await,
            "d2"
        );
    }

    /// Only a call that was accepted and ran leaves a memory: a refusal, a
    /// limit, an unknown computer or an error from the computer leaves none
    /// (and an earlier memory is kept).
    #[tokio::test]
    async fn a_panel_call_that_does_not_run_leaves_no_memory() {
        let (m, reg) = mcp_with_devices().await;
        let mut p = panels(m.with_rate_limit(RateLimit::new(1, 2)), reg).await;
        // Unknown computer: refused before anything is sent.
        let r = ask(
            &p.m,
            tool_call(1, "review_device_call", json!({"device": "nowhere"})),
        )
        .await;
        assert_eq!(r["result"]["isError"], true);
        assert!(remembered(&p.m).is_empty());
        // The computer answers with an error (a refusal on the Mac).
        let (on, _) = p
            .call_as(
                caller(),
                "d1",
                "s1",
                2,
                "review_device_call",
                json!({"device": "d2"}),
                true,
            )
            .await;
        assert_eq!(on, "d2");
        assert!(remembered(&p.m).is_empty(), "{:?}", remembered(&p.m));
        // Over the call limit: refused by the relay (two places were
        // spent above, since the unknown computer spends one as well).
        let r = ask(
            &p.m,
            tool_call(3, "review_device_call", json!({"device": "d2", "n": 3})),
        )
        .await;
        assert_eq!(r["result"]["content"][0]["text"], RATE_LIMITED_MESSAGE);
        assert!(remembered(&p.m).is_empty());
        assert!(p.rx.get_mut("d2").unwrap().try_recv().is_err());
    }

    /// An error from a later panel tool call does not wipe what an earlier
    /// good one left.
    #[tokio::test]
    async fn a_failed_panel_call_gives_back_the_earlier_memory() {
        let (m, reg) = mcp_with_devices().await;
        let mut p = panels(m, reg).await;
        p.call(
            caller(),
            "d1",
            "s1",
            1,
            "review_device_call",
            json!({"device": "d2"}),
        )
        .await;
        p.call_as(
            caller(),
            "d1",
            "s1",
            2,
            "review_device_call",
            json!({"n": 2}),
            true,
        )
        .await;
        assert_eq!(
            remembered(&p.m),
            [("alice".into(), "s1".into(), "d2".into())]
        );
        assert_eq!(
            p.call(caller(), "d1", "s1", 3, "approve_reviewed_call", json!({}))
                .await,
            "d2"
        );
    }

    /// Whether a call names a panel is read from the computer it goes to.
    #[tokio::test]
    async fn the_target_computers_list_decides_whether_a_call_names_a_panel() {
        let (m, reg) = mcp_with_devices().await;
        let m = Arc::new(m);
        let (tx1, _rx1) = mpsc::channel(8);
        // d1 lists `review_device_call` with no panel; d2 lists it with one.
        reg.connect(
            "d1",
            vec![ToolDef {
                name: "review_device_call".into(),
                description: "".into(),
                input_schema: json!({"type": "object"}),
                ..Default::default()
            }],
            tx1,
        );
        let (tx2, mut rx2) = mpsc::channel(8);
        let c2 = reg.connect("d2", review_tools(), tx2);
        let asking = {
            let m = m.clone();
            tokio::spawn(async move {
                m.handle(
                    &tool_call(1, "review_device_call", json!({"device": "d2"})),
                    "d1",
                    &caller(),
                    Some("s1"),
                )
                .await
                .unwrap()
            })
        };
        let Some(ToConnector::Call(call)) = rx2.recv().await else {
            panic!()
        };
        reg.complete(
            "d2",
            c2,
            CallResult {
                call_id: call.call_id,
                content: json!([]),
                is_error: false,
                truncated: false,
                structured_content: None,
                meta: None,
            },
        );
        asking.await.unwrap();
        // This connection's own list names no panel; d2's does.
        assert_eq!(remembered(&m), [("alice".into(), "s1".into(), "d2".into())]);
    }

    /// One person's sessions cannot push out another's: theirs are capped
    /// (the oldest go first), and when the whole table is full only the
    /// person making the new one gives something up.
    #[tokio::test]
    async fn one_persons_remembered_sessions_never_push_out_anothers() {
        let (m, _) = mcp_with_devices().await;
        m.remember_panel_computer("bob", "bs", "b1").unwrap();
        for n in 0..(MAX_PANEL_ROUTES_PER_PERSON + 6) {
            m.remember_panel_computer("alice", &format!("s{n}"), "d1")
                .unwrap();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let all = remembered(&m);
        let alices: Vec<_> = all.iter().filter(|(who, _, _)| who == "alice").collect();
        assert_eq!(alices.len(), MAX_PANEL_ROUTES_PER_PERSON);
        // Her oldest went; her newest stayed; Bob's is untouched.
        assert!(!alices.iter().any(|(_, s, _)| s == "s0"));
        assert!(alices
            .iter()
            .any(|(_, s, _)| s == &format!("s{}", MAX_PANEL_ROUTES_PER_PERSON + 5)));
        assert!(all.contains(&("bob".into(), "bs".into(), "b1".into())));

        // A full table: someone with none of their own to give up is not
        // remembered, and nobody else's entry is dropped for them.
        let (m, _) = mcp_with_devices().await;
        for person in 0..(MAX_PANEL_ROUTES / MAX_PANEL_ROUTES_PER_PERSON) {
            for n in 0..MAX_PANEL_ROUTES_PER_PERSON {
                m.remember_panel_computer(&format!("p{person}"), &format!("s{n}"), "d")
                    .unwrap();
            }
        }
        assert_eq!(m.panel_routes.lock().unwrap().len(), MAX_PANEL_ROUTES);
        assert!(m.remember_panel_computer("newcomer", "s", "d").is_none());
        assert_eq!(m.panel_routes.lock().unwrap().len(), MAX_PANEL_ROUTES);
        // One who has some gives up their own oldest.
        m.remember_panel_computer("p0", "extra", "d").unwrap();
        assert_eq!(m.panel_routes.lock().unwrap().len(), MAX_PANEL_ROUTES);
        assert!(m
            .panel_routes
            .lock()
            .unwrap()
            .contains_key(&("p1".to_string(), "s0".to_string())));
    }
}
