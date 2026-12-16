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

//! `shutdown`: remote access off, from the relay.
//!
//! Desktop Commander's hosted service has a tool of this name that stops its
//! agent on the computer. vrelay's is the same switch `vrelay pause` flips:
//! `paused = true` in rules.toml, which survives a restart. The computer
//! itself keeps running, and the person turns access back on with
//! `vrelay resume`.
//!
//! What must hold, and what makes it hold:
//! - **The answer gets out first.** [`WithShutdown`] only writes the file and
//!   answers. The running vrelay applies it afterwards, once it has handed
//!   the answer to the link (`link.rs`, after `run_tool` delivers a result),
//!   so the relay is never left waiting on a call whose tools just vanished.
//! - **It sticks.** The file is written before the answer, so a restart
//!   between the two still comes up paused.
//! - **It is always safe to ask.** Turning access off needs no dialog (the
//!   rules never ask for it, `Rules::decide`), and doing it twice changes
//!   nothing. A person may still hide it in `hidden`.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use vitruvian_relay_protocol::ToolDef;

use crate::bridge::BridgeOutput;
use crate::link::{StillWanted, Tools};

pub const TOOL: &str = "shutdown";

/// What the call answers once access is off.
pub const DONE: &str = "Remote access to this Mac is now off. No tool can reach this Mac \
    until the person runs `vrelay resume` in a terminal on it. The computer itself keeps \
    running; this did not shut it down. A command already running is not stopped.";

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

/// The tools of `inner`, and `shutdown`.
pub struct WithShutdown<T> {
    inner: Arc<T>,
    /// Where rules.toml lives.
    dir: PathBuf,
}

impl<T> WithShutdown<T> {
    pub fn new(inner: Arc<T>, dir: PathBuf) -> WithShutdown<T> {
        WithShutdown { inner, dir }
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
            if !wanted() {
                return None;
            }
            let dir = self.dir.clone();
            // A file write: off the async threads. Writing `paused = true`
            // again over a paused file changes nothing.
            let ran = tokio::task::spawn_blocking(move || crate::rules::set_paused(&dir, true))
                .await
                .unwrap_or_else(|e| Err(format!("the task failed: {e}")));
            Some(match ran {
                Ok(()) => BridgeOutput {
                    content: json!([{"type": "text", "text": DONE}]),
                    is_error: false,
                    truncated: false,
                },
                Err(e) => BridgeOutput::error(format!(
                    "Remote access is still on: could not write rules.toml ({e}). \
                     The person can run `vrelay pause` on this Mac."
                )),
            })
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
