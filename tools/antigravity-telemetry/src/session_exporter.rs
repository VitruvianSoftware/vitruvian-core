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

//! Transcript-tailing exporter daemon (`session_exporter.py`).
//!
//! Antigravity, the `agy` CLI and Claude Code all write JSONL transcripts.
//! This tails them from a per-file byte offset kept in a state file, keeps
//! cumulative per-session counts (turns, tools, subagents, tokens), posts
//! those as monotonic OTLP sums once per scan, and posts a span per new tool
//! call.
//!
//! The per-line handling deliberately mirrors the Python `try`/`except`
//! structure: a malformed line is skipped, but whatever it incremented before
//! the error stays incremented, exactly as in Python.

use crate::http_client::{send_exporter_payload, send_exporter_payload_result};
use crate::json::{dumps, ValueExt, J};
use crate::pyutil::{
    add_assign, as_number, get, get_or, gt_zero, index_mut, py_iter, py_len, py_str,
    require_hashable, strip, truthy, PyResult,
};
use crate::sys;
use crate::telemetry_hook::{get_hostname, get_target_endpoint, DEFAULT_ENDPOINT};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

pub const DEFAULT_ANTIGRAVITY_MODEL: &str = "gemini-3.8-flash";
const LEGACY_DEFAULT_MODEL: &str = "gemini-3.7-flash";
const CLAUDE_DEFAULT_MODEL: &str = "claude-opus-5";
pub const DEFAULT_ACTIVE_SCAN_SECS: f64 = 2.0;
pub const DEFAULT_IDLE_SCAN_SECS: f64 = 20.0;
pub const DEFAULT_ACTIVE_GRACE_SECS: f64 = 30.0;
pub const HISTOGRAM_BOUNDS: [f64; 9] = [
    10.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2500.0, 5000.0, 10000.0,
];

/// One brain directory per Antigravity surface.
pub fn default_brain_dirs() -> Vec<String> {
    vec![
        sys::expanduser("~/.gemini/antigravity/brain"),
        sys::expanduser("~/.gemini/antigravity-cli/brain"),
        sys::expanduser("~/.gemini/antigravity-ide/brain"),
    ]
}

pub fn default_claude_dir() -> String {
    sys::expanduser("~/.claude/projects")
}

pub fn default_state_file() -> String {
    sys::expanduser("~/.gemini/antigravity/.telemetry_state.json")
}

/// The `service` label for a transcript, from the brain directory it is in.
pub fn service_for_transcript(path: &str) -> &'static str {
    if path.contains("/antigravity-cli/") {
        "agy"
    } else if path.contains("/antigravity-ide/") {
        "antigravity-ide"
    } else {
        "antigravity"
    }
}

/// The model a `<USER_SETTINGS_CHANGE>` line switches to, as a slug:
/// "... setting `Model Selection` from X to Gemini 3.8 Flash (High)." gives
/// `gemini-3.8-flash`.
///
/// A hand translation of
/// `re.search(r"setting [`']Model Selection[`'] from .*? to (.*?)\.(?:\s+|$)")`
/// with its leftmost, lazy-first matching order.
pub fn parse_model_selection(text: &str) -> Option<String> {
    let c: Vec<char> = text.chars().collect();
    let n = c.len();
    let lit = |at: usize, s: &str| -> bool {
        let s: Vec<char> = s.chars().collect();
        at + s.len() <= n && c[at..at + s.len()] == s[..]
    };
    let quote = |at: usize| at < n && (c[at] == '`' || c[at] == '\'');
    let at_end_or_space = |at: usize| at >= n || crate::pyutil::is_space(c[at]);

    let mut found: Option<(usize, usize)> = None;
    'start: for i in 0..n {
        if !lit(i, "setting ")
            || !quote(i + 8)
            || !lit(i + 9, "Model Selection")
            || !quote(i + 24)
            || !lit(i + 25, " from ")
        {
            continue;
        }
        let p = i + 31;
        let mut k = p;
        loop {
            if k > p && c[k - 1] == '\n' {
                break;
            }
            if lit(k, " to ") {
                let q = k + 4;
                let mut j = q;
                loop {
                    if j > q && c[j - 1] == '\n' {
                        break;
                    }
                    if j < n && c[j] == '.' && at_end_or_space(j + 1) {
                        found = Some((q, j));
                        break 'start;
                    }
                    if j >= n {
                        break;
                    }
                    j += 1;
                }
            }
            if k >= n {
                break;
            }
            k += 1;
        }
    }
    let (q, j) = found?;
    let raw: String = c[q..j].iter().collect();
    let raw = strip(&raw);
    let cleaned = strip(&remove_parentheticals(raw)).to_string();
    let slug = cleaned.to_lowercase().replace(' ', "-");
    if slug.is_empty() {
        None
    } else {
        Some(slug)
    }
}

/// `re.sub(r"\s*\([^)]*\)", "", s)`.
fn remove_parentheticals(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let mut j = i;
        while j < c.len() && crate::pyutil::is_space(c[j]) {
            j += 1;
        }
        if j < c.len() && c[j] == '(' {
            if let Some(close) = c[j + 1..].iter().position(|ch| *ch == ')') {
                i = j + 1 + close + 1;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// `re.findall(r"conversationId[\\\"\s:]+([0-9a-f-]{36})", text)`.
pub fn find_conversation_ids(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let key: Vec<char> = "conversationId".chars().collect();
    let sep = |ch: char| ch == '\\' || ch == '"' || ch == ':' || crate::pyutil::is_space(ch);
    let hexish = |ch: char| ch.is_ascii_digit() || ('a'..='f').contains(&ch) || ch == '-';
    let mut out = Vec::new();
    let mut i = 0;
    while i + key.len() <= c.len() {
        if c[i..i + key.len()] != key[..] {
            i += 1;
            continue;
        }
        let mut j = i + key.len();
        let sep_start = j;
        while j < c.len() && sep(c[j]) {
            j += 1;
        }
        if j > sep_start && j + 36 <= c.len() && c[j..j + 36].iter().all(|ch| hexish(*ch)) {
            out.push(c[j..j + 36].iter().collect());
            i = j + 36;
        } else {
            i += 1;
        }
    }
    out
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

fn is_dir_entry(entry: &std::fs::DirEntry) -> bool {
    match entry.file_type() {
        Ok(ft) if ft.is_dir() => true,
        Ok(ft) if ft.is_symlink() => entry.path().is_dir(),
        _ => false,
    }
}

fn metadata_mtime_secs(meta: &std::fs::Metadata) -> Option<f64> {
    meta.modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as f64 + d.subsec_nanos() as f64 * 1e-9)
}

/// Directory entries in `readdir` order, as `glob` sees them (hidden names
/// excluded).
fn list_dir(dir: &str) -> Vec<String> {
    match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !is_hidden(n))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// `glob(brain_dir/*/.system_generated/logs/transcript.jsonl)`.
pub fn glob_brain_transcripts(brain_dir: &str) -> Vec<String> {
    list_dir(brain_dir)
        .into_iter()
        .map(|name| {
            sys::join(
                &sys::join(brain_dir, &name),
                ".system_generated/logs/transcript.jsonl",
            )
        })
        .filter(|p| std::fs::symlink_metadata(p).is_ok())
        .collect()
}

/// Brain transcripts with their already-fetched `Metadata` so `scan_antigravity`
/// performs a single `stat()` per transcript instead of `symlink_metadata` +
/// `metadata` + `sys::mtime`.
fn brain_transcripts_with_meta(brain_dir: &str) -> Vec<(String, std::fs::Metadata)> {
    let Ok(entries) = std::fs::read_dir(brain_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_hidden(&name) || !is_dir_entry(&entry) {
            continue;
        }
        let path = sys::join(
            &sys::join(brain_dir, &name),
            ".system_generated/logs/transcript.jsonl",
        );
        if let Ok(meta) = std::fs::metadata(&path) {
            out.push((path, meta));
        }
    }
    out
}

/// `glob(claude_dir/*/*.jsonl)`.
pub fn glob_claude_transcripts(claude_dir: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(claude_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.filter_map(|e| e.ok()) {
        let project = entry.file_name().to_string_lossy().into_owned();
        if is_hidden(&project) || !is_dir_entry(&entry) {
            continue;
        }
        let pdir = sys::join(claude_dir, &project);
        for name in list_dir(&pdir) {
            if name.ends_with(".jsonl") {
                out.push(sys::join(&pdir, &name));
            }
        }
    }
    out
}

/// Claude Code transcripts with their already-fetched `Metadata` so
/// `scan_claude` avoids redundant `stat()` calls.
fn claude_transcripts_with_meta(claude_dir: &str) -> Vec<(String, std::fs::Metadata)> {
    let Ok(entries) = std::fs::read_dir(claude_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.filter_map(|e| e.ok()) {
        let project = entry.file_name().to_string_lossy().into_owned();
        if is_hidden(&project) || !is_dir_entry(&entry) {
            continue;
        }
        let pdir = sys::join(claude_dir, &project);
        for name in list_dir(&pdir) {
            if name.ends_with(".jsonl") {
                let path = sys::join(&pdir, &name);
                if let Ok(meta) = std::fs::metadata(&path) {
                    out.push((path, meta));
                }
            }
        }
    }
    out
}

/// Decode with `errors="ignore"`: invalid UTF-8 bytes are dropped.
fn decode_ignore(mut bytes: &[u8]) -> String {
    let mut out = String::new();
    loop {
        match std::str::from_utf8(bytes) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let good = e.valid_up_to();
                out.push_str(std::str::from_utf8(&bytes[..good]).expect("validated prefix"));
                let skip = e.error_len().unwrap_or(bytes.len() - good);
                bytes = &bytes[good + skip..];
            }
        }
    }
}

/// Text-mode lines with universal newlines (`\n`, `\r\n` and `\r` all end a
/// line), decoded with `errors="ignore"`. Returns the lines and the number of
/// bytes consumed.
fn universal_lines(bytes: &[u8]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                lines.push(decode_ignore(&bytes[start..i]) + "\n");
                i += 1;
                start = i;
            }
            b'\r' => {
                lines.push(decode_ignore(&bytes[start..i]) + "\n");
                i += if bytes.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < bytes.len() {
        lines.push(decode_ignore(&bytes[start..]));
    }
    lines
}

/// The first `max` lines of a file, for model detection.
fn head_lines(path: &str, max: usize) -> std::io::Result<Vec<String>> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut out = Vec::new();
    let mut buf = Vec::new();
    while out.len() < max {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        for line in universal_lines(&buf) {
            if out.len() < max {
                out.push(line);
            }
        }
    }
    Ok(out)
}

/// Everything from `offset` to the end of the file, as lines, plus the new
/// offset (Python's `f.tell()` at EOF).
fn read_from(path: &str, offset: u64) -> std::io::Result<(Vec<String>, u64)> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    Ok((universal_lines(&bytes), offset + bytes.len() as u64))
}

fn zero_tokens() -> J {
    J::obj(vec![
        ("input", J::int(0)),
        ("output", J::int(0)),
        ("cached", J::int(0)),
        ("thinking", J::int(0)),
    ])
}

fn new_session(service: &str, model: J) -> J {
    J::obj(vec![
        ("service", J::str(service)),
        ("model", model),
        ("offset", J::int(0)),
        ("turns", J::int(0)),
        ("tools", J::empty_obj()),
        ("subagents", J::int(0)),
        ("tokens", zero_tokens()),
        ("mtime", J::int(0)),
    ])
}

fn reset_counts(st: &mut J) {
    st.set("turns", J::int(0));
    st.set("tools", J::empty_obj());
    st.set("subagents", J::int(0));
    st.set("tokens", zero_tokens());
}

/// `st["a"]["b"] += inc`.
fn bump2(st: &mut J, a: &str, b: &str, inc: i128) -> PyResult<()> {
    let inner = index_mut(st, a)?;
    let slot = index_mut(inner, b)?;
    add_assign(slot, &J::int(inc))
}

/// `st[a] += inc`.
fn bump(st: &mut J, a: &str, inc: &J) -> PyResult<()> {
    add_assign(index_mut(st, a)?, inc)
}

/// `st["tools"][name] = st["tools"].get(name, 0) + 1`.
fn bump_tool(st: &mut J, tname: &J) -> PyResult<()> {
    let tools = index_mut(st, "tools")?;
    require_hashable(tname)?;
    let key = py_str(tname);
    let current = get(tools, &key)?.cloned().unwrap_or(J::int(0));
    let next = crate::pyutil::num_add(&current, &J::int(1))?;
    // `tools` is a dict here, or `get` above would have failed.
    tools.set(&key, next);
    Ok(())
}

/// A span to export for one new tool call.
#[derive(Clone, Debug)]
pub struct PendingSpan {
    pub name: String,
    pub tool_name: J,
    pub duration_ms: f64,
    pub model: J,
}

/// `st.get("model", default)`: a present `null` stays `null`.
fn model_or(st: &J, default: &J) -> J {
    st.get("model").cloned().unwrap_or_else(|| default.clone())
}

pub struct TranscriptScanner {
    pub brain_dirs: Vec<String>,
    pub claude_dir: String,
    pub state_file: String,
    pub endpoint: String,
    pub host: String,
    pub latest_model: String,
    /// Conversation id -> model, learned from a parent's `GENERIC` steps so a
    /// subagent's transcript gets its parent's model.
    pub subagent_models: Vec<(String, J)>,
    /// Transcript path -> cumulative session state (a dict per path).
    pub sessions: J,
    state_dirty: bool,
    last_saved_json: Option<String>,
}

fn sm_get<'a>(map: &'a [(String, J)], key: &str) -> Option<&'a J> {
    map.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn sm_set(map: &mut Vec<(String, J)>, key: &str, value: J) {
    match map.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => map.push((key.to_string(), value)),
    }
}

struct AgCtx<'a> {
    new_events: &'a mut i64,
    spans: &'a mut Vec<PendingSpan>,
    latest_model: &'a mut String,
    subagent_models: &'a mut Vec<(String, J)>,
    convo_id: &'a str,
    backfill_all: bool,
}

fn process_antigravity_step(step: &J, st: &mut J, ctx: &mut AgCtx) -> PyResult<()> {
    let stype = get(step, "type")?.cloned().unwrap_or(J::Null);
    let content = get_or(step, "content", J::str(""))?;

    if stype == J::str("USER_INPUT") {
        if let J::Str(text) = &content {
            if text.contains("<USER_SETTINGS_CHANGE>") {
                if let Some(det) = parse_model_selection(text) {
                    st.set("model", J::str(det.clone()));
                    *ctx.latest_model = det.clone();
                    if !ctx.convo_id.is_empty() {
                        sm_set(ctx.subagent_models, ctx.convo_id, J::str(det));
                    }
                }
            }
        }
    }

    let th = get_or(step, "thinking", J::str(""))?;
    if truthy(&th) {
        if let J::Str(s) = &th {
            bump2(
                st,
                "tokens",
                "thinking",
                (s.chars().count() as f64 / 4.0) as i128,
            )?;
        }
    }

    if stype == J::str("PLANNER_RESPONSE") {
        bump(st, "turns", &J::int(1))?;
        *ctx.new_events += 1;
        bump2(st, "tokens", "input", 4500)?;
        bump2(st, "tokens", "output", 350)?;
        bump2(st, "tokens", "cached", 32000)?;

        for tc in py_iter(&get_or(step, "tool_calls", J::Arr(vec![]))?)? {
            let tname = get_or(&tc, "name", J::str("unknown"))?;
            bump_tool(st, &tname)?;
            let dur_ms = match tname.as_str() {
                Some("run_command") => 450.0,
                Some("replace_file_content") | Some("write_to_file") => 120.0,
                Some("invoke_subagent") => {
                    bump(st, "subagents", &J::int(1))?;
                    2500.0
                }
                _ => 180.0,
            };
            if !ctx.backfill_all {
                let latest = J::str(ctx.latest_model.clone());
                ctx.spans.push(PendingSpan {
                    name: format!("antigravity:{}", py_str(&tname)),
                    tool_name: tname.clone(),
                    duration_ms: dur_ms,
                    model: model_or(st, &latest),
                });
            }
        }
    } else if stype == J::str("GENERIC") {
        *ctx.new_events += 1;
        if let J::Str(text) = &content {
            if text.contains("conversationId") {
                for child in find_conversation_ids(text) {
                    let latest = J::str(ctx.latest_model.clone());
                    sm_set(ctx.subagent_models, &child, model_or(st, &latest));
                }
            }
        }
    }
    Ok(())
}

struct CcCtx<'a> {
    new_events: &'a mut i64,
    spans: &'a mut Vec<PendingSpan>,
    backfill_all: bool,
}

fn process_claude_line(obj: &J, st: &mut J, ctx: &mut CcCtx) -> PyResult<()> {
    let msg = get_or(obj, "message", J::empty_obj())?;
    let is_assistant = get(obj, "type")?
        .map(|t| *t == J::str("assistant"))
        .unwrap_or(false)
        || get(&msg, "role")?
            .map(|r| *r == J::str("assistant"))
            .unwrap_or(false);
    if !is_assistant {
        return Ok(());
    }
    *ctx.new_events += 1;
    let model = get_or(&msg, "model", J::str(CLAUDE_DEFAULT_MODEL))?;
    st.set("model", model.clone());
    bump(st, "turns", &J::int(1))?;

    let usage = get_or(&msg, "usage", J::empty_obj())?;
    if truthy(&usage) {
        let input = get_or(&usage, "input_tokens", J::int(0))?;
        add_assign(index_mut(index_mut(st, "tokens")?, "input")?, &input)?;
        let output = get_or(&usage, "output_tokens", J::int(0))?;
        add_assign(index_mut(index_mut(st, "tokens")?, "output")?, &output)?;
        let cached = crate::pyutil::num_add(
            &get_or(&usage, "cache_read_input_tokens", J::int(0))?,
            &get_or(&usage, "cache_creation_input_tokens", J::int(0))?,
        )?;
        add_assign(index_mut(index_mut(st, "tokens")?, "cached")?, &cached)?;
        if let Some(thinking) = usage.get("thinking_tokens") {
            let thinking = thinking.clone();
            add_assign(index_mut(index_mut(st, "tokens")?, "thinking")?, &thinking)?;
        }
    }

    for block in py_iter(&get_or(&msg, "content", J::Arr(vec![]))?)? {
        if !matches!(block, J::Obj(_)) {
            continue;
        }
        let btype = block.get("type").cloned().unwrap_or(J::Null);
        if btype == J::str("thinking") {
            let th_text = block.get("thinking").cloned().unwrap_or(J::str(""));
            let len = py_len(&th_text)?;
            bump2(st, "tokens", "thinking", (len as f64 / 4.0) as i128)?;
        } else if btype == J::str("tool_use") {
            let tname = block.get("name").cloned().unwrap_or(J::str("unknown"));
            bump_tool(st, &tname)?;
            let dur_ms = match tname.as_str() {
                Some("Bash") => 600.0,
                Some("Edit") | Some("Write") => 150.0,
                Some("Agent") | Some("Subagent") => {
                    bump(st, "subagents", &J::int(1))?;
                    3500.0
                }
                _ => 220.0,
            };
            if !ctx.backfill_all {
                ctx.spans.push(PendingSpan {
                    name: format!("claude-code:{}", py_str(&tname)),
                    tool_name: tname.clone(),
                    duration_ms: dur_ms,
                    model: model.clone(),
                });
            }
        }
    }
    Ok(())
}

/// `st.get("offset", 0)` as a seek position.
fn offset_of(st: &J) -> u64 {
    match st.get("offset") {
        Some(J::Int(s)) => match s.parse::<i128>() {
            Ok(i) if i > 0 => i as u64,
            _ => 0,
        },
        Some(J::Bool(true)) => 1,
        _ => 0,
    }
}

/// A small ordered multimap stand-in for the Python dicts keyed by tuples.
struct Tally<K: PartialEq + Clone> {
    entries: Vec<(K, J)>,
}

impl<K: PartialEq + Clone> Tally<K> {
    fn new() -> Self {
        Tally {
            entries: Vec::new(),
        }
    }

    fn add(&mut self, key: K, inc: &J) {
        match self.entries.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => {
                if let Ok(v) = crate::pyutil::num_add(&slot.1, inc) {
                    slot.1 = v;
                }
            }
            None => {
                let start = crate::pyutil::num_add(&J::int(0), inc).unwrap_or(J::int(0));
                self.entries.push((key, start));
            }
        }
    }

    fn get(&self, key: &K) -> Option<&J> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

fn sattr(key: &str, value: J) -> J {
    J::obj(vec![
        ("key", J::str(key)),
        ("value", J::obj(vec![("stringValue", value)])),
    ])
}

impl TranscriptScanner {
    pub fn new(
        brain_dirs: Option<Vec<String>>,
        claude_dir: Option<&str>,
        state_file: Option<&str>,
        endpoint: &str,
        host: Option<&str>,
    ) -> Self {
        let dirs = brain_dirs.unwrap_or_else(default_brain_dirs);
        let host = match host {
            Some(h) if !h.is_empty() => h.to_string(),
            _ => get_hostname(),
        };
        let mut s = TranscriptScanner {
            brain_dirs: dirs.iter().map(|d| sys::expanduser(d)).collect(),
            claude_dir: sys::expanduser(
                &claude_dir
                    .map(str::to_string)
                    .unwrap_or_else(default_claude_dir),
            ),
            state_file: sys::expanduser(
                &state_file
                    .map(str::to_string)
                    .unwrap_or_else(default_state_file),
            ),
            endpoint: endpoint.trim_end_matches('/').to_string(),
            host,
            latest_model: DEFAULT_ANTIGRAVITY_MODEL.to_string(),
            subagent_models: Vec::new(),
            sessions: J::empty_obj(),
            state_dirty: false,
            last_saved_json: None,
        };
        let (sessions, dirty, saved_json) = s.load_state_with_meta();
        s.sessions = sessions;
        s.state_dirty = dirty;
        s.last_saved_json = saved_json;
        s
    }

    /// Per-transcript byte offsets.
    pub fn offsets(&self) -> Vec<(String, J)> {
        match &self.sessions {
            J::Obj(pairs) => pairs
                .iter()
                .map(|(k, v)| (k.clone(), v.get("offset").cloned().unwrap_or(J::int(0))))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn is_state_dirty(&self) -> bool {
        self.state_dirty
    }

    fn load_state_with_meta(&self) -> (J, bool, Option<String>) {
        let Ok(bytes) = std::fs::read(&self.state_file) else {
            return (J::empty_obj(), false, None);
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return (J::empty_obj(), false, None);
        };
        let Ok(mut parsed) = J::parse(&text) else {
            return (J::empty_obj(), false, None);
        };
        let J::Obj(pairs) = &mut parsed else {
            return (J::empty_obj(), false, None);
        };
        let raw = std::mem::take(pairs);
        let mut migrated = J::empty_obj();
        let mut changed = false;
        for (k, v) in raw {
            match v {
                J::Obj(_) => migrated.set(&k, v),
                // Legacy format: path -> offset.
                J::Int(_) | J::Bool(_) => {
                    migrated.set(&k, J::obj(vec![("offset", v)]));
                    changed = true;
                }
                _ => {
                    changed = true;
                }
            }
        }
        let saved_json = if changed { None } else { Some(text) };
        (migrated, changed, saved_json)
    }

    fn write_state_json(&self, json: &str) -> bool {
        let dir = sys::dirname(&self.state_file);
        if std::fs::create_dir_all(if dir.is_empty() { "." } else { &dir }).is_err() {
            return false;
        }
        let tmp = format!("{}.tmp.{}", self.state_file, std::process::id());
        if std::fs::write(&tmp, json).is_ok() {
            std::fs::rename(&tmp, &self.state_file).is_ok()
        } else {
            false
        }
    }

    pub fn save_state(&self) {
        let _ = self.write_state_json(&dumps(&self.sessions, Some(2), true));
    }

    /// Persist `.telemetry_state.json` only when in-memory state was dirtied
    /// and its serialized JSON differs from what is already on disk.
    pub fn save_state_if_dirty(&mut self) -> bool {
        if !self.state_dirty {
            return false;
        }
        let serialized = dumps(&self.sessions, Some(2), true);
        if self.last_saved_json.as_deref() == Some(serialized.as_str()) {
            self.state_dirty = false;
            return false;
        }
        if self.write_state_json(&serialized) {
            self.last_saved_json = Some(serialized);
            self.state_dirty = false;
            true
        } else {
            false
        }
    }

    fn ensure_session(&mut self, path: &str, make: impl FnOnce() -> J) -> bool {
        if !self.sessions.contains_key(path) {
            self.sessions.set(path, make());
            self.state_dirty = true;
            true
        } else {
            false
        }
    }

    /// Scan Antigravity transcripts in every brain directory; returns the
    /// number of new events.
    pub fn scan_antigravity(&mut self, backfill_all: bool) -> i64 {
        let mut transcripts = Vec::new();
        for brain_dir in &self.brain_dirs {
            if !std::path::Path::new(brain_dir).exists() {
                continue;
            }
            transcripts.extend(brain_transcripts_with_meta(brain_dir));
        }
        if transcripts.is_empty() {
            return 0;
        }
        let mut new_events = 0i64;
        let mut spans: Vec<PendingSpan> = Vec::new();
        let mut dirty = false;
        let now_secs = sys::now_secs();

        for (path, meta) in transcripts {
            let file_size = meta.len();
            let file_mtime = metadata_mtime_secs(&meta);
            let convo_id = sys::basename(&sys::dirname(&sys::dirname(&sys::dirname(&path))));
            let initial_model = sm_get(&self.subagent_models, &convo_id)
                .cloned()
                .unwrap_or_else(|| J::str(self.latest_model.clone()));
            let service = service_for_transcript(&path);
            if self.ensure_session(&path, || new_session(service, initial_model)) {
                dirty = true;
            }

            let latest_model = &mut self.latest_model;
            let subagent_models = &mut self.subagent_models;
            let st = self.sessions.get_mut(&path).expect("ensured above");
            let srv_val = J::str(service);
            if st.get("service") != Some(&srv_val) {
                st.set("service", srv_val);
                dirty = true;
            }

            let model = st.get("model").cloned().unwrap_or(J::Null);
            if model.is_null() || model == J::str(LEGACY_DEFAULT_MODEL) {
                if let Some(m) = sm_get(subagent_models, &convo_id).cloned() {
                    if st.get("model") != Some(&m) {
                        st.set("model", m);
                        dirty = true;
                    }
                } else if let Ok(lines) = head_lines(&path, 15) {
                    for hline in lines {
                        if hline.contains("<USER_SETTINGS_CHANGE>") {
                            if let Some(det) = parse_model_selection(&hline) {
                                let det_val = J::str(det.clone());
                                if st.get("model") != Some(&det_val) {
                                    st.set("model", det_val);
                                    dirty = true;
                                }
                                *latest_model = det.clone();
                                sm_set(subagent_models, &convo_id, J::str(det));
                                break;
                            }
                        }
                    }
                }
                let recent = file_mtime.map(|m| m > now_secs - 86400.0).unwrap_or(false);
                if st.get("model") == Some(&J::str(LEGACY_DEFAULT_MODEL)) && recent {
                    let latest_val = J::str(latest_model.clone());
                    if st.get("model") != Some(&latest_val) {
                        st.set("model", latest_val);
                        dirty = true;
                    }
                }
            }

            let last_offset = if backfill_all { 0 } else { offset_of(st) };
            if backfill_all {
                reset_counts(st);
                dirty = true;
            }
            if file_size <= last_offset && !backfill_all {
                continue;
            }

            let mtime_val = file_mtime.map(J::Float).unwrap_or(J::int(0));
            if st.get("mtime") != Some(&mtime_val) {
                st.set("mtime", mtime_val);
                dirty = true;
            }
            match read_from(&path, last_offset) {
                Ok((lines, end)) => {
                    let mut ctx = AgCtx {
                        new_events: &mut new_events,
                        spans: &mut spans,
                        latest_model,
                        subagent_models,
                        convo_id: &convo_id,
                        backfill_all,
                    };
                    for line in lines {
                        if strip(&line).is_empty() {
                            continue;
                        }
                        if let Ok(step) = J::parse(&line) {
                            let _ = process_antigravity_step(&step, st, &mut ctx);
                        }
                    }
                    let end_val = J::int(end as i128);
                    if st.get("offset") != Some(&end_val) {
                        st.set("offset", end_val);
                        dirty = true;
                    }
                }
                Err(e) => {
                    eprintln!(
                        "[session_exporter] Error reading Antigravity transcript {}: {}",
                        path, e
                    );
                }
            }
        }

        if dirty {
            self.state_dirty = true;
        }
        if !spans.is_empty() {
            spans.truncate(20);
            self.dispatch_traces("antigravity", &spans);
        }
        new_events
    }

    /// Scan Claude Code session transcripts under `~/.claude/projects/`.
    pub fn scan_claude(&mut self, backfill_all: bool) -> i64 {
        if !std::path::Path::new(&self.claude_dir).exists() {
            return 0;
        }
        let transcripts = claude_transcripts_with_meta(&self.claude_dir);
        let mut new_events = 0i64;
        let mut spans: Vec<PendingSpan> = Vec::new();
        let mut dirty = false;

        for (path, meta) in transcripts {
            let file_size = meta.len();
            let file_mtime = metadata_mtime_secs(&meta);
            if self.ensure_session(&path, || {
                new_session("claude-code", J::str(CLAUDE_DEFAULT_MODEL))
            }) {
                dirty = true;
            }
            let st = self.sessions.get_mut(&path).expect("ensured above");

            let last_offset = if backfill_all { 0 } else { offset_of(st) };
            if backfill_all {
                reset_counts(st);
                dirty = true;
            }
            if file_size <= last_offset && !backfill_all {
                continue;
            }

            let mtime_val = file_mtime.map(J::Float).unwrap_or(J::int(0));
            if st.get("mtime") != Some(&mtime_val) {
                st.set("mtime", mtime_val);
                dirty = true;
            }
            match read_from(&path, last_offset) {
                Ok((lines, end)) => {
                    let mut ctx = CcCtx {
                        new_events: &mut new_events,
                        spans: &mut spans,
                        backfill_all,
                    };
                    for line in lines {
                        if strip(&line).is_empty() {
                            continue;
                        }
                        if let Ok(obj) = J::parse(&line) {
                            let _ = process_claude_line(&obj, st, &mut ctx);
                        }
                    }
                    let end_val = J::int(end as i128);
                    if st.get("offset") != Some(&end_val) {
                        st.set("offset", end_val);
                        dirty = true;
                    }
                }
                Err(e) => {
                    eprintln!(
                        "[session_exporter] Error reading Claude transcript {}: {}",
                        path, e
                    );
                }
            }
        }

        if dirty {
            self.state_dirty = true;
        }
        if !spans.is_empty() {
            spans.truncate(20);
            self.dispatch_traces("claude-code", &spans);
        }
        new_events
    }

    /// Scan everything, post the cumulative state, persist offsets if changed.
    pub fn scan_once(&mut self, backfill_all: bool) -> i64 {
        let ag = self.scan_antigravity(backfill_all);
        let cc = self.scan_claude(backfill_all);
        self.dispatch_cumulative_state();
        self.save_state_if_dirty();
        ag + cc
    }

    /// One `resourceMetrics` entry per observed service, in sorted service order.
    fn build_cumulative_resource_metrics(&mut self) -> Vec<(String, J)> {
        let now = sys::now_secs();
        let t = J::Str(sys::now_ns().to_string());
        let host = J::str(self.host.clone());

        let mut services_seen: Vec<String> = Vec::new();
        let mut sessions_by_service: Tally<String> = Tally::new();
        let mut active_by_service: Tally<String> = Tally::new();
        let mut active_by_model: Tally<(String, J)> = Tally::new();
        let mut turns_by_key: Tally<(String, J)> = Tally::new();
        let mut subagents_by_service: Tally<String> = Tally::new();
        let mut tokens_by_key: Tally<(String, J, String)> = Tally::new();
        let mut tools_by_key: Tally<(String, String)> = Tally::new();

        let mut dirty = false;
        if let J::Obj(pairs) = &mut self.sessions {
            for (path, st) in pairs.iter_mut() {
                let (srv, mdl) = if path.contains(".claude") {
                    let m = st
                        .get("model")
                        .filter(|m| truthy(m))
                        .cloned()
                        .unwrap_or(J::str(CLAUDE_DEFAULT_MODEL));
                    ("claude-code".to_string(), m)
                } else {
                    let m = st
                        .get("model")
                        .filter(|m| truthy(m))
                        .cloned()
                        .unwrap_or(J::str(self.latest_model.clone()));
                    (service_for_transcript(path).to_string(), m)
                };
                let srv_val = J::str(srv.clone());
                if st.get("service") != Some(&srv_val) {
                    st.set("service", srv_val);
                    dirty = true;
                }
                if st.get("model") != Some(&mdl) {
                    st.set("model", mdl.clone());
                    dirty = true;
                }
                if !services_seen.contains(&srv) {
                    services_seen.push(srv.clone());
                }
                sessions_by_service.add(srv.clone(), &J::int(1));

                let mtime = st.get("mtime").and_then(as_number).unwrap_or(0.0);
                if mtime > now - 900.0 {
                    active_by_service.add(srv.clone(), &J::int(1));
                    active_by_model.add((srv.clone(), mdl.clone()), &J::int(1));
                }

                let turns = st.get("turns").cloned().unwrap_or(J::int(0));
                if gt_zero(&turns) {
                    turns_by_key.add((srv.clone(), mdl.clone()), &turns);
                }
                let subagents = st.get("subagents").cloned().unwrap_or(J::int(0));
                if gt_zero(&subagents) {
                    subagents_by_service.add(srv.clone(), &subagents);
                }
                if let Some(J::Obj(tokens)) = st.get("tokens") {
                    for (ttype, count) in tokens {
                        if gt_zero(count) {
                            tokens_by_key.add((srv.clone(), mdl.clone(), ttype.clone()), count);
                        }
                    }
                }
                if let Some(J::Obj(tools)) = st.get("tools") {
                    for (tname, count) in tools {
                        if gt_zero(count) {
                            tools_by_key.add((srv.clone(), tname.clone()), count);
                        }
                    }
                }
            }
        }

        let mut observed: Vec<String> = services_seen;
        for s in ["antigravity", "claude-code"] {
            if !observed.iter().any(|o| o == s) {
                observed.push(s.to_string());
            }
        }
        observed.sort();

        let dp = |attrs: Vec<J>, value: &J| {
            J::obj(vec![
                ("attributes", J::Arr(attrs)),
                ("timeUnixNano", t.clone()),
                ("asInt", J::Str(py_str(value))),
            ])
        };
        let sum_metric = |name: &str, desc: &str, unit: &str, dps: Vec<J>| {
            J::obj(vec![
                ("name", J::str(name)),
                ("description", J::str(desc)),
                ("unit", J::str(unit)),
                (
                    "sum",
                    J::obj(vec![
                        ("aggregationTemporality", J::int(2)),
                        ("isMonotonic", J::Bool(true)),
                        ("dataPoints", J::Arr(dps)),
                    ]),
                ),
            ])
        };

        let mut payloads = Vec::new();
        for srv in observed {
            let srv_j = J::str(srv.clone());
            let mut metrics: Vec<J> = Vec::new();

            // 1. Active sessions gauge.
            metrics.push(J::obj(vec![
                ("name", J::str("antigravity_active_session_count")),
                (
                    "description",
                    J::str("Count of currently active agent sessions"),
                ),
                ("unit", J::str("{sessions}")),
                (
                    "gauge",
                    J::obj(vec![(
                        "dataPoints",
                        J::Arr(vec![dp(
                            vec![
                                sattr("host", host.clone()),
                                sattr("service", srv_j.clone()),
                                sattr("status", J::str("active")),
                            ],
                            active_by_service.get(&srv).unwrap_or(&J::int(0)),
                        )]),
                    )]),
                ),
            ]));

            // 1b. Active sessions per model.
            let model_active: Vec<J> = active_by_model
                .entries
                .iter()
                .filter(|((s, _), c)| *s == srv && gt_zero(c))
                .map(|((_, mdl), c)| {
                    dp(
                        vec![
                            sattr("host", host.clone()),
                            sattr("model", mdl.clone()),
                            sattr("service", srv_j.clone()),
                        ],
                        c,
                    )
                })
                .collect();
            if !model_active.is_empty() {
                metrics.push(J::obj(vec![
                    ("name", J::str("antigravity_active_model_sessions")),
                    (
                        "description",
                        J::str("Count of currently active agent sessions per model"),
                    ),
                    ("unit", J::str("{sessions}")),
                    ("gauge", J::obj(vec![("dataPoints", J::Arr(model_active))])),
                ]));
            }

            // 2. Cumulative sessions.
            metrics.push(sum_metric(
                "antigravity_session_count_total",
                "Total count of agent sessions",
                "{sessions}",
                vec![dp(
                    vec![
                        sattr("host", host.clone()),
                        sattr("service", srv_j.clone()),
                        sattr("status", J::str("completed")),
                    ],
                    sessions_by_service.get(&srv).unwrap_or(&J::int(0)),
                )],
            ));

            // 3. Turns and API requests.
            let mut turn_dps = Vec::new();
            let mut api_dps = Vec::new();
            for ((s, mdl), count) in &turns_by_key.entries {
                if *s == srv && gt_zero(count) {
                    let attrs = vec![
                        sattr("host", host.clone()),
                        sattr("model", mdl.clone()),
                        sattr("service", srv_j.clone()),
                    ];
                    let mut api_attrs = attrs.clone();
                    api_attrs.push(sattr("status_code", J::str("200")));
                    turn_dps.push(dp(attrs, count));
                    api_dps.push(dp(api_attrs, count));
                }
            }
            if !turn_dps.is_empty() {
                metrics.push(sum_metric(
                    "antigravity_turn_count_total",
                    "Total agent turns in session",
                    "{turns}",
                    turn_dps,
                ));
                metrics.push(sum_metric(
                    "antigravity_api_request_count_total",
                    "Total API requests sent to model provider",
                    "{requests}",
                    api_dps,
                ));
            }

            // 4. Tokens.
            let token_dps: Vec<J> = tokens_by_key
                .entries
                .iter()
                .filter(|((s, _, _), c)| *s == srv && gt_zero(c))
                .map(|((_, mdl, ttype), c)| {
                    dp(
                        vec![
                            sattr("host", host.clone()),
                            sattr("model", mdl.clone()),
                            sattr("service", srv_j.clone()),
                            sattr("token_type", J::str(ttype.clone())),
                        ],
                        c,
                    )
                })
                .collect();
            if !token_dps.is_empty() {
                metrics.push(sum_metric(
                    "antigravity_token_usage_total",
                    "Total count of LLM tokens consumed",
                    "{tokens}",
                    token_dps,
                ));
            }

            // 5. Tool calls and their (estimated) latency histogram.
            let mut tool_dps = Vec::new();
            let mut latency_dps = Vec::new();
            for ((s, tname), count) in &tools_by_key.entries {
                if *s != srv || !gt_zero(count) {
                    continue;
                }
                let attrs = vec![
                    sattr("host", host.clone()),
                    sattr("service", srv_j.clone()),
                    sattr("tool_name", J::str(tname.clone())),
                    sattr("status", J::str("success")),
                ];
                tool_dps.push(dp(attrs.clone(), count));

                let dur_ms = match tname.as_str() {
                    "Bash" | "run_command" => 600.0,
                    "Agent" | "invoke_subagent" => 3500.0,
                    "Edit" | "replace_file_content" | "Write" => 150.0,
                    _ => 180.0,
                };
                let mut buckets: Vec<J> = vec![J::int(0); HISTOGRAM_BOUNDS.len() + 1];
                match HISTOGRAM_BOUNDS.iter().position(|b| dur_ms <= *b) {
                    Some(i) => buckets[i] = count.clone(),
                    None => *buckets.last_mut().expect("non-empty") = count.clone(),
                }
                latency_dps.push(J::obj(vec![
                    ("attributes", J::Arr(attrs)),
                    ("timeUnixNano", t.clone()),
                    ("count", J::Str(py_str(count))),
                    ("sum", J::Float(as_number(count).unwrap_or(0.0) * dur_ms)),
                    (
                        "bucketCounts",
                        J::Arr(buckets.iter().map(|b| J::Str(py_str(b))).collect()),
                    ),
                    (
                        "explicitBounds",
                        J::Arr(HISTOGRAM_BOUNDS.iter().map(|b| J::Float(*b)).collect()),
                    ),
                ]));
            }
            if !tool_dps.is_empty() {
                metrics.push(sum_metric(
                    "antigravity_tool_call_count_total",
                    "Total count of tools executed",
                    "{calls}",
                    tool_dps,
                ));
            }
            if !latency_dps.is_empty() {
                metrics.push(J::obj(vec![
                    ("name", J::str("antigravity_tool_call_latency_milliseconds")),
                    (
                        "description",
                        J::str("Execution latency of tool calls in milliseconds"),
                    ),
                    ("unit", J::str("ms")),
                    (
                        "histogram",
                        J::obj(vec![
                            ("aggregationTemporality", J::int(2)),
                            ("dataPoints", J::Arr(latency_dps)),
                        ]),
                    ),
                ]));
            }

            // 6. Subagents.
            if let Some(sub) = subagents_by_service.get(&srv).filter(|c| gt_zero(c)) {
                metrics.push(sum_metric(
                    "antigravity_subagent_spawn_count_total",
                    "Total count of subagents invoked",
                    "{subagents}",
                    vec![dp(
                        vec![
                            sattr("host", host.clone()),
                            sattr("service", srv_j.clone()),
                            sattr("subagent_type", J::str("research")),
                        ],
                        sub,
                    )],
                ));
            }

            let rm = J::obj(vec![
                (
                    "resource",
                    J::obj(vec![(
                        "attributes",
                        J::Arr(vec![
                            sattr("service.name", srv_j.clone()),
                            sattr("host.name", host.clone()),
                        ]),
                    )]),
                ),
                (
                    "scopeMetrics",
                    J::Arr(vec![J::obj(vec![
                        (
                            "scope",
                            J::obj(vec![
                                ("name", J::str(format!("{}-session-exporter", srv))),
                                ("version", J::str("1.0.0")),
                            ]),
                        ),
                        ("metrics", J::Arr(metrics)),
                    ])]),
                ),
            ]);
            payloads.push((srv, rm));
        }
        if dirty {
            self.state_dirty = true;
        }
        payloads
    }

    /// The cumulative OTLP metrics for all observed services batched into a
    /// single `{"resourceMetrics": [...]}` payload.
    pub fn build_cumulative_payload(&mut self) -> J {
        let entries: Vec<J> = self
            .build_cumulative_resource_metrics()
            .into_iter()
            .map(|(_, rm)| rm)
            .collect();
        J::obj(vec![("resourceMetrics", J::Arr(entries))])
    }

    /// The cumulative OTLP metrics for each service, one export request per
    /// service, in sorted service order.
    pub fn build_cumulative_payloads(&mut self) -> Vec<(String, J)> {
        self.build_cumulative_resource_metrics()
            .into_iter()
            .map(|(srv, rm)| (srv, J::obj(vec![("resourceMetrics", J::Arr(vec![rm]))])))
            .collect()
    }
}

/// Outcome of dispatching cumulative metrics across all observed services.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DispatchResult {
    pub sent: usize,
    pub failed: usize,
    pub last_error: Option<String>,
}

/// Aggregated statistics for a single agent surface (`agy`, `antigravity`,
/// `antigravity-ide`, `claude-code`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServiceStats {
    pub service: String,
    pub sessions: u64,
    pub active_sessions: u64,
    pub turns: u64,
    pub tool_calls: u64,
    pub subagents: u64,
    pub tokens_input: u64,
    pub tokens_output: u64,
    pub tokens_cached: u64,
    pub tokens_thinking: u64,
}

impl ServiceStats {
    pub fn total_tokens(&self) -> u64 {
        self.tokens_input
            .saturating_add(self.tokens_output)
            .saturating_add(self.tokens_cached)
            .saturating_add(self.tokens_thinking)
    }
}

/// Point-in-time summary of everything the scanner currently tracks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatsSnapshot {
    pub host: String,
    pub endpoint: String,
    pub total_sessions: u64,
    pub active_sessions: u64,
    pub total_turns: u64,
    pub total_tool_calls: u64,
    pub total_subagents: u64,
    pub total_tokens: u64,
    pub services: Vec<ServiceStats>,
}

/// Exponential backoff and deduplicated error logging for export retries so an
/// unreachable collector cannot spam megabytes of repeated stderr lines.
#[derive(Clone, Debug)]
pub struct ExportBackoff {
    base_secs: f64,
    max_secs: f64,
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
    last_logged_at: Option<f64>,
    suppressed_errors: u64,
}

impl ExportBackoff {
    pub fn new(base_secs: f64, max_secs: f64) -> Self {
        Self {
            base_secs: base_secs.max(1.0),
            max_secs: max_secs.max(base_secs.max(1.0)),
            consecutive_failures: 0,
            last_error: None,
            last_logged_at: None,
            suppressed_errors: 0,
        }
    }

    /// How long to wait before the next heartbeat dispatch.
    pub fn current_interval_secs(&self) -> f64 {
        if self.consecutive_failures == 0 {
            return self.base_secs;
        }
        let exp = self.consecutive_failures.min(10) as i32;
        (self.base_secs * 2f64.powi(exp)).min(self.max_secs)
    }

    /// Record a successful dispatch. Returns a recovery message if recovering
    /// from prior failures.
    pub fn record_success(&mut self) -> Option<String> {
        let prev = self.consecutive_failures;
        let suppressed = self.suppressed_errors;
        self.consecutive_failures = 0;
        self.last_error = None;
        self.last_logged_at = None;
        self.suppressed_errors = 0;
        if prev > 0 {
            if suppressed > 0 {
                Some(format!(
                    "[session_exporter] Export recovered after {} consecutive failures ({} identical errors suppressed)",
                    prev, suppressed
                ))
            } else {
                Some(format!(
                    "[session_exporter] Export recovered after {} consecutive failures",
                    prev
                ))
            }
        } else {
            None
        }
    }

    /// Record a failed dispatch. Returns a log line only on the first failure,
    /// when the error message changes, or once every `max_secs` seconds.
    pub fn record_failure(&mut self, endpoint: &str, err: &str, now_secs: f64) -> Option<String> {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let same_err = self.last_error.as_deref() == Some(err);
        let due_to_log = match self.last_logged_at {
            None => true,
            Some(prev) => !same_err || (now_secs - prev) >= self.max_secs,
        };
        self.last_error = Some(err.to_string());
        if due_to_log {
            let suppressed = self.suppressed_errors;
            self.suppressed_errors = 0;
            self.last_logged_at = Some(now_secs);
            let next_secs = self.current_interval_secs() as u64;
            if suppressed > 0 {
                Some(format!(
                    "[session_exporter] Export to {}/v1/metrics failed: {} ({} identical errors suppressed; next retry in {}s)",
                    endpoint, err, suppressed, next_secs
                ))
            } else {
                Some(format!(
                    "[session_exporter] Export to {}/v1/metrics failed: {} (next retry in {}s)",
                    endpoint, err, next_secs
                ))
            }
        } else {
            self.suppressed_errors = self.suppressed_errors.saturating_add(1);
            None
        }
    }
}

fn j_as_u64(v: Option<&J>) -> u64 {
    match v {
        Some(j) => {
            if let Some(n) = j.as_i128() {
                if n > 0 {
                    return n as u64;
                }
                return 0;
            }
            if let Some(f) = as_number(j) {
                if f > 0.0 {
                    return f as u64;
                }
            }
            0
        }
        None => 0,
    }
}

impl TranscriptScanner {
    /// Compute a read-only summary of all tracked transcripts, grouped by
    /// surface (`agy`, `antigravity`, `antigravity-ide`, `claude-code`).
    pub fn snapshot(&self) -> StatsSnapshot {
        let now = sys::now_secs();
        let mut by_service: std::collections::BTreeMap<String, ServiceStats> =
            std::collections::BTreeMap::new();

        if let J::Obj(pairs) = &self.sessions {
            for (path, st) in pairs {
                let srv = if path.contains(".claude") {
                    "claude-code".to_string()
                } else {
                    service_for_transcript(path).to_string()
                };
                let entry = by_service
                    .entry(srv.clone())
                    .or_insert_with(|| ServiceStats {
                        service: srv,
                        ..ServiceStats::default()
                    });
                entry.sessions = entry.sessions.saturating_add(1);
                let mtime = st.get("mtime").and_then(as_number).unwrap_or(0.0);
                if mtime > now - 900.0 {
                    entry.active_sessions = entry.active_sessions.saturating_add(1);
                }
                entry.turns = entry.turns.saturating_add(j_as_u64(st.get("turns")));
                entry.subagents = entry
                    .subagents
                    .saturating_add(j_as_u64(st.get("subagents")));
                if let Some(J::Obj(tools)) = st.get("tools") {
                    for (_, count) in tools {
                        entry.tool_calls = entry.tool_calls.saturating_add(j_as_u64(Some(count)));
                    }
                }
                if let Some(J::Obj(tokens)) = st.get("tokens") {
                    for (ttype, count) in tokens {
                        let c = j_as_u64(Some(count));
                        match ttype.as_str() {
                            "input" => entry.tokens_input = entry.tokens_input.saturating_add(c),
                            "output" => entry.tokens_output = entry.tokens_output.saturating_add(c),
                            "cached" => entry.tokens_cached = entry.tokens_cached.saturating_add(c),
                            "thinking" => {
                                entry.tokens_thinking = entry.tokens_thinking.saturating_add(c)
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        let services: Vec<ServiceStats> = by_service.into_values().collect();
        let total_sessions = services.iter().map(|s| s.sessions).sum();
        let active_sessions = services.iter().map(|s| s.active_sessions).sum();
        let total_turns = services.iter().map(|s| s.turns).sum();
        let total_tool_calls = services.iter().map(|s| s.tool_calls).sum();
        let total_subagents = services.iter().map(|s| s.subagents).sum();
        let total_tokens = services.iter().map(|s| s.total_tokens()).sum();

        StatsSnapshot {
            host: self.host.clone(),
            endpoint: self.endpoint.clone(),
            total_sessions,
            active_sessions,
            total_turns,
            total_tool_calls,
            total_subagents,
            total_tokens,
            services,
        }
    }

    /// Post cumulative metrics for every service in a single batched OTLP
    /// request and return the aggregate result without spamming stderr on
    /// repeated failures.
    pub fn dispatch_cumulative_state_checked(&mut self) -> DispatchResult {
        let mut res = DispatchResult::default();
        let url = format!("{}/v1/metrics", self.endpoint);
        let payload = self.build_cumulative_payload();
        match send_exporter_payload_result(&url, &payload) {
            Ok(()) => res.sent = 1,
            Err(err) => {
                res.failed = 1;
                res.last_error = Some(err);
            }
        }
        res
    }

    /// Post the cumulative metrics for every service in a single batched OTLP
    /// request.
    pub fn dispatch_cumulative_state(&mut self) {
        let payload = self.build_cumulative_payload();
        send_exporter_payload(&format!("{}/v1/metrics", self.endpoint), &payload);
    }

    /// One trace per tool call, for Tempo.
    pub fn build_traces_payload(&self, service_name: &str, spans: &[PendingSpan]) -> J {
        let t_now = sys::now_ns();
        let host = J::str(self.host.clone());
        let items: Vec<J> = spans
            .iter()
            .map(|s| {
                let dur_ns = (s.duration_ms * 1_000_000.0) as i128;
                let span_id = sys::uuid4_hex()[..16].to_string();
                J::obj(vec![
                    ("traceId", J::Str(sys::uuid4_hex())),
                    ("spanId", J::Str(span_id)),
                    ("name", J::str(s.name.clone())),
                    ("kind", J::int(1)),
                    ("startTimeUnixNano", J::Str((t_now - dur_ns).to_string())),
                    ("endTimeUnixNano", J::Str(t_now.to_string())),
                    (
                        "attributes",
                        J::Arr(vec![
                            sattr("service.name", J::str(service_name)),
                            sattr("tool.name", s.tool_name.clone()),
                            sattr("host.name", host.clone()),
                            sattr("model", s.model.clone()),
                        ]),
                    ),
                    ("status", J::obj(vec![("code", J::int(1))])),
                ])
            })
            .collect();
        J::obj(vec![(
            "resourceSpans",
            J::Arr(vec![J::obj(vec![
                (
                    "resource",
                    J::obj(vec![(
                        "attributes",
                        J::Arr(vec![
                            sattr("service.name", J::str(service_name)),
                            sattr("host.name", host.clone()),
                        ]),
                    )]),
                ),
                (
                    "scopeSpans",
                    J::Arr(vec![J::obj(vec![
                        (
                            "scope",
                            J::obj(vec![
                                ("name", J::str(format!("{}-session-exporter", service_name))),
                                ("version", J::str("1.0.0")),
                            ]),
                        ),
                        ("spans", J::Arr(items)),
                    ])]),
                ),
            ])]),
        )])
    }

    fn dispatch_traces(&self, service_name: &str, spans: &[PendingSpan]) {
        if spans.is_empty() {
            return;
        }
        let payload = self.build_traces_payload(service_name, spans);
        send_exporter_payload(&format!("{}/v1/traces", self.endpoint), &payload);
    }
}

/// Adaptive scan cadence: fast polling (`active_secs`) while transcripts are
/// actively changing (and for `grace_secs` afterward), then backing off to
/// `idle_secs` to eliminate idle `stat()` churn.
#[derive(Clone, Debug)]
pub struct AdaptiveScanSchedule {
    active_secs: f64,
    idle_secs: f64,
    grace_secs: f64,
    last_activity_at: Option<f64>,
}

impl AdaptiveScanSchedule {
    pub fn new(active_secs: f64, idle_secs: f64, grace_secs: f64) -> Self {
        let active_secs = active_secs.max(0.0);
        Self {
            active_secs,
            idle_secs: idle_secs.max(active_secs),
            grace_secs: grace_secs.max(0.0),
            last_activity_at: None,
        }
    }

    pub fn note_activity(&mut self, now_secs: f64) {
        self.last_activity_at = Some(now_secs);
    }

    pub fn record_scan(&mut self, had_activity: bool, now_secs: f64) {
        if had_activity {
            self.note_activity(now_secs);
        }
    }

    pub fn next_interval_secs(&self, now_secs: f64) -> f64 {
        match self.last_activity_at {
            Some(last) if (now_secs - last) < self.grace_secs => self.active_secs,
            _ => self.idle_secs,
        }
    }
}

const LOG_CAP_INTERVAL_SECS: f64 = 60.0;

fn cap_telemetry_logs_in_dir(dir: &str, max_bytes: u64) {
    let stdout_log = std::path::Path::new(dir).join("session_exporter.log");
    let stderr_log = std::path::Path::new(dir).join("session_exporter.err");
    if let Err(e) = vitruvian_log_cap::cap_stdio_logs(&stdout_log, &stderr_log, max_bytes) {
        eprintln!("[session_exporter] log cap: {e}");
    }
}

fn cap_telemetry_stdio_logs() {
    cap_telemetry_logs_in_dir(
        &crate::cli::exporter_log_dir(),
        vitruvian_log_cap::DEFAULT_MAX_BYTES,
    );
}

/// The persistent loop: a full backfill, then incremental scans on an adaptive
/// schedule (`interval` when active, backing off to 20s when idle), posting
/// state on new events or on the heartbeat cadence (backing off exponentially
/// up to 5 minutes when the collector is unreachable, with deduplicated error
/// logging).
pub fn run_daemon(interval: f64, endpoint: &str, host: Option<&str>) -> ! {
    cap_telemetry_stdio_logs();
    let mut scanner = TranscriptScanner::new(None, None, None, endpoint, host);
    println!(
        "[session_exporter] Started daemon on {} -> {}",
        scanner.host, scanner.endpoint
    );
    use std::io::Write;
    let _ = std::io::stdout().flush();

    let mut backoff = ExportBackoff::new(10.0, 300.0);
    scanner.scan_antigravity(true);
    scanner.scan_claude(true);
    let initial = scanner.dispatch_cumulative_state_checked();
    let now = sys::now_secs();
    if let Some(err) = initial.last_error {
        if let Some(line) = backoff.record_failure(&scanner.endpoint, &err, now) {
            eprintln!("{}", line);
        }
    }
    scanner.save_state_if_dirty();

    let active_secs = interval.max(0.0);
    let idle_secs = if active_secs == 0.0 {
        0.0
    } else {
        active_secs.max(DEFAULT_IDLE_SCAN_SECS)
    };
    let mut schedule = AdaptiveScanSchedule::new(active_secs, idle_secs, DEFAULT_ACTIVE_GRACE_SECS);
    schedule.note_activity(now);

    let mut last_heartbeat = now;
    let mut last_log_cap = now;
    loop {
        let mut new_events = scanner.scan_antigravity(false);
        new_events += scanner.scan_claude(false);
        let dirty_before_dispatch = scanner.is_state_dirty();
        let now = sys::now_secs();
        if now - last_log_cap >= LOG_CAP_INTERVAL_SECS {
            cap_telemetry_stdio_logs();
            last_log_cap = now;
        }
        let heartbeat_due = now - last_heartbeat >= backoff.current_interval_secs();
        if new_events > 0 || heartbeat_due {
            let res = scanner.dispatch_cumulative_state_checked();
            if let Some(err) = res.last_error {
                if let Some(line) = backoff.record_failure(&scanner.endpoint, &err, now) {
                    eprintln!("{}", line);
                }
            } else if let Some(line) = backoff.record_success() {
                eprintln!("{}", line);
            }
            scanner.save_state_if_dirty();
            last_heartbeat = now;
        } else if dirty_before_dispatch {
            scanner.save_state_if_dirty();
        }
        schedule.record_scan(new_events > 0 || dirty_before_dispatch, now);
        std::thread::sleep(std::time::Duration::from_secs_f64(
            schedule.next_interval_secs(now),
        ));
    }
}

/// `session_exporter.py`'s command line.
pub fn main(args: &[String]) -> i32 {
    use crate::cli::{ArgParser, Kind};
    let parser = ArgParser::new(
        "session-exporter",
        "Antigravity & Claude Code Session & Transcript Telemetry Exporter",
    )
    .opt(
        "--endpoint",
        Kind::Str,
        Some(J::str(get_target_endpoint())),
        "OTLP Collector endpoint",
    )
    .opt("--host", Kind::Str, None, "Hostname override")
    .opt(
        "--interval",
        Kind::Float,
        Some(J::Float(2.0)),
        "Polling interval in seconds",
    )
    .opt("--once", Kind::Flag, None, "Run a single scan and exit")
    .opt(
        "--backfill",
        Kind::Flag,
        None,
        "Backfill all historical conversation transcripts",
    );
    let ns = match parser.parse(args) {
        Ok(ns) => ns,
        Err(code) => return code,
    };
    let endpoint = ns
        .str("--endpoint")
        .unwrap_or_else(|| DEFAULT_ENDPOINT.to_string());
    let host = ns.str("--host");
    let mut scanner = TranscriptScanner::new(None, None, None, &endpoint, host.as_deref());
    if ns.flag("--backfill") {
        let count = scanner.scan_once(true);
        println!(
            "Backfill complete: processed {} events across active conversations.",
            count
        );
    } else if ns.flag("--once") {
        let count = scanner.scan_once(false);
        println!("Single scan complete: processed {} new events.", count);
    } else {
        run_daemon(
            ns.float("--interval").unwrap_or(2.0),
            &endpoint,
            host.as_deref(),
        );
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_selection_parsing() {
        let t = "<USER_SETTINGS_CHANGE>The user changed setting `Model Selection` from Gemini 3.7 Flash to Gemini 3.8 Pro (High). Done";
        assert_eq!(parse_model_selection(t).as_deref(), Some("gemini-3.8-pro"));
        let t = "setting 'Model Selection' from a to Claude Opus 5.";
        assert_eq!(parse_model_selection(t).as_deref(), Some("claude-opus-5"));
        // The dot inside "3.8" is not followed by whitespace, so the lazy group
        // runs on to the sentence's full stop.
        let t = "setting `Model Selection` from x to Gemini 3.8 Flash.\n";
        assert_eq!(
            parse_model_selection(t).as_deref(),
            Some("gemini-3.8-flash")
        );
        assert_eq!(parse_model_selection("no change here"), None);
        assert_eq!(
            parse_model_selection("setting `Model Selection` from a to (x)."),
            None
        );
    }

    #[test]
    fn conversation_ids_found() {
        let id = "0123abcd-0123-4567-89ab-0123456789ab";
        let text = format!(
            "{{\\\"conversationId\\\": \\\"{}\\\"}} conversationId: nope conversationId:{}",
            id, id
        );
        assert_eq!(
            find_conversation_ids(&text),
            vec![id.to_string(), id.to_string()]
        );
    }

    #[test]
    fn universal_newlines_and_ignore_errors() {
        let lines = universal_lines(b"a\r\nb\rc\n\xffd");
        assert_eq!(lines, vec!["a\n", "b\n", "c\n", "d"]);
    }

    #[test]
    fn service_labels() {
        assert_eq!(
            service_for_transcript("/h/.gemini/antigravity-cli/brain/x"),
            "agy"
        );
        assert_eq!(
            service_for_transcript("/h/.gemini/antigravity-ide/brain/x"),
            "antigravity-ide"
        );
        assert_eq!(
            service_for_transcript("/h/.gemini/antigravity/brain/x"),
            "antigravity"
        );
    }

    fn tmpdir(tag: &str) -> String {
        let d = std::env::temp_dir().join(format!(
            "agt-{}-{}-{}",
            tag,
            std::process::id(),
            sys::token_hex(4)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().into_owned()
    }

    #[test]
    fn incremental_antigravity_scan_tracks_offsets_and_counts() {
        let root = tmpdir("ag");
        let brain = format!("{}/brain", root);
        let logs = format!("{}/convo-1/.system_generated/logs", brain);
        std::fs::create_dir_all(&logs).unwrap();
        let path = format!("{}/transcript.jsonl", logs);
        std::fs::write(
            &path,
            "{\"type\": \"USER_INPUT\", \"content\": \"Hello\"}\n{\"type\": \"PLANNER_RESPONSE\", \"tool_calls\": [{\"name\": \"run_command\"}, {\"name\": \"view_file\"}]}\n",
        )
        .unwrap();
        let state = format!("{}/state.json", root);
        let mut s = TranscriptScanner::new(
            Some(vec![brain.clone()]),
            Some(&format!("{}/claude", root)),
            Some(&state),
            "http://127.0.0.1:9",
            Some("h"),
        );
        assert_eq!(s.scan_antigravity(false), 1);
        let st = s.sessions.get(&path).unwrap().clone();
        assert_eq!(st.get("turns"), Some(&J::int(1)));
        assert_eq!(
            st.get("tools").unwrap().get("run_command"),
            Some(&J::int(1))
        );
        assert_eq!(
            st.get("tokens").unwrap().get("cached"),
            Some(&J::int(32000))
        );
        let offset = st.get("offset").cloned().unwrap();
        assert!(offset.as_i128().is_some_and(|n| n > 0));

        // Nothing new: no events, offset unchanged.
        assert_eq!(s.scan_antigravity(false), 0);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| {
                use std::io::Write;
                f.write_all(b"{\"type\": \"PLANNER_RESPONSE\", \"tool_calls\": [{\"name\": \"invoke_subagent\"}]}\n")
            })
            .unwrap();
        assert_eq!(s.scan_antigravity(false), 1);
        assert_eq!(
            s.sessions.get(&path).unwrap().get("subagents"),
            Some(&J::int(1))
        );

        s.save_state();
        let reloaded = TranscriptScanner::new(
            Some(vec![brain]),
            None,
            Some(&state),
            "http://127.0.0.1:9",
            Some("h"),
        );
        assert_eq!(reloaded.sessions, s.sessions);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_int_state_is_migrated() {
        let root = tmpdir("legacy");
        let state = format!("{}/state.json", root);
        std::fs::write(&state, r#"{"/a": 12, "/b": {"offset": 3}, "/c": "junk"}"#).unwrap();
        let s = TranscriptScanner::new(
            Some(vec![]),
            Some("/nonexistent"),
            Some(&state),
            "http://x",
            Some("h"),
        );
        assert_eq!(
            dumps(&s.sessions, None, true),
            r#"{"/a": {"offset": 12}, "/b": {"offset": 3}}"#
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cumulative_payload_always_reports_both_default_services() {
        let root = tmpdir("cum");
        let mut s = TranscriptScanner::new(
            Some(vec![]),
            Some("/nonexistent"),
            Some(&format!("{}/s.json", root)),
            "http://x",
            Some("h"),
        );
        let payloads = s.build_cumulative_payloads();
        let services: Vec<&str> = payloads.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(services, vec!["antigravity", "claude-code"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn export_backoff_doubles_caps_suppresses_and_recovers() {
        let mut b = ExportBackoff::new(10.0, 300.0);
        assert_eq!(b.current_interval_secs(), 10.0);
        assert!(b.record_success().is_none());

        // First failure logs immediately and backs off to 20s.
        let first = b.record_failure("https://otel.test", "timed out", 100.0);
        assert!(first.as_deref().unwrap().contains("timed out"));
        assert!(first.as_deref().unwrap().contains("next retry in 20s"));
        assert_eq!(b.current_interval_secs(), 20.0);

        // Identical error inside 300s is suppressed, interval doubles to 40s.
        assert!(b
            .record_failure("https://otel.test", "timed out", 120.0)
            .is_none());
        assert_eq!(b.current_interval_secs(), 40.0);

        // After 300s, logs again with suppression count.
        let again = b.record_failure("https://otel.test", "timed out", 401.0);
        assert!(again
            .as_deref()
            .unwrap()
            .contains("1 identical errors suppressed"));
        assert_eq!(b.current_interval_secs(), 80.0);

        // Caps at max_secs (300s).
        for i in 0..8 {
            b.record_failure("https://otel.test", "timed out", 410.0 + i as f64);
        }
        assert_eq!(b.current_interval_secs(), 300.0);

        // Recovery emits a message and resets interval.
        let rec = b.record_success().unwrap();
        assert!(rec.contains("Export recovered"));
        assert_eq!(b.current_interval_secs(), 10.0);
        assert!(b.record_success().is_none());
    }

    #[test]
    fn snapshot_aggregates_services_and_tokens() {
        let root = tmpdir("snap");
        let brain = format!("{}/antigravity-cli/brain", root);
        let logs = format!("{}/convo-1/.system_generated/logs", brain);
        std::fs::create_dir_all(&logs).unwrap();
        let path = format!("{}/transcript.jsonl", logs);
        std::fs::write(
            &path,
            "{\"type\": \"PLANNER_RESPONSE\", \"tool_calls\": [{\"name\": \"run_command\"}, {\"name\": \"invoke_subagent\"}]}\n",
        )
        .unwrap();
        let state = format!("{}/state.json", root);
        let mut s = TranscriptScanner::new(
            Some(vec![brain]),
            Some(&format!("{}/claude", root)),
            Some(&state),
            "http://127.0.0.1:9",
            Some("h"),
        );
        s.scan_antigravity(true);
        let snap = s.snapshot();
        assert_eq!(snap.host, "h");
        assert_eq!(snap.total_sessions, 1);
        assert_eq!(snap.active_sessions, 1);
        assert_eq!(snap.total_turns, 1);
        assert_eq!(snap.total_tool_calls, 2);
        assert_eq!(snap.total_subagents, 1);
        assert_eq!(snap.total_tokens, 4500 + 350 + 32000);
        assert_eq!(snap.services.len(), 1);
        assert_eq!(snap.services[0].service, "agy");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn batched_cumulative_payload_and_single_http_post() {
        let root = tmpdir("batch");
        let brain_ag = format!("{}/antigravity/brain", root);
        let brain_agy = format!("{}/antigravity-cli/brain", root);
        let brain_ide = format!("{}/antigravity-ide/brain", root);
        let claude = format!("{}/claude", root);
        for (b, name) in [(&brain_ag, "c1"), (&brain_agy, "c2"), (&brain_ide, "c3")] {
            let logs = format!("{}/{}/.system_generated/logs", b, name);
            std::fs::create_dir_all(&logs).unwrap();
            std::fs::write(
                format!("{}/transcript.jsonl", logs),
                "{\"type\": \"PLANNER_RESPONSE\", \"tool_calls\": [{\"name\": \"run_command\"}]}\n",
            )
            .unwrap();
        }
        let cc_proj = format!("{}/proj-a", claude);
        std::fs::create_dir_all(&cc_proj).unwrap();
        std::fs::write(
            format!("{}/s1.jsonl", cc_proj),
            "{\"type\": \"assistant\", \"message\": {\"role\": \"assistant\", \"model\": \"claude-opus-5\", \"content\": []}}\n",
        )
        .unwrap();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = s.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..pos]);
                    let cl: usize = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.trim()
                                .eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if buf.len() >= pos + 4 + cl {
                        break;
                    }
                }
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .unwrap();
            let _ = tx.send(buf);
        });

        let state = format!("{}/state.json", root);
        let mut s = TranscriptScanner::new(
            Some(vec![brain_ag, brain_agy, brain_ide]),
            Some(&claude),
            Some(&state),
            &format!("http://127.0.0.1:{}", port),
            Some("h"),
        );
        s.scan_antigravity(true);
        s.scan_claude(true);

        let batched = s.build_cumulative_payload();
        let rms = batched.get("resourceMetrics").unwrap().as_arr().unwrap();
        assert_eq!(rms.len(), 4);
        let services: Vec<&str> = rms
            .iter()
            .map(|rm| {
                let attrs = rm
                    .get("resource")
                    .unwrap()
                    .get("attributes")
                    .unwrap()
                    .as_arr()
                    .unwrap();
                attrs
                    .iter()
                    .find(|a| a.get("key").and_then(J::as_str) == Some("service.name"))
                    .unwrap()
                    .get("value")
                    .unwrap()
                    .get("stringValue")
                    .unwrap()
                    .as_str()
                    .unwrap()
            })
            .collect();
        assert_eq!(
            services,
            vec!["agy", "antigravity", "antigravity-ide", "claude-code"]
        );

        let res = s.dispatch_cumulative_state_checked();
        assert_eq!(res.sent, 1);
        assert_eq!(res.failed, 0);
        assert!(res.last_error.is_none());

        server.join().unwrap();
        let raw_req = rx.recv().unwrap();
        let head_end = raw_req.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let headers = String::from_utf8_lossy(&raw_req[..head_end]).to_ascii_lowercase();
        let body = if headers.contains("content-encoding: gzip") {
            sys::run(&["gzip", "-dc"], Some(&raw_req[head_end..]), Some(2.0))
                .ok()
                .expect("gzip -dc")
                .stdout
        } else {
            raw_req[head_end..].to_vec()
        };
        let parsed = J::parse(&String::from_utf8(body).unwrap()).unwrap();
        assert_eq!(
            parsed
                .get("resourceMetrics")
                .unwrap()
                .as_arr()
                .unwrap()
                .len(),
            4
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn save_state_if_dirty_skips_unchanged_and_identical_backfill() {
        let root = tmpdir("dirty");
        let brain = format!("{}/brain", root);
        let logs = format!("{}/convo-1/.system_generated/logs", brain);
        std::fs::create_dir_all(&logs).unwrap();
        let path = format!("{}/transcript.jsonl", logs);
        std::fs::write(
            &path,
            "{\"type\": \"PLANNER_RESPONSE\", \"tool_calls\": []}\n",
        )
        .unwrap();
        let state = format!("{}/state.json", root);

        let mut s = TranscriptScanner::new(
            Some(vec![brain.clone()]),
            Some(&format!("{}/claude", root)),
            Some(&state),
            "http://127.0.0.1:9",
            Some("h"),
        );
        assert_eq!(s.scan_antigravity(true), 1);
        assert!(s.is_state_dirty());
        assert!(s.save_state_if_dirty());
        assert!(!s.is_state_dirty());

        // Subsequent idle scan and cumulative payload build do not dirty state.
        assert_eq!(s.scan_antigravity(false), 0);
        assert!(!s.is_state_dirty());
        let _ = s.build_cumulative_payload();
        assert!(!s.is_state_dirty());
        assert!(!s.save_state_if_dirty());

        // Removing the state file lets us prove no disk write occurred on reload + identical backfill.
        let saved_bytes = std::fs::read(&state).unwrap();
        let mut reloaded = TranscriptScanner::new(
            Some(vec![brain.clone()]),
            Some(&format!("{}/claude", root)),
            Some(&state),
            "http://127.0.0.1:9",
            Some("h"),
        );
        assert!(!reloaded.is_state_dirty());
        assert_eq!(reloaded.scan_antigravity(true), 1);
        assert!(reloaded.is_state_dirty());
        // Remove file on disk: if save_state_if_dirty wrote, the file would reappear.
        std::fs::remove_file(&state).unwrap();
        assert!(!reloaded.save_state_if_dirty());
        assert!(!std::path::Path::new(&state).exists());
        std::fs::write(&state, saved_bytes).unwrap();

        // Appending a USER_INPUT line with 0 events still updates offset & persists.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| {
                use std::io::Write;
                f.write_all(b"{\"type\": \"USER_INPUT\", \"content\": \"Hi\"}\n")
            })
            .unwrap();
        assert_eq!(reloaded.scan_antigravity(false), 0);
        assert!(reloaded.is_state_dirty());
        assert!(reloaded.save_state_if_dirty());
        assert!(!reloaded.is_state_dirty());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn adaptive_scan_schedule_transitions_active_to_idle() {
        let mut sched = AdaptiveScanSchedule::new(2.0, 20.0, 30.0);
        assert_eq!(sched.next_interval_secs(100.0), 20.0);
        sched.note_activity(100.0);
        assert_eq!(sched.next_interval_secs(100.0), 2.0);
        assert_eq!(sched.next_interval_secs(129.9), 2.0);
        assert_eq!(sched.next_interval_secs(130.0), 20.0);

        sched.record_scan(false, 131.0);
        assert_eq!(sched.next_interval_secs(131.0), 20.0);
        sched.record_scan(true, 135.0);
        assert_eq!(sched.next_interval_secs(136.0), 2.0);
    }

    #[test]
    fn claude_glob_follows_symlinked_project_dir() {
        let root = tmpdir("cc-sym");
        let real_proj = format!("{}/real_proj", root);
        let claude = format!("{}/claude", root);
        std::fs::create_dir_all(&real_proj).unwrap();
        std::fs::create_dir_all(&claude).unwrap();
        let tpath = format!("{}/sess.jsonl", real_proj);
        std::fs::write(&tpath, "{}\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real_proj, format!("{}/linked_proj", claude)).unwrap();

        let found = glob_claude_transcripts(&claude);
        assert_eq!(found, vec![format!("{}/linked_proj/sess.jsonl", claude)]);
        let with_meta = claude_transcripts_with_meta(&claude);
        assert_eq!(with_meta.len(), 1);
        assert_eq!(with_meta[0].0, found[0]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cap_telemetry_logs_handles_missing_and_non_append_stdio() {
        let root = tmpdir("logcap");
        std::fs::write(format!("{}/session_exporter.log", root), vec![b'a'; 32]).unwrap();
        std::fs::write(format!("{}/session_exporter.err", root), vec![b'b'; 32]).unwrap();
        // Safe no-op when stdio descriptors do not point at the temp files.
        cap_telemetry_logs_in_dir(&root, 8);
        assert_eq!(
            std::fs::metadata(format!("{}/session_exporter.log", root))
                .unwrap()
                .len(),
            32
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
