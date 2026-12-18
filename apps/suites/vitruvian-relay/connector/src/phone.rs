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

//! The "ask first" question on the phone too, through Vitruvian Remote.
//!
//! vrelay exists so an AI app can use this Mac while you are away from it,
//! and the Allow dialog only shows on the Mac. When Vitruvian Remote's Mac
//! helper is installed and its "answer Claude's prompts on the phone" switch
//! is on, [`WithPhone`] sends the same question there as well: the phone,
//! a paired Vitruvian Hub screen or the watch shows it as a card (Remote
//! draws it with A2UI). Whichever answer comes first wins, and the other
//! one is closed.
//!
//! How, without any change to Remote: vrelay posts the question to the
//! helper's loopback endpoint `POST /v1/claude/permission/ask`, exactly as
//! Remote's own Claude Code hook does (Remote's `macagent/API.md`, v1.6).
//! The helper holds the request until the phone answers; closing the
//! connection takes the card off the phone.
//!
//! The rules that keep it from ever making the Mac dialog worse:
//! - **The phone sees what the Mac dialog shows.** Not the call's raw
//!   arguments: the dialog's own text (`prompt::summarize`, which cleans
//!   hidden and bidi characters, marks cuts and leaves file bodies out). A
//!   text too long for Remote's card to show whole is not sent at all, so
//!   nothing can hide past a cut on the phone.
//! - **The Mac dialog opens first, always.** The phone is a second place to
//!   answer, never the only one, and nothing about it can hold the dialog
//!   up. No helper, no token, a refused or stuck connection, an error or a
//!   reply that is not a decision: the Mac dialog alone decides.
//! - **Remote's switch is the switch.** The question goes to the phone only
//!   while Remote's hook entry is in `~/.claude/settings.json`, which is
//!   exactly when the phone's "answer prompts here" toggle is on. It is read
//!   on every question, so turning it off on the phone takes effect at once.
//! - **Only Remote's own folders, only Remote's port.** The token is read
//!   from one of the two folders Remote keeps it in, and the question goes
//!   to `127.0.0.1:7411` only. A hook entry naming another folder or another
//!   address (`--agent-url`) is not followed, so editing `settings.json`
//!   cannot point vrelay at a token or a listener of someone else's.
//! - **Only an explicit Allow from the phone allows,** and an answer on the
//!   Mac beats one from the phone that lands in the same instant. "ask" (the
//!   phone's time ran out) leaves the Mac dialog to decide.
//! - **A cancel is never an answer.** The caller's `dismiss` flag is checked
//!   before either answer, as [`crate::prompt::PromptHandle`] does.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::bridge::Log;
use crate::link::Asker;
use crate::prompt::{Waited, SESSION_BUTTON};

/// The helper's address (Remote's `server::default_listen`, which its own
/// hook uses too).
pub const AGENT: &str = "127.0.0.1:7411";
/// What the phone card's caption says: Remote shows the last part of `cwd`
/// as the project a question comes from.
pub const SOURCE: &str = "Vitruvian Desktop Relay";
/// Sent as `session_id`; never the id of a Claude Code session.
pub const SESSION: &str = "vitruvian-desktop-relay";
/// Remote's card shows at most 4 KiB of the question, cut with a bare `…`
/// (API.md v1.6, `detail`). A question longer than this, as the card shows
/// it, stays on the Mac.
pub const MAX_CARD: usize = 3800;
/// The longest tool name sent as it is ([`phone_tool`]).
pub const MAX_TOOL: usize = 60;
const PATH: &str = "/v1/claude/permission/ask";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);
/// How often the waiting loop looks at the two answers and the cancel flag.
const TICK: Duration = Duration::from_millis(20);
/// A reply bigger than this is not a decision.
const MAX_REPLY: u64 = 64 * 1024;

/// The folders Remote keeps its `hook-token` in: Vitruvian Atrium's, under
/// each name Atrium's data folder has had (where Atrium installs Remote;
/// the same list Vitruvian Hub reads Remote's token from), then Remote's
/// own default.
pub fn remote_config_dirs(home: &Path) -> [PathBuf; 4] {
    let atrium = |app: &str| {
        home.join("Library/Application Support")
            .join(app)
            .join("ToolData/dev.vitruvian.remote/config")
    };
    [
        atrium("com.vitruviansoftware.vitruvian"),
        atrium("Vitruvian Atrium"),
        atrium("Vitruvian"),
        home.join(".config/vitruvian-remote-agent"),
    ]
}

/// The helper's hook token, or `None` when the question should stay on the
/// Mac: no settings file, no hook entry of Remote's under
/// `PermissionRequest` (the phone's switch is off), an entry pointing
/// anywhere but Remote's own folders and port, or no token.
pub fn find_token(home: &Path) -> Option<String> {
    let text = std::fs::read_to_string(home.join(".claude/settings.json")).ok()?;
    let settings: Value = serde_json::from_str(&text).ok()?;
    let command = remote_hook_command(&settings)?;
    let words = shell_words(&command)?;
    let known = remote_config_dirs(home);
    let mut config_dir = known[3].clone();
    let mut i = 2;
    while i < words.len() {
        let w = &words[i];
        if w == "--config-dir" && i + 1 < words.len() {
            config_dir = PathBuf::from(&words[i + 1]);
            i += 2;
        } else if let Some(v) = w.strip_prefix("--config-dir=") {
            config_dir = PathBuf::from(v);
            i += 1;
        } else if w == "--agent-url" || w.starts_with("--agent-url=") {
            // A helper somewhere else: not one vrelay will hand a question to.
            return None;
        } else {
            i += 1;
        }
    }
    let config_dir = PathBuf::from(config_dir.to_string_lossy().trim_end_matches('/'));
    if !known.contains(&config_dir) {
        return None;
    }
    let token = std::fs::read_to_string(config_dir.join("hook-token")).ok()?;
    let token = token.trim().to_string();
    if token.is_empty() || token.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    Some(token)
}

/// Remote's command under `hooks.PermissionRequest`: one whose program is
/// `vitruvian-remote-agent` and that runs `permission-hook`.
fn remote_hook_command(settings: &Value) -> Option<String> {
    let entries = settings
        .get("hooks")?
        .get("PermissionRequest")?
        .as_array()?;
    entries
        .iter()
        .filter_map(|e| e.get("hooks")?.as_array())
        .flatten()
        .filter_map(|h| h.get("command")?.as_str())
        .find(|c| {
            let Some(words) = shell_words(c) else {
                return false;
            };
            let program = words.first().map(|p| p.rsplit('/').next().unwrap_or(p));
            program == Some("vitruvian-remote-agent")
                && words.get(1).map(String::as_str) == Some("permission-hook")
        })
        .map(str::to_string)
}

/// Splits a POSIX shell command line into words: single quotes, double
/// quotes and backslashes, which is what Remote's `shell_quote` writes.
/// `None` for an unclosed quote.
pub fn shell_words(s: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        ch => cur.push(ch),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => {
                            let ch = chars.next()?;
                            if !matches!(ch, '"' | '\\' | '$' | '`') {
                                cur.push('\\');
                            }
                            cur.push(ch);
                        }
                        ch => cur.push(ch),
                    }
                }
            }
            '\\' => {
                in_word = true;
                cur.push(chars.next()?);
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    Some(words)
}

/// Characters of a one-time code the phone card shows: its last few, enough
/// to tell it from another, not enough to use it.
pub const CODE_TAIL: usize = 4;

/// The shortest one-time code the card masks: the schema's minimum for
/// `approval`, and the shortest grant `run_reviewed_call` takes
/// (desktop-commander issues 43). Anything shorter is not a code it made,
/// so that question stays on the Mac.
pub const MIN_CODE: usize = 32;

/// The dialog's text as the phone may show it. A one-time code that runs a
/// reviewed command (`grant` of `run_reviewed_call`, `approval` of
/// `approve_reviewed_call`) is a credential until it is used or expires;
/// the Mac dialog shows it whole, but the phone's card also shows on the
/// lock screen and stays in the phone's history, so there every copy of it
/// is cut to `…` and its last [`CODE_TAIL`] characters.
///
/// `None`, so the question stays on the Mac, whenever that cannot be done
/// for sure: the code missing, not plain text, shorter than [`MIN_CODE`], or
/// not in the text as it was sent (cut short, say). `approve_reviewed_call`'s
/// dialog shows everything that was sent, so it goes to the phone only when
/// the code is all that was sent: a copy under another name, or a part of
/// one, would not be masked.
pub fn phone_summary(tool: &str, args: &Value, summary: &str) -> Option<String> {
    let code = match tool {
        crate::panel_tools::RUN_REVIEWED => args.get("grant"),
        crate::panel_tools::APPROVE => match args.as_object() {
            Some(o) if o.len() == 1 => o.get("approval"),
            _ => None,
        },
        _ => return Some(summary.to_string()),
    };
    let Some(Value::String(code)) = code else {
        return None;
    };
    let n = code.chars().count();
    if n < MIN_CODE || !summary.contains(code.as_str()) {
        return None;
    }
    let tail: String = code.chars().skip(n - CODE_TAIL).collect();
    Some(summary.replace(code.as_str(), &format!("\u{2026}{tail}")))
}

/// The dialog's text without its "Allow for session" note: the phone has
/// no such button.
pub fn phone_text(summary: &str) -> &str {
    match summary.find(&format!("\n\n{SESSION_BUTTON}:")) {
        Some(i) => &summary[..i],
        None => summary,
    }
}

/// The tool's name as the card's title shows it. The AI app chooses it, so
/// only a plain name is sent as it is: anything else (hidden characters, a
/// name long enough to push the question out of the notification) is sent
/// as `a tool`; the question's text still names it, cleaned.
pub fn phone_tool(tool: &str) -> &str {
    let plain = !tool.is_empty()
        && tool.len() <= MAX_TOOL
        && tool
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if plain {
        tool
    } else {
        "a tool"
    }
}

/// The request body: a Claude Code `PermissionRequest` hook input, which is
/// what the endpoint reads, carrying the Mac dialog's text. `None` when the
/// card could not show it whole ([`MAX_CARD`]).
pub fn request_body(tool: &str, summary: &str) -> Option<Value> {
    let tool = phone_tool(tool);
    let input = json!({ "request": phone_text(summary) });
    // Remote's card shows the input as indented JSON (escapes included),
    // under the tool's name.
    let shown = serde_json::to_string_pretty(&input).ok()?;
    if shown.len() + tool.len() > MAX_CARD {
        return None;
    }
    Some(json!({
        "hook_event_name": "PermissionRequest",
        "session_id": SESSION,
        // An older Remote shows no asker, only the last part of `cwd`, so
        // both name the relay.
        "cwd": format!("/{SOURCE}"),
        // Remote v1.32 titles the card "<asker> wants to: <tool>" instead
        // of "Claude wants to:".
        "asker": SOURCE,
        "tool_name": tool,
        "tool_input": input,
    }))
}

/// The phone's answer, from the helper's reply: `Some(true)` allow,
/// `Some(false)` deny, `None` for "ask" or anything else.
pub fn decision(status: u16, body: &[u8]) -> Option<bool> {
    if status != 200 {
        return None;
    }
    let v: Value = serde_json::from_slice(body).ok()?;
    match v.get("decision")?.as_str()? {
        "allow" => Some(true),
        "deny" => Some(false),
        _ => None,
    }
}

/// Splits a raw HTTP/1.1 response into status and body (plain or chunked).
pub fn parse_response(raw: &[u8]) -> Option<(u16, Vec<u8>)> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..split]).ok()?;
    let body = &raw[split + 4..];
    let mut lines = head.split("\r\n");
    let status: u16 = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let chunked = lines.any(|l| {
        let (k, v) = l.split_once(':').unwrap_or((l, ""));
        k.trim().eq_ignore_ascii_case("transfer-encoding")
            && v.to_ascii_lowercase().contains("chunked")
    });
    if !chunked {
        return Some((status, body.to_vec()));
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let eol = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&rest[..eol]).ok()?;
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        rest = &rest[eol + 2..];
        if size == 0 {
            return Some((status, out));
        }
        if rest.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

/// A question waiting on the phone. Dropping it (or [`cancel`]) closes the
/// connection, which takes the card off the phone.
///
/// [`cancel`]: PhoneQuestion::cancel
pub struct PhoneQuestion {
    stream: TcpStream,
    answer: Receiver<Option<bool>>,
}

impl PhoneQuestion {
    /// Sends the question; `None` when the helper cannot be reached or does
    /// not take it within a second.
    pub fn send(addr: SocketAddr, token: &str, body: &Value) -> Option<Self> {
        let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
        stream.set_write_timeout(Some(WRITE_TIMEOUT)).ok()?;
        let body = body.to_string();
        let head = format!(
            "POST {PATH} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let mut request = head.into_bytes();
        request.extend_from_slice(body.as_bytes());
        stream.write_all(&request).ok()?;
        let reader = stream.try_clone().ok()?;
        let (tx, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let mut raw = Vec::new();
            let got = reader.take(MAX_REPLY).read_to_end(&mut raw).is_ok();
            let d = if got {
                parse_response(&raw).and_then(|(s, b)| decision(s, &b))
            } else {
                None
            };
            let _ = tx.send(d);
        });
        Some(Self { stream, answer })
    }

    /// `Some(answer)` once the helper has replied (or the connection ended),
    /// `None` while it is still waiting.
    pub fn try_answer(&self) -> Option<Option<bool>> {
        match self.answer.try_recv() {
            Ok(d) => Some(d),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }

    pub fn cancel(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

impl Drop for PhoneQuestion {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// The Mac dialog, with the same question on the phone while Remote's switch
/// is on (module docs).
pub struct WithPhone {
    pub mac: Arc<dyn Asker>,
    /// Where `~/.claude/settings.json` and Remote's folders are looked for.
    pub home: PathBuf,
    /// Remote's helper: [`AGENT`]; tests point it at a stand-in.
    pub agent: SocketAddr,
    pub log: Log,
}

impl WithPhone {
    pub fn new(mac: Arc<dyn Asker>, home: PathBuf, log: Log) -> Self {
        Self {
            mac,
            home,
            agent: AGENT.parse().expect("a socket address"),
            log,
        }
    }
}

impl Asker for WithPhone {
    fn ask(
        &self,
        tool: &str,
        summary: &str,
        session: bool,
        timeout: Duration,
        dismiss: &AtomicBool,
    ) -> Waited {
        self.mac.ask(tool, summary, session, timeout, dismiss)
    }

    fn ask_call(
        &self,
        tool: &str,
        args: &Value,
        summary: &str,
        session: bool,
        timeout: Duration,
        dismiss: &AtomicBool,
    ) -> Waited {
        // The Mac dialog shows `summary`; the phone, its masked copy.
        let question = phone_summary(tool, args, summary)
            .and_then(|shown| request_body(tool, &shown))
            .and_then(|body| Some((find_token(&self.home)?, body)));
        let Some((token, body)) = question else {
            return self.mac.ask(tool, summary, session, timeout, dismiss);
        };
        let agent = self.agent;
        race(
            &*self.mac,
            move || PhoneQuestion::send(agent, &token, &body),
            tool,
            summary,
            session,
            timeout,
            dismiss,
            &self.log,
        )
    }
}

/// Opens the Mac dialog, then asks the phone; the first answer wins.
#[allow(clippy::too_many_arguments)]
pub(crate) fn race(
    mac: &dyn Asker,
    send: impl FnOnce() -> Option<PhoneQuestion> + Send + 'static,
    tool: &str,
    summary: &str,
    session: bool,
    timeout: Duration,
    dismiss: &AtomicBool,
    log: &Log,
) -> Waited {
    // The dialog gets a flag of its own, so the phone's answer can close it.
    let close_dialog = AtomicBool::new(false);
    std::thread::scope(|s| {
        // The dialog first: nothing the phone does can hold it up.
        let dialog = s.spawn(|| mac.ask(tool, summary, session, timeout, &close_dialog));
        // Reaching the helper can take a moment; the loop keeps watching the
        // dialog and the cancel flag meanwhile, and never waits for it. A
        // question that gets through after the answer is dropped (closed) as
        // it arrives.
        let (sent_tx, sent) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sent_tx.send(send());
        });
        let mut phone: Option<PhoneQuestion> = None;
        loop {
            if let Ok(q) = sent.try_recv() {
                phone = q;
            }
            // A cancel first: one that races an answer is never an answer.
            if dismiss.load(Ordering::SeqCst) {
                close_dialog.store(true, Ordering::SeqCst);
                drop(phone.take());
                let _ = dialog.join();
                return Waited::Dismissed;
            }
            if dialog.is_finished() {
                drop(phone.take());
                return dialog.join().unwrap_or(Waited::Deny);
            }
            if let Some(answer) = phone.as_ref().and_then(PhoneQuestion::try_answer) {
                drop(phone.take());
                if let Some(allow) = answer {
                    close_dialog.store(true, Ordering::SeqCst);
                    let on_mac = dialog.join().unwrap_or(Waited::Dismissed);
                    // A cancel that landed while the dialog closed still wins.
                    if dismiss.load(Ordering::SeqCst) {
                        return Waited::Dismissed;
                    }
                    // A click on the Mac in the same instant is the answer,
                    // unless the two disagree: then it is Deny.
                    match on_mac {
                        Waited::Deny => return Waited::Deny,
                        Waited::Allow | Waited::AllowForSession => {
                            return if allow { on_mac } else { Waited::Deny };
                        }
                        _ => {}
                    }
                    log(&format!(
                        "{tool}: {} on the phone",
                        if allow { "allowed" } else { "denied" }
                    ));
                    return if allow { Waited::Allow } else { Waited::Deny };
                }
                // The phone gave up ("ask", an error): the Mac decides.
            }
            std::thread::sleep(TICK);
        }
    })
}
