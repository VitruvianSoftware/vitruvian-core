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

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

fn built_dir() -> PathBuf {
    PathBuf::from(
        std::env::var("TOOL_FOLDER").expect("TOOL_FOLDER must point to built/vitruvian-hub"),
    )
}

fn conformance_bin() -> PathBuf {
    PathBuf::from(
        std::env::var("CONFORMANCE_BIN")
            .expect("CONFORMANCE_BIN must point to the conformance binary"),
    )
}

fn copy_dir_deref(src: &Path, dst: &Path) -> (u64, u64) {
    fs::create_dir_all(dst).expect("create dest dir");
    let mut bytes = 0u64;
    let mut count = 0u64;
    for entry in fs::read_dir(src).expect("read source dir") {
        let entry = entry.expect("dir entry");
        let dest = dst.join(entry.file_name());
        let src_path = entry.path();
        let real = fs::canonicalize(&src_path).unwrap_or_else(|_| src_path.clone());
        let meta = fs::metadata(&real).expect("metadata");
        if meta.is_dir() {
            count += 1;
            let (b, c) = copy_dir_deref(&real, &dest);
            bytes += b;
            count += c;
        } else {
            count += 1;
            bytes += meta.len();
            fs::copy(&real, &dest).expect("copy file");
        }
    }
    (bytes, count)
}

fn setup_folder(name: &str) -> (PathBuf, u64, u64) {
    let built = built_dir();
    let tmp_base = std::env::var("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let scratch = tmp_base.join(format!("scratch-{name}-{}", std::process::id()));
    let folder = scratch.join("vitruvian-hub");
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("clean old folder");
    }
    let (bytes, count) = copy_dir_deref(&built, &folder);
    let tool = folder.join("bin/tool");
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).expect("chmod bin/tool");
    (folder, bytes, count)
}

#[test]
fn test_folder_structure_and_limits() {
    let (folder, bytes, count) = setup_folder("limits");
    let tool = folder.join("bin/tool");
    let meta = fs::metadata(&tool).expect("bin/tool exists");
    assert!(
        meta.permissions().mode() & 0o111 != 0,
        "bin/tool is executable"
    );
    assert!(
        folder.join("upstream/LICENSE").is_file(),
        "upstream/LICENSE must be bundled"
    );
    assert!(
        folder.join("upstream/server/dashhub/web.py").is_file(),
        "upstream server must be bundled"
    );
    assert!(
        folder.join("upstream/web/dist/index.html").is_file(),
        "upstream web/dist must be bundled"
    );
    assert!(
        bytes < 256 * 1_048_576,
        "folder exceeds Atrium 256 MiB limit: {bytes} bytes"
    );
    assert!(
        count < 10_000,
        "folder exceeds Atrium 10,000 item limit: {count} items"
    );
}

#[test]
fn test_sdk_conformance_suite() {
    let (folder, _, _) = setup_folder("conformance");
    let bin = conformance_bin();
    let mut env: Vec<(String, String)> = std::env::vars().collect();
    env.retain(|(k, _)| k != "VITRUVIAN_HUB_LIVE");
    let mut cmd = Command::new(&bin);
    cmd.arg(&folder);
    cmd.env_clear();
    for (k, v) in &env {
        cmd.env(k, v);
    }
    cmd.env("VITRUVIAN_HUB_DRY_RUN", "1");
    let output = cmd.output().expect("run conformance binary");
    assert!(
        output.status.success(),
        "conformance failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

fn embedded_lock_sha256() -> String {
    #[cfg(target_arch = "aarch64")]
    let lock = include_str!("../../python/requirements-arm64.lock");
    #[cfg(not(target_arch = "aarch64"))]
    let lock = include_str!("../../python/requirements-x86_64.lock");

    for (bin, args) in [
        ("/usr/bin/shasum", &["-a", "256"][..]),
        ("shasum", &["-a", "256"][..]),
        ("/usr/bin/sha256sum", &[][..]),
        ("sha256sum", &[][..]),
    ] {
        if let Ok(mut child) = Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(lock.as_bytes());
            }
            if let Ok(out) = child.wait_with_output() {
                if out.status.success() {
                    if let Some(tok) = String::from_utf8_lossy(&out.stdout)
                        .split_whitespace()
                        .next()
                    {
                        if tok.len() == 64 {
                            return tok.to_string();
                        }
                    }
                }
            }
        }
    }
    panic!("could not compute sha256 of requirements.lock");
}

fn read_http_request(stream: &mut std::net::TcpStream) -> (String, String, String) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if header_end.is_none() {
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let head = String::from_utf8_lossy(&raw[..pos]);
                        for line in head.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(end) = header_end {
                    if raw.len() >= end + content_len {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    let end = header_end.unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..end]).to_string();
    let first = head.lines().next().unwrap_or("").to_string();
    let body = String::from_utf8_lossy(&raw[end..]).to_string();
    (first, head, body)
}

fn write_json_response(stream: &mut std::net::TcpStream, status: u16, body: &Value) {
    let text = body.to_string();
    let resp = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn handle_tool_request(stdin: &mut impl Write, msg: &Value) -> bool {
    if let (Some(req_id), Some(req_method)) =
        (msg.get("id"), msg.get("method").and_then(Value::as_str))
    {
        let result = match req_method {
            "storage/get" => json!({ "value": Value::Null }),
            _ => json!({}),
        };
        let reply = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": result,
        });
        writeln!(stdin, "{reply}").expect("write rpc reply");
        stdin.flush().expect("flush rpc reply");
        return true;
    }
    false
}

fn send_rpc_and_wait(
    stdin: &mut impl Write,
    stdout_rx: &std::sync::mpsc::Receiver<Value>,
    id: i64,
    method: &str,
    params: Value,
) -> Value {
    let msg = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });
    writeln!(stdin, "{msg}").expect("write rpc");
    stdin.flush().expect("flush rpc");

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let msg = match stdout_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(msg) => msg,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(e) => panic!("rpc channel closed waiting for {method} (id={id}): {e}"),
        };
        if msg.get("id").and_then(Value::as_i64) == Some(id) && msg.get("method").is_none() {
            return msg;
        }
        handle_tool_request(stdin, &msg);
    }
    panic!("timed out waiting for response to {method} (id={id})");
}

#[test]
fn test_live_phone_discovery_casting_and_hub_client_json() {
    let (folder, _, _) = setup_folder("live-phones");
    let data_dir = folder.parent().unwrap().join("ToolData-live");
    let runtime_dir = data_dir.join("runtime");
    let venv_bin = runtime_dir.join("venv/bin");
    fs::create_dir_all(&venv_bin).expect("create fake venv/bin");
    fs::create_dir_all(data_dir.join("dashhub")).expect("create dashhub dir");
    fs::write(
        runtime_dir.join("installed.sha256"),
        format!("{}\n", embedded_lock_sha256()),
    )
    .expect("write installed.sha256");

    // Mock DashHub server (admin cast/discover + /api/client/meta).
    let dash_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock dashhub");
    let dash_port = dash_listener.local_addr().unwrap().port();
    let dash_stop = Arc::new(AtomicBool::new(false));
    let dash_stop_srv = Arc::clone(&dash_stop);
    let _ = dash_listener.set_nonblocking(true);
    let dash_thread = thread::spawn(move || {
        while !dash_stop_srv.load(Ordering::Relaxed) {
            match dash_listener.accept() {
                Ok((mut stream, _)) => {
                    let (first, _, _) = read_http_request(&mut stream);
                    let path = first.split_whitespace().nth(1).unwrap_or("");
                    let body = if path == "/api/admin/cast" {
                        json!({ "casts": [] })
                    } else if path == "/api/admin/discover" {
                        json!({ "devices": [] })
                    } else if path == "/api/client/meta" {
                        json!({
                            "profiles": [{"id": "work", "name": "Work"}],
                            "pages": [{"id": "main", "name": "Main", "icon": "grid"}],
                        })
                    } else {
                        json!({ "ok": true })
                    };
                    write_json_response(&mut stream, 200, &body);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });

    // Mock macagent server (/v1/phone and /v1/phone/cast).
    let agent_listener = TcpListener::bind("127.0.0.1:0").expect("bind mock macagent");
    let agent_port = agent_listener.local_addr().unwrap().port();
    let agent_stop = Arc::new(AtomicBool::new(false));
    let agent_stop_srv = Arc::clone(&agent_stop);
    let hub_active = Arc::new(AtomicBool::new(false));
    let hub_active_srv = Arc::clone(&hub_active);
    let cast_calls = Arc::new(Mutex::new(Vec::<Value>::new()));
    let cast_calls_srv = Arc::clone(&cast_calls);
    let _ = agent_listener.set_nonblocking(true);
    let agent_thread = thread::spawn(move || {
        while !agent_stop_srv.load(Ordering::Relaxed) {
            match agent_listener.accept() {
                Ok((mut stream, _)) => {
                    let (first, head, body) = read_http_request(&mut stream);
                    assert!(
                        head.contains("Authorization: Bearer remote-test-tok"),
                        "missing macagent bearer auth: {head}"
                    );
                    if first.starts_with("GET /v1/phone ") {
                        let active = hub_active_srv.load(Ordering::Relaxed);
                        write_json_response(
                            &mut stream,
                            200,
                            &json!({
                                "devices": [{
                                    "id": "phone-1",
                                    "name": "Pixel 9",
                                    "model": "Pixel 9",
                                    "connected": true,
                                    "hub_active": active,
                                    "capabilities": ["a2ui", "hub"],
                                    "tools": ["hub.open", "hub.close"]
                                }]
                            }),
                        );
                    } else if first.starts_with("POST /v1/phone/cast ") {
                        let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                        let action = parsed.get("action").and_then(Value::as_str).unwrap_or("");
                        hub_active_srv.store(action == "open", Ordering::Relaxed);
                        cast_calls_srv.lock().unwrap().push(parsed);
                        write_json_response(
                            &mut stream,
                            200,
                            &json!({ "ok": true, "device_id": "phone-1" }),
                        );
                    } else {
                        write_json_response(&mut stream, 404, &json!({ "error": "not found" }));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });

    // Write remote pairing token file and fake python executable.
    let remote_tok_file = data_dir.join("remote-token");
    fs::write(&remote_tok_file, "remote-test-tok\n").expect("write remote token");
    let captured_client_tok_file = data_dir.join("captured-client-token");
    let fake_python = venv_bin.join("python");
    fs::write(
        &fake_python,
        format!(
            "#!/bin/sh\nprintf '%s' \"$VITRUVIAN_HUB_CLIENT_TOKEN\" > \"{}\"\nprintf 'DASHHUB {{\"event\":\"ready\",\"port\":{},\"hub_url\":\"http://127.0.0.1:{}/\"}}\\n'\nwhile IFS= read -r line; do\n  [ \"$line\" = \"quit\" ] && break\ndone\n",
            captured_client_tok_file.display(),
            dash_port,
            dash_port,
        ),
    )
    .expect("write fake python");
    fs::set_permissions(&fake_python, fs::Permissions::from_mode(0o755))
        .expect("chmod fake python");

    let mut child = Command::new(folder.join("bin/tool"))
        .env("VITRUVIAN_HUB_LIVE", "1")
        .env_remove("VITRUVIAN_HUB_DRY_RUN")
        .env("VITRUVIAN_REMOTE_TOKEN_FILE", &remote_tok_file)
        .env(
            "VITRUVIAN_REMOTE_AGENT_URL",
            format!("http://127.0.0.1:{agent_port}"),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn bin/tool");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(val) = serde_json::from_str::<Value>(&line) {
                let _ = tx.send(val);
            }
        }
    });

    let init = send_rpc_and_wait(
        &mut stdin,
        &rx,
        1,
        "initialize",
        json!({
            "protocolVersions": ["2"],
            "dataFolder": data_dir.display().to_string(),
            "language": "en",
            "features": ["ui.status", "ui.sections", "ui.choice"],
        }),
    );
    assert!(init.get("result").is_some(), "initialize failed: {init}");

    // Wait for runtime/hub-client.json to be written atomically with mode 0600,
    // pumping tool -> host JSON-RPC calls (storage/get, ui/status) from on_start.
    let hub_client_path = runtime_dir.join("hub-client.json");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !hub_client_path.is_file() {
        if let Ok(msg) = rx.recv_timeout(Duration::from_millis(50)) {
            handle_tool_request(&mut stdin, &msg);
        }
    }
    assert!(hub_client_path.is_file(), "hub-client.json was not written");
    let mode = fs::metadata(&hub_client_path)
        .expect("hub-client.json metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "hub-client.json must be mode 0600");
    let hub_client_json: Value =
        serde_json::from_str(&fs::read_to_string(&hub_client_path).unwrap()).unwrap();
    assert_eq!(hub_client_json["port"], dash_port);
    let client_tok = hub_client_json["client_token"].as_str().unwrap();
    assert_eq!(client_tok.len(), 64);
    let captured_tok = fs::read_to_string(&captured_client_tok_file).unwrap();
    assert_eq!(client_tok, captured_tok);

    // Wait briefly so initial phone poll completes, then set defaultPhoneProfile="work" and open hub panel.
    let pref_notice = json!({
        "jsonrpc": "2.0",
        "method": "preferences/changed",
        "params": { "values": { "defaultPhoneProfile": "work" } }
    });
    writeln!(stdin, "{pref_notice}").unwrap();
    stdin.flush().unwrap();

    let mut opened = None;
    let poll_deadline = Instant::now() + Duration::from_secs(10);
    let mut rpc_id = 2;
    while Instant::now() < poll_deadline {
        let resp = send_rpc_and_wait(
            &mut stdin,
            &rx,
            rpc_id,
            "ui/open",
            json!({ "panel": "hub" }),
        );
        rpc_id += 1;
        let text = resp.to_string();
        if text.contains("cast_phone_phone-1") {
            opened = Some(text);
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let opened_text =
        opened.expect("island_page should list Connected Phones and cast_phone_phone-1");
    assert!(opened_text.contains("Connected Phones"));
    assert!(opened_text.contains("Pixel 9"));
    assert!(opened_text.contains("Ready"));

    // Tap Cast to Pixel 9.
    let _ = send_rpc_and_wait(
        &mut stdin,
        &rx,
        rpc_id,
        "ui/event",
        json!({ "panel": "hub", "block": "cast_phone_phone-1", "event": "tap" }),
    );
    rpc_id += 1;

    let mut cast_live = false;
    let cast_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < cast_deadline {
        let resp = send_rpc_and_wait(
            &mut stdin,
            &rx,
            rpc_id,
            "ui/open",
            json!({ "panel": "hub" }),
        );
        rpc_id += 1;
        if resp.to_string().contains("stop_phone_phone-1") {
            cast_live = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(cast_live, "expected stop_phone_phone-1 after casting");

    // Tap Stop Pixel 9.
    let _ = send_rpc_and_wait(
        &mut stdin,
        &rx,
        rpc_id,
        "ui/event",
        json!({ "panel": "hub", "block": "stop_phone_phone-1", "event": "tap" }),
    );
    rpc_id += 1;

    let mut cast_stopped = false;
    let stop_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < stop_deadline {
        let resp = send_rpc_and_wait(
            &mut stdin,
            &rx,
            rpc_id,
            "ui/open",
            json!({ "panel": "hub" }),
        );
        rpc_id += 1;
        if resp.to_string().contains("cast_phone_phone-1") {
            cast_stopped = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(cast_stopped, "expected cast_phone_phone-1 after stopping");

    // Shutdown cleanly and verify hub-client.json is removed.
    let shutdown_notice = json!({ "jsonrpc": "2.0", "method": "shutdown" });
    writeln!(stdin, "{shutdown_notice}").unwrap();
    stdin.flush().unwrap();
    drop(stdin);

    let status = child.wait().expect("wait bin/tool");
    assert!(status.success(), "bin/tool exited with {status}");
    assert!(
        !hub_client_path.exists(),
        "hub-client.json must be removed on shutdown"
    );

    let calls = cast_calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["device_id"], "phone-1");
    assert_eq!(calls[0]["action"], "open");
    assert_eq!(calls[0]["show"], "profile:work");
    assert_eq!(calls[1]["device_id"], "phone-1");
    assert_eq!(calls[1]["action"], "close");

    dash_stop.store(true, Ordering::Relaxed);
    agent_stop.store(true, Ordering::Relaxed);
    let _ = dash_thread.join();
    let _ = agent_thread.join();
}
