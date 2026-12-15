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
// SPDX-License-Identifier: MIT

//! `pdctl dashboard`: a loopback-only HTTP server for the same UI the
//! Antigravity sidecar shows (embedded with `include_str!`), with the same
//! `/api/*` routes. It answers only requests addressed to its own loopback
//! host (DNS-rebinding guard) and refuses cross-origin writes.

use crate::actions::{self, ActionParams, Ctx};
use crate::audit;
use crate::config::{self, Config};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

const MAX_BODY: usize = 1024 * 1024;
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

fn json_resp(status: u16, v: &Value) -> Response {
    Response {
        status,
        content_type: "application/json; charset=utf-8",
        body: v.to_string().into_bytes(),
    }
}

fn err(status: u16, msg: &str) -> Response {
    json_resp(status, &json!({"error": msg}))
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        502 => "Bad Gateway",
        _ => "Error",
    }
}

fn host_allowed(host: Option<&String>, port: u16) -> bool {
    let Some(h) = host else { return false };
    let h = h.trim().to_ascii_lowercase();
    h == format!("127.0.0.1:{port}")
        || h == format!("localhost:{port}")
        || h == format!("[::1]:{port}")
}

fn origin_allowed(origin: Option<&String>, port: u16) -> bool {
    match origin {
        None => true,
        Some(o) => {
            let o = o.trim().to_ascii_lowercase();
            o == format!("http://127.0.0.1:{port}") || o == format!("http://localhost:{port}")
        }
    }
}

/// Route one request (the guards included), without any I/O.
pub fn handle(ctx: &Ctx, port: u16, req: &Request) -> Response {
    if !host_allowed(req.headers.get("host"), port) {
        return err(403, "unexpected Host header");
    }
    let is_write = req.method == "POST";
    if is_write {
        if !origin_allowed(req.headers.get("origin"), port) {
            return err(403, "cross-origin request refused");
        }
        let ct = req
            .headers
            .get("content-type")
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !ct.starts_with("application/json") {
            return err(415, "Content-Type must be application/json");
        }
        if req
            .headers
            .get("sec-fetch-site")
            .is_some_and(|s| s == "cross-site")
        {
            return err(403, "cross-site request refused");
        }
    }
    let q = |k: &str| {
        req.query
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    };
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => Response {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: crate::PANEL_INDEX_HTML.as_bytes().to_vec(),
        },
        ("GET", "/app.js") => Response {
            status: 200,
            content_type: "text/javascript; charset=utf-8",
            body: crate::PANEL_APP_JS.as_bytes().to_vec(),
        },
        ("GET", "/styles.css") => Response {
            status: 200,
            content_type: "text/css; charset=utf-8",
            body: crate::PANEL_STYLES_CSS.as_bytes().to_vec(),
        },
        ("GET", "/api/health") => json_resp(200, &json!({"ok": true, "version": crate::VERSION})),
        ("GET", "/api/setup") => json_resp(200, &actions::doctor(ctx, true)),
        ("GET", "/api/snapshot") => {
            let force = matches!(q("refresh"), Some("1") | Some("true"));
            match actions::snapshot(ctx, force) {
                Ok(v) => json_resp(200, &v),
                Err(e) => err(502, &e),
            }
        }
        ("POST", "/api/action") => {
            let Ok(body) = serde_json::from_slice::<Value>(&req.body) else {
                return err(400, "invalid JSON body");
            };
            let p = match ActionParams::from_json(&body) {
                Ok(p) => p,
                Err(e) => return err(400, &e),
            };
            if let Err(e) = p.validate() {
                return err(400, &e);
            }
            let r = actions::action(ctx, &p, "dashboard");
            if r["ok"] == true {
                json_resp(200, &r)
            } else {
                let mut out = r.clone();
                out["error"] = r.get("error").cloned().unwrap_or(json!("action failed"));
                json_resp(502, &out)
            }
        }
        ("GET", "/api/runbooks") => {
            let rbs: Vec<Value> = ctx.runbooks().iter().map(|r| r.summary_json()).collect();
            json_resp(200, &json!({"runbooks": rbs, "dirs": ctx.runbook_dirs()}))
        }
        ("GET", "/api/audit") => {
            let limit = q("limit")
                .and_then(|l| l.parse::<usize>().ok())
                .unwrap_or(50)
                .min(1000);
            json_resp(200, &json!({"entries": audit::tail(&ctx.paths, limit)}))
        }
        ("GET", "/api/settings") => json_resp(200, &settings_json(ctx, &ctx.cfg)),
        ("POST", "/api/settings") => {
            let Ok(body) = serde_json::from_slice::<Value>(&req.body) else {
                return err(400, "invalid JSON body");
            };
            match update_settings(ctx, &body) {
                Ok(cfg) => json_resp(200, &settings_json(&ctx.reloaded(), &cfg)),
                Err(e) => err(400, &e),
            }
        }
        (_, "/preload.js") => err(404, "not served by pdctl dashboard"),
        ("GET", _) | ("POST", _) => err(404, "not found"),
        _ => err(405, "method not allowed"),
    }
}

pub fn settings_json(ctx: &Ctx, cfg: &Config) -> Value {
    json!({
        "poll_seconds": cfg.poll_seconds,
        "region": cfg.region,
        "from_email": cfg.from_email,
        "endpoint": cfg.endpoint(),
        "runbook_dirs": cfg.runbook_dirs,
        "runbook_search_dirs": ctx.runbook_dirs(),
        "autonomy_default": "auto",
        "config_dir": ctx.paths.home.display().to_string(),
    })
}

/// Apply `{poll_seconds?, runbook_dirs?, region?}` to `config.json`.
pub fn update_settings(ctx: &Ctx, body: &Value) -> Result<Config, String> {
    let mut cfg = Config::load_file(&ctx.paths);
    if let Some(p) = body.get("poll_seconds") {
        let n = p
            .as_u64()
            .or_else(|| p.as_str().and_then(|s| s.parse().ok()))
            .ok_or("poll_seconds must be a number")?;
        if !(10..=3600).contains(&n) {
            return Err("poll_seconds must be between 10 and 3600".to_string());
        }
        cfg.poll_seconds = n;
    }
    if let Some(d) = body.get("runbook_dirs") {
        let dirs: Vec<String> = d
            .as_array()
            .ok_or("runbook_dirs must be a list")?
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        cfg.runbook_dirs = dirs;
    }
    if let Some(r) = body.get("region").and_then(Value::as_str) {
        cfg.region = config::normalize_region(r)
            .ok_or("region must be us or eu")?
            .to_string();
    }
    if let Some(f) = body.get("from_email").and_then(Value::as_str) {
        let trimmed = f.trim();
        if trimmed.is_empty() {
            cfg.from_email = None;
        } else if !trimmed.contains('@') {
            return Err("from_email must be a valid email address".to_string());
        } else {
            cfg.from_email = Some(trimmed.to_string());
        }
    }
    cfg.save(&ctx.paths).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(ctx.paths.cache_file());
    Ok(cfg)
}

fn read_request(stream: &TcpStream) -> Result<Request, u16> {
    let mut reader = BufReader::new(stream.try_clone().map_err(|_| 400u16)?);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|_| 400u16)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let mut headers = HashMap::new();
    for _ in 0..100 {
        let mut h = String::new();
        if reader.read_line(&mut h).map_err(|_| 400u16)? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if len > MAX_BODY {
        return Err(413);
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).map_err(|_| 400u16)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    Ok(Request {
        method,
        path: path.to_string(),
        query: crate::auth::parse_query(query),
        headers,
        body,
    })
}

fn write_response(mut stream: &TcpStream, resp: &Response) {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: {CSP}\r\nConnection: close\r\n\r\n",
        resp.status,
        reason(resp.status),
        resp.content_type,
        resp.body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&resp.body);
    let _ = stream.flush();
}

/// Extract the port from a strict `http://127.0.0.1:<port>[/]` URL.
pub fn parse_loopback_port(url: &str) -> Option<u16> {
    let trimmed = url.trim().trim_end_matches('/');
    let port: u16 = trimmed.strip_prefix("http://127.0.0.1:")?.parse().ok()?;
    (port > 0).then_some(port)
}

/// Probe an already-running local `pdctl dashboard` server at `url`.
pub fn probe_running(url: &str) -> bool {
    let Some(port) = parse_loopback_port(url) else {
        return false;
    };
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let req =
        format!("GET /api/setup HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() || stream.flush().is_err() {
        return false;
    }
    let mut buf = [0u8; 32];
    let n = stream.read(&mut buf).unwrap_or(0);
    buf[..n].starts_with(b"HTTP/1.1 200")
}

/// Bind `127.0.0.1:port` (0 = any free port).
pub fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(("127.0.0.1", port))
}

/// Serve until the process ends.
pub fn serve(ctx: Ctx, listener: TcpListener) {
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Settings can change (POST /api/settings, pdctl settings).
            let ctx = ctx.reloaded();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
            let resp = match read_request(&stream) {
                Ok(req) => handle(&ctx, port, &req),
                Err(code) => err(code, reason(code)),
            };
            write_response(&stream, &resp);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Paths;
    use crate::util::testutil::temp_dir;

    fn start(name: &str) -> (u16, Ctx) {
        let dir = temp_dir(name);
        let ctx = Ctx {
            paths: Paths::at(dir.join("home")),
            cfg: Config::default(),
            cwd: dir.join("repo"),
        };
        let l = bind(0).unwrap();
        let port = l.local_addr().unwrap().port();
        let c = ctx.clone();
        std::thread::spawn(move || serve(c, l));
        (port, ctx)
    }

    fn raw(port: u16, request: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn serves_the_embedded_ui_and_setup() {
        let (port, _ctx) = start("dash-ui");
        let base = format!("http://127.0.0.1:{port}");
        let r = ureq::get(&format!("{base}/")).call().unwrap();
        assert!(r
            .header("content-security-policy")
            .unwrap()
            .contains("frame-ancestors 'none'"));
        assert!(r.into_string().unwrap().contains("/app.js"));
        assert_eq!(
            ureq::get(&format!("{base}/app.js"))
                .call()
                .unwrap()
                .status(),
            200
        );
        assert_eq!(
            ureq::get(&format!("{base}/styles.css"))
                .call()
                .unwrap()
                .status(),
            200
        );
        assert!(matches!(
            ureq::get(&format!("{base}/preload.js")).call(),
            Err(ureq::Error::Status(404, _))
        ));
        if std::env::var("PAGERDUTY_USER_API_TOKEN").is_err()
            && std::env::var("PAGERDUTY_API_TOKEN").is_err()
        {
            let setup: Value = ureq::get(&format!("{base}/api/setup"))
                .call()
                .unwrap()
                .into_string()
                .map(|s| serde_json::from_str::<Value>(&s).unwrap())
                .unwrap();
            assert_eq!(setup["configured"], false);
            assert_eq!(setup["capabilities"]["watcher"], false);
            assert_eq!(setup["version"], crate::VERSION);
            let snap: Value = ureq::get(&format!("{base}/api/snapshot?refresh=1"))
                .call()
                .unwrap()
                .into_string()
                .map(|s| serde_json::from_str::<Value>(&s).unwrap())
                .unwrap();
            assert_eq!(snap["incidents"], json!([]));
        }
        let rb: Value = ureq::get(&format!("{base}/api/runbooks"))
            .call()
            .unwrap()
            .into_string()
            .map(|s| serde_json::from_str::<Value>(&s).unwrap())
            .unwrap();
        assert!(rb["runbooks"].is_array());
        let au: Value = ureq::get(&format!("{base}/api/audit?limit=5"))
            .call()
            .unwrap()
            .into_string()
            .map(|s| serde_json::from_str::<Value>(&s).unwrap())
            .unwrap();
        assert!(au["entries"].is_array());
    }

    #[test]
    fn guards_host_origin_and_content_type() {
        let (port, _ctx) = start("dash-guard");
        let r = raw(
            port,
            "GET /api/setup HTTP/1.1\r\nHost: evil.example\r\n\r\n",
        );
        assert!(r.starts_with("HTTP/1.1 403"), "{r}");
        let body = r#"{"action":"ack","incident_id":"P1"}"#;
        let r = raw(port, &format!("POST /api/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://evil.example\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()));
        assert!(r.starts_with("HTTP/1.1 403"), "{r}");
        let r = raw(port, &format!("POST /api/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}", body.len()));
        assert!(r.starts_with("HTTP/1.1 415"), "{r}");
        let bad = r#"{"action":"ack","incident_id":"../../x"}"#;
        let r = raw(port, &format!("POST /api/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{bad}", bad.len()));
        assert!(r.starts_with("HTTP/1.1 400"), "{r}");
    }

    #[test]
    fn settings_round_trip() {
        let (port, ctx) = start("dash-settings");
        let base = format!("http://127.0.0.1:{port}");
        let r: Value = ureq::post(&format!("{base}/api/settings"))
            .set("Content-Type", "application/json")
            .send_string(r#"{"poll_seconds": 60, "runbook_dirs": ["~/rb"]}"#)
            .unwrap()
            .into_string()
            .map(|s| serde_json::from_str::<Value>(&s).unwrap())
            .unwrap();
        assert_eq!(r["poll_seconds"], 60);
        assert!(r["runbook_search_dirs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d.as_str().is_some_and(|s| s.ends_with("/rb"))));
        let get_res: Value = ureq::get(&format!("{base}/api/settings"))
            .call()
            .unwrap()
            .into_string()
            .map(|s| serde_json::from_str::<Value>(&s).unwrap())
            .unwrap();
        assert_eq!(get_res["poll_seconds"], 60);
        assert_eq!(Config::load_file(&ctx.paths).poll_seconds, 60);
        assert!(matches!(
            ureq::post(&format!("{base}/api/settings"))
                .set("Content-Type", "application/json")
                .send_string(r#"{"poll_seconds": 1}"#),
            Err(ureq::Error::Status(400, _))
        ));
    }

    #[test]
    fn probe_running_detects_live_dashboard_only() {
        let (port, _ctx) = start("dash-probe");
        let url = format!("http://127.0.0.1:{port}/");
        assert!(probe_running(&url));
        assert!(!probe_running("https://example.com/"));
        let unused = bind(0).unwrap().local_addr().unwrap().port();
        assert!(!probe_running(&format!("http://127.0.0.1:{unused}/")));
    }
}
