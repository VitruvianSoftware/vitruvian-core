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

//! Slice 1 Core Daily Continuity handlers (`share`, `clipboard`, `ping`, `findmyphone`,
//! `findthisdevice`, SSE continuity bus, and live phone `battery` & `connectivity` telemetry).

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use vitruvian_remote_macagent_metrics::json::{JsonObject, JsonValue};
use vitruvian_remote_macagent_metrics::Timestamp;

use crate::exec::pbcopy;
use crate::http_util::{log_act, log_line, CancelToken, HttpRequest, HttpResponse, SseSink};
use crate::notify::Notifier;
use crate::phone::{PhoneBattery, PhoneBridge, PhoneConnectivity, PHONE_TOOL_TIMEOUT};
use crate::phone_files::{base64_decode, base64_encode};

pub const MAX_SHARE_FILE_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_URL_BYTES: usize = 2048;
pub const MAX_PING_MESSAGE_CHARS: usize = 200;
pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
pub const MAX_CLIPBOARD_IMAGE_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_CLIPBOARD_IMAGE_JSON_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_EVENT_BATCH_BYTES: usize = 256 * 1024;
pub const MAX_EVENTS_PER_BATCH: usize = 64;
pub const MAX_STAGED_SHARES: usize = 32;
pub const STAGED_SHARE_TTL: Duration = Duration::from_secs(10 * 60);
pub const FIND_MAC_DURATION: Duration = Duration::from_secs(30);
pub const EVENTS_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(20);
const MAX_STORED_EVENTS: usize = 64;

/// Pure-std FIPS 180-4 SHA-256 returning lowercase 64-char hex.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        let next = [a, b, c, d, e, f, g, hh];
        for (slot, val) in h.iter_mut().zip(next) {
            *slot = slot.wrapping_add(val);
        }
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:08x}", word);
    }
    out
}

/// Sanitizes an incoming filename to a safe basename inside `~/Downloads`.
/// Strips directory components, rejects `.`/`..`/empty, replaces leading `.` with `_`,
/// strips control characters/NUL, and caps UTF-8 byte length.
pub fn sanitize_share_filename(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("missing filename".to_string());
    }
    let last_segment = trimmed.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = last_segment
        .chars()
        .filter(|&c| c != '\0' && !c.is_control() && c != '/' && c != '\\')
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return Err("invalid filename".to_string());
    }
    let mut safe = if cleaned.starts_with('.') {
        format!("_{}", cleaned.trim_start_matches('.'))
    } else {
        cleaned.to_string()
    };
    if safe.is_empty() || safe == "_" {
        safe = "shared_file".to_string();
    }
    if safe.len() > 200 {
        let mut cut = 200;
        while cut > 0 && !safe.is_char_boundary(cut) {
            cut -= 1;
        }
        safe.truncate(cut);
    }
    Ok(safe)
}

/// Strict `http://` / `https://` URL validator (<= 2 KiB, ASCII host, no userinfo, no control chars).
pub fn validate_share_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("url is required".to_string());
    }
    if trimmed.len() > MAX_URL_BYTES {
        return Err(format!("url exceeds {} bytes", MAX_URL_BYTES));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("url contains whitespace or control characters".to_string());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "only http:// and https:// URLs are allowed".to_string())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("url host is missing".to_string());
    }
    if authority.contains('@') {
        return Err("url userinfo is not allowed".to_string());
    }
    let host = if authority.starts_with('[') {
        authority
            .split_once(']')
            .map(|(h, _)| &h[1..])
            .unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b':')
    {
        return Err("url host is invalid".to_string());
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedFile {
    pub path: PathBuf,
    pub display_path: String,
    pub filename: String,
    pub bytes: usize,
    pub sha256: String,
}

pub fn default_downloads_dir() -> Result<PathBuf, String> {
    let home = std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "HOME is not set".to_string())?;
    Ok(PathBuf::from(home).join("Downloads"))
}

pub fn resolve_downloads_dir(custom: Option<&Path>) -> Result<PathBuf, String> {
    let base = match custom {
        Some(p) => p.to_path_buf(),
        None => default_downloads_dir()?,
    };
    fs::create_dir_all(&base).map_err(|e| format!("create downloads dir: {e}"))?;
    let meta = fs::symlink_metadata(&base).map_err(|e| format!("stat downloads dir: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err("downloads directory must not be a symlink".to_string());
    }
    fs::canonicalize(&base).map_err(|e| format!("canonicalize downloads dir: {e}"))
}

fn split_stem_ext(filename: &str) -> (&str, &str) {
    match filename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, ext),
        _ => (filename, ""),
    }
}

/// Atomically writes `data` into `downloads_dir` with mode `0644`, collision-safe naming,
/// and strict path confinement inside canonicalized `downloads_dir`.
pub fn write_received_file(
    downloads_dir: &Path,
    raw_name: &str,
    data: &[u8],
) -> Result<SavedFile, String> {
    if data.len() > MAX_SHARE_FILE_BYTES {
        return Err(format!(
            "file exceeds maximum size of {} bytes",
            MAX_SHARE_FILE_BYTES
        ));
    }
    let root = resolve_downloads_dir(Some(downloads_dir))?;
    let safe_name = sanitize_share_filename(raw_name)?;
    let (stem, ext) = split_stem_ext(&safe_name);

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".vitruvian-tmp-{}-{}", std::process::id(), seq);
    let tmp_path = root.join(&tmp_name);

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&tmp_path)
        .map_err(|e| format!("create temp file: {e}"))?;

    if let Err(e) = file.write_all(data).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("write file: {e}"));
    }
    drop(file);
    let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o644));

    // Pick a collision-free target inside canonicalized `root` and atomically place it.
    let mut attempt = 0usize;
    let (final_name, final_path) = loop {
        let candidate = if attempt == 0 {
            safe_name.clone()
        } else if ext.is_empty() {
            format!("{stem} ({attempt})")
        } else {
            format!("{stem} ({attempt}).{ext}")
        };
        let target = root.join(&candidate);
        if target.parent() != Some(root.as_path()) {
            let _ = fs::remove_file(&tmp_path);
            return Err("resolved target escaped downloads directory".to_string());
        }
        if fs::symlink_metadata(&target).is_err() {
            // Best-effort atomic placement without overwriting concurrent targets.
            if fs::hard_link(&tmp_path, &target).is_ok() {
                let _ = fs::remove_file(&tmp_path);
                break (candidate, target);
            }
            if !target.exists() {
                if fs::rename(&tmp_path, &target).is_ok() {
                    break (candidate, target);
                }
            }
        }
        attempt += 1;
        if attempt > 10_000 {
            let _ = fs::remove_file(&tmp_path);
            return Err("too many filename collisions in Downloads".to_string());
        }
    };

    let _ = fs::set_permissions(&final_path, fs::Permissions::from_mode(0o644));
    let sha256 = sha256_hex(data);
    let display_path = format!("~/Downloads/{}", final_name);
    Ok(SavedFile {
        path: final_path,
        display_path,
        filename: final_name,
        bytes: data.len(),
        sha256,
    })
}

/// Validates raw image bytes against PNG/JPEG (or GIF/WebP when `allow_gif_webp` is true)
/// magic headers and an optional declared MIME type, returning the canonical MIME string.
pub fn validate_image_bytes(
    mime_opt: Option<&str>,
    bytes: &[u8],
    allow_gif_webp: bool,
) -> Result<&'static str, String> {
    if bytes.is_empty() {
        return Err("image payload is empty".to_string());
    }
    let detected = if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if allow_gif_webp && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        Some("image/gif")
    } else if allow_gif_webp
        && bytes.len() >= 12
        && &bytes[0..4] == b"RIFF"
        && &bytes[8..12] == b"WEBP"
    {
        Some("image/webp")
    } else {
        None
    };
    let actual = detected.ok_or_else(|| {
        if allow_gif_webp {
            "image payload must be PNG, JPEG, GIF, or WebP".to_string()
        } else {
            "image payload must be PNG or JPEG".to_string()
        }
    })?;
    if let Some(raw_mime) = mime_opt.map(str::trim).filter(|s| !s.is_empty()) {
        let normalized = match raw_mime.to_ascii_lowercase().as_str() {
            "image/png" => "image/png",
            "image/jpeg" | "image/jpg" => "image/jpeg",
            "image/gif" if allow_gif_webp => "image/gif",
            "image/webp" if allow_gif_webp => "image/webp",
            other => return Err(format!("unsupported image mime {:?}", other)),
        };
        if normalized != actual {
            return Err(format!(
                "image mime {normalized} does not match payload header ({actual})"
            ));
        }
    }
    Ok(actual)
}

/// Side-effect abstraction so unit tests run hermetically without spawning macOS UI/audio tools.
pub trait MacOps: Send + Sync {
    fn open_url(&self, url: &str) -> Result<(), String>;
    fn notify_ping(&self, title: &str, message: &str);
    fn notify_alert(&self, title: &str, message: &str) {
        self.notify_ping(title, message);
    }
    fn play_chime_once(&self);
    fn clipboard_set(&self, text: &str) -> Result<(), String>;
    fn clipboard_image_get(&self) -> Result<Option<(String, Vec<u8>)>, String> {
        Ok(None)
    }
    fn clipboard_image_set(&self, _mime: &str, _data: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub struct RealMacOps;

impl RealMacOps {
    fn display_notification(title: &str, message: &str) {
        let safe_title = title.replace(['\\', '"', '\n', '\r'], " ");
        let safe_msg = message.replace(['\\', '"', '\n', '\r'], " ");
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            safe_msg, safe_title
        );
        let _ = Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .spawn();
    }
}

impl MacOps for RealMacOps {
    fn open_url(&self, url: &str) -> Result<(), String> {
        let validated = validate_share_url(url)?;
        Command::new("/usr/bin/open")
            .arg(&validated)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("open url: {e}"))
    }

    fn notify_ping(&self, title: &str, message: &str) {
        Self::display_notification(title, message);
        self.play_chime_once();
    }

    fn notify_alert(&self, title: &str, message: &str) {
        Self::display_notification(title, message);
    }

    fn play_chime_once(&self) {
        let _ = Command::new("/usr/bin/afplay")
            .arg("/System/Library/Sounds/Ping.aiff")
            .status();
    }

    fn clipboard_set(&self, text: &str) -> Result<(), String> {
        pbcopy(text, &CancelToken::new())
    }

    fn clipboard_image_get(&self) -> Result<Option<(String, Vec<u8>)>, String> {
        let script = r#"
ObjC.import("AppKit");
const pb = $.NSPasteboard.generalPasteboard;
const rawTypes = pb.types;
if (!rawTypes) { ""; } else {
  const types = [];
  for (let i = 0; i < rawTypes.count; i++) {
    types.push(rawTypes.objectAtIndex(i).js);
  }
  const ignored = [
    "org.nspasteboard.ConcealedType",
    "org.nspasteboard.TransientType",
    "org.nspasteboard.AutoGeneratedType",
    "public.file-url"
  ];
  if (types.some(t => ignored.includes(t))) {
    "";
  } else {
    let mime = "";
    let data = pb.dataForType($.NSPasteboardTypePNG);
    if (data && data.length > 0) {
      mime = "image/png";
    } else {
      data = pb.dataForType("public.jpeg");
      if (data && data.length > 0) {
        mime = "image/jpeg";
      } else {
        const tiff = pb.dataForType($.NSPasteboardTypeTIFF);
        if (tiff && tiff.length > 0) {
          const rep = $.NSBitmapImageRep.imageRepWithData(tiff);
          if (rep) {
            data = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({}));
            if (data && data.length > 0) { mime = "image/png"; }
          }
        }
      }
    }
    if (!mime || !data || data.length === 0) {
      "";
    } else {
      mime + "\n" + data.base64EncodedStringWithOptions(0).js;
    }
  }
}
"#;
        let out = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", script])
            .output()
            .map_err(|e| format!("read pasteboard image: {e}"))?;
        if !out.status.success() {
            return Err("osascript failed reading pasteboard image".to_string());
        }
        let raw = String::from_utf8_lossy(&out.stdout);
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let Some((mime, b64)) = trimmed.split_once('\n') else {
            return Ok(None);
        };
        let bytes = base64_decode(b64)?;
        if bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
            return Err(format!(
                "clipboard image exceeds {} byte maximum",
                MAX_CLIPBOARD_IMAGE_BYTES
            ));
        }
        let canonical_mime = validate_image_bytes(Some(mime), &bytes, false)?;
        Ok(Some((canonical_mime.to_string(), bytes)))
    }

    fn clipboard_image_set(&self, mime: &str, data: &[u8]) -> Result<(), String> {
        let canonical = validate_image_bytes(Some(mime), data, false)?;
        let uti = if canonical == "image/jpeg" {
            "public.jpeg"
        } else {
            "public.png"
        };
        static CLIP_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = CLIP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = std::env::temp_dir().join(format!(
            "vitruvian-clip-img-{}-{}.bin",
            std::process::id(),
            seq
        ));
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp_path)
            .map_err(|e| format!("create temp image file: {e}"))?;
        let _guard = TempFileGuard(tmp_path.clone());
        f.write_all(data)
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("write temp image file: {e}"))?;
        drop(f);

        let script = r#"
ObjC.import("AppKit");
const env = $.NSProcessInfo.processInfo.environment;
const path = env.objectForKey("VITRUVIAN_CLIPBOARD_IMAGE_PATH");
const uti = env.objectForKey("VITRUVIAN_CLIPBOARD_IMAGE_UTI");
const data = $.NSData.dataWithContentsOfFile(path);
if (!data || data.length === 0) { throw new Error("empty image data"); }
const pb = $.NSPasteboard.generalPasteboard;
pb.clearContents;
if (!pb.setDataForType(data, uti)) { throw new Error("NSPasteboard setDataForType failed"); }
"ok";
"#;
        let out = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", script])
            .env("VITRUVIAN_CLIPBOARD_IMAGE_PATH", &tmp_path)
            .env("VITRUVIAN_CLIPBOARD_IMAGE_UTI", uti)
            .output()
            .map_err(|e| format!("write pasteboard image: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "osascript failed writing pasteboard image".to_string()
            } else {
                err
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct StagedShare {
    pub id: String,
    pub path: Option<PathBuf>,
    pub inline_bytes: Option<Vec<u8>>,
    pub name: String,
    pub size: usize,
    pub sha256: String,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Default)]
struct EchoState {
    last_from_phone_hash: Option<String>,
    last_from_mac_hash: Option<String>,
}

pub struct ContinuityState {
    downloads_dir: Option<PathBuf>,
    mac_ops: Arc<dyn MacOps>,
    notifier: Option<Arc<Notifier>>,
    staged: Mutex<Vec<StagedShare>>,
    next_share_id: AtomicU64,
    clipboard_sync_enabled: AtomicBool,
    echo: Mutex<EchoState>,
    find_ringing: Arc<AtomicBool>,
    find_message: Mutex<String>,
    find_generation: Arc<AtomicU64>,
    find_duration: Duration,
    phone_subs: Mutex<Vec<Sender<(String, String)>>>,
    mac_subs: Mutex<Vec<Sender<(String, String)>>>,
    recent_mac_events: Mutex<VecDeque<(String, String)>>,
}

impl ContinuityState {
    pub fn new(notifier: Option<Arc<Notifier>>) -> Self {
        Self {
            downloads_dir: None,
            mac_ops: Arc::new(RealMacOps),
            notifier,
            staged: Mutex::new(Vec::new()),
            next_share_id: AtomicU64::new(1),
            clipboard_sync_enabled: AtomicBool::new(false),
            echo: Mutex::new(EchoState::default()),
            find_ringing: Arc::new(AtomicBool::new(false)),
            find_message: Mutex::new(String::new()),
            find_generation: Arc::new(AtomicU64::new(1)),
            find_duration: FIND_MAC_DURATION,
            phone_subs: Mutex::new(Vec::new()),
            mac_subs: Mutex::new(Vec::new()),
            recent_mac_events: Mutex::new(VecDeque::with_capacity(MAX_STORED_EVENTS)),
        }
    }

    #[cfg(test)]
    pub fn with_test_deps(
        downloads_dir: PathBuf,
        mac_ops: Arc<dyn MacOps>,
        notifier: Option<Arc<Notifier>>,
        find_duration: Duration,
    ) -> Self {
        Self {
            downloads_dir: Some(downloads_dir),
            mac_ops,
            notifier,
            staged: Mutex::new(Vec::new()),
            next_share_id: AtomicU64::new(1),
            clipboard_sync_enabled: AtomicBool::new(false),
            echo: Mutex::new(EchoState::default()),
            find_ringing: Arc::new(AtomicBool::new(false)),
            find_message: Mutex::new(String::new()),
            find_generation: Arc::new(AtomicU64::new(1)),
            find_duration,
            phone_subs: Mutex::new(Vec::new()),
            mac_subs: Mutex::new(Vec::new()),
            recent_mac_events: Mutex::new(VecDeque::with_capacity(MAX_STORED_EVENTS)),
        }
    }

    pub fn clipboard_sync_enabled(&self) -> bool {
        self.clipboard_sync_enabled.load(Ordering::SeqCst)
    }

    pub fn set_clipboard_sync_enabled(&self, enabled: bool) {
        self.clipboard_sync_enabled.store(enabled, Ordering::SeqCst);
    }

    pub(crate) fn notifier(&self) -> Option<&Arc<Notifier>> {
        self.notifier.as_ref()
    }

    pub(crate) fn notify_mac_alert(&self, title: &str, message: &str) {
        self.mac_ops.notify_alert(title, message);
    }

    pub fn record_phone_clipboard(&self, text: &str) -> String {
        let hash = sha256_hex(text.as_bytes());
        self.record_phone_clipboard_hash(hash.clone());
        hash
    }

    pub fn record_phone_clipboard_hash(&self, hash: String) {
        if let Ok(mut g) = self.echo.lock() {
            g.last_from_phone_hash = Some(hash);
        }
    }

    pub fn is_echo_from_phone(&self, hash: &str) -> bool {
        self.echo
            .lock()
            .ok()
            .and_then(|g| g.last_from_phone_hash.clone())
            .map(|h| h == hash)
            .unwrap_or(false)
    }

    pub fn record_mac_clipboard(&self, text: &str) -> String {
        let hash = sha256_hex(text.as_bytes());
        self.record_mac_clipboard_hash(hash.clone());
        hash
    }

    pub fn set_mac_clipboard(&self, text: &str) -> Result<(), String> {
        self.mac_ops.clipboard_set(text)
    }

    pub fn record_mac_clipboard_hash(&self, hash: String) {
        if let Ok(mut g) = self.echo.lock() {
            g.last_from_mac_hash = Some(hash);
        }
    }

    pub fn is_echo_from_mac(&self, hash: &str) -> bool {
        self.echo
            .lock()
            .ok()
            .and_then(|g| g.last_from_mac_hash.clone())
            .map(|h| h == hash)
            .unwrap_or(false)
    }

    fn emit_phone_event(&self, event: &str, data_json: &str) {
        if let Ok(mut subs) = self.phone_subs.lock() {
            subs.retain(|tx| tx.send((event.to_string(), data_json.to_string())).is_ok());
        }
    }

    pub(crate) fn emit_mac_event(&self, event: &str, data_json: &str) {
        if let Ok(mut hist) = self.recent_mac_events.lock() {
            if hist.len() >= MAX_STORED_EVENTS {
                hist.pop_front();
            }
            hist.push_back((event.to_string(), data_json.to_string()));
        }
        if let Ok(mut subs) = self.mac_subs.lock() {
            subs.retain(|tx| tx.send((event.to_string(), data_json.to_string())).is_ok());
        }
    }

    fn subscribe_phone(&self) -> Receiver<(String, String)> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut subs) = self.phone_subs.lock() {
            subs.push(tx);
        }
        rx
    }

    pub fn subscribe_mac(&self) -> Receiver<(String, String)> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut subs) = self.mac_subs.lock() {
            subs.push(tx);
        }
        rx
    }

    pub fn stage_file_from_path(&self, raw_path: &Path) -> Result<StagedShare, String> {
        let meta = fs::symlink_metadata(raw_path).map_err(|e| format!("stat file: {e}"))?;
        if meta.file_type().is_symlink() {
            return Err("symlinks cannot be staged for sharing".to_string());
        }
        if !meta.is_file() {
            return Err("path is not a regular file".to_string());
        }
        let len = meta.len() as usize;
        if len > MAX_SHARE_FILE_BYTES {
            return Err(format!(
                "file exceeds maximum size of {} bytes",
                MAX_SHARE_FILE_BYTES
            ));
        }
        let raw_name = raw_path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| "invalid filename".to_string())?;
        let name = sanitize_share_filename(raw_name)?;
        let mut f = File::open(raw_path).map_err(|e| format!("open file: {e}"))?;
        let mut buf = Vec::with_capacity(len.min(1024 * 1024));
        f.read_to_end(&mut buf)
            .map_err(|e| format!("read file: {e}"))?;
        if buf.len() > MAX_SHARE_FILE_BYTES {
            return Err("file exceeds 256 MiB cap".to_string());
        }
        let sha256 = sha256_hex(&buf);
        let id = format!("s-{}", self.next_share_id.fetch_add(1, Ordering::Relaxed));
        let entry = StagedShare {
            id: id.clone(),
            path: Some(raw_path.to_path_buf()),
            inline_bytes: None,
            name,
            size: buf.len(),
            sha256,
            created_at: Instant::now(),
        };
        let mut g = self.staged.lock().unwrap();
        g.retain(|s| s.created_at.elapsed() < STAGED_SHARE_TTL);
        while g.len() >= MAX_STAGED_SHARES {
            g.remove(0);
        }
        g.push(entry.clone());
        Ok(entry)
    }

    pub fn find_status(&self) -> (bool, String) {
        let ringing = self.find_ringing.load(Ordering::SeqCst);
        let msg = self
            .find_message
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        (ringing, msg)
    }

    pub fn start_find_mac(&self, message: &str) {
        let trimmed: String = message
            .trim()
            .chars()
            .take(MAX_PING_MESSAGE_CHARS)
            .collect();
        if let Ok(mut g) = self.find_message.lock() {
            *g = trimmed.clone();
        }
        let gen = self.find_generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.find_ringing.store(true, Ordering::SeqCst);

        let mut ev = JsonObject::new();
        ev.push("ringing", JsonValue::Bool(true));
        ev.push("message", JsonValue::Str(trimmed.clone()));
        self.emit_mac_event("find", &ev.into_value().to_json_string());

        let ringing = Arc::clone(&self.find_ringing);
        let gen_arc = Arc::clone(&self.find_generation);
        let ops = Arc::clone(&self.mac_ops);
        let dur = self.find_duration;
        thread::spawn(move || {
            ops.notify_ping(
                "Find This Mac",
                if trimmed.is_empty() {
                    "Vitruvian Remote is ringing this Mac."
                } else {
                    &trimmed
                },
            );
            let deadline = Instant::now() + dur;
            while ringing.load(Ordering::SeqCst)
                && gen_arc.load(Ordering::SeqCst) == gen
                && Instant::now() < deadline
            {
                ops.play_chime_once();
                thread::sleep(Duration::from_millis(600));
            }
            if gen_arc.load(Ordering::SeqCst) == gen {
                ringing.store(false, Ordering::SeqCst);
            }
        });
    }

    pub fn stop_find_mac(&self) {
        self.find_generation.fetch_add(1, Ordering::SeqCst);
        self.find_ringing.store(false, Ordering::SeqCst);
        let mut ev = JsonObject::new();
        ev.push("ringing", JsonValue::Bool(false));
        self.emit_mac_event("find", &ev.into_value().to_json_string());
    }

    // --- HTTP Handlers ----------------------------------------------------

    /// `POST /v1/share/file` (act tier)
    pub fn handle_share_file(&self, req: &HttpRequest) -> HttpResponse {
        let raw_name = req.header("X-File-Name").trim();
        if raw_name.is_empty() {
            return HttpResponse::json_error(400, "X-File-Name header is required");
        }
        if let Some(cl_raw) = req.header_opt("Content-Length") {
            match cl_raw.trim().parse::<usize>() {
                Ok(n) if n > MAX_SHARE_FILE_BYTES => {
                    return HttpResponse::json_error(413, "file exceeds 256 MiB maximum");
                }
                Err(_) => return HttpResponse::json_error(400, "invalid Content-Length"),
                _ => {}
            }
        }
        if req.body.len() > MAX_SHARE_FILE_BYTES {
            return HttpResponse::json_error(413, "file exceeds 256 MiB maximum");
        }

        let dir = match self.downloads_dir.as_deref() {
            Some(p) => p.to_path_buf(),
            None => match default_downloads_dir() {
                Ok(p) => p,
                Err(e) => return HttpResponse::json_error(500, &e),
            },
        };

        let saved = match write_received_file(&dir, raw_name, &req.body) {
            Ok(s) => s,
            Err(e) if e.contains("exceeds") => return HttpResponse::json_error(413, &e),
            Err(e) => return HttpResponse::json_error(400, &e),
        };

        log_act(
            "share-file",
            &format!("{} ({} B)", saved.display_path, saved.bytes),
        );

        let mut ev = JsonObject::new();
        ev.push("path", JsonValue::Str(saved.display_path.clone()));
        ev.push("name", JsonValue::Str(saved.filename.clone()));
        ev.push("bytes", JsonValue::Int(saved.bytes as i64));
        ev.push("sha256", JsonValue::Str(saved.sha256.clone()));
        let ev_json = ev.into_value();
        self.emit_mac_event("share.file", &ev_json.to_json_string());

        if let Some(ref n) = self.notifier {
            n.notify(
                crate::notify::KIND_MAC,
                &format!("share:file:{}", saved.filename),
                "File received from phone",
                &saved.display_path,
                "default",
                "inbox_tray",
                "",
            );
        }

        let mut resp = JsonObject::new();
        resp.push("ok", JsonValue::Bool(true));
        resp.push("path", JsonValue::Str(saved.display_path));
        resp.push("filename", JsonValue::Str(saved.filename));
        resp.push("bytes", JsonValue::Int(saved.bytes as i64));
        resp.push("sha256", JsonValue::Str(saved.sha256));
        HttpResponse::json(201, &resp.into_value())
    }

    /// `POST /v1/share/url` (act tier)
    pub fn handle_share_url(&self, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let url = match validate_share_url(val.get_str("url")) {
            Ok(u) => u,
            Err(e) => return HttpResponse::json_error(400, &e),
        };
        let title: String = val.get_str("title").trim().chars().take(120).collect();
        let should_open = val
            .as_object()
            .and_then(|o| o.get_opt_bool("open"))
            .unwrap_or(true);

        log_act("share-url", &url);

        if should_open {
            if let Err(e) = self.mac_ops.open_url(&url) {
                return HttpResponse::json_error(500, &e);
            }
        }

        let mut ev = JsonObject::new();
        ev.push("url", JsonValue::Str(url.clone()));
        if !title.is_empty() {
            ev.push("title", JsonValue::Str(title));
        }
        self.emit_mac_event("share.url", &ev.into_value().to_json_string());

        let mut resp = JsonObject::new();
        resp.push("ok", JsonValue::Bool(true));
        resp.push("url", JsonValue::Str(url));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `GET /v1/share/staged/<id>` or `GET /v1/share/pending/<id>` (act tier)
    pub fn handle_share_staged(&self, req: &HttpRequest) -> HttpResponse {
        let id = req
            .path
            .strip_prefix("/v1/share/staged/")
            .or_else(|| req.path.strip_prefix("/v1/share/pending/"))
            .unwrap_or("")
            .trim();
        if id.is_empty() || id.contains('/') || id.contains("..") {
            return HttpResponse::json_error(400, "invalid staged share id");
        }
        let share = {
            let mut g = self.staged.lock().unwrap();
            g.retain(|s| s.created_at.elapsed() < STAGED_SHARE_TTL);
            g.iter().find(|s| s.id == id).cloned()
        };
        let Some(share) = share else {
            return HttpResponse::json_error(404, "staged share not found or expired");
        };
        let bytes = if let Some(b) = share.inline_bytes {
            b
        } else if let Some(ref p) = share.path {
            match fs::read(p) {
                Ok(b) if b.len() <= MAX_SHARE_FILE_BYTES => b,
                Ok(_) => return HttpResponse::json_error(413, "file exceeds 256 MiB"),
                Err(e) => return HttpResponse::json_error(500, &format!("read staged file: {e}")),
            }
        } else {
            return HttpResponse::json_error(404, "staged share payload missing");
        };

        log_act(
            "share-staged",
            &format!("{} ({} B)", share.name, bytes.len()),
        );
        HttpResponse::new(200, bytes)
            .with_header("Content-Type", "application/octet-stream")
            .with_header("Cache-Control", "no-store")
            .with_header(
                "Content-Disposition",
                &format!("attachment; filename=\"{}\"", share.name),
            )
            .with_header("X-File-Name", &share.name)
            .with_header("X-Share-Sha256", &share.sha256)
    }

    /// `POST /v1/phone/share` (act tier)
    pub fn handle_phone_share(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let kind = val.get_str("kind").trim().to_string();
        match kind.as_str() {
            "url" => {
                let url = match validate_share_url(val.get_str("url")) {
                    Ok(u) => u,
                    Err(e) => return HttpResponse::json_error(400, &e),
                };
                log_act("phone-share-url", &url);
                let mut ev = JsonObject::new();
                ev.push("kind", JsonValue::Str("url"));
                ev.push("url", JsonValue::Str(url.clone()));
                self.emit_phone_event("share", &ev.into_value().to_json_string());

                let mut args = JsonObject::new();
                args.push("target", JsonValue::Str(url.clone()));
                match phone.call("apps.open", args.into_value(), PHONE_TOOL_TIMEOUT) {
                    Ok(res) if !res.is_error => {
                        let mut resp = JsonObject::new();
                        resp.push("ok", JsonValue::Bool(true));
                        resp.push("kind", JsonValue::Str("url"));
                        resp.push("url", JsonValue::Str(url));
                        HttpResponse::json(200, &resp.into_value())
                    }
                    Ok(res) => {
                        let msg = crate::phone::first_text_content(&res);
                        HttpResponse::json_error(
                            502,
                            if msg.is_empty() {
                                "phone rejected url"
                            } else {
                                &msg
                            },
                        )
                    }
                    Err(e) => HttpResponse::json_error(503, &e),
                }
            }
            "file" => {
                let raw_path = val.get_str("path").trim();
                if raw_path.is_empty() {
                    return HttpResponse::json_error(400, "path is required for kind=file");
                }
                let path = crate::pair::expand_home(raw_path);
                let staged = match self.stage_file_from_path(&path) {
                    Ok(s) => s,
                    Err(e) if e.contains("exceeds") => return HttpResponse::json_error(413, &e),
                    Err(e) => return HttpResponse::json_error(400, &e),
                };
                log_act(
                    "phone-share-file",
                    &format!("{} ({})", staged.name, staged.id),
                );
                let download_path = format!("/v1/share/staged/{}", staged.id);

                let mut ev = JsonObject::new();
                ev.push("id", JsonValue::Str(staged.id.clone()));
                ev.push("kind", JsonValue::Str("file"));
                ev.push("name", JsonValue::Str(staged.name.clone()));
                ev.push("size", JsonValue::Int(staged.size as i64));
                ev.push("sha256", JsonValue::Str(staged.sha256.clone()));
                ev.push("download_path", JsonValue::Str(download_path.clone()));
                self.emit_phone_event("share", &ev.into_value().to_json_string());

                let mut args = JsonObject::new();
                args.push("kind", JsonValue::Str("file"));
                args.push("id", JsonValue::Str(staged.id.clone()));
                args.push("name", JsonValue::Str(staged.name.clone()));
                args.push("size", JsonValue::Int(staged.size as i64));
                args.push("sha256", JsonValue::Str(staged.sha256.clone()));
                args.push("download_path", JsonValue::Str(download_path.clone()));
                match phone.call("phone.share.receive", args.into_value(), PHONE_TOOL_TIMEOUT) {
                    Ok(res) if !res.is_error => {
                        let mut resp = JsonObject::new();
                        resp.push("ok", JsonValue::Bool(true));
                        resp.push("id", JsonValue::Str(staged.id));
                        resp.push("name", JsonValue::Str(staged.name));
                        resp.push("bytes", JsonValue::Int(staged.size as i64));
                        resp.push("sha256", JsonValue::Str(staged.sha256));
                        resp.push("download_path", JsonValue::Str(download_path));
                        HttpResponse::json(200, &resp.into_value())
                    }
                    Ok(res) => {
                        let msg = crate::phone::first_text_content(&res);
                        HttpResponse::json_error(
                            502,
                            if msg.is_empty() {
                                "phone could not receive file"
                            } else {
                                &msg
                            },
                        )
                    }
                    Err(e) => HttpResponse::json_error(503, &e),
                }
            }
            "text" => {
                let text = val.get_str("text").to_string();
                if text.is_empty() {
                    return HttpResponse::json_error(400, "text is required for kind=text");
                }
                log_act("phone-share-text", &text);
                let mut ev = JsonObject::new();
                ev.push("kind", JsonValue::Str("text"));
                ev.push("text", JsonValue::Str(text.clone()));
                self.emit_phone_event("share", &ev.into_value().to_json_string());

                let mut args = JsonObject::new();
                args.push("kind", JsonValue::Str("text"));
                args.push("text", JsonValue::Str(text));
                match phone.call("phone.share.receive", args.into_value(), PHONE_TOOL_TIMEOUT) {
                    Ok(res) if !res.is_error => {
                        let mut resp = JsonObject::new();
                        resp.push("ok", JsonValue::Bool(true));
                        HttpResponse::json(200, &resp.into_value())
                    }
                    Ok(res) => {
                        let msg = crate::phone::first_text_content(&res);
                        HttpResponse::json_error(
                            502,
                            if msg.is_empty() {
                                "phone share failed"
                            } else {
                                &msg
                            },
                        )
                    }
                    Err(e) => HttpResponse::json_error(503, &e),
                }
            }
            _ => HttpResponse::json_error(400, "kind must be file, url, or text"),
        }
    }

    /// `POST /v1/ping` (act tier)
    pub fn handle_ping(&self, req: &HttpRequest) -> HttpResponse {
        let message: String = if req.body.is_empty() {
            String::new()
        } else {
            let Ok(val) = req.json() else {
                return HttpResponse::json_error(400, "invalid JSON");
            };
            let raw = val.get_str("message").trim();
            if raw.chars().count() > MAX_PING_MESSAGE_CHARS {
                return HttpResponse::json_error(
                    400,
                    &format!("message exceeds {} characters", MAX_PING_MESSAGE_CHARS),
                );
            }
            raw.to_string()
        };

        log_act("ping", if message.is_empty() { "ping" } else { &message });
        let body = if message.is_empty() {
            "Ping from your paired phone."
        } else {
            &message
        };
        let ops = Arc::clone(&self.mac_ops);
        let body_owned = body.to_string();
        thread::spawn(move || {
            ops.notify_ping("Vitruvian Remote", &body_owned);
        });

        let mut ev = JsonObject::new();
        ev.push("message", JsonValue::Str(message));
        ev.push("at", JsonValue::Str(Timestamp::now().to_rfc3339()));
        self.emit_mac_event("ping", &ev.into_value().to_json_string());

        let mut resp = JsonObject::new();
        resp.push("ok", JsonValue::Bool(true));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `POST /v1/phone/ping` (act tier)
    pub fn handle_phone_ping(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let message: String = if req.body.is_empty() {
            String::new()
        } else {
            let Ok(val) = req.json() else {
                return HttpResponse::json_error(400, "invalid JSON");
            };
            val.get_str("message")
                .trim()
                .chars()
                .take(MAX_PING_MESSAGE_CHARS)
                .collect()
        };
        log_act(
            "phone-ping",
            if message.is_empty() { "ping" } else { &message },
        );

        let mut ev = JsonObject::new();
        ev.push("message", JsonValue::Str(message.clone()));
        ev.push("at", JsonValue::Str(Timestamp::now().to_rfc3339()));
        self.emit_phone_event("ping", &ev.into_value().to_json_string());

        let mut args = JsonObject::new();
        if !message.is_empty() {
            args.push("message", JsonValue::Str(message));
        }
        match phone.call("phone.ping", args.into_value(), PHONE_TOOL_TIMEOUT) {
            Ok(res) if !res.is_error => {
                let mut resp = JsonObject::new();
                resp.push("ok", JsonValue::Bool(true));
                HttpResponse::json(200, &resp.into_value())
            }
            Ok(res) => {
                let msg = crate::phone::first_text_content(&res);
                HttpResponse::json_error(
                    502,
                    if msg.is_empty() {
                        "phone ping failed"
                    } else {
                        &msg
                    },
                )
            }
            Err(e) => HttpResponse::json_error(503, &e),
        }
    }

    /// `GET /v1/find` and `GET /v1/find-mac` (read tier)
    pub fn handle_find_get(&self) -> HttpResponse {
        let (ringing, msg) = self.find_status();
        let mut resp = JsonObject::new();
        resp.push("ringing", JsonValue::Bool(ringing));
        resp.push("message", JsonValue::Str(msg));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `POST /v1/find` and `POST /v1/find-mac` (act tier)
    pub fn handle_find_post(&self, req: &HttpRequest) -> HttpResponse {
        let (action, message) = if req.body.is_empty() {
            ("start".to_string(), String::new())
        } else {
            let Ok(val) = req.json() else {
                return HttpResponse::json_error(400, "invalid JSON");
            };
            let act = val.get_str("action").trim();
            let action = if act.is_empty() { "start" } else { act };
            let msg = val.get_str("message").trim().to_string();
            (action.to_string(), msg)
        };

        match action.as_str() {
            "start" => {
                log_act("find-mac", "start");
                self.start_find_mac(&message);
            }
            "stop" => {
                log_act("find-mac", "stop");
                self.stop_find_mac();
            }
            _ => return HttpResponse::json_error(400, "action must be start or stop"),
        }

        let (ringing, _) = self.find_status();
        let mut resp = JsonObject::new();
        resp.push("ok", JsonValue::Bool(true));
        resp.push("ringing", JsonValue::Bool(ringing));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `POST /v1/phone/ring` (act tier)
    pub fn handle_phone_ring(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let action = if req.body.is_empty() {
            "start".to_string()
        } else {
            let Ok(val) = req.json() else {
                return HttpResponse::json_error(400, "invalid JSON");
            };
            let act = val.get_str("action").trim();
            if act.is_empty() {
                "start".to_string()
            } else {
                act.to_string()
            }
        };
        if action != "start" && action != "stop" {
            return HttpResponse::json_error(400, "action must be start or stop");
        }
        log_act("phone-ring", &action);

        let mut ev = JsonObject::new();
        ev.push("action", JsonValue::Str(action.clone()));
        self.emit_phone_event("ring", &ev.into_value().to_json_string());

        let mut args = JsonObject::new();
        args.push("action", JsonValue::Str(action.clone()));
        match phone.call("phone.ring", args.into_value(), PHONE_TOOL_TIMEOUT) {
            Ok(res) if !res.is_error => {
                let mut resp = JsonObject::new();
                resp.push("ok", JsonValue::Bool(true));
                resp.push("ringing", JsonValue::Bool(action == "start"));
                HttpResponse::json(200, &resp.into_value())
            }
            Ok(res) => {
                let msg = crate::phone::first_text_content(&res);
                HttpResponse::json_error(
                    502,
                    if msg.is_empty() {
                        "phone ring failed"
                    } else {
                        &msg
                    },
                )
            }
            Err(e) => HttpResponse::json_error(503, &e),
        }
    }

    /// `GET /v1/clipboard/sync` (read tier)
    pub fn handle_clipboard_sync_get(&self) -> HttpResponse {
        let mut resp = JsonObject::new();
        resp.push("enabled", JsonValue::Bool(self.clipboard_sync_enabled()));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `POST /v1/clipboard/sync` (act tier)
    pub fn handle_clipboard_sync_post(&self, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(enabled) = val.as_object().and_then(|o| o.get_opt_bool("enabled")) else {
            return HttpResponse::json_error(400, "enabled (bool) is required");
        };
        self.set_clipboard_sync_enabled(enabled);
        log_act("clipboard-sync", if enabled { "on" } else { "off" });
        let mut resp = JsonObject::new();
        resp.push("ok", JsonValue::Bool(true));
        resp.push("enabled", JsonValue::Bool(enabled));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `GET /v1/clipboard/image` (act tier) — returns `{mime, base64, sha256, bytes}` or `204` if empty.
    pub fn handle_clipboard_image_get(&self) -> HttpResponse {
        log_act("clipboard-image", "read");
        let img = match self.mac_ops.clipboard_image_get() {
            Ok(Some(v)) => v,
            Ok(None) => {
                return HttpResponse::new(204, Vec::new()).with_header("Cache-Control", "no-store");
            }
            Err(e) if e.contains("exceeds") => return HttpResponse::json_error(413, &e),
            Err(e) => return HttpResponse::json_error(500, &e),
        };
        let (mime, bytes) = img;
        if bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
            return HttpResponse::json_error(413, "clipboard image exceeds 10 MiB limit");
        }
        let sha256 = sha256_hex(&bytes);
        let b64 = base64_encode(&bytes);
        let mut resp = JsonObject::new();
        resp.push("mime", JsonValue::Str(mime));
        resp.push("base64", JsonValue::Str(b64));
        resp.push("sha256", JsonValue::Str(sha256));
        resp.push("bytes", JsonValue::Int(bytes.len() as i64));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `POST /v1/clipboard/image` (act tier) — writes bounded PNG/JPEG (`<= 10 MiB`) to macOS pasteboard
    /// and broadcasts `clipboard.image` SSE event with SHA-256 loop suppression.
    pub fn handle_clipboard_image_post(&self, req: &HttpRequest) -> HttpResponse {
        let (mime, bytes, hash) = match Self::parse_clipboard_image_request(req) {
            Ok(parsed) => parsed,
            Err(resp) => return resp,
        };
        if self.is_echo_from_mac(&hash) {
            let mut resp = JsonObject::new();
            resp.push("ok", JsonValue::Bool(true));
            resp.push("suppressed", JsonValue::Bool(true));
            resp.push("mime", JsonValue::Str(mime.to_string()));
            resp.push("sha256", JsonValue::Str(hash));
            resp.push("bytes", JsonValue::Int(bytes.len() as i64));
            return HttpResponse::json(200, &resp.into_value());
        }
        if let Err(e) = self.mac_ops.clipboard_image_set(mime, &bytes) {
            return HttpResponse::json_error(500, &e);
        }
        self.record_phone_clipboard_hash(hash.clone());
        log_act("clipboard-image", &format!("{} ({} B)", mime, bytes.len()));

        let mut ev = JsonObject::new();
        ev.push("mime", JsonValue::Str(mime.to_string()));
        ev.push("sha256", JsonValue::Str(hash.clone()));
        ev.push("bytes", JsonValue::Int(bytes.len() as i64));
        self.emit_mac_event("clipboard.image", &ev.into_value().to_json_string());

        let mut resp = JsonObject::new();
        resp.push("ok", JsonValue::Bool(true));
        resp.push("suppressed", JsonValue::Bool(false));
        resp.push("mime", JsonValue::Str(mime.to_string()));
        resp.push("sha256", JsonValue::Str(hash));
        resp.push("bytes", JsonValue::Int(bytes.len() as i64));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `POST /v1/phone/clipboard/image` (act tier) — Mac clipboard watcher pushes image to phone via Phone Bridge.
    pub fn handle_phone_clipboard_image(
        &self,
        phone: &PhoneBridge,
        req: &HttpRequest,
    ) -> HttpResponse {
        let (mime, bytes, hash) = match Self::parse_clipboard_image_request(req) {
            Ok(parsed) => parsed,
            Err(resp) => return resp,
        };
        if self.is_echo_from_phone(&hash) {
            let mut resp = JsonObject::new();
            resp.push("ok", JsonValue::Bool(true));
            resp.push("suppressed", JsonValue::Bool(true));
            resp.push("sha256", JsonValue::Str(hash));
            return HttpResponse::json(200, &resp.into_value());
        }
        self.record_mac_clipboard_hash(hash.clone());
        log_act(
            "phone-clipboard-image",
            &format!("{} ({} B)", mime, bytes.len()),
        );

        let mut ev = JsonObject::new();
        ev.push("mime", JsonValue::Str(mime.to_string()));
        ev.push("sha256", JsonValue::Str(hash.clone()));
        ev.push("bytes", JsonValue::Int(bytes.len() as i64));
        self.emit_phone_event("clipboard.image", &ev.into_value().to_json_string());

        let b64 = base64_encode(&bytes);
        let mut args = JsonObject::new();
        args.push("mime", JsonValue::Str(mime.to_string()));
        args.push("base64", JsonValue::Str(b64));
        args.push("sha256", JsonValue::Str(hash.clone()));
        args.push("bytes", JsonValue::Int(bytes.len() as i64));
        match phone.call(
            "phone.clipboard.set_image",
            args.into_value(),
            PHONE_TOOL_TIMEOUT,
        ) {
            Ok(res) if !res.is_error => {
                let mut resp = JsonObject::new();
                resp.push("ok", JsonValue::Bool(true));
                resp.push("suppressed", JsonValue::Bool(false));
                resp.push("mime", JsonValue::Str(mime.to_string()));
                resp.push("sha256", JsonValue::Str(hash));
                resp.push("bytes", JsonValue::Int(bytes.len() as i64));
                HttpResponse::json(200, &resp.into_value())
            }
            Ok(res) => {
                let msg = crate::phone::first_text_content(&res);
                HttpResponse::json_error(
                    502,
                    if msg.is_empty() {
                        "phone clipboard image set failed"
                    } else {
                        &msg
                    },
                )
            }
            Err(e) => HttpResponse::json_error(503, &e),
        }
    }

    fn parse_clipboard_image_request(
        req: &HttpRequest,
    ) -> Result<(&'static str, Vec<u8>, String), HttpResponse> {
        if req.body.len() > MAX_CLIPBOARD_IMAGE_JSON_BYTES {
            return Err(HttpResponse::json_error(
                413,
                "clipboard image payload exceeds maximum size",
            ));
        }
        let val = match req.json_with_limit(MAX_CLIPBOARD_IMAGE_JSON_BYTES) {
            Ok(v) => v,
            Err(e) if e.contains("exceeds") => return Err(HttpResponse::json_error(413, &e)),
            Err(_) => return Err(HttpResponse::json_error(400, "invalid JSON")),
        };
        let raw_b64 = val.get_str("base64").trim();
        if raw_b64.is_empty() {
            return Err(HttpResponse::json_error(400, "base64 is required"));
        }
        let max_b64_chars = ((MAX_CLIPBOARD_IMAGE_BYTES + 2) / 3) * 4 + 4096;
        if raw_b64.len() > max_b64_chars {
            return Err(HttpResponse::json_error(
                413,
                "clipboard image exceeds 10 MiB limit",
            ));
        }
        let bytes = base64_decode(raw_b64)
            .map_err(|e| HttpResponse::json_error(400, &format!("invalid base64: {e}")))?;
        if bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
            return Err(HttpResponse::json_error(
                413,
                "clipboard image exceeds 10 MiB limit",
            ));
        }
        let mime_opt = {
            let m = val.get_str("mime").trim();
            (!m.is_empty()).then_some(m)
        };
        let canonical = validate_image_bytes(mime_opt, &bytes, false)
            .map_err(|e| HttpResponse::json_error(400, &e))?;
        let computed = sha256_hex(&bytes);
        let declared = val.get_str("sha256").trim();
        if !declared.is_empty() && !declared.eq_ignore_ascii_case(&computed) {
            return Err(HttpResponse::json_error(
                400,
                "sha256 does not match image payload",
            ));
        }
        Ok((canonical, bytes, computed))
    }

    /// `POST /v1/phone/clipboard` (act tier) — Mac clipboard watcher pushes text to phone via Phone Bridge.
    pub fn handle_phone_clipboard(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let text = val.get_str("text").to_string();
        if text.is_empty() {
            return HttpResponse::json_error(400, "text is required");
        }
        if text.len() > MAX_CLIPBOARD_BYTES {
            return HttpResponse::json_error(413, "clipboard text exceeds 64 KiB");
        }
        let hash = sha256_hex(text.as_bytes());
        if self.is_echo_from_phone(&hash) {
            let mut resp = JsonObject::new();
            resp.push("ok", JsonValue::Bool(true));
            resp.push("suppressed", JsonValue::Bool(true));
            resp.push("sha256", JsonValue::Str(hash));
            return HttpResponse::json(200, &resp.into_value());
        }
        self.record_mac_clipboard(&text);
        log_act("phone-clipboard", &format!("{} B", text.len()));

        let mut ev = JsonObject::new();
        ev.push("text", JsonValue::Str(text.clone()));
        ev.push("hash", JsonValue::Str(hash.clone()));
        self.emit_phone_event("clipboard", &ev.into_value().to_json_string());

        let mut args = JsonObject::new();
        args.push("text", JsonValue::Str(text));
        args.push("sha256", JsonValue::Str(hash.clone()));
        match phone.call("phone.clipboard.set", args.into_value(), PHONE_TOOL_TIMEOUT) {
            Ok(res) if !res.is_error => {
                let mut resp = JsonObject::new();
                resp.push("ok", JsonValue::Bool(true));
                resp.push("suppressed", JsonValue::Bool(false));
                resp.push("sha256", JsonValue::Str(hash));
                HttpResponse::json(200, &resp.into_value())
            }
            Ok(res) => {
                let msg = crate::phone::first_text_content(&res);
                HttpResponse::json_error(
                    502,
                    if msg.is_empty() {
                        "phone clipboard set failed"
                    } else {
                        &msg
                    },
                )
            }
            Err(e) => HttpResponse::json_error(503, &e),
        }
    }

    /// `POST /v1/phone/events` (act tier)
    pub fn handle_phone_events(&self, phone: &PhoneBridge, req: &HttpRequest) -> HttpResponse {
        self.handle_phone_events_with_comms(phone, None, req)
    }

    /// `POST /v1/phone/events` (act tier) with Slice 2 Comms state integration.
    pub fn handle_phone_events_with_comms(
        &self,
        phone: &PhoneBridge,
        comms: Option<&crate::comms::CommsState>,
        req: &HttpRequest,
    ) -> HttpResponse {
        self.handle_phone_events_full(phone, comms, None, None, req)
    }

    /// `POST /v1/phone/events` (act tier) with Comms, battery alerts, and per-app rules.
    pub fn handle_phone_events_full(
        &self,
        phone: &PhoneBridge,
        comms: Option<&crate::comms::CommsState>,
        battery_alerts: Option<&crate::rules_alerts::BatteryAlertState>,
        app_rules: Option<&crate::rules_alerts::AppRulesState>,
        req: &HttpRequest,
    ) -> HttpResponse {
        if req.body.len() > MAX_EVENT_BATCH_BYTES {
            return HttpResponse::json_error(413, "event batch exceeds 256 KiB");
        }
        let Ok(val) = req.json() else {
            return HttpResponse::json_error(400, "invalid JSON");
        };
        let Some(events) = val.get("events").and_then(|v| v.as_array()) else {
            return HttpResponse::json_error(400, "events array is required");
        };
        if events.len() > MAX_EVENTS_PER_BATCH {
            return HttpResponse::json_error(400, "too many events in batch (max 64)");
        }
        let batch_device_id = {
            let from_body = val.get_str("device_id").trim();
            if !from_body.is_empty() {
                from_body.to_string()
            } else {
                let from_hdr = req.header("X-Device-Id").trim();
                if !from_hdr.is_empty() {
                    from_hdr.to_string()
                } else {
                    phone.primary_device_id().unwrap_or_default()
                }
            }
        };
        let mut processed = 0usize;
        for ev in events {
            let kind = ev.get_str("type");
            let payload = ev.get("payload").cloned().unwrap_or(JsonValue::Null);
            match kind {
                "battery.changed" => {
                    if let Some(b) = PhoneBattery::from_json(&payload) {
                        let dev_ref =
                            (!batch_device_id.is_empty()).then_some(batch_device_id.as_str());
                        phone.update_device_telemetry(dev_ref, Some(b.clone()), None);
                        self.emit_mac_event("battery.changed", &payload.to_json_string());
                        if let Some(alerts) = battery_alerts {
                            let dev_name = phone.device_display_name(dev_ref);
                            alerts.evaluate_battery(&batch_device_id, &dev_name, &b, self);
                        }
                        processed += 1;
                    }
                }
                "connectivity.changed" => {
                    if let Some(c) = PhoneConnectivity::from_json(&payload) {
                        let dev_ref =
                            (!batch_device_id.is_empty()).then_some(batch_device_id.as_str());
                        phone.update_device_telemetry(dev_ref, None, Some(c));
                        self.emit_mac_event("connectivity.changed", &payload.to_json_string());
                        processed += 1;
                    }
                }
                "clipboard.changed" => {
                    let text = payload.get_str("text");
                    if !text.is_empty() && text.len() <= MAX_CLIPBOARD_BYTES {
                        let hash = sha256_hex(text.as_bytes());
                        if !self.is_echo_from_mac(&hash) {
                            self.record_phone_clipboard(text);
                            let _ = self.mac_ops.clipboard_set(text);
                        }
                        processed += 1;
                    }
                }
                "notification.posted" => {
                    if let Some(c) = comms {
                        if let Some(notif) =
                            crate::comms::PhoneNotification::from_json(&payload, &batch_device_id)
                        {
                            let allow_mirror = if let Some(rules) = app_rules {
                                rules.evaluate_notification_posted(&notif).allow_mirror
                            } else {
                                true
                            };
                            if allow_mirror {
                                c.insert_notification(notif.clone());
                                // Redact notification title/text from logs.
                                log_line(&format!(
                                    "phone-events: notification.posted pkg={:?}",
                                    notif.package
                                ));
                                self.emit_mac_event(
                                    "notification.posted",
                                    &notif.to_json_value().to_json_string(),
                                );
                            } else {
                                log_line(&format!(
                                    "phone-events: notification.posted suppressed pkg={:?}",
                                    notif.package
                                ));
                            }
                            processed += 1;
                        }
                    }
                }
                "notification.removed" => {
                    if let Some(c) = comms {
                        if let Some(key) = c.ingest_notification_removed(&batch_device_id, &payload)
                        {
                            if let Some(rules) = app_rules {
                                rules.evaluate_notification_removed(&batch_device_id, &key);
                            }
                            log_line("phone-events: notification.removed");
                            let mut ev_obj = JsonObject::new();
                            ev_obj.push("key", JsonValue::Str(key));
                            if !batch_device_id.is_empty() {
                                ev_obj.push("device_id", JsonValue::Str(batch_device_id.clone()));
                            }
                            self.emit_mac_event(
                                "notification.removed",
                                &ev_obj.into_value().to_json_string(),
                            );
                            processed += 1;
                        }
                    }
                }
                "telephony.state" => {
                    if let Some(c) = comms {
                        if let Some(cs) =
                            c.ingest_telephony_state(phone, &batch_device_id, &payload)
                        {
                            if let Some(rules) = app_rules {
                                rules.on_call_state(&cs.state);
                            }
                            // Redact caller number/name from logs.
                            log_line(&format!("phone-events: telephony.state state={}", cs.state));
                            self.emit_mac_event(
                                "telephony.state",
                                &cs.to_json_value().to_json_string(),
                            );
                            processed += 1;
                        }
                    }
                }
                "sms.received" => {
                    // Validate minimal structure; never log message body or sender PII.
                    let from = payload.get_str("address").trim();
                    let fallback_from = payload.get_str("from").trim();
                    if !from.is_empty() || !fallback_from.is_empty() {
                        log_line("phone-events: sms.received");
                        self.emit_mac_event("sms.received", &payload.to_json_string());
                        processed += 1;
                    }
                }
                "media.changed" => {
                    if let Some(obj) = payload.as_object() {
                        let mut out = obj.clone();
                        if !batch_device_id.is_empty() && !out.contains_key("device_id") {
                            out.insert("device_id", JsonValue::Str(batch_device_id.clone()));
                        }
                        log_line("phone-events: media.changed");
                        self.emit_mac_event(
                            "media.changed",
                            &JsonValue::Object(out).to_json_string(),
                        );
                        processed += 1;
                    }
                }
                _ => {
                    log_line(&format!("phone-events: ignored unknown type {:?}", kind));
                }
            }
        }
        let mut resp = JsonObject::new();
        resp.push("ok", JsonValue::Bool(true));
        resp.push("processed", JsonValue::Int(processed as i64));
        HttpResponse::json(200, &resp.into_value())
    }

    /// `GET /v1/events` (act tier, SSE Mac -> Phone)
    pub fn handle_events_sse(self: &Arc<Self>, _req: &HttpRequest) -> HttpResponse {
        let rx = self.subscribe_phone();
        HttpResponse::sse(move |sink: &mut dyn SseSink, cancel: CancelToken| {
            serve_event_stream(sink, &cancel, &rx, EVENTS_KEEPALIVE_INTERVAL);
        })
    }

    /// `GET /v1/events/mac` (loopback or act tier, SSE Phone -> Mac for Atrium)
    pub fn handle_mac_events_sse(self: &Arc<Self>, _req: &HttpRequest) -> HttpResponse {
        let rx = self.subscribe_mac();
        HttpResponse::sse(move |sink: &mut dyn SseSink, cancel: CancelToken| {
            serve_event_stream(sink, &cancel, &rx, EVENTS_KEEPALIVE_INTERVAL);
        })
    }
}

fn serve_event_stream(
    sink: &mut dyn SseSink,
    cancel: &CancelToken,
    rx: &Receiver<(String, String)>,
    keepalive_interval: Duration,
) {
    if sink.write_event("hello", "{}").is_err() {
        return;
    }
    let mut last_ka = Instant::now();
    loop {
        if cancel.is_cancelled() {
            return;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok((ev, data)) => {
                if sink.write_event(&ev, &data).is_err() {
                    return;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last_ka.elapsed() >= keepalive_interval {
                    last_ka = Instant::now();
                    if sink.write_event("ping", "{}").is_err() {
                        return;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_util::{http_do, TestServer};
    use crate::pair::Store;
    use crate::sampler::Sampler;
    use crate::server::Server;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[derive(Default)]
    struct MockMacOps {
        opened_urls: Mutex<Vec<String>>,
        pings: Mutex<Vec<(String, String)>>,
        chimes: AtomicU64,
        clipboard: Mutex<Vec<String>>,
        clipboard_image: Mutex<Option<(String, Vec<u8>)>>,
    }

    impl MacOps for MockMacOps {
        fn open_url(&self, url: &str) -> Result<(), String> {
            let valid = validate_share_url(url)?;
            self.opened_urls.lock().unwrap().push(valid);
            Ok(())
        }

        fn notify_ping(&self, title: &str, message: &str) {
            self.pings
                .lock()
                .unwrap()
                .push((title.to_string(), message.to_string()));
        }

        fn play_chime_once(&self) {
            self.chimes.fetch_add(1, Ordering::SeqCst);
        }

        fn clipboard_set(&self, text: &str) -> Result<(), String> {
            self.clipboard.lock().unwrap().push(text.to_string());
            Ok(())
        }

        fn clipboard_image_get(&self) -> Result<Option<(String, Vec<u8>)>, String> {
            Ok(self.clipboard_image.lock().unwrap().clone())
        }

        fn clipboard_image_set(&self, mime: &str, data: &[u8]) -> Result<(), String> {
            *self.clipboard_image.lock().unwrap() = Some((mime.to_string(), data.to_vec()));
            Ok(())
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let d = std::env::temp_dir().join(format!(
            "macagent-cont-{}-{}-{}",
            name,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn test_server(prefix: &str) -> (Arc<Server>, Arc<MockMacOps>, String, PathBuf, PathBuf) {
        let dir = temp_dir(prefix);
        let cfg = dir.join("cfg");
        let downloads = dir.join("Downloads");
        fs::create_dir_all(&cfg).unwrap();
        fs::create_dir_all(&downloads).unwrap();

        let ops = Arc::new(MockMacOps::default());
        let cont = Arc::new(ContinuityState::with_test_deps(
            downloads.clone(),
            ops.clone(),
            None,
            Duration::from_millis(250),
        ));
        let sampler = Sampler::new(Duration::from_secs(1), "", "", Vec::new(), None);
        let store = Arc::new(Store::new(cfg));
        let tok = store.ensure_token().unwrap();
        store.mark_paired();
        let srv = Server::new(sampler, store, "", "").with_continuity(cont);
        (srv, ops, tok, dir, downloads)
    }

    #[test]
    fn test_sha256_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_sanitize_filename_blocks_traversal_and_dotfiles() {
        assert_eq!(
            sanitize_share_filename("../../.ssh/authorized_keys").unwrap(),
            "authorized_keys"
        );
        assert_eq!(
            sanitize_share_filename(r"C:\Users\bob\..\secret.txt").unwrap(),
            "secret.txt"
        );
        assert_eq!(sanitize_share_filename(".bashrc").unwrap(), "_bashrc");
        assert!(sanitize_share_filename("..").is_err());
        assert!(sanitize_share_filename(".").is_err());
        assert!(sanitize_share_filename("   ").is_err());
        assert_eq!(
            sanitize_share_filename("hello\0world.txt").unwrap(),
            "helloworld.txt"
        );
    }

    #[test]
    fn test_validate_share_url_strict_http_https() {
        assert_eq!(
            validate_share_url("https://example.com/a?b=1").unwrap(),
            "https://example.com/a?b=1"
        );
        assert_eq!(
            validate_share_url("http://100.64.0.1:7411/pair").unwrap(),
            "http://100.64.0.1:7411/pair"
        );
        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "smb://server/share",
            "data:text/html,<script>",
            "https://user:pass@example.com/",
            "https://example.com/bad space",
        ] {
            assert!(
                validate_share_url(bad).is_err(),
                "expected error for {bad:?}"
            );
        }
        let long = format!("https://example.com/{}", "a".repeat(2050));
        assert!(validate_share_url(&long).is_err());
    }

    #[test]
    fn test_share_file_writes_0644_collision_safe_and_enforces_256mib_cap() {
        let (srv, _, tok, dir, downloads) = test_server("share-file");

        // Unauthenticated fails 401.
        let unauth = srv.handle(
            &HttpRequest::new_test("POST", "/v1/share/file", b"hi")
                .with_header("X-File-Name", "note.txt"),
        );
        assert_eq!(unauth.status, 401);

        // Traversal filename is confined inside Downloads with mode 0644.
        let r1 = srv.handle(
            &HttpRequest::new_test("POST", "/v1/share/file", b"hello-world")
                .with_header("Authorization", &format!("Bearer {tok}"))
                .with_header("X-File-Name", "../../evil/report.txt"),
        );
        assert_eq!(r1.status, 201, "{}", r1.body_string());
        let j1 = r1.json_value().unwrap();
        assert_eq!(j1.get_str("filename"), "report.txt");
        assert_eq!(j1.get_str("sha256"), sha256_hex(b"hello-world"));
        let p1 = downloads.join("report.txt");
        assert_eq!(fs::read(&p1).unwrap(), b"hello-world");
        let mode = fs::metadata(&p1).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644);

        // Duplicate filename gets collision-safe suffix.
        let r2 = srv.handle(
            &HttpRequest::new_test("POST", "/v1/share/file", b"second")
                .with_header("Authorization", &format!("Bearer {tok}"))
                .with_header("X-File-Name", "report.txt"),
        );
        assert_eq!(r2.status, 201);
        assert_eq!(
            r2.json_value().unwrap().get_str("filename"),
            "report (1).txt"
        );

        // Over 256 MiB Content-Length header returns 413 cleanly (no OOM).
        let ts = TestServer::start(Arc::clone(&srv));
        let too_big = format!("{}", MAX_SHARE_FILE_BYTES + 1);
        let resp = http_do(
            "POST",
            &format!("{}/v1/share/file", ts.url()),
            &[
                ("Authorization", &format!("Bearer {tok}")),
                ("X-File-Name", "huge.bin"),
                ("Content-Length", &too_big),
            ],
            &[],
            Some(Duration::from_secs(2)),
        );
        // Note: http_do overwrites Content-Length with body.len(), so test srv.handle directly for header > cap
        drop(resp);
        let r_big = srv.handle(
            &HttpRequest::new_test("POST", "/v1/share/file", b"")
                .with_header("Authorization", &format!("Bearer {tok}"))
                .with_header("X-File-Name", "huge.bin")
                .with_header("Content-Length", &too_big),
        );
        assert_eq!(r_big.status, 413);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_share_url_and_staged_mac_to_phone_share() {
        let (srv, ops, tok, dir, downloads) = test_server("share-staged");

        // Phone -> Mac URL
        let bad_url = srv.handle(
            &HttpRequest::new_test("POST", "/v1/share/url", r#"{"url":"file:///etc/passwd"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(bad_url.status, 400);

        let ok_url = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/share/url",
                r#"{"url":"https://vitruviansoftware.dev"}"#,
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(ok_url.status, 200);
        assert_eq!(
            *ops.opened_urls.lock().unwrap(),
            vec!["https://vitruviansoftware.dev".to_string()]
        );

        // Mac -> Phone staged file
        let src = downloads.join("outbound.txt");
        fs::write(&src, b"mac-to-phone-payload").unwrap();

        let _link = srv.phone.attach_fake_phone_for_test(|call| {
            assert_eq!(call.tool, "phone.share.receive");
            (
                r#"{"saved_uri":"content://downloads/1"}"#.to_string(),
                false,
            )
        });

        let body = format!(r#"{{"kind":"file","path":{:?}}}"#, src.to_string_lossy());
        let r = srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/share", body)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(r.status, 200, "{}", r.body_string());
        let j = r.json_value().unwrap();
        let dl_path = j.get_str("download_path").to_string();
        assert!(dl_path.starts_with("/v1/share/staged/"), "{dl_path}");

        // Both /v1/share/staged/<id> and /v1/share/pending/<id> require auth and stream payload.
        assert_eq!(
            srv.handle(&HttpRequest::new_test("GET", &dl_path, ""))
                .status,
            401
        );
        let dl = srv.handle(
            &HttpRequest::new_test("GET", &dl_path, "")
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(dl.status, 200);
        assert_eq!(dl.body_bytes(), b"mac-to-phone-payload");
        assert_eq!(
            dl.header("X-Share-Sha256"),
            Some(sha256_hex(b"mac-to-phone-payload").as_str())
        );

        let pending_path = dl_path.replace("/staged/", "/pending/");
        let dl2 = srv.handle(
            &HttpRequest::new_test("GET", &pending_path, "")
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(dl2.status, 200);
        assert_eq!(dl2.body_bytes(), b"mac-to-phone-payload");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ping_find_ring_clipboard_echo_and_telemetry() {
        let (srv, ops, tok, dir, _) = test_server("cont-flow");
        let _link = srv.phone.attach_fake_phone_for_test(|call| {
            let out = match call.tool.as_str() {
                "phone.ping" => r#"{"ok":true}"#,
                "phone.ring" => r#"{"ringing":true}"#,
                "phone.clipboard.set" => r#"{"ok":true}"#,
                _ => r#"{"ok":true}"#,
            };
            (out.to_string(), false)
        });

        // Ping Mac + Ping Phone
        let ping = srv.handle(
            &HttpRequest::new_test("POST", "/v1/ping", r#"{"message":"hey mac"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(ping.status, 200);
        thread::sleep(Duration::from_millis(30));
        assert!(!ops.pings.lock().unwrap().is_empty());

        let p_ping = srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/ping", r#"{"message":"hey phone"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(p_ping.status, 200);

        // Find Mac (/v1/find-mac and /v1/find) + stop
        let f_start = srv.handle(
            &HttpRequest::new_test("POST", "/v1/find-mac", "{}")
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(f_start.status, 200);
        assert_eq!(f_start.json_value().unwrap().get_bool("ringing"), true);
        let f_get = srv.handle(&HttpRequest::new_test("GET", "/v1/find-mac", ""));
        assert_eq!(f_get.json_value().unwrap().get_bool("ringing"), true);
        let f_stop = srv.handle(
            &HttpRequest::new_test("POST", "/v1/find", r#"{"action":"stop"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(f_stop.status, 200);
        assert_eq!(f_stop.json_value().unwrap().get_bool("ringing"), false);

        // Ring Phone
        let p_ring = srv.handle(
            &HttpRequest::new_test("POST", "/v1/phone/ring", r#"{"action":"start"}"#)
                .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(p_ring.status, 200);
        assert_eq!(p_ring.json_value().unwrap().get_bool("ringing"), true);

        // Clipboard echo suppression
        srv.continuity.record_phone_clipboard("hello-from-phone");
        let echo_resp = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/clipboard",
                r#"{"text":"hello-from-phone"}"#,
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(echo_resp.status, 200);
        assert_eq!(echo_resp.json_value().unwrap().get_bool("suppressed"), true);

        let push_resp = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/clipboard",
                r#"{"text":"fresh-from-mac"}"#,
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(push_resp.status, 200);
        assert_eq!(
            push_resp.json_value().unwrap().get_bool("suppressed"),
            false
        );

        // Telemetry -> GET /v1/phone
        let tel_resp = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/telemetry",
                r#"{"battery":{"percent":84,"charging":true},"connectivity":{"type":"wifi","name":"HomeWiFi","signal_level":4,"metered":false}}"#,
            )
            .with_header("Authorization", &format!("Bearer {tok}")),
        );
        assert_eq!(tel_resp.status, 200, "{}", tel_resp.body_string());
        let phone_status = srv
            .handle(&HttpRequest::new_test("GET", "/v1/phone", ""))
            .json_value()
            .unwrap();
        assert_eq!(phone_status.get("battery").unwrap().get_i32("percent"), 84);
        assert_eq!(
            phone_status.get("battery").unwrap().get_bool("charging"),
            true
        );
        assert_eq!(
            phone_status.get("connectivity").unwrap().get_str("type"),
            "wifi"
        );
        assert_eq!(
            phone_status
                .get("connectivity")
                .unwrap()
                .get_i32("signal_level"),
            4
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_all_new_continuity_act_endpoints_require_bearer_token() {
        let (srv, _, _, dir, _) = test_server("cont-auth");
        for (method, path) in [
            ("POST", "/v1/share/file"),
            ("POST", "/v1/share/url"),
            ("GET", "/v1/share/staged/s-1"),
            ("GET", "/v1/share/pending/s-1"),
            ("POST", "/v1/phone/share"),
            ("POST", "/v1/ping"),
            ("POST", "/v1/phone/ping"),
            ("POST", "/v1/find"),
            ("POST", "/v1/find-mac"),
            ("POST", "/v1/phone/ring"),
            ("POST", "/v1/clipboard/sync"),
            ("GET", "/v1/clipboard/image"),
            ("POST", "/v1/clipboard/image"),
            ("POST", "/v1/phone/clipboard"),
            ("POST", "/v1/phone/clipboard/image"),
            ("POST", "/v1/phone/telemetry"),
            ("POST", "/v1/phone/events"),
            ("GET", "/v1/events"),
        ] {
            let resp = srv.handle(&HttpRequest::new_test(method, path, "{}"));
            assert_eq!(resp.status, 401, "{method} {path}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_chunked_share_file_upload_over_tcp_writes_full_payload() {
        let (srv, _ops, tok, dir, dl) = test_server("cont-chunked");
        let srv = Arc::new(srv);
        let srv_handle = Arc::clone(&srv);
        let tcp_srv =
            crate::http_util::TestServer::start(move |req: &HttpRequest| srv_handle.handle(req));

        let payload = b"chunked-streamed-content-from-android";
        let mut raw = format!(
            "POST /v1/share/file HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {tok}\r\nX-File-Name: streamed.bin\r\nTransfer-Encoding: chunked\r\n\r\n"
        )
        .into_bytes();
        let (part1, part2) = payload.split_at(15);
        raw.extend_from_slice(format!("{:x}\r\n", part1.len()).as_bytes());
        raw.extend_from_slice(part1);
        raw.extend_from_slice(b"\r\n");
        raw.extend_from_slice(format!("{:x}\r\n", part2.len()).as_bytes());
        raw.extend_from_slice(part2);
        raw.extend_from_slice(b"\r\n0\r\n\r\n");

        let mut stream = std::net::TcpStream::connect(&tcp_srv.addr).unwrap();
        std::io::Write::write_all(&mut stream, &raw).unwrap();
        std::io::Write::flush(&mut stream).unwrap();
        let mut resp = String::new();
        std::io::Read::read_to_string(&mut stream, &mut resp).unwrap();

        assert!(resp.starts_with("HTTP/1.1 201"), "{resp}");
        let saved_bytes = fs::read(dl.join("streamed.bin")).unwrap();
        assert_eq!(saved_bytes, payload);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_clipboard_image_get_post_phone_proxy_and_loop_suppression() {
        let (srv, ops, tok, dir, _) = test_server("clip-img");
        let auth = format!("Bearer {tok}");

        // Empty image clipboard -> 204 No Content.
        let empty = srv.handle(
            &HttpRequest::new_test("GET", "/v1/clipboard/image", "")
                .with_header("Authorization", &auth),
        );
        assert_eq!(empty.status, 204);

        // Subscribe to /v1/events/mac to observe clipboard.image broadcast.
        let mac_rx = srv.continuity.subscribe_mac();

        // Valid 1x1 PNG bytes.
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
        let png_bytes = base64_decode(png_b64).unwrap();
        let png_sha = sha256_hex(&png_bytes);

        // Reject invalid magic bytes / non-PNG/JPEG payloads.
        let bad = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/clipboard/image",
                format!(
                    r#"{{"mime":"image/png","base64":"{}"}}"#,
                    base64_encode(b"not-a-png")
                ),
            )
            .with_header("Authorization", &auth),
        );
        assert_eq!(bad.status, 400);

        // Reject > 10 MiB payloads with 413.
        let oversized_b64 = "A".repeat(((MAX_CLIPBOARD_IMAGE_BYTES + 1) / 3 + 2) * 4);
        let too_big = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/clipboard/image",
                format!(r#"{{"mime":"image/png","base64":"{oversized_b64}"}}"#),
            )
            .with_header("Authorization", &auth),
        );
        assert_eq!(too_big.status, 413);

        // POST /v1/clipboard/image writes pasteboard and broadcasts clipboard.image SSE.
        let post_resp = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/clipboard/image",
                format!(r#"{{"mime":"image/png","base64":"{png_b64}"}}"#),
            )
            .with_header("Authorization", &auth),
        );
        assert_eq!(post_resp.status, 200, "{}", post_resp.body_string());
        let pj = post_resp.json_value().unwrap();
        assert_eq!(pj.get_bool("suppressed"), false);
        assert_eq!(pj.get_str("sha256"), png_sha);
        assert_eq!(
            ops.clipboard_image
                .lock()
                .unwrap()
                .as_ref()
                .map(|(m, _)| m.as_str()),
            Some("image/png")
        );
        let (ev_name, ev_data) = mac_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(ev_name, "clipboard.image");
        assert!(ev_data.contains(&png_sha));

        // GET /v1/clipboard/image now returns the stored PNG.
        let get_resp = srv.handle(
            &HttpRequest::new_test("GET", "/v1/clipboard/image", "")
                .with_header("Authorization", &auth),
        );
        assert_eq!(get_resp.status, 200);
        let gj = get_resp.json_value().unwrap();
        assert_eq!(gj.get_str("mime"), "image/png");
        assert_eq!(gj.get_str("sha256"), png_sha);
        assert_eq!(gj.get_i64("bytes"), png_bytes.len() as i64);

        // Echo back to /v1/phone/clipboard/image is suppressed without calling phone tool.
        let echo_resp = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/clipboard/image",
                format!(r#"{{"mime":"image/png","base64":"{png_b64}"}}"#),
            )
            .with_header("Authorization", &auth),
        );
        assert_eq!(echo_resp.status, 200);
        assert_eq!(echo_resp.json_value().unwrap().get_bool("suppressed"), true);

        // Fresh Mac JPEG image proxies phone.clipboard.set_image.
        let seen_tool = Arc::new(Mutex::new(String::new()));
        let seen_clone = Arc::clone(&seen_tool);
        let _link = srv.phone.attach_fake_phone_for_test(move |call| {
            *seen_clone.lock().unwrap() = call.tool.clone();
            (r#"{"ok":true}"#.to_string(), false)
        });
        let jpeg_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46];
        let jpeg_b64 = base64_encode(&jpeg_bytes);
        let proxy_resp = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/phone/clipboard/image",
                format!(r#"{{"mime":"image/jpeg","base64":"{jpeg_b64}"}}"#),
            )
            .with_header("Authorization", &auth),
        );
        assert_eq!(proxy_resp.status, 200, "{}", proxy_resp.body_string());
        assert_eq!(
            proxy_resp.json_value().unwrap().get_bool("suppressed"),
            false
        );
        assert_eq!(*seen_tool.lock().unwrap(), "phone.clipboard.set_image");

        // Echo back from phone for that JPEG is suppressed too.
        let echo_mac = srv.handle(
            &HttpRequest::new_test(
                "POST",
                "/v1/clipboard/image",
                format!(r#"{{"mime":"image/jpeg","base64":"{jpeg_b64}"}}"#),
            )
            .with_header("Authorization", &auth),
        );
        assert_eq!(echo_mac.status, 200);
        assert_eq!(echo_mac.json_value().unwrap().get_bool("suppressed"), true);

        let _ = fs::remove_dir_all(&dir);
    }
}
