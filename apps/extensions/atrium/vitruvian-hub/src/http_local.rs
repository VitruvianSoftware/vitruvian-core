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

//! Minimal HTTP/1.1 loopback client over `std::net::TcpStream` for calling
//! DashHub's local admin API and Vitruvian Remote's `macagent` on loopback
//! without adding extra crates.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde_json::Value;

pub fn request_json(
    port: u16,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<(u16, Value), String> {
    request_host_port_json("127.0.0.1", port, method, path, Some(token), body, timeout)
}

pub fn request_url_json(
    base_url: &str,
    method: &str,
    path: &str,
    bearer_token: Option<&str>,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<(u16, Value), String> {
    let (host, port, prefix) = parse_http_base_url(base_url)?;
    let full_path = if prefix.is_empty() {
        path.to_string()
    } else if path.starts_with('/') {
        format!("{prefix}{path}")
    } else {
        format!("{prefix}/{path}")
    };
    request_host_port_json(&host, port, method, &full_path, bearer_token, body, timeout)
}

pub fn parse_http_base_url(raw: &str) -> Result<(String, u16, String), String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| format!("unsupported URL scheme (expected http://): {raw}"))?;
    let (authority, prefix) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, String::new()),
    };
    if authority.is_empty() {
        return Err(format!("missing host in URL: {raw}"));
    }
    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let end = after_bracket
            .find(']')
            .ok_or_else(|| format!("malformed IPv6 host in URL: {raw}"))?;
        let h = after_bracket[..end].to_string();
        let rem = &after_bracket[end + 1..];
        let p = if let Some(port_str) = rem.strip_prefix(':') {
            port_str
                .parse::<u16>()
                .map_err(|_| format!("invalid port in URL: {raw}"))?
        } else if rem.is_empty() {
            80
        } else {
            return Err(format!("invalid authority in URL: {raw}"));
        };
        (h, p)
    } else if let Some((h, port_str)) = authority.rsplit_once(':') {
        let p = port_str
            .parse::<u16>()
            .map_err(|_| format!("invalid port in URL: {raw}"))?;
        (h.to_string(), p)
    } else {
        (authority.to_string(), 80)
    };
    if host.is_empty() {
        return Err(format!("missing host in URL: {raw}"));
    }
    Ok((host, port, prefix))
}

fn request_host_port_json(
    host: &str,
    port: u16,
    method: &str,
    path: &str,
    bearer_token: Option<&str>,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<(u16, Value), String> {
    let addr_str = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let addr = addr_str
        .to_socket_addrs()
        .map_err(|e| format!("resolve {addr_str}: {e}"))?
        .next()
        .ok_or_else(|| format!("no socket address for {addr_str}"))?;
    let mut stream =
        TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("connect: {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let payload = body
        .map(|v| serde_json::to_vec(v).unwrap_or_default())
        .unwrap_or_default();

    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr_str}\r\nConnection: close\r\n");
    if let Some(tok) = bearer_token.filter(|t| !t.is_empty()) {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");

    let mut wire = req.into_bytes();
    wire.extend_from_slice(&payload);
    stream
        .write_all(&wire)
        .map_err(|e| format!("write request: {e}"))?;
    stream.flush().map_err(|e| format!("flush: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("read response: {e}"))?;
    parse_response(&raw)
}

pub fn parse_response(raw: &[u8]) -> Result<(u16, Value), String> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response (missing header terminator)".to_string())?;
    let head =
        std::str::from_utf8(&raw[..header_end]).map_err(|_| "non-utf8 HTTP headers".to_string())?;
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "missing HTTP status line".to_string())?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("bad HTTP status line: {status_line}"))?;

    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
        }
    }

    let body_bytes = &raw[header_end + 4..];
    let decoded = if chunked {
        decode_chunked(body_bytes)?
    } else {
        body_bytes.to_vec()
    };
    if decoded.is_empty() {
        return Ok((status, Value::Null));
    }
    let json: Value = serde_json::from_slice(&decoded)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&decoded).to_string()));
    Ok((status, json))
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = data.windows(2).position(|w| w == b"\r\n") else {
            return Err("truncated chunked response".to_string());
        };
        let size_str = std::str::from_utf8(&data[..pos])
            .map_err(|_| "invalid chunk size".to_string())?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| format!("bad chunk size {size_str:?}"))?;
        data = &data[pos + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            return Err("truncated chunk body".to_string());
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_json_response() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
        let (code, val) = parse_response(raw).expect("parse");
        assert_eq!(code, 200);
        assert_eq!(val["ok"], Value::Bool(true));
    }

    #[test]
    fn parses_chunked_json_response() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"a\":\r\n2\r\n1}\r\n0\r\n\r\n";
        let (code, val) = parse_response(raw).expect("parse chunked");
        assert_eq!(code, 200);
        assert_eq!(val["a"], serde_json::json!(1));
    }
}
