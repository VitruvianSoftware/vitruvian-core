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

use super::*;
use crate::secrets::FileSecrets;
use crate::state::{save_tokens, test_dir, Tokens};
use std::sync::Mutex;
use std::time::Duration;

/// Every name an agent might try to change vrelay with. None of them is
/// one of vrelay's tools, so none is listed or run.
const WRITE_LIKE: &[&str] = &[
    "vrelay_update",
    "vrelay_install",
    "vrelay_reload",
    "vrelay_restart",
    "vrelay_stop",
    "vrelay_pause",
    "vrelay_resume",
    "vrelay_login",
    "vrelay_logout",
    "vrelay_set_rules",
    "vrelay_edit_rules",
    "vrelay_write_rules",
    "vrelay_courier_connect",
    "vrelay_courier_disconnect",
    "vrelay_agents_install",
    "vrelay_",
    "vrelay_STATUS",
    "vrelay_status ",
    "vrelay_vrelay_status",
];

/// The other side: lists `names` and records each call.
#[derive(Default)]
struct Inner {
    names: Vec<String>,
    calls: Mutex<Vec<String>>,
}

impl Tools for Inner {
    async fn list(&self) -> Vec<ToolDef> {
        self.names
            .iter()
            .map(|n| ToolDef {
                name: n.clone(),
                description: String::new(),
                input_schema: json!({"type": "object"}),
                ..Default::default()
            })
            .collect()
    }
    fn call(
        &self,
        tool: &str,
        _: Value,
        _: Instant,
        _: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        self.calls.lock().unwrap().push(tool.to_string());
        async { Some(BridgeOutput::error("inner")) }
    }
}

fn diag(name: &str) -> (Arc<Diagnostics>, PathBuf) {
    let dir = test_dir(name);
    std::fs::create_dir_all(&dir).unwrap();
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let d = Diagnostics {
        dir: dir.clone(),
        log_dir: logs,
        store: Arc::new(FileSecrets::new(&dir)),
        clock: Arc::new(|| 1000),
    };
    (Arc::new(d), dir)
}

fn with(names: &[&str], d: Arc<Diagnostics>) -> (WithDiagnostics<Inner>, Arc<Inner>) {
    let inner = Arc::new(Inner {
        names: names.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    });
    (WithDiagnostics::new(inner.clone(), d), inner)
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn call(w: &WithDiagnostics<Inner>, tool: &str, args: Value) -> Option<BridgeOutput> {
    let soon = Instant::now() + Duration::from_secs(10);
    rt().block_on(w.call(tool, args, soon, Arc::new(|| true)))
}

fn text(out: &BridgeOutput) -> String {
    out.content[0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn lists_the_three_read_tools_after_the_others() {
    let (d, _) = diag("diag-list");
    // An inner tool that takes the prefix is left out, not routed here.
    let (w, _) = with(&["read_file", "courier_search", "vrelay_update"], d);
    let names: Vec<String> = rt()
        .block_on(w.list())
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(
        names,
        vec![
            "read_file",
            "courier_search",
            "vrelay_status",
            "vrelay_version",
            "vrelay_log_tail"
        ]
    );
    for t in tool_defs() {
        assert!(t.description.contains("read only"), "{}", t.name);
    }
}

#[test]
fn refuses_write_like_names_without_reaching_anything() {
    let (d, _) = diag("diag-refuse");
    let (w, inner) = with(&["read_file"], d);
    let listed: Vec<String> = rt()
        .block_on(w.list())
        .into_iter()
        .map(|t| t.name)
        .collect();
    // The list check refuses them before the call goes any further (it
    // never even asks whether the call is still wanted).
    let asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let a = asked.clone();
    let wanted: StillWanted = Arc::new(move || {
        a.store(true, std::sync::atomic::Ordering::SeqCst);
        true
    });
    let soon = Instant::now() + Duration::from_secs(10);
    let rt = rt();
    for name in WRITE_LIKE {
        assert!(!is_allowed(name), "{name}");
        assert!(!listed.iter().any(|l| l == name), "{name} was listed");
        let out = rt
            .block_on(w.call(name, json!({}), soon, wanted.clone()))
            .expect("an answer");
        assert!(out.is_error, "{name} ran");
        assert!(text(&out).contains("read only"), "{name}: {}", text(&out));
    }
    assert!(
        !asked.load(std::sync::atomic::Ordering::SeqCst),
        "a write-like name got past the list check"
    );
    assert!(
        inner.calls.lock().unwrap().is_empty(),
        "the other side was called"
    );
}

#[test]
fn other_tools_pass_through() {
    let (d, _) = diag("diag-pass");
    let (w, inner) = with(&["read_file"], d);
    assert_eq!(text(&call(&w, "read_file", json!({})).unwrap()), "inner");
    assert_eq!(*inner.calls.lock().unwrap(), vec!["read_file".to_string()]);
}

#[test]
fn a_call_no_longer_wanted_does_not_run() {
    let (d, _) = diag("diag-unwanted");
    let (w, _) = with(&[], d);
    let soon = Instant::now() + Duration::from_secs(10);
    let out = rt().block_on(w.call(VERSION, json!({}), soon, Arc::new(|| false)));
    assert!(out.is_none());
}

#[test]
fn version_is_this_build() {
    let (d, _) = diag("diag-version");
    let (w, _) = with(&[], d);
    let out = call(&w, VERSION, json!({})).unwrap();
    assert!(!out.is_error);
    assert!(
        text(&out).starts_with(&format!("vrelay {}\n", crate::version::VERSION)),
        "{}",
        text(&out)
    );
}

#[test]
fn status_is_what_vrelay_status_shows_and_hides_tokens() {
    let (d, dir) = diag("diag-status");
    // Put together here so no key-shaped literal sits in the source.
    let fake = |kind: &str| format!("{kind}-SECRET-{}", "0123456789");
    save_tokens(
        &dir,
        &Tokens {
            access_token: fake("acc"),
            refresh_token: Some(fake("ref")),
            expires_at_unix: 9,
        },
    )
    .unwrap();
    // A status file that (wrongly) carries a token in its reason.
    crate::state::write_private(
        &crate::state::status_path(&dir),
        br#"{"state":"waiting_for_sign_in","updated_unix":999,"reason":"refresh failed for ref-SECRET-0123456789"}"#,
    )
    .unwrap();
    let (w, _) = with(&[], d.clone());
    let out = text(&call(&w, STATUS, json!({})).unwrap());
    assert_eq!(
        out,
        crate::redact::redact(
            &crate::status::render_for(&dir, 1000, &crate::status::sign_in_state(&*d.store)),
            &d.saved_secrets()
        )
    );
    assert!(out.contains("Sign-in:  signed in"), "{out}");
    assert!(out.contains("Link:     waiting for sign-in"), "{out}");
    assert!(!out.contains("SECRET"), "{out}");
}

#[test]
fn log_tail_is_capped_redacted_and_changes_nothing() {
    let (d, dir) = diag("diag-tail");
    let files = FileSecrets::new(&dir);
    files
        .set(COURIER_TOKEN, b"vct-saved-courier-token")
        .unwrap();
    files.set(DEVICE_KEY, &[0x5a; 32]).unwrap();
    let key_hex = "5a".repeat(32);
    let log = d.log_dir.join(AGENT_LOG);
    let mut body = String::new();
    for i in 0..3000 {
        body.push_str(&format!("vrelay: line {i}\n"));
    }
    body.push_str("vrelay: courier started with vct-saved-courier-token\n");
    body.push_str(&format!("vrelay: key {key_hex}\n"));
    body.push_str("vrelay: header Authorization: Bearer abcdefghijklmnop\n");
    std::fs::write(&log, &body).unwrap();
    let before = std::fs::read(&log).unwrap();
    let (w, _) = with(&[], d);

    let out = text(&call(&w, LOG_TAIL, json!({"lines": 5})).unwrap());
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 6, "{out}");
    assert!(
        lines[0].starts_with("Last 5 line(s) of vrelay.log"),
        "{out}"
    );
    assert_eq!(lines[1], "vrelay: line 2998");
    assert_eq!(
        lines[3],
        format!("vrelay: courier started with {}", crate::redact::MARK)
    );
    assert_eq!(lines[4], format!("vrelay: key {}", crate::redact::MARK));
    assert_eq!(
        lines[5],
        format!("vrelay: header Authorization: {}", crate::redact::MARK)
    );
    assert!(
        !out.contains("vct-saved") && !out.contains(&key_hex),
        "{out}"
    );

    // The default, and the maximum: never past MAX_LINES.
    let out = text(&call(&w, LOG_TAIL, json!({})).unwrap());
    assert_eq!(out.lines().count() as u64, DEFAULT_LINES + 1);
    let out = text(&call(&w, LOG_TAIL, json!({"lines": MAX_LINES})).unwrap());
    assert!(out.lines().count() as u64 <= MAX_LINES + 1);
    // Out of range or not a number: refused.
    for bad in [
        json!({"lines": 0}),
        json!({"lines": MAX_LINES + 1}),
        json!({"lines": "9"}),
    ] {
        let o = call(&w, LOG_TAIL, bad.clone()).unwrap();
        assert!(o.is_error, "{bad}");
    }
    assert_eq!(std::fs::read(&log).unwrap(), before, "the log was changed");
}

#[test]
fn log_tail_reads_only_the_end_of_a_big_log() {
    let (d, _) = diag("diag-big");
    let log = d.log_dir.join(AGENT_LOG);
    // 2 MiB of one long line, then a short last line.
    let mut body = "x".repeat(2 * 1024 * 1024);
    body.push_str("\nlast line\n");
    std::fs::write(&log, &body).unwrap();
    let out = tail(&log, MAX_LINES);
    assert!(out.len() < MAX_BYTES as usize, "{}", out.len());
    assert!(out.ends_with("last line\n"), "{out}");
}

#[test]
fn log_tail_without_a_log_says_so() {
    let (d, _) = diag("diag-nolog");
    let (w, _) = with(&[], d);
    let out = call(&w, LOG_TAIL, json!({})).unwrap();
    assert!(!out.is_error);
    assert!(text(&out).contains("does not exist yet"), "{}", text(&out));
}

#[test]
fn the_tools_take_no_paths() {
    // Nothing a caller passes can point a tool at another file.
    for t in tool_defs() {
        let props = t.input_schema["properties"].as_object().unwrap();
        for k in props.keys() {
            assert_eq!(k, "lines", "{}", t.name);
        }
        assert_eq!(t.input_schema["additionalProperties"], json!(false));
    }
}

#[test]
fn run_itself_refuses_anything_not_on_the_list() {
    // The second layer: called directly, run refuses too.
    let (d, _) = diag("diag-run-refuse");
    for name in WRITE_LIKE {
        let out = d.run(name, &json!({}));
        assert!(out.is_error, "{name} ran");
        assert!(text(&out).contains("not available"), "{name}");
    }
}
