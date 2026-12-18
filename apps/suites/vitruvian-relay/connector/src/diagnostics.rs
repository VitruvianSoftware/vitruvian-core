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
//!
//! Three tools, beside desktop-commander's and Courier's ([`WithDiagnostics`]),
//! so an agent can see why this Mac's relay link misbehaves without asking
//! the person to paste anything:
//!
//! - `vrelay_status`: what `vrelay status` prints (sign-in, device, link,
//!   rules, permissions), read from `status.json` in this process.
//! - `vrelay_version`: this vrelay's version.
//! - `vrelay_log_tail`: the end of `vrelay.log`, capped in lines and bytes.
//!
//! What must never happen, and what stops it:
//! - **A remote call changes vrelay.** The tools only read: no install,
//!   update, reload, restart, rules edit, sign-in change or Courier
//!   connect/disconnect, and no new process. The names are a fixed list
//!   ([`TOOLS`]); any other `vrelay_` name is neither listed nor callable,
//!   whatever the rules file says. Adding one is a reviewed, released change.
//! - **A secret leaves this Mac.** Everything a tool returns goes through
//!   [`crate::redact`]: every secret vrelay has saved is replaced wherever it
//!   appears, and so is anything shaped like one.
//! - **A big log fills the link.** The tail reads at most [`MAX_BYTES`] from
//!   the end of the file and returns at most [`MAX_LINES`] lines.
//!
//! Approval is unchanged: the rules decide each call as for any other tool
//! (a tool not in `no_prompt` asks first, unless prompts are off).

use std::future::Future;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use vitruvian_relay_protocol::ToolDef;

use crate::bridge::BridgeOutput;
use crate::link::{StillWanted, Tools};
use crate::redact::{key_forms, redact};
use crate::secrets::{SecretStore, COURIER_TOKEN, DEVICE_KEY, TOKENS};
use crate::state::{parse_tokens, AGENT_LOG};

/// The prefix on every one of vrelay's own tools.
pub const PREFIX: &str = "vrelay_";
pub const STATUS: &str = "vrelay_status";
pub const VERSION: &str = "vrelay_version";
pub const LOG_TAIL: &str = "vrelay_log_tail";
/// Every tool this module offers. Nothing else with [`PREFIX`] is listed or
/// run.
pub const TOOLS: &[&str] = &[STATUS, VERSION, LOG_TAIL];

/// Lines `vrelay_log_tail` returns when not told.
pub const DEFAULT_LINES: u64 = 200;
/// The most lines it returns.
pub const MAX_LINES: u64 = 2000;
/// The most bytes it reads from the end of the log, and returns. Far under
/// a frame (4 MiB).
pub const MAX_BYTES: u64 = 256 * 1024;

/// Whether `name` is one of vrelay's own tools.
pub fn is_allowed(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// The tool definitions the relay sees.
pub fn tool_defs() -> Vec<ToolDef> {
    let none = json!({"type": "object", "properties": {}, "additionalProperties": false});
    vec![
        ToolDef {
            name: STATUS.into(),
            description: "vrelay on this Mac (read only): what `vrelay status` shows: \
                          sign-in, device, link state, rules and permissions. \
                          Secrets are redacted."
                .into(),
            input_schema: none.clone(),
            ..Default::default()
        },
        ToolDef {
            name: VERSION.into(),
            description: "vrelay on this Mac (read only): the installed vrelay's version.".into(),
            input_schema: none,
            ..Default::default()
        },
        ToolDef {
            name: LOG_TAIL.into(),
            description: format!(
                "vrelay on this Mac (read only): the last lines of vrelay's own log \
                 (vrelay.log), at most {MAX_LINES} lines and {} KiB. Secrets are redacted.",
                MAX_BYTES / 1024
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "lines": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LINES,
                        "description": format!("How many lines (default {DEFAULT_LINES}).")
                    }
                },
                "additionalProperties": false
            }),
            ..Default::default()
        },
    ]
}

/// What the tools read: vrelay's state and log folders, its secret store
/// (only to know what to redact), and the clock.
pub struct Diagnostics {
    pub dir: PathBuf,
    pub log_dir: PathBuf,
    pub store: Arc<dyn SecretStore>,
    pub clock: Arc<dyn Fn() -> u64 + Send + Sync>,
}

impl Diagnostics {
    /// Runs one of [`TOOLS`]; anything else is refused. Reads files only.
    pub fn run(&self, name: &str, args: &Value) -> BridgeOutput {
        let text = match name {
            STATUS => Ok(crate::status::render_for(
                &self.dir,
                (self.clock)(),
                &crate::status::sign_in_state(&*self.store),
            )),
            VERSION => Ok(format!(
                "{}\nplatform: {}-{}\n",
                crate::version::banner(),
                std::env::consts::OS,
                std::env::consts::ARCH
            )),
            LOG_TAIL => lines_arg(args).map(|n| tail(&self.log_dir.join(AGENT_LOG), n)),
            _ => return refused(name),
        };
        match text {
            Ok(t) => BridgeOutput {
                content: json!([{"type": "text", "text": cap(redact(&t, &self.saved_secrets()))}]),
                is_error: false,
                truncated: false,
                structured_content: None,
                meta: None,
            },
            Err(e) => BridgeOutput::error(e),
        }
    }

    /// Every secret vrelay keeps, in the forms it could be printed in. One
    /// that cannot be read is skipped: the patterns still apply.
    pub fn saved_secrets(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(Some(b)) = self.store.get(TOKENS) {
            if let Ok(t) = parse_tokens(&b) {
                out.push(t.access_token);
                out.extend(t.refresh_token);
            }
        }
        if let Ok(Some(b)) = self.store.get(COURIER_TOKEN) {
            if let Ok(s) = String::from_utf8(b) {
                out.push(s.trim().to_string());
            }
        }
        if let Ok(Some(b)) = self.store.get(DEVICE_KEY) {
            out.extend(key_forms(&b));
        }
        out
    }
}

/// The most a tool returns, after redaction (which can lengthen a text
/// full of short secrets). Well under a frame.
pub const MAX_RETURN_BYTES: usize = 1024 * 1024;

/// `text`, keeping its end if it is over [`MAX_RETURN_BYTES`].
fn cap(text: String) -> String {
    if text.len() <= MAX_RETURN_BYTES {
        return text;
    }
    let mut from = text.len() - MAX_RETURN_BYTES;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    format!(
        "[cut to its last {MAX_RETURN_BYTES} bytes]\n{}",
        &text[from..]
    )
}

fn refused(name: &str) -> BridgeOutput {
    BridgeOutput::error(format!(
        "{name} is not available through the relay: vrelay's own tools are read only ({})",
        TOOLS.join(", ")
    ))
}

/// The `lines` argument: [`DEFAULT_LINES`] if absent, 1 to [`MAX_LINES`].
fn lines_arg(args: &Value) -> std::result::Result<u64, String> {
    match args.get("lines") {
        None | Some(Value::Null) => Ok(DEFAULT_LINES),
        Some(v) => match v.as_u64() {
            Some(n) if (1..=MAX_LINES).contains(&n) => Ok(n),
            _ => Err(format!(
                "lines must be a whole number from 1 to {MAX_LINES}"
            )),
        },
    }
}

/// The last `lines` lines of `path`, from at most its last [`MAX_BYTES`].
pub fn tail(path: &Path, lines: u64) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return format!("{name} does not exist yet (vrelay has not run as a login item).\n")
        }
        Err(e) => return format!("cannot read {name}: {e}\n"),
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(MAX_BYTES);
    let mut buf = Vec::new();
    if let Err(e) = f
        .seek(SeekFrom::Start(start))
        .and_then(|_| f.take(MAX_BYTES).read_to_end(&mut buf))
    {
        return format!("cannot read {name}: {e}\n");
    }
    let text = String::from_utf8_lossy(&buf);
    let mut all: Vec<&str> = text.lines().collect();
    // Started mid-file: the first line is a piece of one.
    if start > 0 && !all.is_empty() {
        all.remove(0);
    }
    let from = all.len().saturating_sub(lines as usize);
    let shown = &all[from..];
    let mut out = format!(
        "Last {} line(s) of {name} ({} bytes in all), secrets redacted:\n",
        shown.len(),
        len
    );
    for l in shown {
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// The tools of `inner` and vrelay's own, as one list.
pub struct WithDiagnostics<T> {
    inner: Arc<T>,
    diag: Arc<Diagnostics>,
}

impl<T> WithDiagnostics<T> {
    pub fn new(inner: Arc<T>, diag: Arc<Diagnostics>) -> WithDiagnostics<T> {
        WithDiagnostics { inner, diag }
    }
}

impl<T: Tools> Tools for WithDiagnostics<T> {
    async fn list(&self) -> Vec<ToolDef> {
        // A tool from the other side that happens to start with the prefix
        // would be routed here: it is left out instead.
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
            if !is_allowed(&tool) {
                return Some(refused(&tool));
            }
            if !wanted() {
                return None;
            }
            let diag = self.diag.clone();
            // File and Keychain reads: off the async threads.
            let ran = tokio::task::spawn_blocking(move || diag.run(&tool, &args)).await;
            Some(ran.unwrap_or_else(|e| BridgeOutput::error(format!("vrelay's tool failed: {e}"))))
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
#[path = "diagnostics_tests.rs"]
mod tests;
