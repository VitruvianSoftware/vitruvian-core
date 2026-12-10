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

//! `urllib.request.urlopen` for the GETs permission_drift.py makes, failing
//! the way it fails. `http://` (GITHUB_API_URL pointing at a test server or
//! an Enterprise host) goes over a plain socket; `https://` goes through
//! curl, since the standard library has no TLS. Redirects are followed by
//! urllib's rules, here, for both, so its loop limits hold.

use std::io::{Read, Write};
use std::time::Duration;

use vitruvian_pycompat::http::{
    config_quote, connect_any, frame_body, header_not_latin1, host_port, illegal_header_value,
    os_error_reason, parse_header_lines, push_latin1_headers,
    redirect_target as urllib_redirect_target, run_curl, split_type, unbracket, TransportError,
    HEADER_NOT_LATIN1,
};
pub use vitruvian_pycompat::http::{header_get, RedirectGuard};

use crate::pyerr::Crash;
use crate::pystr;

pub struct Response {
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// `response.headers.get(name)`: the first header of that name.
    pub fn header(&self, name: &str) -> Option<&str> {
        header_get(&self.headers, name)
    }
}

#[derive(Debug, PartialEq)]
pub enum Error {
    /// urllib.error.HTTPError: the status, and the body for `err.read()`.
    Http { code: u16, body: Vec<u8> },
    /// A URLError's reason, or an OSError, as `str()` gives it.
    Os(String),
    /// An exception the script does not catch.
    Crash(Crash),
}

struct Raw {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// GET `url` with these headers, following redirects as urllib does.
pub fn get(url: &str, headers: &[(&str, String)], timeout: u64) -> Result<Response, Error> {
    let mut url = url.split('#').next().unwrap_or("").to_string();
    // urllib.request.Request: a URL needs a scheme.
    if scheme(&url).is_none() {
        return Err(Error::Crash(Crash::new(
            "ValueError",
            format!("unknown url type: {}", pystr::repr_str(&url)),
        )));
    }
    let mut guard = RedirectGuard::new();
    loop {
        let raw = match scheme(&url).as_deref() {
            Some("http") => plain(&url, headers, timeout)?,
            Some("https") => curl(&url, headers, timeout)?,
            Some(other) => return Err(Error::Os(format!("unknown url type: {}", other))),
            None => unreachable!("checked above and by redirect_target"),
        };
        if (200..300).contains(&raw.status) {
            return Ok(Response {
                headers: raw.headers,
                body: raw.body,
            });
        }
        let http_error = |raw: Raw| Error::Http {
            code: raw.status,
            body: raw.body,
        };
        let location =
            header_get(&raw.headers, "location").or_else(|| header_get(&raw.headers, "uri"));
        let location = match (raw.status, location) {
            (301 | 302 | 303 | 307 | 308, Some(l)) => l.to_string(),
            _ => return Err(http_error(raw)),
        };
        let next = match redirect_target(&url, &location)? {
            Some(n) if guard.allow(&n) => n,
            _ => return Err(http_error(raw)),
        };
        url = next;
    }
}

/// urllib's `_splittype`: the scheme, lower-cased, if the URL has one.
fn scheme(url: &str) -> Option<String> {
    split_type(url).map(str::to_lowercase)
}

/// Where a redirect goes: None for a scheme urllib will not follow (it
/// then reports the redirect's own status), else the absolute URL.
fn redirect_target(base: &str, location: &str) -> Result<Option<String>, Error> {
    urllib_redirect_target(base, location).map_err(Error::Crash)
}

/// str(OSError): `[Errno N] text`, or the text alone.
fn os_error(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock {
        return "timed out".into();
    }
    os_error_reason(e)
}

/// A transport failure as the URLError (or OSError) urllib raises.
fn transport_error(e: TransportError) -> Error {
    match e {
        TransportError::Resolve(e)
        | TransportError::Connect { err: e, .. }
        | TransportError::Io(e)
        | TransportError::CurlSpawn(e)
        | TransportError::CurlWait(e) => Error::Os(os_error(&e)),
        other => Error::Os(other.reason()),
    }
}

/// What http.client refuses before it sends: a path with a space or a
/// control character, a path that is not ASCII, a header value that is not
/// latin-1 or that would end the header early.
fn validate(path: &str, headers: &[(&str, String)]) -> Result<(), Error> {
    if let Some((class, msg)) = vitruvian_pycompat::http::invalid_request_line(path) {
        return Err(Error::Crash(Crash::new(class, msg)));
    }
    for (_, v) in headers {
        if header_not_latin1(v) {
            return Err(Error::Crash(Crash::new(
                "UnicodeEncodeError",
                HEADER_NOT_LATIN1,
            )));
        }
        if illegal_header_value(v) {
            return Err(Error::Crash(Crash::new(
                "ValueError",
                "Invalid header value",
            )));
        }
    }
    Ok(())
}

fn plain(url: &str, headers: &[(&str, String)], timeout: u64) -> Result<Raw, Error> {
    let rest = &url["http:".len()..];
    // _splithost: `//host` then the selector.
    let (host, selector) = match rest.strip_prefix("//") {
        Some(r) => match r.find(['/', '?', '#']) {
            Some(i) => (&r[..i], &r[i..]),
            None => (r, ""),
        },
        None => ("", rest),
    };
    if host.is_empty() {
        return Err(Error::Os("no host given".into()));
    }
    let (name, port) = host_port(host, 80).map_err(|p| {
        Error::Crash(Crash::new(
            "http.client.InvalidURL",
            format!("nonnumeric port: '{}'", p),
        ))
    })?;
    let path = if selector.is_empty() { "/" } else { selector };
    validate(path, headers)?;

    let mut stream = connect_any((unbracket(name), port), Duration::from_secs(timeout))
        .map_err(transport_error)?;

    let mut wire = format!("GET {} HTTP/1.1\r\n", path).into_bytes();
    wire.extend_from_slice(b"Accept-Encoding: identity\r\n");
    wire.extend_from_slice(format!("Host: {}\r\n", host).as_bytes());
    push_latin1_headers(&mut wire, headers);
    wire.extend_from_slice(b"Connection: close\r\n\r\n");
    stream
        .write_all(&wire)
        .map_err(|e| Error::Os(os_error(&e)))?;

    let mut raw = Vec::new();
    if let Err(e) = stream.read_to_end(&mut raw) {
        if raw.is_empty() {
            return Err(Error::Os(os_error(&e)));
        }
    }
    let split = match raw.windows(4).position(|w| w == b"\r\n\r\n") {
        Some(s) => s,
        None if raw.is_empty() => {
            return Err(Error::Os(
                "Remote end closed connection without response".into(),
            ))
        }
        None => {
            return Err(Error::Crash(Crash::new(
                "http.client.BadStatusLine",
                pystr::repr_str(&String::from_utf8_lossy(&raw)),
            )))
        }
    };
    let (status, headers) = parse_head(&raw[..split])?;
    let body = frame_body(raw[split + 4..].to_vec(), &headers);
    Ok(Raw {
        status,
        headers,
        body,
    })
}

fn parse_head(head: &[u8]) -> Result<(u16, Vec<(String, String)>), Error> {
    // Header bytes are latin-1 to http.client.
    let head: String = head.iter().map(|b| *b as char).collect();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    let code = parts.next().and_then(|c| c.parse::<u16>().ok());
    let code = match code {
        Some(c) if version.starts_with("HTTP/") && (100..=999).contains(&c) => c,
        _ => {
            return Err(Error::Crash(Crash::new(
                "http.client.BadStatusLine",
                pystr::repr_str(status_line),
            )))
        }
    };
    Ok((code, parse_header_lines(lines)))
}

fn curl(url: &str, headers: &[(&str, String)], timeout: u64) -> Result<Raw, Error> {
    let after = &url["https://".len().min(url.len())..];
    let path = match after.find(['/', '?']) {
        Some(i) => &after[i..],
        None => "/",
    };
    if after.split(['/', '?']).next().unwrap_or("").is_empty() {
        return Err(Error::Os("no host given".into()));
    }
    validate(path, headers)?;
    // Everything goes in a config on stdin, so the token stays out of `ps`.
    let mut config = String::new();
    config.push_str(&format!("url = {}\n", config_quote(url)));
    config.push_str(&format!("max-time = {}\n", timeout));
    config.push_str("include\n");
    config.push_str("header = \"Accept-Encoding: identity\"\n");
    for (k, v) in headers {
        config.push_str(&format!(
            "header = {}\n",
            config_quote(&format!("{}: {}", k, v))
        ));
    }
    let out = run_curl(&["-sS", "-K", "-"], &config).map_err(transport_error)?;
    if !out.status.success() {
        return Err(Error::Os(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    // Skip interim responses (100 Continue, a proxy's 200 for CONNECT).
    let mut rest: &[u8] = &out.stdout;
    loop {
        let split = rest
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| Error::Os("Remote end closed connection without response".into()))?;
        let (status, headers) = parse_head(&rest[..split])?;
        let body = &rest[split + 4..];
        if (status < 200 || status == 200 && headers.is_empty()) && body.starts_with(b"HTTP/") {
            rest = body;
            continue;
        }
        return Ok(Raw {
            status,
            headers,
            body: body.to_vec(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    /// A server that answers each connection with the next response.
    fn serve(responses: Vec<&'static [u8]>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for response in responses {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                s.write_all(response).unwrap();
            }
        });
        format!("http://{}", addr)
    }

    #[test]
    fn reads_length_and_chunked_bodies_and_headers() {
        let base = serve(vec![
            b"HTTP/1.0 200 OK\r\nLink: <x>; rel=\"next\"\r\nContent-Length: 2\r\n\r\n[]extra",
        ]);
        let r = get(&format!("{}/a", base), &[], 5).unwrap();
        assert_eq!(r.body, b"[]");
        assert_eq!(r.header("link"), Some("<x>; rel=\"next\""));
        let base = serve(vec![
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n[1\r\n1\r\n]\r\n0\r\n\r\n",
        ]);
        assert_eq!(get(&format!("{}/a", base), &[], 5).unwrap().body, b"[1]");
    }

    #[test]
    fn errors_read_as_urllib_words_them() {
        let base = serve(vec![b"HTTP/1.0 403 Forbidden\r\n\r\n{\"message\": \"no\"}"]);
        assert_eq!(
            get(&format!("{}/a", base), &[], 5).err(),
            Some(Error::Http {
                code: 403,
                body: b"{\"message\": \"no\"}".to_vec()
            })
        );
        assert!(matches!(get("nope", &[], 5), Err(Error::Crash(c)) if c.class == "ValueError"));
        assert_eq!(
            get("gopher://x/", &[], 5).err(),
            Some(Error::Os("unknown url type: gopher".into()))
        );
        assert_eq!(
            get("http:///x", &[], 5).err(),
            Some(Error::Os("no host given".into()))
        );
        match get("http://127.0.0.1:1/", &[], 5) {
            Err(Error::Os(m)) => assert!(m.starts_with("[Errno "), "{}", m),
            other => panic!("{:?}", other.err()),
        }
        assert!(matches!(
            get("http://127.0.0.1:x/", &[], 5),
            Err(Error::Crash(c)) if c.class == "http.client.InvalidURL"
        ));
        assert!(matches!(
            get("http://127.0.0.1:1/a b", &[], 5),
            Err(Error::Crash(c)) if c.class == "http.client.InvalidURL"
        ));
        assert!(matches!(
            get("http://127.0.0.1:1/", &[("Authorization", "Bearer a\nb".into())], 5),
            Err(Error::Crash(c)) if c.class == "ValueError"
        ));
    }

    #[test]
    fn follows_redirects_and_stops_a_loop() {
        let base = serve(vec![
            b"HTTP/1.0 301 Moved\r\nLocation: /b\r\n\r\n",
            b"HTTP/1.0 200 OK\r\n\r\nok",
        ]);
        assert_eq!(get(&format!("{}/a", base), &[], 5).unwrap().body, b"ok");
        // The same URL a fifth time is a loop: urllib gives up with the 302.
        let loop_ = b"HTTP/1.0 302 Found\r\nLocation: /a\r\n\r\nloop" as &'static [u8];
        let base = serve(vec![loop_; 6]);
        assert_eq!(
            get(&format!("{}/a", base), &[], 5).err(),
            Some(Error::Http {
                code: 302,
                body: b"loop".to_vec()
            })
        );
        // A redirect to a scheme urllib will not follow reports the redirect.
        let base = serve(vec![
            b"HTTP/1.0 302 Found\r\nLocation: file:///etc/passwd\r\n\r\n",
        ]);
        assert!(matches!(
            get(&format!("{}/a", base), &[], 5),
            Err(Error::Http { code: 302, .. })
        ));
    }

    #[test]
    fn joins_locations() {
        let j = |b: &str, l: &str| redirect_target(b, l).unwrap().unwrap();
        assert_eq!(j("http://h:1/a/b?x", "c"), "http://h:1/a/c");
        assert_eq!(j("http://h:1/a/b?x", "/c?d"), "http://h:1/c?d");
        assert_eq!(j("http://h:1/a/b", "?q"), "http://h:1/a/b?q");
        assert_eq!(j("http://h:1/a", "//g/x"), "http://g/x");
        assert_eq!(j("http://h:1/a", "https://g"), "https://g/");
        assert_eq!(j("http://h:1/a", "/a b"), "http://h:1/a%20b");
    }
}
