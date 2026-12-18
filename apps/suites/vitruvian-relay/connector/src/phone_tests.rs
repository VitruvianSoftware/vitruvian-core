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

//! The phone's copy of the "ask first" question (`phone.rs`): finding
//! Remote's token, the request the helper gets, and the race with the Mac
//! dialog, against a stand-in helper on a loopback port.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::link::Asker;
use crate::phone::*;
use crate::prompt::{summarize, Waited};

/// A fresh folder of its own for each test.
fn scratch(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "vrelay-phone-{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The command Remote writes (its `format_hook_command`, single-quoted).
fn remote_command(config_dir: &Path, extra: &str) -> String {
    format!(
        "'/Users/x/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.remote/bin/vitruvian-remote-agent' permission-hook --config-dir '{}'{extra}",
        config_dir.display()
    )
}

/// Writes `~/.claude/settings.json` with these `PermissionRequest` commands.
fn settings(home: &Path, commands: &[String]) {
    let hooks: Vec<Value> = commands
        .iter()
        .map(|c| json!({"type": "command", "command": c, "timeout": 150}))
        .collect();
    let s = json!({"hooks": {"PermissionRequest": [{"matcher": "", "hooks": hooks}]}});
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::write(home.join(".claude/settings.json"), s.to_string()).unwrap();
}

/// A home with Remote installed by Atrium (its config folder, holding
/// `token` when given) and Remote's switch on.
fn home_with_remote(token: Option<&str>) -> (PathBuf, PathBuf) {
    let home = scratch("home");
    let config = remote_config_dirs(&home)[0].clone();
    std::fs::create_dir_all(&config).unwrap();
    if let Some(t) = token {
        std::fs::write(config.join("hook-token"), t).unwrap();
    }
    settings(&home, &[remote_command(&config, "")]);
    (home, config)
}

#[test]
fn shell_words_reads_what_remote_writes() {
    let w = shell_words(
        "'/a b/vitruvian-remote-agent' permission-hook --config-dir '/c d/config' --x \"q \\\"t\\\"\" e\\ f",
    )
    .unwrap();
    assert_eq!(
        w,
        [
            "/a b/vitruvian-remote-agent",
            "permission-hook",
            "--config-dir",
            "/c d/config",
            "--x",
            "q \"t\"",
            "e f"
        ]
    );
    assert_eq!(shell_words("'open"), None);
    assert_eq!(shell_words("  "), Some(vec![]));
}

#[test]
fn finds_the_token_from_remotes_hook_entry() {
    let (home, config) = home_with_remote(Some("tok-1\n"));
    let hub = "'/x/venv/bin/python' -I '/x/approval_hook.py' claude 46683".to_string();
    settings(&home, &[hub, remote_command(&config, "")]);
    assert_eq!(find_token(&home).as_deref(), Some("tok-1"));
    // Remote's own default folder, named or not.
    let home = scratch("default");
    let config = remote_config_dirs(&home)[3].clone();
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("hook-token"), "tok-d").unwrap();
    settings(
        &home,
        &["/usr/local/bin/vitruvian-remote-agent permission-hook".to_string()],
    );
    assert_eq!(find_token(&home).as_deref(), Some("tok-d"));
}

#[test]
fn no_token_while_remotes_switch_is_off() {
    // No settings file at all.
    assert_eq!(find_token(&scratch("empty")), None);
    // Another tool's hook only (Vitruvian Hub's, say): Remote's switch is off.
    let (home, config) = home_with_remote(Some("tok"));
    settings(
        &home,
        &["'/x/venv/bin/python' -I '/x/approval_hook.py' claude 46683".to_string()],
    );
    assert_eq!(find_token(&home), None);
    // A command that only mentions the name is not Remote's entry.
    let fake = format!(
        "echo vitruvian-remote-agent permission-hook --config-dir '{}'",
        config.display()
    );
    settings(&home, &[fake]);
    assert_eq!(find_token(&home), None);
    // A settings file that is not JSON.
    std::fs::write(home.join(".claude/settings.json"), "{ nope").unwrap();
    assert_eq!(find_token(&home), None);
}

#[test]
fn no_token_from_anywhere_but_remotes_own_folders() {
    // An entry naming a folder of someone else's, with a token in it.
    let (home, _) = home_with_remote(Some("real"));
    let other = home.join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("hook-token"), "planted").unwrap();
    settings(&home, &[remote_command(&other, "")]);
    assert_eq!(find_token(&home), None);
    // Or a relative one, or one that only climbs back into Remote's.
    settings(&home, &[remote_command(Path::new("elsewhere"), "")]);
    assert_eq!(find_token(&home), None);
    let climb = remote_config_dirs(&home)[0].join("../config");
    settings(&home, &[remote_command(&climb, "")]);
    assert_eq!(find_token(&home), None);
    // The `--config-dir=` form is read the same way.
    let cmd = format!(
        "/b/vitruvian-remote-agent permission-hook --config-dir={}",
        other.display()
    );
    settings(&home, &[cmd]);
    assert_eq!(find_token(&home), None);
    // Or a helper at another address, even on this Mac.
    let (home, config) = home_with_remote(Some("real"));
    for url in ["http://127.0.0.1:9123", "http://10.0.0.2:7411"] {
        settings(
            &home,
            &[remote_command(&config, &format!(" --agent-url {url}"))],
        );
        assert_eq!(find_token(&home), None, "{url}");
    }
}

#[test]
fn every_folder_atrium_has_used_and_a_trailing_slash() {
    let home = scratch("atrium");
    for dir in remote_config_dirs(&home) {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hook-token"), "tok-a").unwrap();
        let slashed = PathBuf::from(format!("{}/", dir.display()));
        settings(&home, &[remote_command(&slashed, "")]);
        assert_eq!(
            find_token(&home).as_deref(),
            Some("tok-a"),
            "{}",
            dir.display()
        );
        std::fs::remove_file(dir.join("hook-token")).unwrap();
    }
}

#[test]
fn no_token_without_a_usable_token_file() {
    let (home, config) = home_with_remote(None);
    assert_eq!(find_token(&home), None);
    std::fs::write(config.join("hook-token"), "  \n").unwrap();
    assert_eq!(find_token(&home), None);
    std::fs::write(config.join("hook-token"), "a b").unwrap();
    assert_eq!(find_token(&home), None);
}

#[test]
fn the_phone_gets_the_dialogs_text_not_the_raw_call() {
    // A file body the Mac dialog leaves out, and a hidden character.
    let args = json!({"path": "/tmp/x\u{202e}txt.sh", "content": "SECRET BODY"});
    let summary = summarize("write_file", &args);
    let b = request_body("write_file", &summary).unwrap();
    assert_eq!(b["hook_event_name"], "PermissionRequest");
    assert_eq!(b["tool_name"], "write_file");
    assert_eq!(b["session_id"], SESSION);
    assert_eq!(b["tool_input"], json!({"request": summary}));
    let sent = b.to_string();
    assert!(!sent.contains("SECRET BODY"), "{sent}");
    assert!(!sent.contains('\u{202e}'), "{sent}");
    // Remote shows the last part of `cwd` as where the question comes from.
    assert!(b["cwd"]
        .as_str()
        .unwrap()
        .ends_with("/Vitruvian Desktop Relay"));
    // Remote v1.32 names the asker in the card's title.
    assert_eq!(b["asker"], "Vitruvian Desktop Relay");
}

/// Remote takes an asker only if it is at most 40 characters of letters,
/// digits, single spaces and `-._()`, and shows "Claude" otherwise. Keep the
/// relay's name inside that.
#[test]
fn remote_accepts_the_relays_name() {
    assert!(SOURCE.chars().count() <= 40);
    assert!(!SOURCE.contains("  "));
    assert_eq!(SOURCE.trim(), SOURCE);
    assert!(SOURCE
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || " -._()".contains(c)));
}

#[test]
fn only_a_plain_tool_name_reaches_the_card_title() {
    assert_eq!(phone_tool("start_process"), "start_process");
    assert_eq!(phone_tool("mcp.read-file_2"), "mcp.read-file_2");
    for odd in [
        "",
        "evil\u{202e}gnp",
        "two words",
        &"a".repeat(MAX_TOOL + 1),
    ] {
        assert_eq!(phone_tool(odd), "a tool", "{odd:?}");
    }
    let b = request_body("x\u{200b}y", "x: a=1").unwrap();
    assert_eq!(b["tool_name"], "a tool");
}

#[test]
fn the_phone_has_no_allow_for_session_note() {
    let s = "start_process: command=\"ls\"\n\nAllow for session: ls run without asking for 10 min.";
    assert_eq!(phone_text(s), "start_process: command=\"ls\"");
    assert_eq!(phone_text("plain"), "plain");
}

#[test]
fn a_question_too_long_for_the_card_stays_on_the_mac() {
    assert!(request_body("start_process", &"a".repeat(MAX_CARD - 40)).is_some());
    assert!(request_body("start_process", &"a".repeat(MAX_CARD)).is_none());
    // Escapes count: the card shows them.
    assert!(request_body("start_process", &"\"".repeat(MAX_CARD / 2)).is_none());
}

/// A one-time code as desktop-commander issues it: 43 characters.
fn code() -> String {
    format!("{}wxyz", "Zg9".repeat(13))
}

/// Review of #6771: the code that runs a reviewed command reaches the phone
/// as its last few characters only, for both tools that carry one.
#[test]
fn the_phone_shows_only_the_end_of_a_reviewed_calls_code() {
    let code = code();
    for (tool, key) in [
        ("run_reviewed_call", "grant"),
        ("approve_reviewed_call", "approval"),
    ] {
        let mut args = json!({});
        args[key] = json!(code);
        let summary = summarize(tool, &args);
        assert!(
            summary.contains(&code),
            "the Mac dialog shows it: {summary}"
        );
        let shown = phone_summary(tool, &args, &summary).unwrap();
        assert!(shown.contains("\u{2026}wxyz"), "{shown}");
        assert!(!shown.contains("Zg9"), "{shown}");
        let sent = request_body(tool, &shown).unwrap().to_string();
        assert!(!sent.contains("Zg9"), "{sent}");
    }
    // Every copy of it, whole, wherever it sits in the text.
    assert_eq!(
        phone_summary(
            "run_reviewed_call",
            &json!({"grant": code}),
            &format!("a{code}b {code}")
        )
        .as_deref(),
        Some("a\u{2026}wxyzb \u{2026}wxyz")
    );
    // Every other question reaches the phone as the Mac shows it.
    let args = json!({"command": code});
    let summary = summarize("start_process", &args);
    assert_eq!(
        phone_summary("start_process", &args, &summary).as_deref(),
        Some(summary.as_str())
    );
}

/// Review of #6771: whenever the code cannot be masked for sure, the
/// question stays on the Mac.
#[test]
fn a_code_that_cannot_be_masked_keeps_the_question_on_the_mac() {
    let code = code();
    let approve = "approve_reviewed_call";
    for odd in [
        // Not plain text, or too short to be desktop-commander's.
        json!({"approval": 12_345_678_901_234_567_u64}),
        json!({"approval": [code]}),
        json!({"approval": null}),
        json!({"approval": "e"}),
        json!({"approval": "a".repeat(MIN_CODE - 1)}),
        // Its dialog shows everything sent: the code under another name, or
        // anything beside it, would reach the phone unmasked.
        json!({}),
        json!({"grant": code}),
        json!({"code": code}),
        json!({"approval": code, "note": code}),
        json!({"approval": "e", "grant": code}),
        json!({"approval": code, "pad": 1}),
        json!(code),
        json!([code]),
    ] {
        let summary = summarize(approve, &odd);
        assert_eq!(phone_summary(approve, &odd, &summary), None, "{odd}");
    }
    // A grant missing, or not text: run_reviewed_call is refused before any
    // dialog, and never sent to the phone either.
    for odd in [
        json!({}),
        json!({"grant": 7}),
        json!({"arguments": {"grant": code}}),
    ] {
        let summary = summarize("run_reviewed_call", &odd);
        assert_eq!(
            phone_summary("run_reviewed_call", &odd, &summary),
            None,
            "{odd}"
        );
    }
    // A code long enough that the dialog cuts it short: not in the text as
    // sent, so not maskable.
    let long = json!({"approval": "Zg9".repeat(100)});
    let summary = summarize(approve, &long);
    assert!(!summary.contains(&"Zg9".repeat(100)), "{summary}");
    assert_eq!(phone_summary(approve, &long, &summary), None);
}

#[test]
fn only_a_clear_decision_counts() {
    assert_eq!(decision(200, br#"{"decision":"allow"}"#), Some(true));
    assert_eq!(
        decision(200, br#"{"decision":"deny","message":"no"}"#),
        Some(false)
    );
    assert_eq!(decision(200, br#"{"decision":"ask"}"#), None);
    assert_eq!(decision(200, b"not json"), None);
    assert_eq!(decision(401, br#"{"decision":"allow"}"#), None);
    assert_eq!(
        parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"),
        Some((200, b"hello".to_vec()))
    );
    assert_eq!(
        parse_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"
        ),
        Some((200, b"abcde".to_vec()))
    );
    assert_eq!(parse_response(b"HTTP/1.1 200 OK"), None);
}

/// What the stand-in helper does with the question.
enum Stand {
    /// Reads it, then replies with this status and body after the delay.
    Reply(Duration, u16, &'static str),
    /// Reads it and never replies; reports when the caller hangs up.
    Hold,
    /// Accepts the connection and never reads.
    Stuck,
}

struct Seen {
    request: String,
    closed: Arc<AtomicBool>,
}

/// A stand-in for Remote's helper on a loopback port, for one question.
fn helper(stand: Stand) -> (SocketAddr, mpsc::Receiver<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        if let Stand::Stuck = stand {
            std::thread::sleep(Duration::from_secs(10));
            return;
        }
        let mut raw = Vec::new();
        let mut buf = [0u8; 4096];
        // The head, then the body by its length.
        loop {
            let n = s.read(&mut buf).unwrap();
            raw.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&raw).to_string();
            if let Some(i) = text.find("\r\n\r\n") {
                let len: usize = text
                    .lines()
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .unwrap()
                    .trim()
                    .parse()
                    .unwrap();
                if raw.len() >= i + 4 + len {
                    break;
                }
            }
        }
        let closed = Arc::new(AtomicBool::new(false));
        let _ = tx.send(Seen {
            request: String::from_utf8_lossy(&raw).to_string(),
            closed: closed.clone(),
        });
        match stand {
            Stand::Reply(after, status, body) => {
                std::thread::sleep(after);
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            }
            Stand::Hold => {
                // A read that returns 0 (or fails) is the caller hanging up.
                let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                if s.read(&mut buf).unwrap_or(0) == 0 {
                    closed.store(true, Ordering::SeqCst);
                }
            }
            Stand::Stuck => unreachable!(),
        }
    });
    (addr, rx)
}

fn wait_closed(seen: &Seen) -> bool {
    let start = Instant::now();
    while !seen.closed.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    seen.closed.load(Ordering::SeqCst)
}

/// The Mac dialog: answers `answer` after its delay, unless closed first.
struct FakeMac {
    answer: Option<(Duration, Waited)>,
    /// What the dialog returns when closed: `Dismissed`, or a click that
    /// landed in the same instant.
    on_close: Waited,
    closed: AtomicBool,
    opened_at: Mutex<Option<Instant>>,
    /// Each dialog's text and whether it offered "Allow for session".
    asked: Mutex<Vec<(String, bool)>>,
}

impl FakeMac {
    fn new(answer: Option<(Duration, Waited)>) -> Arc<Self> {
        Arc::new(Self {
            answer,
            on_close: Waited::Dismissed,
            closed: AtomicBool::new(false),
            opened_at: Mutex::new(None),
            asked: Mutex::new(Vec::new()),
        })
    }
}

impl Asker for FakeMac {
    fn ask(
        &self,
        _: &str,
        summary: &str,
        session: bool,
        _: Duration,
        dismiss: &AtomicBool,
    ) -> Waited {
        self.asked
            .lock()
            .unwrap()
            .push((summary.to_string(), session));
        *self.opened_at.lock().unwrap() = Some(Instant::now());
        let start = Instant::now();
        loop {
            if dismiss.load(Ordering::SeqCst) {
                self.closed.store(true, Ordering::SeqCst);
                return self.on_close;
            }
            if let Some((after, w)) = self.answer {
                if start.elapsed() >= after {
                    return w;
                }
            }
            if start.elapsed() > Duration::from_secs(8) {
                return Waited::TimedOut;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// `WithPhone` on a home with Remote switched on, talking to `addr`.
fn with_phone(mac: Arc<FakeMac>, addr: SocketAddr) -> (WithPhone, Arc<Mutex<Vec<String>>>) {
    let (home, _) = home_with_remote(Some("tok-r"));
    let lines = Arc::new(Mutex::new(Vec::new()));
    let l = lines.clone();
    let mut asker = WithPhone::new(
        mac,
        home,
        Arc::new(move |s: &str| l.lock().unwrap().push(s.to_string())),
    );
    asker.agent = addr;
    (asker, lines)
}

const SUMMARY: &str = "start_process: command=\"ls -la\"";

fn ask(a: &WithPhone, summary: &str, dismiss: &AtomicBool) -> Waited {
    a.ask_call(
        "start_process",
        &json!({"command": "ls -la"}),
        summary,
        false,
        Duration::from_secs(8),
        dismiss,
    )
}

#[test]
fn an_allow_on_the_phone_closes_the_mac_dialog() {
    let (addr, seen) = helper(Stand::Reply(
        Duration::from_millis(100),
        200,
        r#"{"decision":"allow"}"#,
    ));
    let mac = FakeMac::new(None);
    let (a, log) = with_phone(mac.clone(), addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Allow);
    assert!(
        mac.closed.load(Ordering::SeqCst),
        "the Mac dialog stays open"
    );
    let req = seen.recv_timeout(Duration::from_secs(5)).unwrap().request;
    assert!(req.starts_with("POST /v1/claude/permission/ask HTTP/1.1\r\n"));
    assert!(req.contains("\r\nAuthorization: Bearer tok-r\r\n"));
    let body: Value = serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
    assert_eq!(body["tool_input"]["request"], SUMMARY);
    assert_eq!(
        log.lock().unwrap().as_slice(),
        ["start_process: allowed on the phone"]
    );
}

#[test]
fn a_deny_on_the_phone_denies() {
    let (addr, _seen) = helper(Stand::Reply(
        Duration::from_millis(50),
        200,
        r#"{"decision":"deny"}"#,
    ));
    let mac = FakeMac::new(None);
    let (a, _) = with_phone(mac.clone(), addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Deny);
    assert!(mac.closed.load(Ordering::SeqCst));
}

#[test]
fn an_answer_on_the_mac_takes_the_card_off_the_phone() {
    let (addr, seen) = helper(Stand::Hold);
    let mac = FakeMac::new(Some((Duration::from_millis(200), Waited::Deny)));
    let (a, log) = with_phone(mac, addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Deny);
    let seen = seen.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(wait_closed(&seen), "the helper still holds the question");
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn a_phone_answer_after_the_mac_answered_is_ignored() {
    let (addr, _seen) = helper(Stand::Reply(
        Duration::from_millis(400),
        200,
        r#"{"decision":"allow"}"#,
    ));
    let mac = FakeMac::new(Some((Duration::from_millis(100), Waited::Deny)));
    let (a, _) = with_phone(mac, addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Deny);
}

#[test]
fn when_the_phone_gives_up_the_mac_decides() {
    // "ask" (the phone's time ran out), an error, or nonsense: the Mac
    // dialog is still the answer, and stays open until it gives one.
    for (status, body) in [
        (200, r#"{"decision":"ask"}"#),
        (500, r#"{"decision":"allow"}"#),
        (200, "garbage"),
    ] {
        let (addr, _seen) = helper(Stand::Reply(Duration::from_millis(20), status, body));
        let mac = FakeMac::new(Some((Duration::from_millis(300), Waited::Deny)));
        let (a, _) = with_phone(mac.clone(), addr);
        assert_eq!(
            ask(&a, SUMMARY, &AtomicBool::new(false)),
            Waited::Deny,
            "{body}"
        );
        assert!(!mac.closed.load(Ordering::SeqCst), "{body}");
    }
}

#[test]
fn a_cancel_is_never_an_answer() {
    // The phone's Allow is already waiting when the cancel lands.
    let (addr, _seen) = helper(Stand::Reply(
        Duration::from_millis(0),
        200,
        r#"{"decision":"allow"}"#,
    ));
    let mac = FakeMac::new(None);
    let (a, _) = with_phone(mac.clone(), addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(true)), Waited::Dismissed);
    // A cancel while the phone holds it: both close.
    let (addr, seen) = helper(Stand::Hold);
    let mac = FakeMac::new(None);
    let (a, _) = with_phone(mac.clone(), addr);
    let dismiss = Arc::new(AtomicBool::new(false));
    let d = dismiss.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        d.store(true, Ordering::SeqCst);
    });
    assert_eq!(ask(&a, SUMMARY, &dismiss), Waited::Dismissed);
    assert!(mac.closed.load(Ordering::SeqCst));
    assert!(wait_closed(
        &seen.recv_timeout(Duration::from_secs(5)).unwrap()
    ));
}

#[test]
fn a_slow_phone_never_holds_the_mac_dialog_up() {
    // Reaching the helper takes a second (a stuck connect or write).
    let mac = FakeMac::new(Some((Duration::from_millis(50), Waited::Allow)));
    let log: crate::bridge::Log = Arc::new(|_: &str| {});
    let start = Instant::now();
    let w = race(
        &*mac,
        || {
            std::thread::sleep(Duration::from_secs(1));
            None
        },
        "start_process",
        SUMMARY,
        false,
        Duration::from_secs(8),
        &AtomicBool::new(false),
        &log,
    );
    assert_eq!(w, Waited::Allow);
    let opened = mac.opened_at.lock().unwrap().unwrap();
    assert!(
        opened.duration_since(start) < Duration::from_millis(300),
        "the dialog waited for the phone"
    );
    // Nor does the answer wait for it.
    assert!(
        start.elapsed() < Duration::from_millis(600),
        "the answer waited for the phone"
    );
}

#[test]
fn a_cancel_beats_an_allow_that_is_already_there() {
    let (addr, _seen) = helper(Stand::Reply(
        Duration::from_millis(0),
        200,
        r#"{"decision":"allow"}"#,
    ));
    let mac = FakeMac::new(None);
    let log: crate::bridge::Log = Arc::new(|_: &str| {});
    let dismiss = Arc::new(AtomicBool::new(false));
    let d = dismiss.clone();
    // By the time the loop first sees the question, its Allow has arrived
    // and the cancel has landed: the cancel must win.
    let w = race(
        &*mac,
        move || {
            let body = request_body("start_process", SUMMARY).unwrap();
            let q = PhoneQuestion::send(addr, "tok", &body)?;
            // The stand-in replies at once; give its Allow time to arrive.
            std::thread::sleep(Duration::from_millis(300));
            d.store(true, Ordering::SeqCst);
            Some(q)
        },
        "start_process",
        SUMMARY,
        false,
        Duration::from_secs(8),
        &dismiss,
        &log,
    );
    assert_eq!(w, Waited::Dismissed);
}

#[test]
fn when_the_phone_and_the_mac_disagree_it_is_deny() {
    // The phone denies; as the dialog closes, Allow turns out to be clicked.
    let (addr, _seen) = helper(Stand::Reply(
        Duration::from_millis(50),
        200,
        r#"{"decision":"deny"}"#,
    ));
    let mut mac = FakeMac::new(None);
    Arc::get_mut(&mut mac).unwrap().on_close = Waited::Allow;
    let (a, _) = with_phone(mac, addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Deny);
}

#[test]
fn a_stuck_helper_changes_nothing() {
    let (addr, _seen) = helper(Stand::Stuck);
    let mac = FakeMac::new(Some((Duration::from_millis(50), Waited::Allow)));
    let (a, _) = with_phone(mac, addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Allow);
}

#[test]
fn a_mac_click_in_the_same_instant_beats_the_phone() {
    // The phone allows; as the dialog closes, it turns out Deny was clicked.
    let (addr, _seen) = helper(Stand::Reply(
        Duration::from_millis(50),
        200,
        r#"{"decision":"allow"}"#,
    ));
    let mut mac = FakeMac::new(None);
    Arc::get_mut(&mut mac).unwrap().on_close = Waited::Deny;
    let (a, log) = with_phone(mac, addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Deny);
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn a_question_the_card_cannot_show_is_not_sent() {
    let (addr, seen) = helper(Stand::Hold);
    let mac = FakeMac::new(Some((Duration::from_millis(10), Waited::Allow)));
    let (a, _) = with_phone(mac, addr);
    let long = "x".repeat(MAX_CARD);
    assert_eq!(ask(&a, &long, &AtomicBool::new(false)), Waited::Allow);
    assert!(seen.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn without_remote_the_mac_dialog_alone_decides() {
    let mac = FakeMac::new(Some((Duration::from_millis(10), Waited::Allow)));
    let mut a = WithPhone::new(mac.clone(), scratch("noremote"), Arc::new(|_: &str| {}));
    a.agent = "127.0.0.1:1".parse().unwrap();
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Allow);
    assert!(mac.opened_at.lock().unwrap().is_some());
}

#[test]
fn a_helper_that_is_not_running_changes_nothing() {
    // The switch is on but nothing listens: a refused connection.
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mac = FakeMac::new(Some((Duration::from_millis(10), Waited::Deny)));
    let (a, _) = with_phone(mac, addr);
    assert_eq!(ask(&a, SUMMARY, &AtomicBool::new(false)), Waited::Deny);
}

/// Review of #6771: through `WithPhone`, both reviewed-call tools reach the
/// phone with the code masked, and the Mac dialog shows it whole and is
/// asked exactly as the link asked (`session` false for both; see
/// `rules::session_key` and link_tests' `reviewed_calls_never_offer_allow_for_session`).
#[test]
fn a_reviewed_call_reaches_the_phone_masked_and_the_mac_whole() {
    let code = code();
    for (tool, key) in [
        ("run_reviewed_call", "grant"),
        ("approve_reviewed_call", "approval"),
    ] {
        let (addr, seen) = helper(Stand::Reply(
            Duration::from_millis(50),
            200,
            r#"{"decision":"allow"}"#,
        ));
        let mac = FakeMac::new(None);
        let (a, _) = with_phone(mac.clone(), addr);
        let mut args = json!({});
        args[key] = json!(code);
        let summary = summarize(tool, &args);
        let got = a.ask_call(
            tool,
            &args,
            &summary,
            false,
            Duration::from_secs(8),
            &AtomicBool::new(false),
        );
        assert_eq!(got, Waited::Allow, "{tool}");
        let req = seen.recv_timeout(Duration::from_secs(5)).unwrap().request;
        assert!(!req.contains("Zg9"), "the code reached the phone: {req}");
        let body: Value = serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert_eq!(body["tool_name"], tool);
        assert_eq!(
            body["tool_input"]["request"],
            summary.replace(&code, "\u{2026}wxyz")
        );
        assert_eq!(mac.asked.lock().unwrap().as_slice(), [(summary, false)]);
    }
}

/// The phone path passes "Allow for session" through to the Mac dialog as it
/// was asked, so the link's choice (never for the reviewed-call tools) is
/// what the person sees.
#[test]
fn the_mac_dialog_is_asked_with_the_links_session_choice() {
    for session in [true, false] {
        let (addr, _seen) = helper(Stand::Hold);
        let mac = FakeMac::new(Some((Duration::from_millis(10), Waited::Allow)));
        let (a, _) = with_phone(mac.clone(), addr);
        let got = a.ask_call(
            "start_process",
            &json!({"command": "ls -la"}),
            SUMMARY,
            session,
            Duration::from_secs(8),
            &AtomicBool::new(false),
        );
        assert_eq!(got, Waited::Allow);
        assert_eq!(
            mac.asked.lock().unwrap().as_slice(),
            [(SUMMARY.to_string(), session)]
        );
    }
}

#[test]
fn a_reviewed_call_whose_code_cannot_be_masked_is_not_sent() {
    let (addr, seen) = helper(Stand::Hold);
    let mac = FakeMac::new(Some((Duration::from_millis(10), Waited::Allow)));
    let (a, _) = with_phone(mac.clone(), addr);
    // The code under another name: its dialog would show it whole.
    let args = json!({"grant": code()});
    let summary = summarize("approve_reviewed_call", &args);
    let got = a.ask_call(
        "approve_reviewed_call",
        &args,
        &summary,
        false,
        Duration::from_secs(8),
        &AtomicBool::new(false),
    );
    assert_eq!(got, Waited::Allow);
    assert!(seen.recv_timeout(Duration::from_millis(300)).is_err());
    assert_eq!(mac.asked.lock().unwrap().as_slice(), [(summary, false)]);
}
