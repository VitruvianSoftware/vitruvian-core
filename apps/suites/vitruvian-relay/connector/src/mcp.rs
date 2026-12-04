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

//! `vrelay mcp`: a stdio MCP server that lets an agent on this Mac check on
//! and control the connector. It is not the relay's MCP endpoint (that is
//! `vrelay run`'s link, which Claude reaches over the internet): it runs for
//! as long as the agent that started it, and answers only that agent.
//!
//! It never signs in or out, and never edits the rules: those stay with the
//! person, at a terminal. The one switch it flips is `paused` (what `vrelay
//! pause` and `resume` set). There are exactly the tools in [`tools`]; a call
//! to any other name is refused, and `mcp_tests` holds both facts.
//!
//! The protocol is the stdio transport: one JSON-RPC message per line on
//! stdin, one per line on stdout. Nothing else may be written to stdout, so
//! anything vrelay has to say goes to stderr.

use std::io::{BufRead, Write};

use serde_json::{json, Value};

use crate::config::Config;
use crate::state::now_unix;
use crate::update::{self, Host, SystemHost};
use crate::{control, status, Result};

/// The server's name, and the plugin's.
pub const SERVER_NAME: &str = "vitruvian-relay";

/// What the agent is told about the tools.
pub const INSTRUCTIONS: &str = "Checks on and controls the vrelay connector on this Mac, \
which lets Claude use this Mac from elsewhere.
Start with status. If it says signed out, or the link is not connected, walk the person through the vrelay-setup skill: they sign in themselves with `vrelay login` in a terminal.
pause stops all remote access at once and is safe whenever the person asks, or something looks wrong. resume turns remote access back on: call it only when the person asked for exactly that in this conversation, never as a side effect of another request.
These tools cannot sign in or out and cannot edit the rules (rules.toml); do not try to do either another way. The person does that at a terminal.
recent_calls does not show arguments (paths, commands, contents); they stay in the person's own log.";

/// The protocol versions this server speaks, newest first. A client that asks
/// for one of them gets it; any other client gets the first.
const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// The longest line read from the client: a longer one is refused.
const MAX_LINE: usize = 1 << 20;

/// What the tools do. [`System`] is the real thing; tests use their own.
pub trait Backend {
    /// What `vrelay status` prints.
    fn status(&self) -> String;
    /// Sets `paused` and reloads, as `vrelay pause` / `vrelay resume`.
    fn set_paused(&self, paused: bool) -> Result<String>;
    /// `vrelay reload`.
    fn reload_rules(&self) -> Result<String>;
    /// `vrelay tools`, without writing the rules file.
    fn list_tools(&self) -> Result<String>;
    /// The newest `limit` calls, as JSON text.
    fn recent_calls(&self, limit: usize) -> Result<String>;
    /// `vrelay update --check`.
    fn check_for_update(&self) -> Result<String>;
}

/// This Mac's connector.
pub struct System {
    pub cfg: Config,
    /// How the update check reaches GitHub.
    pub host: Box<dyn Host>,
}

impl System {
    pub fn new(cfg: Config) -> System {
        System {
            cfg,
            host: Box::new(SystemHost::new()),
        }
    }
}

impl Backend for System {
    fn status(&self) -> String {
        status::render(&self.cfg.dir, now_unix())
    }
    fn set_paused(&self, paused: bool) -> Result<String> {
        control::set_paused(&self.cfg, paused)
    }
    fn reload_rules(&self) -> Result<String> {
        control::reload_agent(&self.cfg, "Reloaded rules.toml.")
    }
    fn list_tools(&self) -> Result<String> {
        let rules = control::rules_read_only(&self.cfg)?;
        control::list_tools(&rules)
    }
    fn recent_calls(&self, limit: usize) -> Result<String> {
        control::recent_calls(&self.cfg.log_dir, limit)
    }
    fn check_for_update(&self) -> Result<String> {
        update::check_text(&self.cfg, self.host.as_ref())
    }
}

/// `vrelay mcp`: serves stdin and stdout until the agent closes them.
pub fn serve_stdio(cfg: &Config) -> Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let backend = System::new(cfg.clone());
    match serve(&mut stdin.lock(), &mut stdout.lock(), &backend) {
        Ok(()) => Ok(()),
        // The agent went away while we were answering.
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(format!("mcp: {e}")),
    }
}

enum Read {
    Eof,
    Line,
    TooLong,
}

/// One line into `buf` (without its newline), reading at most [`MAX_LINE`]
/// bytes of it: the rest of a longer line is read and thrown away.
fn read_line(r: &mut dyn BufRead, buf: &mut Vec<u8>) -> std::io::Result<Read> {
    buf.clear();
    let mut too_long = false;
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() {
            return Ok(match (buf.is_empty(), too_long) {
                (_, true) => Read::TooLong,
                (true, false) => Read::Eof,
                (false, false) => Read::Line,
            });
        }
        let (take, done) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (i, true),
            None => (chunk.len(), false),
        };
        if !too_long {
            if buf.len() + take > MAX_LINE {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(&chunk[..take]);
            }
        }
        r.consume(take + usize::from(done));
        if done {
            return Ok(if too_long { Read::TooLong } else { Read::Line });
        }
    }
}

/// Reads requests from `input` and writes answers to `output`, one JSON
/// message per line, until `input` ends.
pub fn serve(
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    backend: &dyn Backend,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    loop {
        let reply = match read_line(input, &mut buf)? {
            Read::Eof => return Ok(()),
            Read::TooLong => Some(error(Value::Null, -32600, "the message is too long")),
            Read::Line => match std::str::from_utf8(&buf) {
                Ok(text) if text.trim().is_empty() => None,
                Ok(text) => handle(text, backend),
                Err(_) => Some(error(Value::Null, -32700, "the message is not UTF-8")),
            },
        };
        if let Some(r) = reply {
            // One write, so a reader never sees half a message.
            let mut line = r.to_string();
            line.push('\n');
            output.write_all(line.as_bytes())?;
            output.flush()?;
        }
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn ok(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// The answer to one message, or `None` for a notification (or anything that
/// is not a request).
pub fn handle(line: &str, backend: &dyn Backend) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => return Some(error(Value::Null, -32700, "parse error")),
    };
    let Some(obj) = msg.as_object() else {
        return Some(error(
            Value::Null,
            -32600,
            "a request is a JSON object (batches are not supported)",
        ));
    };
    let method = obj.get("method").and_then(Value::as_str);
    let id = obj.get("id").cloned();
    let (Some(method), Some(id)) = (method, id) else {
        // A notification, or a response to something we never asked.
        return None;
    };
    if !(id.is_string() || id.is_number()) {
        return Some(error(
            Value::Null,
            -32600,
            "the id must be a string or a number",
        ));
    }
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => ok(id, initialize(&params)),
        "ping" => ok(id, json!({})),
        "tools/list" => ok(id, json!({"tools": tools()})),
        "tools/call" => match call(&params, backend) {
            Ok(result) => ok(id, result),
            Err((code, message)) => error(id, code, &message),
        },
        other => error(id, -32601, &format!("method not found: {other}")),
    })
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked
        .filter(|v| PROTOCOLS.contains(v))
        .unwrap_or(PROTOCOLS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {
            "name": SERVER_NAME,
            "title": "Vitruvian Relay",
            "version": crate::version::VERSION,
        },
        "instructions": INSTRUCTIONS,
    })
}

/// Every tool, in the order they are listed. This is the whole surface:
/// nothing here signs in or out or writes rules.
pub const TOOL_NAMES: &[&str] = &[
    "status",
    "pause",
    "resume",
    "reload_rules",
    "list_tools",
    "recent_calls",
    "check_for_update",
];

pub fn tools() -> Vec<Value> {
    let none = json!({"type": "object", "properties": {}, "additionalProperties": false});
    let hints = |title: &str, read_only: bool, destructive: bool, idempotent: bool, open: bool| {
        if read_only {
            json!({"title": title, "readOnlyHint": true, "openWorldHint": open})
        } else {
            json!({
                "title": title,
                "readOnlyHint": false,
                "destructiveHint": destructive,
                "idempotentHint": idempotent,
                "openWorldHint": open,
            })
        }
    };
    vec![
        json!({
            "name": "status",
            "description": "Says whether vrelay is signed in, whether its link to the relay is connected, the MCP URL for Claude, whether the Mac is kept awake, and which rules are in use. Reads local files only.",
            "inputSchema": none,
            "annotations": hints("vrelay status", true, false, true, false),
        }),
        json!({
            "name": "pause",
            "description": "Stops remote access at once: no tools are visible and every call is refused. A command that is already running is not stopped. Sets the `paused` switch in rules.toml and has the running vrelay reload it. Safe to repeat.",
            "inputSchema": none,
            "annotations": hints("Pause remote access", false, false, true, false),
        }),
        json!({
            "name": "resume",
            "description": "Turns remote access back on after a pause: the relay sees the tools the rules allow again. This undoes the person's safety switch, so call it only when they asked for exactly that in this conversation.",
            "inputSchema": none,
            "annotations": hints("Resume remote access", false, true, true, false),
        }),
        json!({
            "name": "reload_rules",
            "description": "Has the running vrelay read rules.toml again, after the person edited it, and waits for it to confirm. If the file does not load, vrelay keeps the rules it had and this says why. Does not change the file.",
            "inputSchema": none,
            "annotations": hints("Reload rules", false, false, true, false),
        }),
        json!({
            "name": "list_tools",
            "description": "Lists the tools desktop-commander offers and what the rules do with each: run, ask first, or hidden. Starts desktop-commander for a moment, so it takes a few seconds. Does not change the rules.",
            "inputSchema": none,
            "annotations": hints("List tools and rules", true, false, true, false),
        }),
        json!({
            "name": "recent_calls",
            "description": "The newest remote calls first, from vrelay's calls log: when, which tool, and what happened. Each call has a line when it starts and one when it ends. Arguments (paths, commands, contents) are not shown, only their names.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": control::MAX_RECENT,
                        "default": 20,
                        "description": "How many lines to return (at most 100).",
                    }
                },
                "additionalProperties": false,
            },
            "annotations": hints("Recent calls", true, false, true, false),
        }),
        json!({
            "name": "check_for_update",
            "description": "Says whether a newer vrelay release exists (`vrelay update --check`). Does not install it: vrelay updates itself every 6 hours.",
            "inputSchema": none,
            "annotations": hints("Check for an update", true, false, true, true),
        }),
    ]
}

/// A JSON-RPC error (code, message).
type Fault = (i64, String);

fn call(params: &Value, backend: &dyn Backend) -> std::result::Result<Value, Fault> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call needs a tool name".to_string()))?;
    if !TOOL_NAMES.contains(&name) {
        return Err((-32602, format!("unknown tool: {name}")));
    }
    let args = params.get("arguments");
    let run = || -> std::result::Result<Result<String>, Fault> {
        Ok(match name {
            "status" => Ok(backend.status()),
            "pause" => backend.set_paused(true),
            "resume" => backend.set_paused(false),
            "reload_rules" => backend.reload_rules(),
            "list_tools" => backend.list_tools(),
            "check_for_update" => backend.check_for_update(),
            "recent_calls" => {
                let limit = match args.and_then(|a| a.get("limit")) {
                    None | Some(Value::Null) => 20,
                    Some(v) => v
                        .as_u64()
                        .filter(|n| (1..=control::MAX_RECENT as u64).contains(n))
                        .ok_or((
                            -32602,
                            format!(
                                "limit must be a whole number from 1 to {}",
                                control::MAX_RECENT
                            ),
                        ))? as usize,
                };
                backend.recent_calls(limit)
            }
            _ => unreachable!("checked against TOOL_NAMES"),
        })
    };
    // A bug in one tool must not end the session.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .unwrap_or_else(|_| Ok(Err("internal error in this tool".to_string())))?;
    Ok(match outcome {
        Ok(text) => text_result(text, false),
        Err(e) => text_result(e, true),
    })
}
