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

//! Freefall's `providers/_http.py`: one POST, its streamed reply read line
//! by line, and the one-line error a failed call is shown as.

use std::io::{BufRead, BufReader, Read};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use super::redact::redact_provider_text;

/// Python's `httpx.Timeout(connect=10, read=60, write=30)`.
const CONNECT: Duration = Duration::from_secs(10);
const READ: Duration = Duration::from_secs(60);
const WRITE: Duration = Duration::from_secs(30);
/// `_http.DRAIN_S`: how long what follows a finished reply may keep coming.
/// Past it the connection is closed instead of reused.
const DRAIN: Duration = Duration::from_secs(1);

/// Read `reader` to its end, or for `limit` where it never ends.
fn read_out(reader: &mut impl Read, limit: Duration) {
    let until = Instant::now() + limit;
    let mut buf = [0u8; 4096];
    while Instant::now() < until && matches!(reader.read(&mut buf), Ok(n) if n > 0) {}
}

/// Why a POST got no stream to read.
pub enum Failure {
    /// The server answered with an error status: its code and body.
    Status(u16, Vec<u8>),
    /// No answer: the connection failed or timed out.
    Transport(String),
}

/// A reply being read: its content type and the lines still to come.
pub struct Stream {
    pub content_type: String,
    reader: BufReader<Box<dyn Read + Send + Sync>>,
}

impl Stream {
    /// The next line without its line break (`aiter_lines`), None at the end.
    pub fn line(&mut self) -> Option<Result<String, String>> {
        let mut buf = Vec::new();
        match self.reader.read_until(b'\n', &mut buf) {
            Ok(0) => None,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                Some(Ok(String::from_utf8_lossy(&buf).into_owned()))
            }
            Err(e) => Some(Err(format!("the reply stopped: {e}"))),
        }
    }

    /// Finish reading what is left of a stream in the background so the
    /// underlying connection can return to the pool without delaying the caller.
    pub fn drain_tail(mut self) {
        let _ = std::thread::Builder::new()
            .name("pilot-http-drain".into())
            .spawn(move || {
                read_out(&mut self.reader, DRAIN);
            });
    }
}

pub struct Http {
    agent: ureq::Agent,
}

impl Http {
    pub fn new(user_agent: &str) -> Http {
        Http {
            agent: ureq::AgentBuilder::new()
                .timeout_connect(CONNECT)
                .timeout_read(READ)
                .timeout_write(WRITE)
                .user_agent(user_agent)
                .build(),
        }
    }

    /// POST `body` as JSON with `headers`.
    pub fn post(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: &Value,
    ) -> Result<Stream, Failure> {
        let mut req = self.agent.post(url);
        for (name, value) in headers {
            req = req.set(name, value);
        }
        let text = serde_json::to_string(body).expect("JSON always serialises");
        match req.send_string(&text) {
            Ok(resp) => Ok(Stream {
                content_type: resp.content_type().to_string(),
                reader: BufReader::new(resp.into_reader()),
            }),
            Err(ureq::Error::Status(code, resp)) => {
                let mut body = Vec::new();
                let _ = resp.into_reader().take(1 << 20).read_to_end(&mut body);
                Err(Failure::Status(code, body))
            }
            Err(ureq::Error::Transport(t)) => Err(Failure::Transport(t.to_string())),
        }
    }
}

/// `httpx.URL(url).host`: the host name in lower case, no port or brackets.
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let netloc = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let hostport = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let host = match hostport.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or(""),
        None => hostport.split(':').next().unwrap_or(""),
    };
    host.to_lowercase()
}

/// A failed call as Python words it: "HTTP 401 from host: reason", or the
/// connection error with the host it was talking to.
pub fn failure_text(
    failure: Failure,
    url: &str,
    secrets: &[String],
    limit: usize,
    colon_always: bool,
) -> String {
    let host = host(url);
    match failure {
        Failure::Status(code, body) => {
            let reason = safe_error_text(&body, limit, secrets);
            if colon_always || !reason.is_empty() {
                format!("HTTP {code} from {host}: {reason}")
            } else {
                format!("HTTP {code} from {host}")
            }
        }
        Failure::Transport(e) => format!("could not reach {host}: {e}"),
    }
}

/// `str(x)` of a JSON value as Python prints the object json.loads made.
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => py_repr(v),
    }
}

fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if !(n.is_i64() || n.is_u64()) => crate::pyjson::py_float(f),
            _ => n.to_string(),
        },
        Value::String(s) => freefall_pycompat::text::repr(s),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(py_repr).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(k, v)| format!("{}: {}", freefall_pycompat::text::repr(k), py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Python truthiness of a JSON value.
fn truthy(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| match v {
        Value::Null | Value::Bool(false) => false,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Bool(true) => true,
    })
}

/// `_safe_error_text`: an error body's message only (with its code when the
/// message does not name it), credentials scrubbed, cut to `limit`.
pub fn safe_error_text(body: &[u8], limit: usize, secrets: &[String]) -> String {
    let raw = String::from_utf8_lossy(body).into_owned();
    let mut text = raw.clone();
    if let Ok(data) = serde_json::from_str::<Value>(&raw) {
        let mut err = match &data {
            Value::Object(m) => m.get("error").cloned().unwrap_or(data.clone()),
            _ => data.clone(),
        };
        if let Value::Array(items) = &err
            && let Some(Value::Object(first)) = items.first()
        {
            err = first
                .get("error")
                .cloned()
                .unwrap_or(Value::Object(first.clone()));
        }
        text = match &err {
            Value::Object(m) => {
                let mut t = py_str(
                    truthy(m.get("message"))
                        .or(truthy(m.get("type")))
                        .or(truthy(m.get("status")))
                        .unwrap_or(&err),
                );
                let code = truthy(m.get("code")).or(truthy(m.get("status")));
                let code = match code {
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(Value::Number(n)) if n.is_i64() || n.is_u64() => Some(n.to_string()),
                    Some(Value::Bool(b)) => Some(if *b { "True" } else { "False" }.into()),
                    _ => None,
                };
                if let Some(code) = code
                    && !t.contains(&code)
                {
                    t = format!("{t} ({code})");
                }
                t
            }
            other => py_str(other),
        };
    }
    redact_provider_text(&text, secrets)
        .chars()
        .take(limit)
        .collect()
}

/// `_sse_data`: the `data:` payloads of a server-sent event stream, with
/// None at each event boundary (a blank line) and once more at the end. A
/// `data: [DONE]` line ends the stream.
struct SseData<'a> {
    stream: &'a mut Stream,
    ended: bool,
    saw_data: bool,
}

impl SseData<'_> {
    /// Some(item), or None when there is nothing more.
    fn next(&mut self) -> Result<Option<Option<String>>, String> {
        if self.ended {
            return Ok(None);
        }
        loop {
            let line = match self.stream.line() {
                None => {
                    self.ended = true;
                    return Ok(Some(None));
                }
                Some(line) => line?,
            };
            if line.is_empty() {
                return Ok(Some(None));
            }
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if data.is_empty() {
                    continue;
                }
                self.saw_data = true;
                if data == "[DONE]" {
                    self.ended = true;
                    return Ok(Some(None));
                }
                return Ok(Some(Some(data.to_string())));
            }
        }
    }
}

/// `sse_json`: each `data:` JSON object of a server-sent event stream, as it
/// arrives, until `each` says stop (false). An object split over several
/// `data:` lines is joined; complete objects with no blank line between them
/// are read one by one; anything else that is not JSON is skipped.
pub fn sse_json(
    stream: &mut Stream,
    mut each: impl FnMut(Map<String, Value>) -> Result<bool, String>,
) -> Result<(), String> {
    let mut items = SseData {
        stream,
        ended: false,
        saw_data: false,
    };
    let mut pending: Vec<String> = vec![];
    while let Some(data) = items.next()? {
        let raw = match &data {
            None if pending.is_empty() => continue,
            None => {
                let raw = pending.join("\n");
                pending.clear();
                raw
            }
            Some(d) if !pending.is_empty() => {
                pending.push(d.clone());
                continue;
            }
            Some(d) => d.clone(),
        };
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(event)) => {
                if !each(event)? {
                    return Ok(());
                }
            }
            Ok(_) => {}
            // Only an incomplete first line can continue after a newline.
            Err(e) if e.is_eof() => {
                if let Some(d) = data {
                    pending.push(d);
                }
            }
            Err(_) => {}
        }
    }
    if !items.saw_data {
        let kind = items
            .stream
            .content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let kind = if kind.is_empty() {
            "no content type"
        } else {
            kind
        };
        return Err(format!("sent no stream events (reply type {kind})"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_that_never_ends_is_dropped() {
        struct Endless(usize);
        impl Read for Endless {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.0 += 1;
                assert!(self.0 < 1000, "still reading");
                std::thread::sleep(Duration::from_millis(1));
                Ok(buf.len())
            }
        }
        read_out(&mut Endless(0), Duration::from_millis(20));
        let mut short: &[u8] = b"data: [DONE]";
        read_out(&mut short, DRAIN);
        assert!(short.is_empty());
    }
}
