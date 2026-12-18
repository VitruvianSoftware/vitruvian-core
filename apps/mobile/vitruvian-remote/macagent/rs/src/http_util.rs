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

//! Zero-dependency (std-only) HTTP/1.1 + SSE server, client, and test harness.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use vitruvian_remote_macagent_metrics::{JsonMap, JsonValue};

#[derive(Debug, Clone)]
pub struct CancelToken {
    flag: Arc<(Mutex<bool>, Condvar)>,
    on_cancel: Arc<Mutex<Vec<Arc<Condvar>>>>,
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            flag: Arc::new((Mutex::new(false), Condvar::new())),
            on_cancel: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn cancel(&self) {
        let (lock, cvar) = &*self.flag;
        if let Ok(mut guard) = lock.lock() {
            *guard = true;
            cvar.notify_all();
        }
        if let Ok(listeners) = self.on_cancel.lock() {
            for cv in listeners.iter() {
                cv.notify_all();
            }
        }
    }

    /// Registers a secondary `Condvar` to notify when `cancel()` fires, so
    /// callers waiting on custom wake conditions exit immediately on shutdown.
    pub fn register_wake_condvar(&self, cv: Arc<Condvar>) {
        if let Ok(mut listeners) = self.on_cancel.lock() {
            listeners.push(Arc::clone(&cv));
        }
        if self.is_cancelled() {
            cv.notify_all();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        let (lock, _) = &*self.flag;
        lock.lock().map(|g| *g).unwrap_or(true)
    }

    /// Waits up to `timeout` for cancellation; returns `true` if cancelled.
    pub fn wait_timeout(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.flag;
        let Ok(guard) = lock.lock() else {
            return true;
        };
        if *guard {
            return true;
        }
        let Ok((guard, _)) = cvar.wait_timeout(guard, timeout) else {
            return true;
        };
        *guard
    }

    pub fn inner_pair(&self) -> Arc<(Mutex<bool>, Condvar)> {
        Arc::clone(&self.flag)
    }
}

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub raw_query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub remote_addr: String,
    pub host: String,
    pub cancel: CancelToken,
}

impl Default for HttpRequest {
    fn default() -> Self {
        Self {
            method: "GET".to_string(),
            path: "/".to_string(),
            raw_query: String::new(),
            headers: Vec::new(),
            body: Vec::new(),
            remote_addr: "127.0.0.1:50000".to_string(),
            host: "127.0.0.1:7411".to_string(),
            cancel: CancelToken::new(),
        }
    }
}

impl HttpRequest {
    pub fn new(
        method: impl Into<String>,
        target: impl Into<String>,
        body: impl Into<Vec<u8>>,
    ) -> Self {
        let target = target.into();
        let (path, raw_query) = match target.split_once('?') {
            Some((p, q)) => (p.to_string(), q.to_string()),
            None => (target, String::new()),
        };
        Self {
            method: method.into(),
            path,
            raw_query,
            headers: Vec::new(),
            body: body.into(),
            remote_addr: "127.0.0.1:50000".to_string(),
            host: "127.0.0.1:7411".to_string(),
            cancel: CancelToken::new(),
        }
    }

    pub fn new_test(
        method: impl Into<String>,
        target: impl Into<String>,
        body: impl AsRef<[u8]>,
    ) -> Self {
        Self::new(method, target, body.as_ref().to_vec())
    }

    pub fn with_header(mut self, name: impl Into<String>, val: impl Into<String>) -> Self {
        self.set_header(name, val);
        self
    }

    pub fn with_remote_addr(mut self, addr: impl Into<String>) -> Self {
        self.remote_addr = addr.into();
        self
    }

    pub fn set_header(&mut self, name: impl Into<String>, val: impl Into<String>) {
        let name = name.into();
        let val = val.into();
        if name.eq_ignore_ascii_case("host") {
            self.host = val.clone();
        }
        if let Some((_, existing)) = self
            .headers
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(&name))
        {
            *existing = val;
        } else {
            self.headers.push((name, val));
        }
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    pub fn header_opt(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn body_str(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn body_string(&self) -> String {
        self.body_str()
    }

    pub fn json(&self) -> Result<JsonValue, String> {
        self.json_with_limit(MAX_REQUEST_BODY)
    }

    /// Parses the request body as JSON up to `max_bytes` (for large media/image payloads).
    pub fn json_with_limit(&self, max_bytes: usize) -> Result<JsonValue, String> {
        if self.body.is_empty() {
            return Err("invalid JSON body: EOF".to_string());
        }
        if self.body.len() > max_bytes {
            return Err(format!(
                "JSON body exceeds maximum size of {} bytes",
                max_bytes
            ));
        }
        let s = std::str::from_utf8(&self.body).map_err(|e| format!("invalid JSON body: {}", e))?;
        JsonValue::parse(s).map_err(|e| format!("invalid JSON body: {}", e))
    }

    pub fn query_param(&self, key: &str) -> Option<String> {
        self.query_params().remove(key)
    }

    pub fn query_params(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        if self.raw_query.is_empty() {
            return map;
        }
        for pair in self.raw_query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = match pair.split_once('=') {
                Some((k, v)) => (url_decode(k), url_decode(v)),
                None => (url_decode(pair), String::new()),
            };
            map.insert(k, v);
        }
        map
    }
}

pub fn url_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub const MAX_REQUEST_BODY: usize = 1 << 20;

pub trait SseSink {
    fn write_event(&mut self, event: &str, data: &str) -> std::io::Result<()>;
}

pub struct StreamSseSink<'a> {
    writer: &'a mut dyn Write,
}

impl<'a> StreamSseSink<'a> {
    pub fn new(writer: &'a mut dyn Write) -> Self {
        Self { writer }
    }
}

impl<'a> SseSink for StreamSseSink<'a> {
    fn write_event(&mut self, event: &str, data: &str) -> std::io::Result<()> {
        write!(self.writer, "event: {}\ndata: {}\n\n", event, data)?;
        self.writer.flush()
    }
}

pub enum HttpResponseBody {
    Bytes(Vec<u8>),
    Sse(Mutex<Option<Box<dyn FnOnce(&mut dyn SseSink, CancelToken) + Send>>>),
    Stream(Mutex<Option<Box<dyn FnOnce(&mut dyn Write, CancelToken) + Send>>>),
}

pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: HttpResponseBody,
}

impl HttpResponse {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: HttpResponseBody::Bytes(body.into()),
        }
    }

    pub fn json(status: u16, val: &JsonValue) -> Self {
        let mut resp = Self::new(status, format!("{}\n", val.to_json_string()).into_bytes());
        resp.set_header("Content-Type", "application/json");
        resp.set_header("Cache-Control", "no-store");
        resp
    }

    pub fn json_str(status: u16, raw_json: &str) -> Self {
        let mut s = raw_json.to_string();
        if !s.ends_with('\n') {
            s.push('\n');
        }
        let mut resp = Self::new(status, s.into_bytes());
        resp.set_header("Content-Type", "application/json");
        resp.set_header("Cache-Control", "no-store");
        resp
    }

    pub fn json_error(status: u16, msg: &str) -> Self {
        let mut m = JsonMap::new();
        m.insert("error", JsonValue::from_str_val(msg));
        Self::json(status, &JsonValue::Object(m))
    }

    pub fn error(status: u16, msg: &str) -> Self {
        Self::json_error(status, msg)
    }

    pub fn method_not_allowed(allow: &str) -> Self {
        let mut resp = Self::json_error(405, &format!("method not allowed; want {}", allow));
        resp.set_header("Allow", allow);
        resp
    }

    pub fn html(status: u16, html: &str) -> Self {
        let mut resp = Self::new(status, html.as_bytes().to_vec());
        resp.set_header("Content-Type", "text/html; charset=utf-8");
        resp.set_header("Cache-Control", "no-store");
        resp
    }

    pub fn sse<F>(f: F) -> Self
    where
        F: FnOnce(&mut dyn SseSink, CancelToken) + Send + 'static,
    {
        let mut headers = Vec::new();
        headers.push(("Content-Type".to_string(), "text/event-stream".to_string()));
        headers.push(("Cache-Control".to_string(), "no-store".to_string()));
        headers.push(("X-Accel-Buffering".to_string(), "no".to_string()));
        Self {
            status: 200,
            headers,
            body: HttpResponseBody::Sse(Mutex::new(Some(Box::new(f)))),
        }
    }

    pub fn stream<F>(status: u16, headers: Vec<(String, String)>, f: F) -> Self
    where
        F: FnOnce(&mut dyn Write, CancelToken) + Send + 'static,
    {
        Self {
            status,
            headers,
            body: HttpResponseBody::Stream(Mutex::new(Some(Box::new(f)))),
        }
    }

    pub fn with_header(mut self, name: impl Into<String>, val: impl Into<String>) -> Self {
        self.set_header(name, val);
        self
    }

    pub fn set_header(&mut self, name: impl Into<String>, val: impl Into<String>) {
        let name = name.into();
        let val = val.into();
        if let Some((_, existing)) = self
            .headers
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(&name))
        {
            *existing = val;
        } else {
            self.headers.push((name, val));
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn body_bytes(&self) -> Vec<u8> {
        match &self.body {
            HttpResponseBody::Bytes(b) => b.clone(),
            HttpResponseBody::Sse(m) => {
                let mut buf = Vec::new();
                if let Ok(mut guard) = m.lock() {
                    if let Some(f) = guard.take() {
                        let mut sink = StreamSseSink::new(&mut buf);
                        f(&mut sink, CancelToken::new());
                    }
                }
                buf
            }
            HttpResponseBody::Stream(m) => {
                let mut buf = Vec::new();
                if let Ok(mut guard) = m.lock() {
                    if let Some(f) = guard.take() {
                        f(&mut buf, CancelToken::new());
                    }
                }
                buf
            }
        }
    }

    pub fn body_string(&self) -> String {
        String::from_utf8_lossy(&self.body_bytes()).into_owned()
    }

    pub fn json_value(&self) -> Result<JsonValue, String> {
        let s = self.body_string();
        JsonValue::parse(&s)
    }
}

pub trait HttpHandler: Send + Sync + 'static {
    fn handle(&self, req: &HttpRequest) -> HttpResponse;
}

impl<F> HttpHandler for F
where
    F: Fn(&HttpRequest) -> HttpResponse + Send + Sync + 'static,
{
    fn handle(&self, req: &HttpRequest) -> HttpResponse {
        (self)(req)
    }
}

fn status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        410 => "Gone",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

/// Serves a single HTTP connection.
pub fn serve_http_connection(mut stream: TcpStream, handler: Arc<dyn HttpHandler>) {
    let remote_addr = stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| "127.0.0.1:0".to_string());

    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);

    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = req_line.trim().split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0].to_string();
    let target = parts[1];
    let (path, raw_query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };

    let mut headers = Vec::new();
    let mut content_length: usize = 0;
    let mut is_chunked = false;
    let mut host = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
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
                content_length = val.parse::<usize>().unwrap_or(0);
            }
            if key.eq_ignore_ascii_case("transfer-encoding")
                && val
                    .split(',')
                    .any(|part| part.trim().eq_ignore_ascii_case("chunked"))
            {
                is_chunked = true;
            }
            if key.eq_ignore_ascii_case("host") {
                host = val.clone();
            }
            headers.push((key, val));
        }
    }

    let max_body_bytes: usize = if path == "/v1/share/file"
        || path == "/v1/phone/files/upload"
        || path == "/v1/kdeconnect/share"
    {
        256 * 1024 * 1024
    } else {
        16 * 1024 * 1024
    };
    let body = if is_chunked {
        match read_chunked_body(&mut reader, max_body_bytes) {
            Ok(b) => b,
            Err((status, reason, msg)) => {
                write_immediate_error(&mut stream, status, reason, &msg);
                return;
            }
        }
    } else {
        if content_length > max_body_bytes {
            write_immediate_error(
                &mut stream,
                413,
                "Payload Too Large",
                &format!("payload exceeds maximum size of {} bytes", max_body_bytes),
            );
            return;
        }
        let mut body = vec![0u8; content_length];
        if content_length > 0 && reader.read_exact(&mut body).is_err() {
            return;
        }
        body
    };

    let cancel = CancelToken::new();
    let done = Arc::new(AtomicBool::new(false));
    if let Ok(mut watch_stream) = stream.try_clone() {
        let cancel_clone = cancel.clone();
        let done_clone = Arc::clone(&done);
        thread::spawn(move || {
            let mut buf = [0u8; 1];
            let _ = watch_stream.read(&mut buf);
            if !done_clone.load(Ordering::SeqCst) {
                cancel_clone.cancel();
            }
        });
    }

    let req = HttpRequest {
        method,
        path,
        raw_query,
        headers,
        body,
        remote_addr,
        host,
        cancel: cancel.clone(),
    };

    let resp = handler.handle(&req);
    let reason = status_reason(resp.status);

    match resp.body {
        HttpResponseBody::Bytes(bytes) => {
            let mut header_str = format!(
                "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                resp.status,
                reason,
                bytes.len()
            );
            for (k, v) in &resp.headers {
                header_str.push_str(&format!("{}: {}\r\n", k, v));
            }
            header_str.push_str("\r\n");
            let _ = stream.write_all(header_str.as_bytes());
            if req.method != "HEAD" && !bytes.is_empty() {
                let _ = stream.write_all(&bytes);
            }
            let _ = stream.flush();
        }
        HttpResponseBody::Sse(sse_mutex) => {
            let mut header_str = format!(
                "HTTP/1.1 {} {}\r\nConnection: close\r\n",
                resp.status, reason
            );
            for (k, v) in &resp.headers {
                header_str.push_str(&format!("{}: {}\r\n", k, v));
            }
            header_str.push_str("\r\n");
            if stream.write_all(header_str.as_bytes()).is_ok() && stream.flush().is_ok() {
                if let Ok(mut guard) = sse_mutex.lock() {
                    if let Some(sse_fn) = guard.take() {
                        let mut sink = StreamSseSink::new(&mut stream);
                        sse_fn(&mut sink, cancel.clone());
                    }
                }
            }
        }
        HttpResponseBody::Stream(stream_mutex) => {
            let mut header_str = format!(
                "HTTP/1.1 {} {}\r\nConnection: close\r\n",
                resp.status, reason
            );
            for (k, v) in &resp.headers {
                header_str.push_str(&format!("{}: {}\r\n", k, v));
            }
            header_str.push_str("\r\n");
            if stream.write_all(header_str.as_bytes()).is_ok() && stream.flush().is_ok() {
                if req.method != "HEAD" {
                    if let Ok(mut guard) = stream_mutex.lock() {
                        if let Some(stream_fn) = guard.take() {
                            stream_fn(&mut stream, cancel.clone());
                        }
                    }
                }
            }
        }
    }

    done.store(true, Ordering::SeqCst);
    cancel.cancel();
    let _ = stream.shutdown(Shutdown::Both);
}

fn write_immediate_error(stream: &mut TcpStream, status: u16, reason: &str, message: &str) {
    let resp = HttpResponse::json_error(status, message);
    let bytes = match resp.body {
        HttpResponseBody::Bytes(b) => b,
        HttpResponseBody::Sse(_) | HttpResponseBody::Stream(_) => Vec::new(),
    };
    let mut header_str = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        status,
        reason,
        bytes.len()
    );
    for (k, v) in &resp.headers {
        header_str.push_str(&format!("{}: {}\r\n", k, v));
    }
    header_str.push_str("\r\n");
    let _ = stream.write_all(header_str.as_bytes());
    if !bytes.is_empty() {
        let _ = stream.write_all(&bytes);
    }
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}

fn read_chunked_body<R: std::io::BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Vec<u8>, (u16, &'static str, String)> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        let n = reader
            .read_line(&mut size_line)
            .map_err(|_| (400, "Bad Request", "truncated chunked stream".to_string()))?;
        if n == 0 || size_line.len() > 256 {
            return Err((400, "Bad Request", "invalid chunk header".to_string()));
        }
        let trimmed = size_line.trim_end_matches(['\r', '\n']);
        let hex_part = trimmed
            .split_once(';')
            .map(|(h, _)| h)
            .unwrap_or(trimmed)
            .trim();
        let chunk_len = usize::from_str_radix(hex_part, 16)
            .map_err(|_| (400, "Bad Request", "invalid chunk size".to_string()))?;
        if chunk_len == 0 {
            loop {
                let mut trailer = String::new();
                if reader.read_line(&mut trailer).unwrap_or(0) == 0 {
                    break;
                }
                if trailer == "\r\n" || trailer == "\n" {
                    break;
                }
            }
            return Ok(out);
        }
        let new_len = out.len().checked_add(chunk_len).ok_or_else(|| {
            (
                413,
                "Payload Too Large",
                format!("payload exceeds maximum size of {} bytes", max_bytes),
            )
        })?;
        if new_len > max_bytes {
            return Err((
                413,
                "Payload Too Large",
                format!("payload exceeds maximum size of {} bytes", max_bytes),
            ));
        }
        let start = out.len();
        out.resize(new_len, 0);
        reader
            .read_exact(&mut out[start..new_len])
            .map_err(|_| (400, "Bad Request", "truncated chunk payload".to_string()))?;
        let mut crlf = String::new();
        let tn = reader
            .read_line(&mut crlf)
            .map_err(|_| (400, "Bad Request", "missing chunk terminator".to_string()))?;
        if tn == 0 || !crlf.trim_end_matches(['\r', '\n']).is_empty() {
            return Err((400, "Bad Request", "malformed chunk terminator".to_string()));
        }
    }
}

pub fn serve_listener(listener: TcpListener, handler: Arc<dyn HttpHandler>, cancel: CancelToken) {
    for incoming in listener.incoming() {
        if cancel.is_cancelled() {
            break;
        }
        match incoming {
            Ok(stream) => {
                let h = Arc::clone(&handler);
                thread::spawn(move || {
                    serve_http_connection(stream, h);
                });
            }
            Err(_) => break,
        }
    }
}

/// An in-process ephemeral HTTP server on `127.0.0.1:0` (equivalent to `httptest.Server`).
pub struct TestServer {
    pub url: String,
    pub addr: String,
    stop: Arc<AtomicBool>,
    log_sink: Arc<Mutex<Option<Arc<LogSink>>>>,
}

impl TestServer {
    pub fn start<H: HttpHandler>(handler: H) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let local_addr = listener.local_addr().expect("local_addr");
        let addr = local_addr.to_string();
        let url = format!("http://{}", addr);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let handler_arc: Arc<dyn HttpHandler> = Arc::new(handler);
        let log_sink = Arc::new(Mutex::new(current_thread_log_sink()));
        let log_sink_accept = Arc::clone(&log_sink);

        thread::spawn(move || {
            for incoming in listener.incoming() {
                if stop_clone.load(Ordering::SeqCst) {
                    break;
                }
                match incoming {
                    Ok(stream) => {
                        let h = Arc::clone(&handler_arc);
                        let conn_sink = log_sink_accept
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        thread::spawn(move || {
                            let _log_guard = ThreadLogGuard::install(conn_sink);
                            serve_http_connection(stream, h);
                        });
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            url,
            addr,
            stop,
            log_sink,
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn capture_logs(&self) -> LogCapture {
        LogCapture::for_server(self)
    }

    pub fn close(&self) {
        if !self.stop.swap(true, Ordering::SeqCst) {
            let _ = TcpStream::connect(&self.addr);
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Debug, Clone)]
pub struct ClientResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl ClientResponse {
    pub fn header(&self, name: &str) -> &str {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    pub fn body_string(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Result<JsonValue, String> {
        JsonValue::parse(&self.body_string())
    }
}

pub fn parse_http_url(url: &str) -> Result<(String, String), String> {
    let without_scheme = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(url);
    match without_scheme.split_once('/') {
        Some((host_port, rest)) => Ok((host_port.to_string(), format!("/{}", rest))),
        None => Ok((without_scheme.to_string(), "/".to_string())),
    }
}

/// Tests only: makes closing `stream` reset it, so its port is free at once.
/// The tests open several hundred connections a run, and a normal close
/// holds the client's port for 30 s on macOS (2 x MSL); runs side by side
/// used up every local port and binds failed with "Can't assign requested
/// address". std has no stable `set_linger`, so this calls setsockopt.
#[cfg(test)]
fn close_without_time_wait(stream: &TcpStream) {
    use std::os::fd::AsRawFd;
    #[repr(C)]
    struct Linger {
        l_onoff: i32,
        l_linger: i32,
    }
    extern "C" {
        fn setsockopt(fd: i32, level: i32, name: i32, value: *const Linger, len: u32) -> i32;
    }
    #[cfg(target_os = "macos")]
    const LEVEL_NAME: (i32, i32) = (0xffff, 0x80); // SOL_SOCKET, SO_LINGER
    #[cfg(target_os = "linux")]
    const LEVEL_NAME: (i32, i32) = (1, 13); // SOL_SOCKET, SO_LINGER
    let off = Linger {
        l_onoff: 1,
        l_linger: 0,
    };
    // SAFETY: a valid socket and a pointer to a linger the size we pass.
    let rc = unsafe {
        setsockopt(
            stream.as_raw_fd(),
            LEVEL_NAME.0,
            LEVEL_NAME.1,
            &off,
            std::mem::size_of::<Linger>() as u32,
        )
    };
    assert_eq!(rc, 0, "setsockopt(SO_LINGER)");
}

/// Performs a synchronous HTTP request over `TcpStream`.
pub fn http_do(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Option<Duration>,
) -> Result<ClientResponse, String> {
    let (host_port, path_and_query) = parse_http_url(url)?;
    let connect_addr = if host_port.contains(':') {
        host_port.clone()
    } else {
        format!("{}:80", host_port)
    };
    let mut stream = TcpStream::connect(&connect_addr).map_err(|e| e.to_string())?;
    #[cfg(test)]
    close_without_time_wait(&stream);
    if let Some(d) = timeout {
        let _ = stream.set_read_timeout(Some(d));
        let _ = stream.set_write_timeout(Some(d));
    }

    let mut req_str = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        method,
        path_and_query,
        host_port,
        body.len()
    );
    for (k, v) in headers {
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

    read_client_response(stream)
}

/// Opens a cancellable HTTP connection and returns `(status, headers, BufReader<TcpStream>, TcpStream)`
/// so the caller can read an SSE stream or cancel an in-flight request by shutting down the stream.
pub fn http_open_stream(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<(u16, Vec<(String, String)>, BufReader<TcpStream>, TcpStream), String> {
    let (host_port, path_and_query) = parse_http_url(url)?;
    let connect_addr = if host_port.contains(':') {
        host_port.clone()
    } else {
        format!("{}:80", host_port)
    };
    let mut stream = TcpStream::connect(&connect_addr).map_err(|e| e.to_string())?;
    let mut req_str = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        method,
        path_and_query,
        host_port,
        body.len()
    );
    for (k, v) in headers {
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

    let ctrl = stream.try_clone().map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    if reader
        .read_line(&mut status_line)
        .map_err(|e| e.to_string())?
        == 0
    {
        return Err("EOF reading status line".to_string());
    }
    let parts: Vec<&str> = status_line.trim().split_whitespace().collect();
    if parts.len() < 2 {
        return Err(format!("invalid status line: {}", status_line));
    }
    let status = parts[1].parse::<u16>().map_err(|e| e.to_string())?;
    let mut resp_headers = Vec::new();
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
            resp_headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    Ok((status, resp_headers, reader, ctrl))
}

pub fn read_client_response(stream: TcpStream) -> Result<ClientResponse, String> {
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    if reader
        .read_line(&mut status_line)
        .map_err(|e| e.to_string())?
        == 0
    {
        return Err("EOF reading status line".to_string());
    }
    let parts: Vec<&str> = status_line.trim().split_whitespace().collect();
    if parts.len() < 2 {
        return Err(format!("invalid status line: {}", status_line));
    }
    let status = parts[1].parse::<u16>().map_err(|e| e.to_string())?;
    let mut headers = Vec::new();
    let mut content_length: Option<usize> = None;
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
            }
            headers.push((key, val));
        }
    }

    let mut body = Vec::new();
    if let Some(len) = content_length {
        body.resize(len, 0);
        reader.read_exact(&mut body).map_err(|e| e.to_string())?;
    } else {
        reader.read_to_end(&mut body).map_err(|e| e.to_string())?;
    }

    Ok(ClientResponse {
        status,
        headers,
        body,
    })
}

pub fn http_get(url: &str) -> Result<ClientResponse, String> {
    http_do("GET", url, &[], &[], None)
}

pub fn http_post_json(url: &str, token: &str, json_body: &str) -> Result<ClientResponse, String> {
    let mut hdrs = vec![("Content-Type", "application/json")];
    let auth_header;
    if !token.is_empty() {
        auth_header = format!("Bearer {}", token);
        hdrs.push(("Authorization", &auth_header));
    }
    http_do("POST", url, &hdrs, json_body.as_bytes(), None)
}

struct LogSink {
    buf: Mutex<String>,
    open: AtomicBool,
}

impl LogSink {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            buf: Mutex::new(String::new()),
            open: AtomicBool::new(true),
        })
    }

    fn push_line(&self, msg: &str) {
        if let Ok(mut buf) = self.buf.lock() {
            if self.open.load(Ordering::Acquire) {
                buf.push_str(msg);
                buf.push('\n');
            }
        }
    }

    fn close(&self) {
        if let Ok(_buf) = self.buf.lock() {
            self.open.store(false, Ordering::Release);
        } else {
            self.open.store(false, Ordering::Release);
        }
    }

    fn contents(&self) -> String {
        self.buf.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

thread_local! {
    static THREAD_LOG_SINK: RefCell<Option<Arc<LogSink>>> = const { RefCell::new(None) };
}

fn current_thread_log_sink() -> Option<Arc<LogSink>> {
    THREAD_LOG_SINK
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

struct ThreadLogGuard {
    prev: Option<Arc<LogSink>>,
}

impl ThreadLogGuard {
    fn install(sink: Option<Arc<LogSink>>) -> Self {
        let prev = THREAD_LOG_SINK
            .try_with(|cell| cell.replace(sink))
            .ok()
            .flatten();
        Self { prev }
    }
}

impl Drop for ThreadLogGuard {
    fn drop(&mut self) {
        let prev = self.prev.take();
        let _ = THREAD_LOG_SINK.try_with(|cell| {
            cell.replace(prev);
        });
    }
}

pub fn agent_log(msg: &str) {
    if let Some(sink) = current_thread_log_sink() {
        sink.push_line(msg);
    }
    eprintln!("{}", msg);
}

/// Captures `agent_log` lines emitted on the current thread (and optionally
/// on a `TestServer`'s connection threads) without sharing a process-wide sink
/// across parallel tests.
pub struct LogCapture {
    sink: Arc<LogSink>,
    server_slot: Option<Arc<Mutex<Option<Arc<LogSink>>>>>,
    prev_server_sink: Option<Arc<LogSink>>,
    _thread_guard: ThreadLogGuard,
}

impl LogCapture {
    pub fn start() -> Self {
        let sink = LogSink::new();
        let thread_guard = ThreadLogGuard::install(Some(Arc::clone(&sink)));
        Self {
            sink,
            server_slot: None,
            prev_server_sink: None,
            _thread_guard: thread_guard,
        }
    }

    pub fn new() -> Self {
        Self::start()
    }

    pub fn for_server(server: &TestServer) -> Self {
        let sink = LogSink::new();
        let prev_server_sink = server
            .log_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(Arc::clone(&sink));
        let thread_guard = ThreadLogGuard::install(Some(Arc::clone(&sink)));
        Self {
            sink,
            server_slot: Some(Arc::clone(&server.log_sink)),
            prev_server_sink,
            _thread_guard: thread_guard,
        }
    }

    pub fn contents(&self) -> String {
        self.sink.contents()
    }

    pub fn text(&self) -> String {
        self.contents()
    }
}

impl Default for LogCapture {
    fn default() -> Self {
        Self::start()
    }
}

impl Drop for LogCapture {
    fn drop(&mut self) {
        self.sink.close();
        if let Some(ref slot) = self.server_slot {
            if let Ok(mut guard) = slot.lock() {
                if guard.as_ref().is_some_and(|s| Arc::ptr_eq(s, &self.sink)) {
                    *guard = self.prev_server_sink.take();
                }
            }
        }
    }
}

pub fn http_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
    let resp = http_do(method, url, headers, body.unwrap_or(&[]), Some(timeout))?;
    Ok((resp.status, resp.headers, resp.body))
}

pub fn log_line(msg: &str) {
    agent_log(msg);
}

/// Bounds `vitruvian-remote-agent.log` under both `~/Library/Logs` and
/// `config_dir` (`2 MiB` active + `.1` backup) when launchd/AgentSupervisor
/// directs stdio to it with `O_APPEND`.
pub fn cap_agent_logs(config_dir: &std::path::Path) {
    let mut paths = Vec::with_capacity(2);
    if let Some(home) = std::env::var_os("HOME") {
        paths.push(
            std::path::PathBuf::from(home)
                .join("Library")
                .join("Logs")
                .join("vitruvian-remote-agent.log"),
        );
    }
    let config_log = config_dir.join("vitruvian-remote-agent.log");
    if !paths.iter().any(|p| p == &config_log) {
        paths.push(config_log);
    }
    for path in paths {
        if let Err(e) =
            vitruvian_log_cap::cap_stdio_logs(&path, &path, vitruvian_log_cap::DEFAULT_MAX_BYTES)
        {
            agent_log(&format!("log cap {}: {e}", path.display()));
        }
    }
}

pub fn log_act(kind: &str, command: &str) {
    const N: usize = 80;
    let c = command.trim().replace('\n', " ");
    // Cut on a character boundary: a byte slice panics inside a multi-byte
    // character (an accented word or an emoji in an announcement).
    let truncated = match c.char_indices().nth(N) {
        Some((i, _)) => format!("{}...", &c[..i]),
        None => c,
    };
    agent_log(&format!("act {}: {}", kind, truncated));
}

pub fn parse_bearer(req: &HttpRequest) -> Option<String> {
    let h = req.header("Authorization");
    let tok = h.strip_prefix("Bearer ")?.trim();
    if tok.is_empty() {
        None
    } else {
        Some(tok.to_string())
    }
}

pub fn is_loopback_addr(remote_addr: &str) -> bool {
    let host = crate::mcp::split_host_from_addr(remote_addr);
    let Ok(ip) = host.parse::<std::net::IpAddr>() else {
        return false;
    };
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// True when `remote_addr` belongs to Tailscale's CGNAT range (`100.64.0.0/10`).
pub fn is_tailscale_addr(remote_addr: &str) -> bool {
    let host = crate::mcp::split_host_from_addr(remote_addr);
    let Ok(ip) = host.parse::<std::net::IpAddr>() else {
        return false;
    };
    let v4 = match ip {
        std::net::IpAddr::V4(v4) => v4,
        std::net::IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4,
            None => return false,
        },
    };
    let octets = v4.octets();
    octets[0] == 100 && (64..=127).contains(&octets[1])
}

/// True when `remote_addr` is neither loopback nor Tailscale CGNAT (i.e. LAN or external).
pub fn is_lan_or_external_addr(remote_addr: &str) -> bool {
    !is_loopback_addr(remote_addr) && !is_tailscale_addr(remote_addr)
}

pub fn write_sse_headers(stream: &mut dyn Write) -> std::io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Accel-Buffering: no\r\nConnection: close\r\n\r\n",
    )?;
    stream.flush()
}

pub fn write_sse_json(stream: &mut dyn Write, event: &str, val: &JsonValue) -> std::io::Result<()> {
    write!(
        stream,
        "event: {}\ndata: {}\n\n",
        event,
        val.to_json_string()
    )?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn log_act_truncates_multibyte_text_without_panicking() {
        let capture = LogCapture::start();
        // 79 ASCII bytes, then a two-byte character straddling byte 80.
        let text = format!("{}é and more", "a".repeat(79));
        log_act("speaker", &text);
        let log = capture.contents();
        assert!(
            log.contains(&format!("act speaker: {}é...", "a".repeat(79))),
            "{log}"
        );
    }

    #[test]
    fn test_log_captures_isolate_concurrent_servers_and_ignore_uncaptured_noise() {
        let srv_a = TestServer::start(|_req: &HttpRequest| {
            log_act("test", "alpha-only");
            HttpResponse::new(200, b"ok".to_vec())
        });
        let srv_b = TestServer::start(|_req: &HttpRequest| {
            log_act("test", "beta-only");
            HttpResponse::new(200, b"ok".to_vec())
        });
        let srv_noise = TestServer::start(|_req: &HttpRequest| {
            log_act("test", "foreign-server-noise");
            HttpResponse::new(200, b"ok".to_vec())
        });

        let entered = Barrier::new(3);
        let logged = Barrier::new(3);

        thread::scope(|s| {
            let url_a = &srv_a.url;
            let url_b = &srv_b.url;
            let url_noise = &srv_noise.url;
            let srv_a_ref = &srv_a;
            let srv_b_ref = &srv_b;
            let entered_ref = &entered;
            let logged_ref = &logged;

            let ta = s.spawn(move || {
                let cap_a = srv_a_ref.capture_logs();
                entered_ref.wait();
                log_line("direct-alpha");
                http_get(url_a).unwrap();
                logged_ref.wait();
                let got = cap_a.contents();
                assert!(
                    got.contains("direct-alpha"),
                    "missing direct-alpha: {got:?}"
                );
                assert!(
                    got.contains("act test: alpha-only"),
                    "missing alpha server line: {got:?}"
                );
                assert!(!got.contains("beta"), "foreign beta line leaked: {got:?}");
                assert!(!got.contains("noise"), "foreign noise leaked: {got:?}");
            });

            let tb = s.spawn(move || {
                let cap_b = srv_b_ref.capture_logs();
                entered_ref.wait();
                log_line("direct-beta");
                http_get(url_b).unwrap();
                logged_ref.wait();
                let got = cap_b.contents();
                assert!(got.contains("direct-beta"), "missing direct-beta: {got:?}");
                assert!(
                    got.contains("act test: beta-only"),
                    "missing beta server line: {got:?}"
                );
                assert!(!got.contains("alpha"), "foreign alpha line leaked: {got:?}");
                assert!(!got.contains("noise"), "foreign noise leaked: {got:?}");
            });

            let tc = s.spawn(move || {
                entered_ref.wait();
                log_line("foreign-direct-noise");
                http_get(url_noise).unwrap();
                logged_ref.wait();
            });

            ta.join().unwrap();
            tb.join().unwrap();
            tc.join().unwrap();
        });
    }

    #[test]
    fn test_log_capture_inherits_into_new_server_and_stops_on_drop() {
        let cap = LogCapture::start();
        let srv = TestServer::start(|req: &HttpRequest| {
            log_line(&req.path);
            HttpResponse::new(200, b"ok".to_vec())
        });
        http_get(&format!("{}/during-capture", srv.url)).unwrap();
        let captured = cap.contents();
        assert!(captured.contains("/during-capture"), "got: {captured:?}");

        let sink_ref = Arc::clone(&cap.sink);
        drop(cap);
        http_get(&format!("{}/after-drop", srv.url)).unwrap();
        assert!(
            !sink_ref.contents().contains("/after-drop"),
            "dropped capture recorded after-drop line: {:?}",
            sink_ref.contents()
        );

        let cap2 = srv.capture_logs();
        http_get(&format!("{}/second-capture", srv.url)).unwrap();
        let captured2 = cap2.contents();
        assert!(
            !captured2.contains("/after-drop"),
            "after-drop leaked: {captured2:?}"
        );
        assert!(
            !captured2.contains("/during-capture"),
            "first capture leaked: {captured2:?}"
        );
        assert!(
            captured2.contains("/second-capture"),
            "second capture missed line: {captured2:?}"
        );
    }

    #[test]
    fn test_chunked_transfer_decoding_and_bounds() {
        let srv = TestServer::start(|req: &HttpRequest| HttpResponse::new(200, req.body.clone()));
        let send_raw = |raw: &[u8]| -> String {
            let mut s = TcpStream::connect(&srv.addr).unwrap();
            s.write_all(raw).unwrap();
            s.flush().unwrap();
            let mut resp = String::new();
            s.read_to_string(&mut resp).unwrap();
            resp
        };

        // Multi-chunk request with chunk extension and trailer header.
        let ok_req = b"POST /echo HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\nX-Trailer: yes\r\n\r\n";
        let ok_resp = send_raw(ok_req);
        assert!(ok_resp.starts_with("HTTP/1.1 200 OK"), "{ok_resp}");
        assert!(ok_resp.ends_with("\r\n\r\nhello world"), "{ok_resp}");

        // Malformed chunk header -> 400 Bad Request.
        let bad_req =
            b"POST /echo HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\nZZZZ\r\n";
        let bad_resp = send_raw(bad_req);
        assert!(bad_resp.starts_with("HTTP/1.1 400"), "{bad_resp}");

        // Oversized chunk (>16 MiB on non-/v1/share/file path) -> 413 Payload Too Large.
        let big_req = b"POST /echo HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n1000001\r\n";
        let big_resp = send_raw(big_req);
        assert!(big_resp.starts_with("HTTP/1.1 413"), "{big_resp}");
    }

    #[test]
    fn test_addr_classification_for_loopback_tailscale_and_lan() {
        assert!(is_loopback_addr("127.0.0.1:50000"));
        assert!(is_loopback_addr("[::1]:50000"));
        assert!(!is_tailscale_addr("127.0.0.1:50000"));
        assert!(!is_lan_or_external_addr("127.0.0.1:50000"));
        assert!(!is_lan_or_external_addr("[::1]:50000"));

        for ts in [
            "100.64.0.1:50000",
            "100.127.255.254:7411",
            "100.100.100.100",
        ] {
            assert!(is_tailscale_addr(ts), "{ts} should be tailscale");
            assert!(!is_lan_or_external_addr(ts), "{ts} should not be LAN");
        }

        for lan in [
            "192.168.1.50:51234",
            "10.0.0.42:9000",
            "172.16.5.10:1234",
            "100.63.255.255:1234",
            "100.128.0.1:1234",
            "8.8.8.8:443",
            "",
        ] {
            assert!(!is_tailscale_addr(lan), "{lan} should not be tailscale");
            assert!(is_lan_or_external_addr(lan), "{lan} should be LAN/external");
        }
    }

    #[test]
    fn test_cap_agent_logs_is_safe_when_stdio_differs() {
        let dir =
            std::env::temp_dir().join(format!("vitruvian-macagent-logcap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vitruvian-remote-agent.log");
        std::fs::write(&path, vec![b'a'; 64]).unwrap();
        cap_agent_logs(&dir);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 64);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
