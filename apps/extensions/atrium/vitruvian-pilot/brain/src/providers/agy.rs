// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! `agy:<model>`: plan with the Antigravity CLI (agy) on this Mac, through its
//! Agent Client Protocol server (`agy acp`), on the person's own Antigravity
//! sign-in. Pilot's own: Freefall has no such provider.
//!
//! agy is an agent: it can run commands, read files and fetch pages by
//! itself, before Pilot's safety gate sees anything, and its settings cannot
//! turn that off (measured 2026-12-18: with plan mode, its sandbox, every
//! tool set to review and a deny-all list, it still read a file outside its
//! folder and fetched a page). So it runs under a macOS sandbox
//! (`sandbox-exec`, [`PROFILE`]):
//!
//! - it may start no program but itself and Apple's `security` (its
//!   Keychain sign-in): no shell, so no command runs;
//! - it may read only system files, its own `~/.gemini` folder and an empty
//!   working folder, and write only those two;
//! - it may never open a credential file of its own (tokens, credentials,
//!   secrets, account lists).
//!
//! It still reaches the network (it must, to reach the model): the screen it
//! is shown goes to Google as with any cloud model. `--no-server` keeps it
//! from handing work to a shared agy server outside the sandbox.
//!
//! Each call is one ACP session (opened, prompted, closed): the brain sends
//! the whole context every turn, and a session kept open would grow it.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};

use crate::planner::ModelCall;

/// The sandbox agy runs in (SBPL). Parameters: AGY (its executable), HOME,
/// GEMINI (`~/.gemini` with links resolved) and WORK (its own folder).
pub const PROFILE: &str = r#"(version 1)
(allow default)
; No commands: agy may start only itself, and Apple's security tool for its
; Keychain sign-in.
(deny process-exec)
(allow process-exec (literal (param "AGY")) (literal "/usr/bin/security"))
; Files: system ones and agy's own; nothing else of the person's.
(deny file-read* (subpath "/Users") (subpath "/private/tmp") (subpath "/private/var/folders") (subpath "/Volumes"))
(allow file-read* (literal "/Users") (literal (param "HOME"))
       (literal (string-append (param "HOME") "/.gemini")) (literal (string-append (param "HOME") "/.dotfile"))
       (literal (string-append (param "HOME") "/.local")) (literal (string-append (param "HOME") "/.local/bin"))
       (subpath (param "GEMINI")) (literal (param "AGY")) (subpath (param "WORK"))
       (subpath (string-append (param "HOME") "/Library/Keychains")))
; Looking a path up through a link: stat only, never contents or listings.
(allow file-read-metadata)
(deny file-write* (subpath "/Users") (subpath "/private/tmp") (subpath "/private/var/folders") (subpath "/Volumes"))
(allow file-write* (subpath (param "GEMINI")) (subpath (param "WORK")))
; Never a credential file of agy's: tokens, credentials, secrets, accounts.
(deny file-read* file-write* (regex #"/[^/]*([Tt][Oo][Kk][Ee][Nn]|[Cc][Rr][Ee][Dd]|[Ss][Ee][Cc][Rr][Ee][Tt]|[Oo][Aa][Uu][Tt][Hh]|[Aa][Cc][Cc][Oo][Uu][Nn][Tt][Ss])[^/]*$"))
"#;

/// agy's settings for these sessions only: every tool waits for a review
/// (Pilot refuses each one), on top of the sandbox.
pub const SETTINGS: &str = r#"{"toolPermission":"request-review"}"#;

/// How long one call may take, from opening its session to the reply's end.
const CALL_TIMEOUT: Duration = Duration::from_secs(90);
/// How long agy may take to answer `initialize`.
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// The paths the sandbox is built from.
#[derive(Debug, Clone, PartialEq)]
pub struct Paths {
    pub agy: PathBuf,
    pub home: PathBuf,
    pub gemini: PathBuf,
    pub work: PathBuf,
}

impl Paths {
    /// agy from `FREEFALL_AGY_PATH`, else `~/.local/bin/agy` (where its
    /// installer puts it; Atrium's PATH does not include it); every path
    /// with its links resolved, as the sandbox compares them.
    pub fn find(env: &super::Env, work: PathBuf) -> Result<Paths, String> {
        let home = env
            .get("HOME")
            .map(PathBuf::from)
            .ok_or("agy needs HOME to find its sign-in")?;
        let agy = env
            .get("FREEFALL_AGY_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/bin/agy"));
        let agy = agy.canonicalize().map_err(|_| {
            format!(
                "agy is not installed at {}: install the Antigravity CLI, or set FREEFALL_AGY_PATH",
                agy.display()
            )
        })?;
        let gemini = home
            .join(".gemini")
            .canonicalize()
            .map_err(|_| "agy has no ~/.gemini folder: run agy once and sign in".to_string())?;
        let home = home.canonicalize().unwrap_or(home);
        Ok(Paths {
            agy,
            home,
            gemini,
            work,
        })
    }

    /// `sandbox-exec ... agy --no-server --settings ... acp`.
    pub fn command(&self, profile: &Path) -> Vec<String> {
        let d = |k: &str, v: &Path| ["-D".to_string(), format!("{k}={}", v.display())];
        let mut args = vec![
            "/usr/bin/sandbox-exec".to_string(),
            "-f".into(),
            profile.display().to_string(),
        ];
        args.extend(d("AGY", &self.agy));
        args.extend(d("HOME", &self.home));
        args.extend(d("GEMINI", &self.gemini));
        args.extend(d("WORK", &self.work));
        args.extend([
            self.agy.display().to_string(),
            "--no-server".into(),
            "--settings".into(),
            SETTINGS.into(),
            "acp".into(),
        ]);
        args
    }
}

/// One way to talk to agy: JSON-RPC messages, one per line.
pub trait Link: Send {
    fn send(&mut self, msg: &Value) -> Result<(), String>;
    /// The next message agy sent, waiting at most `timeout`.
    fn next(&mut self, timeout: Duration) -> Result<Value, String>;
}

/// agy under its sandbox, as a child process.
struct Process {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Link for Process {
    fn send(&mut self, msg: &Value) -> Result<(), String> {
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("agy stopped: {e}"))
    }

    fn next(&mut self, timeout: Duration) -> Result<Value, String> {
        loop {
            match self.lines.recv_timeout(timeout) {
                Ok(line) => {
                    // A line that is not a message (a log line) is skipped.
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        return Ok(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err("agy did not answer in time".into()),
                Err(RecvTimeoutError::Disconnected) => return Err("agy stopped".into()),
            }
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts agy under its sandbox, in `paths.work`, with the profile written
/// there.
fn spawn(paths: &Paths) -> Result<Process, String> {
    std::fs::create_dir_all(paths.work.join("tmp")).map_err(|e| format!("agy's folder: {e}"))?;
    let profile = paths.work.join("agy.sb");
    std::fs::write(&profile, PROFILE).map_err(|e| format!("agy's sandbox: {e}"))?;
    let args = paths.command(&profile);
    let mut child = Command::new(&args[0])
        .args(&args[1..])
        .current_dir(&paths.work)
        .env("TMPDIR", paths.work.join("tmp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start agy: {e}"))?;
    let stdin = child.stdin.take().ok_or("agy has no input")?;
    let stdout = child.stdout.take().ok_or("agy has no output")?;
    let (tx, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    Ok(Process {
        child,
        stdin,
        lines,
    })
}

/// A connection to agy: the link and the next request id.
pub struct Acp<L: Link> {
    link: L,
    next_id: u64,
}

impl<L: Link> Acp<L> {
    /// `initialize`: agy must take images in a prompt.
    pub fn start(link: L) -> Result<Acp<L>, String> {
        let mut acp = Acp { link, next_id: 0 };
        let init = acp.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}}),
            START_TIMEOUT,
            &mut |_| true,
        )?;
        if init["agentCapabilities"]["promptCapabilities"]["image"] != json!(true) {
            return Err("this agy cannot take screenshots in a prompt".into());
        }
        Ok(acp)
    }

    /// One request; `on_update` gets each `session/update` that arrives
    /// before its answer, and answers false to cancel the turn. agy's own
    /// requests are answered: a tool's permission is always refused, and
    /// anything else is not offered.
    fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        on_update: &mut dyn FnMut(&Value) -> bool,
    ) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.link
            .send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + timeout;
        let mut cancelled = false;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("agy did not answer {method} in time"));
            }
            let msg = self.link.next(left)?;
            if msg.get("method").is_some() && msg.get("id").is_some() {
                let reply = if msg["method"] == "session/request_permission" {
                    json!({"jsonrpc": "2.0", "id": msg["id"], "result": {"outcome": {"outcome": "cancelled"}}})
                } else {
                    json!({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "not offered by Vitruvian Pilot"}})
                };
                self.link.send(&reply)?;
                continue;
            }
            if msg["method"] == "session/update" {
                if !cancelled && !on_update(&msg["params"]) {
                    cancelled = true;
                    let session = msg["params"]["sessionId"].clone();
                    self.link.send(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}))?;
                }
                continue;
            }
            if msg["id"] == json!(id) {
                if let Some(e) = msg.get("error") {
                    let why = e["message"].as_str().unwrap_or("an error");
                    return Err(format!(
                        "agy refused {method}: {}",
                        why.chars().take(200).collect::<String>()
                    ));
                }
                return Ok(msg["result"].clone());
            }
        }
    }

    /// One planner turn: a session opened in `work`, on `model`, in plan
    /// mode; the prompt; each piece of the reply's text to `emit` (false:
    /// stop); the session closed.
    pub fn turn(
        &mut self,
        model: &str,
        work: &Path,
        call: &ModelCall,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let started = Instant::now();
        let left = || CALL_TIMEOUT.saturating_sub(started.elapsed());
        let session = self.request(
            "session/new",
            json!({"cwd": work.display().to_string(), "mcpServers": []}),
            left(),
            &mut |_| true,
        )?;
        let id = session["sessionId"]
            .as_str()
            .ok_or("agy opened no session")?
            .to_string();
        let result = (|| {
            if session["models"]["currentModelId"].as_str() != Some(model) {
                self.request(
                    "session/set_model",
                    json!({"sessionId": id, "modelId": model}),
                    left(),
                    &mut |_| true,
                )?;
            }
            self.request(
                "session/set_mode",
                json!({"sessionId": id, "modeId": "plan"}),
                left(),
                &mut |_| true,
            )?;
            let mut more = true;
            self.request(
                "session/prompt",
                json!({"sessionId": id, "prompt": prompt(call)}),
                left(),
                &mut |p| {
                    let u = &p["update"];
                    if more
                        && u["sessionUpdate"] == "agent_message_chunk"
                        && let Some(t) = u["content"]["text"].as_str()
                    {
                        more = emit(t);
                    }
                    more
                },
            )
            .map(|_| ())
        })();
        // Closed whatever happened: agy keeps an open session.
        let _ = self.request(
            "session/close",
            json!({"sessionId": id}),
            Duration::from_secs(10),
            &mut |_| true,
        );
        result
    }
}

/// The prompt: the system text and the turn's text as one text block (ACP
/// has no system role), then each picture.
pub fn prompt(call: &ModelCall) -> Value {
    let text = call
        .messages
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut blocks = vec![json!({"type": "text", "text": format!(
        "{text}\n\nUse no tools: reply with the command lines only."
    )})];
    for f in &call.images {
        blocks.push(json!({
            "type": "image",
            "mimeType": "image/jpeg",
            "data": base64::engine::general_purpose::STANDARD.encode(&f.jpeg),
        }));
    }
    Value::Array(blocks)
}

/// `agy:<model>`: one agy under its sandbox, started on the first call and
/// again after one fails; calls take turns.
pub struct Agy {
    pub model: String,
    paths: Paths,
    conn: Mutex<Option<Acp<Process>>>,
}

impl Agy {
    pub fn new(model: &str, env: &super::Env) -> Result<Agy, String> {
        sweep(&std::env::temp_dir(), |pid| {
            // SAFETY: signal 0 only asks whether the process exists.
            unsafe { libc::kill(pid, 0) == 0 }
        });
        let work = std::env::temp_dir().join(format!(
            "pilot-agy-{}-{}",
            std::process::id(),
            crate::session::random_hex()
        ));
        Ok(Agy {
            model: model.to_string(),
            paths: Paths::find(env, work)?,
            conn: Mutex::new(None),
        })
    }

    pub fn stream(
        &self,
        call: &ModelCall,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if conn.is_none() {
            *conn = Some(Acp::start(spawn(&self.paths)?)?);
        }
        let result =
            conn.as_mut()
                .expect("started above")
                .turn(&self.model, &self.paths.work, call, emit);
        if result.is_err() {
            // A failed call may leave agy mid-turn: the next starts afresh.
            *conn = None;
        }
        result
    }
}

/// Removes the working folders of brains that no longer run (a brain that
/// was killed never removed its own): `pilot-agy-<pid>-<hex>` in `dir`.
pub fn sweep(dir: &Path, alive: impl Fn(i32) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(pid) = name
            .strip_prefix("pilot-agy-")
            .and_then(|rest| rest.split('-').next())
            .and_then(|p| p.parse::<i32>().ok())
        else {
            continue;
        };
        if !alive(pid) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

impl Drop for Agy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.paths.work);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::Message;
    use std::collections::VecDeque;

    /// agy as a script: what it answers to each request, in order, and
    /// what Pilot sent it.
    struct Fake {
        sent: std::sync::Arc<Mutex<Vec<Value>>>,
        replies: VecDeque<Value>,
    }

    impl Link for Fake {
        fn send(&mut self, msg: &Value) -> Result<(), String> {
            self.sent.lock().unwrap().push(msg.clone());
            Ok(())
        }
        fn next(&mut self, _: Duration) -> Result<Value, String> {
            self.replies.pop_front().ok_or("agy stopped".into())
        }
    }

    fn fake(replies: Vec<Value>) -> (Fake, std::sync::Arc<Mutex<Vec<Value>>>) {
        let sent = std::sync::Arc::new(Mutex::new(vec![]));
        (
            Fake {
                sent: sent.clone(),
                replies: replies.into(),
            },
            sent,
        )
    }

    fn ok(id: u64, result: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "result": result})
    }

    fn chunk(text: &str) -> Value {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
    }

    fn init() -> Value {
        ok(
            1,
            json!({"agentCapabilities": {"promptCapabilities": {"image": true}}}),
        )
    }

    fn call() -> ModelCall {
        ModelCall {
            messages: vec![
                Message {
                    role: "system",
                    content: "You are Vitruvian Pilot.".into(),
                },
                Message {
                    role: "user",
                    content: "Task: open a tab".into(),
                },
            ],
            images: vec![],
        }
    }

    #[test]
    fn a_turn_opens_a_session_on_the_model_in_plan_mode_and_closes_it() {
        let (link, sent) = fake(vec![
            init(),
            ok(
                2,
                json!({"sessionId": "s1", "models": {"currentModelId": "gemini-4-neon-high"}}),
            ),
            ok(3, json!({})),
            ok(4, json!({})),
            // agy asks to run a tool: refused, and the turn goes on.
            json!({"jsonrpc": "2.0", "id": 90, "method": "session/request_permission", "params": {"sessionId": "s1"}}),
            json!({"jsonrpc": "2.0", "id": 91, "method": "fs/read_text_file", "params": {"path": "/etc/hosts"}}),
            chunk("press cmd+t\n"),
            json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
                "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "thinking"}}}}),
            chunk("done \"opened\""),
            ok(5, json!({"stopReason": "end_turn"})),
            ok(6, json!({})),
        ]);
        let mut acp = Acp::start(link).unwrap();
        let mut text = String::new();
        acp.turn("gemini-helium-low", Path::new("/w"), &call(), &mut |t| {
            text.push_str(t);
            true
        })
        .unwrap();
        assert_eq!(
            text, "press cmd+t\ndone \"opened\"",
            "thoughts are not the reply"
        );
        let sent = sent.lock().unwrap();
        let methods: Vec<&str> = sent.iter().filter_map(|m| m["method"].as_str()).collect();
        assert_eq!(
            methods,
            [
                "initialize",
                "session/new",
                "session/set_model",
                "session/set_mode",
                "session/prompt",
                "session/close"
            ]
        );
        assert_eq!(sent[2]["params"]["modelId"], "gemini-helium-low");
        assert_eq!(sent[3]["params"]["modeId"], "plan");
        assert_eq!(sent[1]["params"]["cwd"], "/w");
        let replies: Vec<&Value> = sent.iter().filter(|m| m.get("method").is_none()).collect();
        assert_eq!(replies[0]["id"], 90);
        assert_eq!(
            replies[0]["result"]["outcome"]["outcome"], "cancelled",
            "a tool is never allowed"
        );
        assert_eq!(replies[1]["id"], 91);
        assert!(
            replies[1]["error"].is_object(),
            "reading files is not offered"
        );
        let prompt = &sent[4]["params"]["prompt"][0]["text"];
        assert_eq!(
            prompt,
            "You are Vitruvian Pilot.\n\nTask: open a tab\n\nUse no tools: reply with the command lines only."
        );
    }

    #[test]
    fn the_model_already_current_is_not_set_again() {
        let (link, sent) = fake(vec![
            init(),
            ok(
                2,
                json!({"sessionId": "s1", "models": {"currentModelId": "gemini-4-neon-high"}}),
            ),
            ok(3, json!({})),
            ok(4, json!({"stopReason": "end_turn"})),
            ok(5, json!({})),
        ]);
        let mut acp = Acp::start(link).unwrap();
        acp.turn("gemini-4-neon-high", Path::new("/w"), &call(), &mut |_| {
            true
        })
        .unwrap();
        let sent = sent.lock().unwrap();
        assert!(!sent.iter().any(|m| m["method"] == "session/set_model"));
    }

    #[test]
    fn enough_text_cancels_the_turn_and_a_refusal_still_closes_the_session() {
        let (link, sent) = fake(vec![
            init(),
            ok(
                2,
                json!({"sessionId": "s1", "models": {"currentModelId": "m"}}),
            ),
            ok(3, json!({})),
            chunk("one\n"),
            chunk("two\n"),
            ok(4, json!({"stopReason": "cancelled"})),
            ok(5, json!({})),
        ]);
        let mut acp = Acp::start(link).unwrap();
        let mut got = vec![];
        acp.turn("m", Path::new("/w"), &call(), &mut |t| {
            got.push(t.to_string());
            false
        })
        .unwrap();
        assert_eq!(got, ["one\n"], "nothing after the brain said stop");
        let sent = sent.lock().unwrap();
        let cancels = sent
            .iter()
            .filter(|m| m["method"] == "session/cancel")
            .count();
        assert_eq!(cancels, 1);

        let (link, sent) = fake(vec![
            init(),
            ok(
                2,
                json!({"sessionId": "s1", "models": {"currentModelId": "m"}}),
            ),
            json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -32000, "message": "Authentication required"}}),
            ok(4, json!({})),
        ]);
        let mut acp = Acp::start(link).unwrap();
        let err = acp
            .turn("m", Path::new("/w"), &call(), &mut |_| true)
            .unwrap_err();
        assert_eq!(err, "agy refused session/set_mode: Authentication required");
        assert_eq!(
            sent.lock().unwrap().last().unwrap()["method"],
            "session/close"
        );
    }

    #[test]
    fn an_agy_that_cannot_take_pictures_is_refused() {
        let (link, _) = fake(vec![ok(1, json!({"agentCapabilities": {}}))]);
        assert_eq!(
            Acp::start(link).err().unwrap(),
            "this agy cannot take screenshots in a prompt"
        );
    }

    #[test]
    fn agy_runs_under_its_sandbox_without_a_shared_server() {
        let p = Paths {
            agy: "/a/agy".into(),
            home: "/Users/x".into(),
            gemini: "/Users/x/.dotfile/.gemini_oauth".into(),
            work: "/t/w".into(),
        };
        assert_eq!(
            p.command(Path::new("/t/w/agy.sb")),
            [
                "/usr/bin/sandbox-exec",
                "-f",
                "/t/w/agy.sb",
                "-D",
                "AGY=/a/agy",
                "-D",
                "HOME=/Users/x",
                "-D",
                "GEMINI=/Users/x/.dotfile/.gemini_oauth",
                "-D",
                "WORK=/t/w",
                "/a/agy",
                "--no-server",
                "--settings",
                r#"{"toolPermission":"request-review"}"#,
                "acp",
            ]
        );
        // The walls the profile must keep (checked live: see the module doc).
        assert!(PROFILE.contains("(deny process-exec)"));
        assert!(PROFILE.contains(
            r#"(allow process-exec (literal (param "AGY")) (literal "/usr/bin/security"))"#
        ));
        assert!(PROFILE.contains(r#"(deny file-read* (subpath "/Users")"#));
        assert!(PROFILE.contains(r#"(deny file-write* (subpath "/Users")"#));
        assert!(PROFILE.contains("[Tt][Oo][Kk][Ee][Nn]"));
    }

    #[test]
    fn folders_of_brains_that_stopped_are_swept() {
        let dir = std::env::temp_dir().join(format!("agy-sweep-{}", crate::session::random_hex()));
        for name in [
            "pilot-agy-111-aa",
            "pilot-agy-222-bb",
            "pilot-agy-x-cc",
            "other-333",
        ] {
            std::fs::create_dir_all(dir.join(name).join("tmp")).unwrap();
        }
        sweep(&dir, |pid| pid == 222);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(left, ["other-333", "pilot-agy-222-bb", "pilot-agy-x-cc"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_picture_goes_inline_after_the_text() {
        let mut c = call();
        c.images.push(crate::frame::Frame {
            seq: 1,
            t: 0.0,
            width: 1,
            height: 1,
            display: 1,
            jpeg: vec![1, 2, 3],
            label: String::new(),
        });
        let p = prompt(&c);
        assert_eq!(
            p[1],
            json!({"type": "image", "mimeType": "image/jpeg", "data": "AQID"})
        );
    }
}
