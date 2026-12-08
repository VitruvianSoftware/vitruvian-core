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

//! Vitruvian Hub (DashHub) descriptor lookup, session bootstrap, and HTTP/SSE reverse proxy.

use std::fmt::Write as FmtWrite;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use vitruvian_remote_macagent_metrics::{JsonMap, JsonValue};

use crate::http_util::{log_act, parse_bearer, url_decode, CancelToken, HttpRequest, HttpResponse};
use crate::pair::{constant_time_eq, Store};

pub const HUB_COOKIE_NAME: &str = "vremote_hub";
pub const HUB_SESSION_QUERY_KEY: &str = "_vhub_session";
pub const HUB_CLIENT_HEADER: &str = "X-Vitruvian-Hub-Client";
pub const MAX_HUB_SESSIONS: usize = 32;
pub const HUB_SESSION_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const HUB_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const HUB_PROBE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubClientInfo {
    pub port: u16,
    pub client_token: String,
}

impl HubClientInfo {
    pub fn from_json(v: &JsonValue) -> Result<Self, String> {
        let port_i64 = v.get_i64("port");
        if !(1..=65535).contains(&port_i64) {
            return Err("invalid hub-client.json: missing or invalid port".to_string());
        }
        let client_token = v.get_str("client_token").trim().to_string();
        if client_token.is_empty() {
            return Err("invalid hub-client.json: missing client_token".to_string());
        }
        Ok(Self {
            port: port_i64 as u16,
            client_token,
        })
    }
}

#[derive(Debug, Clone)]
struct HubSessionEntry {
    token: String,
    created_at: Instant,
}

#[derive(Default)]
struct HubSessionState {
    paired_token_snapshot: String,
    entries: Vec<HubSessionEntry>,
}

/// Bounded in-memory session store for `vremote_hub` browser/WebView cookies.
pub struct HubSessionStore {
    ttl: Duration,
    max_entries: usize,
    state: Mutex<HubSessionState>,
}

impl Default for HubSessionStore {
    fn default() -> Self {
        Self::new(MAX_HUB_SESSIONS, HUB_SESSION_TTL)
    }
}

impl HubSessionStore {
    pub fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            ttl,
            max_entries: max_entries.max(1),
            state: Mutex::new(HubSessionState::default()),
        }
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.entries.clear();
            g.paired_token_snapshot.clear();
        }
    }

    pub fn mint(&self, paired_token: &str) -> Result<String, String> {
        if paired_token.is_empty() {
            return Err("paired token is missing".to_string());
        }
        let session_token = random_hex_32()?;
        let now = Instant::now();
        let mut g = self
            .state
            .lock()
            .map_err(|_| "hub session lock poisoned".to_string())?;
        if g.paired_token_snapshot != paired_token {
            g.entries.clear();
            g.paired_token_snapshot = paired_token.to_string();
        }
        let ttl = self.ttl;
        g.entries.retain(|e| now.duration_since(e.created_at) < ttl);
        while g.entries.len() >= self.max_entries {
            g.entries.remove(0);
        }
        g.entries.push(HubSessionEntry {
            token: session_token.clone(),
            created_at: now,
        });
        Ok(session_token)
    }

    pub fn validate(&self, presented: &str, current_paired_token: Option<&str>) -> bool {
        if presented.is_empty() {
            return false;
        }
        let Some(current_paired) = current_paired_token.filter(|t| !t.is_empty()) else {
            self.clear();
            return false;
        };
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        if g.paired_token_snapshot != current_paired {
            g.entries.clear();
            g.paired_token_snapshot.clear();
            return false;
        }
        let now = Instant::now();
        let ttl = self.ttl;
        g.entries.retain(|e| now.duration_since(e.created_at) < ttl);
        let mut matched = false;
        for e in &g.entries {
            if constant_time_eq(presented.as_bytes(), e.token.as_bytes()) {
                matched = true;
            }
        }
        matched
    }

    pub fn len(&self) -> usize {
        self.state.lock().map(|g| g.entries.len()).unwrap_or(0)
    }
}

pub struct HubProxy {
    descriptor_override: Option<PathBuf>,
    pub sessions: HubSessionStore,
}

impl Default for HubProxy {
    fn default() -> Self {
        Self::new()
    }
}

impl HubProxy {
    pub fn new() -> Self {
        Self {
            descriptor_override: None,
            sessions: HubSessionStore::default(),
        }
    }

    pub fn with_descriptor_path(path: impl Into<PathBuf>) -> Self {
        Self {
            descriptor_override: Some(path.into()),
            sessions: HubSessionStore::default(),
        }
    }

    pub fn with_session_limits(mut self, max_entries: usize, ttl: Duration) -> Self {
        self.sessions = HubSessionStore::new(max_entries, ttl);
        self
    }

    pub fn load_descriptor(&self) -> Result<HubClientInfo, String> {
        let candidates = self.descriptor_candidates();
        let mut last_err = "Vitruvian Hub is not running (hub-client.json not found)".to_string();
        for path in candidates {
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            match JsonValue::parse(&raw) {
                Ok(v) => return HubClientInfo::from_json(&v),
                Err(e) => {
                    last_err = format!("invalid hub-client.json: {}", e);
                }
            }
        }
        Err(last_err)
    }

    fn descriptor_candidates(&self) -> Vec<PathBuf> {
        if let Some(ref p) = self.descriptor_override {
            return vec![p.clone()];
        }
        if let Ok(env_path) = std::env::var("VITRUVIAN_HUB_CLIENT_INFO") {
            let trimmed = env_path.trim();
            if !trimmed.is_empty() {
                return vec![PathBuf::from(trimmed)];
            }
        }
        let home = std::env::var("HOME").unwrap_or_default();
        if home.is_empty() {
            return Vec::new();
        }
        let support = PathBuf::from(home)
            .join("Library")
            .join("Application Support");
        [
            "Vitruvian Atrium",
            "com.vitruviansoftware.vitruvian",
            "Vitruvian",
        ]
        .into_iter()
        .map(|app_dir| {
            support
                .join(app_dir)
                .join("ToolData")
                .join("dev.vitruvian.hub")
                .join("runtime")
                .join("hub-client.json")
        })
        .collect()
    }

    pub fn validate_session(&self, presented: &str, store: &Store) -> bool {
        let current = store.token().ok();
        self.sessions.validate(presented, current.as_deref())
    }

    pub fn handle_status(&self, _req: &HttpRequest) -> HttpResponse {
        let info = match self.load_descriptor() {
            Ok(i) => i,
            Err(reason) => return unavailable_status(&reason),
        };
        let target = "/api/client/meta";
        let headers = [
            (HUB_CLIENT_HEADER, info.client_token.as_str()),
            ("Accept", "application/json"),
        ];
        let resp =
            match upstream_buffered(info.port, "GET", target, &headers, &[], HUB_PROBE_TIMEOUT) {
                Ok(r) => r,
                Err(e) => return unavailable_status(&format!("Vitruvian Hub unreachable: {}", e)),
            };
        if resp.status != 200 {
            return unavailable_status(&format!("Vitruvian Hub returned HTTP {}", resp.status));
        }
        let body_str = String::from_utf8_lossy(&resp.body);
        let Ok(meta) = JsonValue::parse(&body_str) else {
            return unavailable_status("Vitruvian Hub returned invalid metadata JSON");
        };
        let profiles = meta
            .get("profiles")
            .and_then(|v| v.as_array())
            .map(|a| a.to_vec())
            .unwrap_or_default();
        let pages = meta
            .get("pages")
            .and_then(|v| v.as_array())
            .map(|a| a.to_vec())
            .unwrap_or_default();
        let mut obj = JsonMap::new();
        obj.insert("available", JsonValue::from_bool(true));
        obj.insert("reason", JsonValue::from_str_val(""));
        obj.insert("profiles", JsonValue::Array(profiles));
        obj.insert("pages", JsonValue::Array(pages));
        HttpResponse::json(200, &JsonValue::Object(obj))
    }

    pub fn handle_session(&self, _req: &HttpRequest, store: &Store) -> HttpResponse {
        let Ok(paired_tok) = store.token() else {
            return HttpResponse::error(500, "agent token unavailable");
        };
        let session_token = match self.sessions.mint(&paired_tok) {
            Ok(t) => t,
            Err(e) => return HttpResponse::error(500, &e),
        };
        log_act("hub", "minted session");
        let bootstrap_url = format!("/hub?{}={}", HUB_SESSION_QUERY_KEY, session_token);
        let mut obj = JsonMap::new();
        obj.insert("session_token", JsonValue::from_str_val(&session_token));
        obj.insert("bootstrap_url", JsonValue::from_str_val(&bootstrap_url));
        HttpResponse::json(200, &JsonValue::Object(obj))
    }

    pub fn handle_proxy(&self, req: &HttpRequest, store: &Store) -> HttpResponse {
        let path = req.path.as_str();
        if is_blocked_admin_path(path) {
            return HttpResponse::error(403, "admin routes are disabled over remote proxy");
        }

        // Session bootstrap on GET/HEAD /hub?_vhub_session=<token>
        if (path == "/hub" || path == "/hub/") && (req.method == "GET" || req.method == "HEAD") {
            if let Some(session_tok) = req.query_param(HUB_SESSION_QUERY_KEY) {
                if !self.validate_session(&session_tok, store) {
                    return HttpResponse::error(403, "invalid or expired hub session");
                }
                let stripped = strip_query_param(&req.raw_query, HUB_SESSION_QUERY_KEY);
                let location = if stripped.is_empty() {
                    "/hub".to_string()
                } else {
                    format!("/hub?{}", stripped)
                };
                let cookie_hdr = format!(
                    "{}={}; HttpOnly; SameSite=Lax; Path=/",
                    HUB_COOKIE_NAME, session_tok
                );
                return HttpResponse::new(302, Vec::new())
                    .with_header("Location", &location)
                    .with_header("Set-Cookie", &cookie_hdr)
                    .with_header("Cache-Control", "no-store");
            }
        }

        // Authorize via Bearer token or vremote_hub session cookie.
        if let Some(bearer) = parse_bearer(req) {
            if !store.authorized(&bearer) {
                return HttpResponse::error(403, "token not recognised; pair again");
            }
        } else if let Some(cookie_tok) = extract_cookie(req, HUB_COOKIE_NAME) {
            if !self.validate_session(&cookie_tok, store) {
                return HttpResponse::error(403, "invalid or expired hub session");
            }
        } else {
            return HttpResponse::error(401, "hub session or bearer token required").with_header(
                "WWW-Authenticate",
                r#"Bearer realm="vitruvian-remote-agent""#,
            );
        }

        let info = match self.load_descriptor() {
            Ok(i) => i,
            Err(reason) => return HttpResponse::error(503, &reason),
        };

        let upstream_path = if path == "/hub" || path == "/hub/" {
            "/"
        } else {
            path
        };
        let upstream_target = if req.raw_query.is_empty() {
            upstream_path.to_string()
        } else {
            format!("{}?{}", upstream_path, req.raw_query)
        };

        forward_to_upstream(req, &info, &upstream_target)
    }
}

fn unavailable_status(reason: &str) -> HttpResponse {
    let mut obj = JsonMap::new();
    obj.insert("available", JsonValue::from_bool(false));
    obj.insert("reason", JsonValue::from_str_val(reason));
    obj.insert("profiles", JsonValue::empty_array());
    obj.insert("pages", JsonValue::empty_array());
    HttpResponse::json(200, &JsonValue::Object(obj))
}

pub fn has_path_traversal(path: &str) -> bool {
    let decoded = url_decode(path);
    for candidate in [path, decoded.as_str()] {
        if candidate.contains('\\') || candidate.contains('\0') || candidate.contains("//") {
            return true;
        }
        for seg in candidate.split('/') {
            if seg == ".." || seg == "." {
                return true;
            }
        }
    }
    false
}

pub fn is_blocked_admin_path(path: &str) -> bool {
    if has_path_traversal(path) {
        return true;
    }
    let decoded = url_decode(path).to_ascii_lowercase();
    let lower = path.to_ascii_lowercase();
    for p in [lower.as_str(), decoded.as_str()] {
        if p == "/api/admin"
            || p.starts_with("/api/admin/")
            || p == "/edit"
            || p.starts_with("/edit/")
            || p == "/setup"
            || p.starts_with("/setup/")
            || p == "/app"
            || p.starts_with("/app/")
        {
            return true;
        }
    }
    false
}

pub fn is_hub_proxy_path(path: &str) -> bool {
    path == "/hub"
        || path == "/hub/"
        || path.starts_with("/assets/")
        || path.starts_with("/api/")
        || path.starts_with("/p/")
        || path.starts_with("/icons/")
        || path.starts_with("/sounds/")
        || path.starts_with("/ext/")
        || path.starts_with("/favicon")
        || path.starts_with("/manifest")
        || is_blocked_admin_path(path)
}

pub fn extract_cookie(req: &HttpRequest, name: &str) -> Option<String> {
    for (k, v) in &req.headers {
        if !k.eq_ignore_ascii_case("cookie") {
            continue;
        }
        for part in v.split(';') {
            let trimmed = part.trim();
            if let Some((ck, cv)) = trimmed.split_once('=') {
                if ck.trim() == name {
                    return Some(cv.trim().to_string());
                }
            }
        }
    }
    None
}

fn strip_query_param(raw_query: &str, remove_key: &str) -> String {
    if raw_query.is_empty() {
        return String::new();
    }
    let mut kept = Vec::new();
    for pair in raw_query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let k = pair.split_once('=').map_or(pair, |(k, _)| k);
        if url_decode(k) != remove_key {
            kept.push(pair);
        }
    }
    kept.join("&")
}

fn random_hex_32() -> Result<String, String> {
    let mut raw = [0u8; 32];
    let mut f = fs::File::open("/dev/urandom").map_err(|e| e.to_string())?;
    f.read_exact(&mut raw).map_err(|e| e.to_string())?;
    let mut s = String::with_capacity(64);
    for b in raw {
        let _ = write!(s, "{:02x}", b);
    }
    Ok(s)
}

struct UpstreamHeaders {
    status: u16,
    headers: Vec<(String, String)>,
    content_length: Option<usize>,
    is_chunked: bool,
    is_sse: bool,
}

fn open_upstream(
    port: u16,
    method: &str,
    target: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
    timeout: Option<Duration>,
) -> Result<(UpstreamHeaders, BufReader<TcpStream>), String> {
    let addr: SocketAddr = format!("127.0.0.1:{}", port)
        .parse()
        .map_err(|e| format!("invalid hub address: {}", e))?;
    let mut stream = TcpStream::connect_timeout(&addr, HUB_CONNECT_TIMEOUT)
        .map_err(|e| format!("connect 127.0.0.1:{}: {}", port, e))?;
    if let Some(d) = timeout {
        let _ = stream.set_read_timeout(Some(d));
        let _ = stream.set_write_timeout(Some(d));
    }

    let host_hdr = format!("127.0.0.1:{}", port);
    let mut req_str = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
        method, target, host_hdr
    );
    if !body.is_empty() || matches!(method, "POST" | "PUT" | "PATCH") {
        req_str.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (k, v) in extra_headers {
        req_str.push_str(&format!("{}: {}\r\n", k, v));
    }
    req_str.push_str("\r\n");

    stream
        .write_all(req_str.as_bytes())
        .map_err(|e| e.to_string())?;
    if !body.is_empty() {
        stream.write_all(body).map_err(|e| e.to_string())?;
    }
    stream.flush().map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    if reader
        .read_line(&mut status_line)
        .map_err(|e| e.to_string())?
        == 0
    {
        return Err("EOF reading upstream status".to_string());
    }
    let parts: Vec<&str> = status_line.trim().split_whitespace().collect();
    if parts.len() < 2 {
        return Err(format!("invalid upstream status line: {}", status_line));
    }
    let status = parts[1].parse::<u16>().map_err(|e| e.to_string())?;

    let mut headers = Vec::new();
    let mut content_length = None;
    let mut is_chunked = false;
    let mut is_sse = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            if key.eq_ignore_ascii_case("content-length") {
                content_length = val.parse::<usize>().ok();
            } else if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if key.eq_ignore_ascii_case("content-type")
                && val.to_ascii_lowercase().contains("text/event-stream")
            {
                is_sse = true;
            }
            if !is_hop_by_hop_response_header(&key) {
                headers.push((key, val));
            }
        }
    }

    Ok((
        UpstreamHeaders {
            status,
            headers,
            content_length,
            is_chunked,
            is_sse,
        },
        reader,
    ))
}

fn is_hop_by_hop_response_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("connection")
        || name.eq_ignore_ascii_case("transfer-encoding")
        || name.eq_ignore_ascii_case("content-length")
        || name.eq_ignore_ascii_case("keep-alive")
        || name.eq_ignore_ascii_case("proxy-authenticate")
        || name.eq_ignore_ascii_case("proxy-authorization")
        || name.eq_ignore_ascii_case("te")
        || name.eq_ignore_ascii_case("trailers")
        || name.eq_ignore_ascii_case("upgrade")
}

fn is_stripped_request_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("host")
        || name.eq_ignore_ascii_case("origin")
        || name.eq_ignore_ascii_case("sec-fetch-site")
        || name.eq_ignore_ascii_case("authorization")
        || name.eq_ignore_ascii_case("cookie")
        || name.eq_ignore_ascii_case(HUB_CLIENT_HEADER)
        || name.eq_ignore_ascii_case("connection")
        || name.eq_ignore_ascii_case("transfer-encoding")
        || name.eq_ignore_ascii_case("content-length")
        || name.eq_ignore_ascii_case("keep-alive")
        || name.eq_ignore_ascii_case("proxy-connection")
        || name.eq_ignore_ascii_case("te")
        || name.eq_ignore_ascii_case("trailers")
        || name.eq_ignore_ascii_case("upgrade")
}

struct BufferedResp {
    status: u16,
    body: Vec<u8>,
}

fn upstream_buffered(
    port: u16,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Result<BufferedResp, String> {
    let (meta, mut reader) = open_upstream(port, method, target, headers, body, Some(timeout))?;
    let out_body = read_full_body(&mut reader, meta.is_chunked, meta.content_length)
        .map_err(|e| e.to_string())?;
    Ok(BufferedResp {
        status: meta.status,
        body: out_body,
    })
}

fn read_chunk<R: BufRead>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut size_line = String::new();
    loop {
        size_line.clear();
        let n = reader.read_line(&mut size_line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = size_line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            continue;
        }
        let hex_part = trimmed.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex_part, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid chunk size"))?;
        if size == 0 {
            // Drain trailing headers up to empty line.
            loop {
                let mut tr = String::new();
                if reader.read_line(&mut tr)? == 0 {
                    break;
                }
                if tr.trim_end_matches(['\r', '\n']).is_empty() {
                    break;
                }
            }
            return Ok(None);
        }
        let mut buf = vec![0u8; size];
        reader.read_exact(&mut buf)?;
        let mut crlf = [0u8; 2];
        let _ = reader.read_exact(&mut crlf);
        return Ok(Some(buf));
    }
}

fn read_full_body<R: BufRead>(
    reader: &mut R,
    is_chunked: bool,
    content_length: Option<usize>,
) -> io::Result<Vec<u8>> {
    if is_chunked {
        let mut out = Vec::new();
        while let Some(chunk) = read_chunk(reader)? {
            out.extend_from_slice(&chunk);
        }
        return Ok(out);
    }
    if let Some(len) = content_length {
        let mut out = vec![0u8; len];
        reader.read_exact(&mut out)?;
        return Ok(out);
    }
    let mut out = Vec::new();
    reader.read_to_end(&mut out)?;
    Ok(out)
}

fn forward_to_upstream(req: &HttpRequest, info: &HubClientInfo, target: &str) -> HttpResponse {
    let origin_hdr = format!("http://127.0.0.1:{}", info.port);
    let mut fwd_headers: Vec<(String, String)> = vec![
        (HUB_CLIENT_HEADER.to_string(), info.client_token.clone()),
        ("Origin".to_string(), origin_hdr),
        ("Sec-Fetch-Site".to_string(), "same-origin".to_string()),
    ];
    for (k, v) in &req.headers {
        if !is_stripped_request_header(k) {
            fwd_headers.push((k.clone(), v.clone()));
        }
    }
    let hdr_refs: Vec<(&str, &str)> = fwd_headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    let is_sse_path = req.path == "/api/events" || req.path == "/api/audio";
    let open_timeout = if is_sse_path {
        None
    } else {
        Some(Duration::from_secs(15))
    };
    let (meta, mut reader) = match open_upstream(
        info.port,
        &req.method,
        target,
        &hdr_refs,
        &req.body,
        open_timeout,
    ) {
        Ok(res) => res,
        Err(e) => return HttpResponse::error(502, &format!("Vitruvian Hub proxy error: {}", e)),
    };

    if is_sse_path || meta.is_sse {
        let mut resp_headers = meta.headers;
        if !resp_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("cache-control"))
        {
            resp_headers.push(("Cache-Control".to_string(), "no-store".to_string()));
        }
        if !resp_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("x-accel-buffering"))
        {
            resp_headers.push(("X-Accel-Buffering".to_string(), "no".to_string()));
        }
        let is_chunked = meta.is_chunked;
        let status = meta.status;
        return HttpResponse::stream(status, resp_headers, move |writer, cancel| {
            stream_upstream_sse(&mut reader, writer, cancel, is_chunked);
        });
    }

    let body = match read_full_body(&mut reader, meta.is_chunked, meta.content_length) {
        Ok(b) => b,
        Err(e) => return HttpResponse::error(502, &format!("Vitruvian Hub read error: {}", e)),
    };
    let mut resp = HttpResponse::new(meta.status, body);
    resp.headers = meta.headers;
    resp
}

fn stream_upstream_sse(
    reader: &mut BufReader<TcpStream>,
    writer: &mut dyn Write,
    cancel: CancelToken,
    is_chunked: bool,
) {
    let upstream_ctrl = reader.get_ref().try_clone().ok();
    let done = Arc::new(AtomicBool::new(false));
    let watcher = if let Some(ctrl) = upstream_ctrl {
        let cancel_c = cancel.clone();
        let done_c = Arc::clone(&done);
        Some(thread::spawn(move || {
            while !done_c.load(Ordering::SeqCst) {
                if cancel_c.wait_timeout(Duration::from_millis(50)) {
                    let _ = ctrl.shutdown(Shutdown::Both);
                    break;
                }
            }
        }))
    } else {
        None
    };

    if is_chunked {
        while !cancel.is_cancelled() {
            match read_chunk(reader) {
                Ok(Some(chunk)) => {
                    if writer.write_all(&chunk).is_err() || writer.flush().is_err() {
                        break;
                    }
                }
                Ok(None) | Err(_) => break,
            }
        }
    } else {
        let mut buf = [0u8; 4096];
        while !cancel.is_cancelled() {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if writer.write_all(&buf[..n]).is_err() || writer.flush().is_err() {
                        break;
                    }
                }
            }
        }
    }

    done.store(true, Ordering::SeqCst);
    let _ = reader.get_ref().shutdown(Shutdown::Both);
    if let Some(h) = watcher {
        let _ = h.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_util::{http_open_stream, TestServer};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;

    fn temp_dir(prefix: &str) -> PathBuf {
        static CTR: AtomicUsize = AtomicUsize::new(0);
        let id = CTR.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "macagent-hub-{}-{}-{}",
            prefix,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_descriptor(dir: &PathBuf, port: u16, client_token: &str) -> PathBuf {
        let path = dir.join("hub-client.json");
        let content = format!(r#"{{"port":{},"client_token":"{}"}}"#, port, client_token);
        fs::write(&path, content).unwrap();
        path
    }

    fn server_port(srv: &TestServer) -> u16 {
        srv.addr.rsplit(':').next().unwrap().parse().unwrap()
    }

    #[test]
    fn test_hub_status_available_and_unavailable() {
        let dir = temp_dir("status");
        let missing = HubProxy::with_descriptor_path(dir.join("missing.json"));
        let resp = missing.handle_status(&HttpRequest::new_test("GET", "/v1/hub/status", ""));
        assert_eq!(resp.status, 200);
        let j = resp.json_value().unwrap();
        assert_eq!(j.get_bool("available"), false);
        assert!(!j.get_str("reason").is_empty());

        let upstream = TestServer::start(|req: &HttpRequest| {
            if req.path == "/api/client/meta"
                && req.header(HUB_CLIENT_HEADER) == "hub-tok-123"
                && req.header("Host").starts_with("127.0.0.1:")
            {
                return HttpResponse::json_str(
                    200,
                    r#"{"profiles":[{"id":"p1","name":"Work"}],"pages":[{"id":"pg1","name":"CI"}]}"#,
                );
            }
            HttpResponse::error(403, "bad client token")
        });
        let desc = write_descriptor(&dir, server_port(&upstream), "hub-tok-123");
        let proxy = HubProxy::with_descriptor_path(desc);
        let resp2 = proxy.handle_status(&HttpRequest::new_test("GET", "/v1/hub/status", ""));
        assert_eq!(resp2.status, 200);
        let j2 = resp2.json_value().unwrap();
        assert_eq!(j2.get_bool("available"), true);
        assert_eq!(j2.get_array("profiles").unwrap().len(), 1);
        assert_eq!(j2.get_array("pages").unwrap().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hub_sessions_bounded_ttl_and_cleared_on_rotation() {
        let dir = temp_dir("sessions");
        let store = Store::new(dir.join("cfg"));
        let tok1 = store.ensure_token().unwrap();

        let proxy = HubProxy::new().with_session_limits(3, Duration::from_secs(60));
        let mut minted = Vec::new();
        for _ in 0..5 {
            let resp = proxy.handle_session(
                &HttpRequest::new_test("POST", "/v1/hub/session", "{}"),
                &store,
            );
            assert_eq!(resp.status, 200);
            let j = resp.json_value().unwrap();
            let s = j.get_str("session_token").to_string();
            assert_eq!(s.len(), 64);
            assert_eq!(
                j.get_str("bootstrap_url"),
                format!("/hub?_vhub_session={}", s)
            );
            minted.push(s);
        }
        assert_eq!(proxy.sessions.len(), 3);
        assert!(!proxy.validate_session(&minted[0], &store));
        assert!(!proxy.validate_session(&minted[1], &store));
        assert!(proxy.validate_session(&minted[4], &store));

        // Token rotation clears all existing sessions immediately.
        let tok2 = store.rotate_token().unwrap();
        assert_ne!(tok1, tok2);
        assert!(!proxy.validate_session(&minted[4], &store));
        assert_eq!(proxy.sessions.len(), 0);

        // Expired TTL sessions are rejected.
        let short = HubProxy::new().with_session_limits(4, Duration::from_millis(1));
        let st = short.sessions.mint(&tok2).unwrap();
        thread::sleep(Duration::from_millis(10));
        assert!(!short.validate_session(&st, &store));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hub_bootstrap_cookie_proxy_headers_and_admin_blocking() {
        let dir = temp_dir("proxy");
        let store = Store::new(dir.join("cfg"));
        let paired_tok = store.ensure_token().unwrap();

        let upstream = TestServer::start(|req: &HttpRequest| {
            let mut m = JsonMap::new();
            m.insert("path", JsonValue::from_str_val(&req.path));
            m.insert("query", JsonValue::from_str_val(&req.raw_query));
            m.insert("host", JsonValue::from_str_val(req.header("Host")));
            m.insert("origin", JsonValue::from_str_val(req.header("Origin")));
            m.insert(
                "client",
                JsonValue::from_str_val(req.header(HUB_CLIENT_HEADER)),
            );
            m.insert("cookie", JsonValue::from_str_val(req.header("Cookie")));
            m.insert("auth", JsonValue::from_str_val(req.header("Authorization")));
            HttpResponse::json(200, &JsonValue::Object(m))
        });
        let port = server_port(&upstream);
        let desc = write_descriptor(&dir, port, "secret-hub-client");
        let proxy = HubProxy::with_descriptor_path(desc);

        // Mint session
        let s_resp = proxy.handle_session(
            &HttpRequest::new_test("POST", "/v1/hub/session", "{}"),
            &store,
        );
        let s_tok = s_resp
            .json_value()
            .unwrap()
            .get_str("session_token")
            .to_string();

        // 1. Bootstrap /hub?_vhub_session=<tok>&show=profile:work strips _vhub_session, sets cookie
        let boot_req = HttpRequest::new_test(
            "GET",
            &format!("/hub?_vhub_session={}&show=profile%3Awork&pages=1,2", s_tok),
            "",
        );
        let boot_resp = proxy.handle_proxy(&boot_req, &store);
        assert_eq!(boot_resp.status, 302);
        assert_eq!(
            boot_resp.header("Location"),
            Some("/hub?show=profile%3Awork&pages=1,2")
        );
        let cookie_hdr = boot_resp.header("Set-Cookie").unwrap();
        assert!(cookie_hdr.contains(&format!("{}={}", HUB_COOKIE_NAME, s_tok)));
        assert!(cookie_hdr.contains("HttpOnly"));
        assert!(cookie_hdr.contains("SameSite=Lax"));
        assert!(cookie_hdr.contains("Path=/"));

        // Invalid _vhub_session is 403
        let bad_boot = HttpRequest::new_test("GET", "/hub?_vhub_session=nope", "");
        assert_eq!(proxy.handle_proxy(&bad_boot, &store).status, 403);

        // 2. Proxying /hub with cookie maps to /, injects client token/Host/Origin, strips user cookie/auth
        let hub_req = HttpRequest::new_test("GET", "/hub?show=profile%3Awork", "")
            .with_header("Cookie", &format!("{}={}", HUB_COOKIE_NAME, s_tok))
            .with_header("Host", "192.168.1.5:7411")
            .with_header("Origin", "http://192.168.1.5:7411")
            .with_header(HUB_CLIENT_HEADER, "spoofed");
        let hub_resp = proxy.handle_proxy(&hub_req, &store);
        assert_eq!(hub_resp.status, 200);
        let echoed = hub_resp.json_value().unwrap();
        assert_eq!(echoed.get_str("path"), "/");
        assert_eq!(echoed.get_str("query"), "show=profile%3Awork");
        assert_eq!(echoed.get_str("host"), format!("127.0.0.1:{}", port));
        assert_eq!(
            echoed.get_str("origin"),
            format!("http://127.0.0.1:{}", port)
        );
        assert_eq!(echoed.get_str("client"), "secret-hub-client");
        assert_eq!(echoed.get_str("cookie"), "");

        // 3. Subresources work with cookie or bearer, reject unauthenticated (401) and bad cookie (403)
        for sub in [
            "/assets/index.js",
            "/api/manifest",
            "/p/agents/decide",
            "/icons/gh.png",
            "/sounds/chime.wav",
            "/ext/claude/widget.js",
            "/favicon.svg",
            "/manifest.json",
        ] {
            assert_eq!(
                proxy
                    .handle_proxy(&HttpRequest::new_test("GET", sub, ""), &store)
                    .status,
                401,
                "unauth {sub}"
            );
            assert_eq!(
                proxy
                    .handle_proxy(
                        &HttpRequest::new_test("GET", sub, "")
                            .with_header("Cookie", "vremote_hub=wrong"),
                        &store
                    )
                    .status,
                403,
                "bad cookie {sub}"
            );
            let ok_cookie = proxy.handle_proxy(
                &HttpRequest::new_test("GET", sub, "")
                    .with_header("Cookie", &format!("{}={}", HUB_COOKIE_NAME, s_tok)),
                &store,
            );
            assert_eq!(ok_cookie.status, 200, "cookie {sub}");
            assert_eq!(ok_cookie.json_value().unwrap().get_str("path"), sub);

            let ok_bearer = proxy.handle_proxy(
                &HttpRequest::new_test("GET", sub, "")
                    .with_header("Authorization", &format!("Bearer {}", paired_tok)),
                &store,
            );
            assert_eq!(ok_bearer.status, 200, "bearer {sub}");
        }

        // 4. Admin and PC-only routes + path traversal are strictly blocked with 403 even with valid auth
        for blocked in [
            "/api/admin/settings",
            "/api/admin",
            "/edit",
            "/edit/index.html",
            "/setup",
            "/app",
            "/hub/../edit",
            "/api//admin/settings",
            "/api/%61dmin/settings",
        ] {
            let r = proxy.handle_proxy(
                &HttpRequest::new_test("GET", blocked, "")
                    .with_header("Authorization", &format!("Bearer {}", paired_tok)),
                &store,
            );
            assert_eq!(r.status, 403, "should block {blocked}");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hub_sse_streams_unbuffered_and_closes_upstream_on_cancel() {
        let dir = temp_dir("sse");
        let store = Store::new(dir.join("cfg"));
        let paired_tok = store.ensure_token().unwrap();

        let (upstream_closed_tx, upstream_closed_rx) = mpsc::channel();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut reader = BufReader::new(sock.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                }
                let _ = sock.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n",
                );
                let chunk1 = b"event: power\ndata: {\"state\":\"sleep\"}\n\n";
                let _ = write!(sock, "{:x}\r\n", chunk1.len());
                let _ = sock.write_all(chunk1);
                let _ = sock.write_all(b"\r\n");
                let _ = sock.flush();

                // Wait until proxy closes the upstream socket on client disconnect.
                let mut buf = [0u8; 16];
                loop {
                    match sock.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                let _ = upstream_closed_tx.send(());
            }
        });

        let desc = write_descriptor(&dir, port, "sse-client-tok");
        let proxy = Arc::new(HubProxy::with_descriptor_path(desc));
        let store_arc = Arc::new(store);

        let proxy_c = Arc::clone(&proxy);
        let store_c = Arc::clone(&store_arc);
        let srv = TestServer::start(move |req: &HttpRequest| proxy_c.handle_proxy(req, &store_c));

        let auth = format!("Bearer {}", paired_tok);
        let (status, _hdrs, mut reader, ctrl) = http_open_stream(
            "GET",
            &format!("{}/api/events", srv.url),
            &[("Authorization", &auth)],
            &[],
        )
        .unwrap();
        assert_eq!(status, 200);

        let mut line1 = String::new();
        let mut line2 = String::new();
        reader.read_line(&mut line1).unwrap();
        reader.read_line(&mut line2).unwrap();
        assert_eq!(line1.trim(), "event: power");
        assert_eq!(line2.trim(), r#"data: {"state":"sleep"}"#);

        // Disconnect client; upstream DashHub connection must close promptly.
        let _ = ctrl.shutdown(Shutdown::Both);
        drop(reader);
        upstream_closed_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("upstream SSE connection should close on client disconnect");

        let _ = fs::remove_dir_all(&dir);
    }
}
