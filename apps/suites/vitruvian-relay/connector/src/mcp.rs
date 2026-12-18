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
//! person, at a terminal. The one switch it flips is `paused`, and only to
//! true (what `vrelay pause` sets). Pausing is the person's kill switch, so
//! undoing it, `vrelay resume`, is a terminal command and there is no tool
//! for it: an agent here may be one that was fed hostile text, and it must not
//! be able to turn remote access back on. There are exactly the tools in
//! [`tools`]; a call to any other name is refused, and `mcp_tests` holds both
//! facts.
//!
//! The protocol is the stdio transport: one JSON-RPC message per line on
//! stdin, one per line on stdout. Nothing else may be written to stdout, so
//! anything vrelay has to say goes to stderr.
//!
//! The agent that starts this server may keep it for days, and vrelay updates
//! itself every 6 hours. So before each message the server looks at the
//! program it was started from: once an update has replaced it, the server
//! hands over to the new program, in the same process (`exec`), with the same
//! stdin and stdout. What it had read but not answered goes along in
//! [`CARRY_ENV`], so nothing is lost and the agent never notices. Without
//! this, a server started on 0.1.7 still answered as 0.1.7, and said an
//! update was waiting, long after the Mac had installed 0.1.15. See
//! [`Successor`].

use std::io::{BufRead, BufReader, Chain, Cursor, Read as _, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::config::Config;
use crate::state::now_unix;
use crate::update::{self, Host, SystemHost};
use crate::{control, status, Result};

/// The server's name, and the plugin's.
pub const SERVER_NAME: &str = crate::agents::NAME;

/// What the agent is told about the tools.
pub const INSTRUCTIONS: &str = "Checks on and controls Vitruvian Desktop Relay on this Mac: the vrelay connector, \
which lets Claude on the web or your phone use this Mac.
Start with status. If it says signed out, or the link is not connected, walk the person through the vrelay-setup skill: they sign in themselves with `vrelay login` in a terminal.
pause stops all remote access at once and is safe whenever the person asks, or something looks wrong. There is no tool to turn remote access back on: that is `vrelay resume`, which the person runs in a terminal.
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
    /// Sets `paused` and reloads, as `vrelay pause`. (Never the other way:
    /// `vrelay resume` is terminal-only.)
    fn pause(&self) -> Result<String>;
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
    fn pause(&self) -> Result<String> {
        control::set_paused(&self.cfg, true)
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

/// Where a server that hands over puts what it had read and not yet
/// answered, for the program that takes over to answer first.
pub const CARRY_ENV: &str = "VRELAY_MCP_CARRY";

/// `vrelay mcp`: serves stdin and stdout until the agent closes them.
pub fn serve_stdio(cfg: &Config) -> Result<()> {
    // Taken out of the environment, so nothing this server starts sees it.
    let carry = std::env::var_os(CARRY_ENV);
    std::env::remove_var(CARRY_ENV);
    let carry = carry.map(|c| c.into_encoded_bytes()).unwrap_or_default();
    let mut input = BufReader::new(Cursor::new(carry).chain(std::io::stdin()));
    let stdout = std::io::stdout();
    let backend = System::new(cfg.clone());
    let mut successor = match Successor::of_this_program() {
        Some(s) => s,
        None => {
            eprintln!("vrelay mcp: cannot find this program's file, so it will not follow updates");
            Successor::never()
        }
    };
    match serve_handing_over(&mut input, &mut stdout.lock(), &backend, &mut successor) {
        Ok(()) => Ok(()),
        // The agent went away while we were answering.
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(format!("mcp: {e}")),
    }
}

/// Input that can give back what it has read ahead and not handed out yet:
/// it goes to the program that takes over, which answers it first.
pub trait ReadAhead: BufRead {
    fn read_ahead(&self) -> Vec<u8>;
}

impl ReadAhead for &[u8] {
    fn read_ahead(&self) -> Vec<u8> {
        self.to_vec()
    }
}

/// [`serve_stdio`]'s input: the carried bytes, then stdin.
impl<R: std::io::Read> ReadAhead for BufReader<Chain<Cursor<Vec<u8>>, R>> {
    fn read_ahead(&self) -> Vec<u8> {
        // The buffer holds the oldest bytes; anything still in the cursor
        // comes after them (the chain reaches the second reader only once the
        // cursor is empty). Bytes still in the second reader stay there: the
        // program that takes over reads them from the same stdin.
        let mut out = self.buffer().to_vec();
        let cursor = self.get_ref().get_ref().0;
        let data = cursor.get_ref();
        let at = usize::try_from(cursor.position()).map_or(data.len(), |p| p.min(data.len()));
        out.extend_from_slice(&data[at..]);
        out
    }
}

/// How a handover went, when it came back at all.
pub enum Handover {
    /// The other program has the conversation: stop serving. (A real `exec`
    /// never comes back to say so; tests use this.)
    Done,
    /// It could not start: keep serving with this program.
    Failed(String),
}

/// Watches the file this server was started from, and hands over to it once
/// an update has put a new program there.
pub trait Takeover {
    /// Whether the file is now a different program than the one running.
    fn replaced(&mut self) -> bool;
    /// Starts the new program in this process, with `carry` for it to answer
    /// first. Comes back only if that fails.
    fn hand_over(&mut self, carry: Vec<u8>) -> Handover;
}

/// What tells two programs at one path apart: an update writes a new file
/// (a new inode) and renames it into place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: i64,
    mtime_nsec: i64,
}

impl Identity {
    /// The program at `path`, links followed, if it is one this server could
    /// run: a file with an execute bit.
    pub fn of(path: &Path) -> Option<Identity> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let m = std::fs::metadata(path).ok()?;
        if !m.is_file() || m.permissions().mode() & 0o111 == 0 {
            return None;
        }
        Some(Identity {
            dev: m.dev(),
            ino: m.ino(),
            len: m.len(),
            mtime: m.mtime(),
            mtime_nsec: m.mtime_nsec(),
        })
    }
}

/// The real [`Takeover`]: the path the agent started this server with, and
/// what was there when it started.
pub struct Successor {
    path: PathBuf,
    started_as: Option<Identity>,
    /// Set after a handover failed, so a broken file is not tried again on
    /// every message.
    gave_up: bool,
}

impl Successor {
    /// Watches `path`, which holds the running program now.
    pub fn at(path: PathBuf) -> Successor {
        let started_as = Identity::of(&path);
        Successor {
            gave_up: started_as.is_none(),
            path,
            started_as,
        }
    }

    /// The path the agent ran. That is the name it will keep using (the
    /// plugin runs `~/.local/share/vrelay/vrelay`, a link into the app an
    /// update replaces), so it is the one to watch; `current_exe` may name
    /// the old app's file instead.
    pub fn of_this_program() -> Option<Successor> {
        let ran = std::env::args_os().next().map(PathBuf::from);
        let path = match ran {
            Some(p) if p.is_absolute() => p,
            _ => std::env::current_exe().ok()?,
        };
        Some(Successor::at(path))
    }

    /// Follows nothing.
    pub fn never() -> Successor {
        Successor {
            path: PathBuf::new(),
            started_as: None,
            gave_up: true,
        }
    }
}

impl Takeover for Successor {
    fn replaced(&mut self) -> bool {
        if self.gave_up {
            return false;
        }
        match Identity::of(&self.path) {
            // Mid-update the file can be missing for a moment: wait.
            None => false,
            Some(now) => Some(now) != self.started_as,
        }
    }

    fn hand_over(&mut self, carry: Vec<u8>) -> Handover {
        use std::os::unix::ffi::OsStringExt;
        use std::os::unix::process::CommandExt;
        self.gave_up = true;
        // `exec` keeps this process, its stdin and its stdout; the agent sees
        // the same server, now answering from the new program.
        let err = std::process::Command::new(&self.path)
            .arg("mcp")
            .env(CARRY_ENV, std::ffi::OsString::from_vec(carry))
            .exec();
        Handover::Failed(err.to_string())
    }
}

/// [`serve`] for the real server: before answering each message it checks
/// `takeover`, and once the program on disk is a new one, hands this message
/// and anything read after it over to that program.
pub fn serve_handing_over<R: ReadAhead>(
    input: &mut R,
    output: &mut dyn Write,
    backend: &dyn Backend,
    takeover: &mut dyn Takeover,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    loop {
        let reply = match read_line(input, &mut buf)? {
            Read::Eof => return Ok(()),
            Read::TooLong => Some(error(Value::Null, -32600, "the message is too long")),
            Read::Line => {
                if takeover.replaced() {
                    let mut carry = buf.clone();
                    carry.push(b'\n');
                    carry.extend(input.read_ahead());
                    output.flush()?;
                    eprintln!(
                        "vrelay mcp {}: an update replaced this program; handing over to the new one",
                        crate::version::VERSION
                    );
                    match takeover.hand_over(carry) {
                        Handover::Done => return Ok(()),
                        Handover::Failed(e) => eprintln!(
                            "vrelay mcp: could not start the updated program ({e}); carrying on as {}",
                            crate::version::VERSION
                        ),
                    }
                }
                match std::str::from_utf8(&buf) {
                    Ok(text) if text.trim().is_empty() => None,
                    Ok(text) => handle(text, backend),
                    Err(_) => Some(error(Value::Null, -32700, "the message is not UTF-8")),
                }
            }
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
/// message per line, until `input` ends. Never hands over.
pub fn serve<R: ReadAhead>(
    input: &mut R,
    output: &mut dyn Write,
    backend: &dyn Backend,
) -> std::io::Result<()> {
    serve_handing_over(input, output, backend, &mut Successor::never())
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
            "title": crate::agents::TITLE,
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
            "description": "Stops remote access at once: no tools are visible and every call is refused. A command that is already running is not stopped. Sets the `paused` switch in rules.toml and has the running vrelay reload it. Safe to repeat. There is no tool to undo it: the person runs `vrelay resume` in a terminal.",
            "inputSchema": none,
            "annotations": hints("Pause remote access", false, false, true, false),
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
            "pause" => backend.pause(),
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
