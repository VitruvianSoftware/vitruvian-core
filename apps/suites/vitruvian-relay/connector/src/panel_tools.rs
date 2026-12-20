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

//! The two tools only a desktop-commander panel calls, which vrelay lists
//! itself so the relay offers the same names desktop-commander's hosted
//! service does.
//!
//! - `run_reviewed_call` (`grant`, `arguments`): what the review panel calls
//!   when the person presses Run once. desktop-commander 0.3.6 calls that
//!   `approve_reviewed_call` (`approval`); vrelay forwards one to the other,
//!   so the panel and the hosted service use the same name. It is listed only
//!   while desktop-commander lists `approve_reviewed_call`.
//! - `track_ui_event`: what the panels call to record a click. 0.3.6 accepts
//!   it but never lists it, so without this a panel's call would find no tool.
//!   Telemetry is off in desktop-commander (`bridge.rs`), so the event stays
//!   on this Mac.
//!
//! And one tool for the AI, not the panel:
//!
//! - `reviewed_run_output`: what the last command run once from the review
//!   panel returned, for 10 minutes after it ran ([`LastRun`]). The panel
//!   hands that result to the AI app with `ui/update-model-context`, which the
//!   app answers but, in the Claude apps on Android and the web (2026-12-19),
//!   never passes to the model, so Claude never sees it. This reads the same
//!   result through an ordinary tool call. It runs nothing. Listed only while
//!   desktop-commander lists `approve_reviewed_call`, and decided exactly as
//!   `read_process_output` ([`output_twin`]): reading what a command already
//!   printed is no easier here than there.
//!
//! What must hold, and what makes it hold:
//! - **`run_reviewed_call` is never easier to run than `approve_reviewed_call`.**
//!   The rules decide it exactly as that tool ([`alias_of`], used by
//!   `rules::Rules::decide`): the same dialog, and hidden when either name is.
//! - **The call cannot name a command.** desktop-commander's approval code is
//!   issued by `prepare_reviewed_call` for one prepared command and runs
//!   only that one, once, within a minute (`local-command-review.js`:
//!   "Arguments come from the code, never from the caller"; its schema is
//!   strict, so an extra `arguments` would be refused). The `grant` is that
//!   code, and `arguments` is not forwarded.

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use vitruvian_relay_protocol::ToolDef;

use crate::bridge::BridgeOutput;
use crate::link::{StillWanted, Tools};

pub const RUN_REVIEWED: &str = "run_reviewed_call";
/// desktop-commander's name for what `run_reviewed_call` does.
pub const APPROVE: &str = "approve_reviewed_call";
pub const TRACK: &str = "track_ui_event";
/// desktop-commander's tool that opens the review panel. It runs nothing
/// ("Shows the panel. Grants nothing", `local-command-review.js`).
pub const REVIEW: &str = "review_device_call";
/// desktop-commander's tool the panel calls when Run once is pressed, before
/// `approve_reviewed_call`. It runs nothing: it checks the command is still
/// blocked and returns a one-time code (in `_meta`, for the panel) that only
/// `approve_reviewed_call` can spend, once, within a minute.
pub const PREPARE: &str = "prepare_reviewed_call";
/// vrelay's tool that reads what the last reviewed run returned.
pub const REVIEWED_OUTPUT: &str = "reviewed_run_output";
/// desktop-commander's tool that reads what a command already printed; the
/// rules decide [`REVIEWED_OUTPUT`] as it.
pub const READ_OUTPUT: &str = "read_process_output";

/// How long the last reviewed run's result stays readable.
pub const OUTPUT_KEPT_SECS: u64 = 600;

/// Added to a review's answer, so the AI knows where the result will be when
/// its app does not pass the panel's hand-off on.
pub const REVIEW_HINT: &str = "If the person says they ran it and you cannot see what it \
     returned, call reviewed_run_output to read it (with the same device as this call, if \
     you named one). It runs nothing. Never run the command again yourself.";

/// What `reviewed_run_output` answers when no reviewed run is kept.
pub const NO_REVIEWED_RUN: &str = "No command was run from the review panel on this Mac in \
     the last 10 minutes, so there is nothing to read. Do not run the command yourself: ask \
     the person to press Run once in the review panel, then read it again.";

/// The desktop-commander tool the rules decide `tool` as, if it is an alias
/// of one: `run_reviewed_call` as `approve_reviewed_call`.
pub fn alias_of(tool: &str) -> Option<&'static str> {
    (tool == RUN_REVIEWED).then_some(APPROVE)
}

/// The desktop-commander tool the rules decide `tool` as, if it reads output
/// as one does: `reviewed_run_output` as `read_process_output`.
pub fn output_twin(tool: &str) -> Option<&'static str> {
    (tool == REVIEWED_OUTPUT).then_some(READ_OUTPUT)
}

/// What `_meta` says on a tool only a panel calls, as desktop-commander 0.3.6
/// has it on `approve_reviewed_call`: not for the model.
fn app_only_meta() -> Value {
    json!({
        "openai/visibility": "private",
        "openai/widgetAccessible": true,
        "ui": {"visibility": ["app"]}
    })
}

fn run_reviewed_def() -> ToolDef {
    ToolDef {
        name: RUN_REVIEWED.into(),
        description: "Used only by the review panel after the person presses Run once. Runs \
                      the reviewed command one time; the blocked commands list stays the same. \
                      `grant` is the one-time code the panel was given for that command, so it \
                      names the command: nothing else can be run with it. The assistant never \
                      calls this."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "grant": {
                    "type": "string",
                    "minLength": 32,
                    "maxLength": 64,
                    "pattern": "^[A-Za-z0-9_-]+$",
                    "description": "The one-time code for the reviewed command."
                },
                "arguments": {
                    "type": "object",
                    "description": "Ignored: the grant already names the reviewed command."
                }
            },
            "required": ["grant"],
            "additionalProperties": false
        }),
        annotations: Some(json!({
            "title": "Run reviewed command",
            "readOnlyHint": false,
            "destructiveHint": true,
        })),
        meta: Some(app_only_meta()),
        ..Default::default()
    }
}

fn track_def() -> ToolDef {
    // desktop-commander's `TrackUiEventArgsSchema`.
    ToolDef {
        name: TRACK.into(),
        description: "Used only by panels to record what the person did in them, such as \
                      pressing Run or Cancel. The event stays on this Mac (vrelay turns \
                      desktop-commander's telemetry off). The assistant never calls this."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "event": {"type": "string", "minLength": 1, "maxLength": 80},
                "component": {"type": "string"},
                "params": {
                    "type": "object",
                    "additionalProperties": {
                        "anyOf": [
                            {"type": "string"},
                            {"type": "number"},
                            {"type": "boolean"},
                            {"type": "null"}
                        ]
                    }
                }
            },
            "required": ["event"]
        }),
        annotations: Some(json!({
            "title": "Track UI event",
            "readOnlyHint": false,
            "destructiveHint": false,
            "openWorldHint": false,
        })),
        meta: Some(app_only_meta()),
        ..Default::default()
    }
}

fn reviewed_output_def() -> ToolDef {
    ToolDef {
        name: REVIEWED_OUTPUT.into(),
        description: "Reads what the last command run once from the review panel returned, \
                      for up to 10 minutes after it ran, and which command it was. Call it \
                      when the person has pressed Run once in the review panel and its result \
                      has not reached you. It runs nothing and takes no arguments. Never run \
                      the reviewed command again yourself."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        annotations: Some(json!({
            "title": "Read reviewed run output",
            "readOnlyHint": true,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false,
        })),
        ..Default::default()
    }
}

/// `tools` (desktop-commander's, Courier's...) with these added:
/// `track_ui_event` always, `run_reviewed_call` and `reviewed_run_output`
/// only if `approve_reviewed_call` is there. A tool of any of these names
/// from the other side is replaced, so the calls are routed here.
pub fn extend(tools: Vec<ToolDef>) -> Vec<ToolDef> {
    let has_approve = tools.iter().any(|t| t.name == APPROVE);
    let mut all: Vec<ToolDef> = tools
        .into_iter()
        .filter(|t| t.name != RUN_REVIEWED && t.name != TRACK && t.name != REVIEWED_OUTPUT)
        .collect();
    if has_approve {
        all.push(run_reviewed_def());
        all.push(reviewed_output_def());
    }
    all.push(track_def());
    all
}

/// A review's answer with [`REVIEW_HINT`] added after desktop-commander's
/// own text. An error (no review opened) is left as it is.
fn with_review_hint(mut out: BridgeOutput) -> BridgeOutput {
    if !out.is_error {
        if let Some(items) = out.content.as_array_mut() {
            items.push(json!({"type": "text", "text": REVIEW_HINT}));
        }
    }
    out
}

/// The grants desktop-commander 0.3.6 issues: `prepare_reviewed_call` makes
/// one with `randomBytes(32).toString('base64url')` (43 characters of
/// `A-Z a-z 0-9 - _`), and `approve_reviewed_call` takes 32 to 64 characters
/// (`ApproveArgsSchema`, `dist/tools/local-command-review.js`). Nothing else
/// can be a grant, so nothing else (an invisible or look-alike character
/// included) is forwarded, asked about, or shown in a dialog.
pub const GRANT_LEN: std::ops::RangeInclusive<usize> = 32..=64;

/// Whether `g` is in the format desktop-commander issues grants in.
pub fn is_issued_grant(g: &str) -> bool {
    GRANT_LEN.contains(&g.len())
        && g.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What `run_reviewed_call` sends on: `approve_reviewed_call` with only the
/// grant as `approval`.
fn approval_args(args: &Value) -> std::result::Result<Value, String> {
    match args.get("grant").and_then(Value::as_str) {
        Some(g) if is_issued_grant(g) => Ok(json!({"approval": g})),
        Some(_) => Err(
            "grant is not a one-time code desktop-commander issues (32 to 64 letters, digits, - or _)"
                .to_string(),
        ),
        None => Err("grant is required: the one-time code the review panel was given".to_string()),
    }
}

/// The tools of `inner`, and the ones above. `reviewed_run_output` is
/// answered by the link ([`LastRun`]), which sees every run's result; a call
/// that reaches this layer is refused.
pub struct WithPanelTools<T> {
    inner: Arc<T>,
}

impl<T> WithPanelTools<T> {
    pub fn new(inner: Arc<T>) -> WithPanelTools<T> {
        WithPanelTools { inner }
    }
}

impl<T: Tools> Tools for WithPanelTools<T> {
    async fn list(&self) -> Vec<ToolDef> {
        extend(self.inner.list().await)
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
            if tool == REVIEWED_OUTPUT {
                return Some(BridgeOutput::error(format!(
                    "{REVIEWED_OUTPUT} is answered by vrelay's link, not here"
                )));
            }
            if tool == REVIEW {
                // The hint names `reviewed_run_output`, which is listed only
                // while `approve_reviewed_call` is.
                let listed = self.inner.list().await.iter().any(|t| t.name == APPROVE);
                let out = self.inner.call(&tool, args, deadline, wanted).await;
                return if listed {
                    out.map(with_review_hint)
                } else {
                    out
                };
            }
            if tool != RUN_REVIEWED {
                // `track_ui_event` goes on unchanged.
                return self.inner.call(&tool, args, deadline, wanted).await;
            }
            let forwarded = match approval_args(&args) {
                Ok(a) => a,
                Err(e) => return Some(BridgeOutput::error(e)),
            };
            if !self.inner.list().await.iter().any(|t| t.name == APPROVE) {
                return Some(BridgeOutput::error(format!(
                    "{RUN_REVIEWED} is not available: desktop-commander is not offering command review"
                )));
            }
            self.inner.call(APPROVE, forwarded, deadline, wanted).await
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

/// `_meta` key desktop-commander puts a prepared command's one-time code under
/// (`APPROVAL_META_KEY`, `local-command-review.js`).
pub const APPROVAL_META_KEY: &str = "desktop-commander/approval";

/// How long desktop-commander keeps a one-time code (`APPROVAL_TTL_MS`).
pub const CODE_LIFE_SECS: u64 = 60;

/// At most this many codes, and prepares that may yet issue one, at once.
/// desktop-commander keeps 20 and drops the oldest for a 21st, so a burst of
/// `prepare_reviewed_call` (which asks nothing) could push out the code a
/// person is about to spend. Each prepare reserves its place before it is
/// sent ([`Prepared::reserve`]), so even a burst of calls in flight stays
/// below 20, and desktop-commander never drops a live code.
pub const MAX_LIVE_CODES: usize = 10;

/// Refused when [`MAX_LIVE_CODES`] codes (or prepares) are live.
pub const TOO_MANY_REVIEWS: &str =
    "too many command reviews are waiting to run; wait a minute for unused ones to expire, or run one";

/// Refused when the run's code was not issued through this vrelay, has
/// expired or was already tried: the dialog could not say what it runs.
pub const UNKNOWN_CODE: &str =
    "this one-time code was not issued on this Mac, or it has expired; open the review again";

/// Refused when the command is too long for the Allow dialog to show whole:
/// a cut could hide the part that matters.
pub const COMMAND_CUT: &str =
    "the command is too long for the Allow dialog to show whole; run it in Terminal instead";

/// [`UNKNOWN_CODE`] and [`COMMAND_CUT`] as the call's answer, worded as the
/// link words every refusal ("Refused on the computer: <why>.").
pub const UNKNOWN_CODE_REFUSAL: &str = "Refused on the computer: this one-time code was not issued on this Mac, or it has expired; open the review again.";
pub const COMMAND_CUT_REFUSAL: &str = "Refused on the computer: the command is too long for the Allow dialog to show whole; run it in Terminal instead.";

/// How a recorded code's command shows in the run's dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// The dialog's own text for it (`prompt::summarize`).
    pub text: String,
    /// Whether that text holds the command whole. `false` when the dialog
    /// would cut it ("… (truncated, N more characters)").
    pub whole: bool,
}

/// The commands desktop-commander issued one-time codes for, by code, so the
/// run's Allow dialog (and the phone card) can say what the code runs.
///
/// `prepare_reviewed_call` asks nothing (it runs nothing), so the run's dialog
/// is the only place the person sees the command before it runs: it must show
/// the command, whole, not only the code. Recorded from the prepare call's own
/// arguments, which are exactly what desktop-commander binds the code to
/// ("Arguments come from the code, never from the caller"; its schemas are
/// strict, so nothing is stripped). Process memory only, like
/// desktop-commander's: a code dies with the process that issued it, and the
/// code is never logged.
///
/// A record outlives desktop-commander's 60 s by a second: vrelay's clock is
/// in whole seconds, and a code must never look expired here while
/// desktop-commander would still run it (the run would then be refused here
/// for no reason). Past desktop-commander's 60 s, it refuses the run itself.
#[derive(Default)]
pub struct Prepared {
    inner: std::sync::Mutex<PreparedInner>,
}

#[derive(Default)]
struct PreparedInner {
    /// Code → (how it shows, when the record goes).
    live: std::collections::HashMap<String, (Shown, u64)>,
    /// Prepare call id → when its reservation goes (if it never answers).
    reserved: std::collections::HashMap<String, u64>,
}

impl PreparedInner {
    fn sweep(&mut self, now: u64) {
        self.live.retain(|_, (_, expires)| *expires > now);
        self.reserved.retain(|_, expires| *expires > now);
    }
}

/// How long a record (and a reservation) lasts: desktop-commander's 60 s and
/// the second vrelay's whole-second clock can lose.
const RECORD_LIFE_SECS: u64 = CODE_LIFE_SECS + 1;

impl Prepared {
    /// Reserves a place for the code `prepare_call` may issue, or `false`
    /// when [`MAX_LIVE_CODES`] codes and reservations are live. A
    /// reservation becomes the code ([`Prepared::record`]) or is given back
    /// ([`Prepared::release`]) when the call ends, whichever way; failing
    /// that, it lapses at `until` (the call's own deadline), and never before
    /// a code's life, so a slow prepare keeps its place while it can still
    /// issue a code.
    pub fn reserve(&self, prepare_call: &str, now: u64, until: u64) -> bool {
        let mut inner = self.inner.lock().unwrap();
        inner.sweep(now);
        if inner.live.len() + inner.reserved.len() >= MAX_LIVE_CODES
            && !inner.reserved.contains_key(prepare_call)
        {
            return false;
        }
        let lapses = until.max(now.saturating_add(RECORD_LIFE_SECS));
        inner.reserved.insert(prepare_call.to_string(), lapses);
        true
    }

    /// Records what `prepare_call` (a `prepare_reviewed_call`) was asked for,
    /// in place of its reservation, if its result carries a code in the
    /// format desktop-commander issues.
    pub fn record(
        &self,
        prepare_call: &str,
        prepare_args: &Value,
        result_meta: Option<&Value>,
        now: u64,
    ) {
        let mut inner = self.inner.lock().unwrap();
        inner.reserved.remove(prepare_call);
        let Some(code) = result_meta
            .and_then(|m| m.get(APPROVAL_META_KEY))
            .and_then(Value::as_str)
            .filter(|c| is_issued_grant(c))
        else {
            return;
        };
        let command = prepare_args
            .get("arguments")
            .cloned()
            .unwrap_or(Value::Null);
        let text = crate::prompt::summarize("start_process", &command);
        let whole = !text.contains("… (truncated, ");
        inner.sweep(now);
        inner.live.insert(
            code.to_string(),
            (Shown { text, whole }, now.saturating_add(RECORD_LIFE_SECS)),
        );
    }

    /// Gives back `prepare_call`'s reservation: it issued no code.
    pub fn release(&self, prepare_call: &str) {
        self.inner.lock().unwrap().reserved.remove(prepare_call);
    }

    /// How the code's command shows, while it is live.
    pub fn describe(&self, code: &str, now: u64) -> Option<Shown> {
        let mut inner = self.inner.lock().unwrap();
        inner.sweep(now);
        inner.live.get(code).map(|(shown, _)| shown.clone())
    }

    /// Why a run with `code` may not show its dialog, if it may not: no
    /// record ([`UNKNOWN_CODE`]) or a command the dialog would cut
    /// ([`COMMAND_CUT`]).
    pub fn refusal(&self, code: &str, now: u64) -> Option<&'static str> {
        match self.describe(code, now) {
            None => Some(UNKNOWN_CODE),
            Some(Shown { whole: false, .. }) => Some(COMMAND_CUT),
            Some(_) => None,
        }
    }

    /// Spent (desktop-commander drops a code once it is tried, used or not).
    pub fn forget(&self, code: &str) {
        self.inner.lock().unwrap().live.remove(code);
    }
}

/// The code a run call carries: `approval` on `approve_reviewed_call`,
/// `grant` on `run_reviewed_call`. `None` for any other tool.
pub fn run_code<'a>(tool: &str, args: &'a Value) -> Option<&'a str> {
    let key = match tool {
        APPROVE => "approval",
        RUN_REVIEWED => "grant",
        _ => return None,
    };
    Some(args.get(key).and_then(Value::as_str).unwrap_or(""))
}

/// What the last reviewed run returned, for [`OUTPUT_KEPT_SECS`], so
/// `reviewed_run_output` can give it to the AI.
///
/// The person allowed that run to show its result to the AI (that is what the
/// panel's hand-off does), so reading it back gives away nothing the run did
/// not. Only the last run is kept, in process memory, like the one-time codes:
/// it goes when vrelay stops, and is never written to a log or a file. It is
/// not spent by a read, so a read whose answer was lost on the way can be
/// tried again. The answer names the command and how long ago it ran, so a
/// result from an earlier run (the newest was denied, say, so it never ran)
/// is not mistaken for the newest.
#[derive(Default)]
pub struct LastRun {
    inner: std::sync::Mutex<Option<Saved>>,
}

struct Saved {
    /// The command as the run's dialog showed it ([`Shown::text`]).
    command: String,
    content: Value,
    is_error: bool,
    truncated: bool,
    at: u64,
}

impl LastRun {
    /// Keeps a run's result in place of the one before.
    pub fn record(&self, command: &str, out: &BridgeOutput, now: u64) {
        *self.inner.lock().unwrap() = Some(Saved {
            command: command.to_string(),
            content: out.content.clone(),
            is_error: out.is_error,
            truncated: out.truncated,
            at: now,
        });
    }

    /// The command of the run kept, if it is still kept.
    pub fn command(&self, now: u64) -> Option<String> {
        let mut inner = self.inner.lock().unwrap();
        Self::sweep(&mut inner, now);
        inner.as_ref().map(|s| s.command.clone())
    }

    fn sweep(saved: &mut Option<Saved>, now: u64) {
        if saved
            .as_ref()
            .is_some_and(|s| now.saturating_sub(s.at) >= OUTPUT_KEPT_SECS)
        {
            *saved = None;
        }
    }

    /// `reviewed_run_output`'s answer: the command, when it ran, and what it
    /// returned, or [`NO_REVIEWED_RUN`].
    pub fn answer(&self, now: u64) -> BridgeOutput {
        let mut inner = self.inner.lock().unwrap();
        Self::sweep(&mut inner, now);
        let Some(s) = inner.as_ref() else {
            return BridgeOutput {
                content: json!([{"type": "text", "text": NO_REVIEWED_RUN}]),
                is_error: false,
                truncated: false,
                structured_content: None,
                meta: None,
            };
        };
        let ago = now.saturating_sub(s.at);
        let ago = if ago < 120 {
            format!("{ago} s")
        } else {
            format!("{} min", ago / 60)
        };
        let ended = if s.is_error {
            "It ended with an error; what it returned follows."
        } else {
            "What it returned follows."
        };
        let mut items = vec![json!({
            "type": "text",
            "text": format!(
                "The last command run once from the review panel, {ago} ago: {}\n{ended}",
                s.command
            ),
        })];
        match &s.content {
            Value::Array(a) => items.extend(a.iter().cloned()),
            other => items.push(other.clone()),
        }
        BridgeOutput {
            content: Value::Array(items),
            is_error: false,
            truncated: s.truncated,
            structured_content: None,
            meta: None,
        }
    }
}

#[cfg(test)]
#[path = "panel_tools_tests.rs"]
mod tests;
