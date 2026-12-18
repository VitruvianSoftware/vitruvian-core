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

//! What `vrelay pause`, `resume`, `reload` and `tools` do, as functions that
//! return what to say, so `vrelay mcp` (mcp.rs) runs exactly the same code as
//! the terminal commands, and `recent_calls`, which only `vrelay mcp` has.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use vitruvian_relay_protocol::ToolDef;

use crate::bridge::{Bridge, BridgeCommand};
use crate::config::Config;
use crate::link::CALLS_LOG;
use crate::rules::{self, Rules};
use crate::state::{ensure_dir, now_unix};
use crate::{status, Result};

/// Tells the running agent to re-read the rules, and waits for it to say
/// it has. `what` is what the person just did, for the message.
pub fn reload_agent(cfg: &Config, what: &str) -> Result<String> {
    reload_agent_as(cfg, what, false)
}

/// [`reload_agent`]; with `resume`, the reload is the person's `vrelay
/// resume`, which also lets go of a pause the agent holds in memory because
/// a `shutdown` could not write rules.toml. The request is made before the
/// signal and taken back if no agent took it.
fn reload_agent_as(cfg: &Config, what: &str, resume: bool) -> Result<String> {
    if resume {
        status::request_resume(&cfg.dir, status::now_millis())?;
    }
    let out = reload_and_wait(cfg, what, resume);
    if resume {
        // Taking back a request nobody answered: tidying, so a failure only
        // matters to the agent's own clock check, never as a release.
        let _ = status::clear_resume_request(&cfg.dir);
    }
    out
}

/// What `vrelay resume` says when the running vrelay read the rules and still
/// has access off. The agent only honours a request made after its latest
/// `shutdown` (and after it started), so the usual causes are a request that
/// is not after it, and a clock that went backwards.
pub const RESUME_REFUSED: &str = "rules.toml says resumed, but the running vrelay still has \
    remote access off, so no tool can reach this Mac. Likely causes: this resume was dated \
    before (or in the same instant as) the last remote shutdown it is meant to undo, or the \
    Mac's clock was set back since. Run `vrelay resume` again; if that still does not work, \
    restart vrelay (quit Vitruvian Desktop Relay and open it again, or log out and back in). \
    If the clock was set back, a second resume is refused too until the clock passes the \
    shutdown's time, so restart vrelay instead.";

/// How long `vrelay reload`, `pause` and `resume` wait for the running
/// vrelay to say it has read the rules.
#[cfg(not(test))]
const ANSWER_WAIT: Duration = Duration::from_secs(5);
/// Tests answer from a pretend vrelay, many tests and copies of the suite at
/// once: on a busy Mac its answer took up to 10 s to be scheduled.
#[cfg(test)]
const ANSWER_WAIT: Duration = Duration::from_secs(60);

fn reload_and_wait(cfg: &Config, what: &str, resume: bool) -> Result<String> {
    // Read first: the answer is the reload this signal causes, not one
    // before it.
    let before = status::reloads(&cfg.dir, now_unix());
    if !status::nudge_agent(&cfg.dir, now_unix()) {
        return Ok(format!(
            "{what} vrelay run is not running; the rules apply when it starts."
        ));
    }
    match status::wait_for_reload(&cfg.dir, before, ANSWER_WAIT) {
        // The file says resumed and the agent has read it: if it still has
        // access off, say so, with the likely causes and what to do. (An
        // agent from before this check ignores the request.)
        Ok(true) if resume && status::loaded_paused(&cfg.dir, now_unix()) != Some(false) => {
            Err(RESUME_REFUSED.to_string())
        }
        // A held pause is not "using the rules": say what is going on.
        Ok(true) if status::held(&cfg.dir, now_unix()) => Ok(format!(
            "{what} The running vrelay is using the rules now, but remote access is still off: {}.",
            status::HELD_NOTE
        )),
        Ok(true) => Ok(format!("{what} The running vrelay is using the rules now.")),
        Ok(false) => Err(format!(
            "{what} The running vrelay did not confirm it reloaded the rules; \
             check `vrelay status`."
        )),
        Err(e) => Err(format!(
            "the running vrelay could not load the rules, so it keeps the ones it had: {e}"
        )),
    }
}

/// `vrelay pause` / `vrelay resume`: sets `paused` in rules.toml, then
/// reloads. While paused no tools are visible and every call is refused.
pub fn set_paused(cfg: &Config, paused: bool) -> Result<String> {
    ensure_dir(&cfg.dir)?;
    rules::set_paused(&cfg.dir, paused)?;
    let what = if paused {
        "Paused: the relay sees no tools and every call is refused."
    } else {
        "Resumed: the relay sees the tools the rules allow."
    };
    reload_agent_as(cfg, what, !paused)
}

/// The tools with what the rules decide for each (`run`, `ask first`,
/// `hidden`), one per line, then a count.
pub fn render_tools(rules: &Rules, tools: &[ToolDef]) -> String {
    let mut s = String::new();
    if rules.paused {
        s.push_str("Paused in rules.toml: every tool is hidden.\n");
    } else if rules.prompts == rules::Prompts::Off {
        s.push_str("Prompts are off in rules.toml: every visible tool runs without asking.\n");
    }
    let width = tools.iter().map(|t| t.name.len()).max().unwrap_or(0);
    for t in tools {
        let what = if rules.paused || rules.is_hidden(&t.name) {
            "hidden"
        } else {
            match rules.decide(&t.name, &json!({})) {
                rules::Decision::Run
                | rules::Decision::RunCommand
                | rules::Decision::PromptsOff
                | rules::Decision::Session => "run",
                rules::Decision::AskFirst => "ask first",
                rules::Decision::Refuse(_) => "hidden",
            }
        };
        let args: Vec<_> = rules::ASK_FIRST_ARGS
            .iter()
            .filter(|(tool, _)| *tool == t.name && what == "run")
            .map(|(_, a)| *a)
            .collect();
        let commands = &rules.no_prompt_commands;
        let extra = if !args.is_empty() {
            format!(" (asks first with {})", args.join(", "))
        } else if t.name == rules::COMMAND_TOOL && what == "ask first" && !commands.is_empty() {
            format!(
                " (runs without asking: {})",
                commands
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        } else {
            String::new()
        };
        s.push_str(&format!("{:width$}  {what}{extra}\n", t.name));
    }
    s.push_str(&format!("{} tools from desktop-commander.", tools.len()));
    s
}

/// The rules as `rules.toml` says now, or the defaults if there is no file,
/// without writing anything (`rules::load` writes the defaults first).
pub fn rules_read_only(cfg: &Config) -> Result<Rules> {
    let path = rules::rules_path(&cfg.dir);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => rules::DEFAULT_RULES.to_string(),
        Err(e) => return Err(format!("read {}: {e}", path.display())),
    };
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Starts desktop-commander, lists its tools with what `rules` decide for
/// each, and stops it.
pub fn list_tools(rules: &Rules) -> Result<String> {
    let cmd = BridgeCommand::locate()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("start the runtime: {e}"))?;
    let bridge = Bridge::start(&cmd)?;
    let tools = rt.block_on(bridge.tools());
    bridge.stop();
    Ok(render_tools(rules, &tools))
}

/// The most `recent_calls` returns.
pub const MAX_RECENT: usize = 100;
/// How much of the end of a calls log is read: a line is about 300 bytes
/// without its arguments, but a call's arguments can be large.
const TAIL_BYTES: u64 = 2 << 20;

/// The last [`TAIL_BYTES`] of a file as lines (the first, if the read did not
/// start at the beginning, is dropped: it is probably cut), oldest first.
fn tail_lines(path: &Path) -> Result<Vec<String>> {
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("read {}: {e}", path.display())),
    };
    let len = f
        .metadata()
        .map_err(|e| format!("read {}: {e}", path.display()))?
        .len();
    let start = len.saturating_sub(TAIL_BYTES);
    f.seek(SeekFrom::Start(start))
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    f.take(TAIL_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    if start > 0 {
        lines.next();
    }
    Ok(lines.map(str::to_string).collect())
}

/// One calls.log line as `recent_calls` shows it, or `None` if it is not a
/// call's line. Only fields that say what happened are kept: never the
/// arguments (paths, commands, contents), only their names.
fn shown(line: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line).ok()?;
    let o = v.as_object()?;
    let mut out = serde_json::Map::new();
    for key in [
        "t", "call_id", "tool", "decision", "approval", "is_error", "note",
    ] {
        if let Some(x) = o.get(key) {
            out.insert(key.into(), x.clone());
        }
    }
    let t = o.get("t").and_then(Value::as_u64)?;
    out.insert("utc".into(), Value::String(utc(t)));
    if let Some(args) = o.get("arguments").and_then(Value::as_object) {
        let mut names: Vec<&String> = args.keys().collect();
        names.sort();
        out.insert("argument_names".into(), json!(names));
    }
    Some(Value::Object(out))
}

/// The newest `limit` (at least 1, at most [`MAX_RECENT`]) lines of
/// `calls.log` in `log_dir`, newest first, as a JSON text. Lines that are
/// not calls' lines are skipped.
pub fn recent_calls(log_dir: &Path, limit: usize) -> Result<String> {
    let limit = limit.clamp(1, MAX_RECENT);
    let mut out: Vec<Value> = Vec::new();
    // The log rotates to `calls.log.1`: a fresh rotation leaves the live one
    // nearly empty.
    for name in [CALLS_LOG.to_string(), format!("{CALLS_LOG}.1")] {
        if out.len() >= limit {
            break;
        }
        for line in tail_lines(&log_dir.join(name))?.iter().rev() {
            if let Some(v) = shown(line) {
                out.push(v);
                if out.len() >= limit {
                    break;
                }
            }
        }
    }
    let body = json!({
        "calls": out,
        "note": "Newest first. Each call has a `running` line when it starts and a \
                 later line when it ends. Arguments are not shown.",
    });
    serde_json::to_string_pretty(&body).map_err(|e| format!("print calls: {e}"))
}

/// `YYYY-MM-DDTHH:MM:SSZ` for a Unix time.
pub fn utc(t: u64) -> String {
    let days = (t / 86_400) as i64;
    let secs = t % 86_400;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}
