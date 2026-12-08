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

//! Slice 4 Phone Commands (`GET /v1/phone/commands`, `POST /v1/phone/commands/run`) and
//! SAF-scoped Phone File Browser HTTP proxy (`GET /v1/phone/files/roots`,
//! `GET /v1/phone/files/list`, `GET /v1/phone/files/download`,
//! `POST /v1/phone/files/upload`, `DELETE /v1/phone/files`).

use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};

use crate::continuity::{sanitize_share_filename, sha256_hex, MAX_SHARE_FILE_BYTES};
use crate::http_util::{log_act, HttpRequest, HttpResponse};
use crate::media::dispatch_phone_json;
use crate::phone::{first_text_content, PhoneBridge, PHONE_OUTBOUND_TIMEOUT, PHONE_TOOL_TIMEOUT};

pub const FILE_READ_CHUNK_BYTES: usize = 1024 * 1024; // 1 MiB
pub const FILE_WRITE_CHUNK_BYTES: usize = 768 * 1024; // 768 KiB (~1 MiB base64)

pub fn validate_root_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("root_id must be 1..=128 characters".to_string());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err("root_id contains disallowed characters".to_string());
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains("..") {
        return Err("root_id must not contain '..'".to_string());
    }
    Ok(trimmed.to_string())
}

/// Canonicalizes a relative SAF path (`""` for root, or `"subdir/file.txt"`),
/// rejecting `..`, `.`, backslashes, NUL bytes, control characters, and empty segments.
pub fn canonicalize_saf_rel_path(raw: &str, require_non_empty: bool) -> Result<String, String> {
    if raw.contains('\0') || raw.contains('\\') || raw.chars().any(|c| c.is_control()) {
        return Err("path contains disallowed characters".to_string());
    }
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        if require_non_empty {
            return Err("path is required".to_string());
        }
        return Ok(String::new());
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        let s = seg.trim();
        if s.is_empty() || s == "." || s == ".." {
            return Err(format!("invalid path segment {seg:?}"));
        }
        parts.push(s);
    }
    let joined = parts.join("/");
    if joined.len() > 1024 {
        return Err("path exceeds 1024 characters".to_string());
    }
    Ok(joined)
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(format!("invalid base64 byte 0x{b:02x}")),
        }
    }

    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if cleaned.len() % 4 != 0 {
        return Err("invalid base64 length".to_string());
    }
    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    for (idx, quad) in cleaned.chunks_exact(4).enumerate() {
        let is_last = (idx + 1) * 4 == cleaned.len();
        let a = val(quad[0])?;
        let b = val(quad[1])?;
        let c_pad = quad[2] == b'=';
        let d_pad = quad[3] == b'=';
        if (c_pad && !d_pad) || ((c_pad || d_pad) && !is_last) {
            return Err("invalid base64 padding".to_string());
        }
        let c = if c_pad { 0 } else { val(quad[2])? };
        let d = if d_pad { 0 } else { val(quad[3])? };
        let triple = ((a as u32) << 18) | ((b as u32) << 12) | ((c as u32) << 6) | (d as u32);
        out.push(((triple >> 16) & 0xFF) as u8);
        if !c_pad {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !d_pad {
            out.push((triple & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn opt_device_id(req: &HttpRequest) -> Option<String> {
    req.query_param("device_id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn call_phone_json(
    phone: &PhoneBridge,
    device_id: Option<&str>,
    tool: &str,
    args: JsonValue,
    timeout: std::time::Duration,
    fallback_err: &str,
) -> Result<JsonValue, HttpResponse> {
    match phone.call_target(device_id, tool, args, timeout) {
        Ok(res) => {
            let text = first_text_content(&res);
            if res.is_error {
                let msg = if text.is_empty() { fallback_err } else { &text };
                return Err(HttpResponse::json_error(502, msg));
            }
            let parsed = JsonValue::parse(&text).unwrap_or_else(|_| JsonValue::Str(text));
            Ok(parsed)
        }
        Err(e) if e == "phone not connected" => Err(HttpResponse::json_error(404, &e)),
        Err(e) => Err(HttpResponse::json_error(502, &e)),
    }
}

pub fn handle_phone_commands_get(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let device_id = opt_device_id(req);
    log_act(
        "phone-commands-list",
        device_id.as_deref().unwrap_or("primary"),
    );
    dispatch_phone_json(
        phone,
        device_id.as_deref(),
        "phone.commands.list",
        JsonValue::Object(JsonObject::new()),
        "failed to list phone commands",
    )
}

pub fn handle_phone_commands_run(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let v = match req.json() {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let obj = match v.as_object() {
        Some(o) => o,
        None => return HttpResponse::json_error(400, "invalid JSON object"),
    };
    let id = obj.get_str("id").trim().to_string();
    if id.is_empty() {
        return HttpResponse::json_error(400, "id is required");
    }
    let device_id = obj
        .get_opt_str("device_id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut args = JsonObject::new();
    args.push("id", JsonValue::Str(id.clone()));
    if let Some(params) = obj.get("params") {
        args.push("params", params.clone());
    }
    log_act("phone-command-run", &id);
    dispatch_phone_json(
        phone,
        device_id.as_deref(),
        "phone.command.run",
        args.into_value(),
        "failed to run phone command",
    )
}

pub fn handle_phone_files_roots(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let device_id = opt_device_id(req);
    log_act(
        "phone-files-roots",
        device_id.as_deref().unwrap_or("primary"),
    );
    dispatch_phone_json(
        phone,
        device_id.as_deref(),
        "files.roots",
        JsonValue::Object(JsonObject::new()),
        "failed to list SAF roots",
    )
}

pub fn handle_phone_files_list(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let device_id = opt_device_id(req);
    let root_id = match validate_root_id(&req.query_param("root_id").unwrap_or_default()) {
        Ok(r) => r,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let path = match canonicalize_saf_rel_path(&req.query_param("path").unwrap_or_default(), false)
    {
        Ok(p) => p,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let mut args = JsonObject::new();
    args.push("root_id", JsonValue::Str(root_id.clone()));
    args.push("path", JsonValue::Str(path.clone()));
    log_act("phone-files-list", &format!("{root_id}/{path}"));
    dispatch_phone_json(
        phone,
        device_id.as_deref(),
        "files.list",
        args.into_value(),
        "failed to list phone directory",
    )
}

pub fn handle_phone_files_download(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let device_id = opt_device_id(req);
    let root_id = match validate_root_id(&req.query_param("root_id").unwrap_or_default()) {
        Ok(r) => r,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let path = match canonicalize_saf_rel_path(&req.query_param("path").unwrap_or_default(), true) {
        Ok(p) => p,
        Err(e) => return HttpResponse::json_error(400, &e),
    };

    let mut stat_args = JsonObject::new();
    stat_args.push("root_id", JsonValue::Str(root_id.clone()));
    stat_args.push("path", JsonValue::Str(path.clone()));
    let stat = match call_phone_json(
        phone,
        device_id.as_deref(),
        "files.stat",
        stat_args.into_value(),
        PHONE_TOOL_TIMEOUT,
        "failed to stat phone file",
    ) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    if stat.get_bool("is_dir") {
        return HttpResponse::json_error(400, "cannot download a directory");
    }
    let declared_size = stat
        .get("size")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as usize;
    if declared_size > MAX_SHARE_FILE_BYTES {
        return HttpResponse::json_error(413, "file exceeds 256 MiB download cap");
    }
    let raw_name = stat
        .get_opt_str("name")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.rsplit('/').next().unwrap_or("download").to_string());
    let safe_name = sanitize_share_filename(&raw_name).unwrap_or_else(|_| "download".to_string());
    let mime = stat
        .get_opt_str("mime")
        .filter(|s| !s.is_empty() && !s.contains('\r') && !s.contains('\n'))
        .unwrap_or_else(|| "application/octet-stream".to_string());

    let mut out = Vec::with_capacity(declared_size.min(4 * 1024 * 1024));
    let mut offset: usize = 0;
    loop {
        if out.len() >= MAX_SHARE_FILE_BYTES {
            return HttpResponse::json_error(413, "file exceeds 256 MiB download cap");
        }
        let mut read_args = JsonObject::new();
        read_args.push("root_id", JsonValue::Str(root_id.clone()));
        read_args.push("path", JsonValue::Str(path.clone()));
        read_args.push("offset", JsonValue::Int(offset as i64));
        read_args.push("length", JsonValue::Int(FILE_READ_CHUNK_BYTES as i64));

        let chunk_val = match call_phone_json(
            phone,
            device_id.as_deref(),
            "files.read",
            read_args.into_value(),
            PHONE_TOOL_TIMEOUT,
            "failed to read phone file chunk",
        ) {
            Ok(v) => v,
            Err(resp) => return resp,
        };

        let b64 = chunk_val.get_str("data_base64");
        let chunk = match base64_decode(b64) {
            Ok(b) => b,
            Err(e) => return HttpResponse::json_error(502, &format!("invalid base64 chunk: {e}")),
        };
        if out.len().saturating_add(chunk.len()) > MAX_SHARE_FILE_BYTES {
            return HttpResponse::json_error(413, "file exceeds 256 MiB download cap");
        }
        let chunk_len = chunk.len();
        out.extend_from_slice(&chunk);
        offset += chunk_len;

        let eof = chunk_val.get_bool("eof");
        if eof || chunk_len == 0 || (declared_size > 0 && offset >= declared_size) {
            break;
        }
    }

    log_act(
        "phone-files-download",
        &format!("{root_id}/{path} ({} B)", out.len()),
    );
    HttpResponse::new(200, out)
        .with_header("Content-Type", &mime)
        .with_header(
            "Content-Disposition",
            &format!("attachment; filename=\"{safe_name}\""),
        )
        .with_header("Cache-Control", "no-store")
}

pub fn handle_phone_files_upload(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let device_id = opt_device_id(req);
    let root_id = match validate_root_id(&req.query_param("root_id").unwrap_or_default()) {
        Ok(r) => r,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let path = match canonicalize_saf_rel_path(&req.query_param("path").unwrap_or_default(), true) {
        Ok(p) => p,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    if req.body.len() > MAX_SHARE_FILE_BYTES {
        return HttpResponse::json_error(413, "upload exceeds 256 MiB limit");
    }

    let total = req.body.len();
    let sha = sha256_hex(&req.body);

    if total == 0 {
        let mut args = JsonObject::new();
        args.push("root_id", JsonValue::Str(root_id.clone()));
        args.push("path", JsonValue::Str(path.clone()));
        args.push("offset", JsonValue::Int(0));
        args.push("truncate", JsonValue::Bool(true));
        args.push("data_base64", JsonValue::Str(String::new()));
        if let Err(resp) = call_phone_json(
            phone,
            device_id.as_deref(),
            "files.write",
            args.into_value(),
            PHONE_TOOL_TIMEOUT,
            "failed to write phone file",
        ) {
            return resp;
        }
    } else {
        let mut offset = 0usize;
        for chunk in req.body.chunks(FILE_WRITE_CHUNK_BYTES) {
            let mut args = JsonObject::new();
            args.push("root_id", JsonValue::Str(root_id.clone()));
            args.push("path", JsonValue::Str(path.clone()));
            args.push("offset", JsonValue::Int(offset as i64));
            args.push("truncate", JsonValue::Bool(offset == 0));
            args.push("data_base64", JsonValue::Str(base64_encode(chunk)));
            if let Err(resp) = call_phone_json(
                phone,
                device_id.as_deref(),
                "files.write",
                args.into_value(),
                PHONE_TOOL_TIMEOUT,
                "failed to write phone file chunk",
            ) {
                return resp;
            }
            offset += chunk.len();
        }
    }

    log_act(
        "phone-files-upload",
        &format!("{root_id}/{path} ({total} B)"),
    );
    let mut m = JsonObject::new();
    m.push("ok", JsonValue::Bool(true));
    m.push("root_id", JsonValue::Str(root_id));
    m.push("path", JsonValue::Str(path));
    m.push("bytes", JsonValue::Int(total as i64));
    m.push("sha256", JsonValue::Str(sha));
    HttpResponse::json(201, &m.into_value())
}

pub fn handle_phone_files_delete(phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
    let device_id = opt_device_id(req);
    let root_id = match validate_root_id(&req.query_param("root_id").unwrap_or_default()) {
        Ok(r) => r,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let path = match canonicalize_saf_rel_path(&req.query_param("path").unwrap_or_default(), true) {
        Ok(p) => p,
        Err(e) => return HttpResponse::json_error(400, &e),
    };
    let mut args = JsonObject::new();
    args.push("root_id", JsonValue::Str(root_id.clone()));
    args.push("path", JsonValue::Str(path.clone()));
    log_act("phone-files-delete", &format!("{root_id}/{path}"));
    match call_phone_json(
        phone,
        device_id.as_deref(),
        "files.delete",
        args.into_value(),
        PHONE_OUTBOUND_TIMEOUT,
        "failed to delete phone file",
    ) {
        Ok(val) => HttpResponse::json(200, &val),
        Err(resp) => resp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pair::Store;
    use crate::server::Server;
    use std::fs;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[test]
    fn test_saf_path_canonicalization_rejects_traversal() {
        assert_eq!(canonicalize_saf_rel_path("", false).unwrap(), "");
        assert!(canonicalize_saf_rel_path("", true).is_err());
        assert_eq!(
            canonicalize_saf_rel_path("/docs/2026/notes.md/", true).unwrap(),
            "docs/2026/notes.md"
        );
        assert!(canonicalize_saf_rel_path("../secret", true).is_err());
        assert!(canonicalize_saf_rel_path("a/../b", true).is_err());
        assert!(canonicalize_saf_rel_path("a/./b", true).is_err());
        assert!(canonicalize_saf_rel_path("a\\b", true).is_err());
        assert!(canonicalize_saf_rel_path("a\0b", true).is_err());
        assert!(validate_root_id("root_1").is_ok());
        assert!(validate_root_id("../root").is_err());
        assert!(validate_root_id("a/b").is_err());
    }

    #[test]
    fn test_base64_roundtrip() {
        for sample in [
            b"".as_slice(),
            b"f",
            b"fo",
            b"foo",
            b"foob",
            b"fooba",
            b"foobar",
            b"\x00\xff\x7fhello world!",
        ] {
            let encoded = base64_encode(sample);
            let decoded = base64_decode(&encoded).unwrap();
            assert_eq!(decoded, sample);
        }
        assert!(base64_decode("abc").is_err());
        assert!(base64_decode("ab=c").is_err());
    }

    #[test]
    fn test_phone_files_and_commands_roundtrip_and_guards() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("vr-s4-files-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let store = Store::new(&dir);
        let tok = store.ensure_token().unwrap();
        let sampler =
            crate::sampler::Sampler::new(Duration::from_secs(60), "", "", Vec::new(), None);
        let srv = Server::new(sampler, Arc::new(store), "", "");

        // Traversal rejected with 400
        let list_req = HttpRequest::new_test(
            "GET",
            "/v1/phone/files/list?root_id=r1&path=../../etc/passwd",
            "",
        )
        .with_header("Authorization", &format!("Bearer {tok}"));
        assert_eq!(srv.handle(&list_req).status, 400);

        let del_req = HttpRequest::new_test("DELETE", "/v1/phone/files?root_id=r1&path=", "")
            .with_header("Authorization", &format!("Bearer {tok}"));
        assert_eq!(srv.handle(&del_req).status, 400);

        let payload = b"hello saf file";
        let payload_b64 = base64_encode(payload);
        let written = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let written_clone = Arc::clone(&written);

        srv.phone.attach_fake_phone_for_test(move |call| {
            match call.tool.as_str() {
                "files.roots" => (
                    r#"{"roots":[{"root_id":"r1","display_name":"Docs","writable":true}]}"#
                        .to_string(),
                    false,
                ),
                "files.list" => (
                    r#"{"root_id":"r1","path":"","entries":[{"name":"notes.txt","is_dir":false,"size":14,"mime":"text/plain"}]}"#
                        .to_string(),
                    false,
                ),
                "files.stat" => (
                    format!(
                        r#"{{"name":"notes.txt","is_dir":false,"size":{},"mime":"text/plain"}}"#,
                        payload.len()
                    ),
                    false,
                ),
                "files.read" => (
                    format!(r#"{{"data_base64":"{payload_b64}","eof":true}}"#),
                    false,
                ),
                "files.write" => {
                    let b64 = call.arguments.get_str("data_base64");
                    let bytes = base64_decode(b64).unwrap();
                    let mut g = written_clone.lock().unwrap();
                    if call.arguments.get_bool("truncate") {
                        g.clear();
                    }
                    g.extend_from_slice(&bytes);
                    (format!(r#"{{"ok":true,"bytes":{}}}"#, g.len()), false)
                }
                "files.delete" => (r#"{"ok":true,"deleted":true}"#.to_string(), false),
                "phone.commands.list" => (
                    r#"{"commands":[{"id":"flashlight","name":"Flashlight","description":"Toggle camera torch"}]}"#
                        .to_string(),
                    false,
                ),
                "phone.command.run" => (
                    format!(
                        r#"{{"ok":true,"id":"{}"}}"#,
                        call.arguments.get_str("id")
                    ),
                    false,
                ),
                other => (format!("unexpected tool {other}"), true),
            }
        });

        let roots_resp = srv.handle(
            &HttpRequest::new_test("GET", "/v1/phone/files/roots", "")
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(roots_resp.status, 200);
        assert!(roots_resp.body_string().contains("\"r1\""));

        let dl_resp = srv.handle(
            &HttpRequest::new_test(
                "GET",
                "/v1/phone/files/download?root_id=r1&path=notes.txt",
                "",
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(dl_resp.status, 200);
        assert_eq!(dl_resp.body_bytes(), payload);

        let ul_resp = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/files/upload?root_id=r1&path=out.txt",
                b"uploaded-saf-bytes",
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(ul_resp.status, 201);
        assert_eq!(written.lock().unwrap().as_slice(), b"uploaded-saf-bytes");

        let del_ok = srv.handle(
            &HttpRequest::new_test("DELETE", "/v1/phone/files?root_id=r1&path=out.txt", "")
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(del_ok.status, 200);

        let cmd_run = srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/commands/run", r#"{"id":"flashlight"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(cmd_run.status, 200);
        assert!(cmd_run.body_string().contains("flashlight"));

        let _ = fs::remove_dir_all(&dir);
    }
}
