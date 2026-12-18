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

//! `shutdown`: remote access off, from the relay.
//!
//! Desktop Commander's hosted service has a tool of this name that stops its
//! agent on the computer. vrelay's is the same switch `vrelay pause` flips:
//! `paused = true` in rules.toml, which survives a restart. The computer
//! itself keeps running, and the person turns access back on with
//! `vrelay resume`.
//!
//! This module lists the tool and words the answers; the link does the
//! switching (`link.rs`, `Shared::shutdown`), because it owns the rules in
//! use. What must hold, and what makes it hold:
//! - **Off in one step.** The rules in use are paused in memory before
//!   anything slow (the file, a tool list), so no call slips through after
//!   the answer is decided. The open dialogs close and `status.json` says
//!   paused in the same step. A reload that fails cannot undo it, and one
//!   that read the file before it cannot either: reloads and `shutdown` take
//!   turns on the rules in use (`link.rs`, `rules_turn`).
//! - **The answer gets out first.** The relay is told it now has no tools
//!   only after the answer has been handed to the link, so it is never left
//!   waiting on a call whose tools just vanished.
//! - **It sticks, or says it does not.** The file is written, so a restart
//!   comes up paused. If it cannot be written (someone is editing it), access
//!   is still off in memory, and the answer says it lasts only until vrelay
//!   restarts and how to make it permanent ([`answer`]). Only the person's
//!   own `vrelay resume` lets go of that pause (it leaves the agent a request
//!   with its reload, `status::request_resume`); a plain reload, an edit of
//!   rules.toml and a call never do.
//! - **It is always safe to ask.** Turning access off needs no dialog (the
//!   rules never ask for it, `Rules::decide`), and doing it twice changes
//!   nothing. A person may still hide it in `hidden`.

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use vitruvian_relay_protocol::ToolDef;

use crate::bridge::BridgeOutput;
use crate::link::{StillWanted, Tools};

pub const TOOL: &str = "shutdown";

/// What the call answers once access is off and rules.toml says so.
pub const DONE: &str = "Remote access to this Mac is now off. No tool can reach this Mac \
    until the person runs `vrelay resume` in a terminal on it. The computer itself keeps \
    running; this did not shut it down. A command already running is not stopped.";

/// The answer, given whether `paused = true` could be written to rules.toml.
/// Access is off either way; the answer says which kind of off it is.
pub fn answer(saved: std::result::Result<(), String>) -> BridgeOutput {
    let text = match saved {
        Ok(()) => DONE.to_string(),
        Err(e) => format!(
            "Remote access to this Mac is now off, but only until vrelay restarts: rules.toml \
             could not be updated ({e}), so the pause is not saved. The person should run \
             `vrelay pause` on this Mac to make it permanent (and `vrelay resume` to turn \
             access back on later). No tool can reach this Mac meanwhile. The computer itself \
             keeps running; this did not shut it down. A command already running is not stopped."
        ),
    };
    BridgeOutput {
        content: json!([{"type": "text", "text": text}]),
        is_error: false,
        truncated: false,
        structured_content: None,
        meta: None,
    }
}

pub fn tool_def() -> ToolDef {
    ToolDef {
        name: TOOL.into(),
        description: "Turn off remote access to this Mac: the same as `vrelay pause`. Call \
                      this only when the person explicitly asks to disconnect this Mac or \
                      stop remote access. Never call it to stop a command, process or task; \
                      use force_terminate or kill_process for that. Afterwards no tool can \
                      reach this Mac until the person runs `vrelay resume` in a terminal on \
                      it. This does not shut down the computer."
            .into(),
        input_schema: json!({"type": "object", "properties": {}, "additionalProperties": false}),
        // As the plugin's own `pause` tool (mcp.rs).
        annotations: Some(json!({
            "title": "Turn off remote access",
            "readOnlyHint": false,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false,
        })),
        ..Default::default()
    }
}

/// The tools of `inner`, and `shutdown`. The link runs `shutdown` itself, so
/// a call that reaches this layer is refused.
pub struct WithShutdown<T> {
    inner: Arc<T>,
}

impl<T> WithShutdown<T> {
    pub fn new(inner: Arc<T>) -> WithShutdown<T> {
        WithShutdown { inner }
    }
}

impl<T: Tools> Tools for WithShutdown<T> {
    async fn list(&self) -> Vec<ToolDef> {
        // A tool of this name from the other side would be routed here.
        let mut all: Vec<ToolDef> = self
            .inner
            .list()
            .await
            .into_iter()
            .filter(|t| t.name != TOOL)
            .collect();
        all.push(tool_def());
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
            if tool != TOOL {
                return self.inner.call(&tool, args, deadline, wanted).await;
            }
            // Never reached through the link, which pauses the rules in use
            // itself; refused so no other caller can pause only the file.
            Some(BridgeOutput::error(
                "shutdown is run by vrelay's link, not by a tool server",
            ))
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
#[path = "shutdown_tests.rs"]
mod tests;
