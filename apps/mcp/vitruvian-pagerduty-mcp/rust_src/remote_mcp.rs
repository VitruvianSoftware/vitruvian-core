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

//! A Streamable HTTP MCP client for PagerDuty's official remote MCP server,
//! plus the one REST call pdctl makes itself (snooze, only when the remote
//! server has no snooze tool).

use crate::config;
use crate::util;
use serde_json::{json, Value};
use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The protocol version pdctl asks for; the server may answer with another.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_BODY: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum McpError {
    /// No credentials yet.
    NotConfigured,
    /// 401/403; carries the WWW-Authenticate header, if any.
    Unauthorized(String),
    /// The server forgot our session (404 with a session id).
    SessionExpired,
    Http(u16, String),
    Transport(String),
    Protocol(String),
    Rpc {
        code: i64,
        message: String,
    },
    /// A refused operation (e.g. the audit log could not be written).
    Refused(String),
}

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            McpError::NotConfigured => write!(
                f,
                "PagerDuty is not set up yet: run `{}`",
                config::SETUP_COMMAND
            ),
            McpError::Unauthorized(detail) => {
                if detail.is_empty() {
                    write!(
                        f,
                        "PagerDuty rejected the credentials (401/403): run `pdctl setup --token` or `pdctl login` again"
                    )
                } else {
                    write!(
                        f,
                        "PagerDuty rejected the credentials (401/403: {detail}): run `pdctl setup --token` or `pdctl login` again"
                    )
                }
            }
            McpError::SessionExpired => write!(f, "the MCP session expired"),
            McpError::Http(code, body) => write!(f, "HTTP {code}: {body}"),
            McpError::Transport(m) => write!(f, "network error: {m}"),
            McpError::Protocol(m) => write!(f, "MCP protocol error: {m}"),
            McpError::Rpc { code, message } => write!(f, "MCP error {code}: {message}"),
            McpError::Refused(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for McpError {}

impl McpError {
    pub fn code(&self) -> &'static str {
        match self {
            McpError::NotConfigured => "not_configured",
            McpError::Unauthorized(_) => "unauthorized",
            McpError::SessionExpired => "session_expired",
            McpError::Http(..) => "http_error",
            McpError::Transport(_) => "network_error",
            McpError::Protocol(_) => "protocol_error",
            McpError::Rpc { .. } => "rpc_error",
            McpError::Refused(_) => "refused",
        }
    }
}

/// rustls on ring with the webpki-roots trust store. ring (not aws-lc-rs)
/// is deliberate: it is the vetted provider across this repo; rustls flags
/// its constructor deprecated only for lacking post-quantum key exchange.
#[allow(deprecated)]
pub fn tls_config() -> Arc<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Arc::new(
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("ring supports the default TLS versions")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

/// An HTTP agent: no redirects (so credentials never follow one), HTTPS only
/// unless `allow_http` (loopback endpoints in tests and local proxies).
pub fn http_agent(allow_http: bool) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .tls_config(tls_config())
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(90))
        .timeout_write(Duration::from_secs(30))
        .redirects(0)
        .https_only(!allow_http)
        .user_agent(&format!("pdctl/{}", crate::VERSION))
        .build()
}

/// One tool from the remote `tools/list`.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolInfo {
    pub name: String,
    pub raw: Value,
}

impl ToolInfo {
    pub fn from_value(v: &Value) -> Option<Self> {
        let name = v.get("name")?.as_str()?.to_string();
        Some(Self {
            name,
            raw: v.clone(),
        })
    }

    pub fn input_schema(&self) -> Value {
        self.raw
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({"type": "object"}))
    }

    /// Read-only per the server's annotations, else by name.
    pub fn is_read_only(&self) -> bool {
        if let Some(b) = self
            .raw
            .get("annotations")
            .and_then(|a| a.get("readOnlyHint"))
            .and_then(Value::as_bool)
        {
            return b;
        }
        is_read_only_name(&self.name)
    }
}

/// Name heuristic for tools without annotations: reads start with a read verb.
pub fn is_read_only_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "browse_",
        "get_",
        "list_",
        "search_",
        "describe_",
        "show_",
        "fetch_",
        "find_",
        "read_",
        "query_",
    ]
    .iter()
    .any(|p| n.starts_with(p))
}

/// What snapshot and action code needs from PagerDuty, so it can be tested
/// against a fake.
pub trait Backend: Send + Sync {
    fn tools(&self) -> Result<Vec<ToolInfo>, McpError>;
    /// Raw `tools/call` result (`{content, structuredContent?, isError?}`).
    fn call(&self, name: &str, args: Value) -> Result<Value, McpError>;
    /// `POST /incidents/{id}/snooze` on the REST API.
    fn rest_snooze(&self, incident_id: &str, seconds: u64) -> Result<Value, McpError>;
}

/// The client. Cheap to share; holds the session id.
pub struct RemoteMcp {
    endpoint: String,
    api_base: String,
    auth: Option<String>,
    agent: ureq::Agent,
    session: Mutex<Option<String>>,
    protocol: Mutex<Option<String>>,
    server_info: Mutex<Option<Value>>,
    tools_cache: Mutex<Option<Vec<ToolInfo>>>,
    next_id: AtomicU64,
}

impl RemoteMcp {
    /// `auth` is the full `Authorization` header value.
    pub fn new(endpoint: &str, api_base: &str, auth: Option<String>) -> Result<Self, McpError> {
        if !config::endpoint_allowed(endpoint) {
            return Err(McpError::Refused(format!(
                "refusing endpoint {endpoint}: it must be https:// (or http:// on loopback)"
            )));
        }
        if !config::endpoint_allowed(api_base) {
            return Err(McpError::Refused(format!(
                "refusing API base {api_base}: it must be https:// (or http:// on loopback)"
            )));
        }
        let allow_http = endpoint.starts_with("http://") || api_base.starts_with("http://");
        Ok(Self {
            endpoint: endpoint.to_string(),
            api_base: api_base.trim_end_matches('/').to_string(),
            auth,
            agent: http_agent(allow_http),
            session: Mutex::new(None),
            protocol: Mutex::new(None),
            server_info: Mutex::new(None),
            tools_cache: Mutex::new(None),
            next_id: AtomicU64::new(1),
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn server_info(&self) -> Option<Value> {
        self.server_info.lock().unwrap().clone()
    }

    pub fn session_id(&self) -> Option<String> {
        self.session.lock().unwrap().clone()
    }

    fn secret(&self) -> Option<&str> {
        self.auth
            .as_deref()
            .map(|a| a.rsplit(['=', ' ']).next().unwrap_or(a))
    }

    fn post(&self, body: &Value, expect_id: Option<u64>) -> Result<Option<Value>, McpError> {
        let mut req = self
            .agent
            .post(&self.endpoint)
            .set("Content-Type", "application/json")
            .set("Accept", "application/json, text/event-stream");
        if let Some(a) = &self.auth {
            req = req.set("Authorization", a);
        }
        if let Some(s) = self.session.lock().unwrap().clone() {
            req = req.set("Mcp-Session-Id", &s);
        }
        if let Some(p) = self.protocol.lock().unwrap().clone() {
            req = req.set("MCP-Protocol-Version", &p);
        }
        let had_session = self.session.lock().unwrap().is_some();
        let resp = match req.send_string(&body.to_string()) {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                if code == 401 || code == 403 {
                    let www = r.header("www-authenticate").unwrap_or("").to_string();
                    let body = r
                        .into_string()
                        .unwrap_or_default()
                        .chars()
                        .take(240)
                        .collect::<String>();
                    let scrubbed = util::scrub(&body, self.secret());
                    let detail = match (www.trim().is_empty(), scrubbed.trim().is_empty()) {
                        (false, false) => format!("{www}; {scrubbed}"),
                        (false, true) => www,
                        (true, false) => scrubbed,
                        (true, true) => String::new(),
                    };
                    return Err(McpError::Unauthorized(detail));
                }
                if code == 404 && had_session {
                    return Err(McpError::SessionExpired);
                }
                let text = r.into_string().unwrap_or_default();
                let text: String = text.chars().take(400).collect();
                return Err(McpError::Http(code, util::scrub(&text, self.secret())));
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(McpError::Transport(util::scrub(
                    &t.to_string(),
                    self.secret(),
                )))
            }
        };
        if let Some(s) = resp.header("mcp-session-id") {
            if !s.is_empty() {
                *self.session.lock().unwrap() = Some(s.to_string());
            }
        }
        if resp.status() == 202 || resp.status() == 204 {
            return Ok(None);
        }
        let ctype = resp.content_type().to_ascii_lowercase();
        let reader = resp.into_reader().take(MAX_BODY);
        let msg = if ctype.contains("text/event-stream") {
            read_sse(BufReader::new(reader), expect_id)?
        } else {
            let mut text = String::new();
            BufReader::new(reader)
                .read_to_string(&mut text)
                .map_err(|e| McpError::Transport(e.to_string()))?;
            if text.trim().is_empty() {
                return Ok(None);
            }
            let v: Value = serde_json::from_str(&text)
                .map_err(|e| McpError::Protocol(format!("invalid JSON response: {e}")))?;
            pick_response(v, expect_id)
        };
        match msg {
            None if expect_id.is_some() => Err(McpError::Protocol(
                "the server sent no response to the request".to_string(),
            )),
            None => Ok(None),
            Some(m) => {
                if let Some(err) = m.get("error") {
                    return Err(McpError::Rpc {
                        code: err.get("code").and_then(Value::as_i64).unwrap_or(0),
                        message: err
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown error")
                            .to_string(),
                    });
                }
                Ok(Some(m.get("result").cloned().unwrap_or(Value::Null)))
            }
        }
    }

    fn initialize(&self) -> Result<Value, McpError> {
        *self.session.lock().unwrap() = None;
        *self.protocol.lock().unwrap() = None;
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": "pdctl", "version": crate::VERSION}
            }
        });
        let result = self.post(&body, Some(id))?.unwrap_or(Value::Null);
        let proto = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(PROTOCOL_VERSION)
            .to_string();
        *self.protocol.lock().unwrap() = Some(proto);
        *self.server_info.lock().unwrap() = Some(result.clone());
        self.post(
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            None,
        )?;
        Ok(result)
    }

    /// Initialize once per client.
    pub fn ensure_initialized(&self) -> Result<(), McpError> {
        if self.auth.is_none() {
            return Err(McpError::NotConfigured);
        }
        if self.protocol.lock().unwrap().is_some() {
            return Ok(());
        }
        self.initialize().map(|_| ())
    }

    /// A JSON-RPC request; re-initializes once if the session expired.
    pub fn request(&self, method: &str, params: Value) -> Result<Value, McpError> {
        self.ensure_initialized()?;
        for attempt in 0..2 {
            let id = self.next_id.fetch_add(1, Ordering::SeqCst);
            let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
            match self.post(&body, Some(id)) {
                Ok(v) => return Ok(v.unwrap_or(Value::Null)),
                Err(McpError::SessionExpired) if attempt == 0 => {
                    self.initialize()?;
                }
                Err(e) => return Err(e),
            }
        }
        Err(McpError::SessionExpired)
    }

    /// Every remote tool, following `nextCursor`.
    pub fn list_tools(&self) -> Result<Vec<ToolInfo>, McpError> {
        if let Some(t) = self.tools_cache.lock().unwrap().clone() {
            return Ok(t);
        }
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..20 {
            let params = match &cursor {
                Some(c) => json!({"cursor": c}),
                None => json!({}),
            };
            let r = self.request("tools/list", params)?;
            if let Some(arr) = r.get("tools").and_then(Value::as_array) {
                out.extend(arr.iter().filter_map(ToolInfo::from_value));
            }
            cursor = r
                .get("nextCursor")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }
        *self.tools_cache.lock().unwrap() = Some(out.clone());
        Ok(out)
    }

    pub fn call_tool(&self, name: &str, args: Value) -> Result<Value, McpError> {
        self.request("tools/call", json!({"name": name, "arguments": args}))
    }

    pub fn snooze_via_rest(&self, incident_id: &str, seconds: u64) -> Result<Value, McpError> {
        let Some(auth) = &self.auth else {
            return Err(McpError::NotConfigured);
        };
        if incident_id.is_empty()
            || !incident_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(McpError::Refused(format!(
                "invalid incident id {incident_id:?}"
            )));
        }
        let url = format!("{}/incidents/{incident_id}/snooze", self.api_base);
        let resp = self
            .agent
            .post(&url)
            .set("Authorization", auth)
            .set("Accept", "application/vnd.pagerduty+json;version=2")
            .set("Content-Type", "application/json")
            .send_string(&json!({"duration": seconds}).to_string());
        match resp {
            Ok(r) => {
                let text = r.into_string().unwrap_or_default();
                Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
            }
            Err(ureq::Error::Status(code, r)) => {
                if code == 401 || code == 403 {
                    return Err(McpError::Unauthorized(String::new()));
                }
                let text: String = r
                    .into_string()
                    .unwrap_or_default()
                    .chars()
                    .take(400)
                    .collect();
                Err(McpError::Http(code, util::scrub(&text, self.secret())))
            }
            Err(ureq::Error::Transport(t)) => Err(McpError::Transport(util::scrub(
                &t.to_string(),
                self.secret(),
            ))),
        }
    }
}

impl Backend for RemoteMcp {
    fn tools(&self) -> Result<Vec<ToolInfo>, McpError> {
        self.list_tools()
    }
    fn call(&self, name: &str, args: Value) -> Result<Value, McpError> {
        self.call_tool(name, args)
    }
    fn rest_snooze(&self, incident_id: &str, seconds: u64) -> Result<Value, McpError> {
        self.snooze_via_rest(incident_id, seconds)
    }
}

fn pick_response(v: Value, expect_id: Option<u64>) -> Option<Value> {
    match v {
        Value::Array(items) => items
            .into_iter()
            .find(|m| expect_id.is_none_or(|id| id_matches(m, id))),
        m if expect_id.is_none_or(|id| id_matches(&m, id)) => Some(m),
        _ => None,
    }
}

fn id_matches(m: &Value, id: u64) -> bool {
    if m.get("method").is_some() {
        return false; // a server request or notification, not our response
    }
    match m.get("id") {
        Some(Value::Number(n)) => n.as_u64() == Some(id),
        Some(Value::String(s)) => s == &id.to_string(),
        _ => false,
    }
}

/// Read an SSE stream until the response to `expect_id` arrives.
pub fn read_sse<R: BufRead>(reader: R, expect_id: Option<u64>) -> Result<Option<Value>, McpError> {
    let mut data = String::new();
    let handle = |data: &mut String| -> Option<Value> {
        if data.is_empty() {
            return None;
        }
        let parsed = serde_json::from_str::<Value>(data).ok();
        data.clear();
        parsed.and_then(|v| pick_response(v, expect_id))
    };
    for line in reader.lines() {
        let line = line.map_err(|e| McpError::Transport(e.to_string()))?;
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            if let Some(v) = handle(&mut data) {
                return Ok(Some(v));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        }
        // `event:`, `id:`, `retry:` and comments carry nothing we need.
    }
    Ok(handle(&mut data))
}

/// The useful payload of a `tools/call` result: `structuredContent`, else
/// the text content parsed as JSON when it is JSON, else the text.
pub fn result_payload(result: &Value) -> Value {
    if let Some(sc) = result.get("structuredContent") {
        if !sc.is_null() {
            // FastMCP wraps non-object returns as {"result": ...}.
            if let Some(obj) = sc.as_object() {
                if obj.len() == 1 {
                    if let Some(inner) = obj.get("result") {
                        return inner.clone();
                    }
                }
            }
            return sc.clone();
        }
    }
    let texts: Vec<&str> = result
        .get("content")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    if texts.len() == 1 {
        if let Ok(v) = serde_json::from_str::<Value>(texts[0]) {
            return v;
        }
    }
    Value::String(texts.join("\n"))
}

pub fn result_is_error(result: &Value) -> bool {
    result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// A loopback mock of PagerDuty's remote MCP server and REST API for tests.
#[cfg(test)]
pub(crate) mod mock {
    use serde_json::{json, Value};
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone)]
    pub struct Request {
        #[allow(dead_code)]
        pub method: String,
        pub path: String,
        pub headers: HashMap<String, String>,
        pub body: String,
    }

    impl Request {
        pub fn json(&self) -> Value {
            serde_json::from_str(&self.body).unwrap_or(Value::Null)
        }
    }

    pub struct Response {
        pub status: u16,
        pub headers: Vec<(String, String)>,
        pub body: String,
    }

    pub type Handler = Arc<dyn Fn(&Request) -> Response + Send + Sync>;

    pub struct Server {
        pub url: String,
        pub requests: Arc<Mutex<Vec<Request>>>,
    }

    pub fn start(handler: Handler) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let reqs = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let handler = handler.clone();
                let reqs = reqs.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() {
                        return;
                    }
                    let mut parts = line.split_whitespace();
                    let method = parts.next().unwrap_or("").to_string();
                    let path = parts.next().unwrap_or("").to_string();
                    let mut headers = HashMap::new();
                    loop {
                        let mut h = String::new();
                        if reader.read_line(&mut h).unwrap_or(0) == 0 {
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
                    let mut body = vec![0u8; len];
                    let _ = reader.read_exact(&mut body);
                    let req = Request {
                        method,
                        path,
                        headers,
                        body: String::from_utf8_lossy(&body).to_string(),
                    };
                    reqs.lock().unwrap().push(req.clone());
                    let resp = handler(&req);
                    let mut out = format!(
                        "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                        resp.status,
                        resp.body.len()
                    );
                    for (k, v) in &resp.headers {
                        out.push_str(&format!("{k}: {v}\r\n"));
                    }
                    out.push_str("\r\n");
                    out.push_str(&resp.body);
                    let _ = stream.write_all(out.as_bytes());
                    let _ = stream.flush();
                });
            }
        });
        Server { url, requests }
    }

    pub const TOKEN: &str = "test-token-0123456789";

    fn json_resp(v: Value, session: Option<&str>) -> Response {
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        if let Some(s) = session {
            headers.push(("Mcp-Session-Id".to_string(), s.to_string()));
        }
        Response {
            status: 200,
            headers,
            body: v.to_string(),
        }
    }

    fn sse_resp(v: Value) -> Response {
        Response {
            status: 200,
            headers: vec![("Content-Type".to_string(), "text/event-stream".to_string())],
            body: format!(
                ": keepalive\n\nevent: message\ndata: {}\n\nevent: message\ndata: {}\n\n",
                json!({"jsonrpc":"2.0","method":"notifications/progress","params":{}}),
                v
            ),
        }
    }

    pub fn incident(id: &str, number: u64, title: &str, status: &str, svc: &str) -> Value {
        json!({
            "id": id,
            "incident_number": number,
            "title": title,
            "status": status,
            "urgency": "high",
            "priority": {"summary": "P1"},
            "service": {"id": format!("S{svc}"), "summary": svc, "type": "service_reference"},
            "html_url": format!("https://acme.pagerduty.com/incidents/{id}"),
            "created_at": "2026-12-08T20:00:00Z",
            "updated_at": "2026-12-08T20:05:00Z",
            "assignments": [{"assignee": {"id": "PME", "summary": "Pat Oncall"}}],
            "escalation_policy": {"id": "PEP", "summary": "Primary"},
            "last_status_change_at": "2026-12-08T20:05:00Z"
        })
    }

    pub struct PdOptions {
        /// Answer tools/call over SSE instead of JSON.
        pub sse: bool,
        /// Offer a snooze tool on tools/list.
        pub snooze_tool: bool,
    }

    /// A PagerDuty-like remote MCP server.
    pub fn pagerduty(opts: PdOptions) -> Server {
        let sessions = Arc::new(Mutex::new(0u32));
        start(Arc::new(move |req: &Request| {
            let auth = req
                .headers
                .get("authorization")
                .cloned()
                .unwrap_or_default();
            if auth != format!("Token token={TOKEN}") {
                return Response {
                    status: 401,
                    headers: vec![(
                        "WWW-Authenticate".into(),
                        "Bearer resource_metadata=\"/.well-known/oauth-protected-resource\"".into(),
                    )],
                    body: "unauthorized".into(),
                };
            }
            if req.path.starts_with("/rest/incidents/") && req.path.ends_with("/snooze") {
                return json_resp(
                    json!({"incident": {"id": "P1", "status": "acknowledged"}}),
                    None,
                );
            }
            let msg = req.json();
            let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
            let id = msg.get("id").cloned().unwrap_or(Value::Null);
            if method != "initialize"
                && req.headers.get("mcp-session-id").map(String::as_str) != Some("sess-1")
            {
                return Response {
                    status: 400,
                    headers: vec![],
                    body: "missing session".into(),
                };
            }
            match method {
                "initialize" => {
                    *sessions.lock().unwrap() += 1;
                    json_resp(
                        json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"pagerduty-mock","version":"1"}}}),
                        Some("sess-1"),
                    )
                }
                "notifications/initialized" => Response {
                    status: 202,
                    headers: vec![],
                    body: String::new(),
                },
                "tools/list" => {
                    let mut tools = vec![
                        json!({"name":"get_user_data","inputSchema":{"type":"object","properties":{}},"annotations":{"readOnlyHint":true}}),
                        json!({"name":"list_incidents","inputSchema":{"type":"object","properties":{"query_model":{"$ref":"#/$defs/IncidentQuery"}},"required":["query_model"],"$defs":{"IncidentQuery":{"type":"object","properties":{"status":{"type":"array"},"request_scope":{"type":"string"},"limit":{"type":"integer"}}}}}}),
                        json!({"name":"list_services","inputSchema":{"type":"object","properties":{"query_model":{"type":"object","properties":{"limit":{"type":"integer"}}}}}}),
                        json!({"name":"list_oncalls","inputSchema":{"type":"object","properties":{"query_model":{"type":"object","properties":{"limit":{"type":"integer"},"earliest":{"type":"boolean"}}}}}}),
                        json!({"name":"manage_incidents","inputSchema":{"type":"object","properties":{"manage_request":{"type":"object","properties":{"incident_ids":{"type":"array"},"status":{"type":"string"},"escalation_level":{"type":"integer"},"assignement":{"type":"object","properties":{"user_ids":{"type":"array"}}}}}}}}),
                        json!({"name":"add_note_to_incident","inputSchema":{"type":"object","properties":{"incident_id":{"type":"string"},"note":{"type":"string"}}}}),
                    ];
                    if opts.snooze_tool {
                        tools.push(json!({"name":"snooze_incident","inputSchema":{"type":"object","properties":{"incident_id":{"type":"string"},"duration":{"type":"integer"}}}}));
                    }
                    json_resp(
                        json!({"jsonrpc":"2.0","id":id,"result":{"tools":tools}}),
                        None,
                    )
                }
                "tools/call" => {
                    let name = msg["params"]["name"].as_str().unwrap_or("");
                    let args = msg["params"]["arguments"].clone();
                    let payload = match name {
                        "get_user_data" => {
                            json!({"id":"PME","name":"Pat Oncall","email":"pat@example.com"})
                        }
                        "list_incidents" => json!({"response":[
                            incident("P1", 101, "High CPU on api-gateway", "triggered", "api-gateway"),
                            incident("P2", 102, "Disk full on db-1", "acknowledged", "database"),
                        ]}),
                        "list_services" => json!({"response":[
                            {"id":"Sapi-gateway","name":"api-gateway","status":"critical","html_url":"https://acme.pagerduty.com/services/Sapi"},
                            {"id":"Sdatabase","name":"database","status":"warning"},
                            {"id":"Sweb","name":"web","status":"active"}
                        ]}),
                        "list_oncalls" => json!({"response":[
                            {"user":{"id":"PME","summary":"Pat Oncall"},"schedule":{"id":"SCH1","summary":"Primary rotation"},"escalation_policy":{"id":"PEP","summary":"Primary"},"escalation_level":1,"start":"2026-12-08T00:00:00Z","end":"2026-12-09T00:00:00Z"},
                            {"user":{"id":"POTHER","summary":"Sam"},"schedule":null,"escalation_policy":{"id":"PEP","summary":"Primary"},"escalation_level":2,"start":null,"end":null}
                        ]}),
                        _ => json!({"ok": true, "tool": name, "arguments": args}),
                    };
                    let result = json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":payload.to_string()}],"isError":false}});
                    if opts.sse {
                        sse_resp(result)
                    } else {
                        json_resp(result, None)
                    }
                }
                _ => json_resp(
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"nope"}}),
                    None,
                ),
            }
        }))
    }

    pub fn auth_header() -> Option<String> {
        Some(format!("Token token={TOKEN}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(server: &mock::Server, auth: Option<String>) -> RemoteMcp {
        RemoteMcp::new(
            &format!("{}/mcp", server.url),
            &format!("{}/rest", server.url),
            auth,
        )
        .unwrap()
    }

    #[test]
    fn initializes_with_session_and_lists_tools() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: false,
        });
        let c = client(&server, mock::auth_header());
        let tools = c.list_tools().unwrap();
        assert!(tools.iter().any(|t| t.name == "list_incidents"));
        assert_eq!(c.session_id().as_deref(), Some("sess-1"));
        let reqs = server.requests.lock().unwrap();
        assert_eq!(reqs[0].json()["method"], "initialize");
        assert_eq!(reqs[1].json()["method"], "notifications/initialized");
        assert_eq!(
            reqs[2].headers.get("mcp-session-id").map(String::as_str),
            Some("sess-1")
        );
        assert_eq!(
            reqs[2]
                .headers
                .get("mcp-protocol-version")
                .map(String::as_str),
            Some("2025-06-18")
        );
        assert!(reqs[0]
            .headers
            .get("accept")
            .unwrap()
            .contains("text/event-stream"));
    }

    #[test]
    fn calls_tools_over_sse() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: true,
            snooze_tool: false,
        });
        let c = client(&server, mock::auth_header());
        let r = c.call_tool("get_user_data", json!({})).unwrap();
        assert_eq!(result_payload(&r)["name"], "Pat Oncall");
    }

    #[test]
    fn bad_credentials_are_unauthorized_and_never_echoed() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: false,
        });
        let wrong = "wrong-secret-value";
        let c = client(&server, Some(format!("Token token={wrong}")));
        let err = c.list_tools().unwrap_err();
        assert!(matches!(err, McpError::Unauthorized(_)));
        assert!(!err.to_string().contains(wrong));
    }

    #[test]
    fn no_credentials_is_not_configured() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: false,
        });
        let c = client(&server, None);
        assert_eq!(c.list_tools().unwrap_err(), McpError::NotConfigured);
        assert!(server.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn rest_snooze_posts_duration() {
        let server = mock::pagerduty(mock::PdOptions {
            sse: false,
            snooze_tool: false,
        });
        let c = client(&server, mock::auth_header());
        c.snooze_via_rest("P1", 3600).unwrap();
        let reqs = server.requests.lock().unwrap();
        let last = reqs.last().unwrap();
        assert_eq!(last.path, "/rest/incidents/P1/snooze");
        assert_eq!(last.json()["duration"], 3600);
        assert!(c.snooze_via_rest("../x", 1).is_err());
    }

    #[test]
    fn refuses_plain_http_off_loopback() {
        assert!(
            RemoteMcp::new("http://example.com/mcp", "https://api.pagerduty.com", None).is_err()
        );
    }

    #[test]
    fn sse_reader_skips_notifications_and_joins_data_lines() {
        let stream = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"x\"}\n\ndata: {\"jsonrpc\":\"2.0\",\ndata: \"id\":7,\"result\":{\"a\":1}}\n\n";
        let v = read_sse(stream.as_bytes(), Some(7)).unwrap().unwrap();
        assert_eq!(v["result"]["a"], 1);
    }

    #[test]
    fn payload_prefers_structured_content() {
        let r = json!({"structuredContent": {"result": [1, 2]}, "content": []});
        assert_eq!(result_payload(&r), json!([1, 2]));
        let r = json!({"content": [{"type": "text", "text": "plain"}]});
        assert_eq!(result_payload(&r), json!("plain"));
    }

    #[test]
    fn read_only_detection() {
        let t = ToolInfo::from_value(&json!({"name": "manage_incidents"})).unwrap();
        assert!(!t.is_read_only());
        let t = ToolInfo::from_value(&json!({"name": "list_incidents"})).unwrap();
        assert!(t.is_read_only());
        let t = ToolInfo::from_value(
            &json!({"name": "list_x", "annotations": {"readOnlyHint": false}}),
        )
        .unwrap();
        assert!(!t.is_read_only());
    }
}
