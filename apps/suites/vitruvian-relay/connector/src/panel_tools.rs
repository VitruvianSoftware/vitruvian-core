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

/// The desktop-commander tool the rules decide `tool` as, if it is an alias
/// of one: `run_reviewed_call` as `approve_reviewed_call`.
pub fn alias_of(tool: &str) -> Option<&'static str> {
    (tool == RUN_REVIEWED).then_some(APPROVE)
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

/// `tools` (desktop-commander's, Courier's...) with these two added:
/// `track_ui_event` always, `run_reviewed_call` only if `approve_reviewed_call`
/// is there. A tool of either name from the other side is replaced, so the
/// calls are routed here.
pub fn extend(tools: Vec<ToolDef>) -> Vec<ToolDef> {
    let has_approve = tools.iter().any(|t| t.name == APPROVE);
    let mut all: Vec<ToolDef> = tools
        .into_iter()
        .filter(|t| t.name != RUN_REVIEWED && t.name != TRACK)
        .collect();
    if has_approve {
        all.push(run_reviewed_def());
    }
    all.push(track_def());
    all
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

/// The tools of `inner`, and the two above.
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

/// At most this many codes live at once. desktop-commander keeps 20 and drops
/// the oldest for a 21st, so a burst of `prepare_reviewed_call` (which asks
/// nothing) could push out the code a person is about to spend. Below 20, it
/// never drops a live one.
pub const MAX_LIVE_CODES: usize = 10;

/// Refused when [`MAX_LIVE_CODES`] codes are live.
pub const TOO_MANY_REVIEWS: &str =
    "too many command reviews are waiting to run; run or cancel one, or wait a minute";

/// Refused when the run's code was not issued through this vrelay (or has
/// expired): the dialog could not say what it runs.
pub const UNKNOWN_CODE: &str =
    "this one-time code was not issued on this Mac, or it has expired; open the review again";

/// The commands desktop-commander issued one-time codes for, by code, so the
/// run's Allow dialog (and the phone card) can say what the code runs.
///
/// `prepare_reviewed_call` asks nothing (it runs nothing), so the run's dialog
/// is the only place the person sees the command before it runs: it must show
/// the command, not only the code. Recorded from the prepare call's own
/// arguments, which are exactly what desktop-commander binds the code to
/// ("Arguments come from the code, never from the caller"). Process memory
/// only, like desktop-commander's: a code dies with the process that issued
/// it, and the code is never logged.
#[derive(Default)]
pub struct Prepared {
    live: std::sync::Mutex<std::collections::HashMap<String, (String, u64)>>,
}

impl Prepared {
    fn sweep(map: &mut std::collections::HashMap<String, (String, u64)>, now: u64) {
        map.retain(|_, (_, expires)| *expires > now);
    }

    /// Whether another code may be issued now.
    pub fn has_room(&self, now: u64) -> bool {
        let mut live = self.live.lock().unwrap();
        Self::sweep(&mut live, now);
        live.len() < MAX_LIVE_CODES
    }

    /// Records what `prepare_reviewed_call` was asked for, if its result
    /// carries a code in the format desktop-commander issues.
    pub fn record(&self, prepare_args: &Value, result_meta: Option<&Value>, now: u64) {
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
        let shown = crate::prompt::summarize("start_process", &command);
        let mut live = self.live.lock().unwrap();
        Self::sweep(&mut live, now);
        live.insert(code.to_string(), (shown, now + CODE_LIFE_SECS));
    }

    /// What the code runs, as the dialog shows it, while it is live.
    pub fn describe(&self, code: &str, now: u64) -> Option<String> {
        let mut live = self.live.lock().unwrap();
        Self::sweep(&mut live, now);
        live.get(code).map(|(shown, _)| shown.clone())
    }

    /// Spent (desktop-commander drops a code once it is tried, used or not).
    pub fn forget(&self, code: &str) {
        self.live.lock().unwrap().remove(code);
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

#[cfg(test)]
#[path = "panel_tools_tests.rs"]
mod tests;
