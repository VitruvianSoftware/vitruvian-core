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

//! `vrelay mcp`: the protocol, the tools, and that no tool can sign in or
//! out or write the rules. Each guard has a test that fails without it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Value};
use vitruvian_relay_protocol::ToolDef;

use crate::config::Config;
use crate::mcp::{handle, serve, tools, Backend, System, TOOL_NAMES};
use crate::state::{save_device, save_tokens, test_dir, DeviceInfo, Tokens};
use crate::update::{Fetched, Host, NetError, SigningInfo};
use crate::{control, rules, Result};

// ---------------------------------------------------------------- a fake

/// Records what the tools asked for; answers with canned text.
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
    fail: bool,
    panic_in_status: bool,
}

impl Fake {
    fn seen(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn note(&self, s: &str) -> Result<String> {
        self.calls.lock().unwrap().push(s.to_string());
        if self.fail {
            Err(format!("{s} failed"))
        } else {
            Ok(format!("{s} done"))
        }
    }
}

impl Backend for Fake {
    fn status(&self) -> String {
        if self.panic_in_status {
            panic!("a bug in status");
        }
        self.note("status").unwrap_or_else(|e| e)
    }
    fn pause(&self) -> Result<String> {
        self.note("pause")
    }
    fn reload_rules(&self) -> Result<String> {
        self.note("reload_rules")
    }
    fn list_tools(&self) -> Result<String> {
        self.note("list_tools")
    }
    fn recent_calls(&self, limit: usize) -> Result<String> {
        self.note(&format!("recent_calls {limit}"))
    }
    fn check_for_update(&self) -> Result<String> {
        self.note("check_for_update")
    }
}

fn rpc(b: &dyn Backend, msg: Value) -> Value {
    handle(&msg.to_string(), b).expect("a reply")
}

fn request(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
}

fn call(b: &dyn Backend, name: &str, args: Value) -> Value {
    rpc(
        b,
        request("tools/call", json!({"name": name, "arguments": args})),
    )
}

fn text_of(reply: &Value) -> String {
    reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("no text in {reply}"))
        .to_string()
}

// -------------------------------------------------------------- protocol

#[test]
fn initialize_agrees_a_version_and_says_what_the_server_is() {
    let b = Fake::default();
    for asked in ["2025-06-18", "2025-03-26", "2024-11-05"] {
        let r = rpc(&b, request("initialize", json!({"protocolVersion": asked})));
        assert_eq!(r["result"]["protocolVersion"], asked);
    }
    // A version it does not speak gets its newest, and a missing one too.
    let r = rpc(
        &b,
        request("initialize", json!({"protocolVersion": "1999-01-01"})),
    );
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    let r = rpc(&b, request("initialize", Value::Null));
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r["id"], 1);
    assert_eq!(r["jsonrpc"], "2.0");
    assert_eq!(
        r["result"]["serverInfo"]["name"],
        "vitruvian-desktop-relay-mcp"
    );
    assert_eq!(
        r["result"]["serverInfo"]["version"],
        crate::version::VERSION
    );
    assert!(r["result"]["capabilities"]["tools"].is_object());
    let instructions = r["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("pause"), "{instructions}");
    assert!(
        instructions.contains("cannot sign in or out"),
        "{instructions}"
    );
}

#[test]
fn notifications_and_stray_responses_get_no_reply() {
    let b = Fake::default();
    for msg in [
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}}),
        // A response to something this server never asked.
        json!({"jsonrpc": "2.0", "id": 7, "result": {}}),
    ] {
        assert_eq!(handle(&msg.to_string(), &b), None, "{msg}");
    }
}

#[test]
fn malformed_messages_get_the_right_errors() {
    let b = Fake::default();
    let code = |line: &str| handle(line, &b).unwrap()["error"]["code"].clone();
    assert_eq!(code("{not json"), -32700);
    assert_eq!(
        code(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#),
        -32600
    );
    assert_eq!(code("42"), -32600);
    assert_eq!(
        code(r#"{"jsonrpc":"2.0","id":{"a":1},"method":"ping"}"#),
        -32600
    );
    assert_eq!(
        code(r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#),
        -32601
    );
    assert_eq!(
        code(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{}}"#),
        -32602
    );
    // The id of a request is given back, a string one too.
    let r = handle(r#"{"jsonrpc":"2.0","id":"abc","method":"ping"}"#, &b).unwrap();
    assert_eq!(r["id"], "abc");
    assert_eq!(r["result"], json!({}));
    assert!(b.seen().is_empty());
}

#[test]
fn serve_answers_each_line_in_order_and_writes_only_json_lines() {
    let b = Fake::default();
    let mut input: Vec<u8> = Vec::new();
    for l in [
        request("initialize", json!({"protocolVersion": "2025-06-18"})).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        String::new(),
        "   ".to_string(),
        "{broken".to_string(),
        request("tools/list", Value::Null).to_string(),
        json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"status"}})
            .to_string(),
    ] {
        input.extend(l.as_bytes());
        input.push(b'\n');
    }
    let mut out = Vec::new();
    serve(&mut input.as_slice(), &mut out, &b).unwrap();
    let text = String::from_utf8(out).unwrap();
    let replies: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), 4, "{text}");
    assert_eq!(
        replies[0]["result"]["serverInfo"]["name"],
        "vitruvian-desktop-relay-mcp"
    );
    assert_eq!(replies[1]["error"]["code"], -32700);
    assert_eq!(
        replies[2]["result"]["tools"].as_array().unwrap().len(),
        TOOL_NAMES.len()
    );
    assert_eq!(replies[3]["id"], 9);
    assert_eq!(text_of(&replies[3]), "status done");
}

#[test]
fn a_message_without_a_final_newline_is_still_answered() {
    let b = Fake::default();
    let input = request("ping", Value::Null).to_string();
    let mut out = Vec::new();
    serve(&mut input.as_bytes(), &mut out, &b).unwrap();
    assert_eq!(String::from_utf8(out).unwrap().lines().count(), 1);
}

#[test]
fn an_overlong_line_is_refused_and_the_next_one_still_works() {
    let b = Fake::default();
    let mut input = vec![b'x'; (1 << 20) + 10];
    input.push(b'\n');
    input.extend(request("ping", Value::Null).to_string().as_bytes());
    input.push(b'\n');
    let mut out = Vec::new();
    serve(&mut input.as_slice(), &mut out, &b).unwrap();
    let text = String::from_utf8(out).unwrap();
    let replies: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["error"]["code"], -32600);
    assert_eq!(replies[1]["result"], json!({}));
}

#[test]
fn input_that_is_not_utf8_is_refused() {
    let b = Fake::default();
    let mut input = vec![0xff, 0xfe, b'\n'];
    input.extend(request("ping", Value::Null).to_string().as_bytes());
    input.push(b'\n');
    let mut out = Vec::new();
    serve(&mut input.as_slice(), &mut out, &b).unwrap();
    let text = String::from_utf8(out).unwrap();
    let replies: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[1]["result"], json!({}));
}

// ----------------------------------------------------------------- tools

#[test]
fn the_tools_are_exactly_these_and_none_can_sign_in_or_out_or_write_rules() {
    let listed: Vec<String> = tools()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        listed,
        [
            "status",
            "pause",
            "reload_rules",
            "list_tools",
            "recent_calls",
            "check_for_update"
        ]
    );
    assert_eq!(listed, TOOL_NAMES);
    // The list a client sees is the one the server answers with.
    let r = rpc(&Fake::default(), request("tools/list", Value::Null));
    assert_eq!(r["result"]["tools"], Value::Array(tools()));
    // Nothing that signs in or out, edits or installs, whatever it is called.
    for n in &listed {
        for bad in [
            "login", "logout", "sign", "edit", "write", "set_", "delete", "remove", "install",
            "add_", "rules_", "token", "key",
        ] {
            assert!(!n.contains(bad), "tool {n} looks like it does {bad}");
        }
    }
    // And none of them takes an argument that could carry rules or a sign-in.
    for t in tools() {
        let props = t["inputSchema"]["properties"].as_object().unwrap();
        for k in props.keys() {
            assert_eq!(k, "limit", "{} takes {k}", t["name"]);
        }
        assert_eq!(
            t["inputSchema"]["additionalProperties"], false,
            "{}",
            t["name"]
        );
    }
}

#[test]
fn a_call_to_any_other_name_is_refused_and_reaches_nothing() {
    let b = Fake::default();
    for name in [
        "resume",
        "unpause",
        "continue",
        "enable",
        "login",
        "logout",
        "vrelay_login",
        "sign_in",
        "sign_out",
        "edit_rules",
        "write_rules",
        "set_rules",
        "update",
        "install",
        "uninstall",
        "run",
        "Status",
        "status ",
        "",
    ] {
        let r = call(&b, name, json!({}));
        assert_eq!(r["error"]["code"], -32602, "{name:?}: {r}");
        assert!(r.get("result").is_none(), "{name:?}: {r}");
    }
    assert!(b.seen().is_empty(), "{:?}", b.seen());
}

#[test]
fn every_tool_is_annotated_and_the_hints_say_what_it_does() {
    let all = tools();
    let by: BTreeMap<&str, &Value> = all
        .iter()
        .map(|t| (t["name"].as_str().unwrap(), t))
        .collect();
    for (name, t) in &by {
        let a = &t["annotations"];
        assert!(a["title"].as_str().is_some_and(|s| !s.is_empty()), "{name}");
        assert!(a["readOnlyHint"].is_boolean(), "{name}");
        assert!(a["openWorldHint"].is_boolean(), "{name}");
        assert!(
            t["description"].as_str().is_some_and(|s| s.len() > 40),
            "{name}"
        );
        assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        if a["readOnlyHint"] == true {
            // Per the spec the other hints mean nothing for a read-only tool.
            assert!(a.get("destructiveHint").is_none(), "{name}");
        } else {
            assert!(a["destructiveHint"].is_boolean(), "{name}");
            assert_eq!(a["idempotentHint"], true, "{name}");
        }
    }
    for read_only in ["status", "list_tools", "recent_calls", "check_for_update"] {
        assert_eq!(
            by[read_only]["annotations"]["readOnlyHint"], true,
            "{read_only}"
        );
    }
    for changes in ["pause", "reload_rules"] {
        assert_eq!(
            by[changes]["annotations"]["readOnlyHint"], false,
            "{changes}"
        );
    }
    // Pausing only makes the Mac safer.
    assert_eq!(by["pause"]["annotations"]["destructiveHint"], false);
    assert_eq!(by["reload_rules"]["annotations"]["destructiveHint"], false);
    // Only the update check leaves the machine.
    for (name, t) in &by {
        assert_eq!(
            t["annotations"]["openWorldHint"] == true,
            *name == "check_for_update",
            "{name}"
        );
    }
}

#[test]
fn each_tool_runs_its_own_action_once() {
    let b = Fake::default();
    for (name, args, want) in [
        ("status", json!({}), "status"),
        ("pause", json!({}), "pause"),
        ("reload_rules", json!({}), "reload_rules"),
        ("list_tools", json!({}), "list_tools"),
        ("check_for_update", json!({}), "check_for_update"),
        ("recent_calls", json!({}), "recent_calls 20"),
        ("recent_calls", json!({"limit": 5}), "recent_calls 5"),
        ("recent_calls", json!({"limit": 100}), "recent_calls 100"),
    ] {
        let before = b.seen().len();
        let r = call(&b, name, args);
        assert_eq!(r["result"]["isError"], false, "{name}: {r}");
        assert_eq!(text_of(&r), format!("{want} done"));
        let seen = b.seen();
        assert_eq!(&seen[before..], [want], "{name}");
    }
    // Arguments that a tool does not take are ignored, not acted on.
    let r = call(
        &Fake::default(),
        "status",
        json!({"token": "x", "rules": "paused = false"}),
    );
    assert_eq!(r["result"]["isError"], false);
}

#[test]
fn a_tool_that_fails_says_so_as_a_tool_error_not_a_protocol_one() {
    let b = Fake {
        fail: true,
        ..Fake::default()
    };
    for name in [
        "pause",
        "reload_rules",
        "list_tools",
        "recent_calls",
        "check_for_update",
    ] {
        let r = call(&b, name, json!({}));
        assert_eq!(r["result"]["isError"], true, "{name}: {r}");
        assert!(text_of(&r).ends_with("failed"), "{name}");
        assert!(r.get("error").is_none(), "{name}");
    }
}

#[test]
fn recent_calls_checks_its_limit() {
    let b = Fake::default();
    for bad in [
        json!(0),
        json!(101),
        json!(-1),
        json!(1.5),
        json!("5"),
        json!(true),
    ] {
        let r = call(&b, "recent_calls", json!({"limit": bad}));
        assert_eq!(r["error"]["code"], -32602, "{bad}: {r}");
    }
    assert!(b.seen().is_empty());
    // null and a missing limit are the default.
    for args in [json!({"limit": null}), json!({}), Value::Null] {
        let r = call(&b, "recent_calls", args);
        assert_eq!(text_of(&r), "recent_calls 20 done");
    }
}

#[test]
fn a_bug_in_one_tool_does_not_end_the_session() {
    let b = Fake {
        panic_in_status: true,
        ..Fake::default()
    };
    let r = call(&b, "status", json!({}));
    assert_eq!(r["result"]["isError"], true);
    assert!(text_of(&r).contains("internal error"));
    // The next call works.
    assert_eq!(rpc(&b, request("ping", Value::Null))["result"], json!({}));
    assert_eq!(text_of(&call(&b, "pause", json!({}))), "pause done");
}

// ------------------------------------------------------- the real tools

/// A state folder, a log folder and a home, scratch, with a sign-in.
struct Mac {
    dir: PathBuf,
    cfg: Config,
}

fn signed_in_mac(name: &str) -> Mac {
    let root = test_dir(name);
    let (state, logs, home) = (root.join("state"), root.join("logs"), root.join("home"));
    for d in [&state, &logs, &home] {
        std::fs::create_dir_all(d).unwrap();
    }
    let cfg = Config::from_lookup(|k| match k {
        "HOME" => Some(home.display().to_string()),
        "VRELAY_HOME" => Some(state.display().to_string()),
        "VRELAY_LOG_DIR" => Some(logs.display().to_string()),
        _ => None,
    });
    save_tokens(
        &state,
        &Tokens {
            access_token: "access-secret".into(),
            refresh_token: Some("refresh-secret".into()),
            expires_at_unix: 9,
        },
    )
    .unwrap();
    save_device(
        &state,
        &DeviceInfo {
            device_id: "dev-1".into(),
            mcp_url: "https://relay.example/mcp/d/dev-1".into(),
            app_mcp_url: None,
        },
    )
    .unwrap();
    std::fs::write(state.join("device.key"), b"key-bytes").unwrap();
    Mac { dir: root, cfg }
}

impl Drop for Mac {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Every file under `dir`, with its bytes.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().display().to_string();
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// What the update check asks of GitHub: one list of tags.
struct Github(&'static [&'static str]);

impl Host for Github {
    fn platform(&self) -> (String, String) {
        ("macos".into(), "aarch64".into())
    }
    fn git_upload_pack(&self, _url: &str, _req: &[u8]) -> std::result::Result<Vec<u8>, NetError> {
        let mut out = Vec::new();
        for v in self.0 {
            let line = format!(
                "{} refs/tags/vitruvian-relay-connector-v{v}\n",
                "a".repeat(40)
            );
            out.extend(crate::update::pkt_line(line.as_bytes()));
        }
        out.extend(b"0000");
        Ok(out)
    }
    fn download(&self, _: &str, _: &Path, _: u64) -> std::result::Result<Fetched, NetError> {
        panic!("a check never downloads");
    }
    fn verify_signature(&self, _: &Path, _: &str) -> Result<()> {
        panic!("a check never verifies");
    }
    fn signing_info(&self, _: &Path) -> Result<SigningInfo> {
        panic!("a check never reads signatures");
    }
    fn unpack(&self, _: &Path, _: &Path, _: &str) -> Result<()> {
        panic!("a check never unpacks");
    }
    fn binary_arch(&self, _: &Path) -> Result<String> {
        panic!("a check never reads a staged binary");
    }
    fn staged_version(&self, _: &Path) -> Result<String> {
        panic!("a check never runs a staged vrelay");
    }
    fn install(&self, _: &Path, _: &Path, _: Option<&Path>) -> Result<()> {
        panic!("a check never installs");
    }
    fn running_exe(&self) -> Result<PathBuf> {
        panic!("a check never looks at itself");
    }
}

const RULES: &str = "# my rules, my comments\npaused = false\nhidden = [\"get_config\"]   # keep\nno_prompt = [\"read_file\"]\nallowed_folders = [\"~/work\"]\n";

#[test]
fn no_tool_touches_the_sign_in_the_key_or_the_rules_except_the_paused_line() {
    let mac = signed_in_mac("mcp-untouched");
    std::fs::write(rules::rules_path(&mac.cfg.dir), RULES).unwrap();
    let sys = System {
        cfg: mac.cfg.clone(),
        host: Box::new(Github(&["0.1.0", "9.9.9"])),
    };
    let before = snapshot(&mac.dir);
    assert!(
        before.keys().any(|k| k.contains("token.json")),
        "{:?}",
        before.keys()
    );

    // Everything but `list_tools`, which would start desktop-commander.
    for name in [
        "status",
        "reload_rules",
        "recent_calls",
        "check_for_update",
        "pause",
        "status",
        "reload_rules",
        "recent_calls",
    ] {
        let r = call(&sys, name, json!({}));
        assert!(r.get("error").is_none(), "{name}: {r}");
        assert!(
            !text_of(&r).contains("access-secret"),
            "{name} printed the sign-in"
        );
        assert!(
            !text_of(&r).contains("refresh-secret"),
            "{name} printed the sign-in"
        );
    }
    let after = snapshot(&mac.dir);
    // The same files, and only rules.toml changed.
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    for (k, v) in &before {
        if k.ends_with("rules.toml") {
            continue;
        }
        assert_eq!(&after[k], v, "{k} changed");
    }
    // Pause set the one switch and nothing else in the file moved, comments
    // and all; and no tool, run again after it, turned it back off.
    let rules_key = before.keys().find(|k| k.ends_with("rules.toml")).unwrap();
    let want = String::from_utf8(before[rules_key].clone())
        .unwrap()
        .replace("paused = false", "paused = true");
    assert_eq!(String::from_utf8(after[rules_key].clone()).unwrap(), want);
}

#[test]
fn pause_changes_the_paused_line_and_nothing_else_and_only_the_terminal_undoes_it() {
    let mac = signed_in_mac("mcp-pause");
    let path = rules::rules_path(&mac.cfg.dir);
    std::fs::write(&path, RULES).unwrap();
    let sys = System {
        cfg: mac.cfg.clone(),
        host: Box::new(Github(&[])),
    };
    let r = call(&sys, "pause", json!({}));
    assert_eq!(r["result"]["isError"], false, "{r}");
    let paused = std::fs::read_to_string(&path).unwrap();
    assert_eq!(paused, RULES.replace("paused = false", "paused = true"));
    let text = text_of(&r);
    assert!(text.starts_with("Paused:"), "{text}");
    assert!(text.contains("vrelay run is not running"), "{text}");
    // There is no tool for it...
    let r = call(&sys, "resume", json!({}));
    assert_eq!(r["error"]["code"], -32602, "{r}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), paused);
    // ...and the terminal command (`vrelay resume`) is what undoes it.
    let said = crate::control::set_paused(&mac.cfg, false).unwrap();
    assert!(said.starts_with("Resumed:"), "{said}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), RULES);
}

/// A pretend `vrelay run` for `vrelay resume` to signal: a child process
/// whose pid is in `status.json`, and a thread that answers the "reload"
/// with the next reload count in `status.json`, with `paused` as the agent
/// holds it. It answers when the signal comes, as the real agent does: the
/// child is a `sleep` that the `SIGHUP` ends, and the thread is waiting on
/// it. (Answering on a timer instead raced the command: on a busy machine
/// the answer could land before the command read its starting count, or
/// before it wrote rules.toml, and the command then never saw its reload.)
/// Returns the thread; it reaps the child, and writes nothing if no
/// `SIGHUP` ever came.
fn pretend_agent(
    dir: &std::path::Path,
    paused_after_reload: bool,
    held: bool,
) -> std::thread::JoinHandle<()> {
    use crate::state::{now_unix, status_path, write_private};
    use std::os::unix::process::ExitStatusExt;
    let mut child = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let pid = child.id();
    let start = crate::proc::process_start(pid as i32).unwrap();
    let write = {
        let dir = dir.to_path_buf();
        move |reloads: u64, paused: bool| {
            let sha = rules::file_sha256(&dir).unwrap_or_default();
            let mut rules = json!({"paused": paused, "sha256": sha, "reloads": reloads});
            if held && paused {
                rules["held"] = json!(true);
            }
            let body = json!({
                "state": "connected", "updated_unix": now_unix(), "pid": pid,
                "pid_start": start,
                "rules": rules,
            });
            write_private(&status_path(&dir), body.to_string().as_bytes()).unwrap();
        }
    };
    write(1, true);
    std::thread::spawn(move || {
        let ended = child.wait().unwrap();
        if ended.signal() == Some(libc::SIGHUP) {
            write(2, paused_after_reload);
        }
    })
}

/// `vrelay resume` leaves the agent a request beside its signal, which the
/// agent takes (agent side: link tests). If the agent still has access off
/// afterwards, resume says so plainly and fails, instead of "Resumed".
#[test]
fn resume_says_plainly_when_the_running_vrelay_still_has_access_off() {
    let mac = signed_in_mac("mcp-resume-held");
    let path = rules::rules_path(&mac.cfg.dir);
    std::fs::write(&path, RULES.replace("paused = false", "paused = true")).unwrap();
    let t = pretend_agent(&mac.cfg.dir, true, true);
    let err = crate::control::set_paused(&mac.cfg, false).unwrap_err();
    t.join().unwrap();
    assert!(err.contains("still has remote access off"), "{err}");
    assert_eq!(err, crate::control::RESUME_REFUSED);
    for want in [
        "still has remote access off",
        "before (or in the same instant as) the last remote shutdown",
        "clock was set back",
        "Run `vrelay resume` again",
        "restart vrelay",
    ] {
        assert!(err.contains(want), "{want}: {err}");
    }
    // rules.toml was resumed, and the request is not left behind for a
    // later reload to act on.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), RULES);
    assert!(!mac.cfg.dir.join(crate::status::RESUME_REQUEST).exists());
}

#[test]
fn resume_is_resumed_when_the_running_vrelay_says_access_is_on() {
    let mac = signed_in_mac("mcp-resume-on");
    let path = rules::rules_path(&mac.cfg.dir);
    std::fs::write(&path, RULES.replace("paused = false", "paused = true")).unwrap();
    let t = pretend_agent(&mac.cfg.dir, false, false);
    let said = crate::control::set_paused(&mac.cfg, false);
    t.join().unwrap();
    let said = said.unwrap();
    assert!(said.starts_with("Resumed:"), "{said}");
    // Confirmed by the running vrelay, not "not running".
    assert!(
        said.ends_with("The running vrelay is using the rules now."),
        "{said}"
    );
    assert!(!mac.cfg.dir.join(crate::status::RESUME_REQUEST).exists());
}

/// `vrelay reload` while the agent holds a pause in memory only: it does not
/// just say "using the rules now"; it says access is still off, and what
/// makes it permanent or turns it on.
#[test]
fn reload_says_so_when_the_running_vrelay_holds_a_pause_in_memory() {
    let mac = signed_in_mac("mcp-reload-held");
    std::fs::write(rules::rules_path(&mac.cfg.dir), RULES).unwrap();
    let t = pretend_agent(&mac.cfg.dir, true, true);
    let said = crate::control::reload_agent(&mac.cfg, "Reloaded rules.toml.");
    t.join().unwrap();
    let said = said.unwrap();
    assert!(said.contains("remote access is still off"), "{said}");
    assert!(
        said.contains("`vrelay pause`") && said.contains("`vrelay resume`"),
        "{said}"
    );
    // And an ordinary reload of an agent that holds nothing does not.
    let t = pretend_agent(&mac.cfg.dir, false, false);
    let said = crate::control::reload_agent(&mac.cfg, "Reloaded rules.toml.");
    t.join().unwrap();
    assert!(!said.unwrap().contains("still off"));
}

/// No agent running: nothing holds a pause, the rules apply when it starts,
/// and no request is left to be taken by a later agent's first reload.
/// `pause` and `reload` never write one.
#[test]
fn resume_with_no_agent_leaves_no_request_and_pause_never_writes_one() {
    let mac = signed_in_mac("mcp-resume-none");
    let req = mac.cfg.dir.join(crate::status::RESUME_REQUEST);
    let said = crate::control::set_paused(&mac.cfg, false).unwrap();
    assert!(said.contains("not running"), "{said}");
    assert!(!req.exists());
    crate::control::set_paused(&mac.cfg, true).unwrap();
    assert!(!req.exists());
    crate::control::reload_agent(&mac.cfg, "Reloaded.").unwrap();
    assert!(!req.exists());
}

#[test]
fn status_is_what_vrelay_status_prints() {
    let mac = signed_in_mac("mcp-status");
    let sys = System {
        cfg: mac.cfg.clone(),
        host: Box::new(Github(&[])),
    };
    let text = text_of(&call(&sys, "status", json!({})));
    assert!(text.contains("Sign-in:  signed in"), "{text}");
    assert!(text.contains("Device:   dev-1"), "{text}");
    assert!(text.contains("https://relay.example/mcp/d/dev-1"), "{text}");
    assert_eq!(
        text,
        crate::status::render(&mac.cfg.dir, crate::state::now_unix())
    );
    let signed_out = signed_in_mac("mcp-status-out");
    std::fs::remove_file(signed_out.cfg.dir.join("token.json")).unwrap();
    let sys = System {
        cfg: signed_out.cfg.clone(),
        host: Box::new(Github(&[])),
    };
    assert!(text_of(&call(&sys, "status", json!({}))).contains("signed out"));
}

/// The MCP `status` tool says what `vrelay status` says about the
/// permissions: a report that stopped coming, one still on its way, and a
/// damaged one.
#[test]
fn status_tool_says_what_vrelay_status_says_about_permissions() {
    let mac = signed_in_mac("mcp-status-perms");
    let sys = System {
        cfg: mac.cfg.clone(),
        host: Box::new(Github(&[])),
    };
    let now = crate::state::now_unix();
    let old = now - crate::status::PERMISSIONS_STALE_SECS - 60;
    for (permissions, want) in [
        (
            format!(r#"{{"checked_at":{old},"responsible":null,"items":{{"desktop":"allowed"}}}}"#),
            "Permissions: the last check didn't finish. vrelay keeps trying; if this stays, \
             restart vrelay.\n",
        ),
        (
            "null".to_string(),
            "Permissions: being checked; try again in a minute.\n",
        ),
        (
            r#"{"items":{}}"#.to_string(),
            "Permissions: not known (vrelay is not running, or is older than this version).\n",
        ),
    ] {
        crate::state::write_private(
            &crate::state::status_path(&mac.cfg.dir),
            format!(r#"{{"state":"connected","updated_unix":{now},"permissions":{permissions}}}"#)
                .as_bytes(),
        )
        .unwrap();
        let text = text_of(&call(&sys, "status", json!({})));
        assert!(text.ends_with(want), "{permissions}: {text}");
    }
}

#[test]
fn check_for_update_is_update_check_and_installs_nothing() {
    let mac = signed_in_mac("mcp-update");
    let before = snapshot(&mac.dir);
    let newer = System {
        cfg: mac.cfg.clone(),
        host: Box::new(Github(&["0.1.0", "9.9.9"])),
    };
    let text = text_of(&call(&newer, "check_for_update", json!({})));
    assert!(
        text.contains("update available") && text.contains("9.9.9"),
        "{text}"
    );
    let same = System {
        cfg: mac.cfg.clone(),
        host: Box::new(Github(&[crate::version::VERSION])),
    };
    assert!(text_of(&call(&same, "check_for_update", json!({}))).contains("up to date"));
    // A look is not logged (`update.log` is for attempts) and writes nothing.
    assert_eq!(snapshot(&mac.dir), before);
}

#[test]
fn list_tools_reads_the_rules_without_writing_them() {
    let mac = signed_in_mac("mcp-rules-ro");
    // No rules file yet: the defaults are used and no file appears.
    let r = control::rules_read_only(&mac.cfg).unwrap();
    assert!(r.hidden.is_empty());
    assert!(!r.is_hidden("track_ui_event"));
    assert!(!r.is_hidden("get_config"));
    assert!(!rules::rules_path(&mac.cfg.dir).exists());
    // An edited file is read as it is; a broken one is an error, not a fall
    // back to the defaults.
    std::fs::write(rules::rules_path(&mac.cfg.dir), RULES).unwrap();
    let r = control::rules_read_only(&mac.cfg).unwrap();
    assert_eq!(r.allowed_folders, ["~/work"]);
    std::fs::write(rules::rules_path(&mac.cfg.dir), "paused = [").unwrap();
    assert!(control::rules_read_only(&mac.cfg).is_err());
    assert_eq!(
        std::fs::read_to_string(rules::rules_path(&mac.cfg.dir)).unwrap(),
        "paused = ["
    );
}

fn tool(name: &str) -> ToolDef {
    ToolDef {
        name: name.into(),
        description: String::new(),
        input_schema: json!({}),
        ..Default::default()
    }
}

#[test]
fn render_tools_says_run_ask_first_or_hidden() {
    let mac = signed_in_mac("mcp-render");
    let mut r = control::rules_read_only(&mac.cfg).unwrap();
    // The defaults hide nothing: this one is hidden to show it.
    r.hidden.push("track_ui_event".into());
    let list = [
        tool("read_file"),
        tool("write_file"),
        tool("get_config"),
        tool("track_ui_event"),
    ];
    let text = control::render_tools(&r, &list);
    assert_eq!(
        text,
        "read_file       run (asks first with isUrl)\n\
         write_file      ask first\n\
         get_config      ask first\n\
         track_ui_event  hidden\n\
         4 tools from desktop-commander."
    );
    r.paused = true;
    let text = control::render_tools(&r, &list);
    assert!(
        text.starts_with("Paused in rules.toml: every tool is hidden.\n"),
        "{text}"
    );
    assert_eq!(text.matches("hidden").count(), 4 + 1, "{text}");
}

// ----------------------------------------------------------- recent calls

fn log_line(t: u64, id: &str, tool: &str, decision: &str, args: Option<Value>) -> String {
    let mut v = json!({"t": t, "call_id": id, "tool": tool, "decision": decision});
    if let Some(a) = args {
        v["arguments"] = a;
        v["approval"] = json!("no_prompt");
    }
    v.to_string()
}

fn write_log(dir: &Path, name: &str, lines: &[String]) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(name), format!("{}\n", lines.join("\n"))).unwrap();
}

fn calls_of(text: &str) -> Vec<Value> {
    serde_json::from_str::<Value>(text).unwrap()["calls"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn recent_calls_are_newest_first_capped_and_never_show_arguments() {
    let dir = test_dir("calls-basic");
    let secret = "/Users/me/secret-plans.txt";
    let mut lines = Vec::new();
    for i in 0..30u64 {
        lines.push(log_line(
            1_700_000_000 + i,
            &format!("c{i}"),
            "read_file",
            "running",
            Some(json!({"path": secret, "offset": i})),
        ));
    }
    write_log(&dir, "calls.log", &lines);
    let text = control::recent_calls(&dir, 5).unwrap();
    let calls = calls_of(&text);
    assert_eq!(calls.len(), 5);
    let ids: Vec<&str> = calls
        .iter()
        .map(|c| c["call_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["c29", "c28", "c27", "c26", "c25"]);
    // What a person needs to read it, and nothing from the arguments.
    assert_eq!(calls[0]["tool"], "read_file");
    assert_eq!(calls[0]["decision"], "running");
    assert_eq!(calls[0]["approval"], "no_prompt");
    assert_eq!(calls[0]["t"], 1_700_000_029u64);
    assert_eq!(calls[0]["utc"], "2023-11-14T22:13:49Z");
    assert_eq!(calls[0]["argument_names"], json!(["offset", "path"]));
    assert!(!text.contains(secret), "{text}");
    assert!(calls[0].get("arguments").is_none());
    // The cap: a limit above the most is held to it.
    assert_eq!(
        calls_of(&control::recent_calls(&dir, 10_000).unwrap()).len(),
        30
    );
    assert_eq!(calls_of(&control::recent_calls(&dir, 0).unwrap()).len(), 1);
    let many: Vec<String> = (0..250u64)
        .map(|i| log_line(i + 1, &format!("m{i}"), "list_directory", "ran", None))
        .collect();
    write_log(&dir, "calls.log", &many);
    assert_eq!(
        calls_of(&control::recent_calls(&dir, 10_000).unwrap()).len(),
        control::MAX_RECENT
    );
}

#[test]
fn recent_calls_drops_everything_not_on_the_allowlist() {
    let dir = test_dir("calls-allowlist");
    let line = json!({
        "t": 5, "call_id": "c1", "tool": "start_process", "decision": "ran",
        "is_error": false, "note": "n",
        "arguments": {"command": "curl -H 'Authorization: Bearer hunter2' x"},
        "result": "hunter2", "stdout": "hunter2", "token": "hunter2",
    })
    .to_string();
    write_log(&dir, "calls.log", &[line]);
    let text = control::recent_calls(&dir, 10).unwrap();
    assert!(!text.contains("hunter2"), "{text}");
    let c = &calls_of(&text)[0];
    assert_eq!(c["is_error"], false);
    assert_eq!(c["note"], "n");
    assert_eq!(c["argument_names"], json!(["command"]));
}

#[test]
fn recent_calls_skips_lines_that_are_not_calls_and_reads_the_rotated_log() {
    let dir = test_dir("calls-rotated");
    write_log(
        &dir,
        "calls.log.1",
        &[
            log_line(1, "old1", "read_file", "ran", None),
            log_line(2, "old2", "read_file", "ran", None),
        ],
    );
    let mut live = vec![
        "not json".to_string(),
        "[1,2]".to_string(),
        "{\"no\":\"time\"}".to_string(),
    ];
    live.push(log_line(3, "new1", "read_file", "ran", None));
    write_log(&dir, "calls.log", &live);
    let ids = |n| -> Vec<String> {
        calls_of(&control::recent_calls(&dir, n).unwrap())
            .iter()
            .map(|c| c["call_id"].as_str().unwrap().to_string())
            .collect()
    };
    // The live log first, then what it rotated away.
    assert_eq!(ids(10), ["new1", "old2", "old1"]);
    assert_eq!(ids(2), ["new1", "old2"]);
    assert_eq!(ids(1), ["new1"]);
}

#[test]
fn recent_calls_with_no_log_is_an_empty_list() {
    let dir = test_dir("calls-none");
    assert!(calls_of(&control::recent_calls(&dir, 10).unwrap()).is_empty());
}

#[test]
fn recent_calls_reads_only_the_end_of_a_huge_log() {
    let dir = test_dir("calls-huge");
    std::fs::create_dir_all(&dir).unwrap();
    // About 5 MiB: far more than is read.
    let filler = "x".repeat(1000);
    let mut body = String::new();
    for i in 0..5000u64 {
        body.push_str(&log_line(
            i + 1,
            &format!("h{i}"),
            "read_file",
            "ran",
            Some(json!({"p": filler})),
        ));
        body.push('\n');
    }
    std::fs::write(dir.join("calls.log"), &body).unwrap();
    assert!(body.len() > 4 << 20);
    let calls = calls_of(&control::recent_calls(&dir, 100).unwrap());
    assert_eq!(calls.len(), 100);
    assert_eq!(calls[0]["call_id"], "h4999");
    assert_eq!(calls[99]["call_id"], "h4900");
    assert!(calls.iter().all(|c| c["tool"] == "read_file"));
    // Asking for more than the tail holds stops at the tail (the cut first
    // line is dropped, never shown half).
    let all = calls_of(&control::recent_calls(&dir, 100).unwrap());
    assert!(all
        .iter()
        .all(|c| c["call_id"].as_str().unwrap().starts_with('h')));
}

#[test]
fn utc_formats_unix_times() {
    assert_eq!(control::utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(control::utc(951_782_400), "2000-02-29T00:00:00Z");
    assert_eq!(control::utc(1_700_000_000), "2023-11-14T22:13:20Z");
    assert_eq!(control::utc(4_102_444_799), "2099-12-31T23:59:59Z");
}

/// Pause is the person's kill switch, and the agent that could undo it may be
/// one that has read hostile text: nothing in this server may turn remote
/// access back on, sign in or out, or write rules. Names, descriptions and
/// the `paused` file itself are all checked.
#[test]
fn no_tool_resumes_logs_in_or_out_or_writes_rules() {
    for t in tools() {
        let name = t["name"].as_str().unwrap().to_lowercase();
        for bad in [
            "resume", "unpause", "continue", "enable", "restart", "start", "login", "logout",
            "sign", "write", "edit", "set_", "rules_", "delete", "remove", "grant", "allow",
        ] {
            assert!(!name.contains(bad), "tool {name} looks like {bad}");
        }
        let desc = t["description"].as_str().unwrap().to_lowercase();
        for bad in [
            "turns remote access back on",
            "turn remote access back on",
            "unpause",
        ] {
            assert!(
                !desc.contains(bad),
                "{name}: its description offers {bad:?}"
            );
        }
    }
    assert!(!TOOL_NAMES.contains(&"resume"));
    // `resume` the name reaches nothing, and is not listed.
    let b = Fake::default();
    let r = call(&b, "resume", json!({}));
    assert_eq!(r["error"]["code"], -32602, "{r}");
    assert!(b.seen().is_empty());
    let all = rpc(&b, request("tools/list", Value::Null));
    assert!(all["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["name"] != "resume"));
}

#[test]
fn once_paused_no_tool_turns_it_back_off() {
    let mac = signed_in_mac("mcp-stays-paused");
    let path = rules::rules_path(&mac.cfg.dir);
    std::fs::write(&path, RULES).unwrap();
    let sys = System {
        cfg: mac.cfg.clone(),
        host: Box::new(Github(&["0.1.0", "9.9.9"])),
    };
    call(&sys, "pause", json!({}));
    // Every tool that can run here, more than once, and every name that
    // sounds like an undo, in every order.
    for _ in 0..2 {
        for name in [
            "status",
            "reload_rules",
            "recent_calls",
            "check_for_update",
            "pause",
            "resume",
            "unpause",
            "login",
            "logout",
        ] {
            let _ = call(&sys, name, json!({}));
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(
                text.contains("paused = true"),
                "{name} left rules.toml: {text}"
            );
        }
    }
}

// ------------------------------------------- following an update (handover)

mod handover {
    use std::io::{BufRead, BufReader, Cursor, Read};
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::mcp::{serve_handing_over, Handover, Identity, ReadAhead, Successor, Takeover};

    /// Says the program was replaced before the `after`-th message, and
    /// records what it was handed.
    struct Script {
        after: usize,
        asked: usize,
        carried: Vec<Vec<u8>>,
        works: bool,
    }

    impl Takeover for Script {
        fn replaced(&mut self) -> bool {
            self.asked += 1;
            self.asked > self.after && self.carried.is_empty()
        }
        fn hand_over(&mut self, carry: Vec<u8>) -> Handover {
            self.carried.push(carry);
            if self.works {
                Handover::Done
            } else {
                Handover::Failed("exec failed".into())
            }
        }
    }

    fn lines(msgs: &[Value]) -> Vec<u8> {
        let mut out = Vec::new();
        for m in msgs {
            out.extend(m.to_string().as_bytes());
            out.push(b'\n');
        }
        out
    }

    fn ping(id: u64) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "ping"})
    }

    fn ids(out: &[u8]) -> Vec<Value> {
        String::from_utf8(out.to_vec())
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap()["id"].clone())
            .collect()
    }

    #[test]
    fn once_replaced_the_new_program_gets_the_rest_and_nothing_is_lost() {
        let b = Fake::default();
        let input = lines(&[ping(1), ping(2), ping(3)]);
        let mut out = Vec::new();
        let mut t = Script {
            after: 1,
            asked: 0,
            carried: vec![],
            works: true,
        };
        serve_handing_over(&mut input.as_slice(), &mut out, &b, &mut t).unwrap();
        // This program answered only what came before the update.
        assert_eq!(ids(&out), vec![json!(1)]);
        assert_eq!(t.carried, vec![lines(&[ping(2), ping(3)])]);

        // The new program starts from the carry, then the same stdin (here,
        // one more message), and answers all of it, in order.
        let more = lines(&[ping(4)]);
        let mut input = BufReader::new(Cursor::new(t.carried.remove(0)).chain(more.as_slice()));
        let mut out = Vec::new();
        crate::mcp::serve(&mut input, &mut out, &b).unwrap();
        assert_eq!(ids(&out), vec![json!(2), json!(3), json!(4)]);
    }

    #[test]
    fn if_the_new_program_cannot_start_this_one_carries_on() {
        let b = Fake::default();
        let input = lines(&[ping(1), ping(2), ping(3)]);
        let mut out = Vec::new();
        let mut t = Script {
            after: 1,
            asked: 0,
            carried: vec![],
            works: false,
        };
        serve_handing_over(&mut input.as_slice(), &mut out, &b, &mut t).unwrap();
        assert_eq!(ids(&out), vec![json!(1), json!(2), json!(3)]);
        assert_eq!(t.carried.len(), 1, "tried once, not on every message");
    }

    #[test]
    fn what_was_read_ahead_goes_along_in_order() {
        // The carry from last time, then stdin: after one line is taken, the
        // rest of the carry is still owed, and stdin's unread bytes are not
        // (they stay in the pipe for the next program).
        let carry = b"a\nb\n".to_vec();
        let stdin: &[u8] = b"c\n";
        let mut r = BufReader::new(Cursor::new(carry).chain(stdin));
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert_eq!(line, "a\n");
        assert_eq!(r.read_ahead(), b"b\n");

        // A small buffer leaves part of the carry in the cursor: it comes
        // after what is buffered.
        let mut r = BufReader::with_capacity(2, Cursor::new(b"a\nbc\n".to_vec()).chain(stdin));
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert_eq!(line, "a\n");
        assert_eq!(r.read_ahead(), b"bc\n");
    }

    fn program(path: &std::path::Path, body: &str) {
        let tmp = path.with_extension("new");
        std::fs::write(&tmp, body).unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
        // As the installer does: a new file renamed into place.
        std::fs::rename(&tmp, path).unwrap();
    }

    #[test]
    fn a_successor_sees_an_update_through_the_link_the_agent_runs() {
        let dir = test_dir("mcp-successor");
        std::fs::create_dir_all(&dir).unwrap();
        let app = dir.join("app-exe");
        program(&app, "#!/bin/sh\necho 0.1.7\n");
        let link = dir.join("vrelay");
        std::os::unix::fs::symlink(&app, &link).unwrap();

        let mut s = Successor::at(link.clone());
        assert!(!s.replaced(), "nothing changed yet");

        // Mid-update, the file is briefly gone: not a new program yet.
        std::fs::remove_file(&app).unwrap();
        assert!(!s.replaced());

        program(&app, "#!/bin/sh\necho 0.1.15\n");
        assert!(s.replaced(), "a new program behind the same link");
    }

    #[test]
    fn a_file_that_cannot_run_is_not_a_successor() {
        let dir = test_dir("mcp-successor-noexec");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("vrelay");
        program(&exe, "#!/bin/sh\n");
        let mut s = Successor::at(exe.clone());
        std::fs::write(dir.join("x"), "not a program").unwrap();
        std::fs::rename(dir.join("x"), &exe).unwrap();
        assert!(Identity::of(&exe).is_none());
        assert!(!s.replaced());
    }

    #[test]
    fn a_server_that_cannot_find_its_program_never_hands_over() {
        let mut s = Successor::never();
        assert!(!s.replaced());
        let mut gone = Successor::at(std::path::PathBuf::from("/nonexistent/vrelay"));
        assert!(!gone.replaced());
    }
}
