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

//! Gemini Live Duplex (`gemini-duplex:<model>`, default `gemini-live-duplex-1`):
//! full-duplex audio and 1 FPS video over Google's Live Interactions API
//! WebSocket (`/v1beta/interactions/live`).
//!
//! Unlike turn-based `BidiGenerateContent`, `gemini-live-duplex-1` reads an
//! unbroken 16 kHz PCM stream while speaking 24 kHz audio on the same timeline
//! and never emits `output.interrupted`. This backend:
//!
//! - opens `wss://<host>/<version>/interactions/live` with `x-goog-api-key`,
//! - starts the session with `interaction.create` (`"store": false`),
//! - runs a 100 ms zero-PCM keepalive loop so inference never stalls or hits
//!   the 60 s `session_idle_timeout` during pauses or tool calls,
//! - streams 1 FPS JPEG frames via `input.video.append`,
//! - routes async `function_call` / `function_result` payloads,
//! - tracks overlapping `output.transcript.*` streams by `transcript_id`,
//! - reconnects to the active `interaction_id` on `interaction.requires_reconnection`,
//! - sends `interaction.complete` on clean teardown.

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use super::speech::resample_pcm16;
use super::ws::{self, Sink, Stream};
use super::{Backend, BoxFuture, LiveEvent, LiveFrame, ToolSpec, Usage, b64decode};

pub const DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const DEFAULT_MODEL: &str = "gemini-live-duplex-1";
pub const DEFAULT_VOICE: &str = "Fola";
pub const DEFAULT_LANGUAGE: &str = "en-US";
pub const DEFAULT_THINKING_LEVEL: &str = "medium";
/// Native input audio rate: 16 kHz, 16-bit signed little-endian mono PCM.
pub const AUDIO_RATE: u32 = 16_000;
/// At most one JPEG frame per second; faster frames are dropped silently by the server.
const MAX_VIDEO_FPS: f64 = 1.0;
/// How long initial setup / reconnect handshakes may wait.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(60);
/// Default keepalive cadence: 100 ms of silence = 3,200 zero bytes at 16 kHz PCM16.
const DEFAULT_KEEPALIVE_INTERVAL: Duration = Duration::from_millis(100);
const SILENCE_PCM_BYTES: usize = 3_200;

/// Builds the Live Interactions WebSocket URL from a Gemini REST (or WS) base URL.
pub fn build_ws_url(base_url: &str) -> String {
    let base = if base_url.trim().is_empty() {
        DEFAULT_BASE_URL
    } else {
        base_url.trim()
    };
    let parts = crate::point::urlsplit(base).ok();
    let (scheme, netloc, path) = parts
        .map(|p| (p.scheme, p.netloc, p.path))
        .unwrap_or_default();
    if (scheme == "ws" || scheme == "wss") && path.contains("/interactions/live") {
        return base.to_string();
    }
    let ws_scheme = if scheme == "http" || scheme == "ws" {
        "ws"
    } else {
        "wss"
    };
    let host = if netloc.is_empty() {
        "generativelanguage.googleapis.com".to_string()
    } else {
        netloc
    };
    let version = path
        .split('/')
        .find(|s| !s.is_empty())
        .filter(|s| s.starts_with('v'))
        .unwrap_or("v1beta");
    format!("{ws_scheme}://{host}/{version}/interactions/live")
}

/// Validates a `thinking_level` for `gemini-live-duplex-1`.
/// `"minimal"` is rejected by the API with `INVALID_ARGUMENT`, so only
/// `"low"`, `"medium"`, and `"high"` are accepted; anything else defaults to `"medium"`.
pub fn normalize_thinking_level(raw: Option<&str>) -> &'static str {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("low") => "low",
        Some("high") => "high",
        _ => DEFAULT_THINKING_LEVEL,
    }
}

/// Builds the initial `interaction.create` WebSocket event.
pub fn create_message(
    model: &str,
    system: &str,
    tools: &[ToolSpec],
    voice: &str,
    language: &str,
    thinking_level: &str,
) -> Value {
    let clean_voice = if voice.trim().is_empty() {
        DEFAULT_VOICE
    } else {
        voice.trim()
    };
    let clean_lang = if language.trim().is_empty() {
        DEFAULT_LANGUAGE
    } else {
        language.trim()
    };
    let level = normalize_thinking_level(Some(thinking_level));
    let mut msg = json!({
        "event_type": "interaction.create",
        "model": model,
        "store": false,
        "generation_config": {
            "thinking_level": level,
            "speech_config": [{
                "voice": clean_voice,
                "language": clean_lang,
            }],
            "audio_config": {
                "input_stream": format!("audio/pcm;rate={AUDIO_RATE}"),
            },
        },
    });
    if !system.is_empty() {
        msg["system_instruction"] = json!(system);
    }
    if !tools.is_empty() {
        let decls: Vec<Value> = tools
            .iter()
            .map(|t| {
                let mut d = json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                });
                if !t.parameters.is_null() {
                    d["parameters"] = t.parameters.clone();
                }
                d
            })
            .collect();
        msg["tools"] = json!(decls);
    }
    msg
}

/// Builds an `interaction.connect` WebSocket event to reattach to an active interaction.
pub fn connect_message(interaction_id: &str) -> Value {
    json!({
        "event_type": "interaction.connect",
        "id": interaction_id,
    })
}

/// Builds a `function_result` WebSocket event for one completed tool call.
pub fn tool_result_message(call_id: &str, name: &str, result: &Value) -> Value {
    let is_error = result.get("ok").and_then(Value::as_bool) == Some(false)
        || result
            .get("error")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""));
    json!({
        "event_type": "function_result",
        "call_id": call_id,
        "name": name,
        "is_error": is_error,
        "result": result,
    })
}

fn count(v: Option<&Value>) -> u64 {
    v.and_then(Value::as_u64).unwrap_or(0)
}

/// Parses Live Interactions API usage objects into Pilot's modality-based [`Usage`].
pub fn usage_from(meta: &Map<String, Value>) -> Usage {
    let mut u = Usage::default();
    let mut read_input = false;
    for key in [
        "input_tokens_by_modality",
        "prompt_tokens_details",
        "promptTokensDetails",
    ] {
        if let Some(rows) = meta
            .get(key)
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        {
            read_input = true;
            for row in rows {
                let n = count(row.get("tokens").or_else(|| row.get("tokenCount")));
                match row
                    .get("modality")
                    .and_then(Value::as_str)
                    .map(|m| m.to_ascii_uppercase())
                    .as_deref()
                {
                    Some("AUDIO") => u.in_audio += n,
                    Some("IMAGE" | "VIDEO") => u.in_image += n,
                    _ => u.in_text += n,
                }
            }
            break;
        }
    }
    if !read_input {
        u.in_text += count(
            meta.get("total_input_tokens")
                .or_else(|| meta.get("input_tokens"))
                .or_else(|| meta.get("promptTokenCount")),
        );
    }

    let mut read_output = false;
    for key in [
        "output_tokens_by_modality",
        "response_tokens_details",
        "responseTokensDetails",
    ] {
        if let Some(rows) = meta
            .get(key)
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        {
            read_output = true;
            for row in rows {
                let n = count(row.get("tokens").or_else(|| row.get("tokenCount")));
                if row
                    .get("modality")
                    .and_then(Value::as_str)
                    .is_some_and(|m| m.eq_ignore_ascii_case("AUDIO"))
                {
                    u.out_audio += n;
                } else {
                    u.out_text += n;
                }
            }
            break;
        }
    }
    if !read_output {
        u.out_text += count(
            meta.get("total_output_tokens")
                .or_else(|| meta.get("output_tokens"))
                .or_else(|| meta.get("responseTokenCount")),
        );
    }
    u.out_text += count(
        meta.get("total_thought_tokens")
            .or_else(|| meta.get("thought_tokens"))
            .or_else(|| meta.get("thoughtsTokenCount")),
    );
    u
}

fn usage_delta(prev: &mut Usage, cumulative: Usage) -> Option<Usage> {
    let delta = Usage {
        in_text: cumulative.in_text.saturating_sub(prev.in_text),
        in_audio: cumulative.in_audio.saturating_sub(prev.in_audio),
        in_image: cumulative.in_image.saturating_sub(prev.in_image),
        out_text: cumulative.out_text.saturating_sub(prev.out_text),
        out_audio: cumulative.out_audio.saturating_sub(prev.out_audio),
    };
    prev.in_text = prev.in_text.max(cumulative.in_text);
    prev.in_audio = prev.in_audio.max(cumulative.in_audio);
    prev.in_image = prev.in_image.max(cumulative.in_image);
    prev.out_text = prev.out_text.max(cumulative.out_text);
    prev.out_audio = prev.out_audio.max(cumulative.out_audio);
    (delta.total() > 0).then_some(delta)
}

fn extract_interaction_id(msg: &Map<String, Value>) -> Option<String> {
    msg.get("interaction_id")
        .and_then(Value::as_str)
        .or_else(|| {
            msg.get("interaction")
                .and_then(Value::as_object)
                .and_then(|i| i.get("id"))
                .and_then(Value::as_str)
        })
        .or_else(|| msg.get("id").and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn format_server_error(err: &Value) -> String {
    if let Some(obj) = err.as_object() {
        let code = obj
            .get("code")
            .or_else(|| obj.get("status"))
            .filter(|v| !v.is_null())
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            });
        let message = obj
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match (code, message) {
            (Some(c), Some(m)) => format!("{c}: {m}"),
            (Some(c), None) => c,
            (None, Some(m)) => m.to_string(),
            (None, None) => "error".to_string(),
        }
    } else if let Some(s) = err.as_str() {
        s.to_string()
    } else {
        "error".to_string()
    }
}

#[derive(Debug, Clone)]
struct TranscriptStream {
    source: String,
    text: String,
}

#[derive(Debug, Default)]
struct State {
    interaction_id: Option<String>,
    needs_reconnect: bool,
    reconnecting: bool,
    reconnects: u64,
    last_frame_at: Option<Instant>,
    last_audio_at: Option<Instant>,
    last_send_at: Option<Instant>,
    closed: bool,
    ended: bool,
    system: String,
    tools: Vec<ToolSpec>,
    transcripts: HashMap<String, TranscriptStream>,
    last_cumulative_usage: Usage,
    queued: VecDeque<LiveEvent>,
}

impl State {
    /// Translates one Live Interactions server event into Pilot [`LiveEvent`]s,
    /// updating concurrent transcript, usage, and reconnection state.
    fn ingest(&mut self, msg: &Map<String, Value>, scrub: impl Fn(&str) -> String) {
        let Some(event_type) = msg.get("event_type").and_then(Value::as_str) else {
            return;
        };
        match event_type {
            "interaction.created" => {
                if let Some(id) = extract_interaction_id(msg) {
                    self.interaction_id = Some(id);
                }
            }
            "interaction.connected" => {}
            "output.audio.append" => {
                if let Some(data) = msg.get("data").and_then(Value::as_str)
                    && !data.is_empty()
                {
                    let pcm = b64decode(data);
                    if !pcm.is_empty() {
                        self.queued.push_back(LiveEvent::AudioOut(pcm));
                    }
                }
            }
            "output.transcript.start" => {
                let id = msg
                    .get("transcript_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let source = msg
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or("model")
                    .to_ascii_lowercase();
                if !id.is_empty() {
                    self.transcripts.insert(
                        id,
                        TranscriptStream {
                            source: source.clone(),
                            text: String::new(),
                        },
                    );
                }
                if source == "user" {
                    self.queued.push_back(LiveEvent::Activity(true));
                }
            }
            "output.transcript.delta" => {
                if msg.get("transcription_type").and_then(Value::as_str) == Some("interim") {
                    return;
                }
                let Some(text) = msg
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                else {
                    return;
                };
                let id = msg
                    .get("transcript_id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let source = if let Some(stream) = self.transcripts.get_mut(id) {
                    stream.text.push_str(text);
                    stream.source.clone()
                } else {
                    let src = msg
                        .get("source")
                        .and_then(Value::as_str)
                        .unwrap_or("model")
                        .to_ascii_lowercase();
                    if !id.is_empty() {
                        self.transcripts.insert(
                            id.to_string(),
                            TranscriptStream {
                                source: src.clone(),
                                text: text.to_string(),
                            },
                        );
                    }
                    src
                };
                if source == "user" {
                    self.queued.push_back(LiveEvent::TranscriptIn {
                        text: text.to_string(),
                        is_final: false,
                        last: None,
                    });
                } else {
                    self.queued
                        .push_back(LiveEvent::TranscriptOut(text.to_string()));
                }
            }
            "output.transcript.stop" => {
                let id = msg
                    .get("transcript_id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let entry = self.transcripts.remove(id);
                let source = entry
                    .as_ref()
                    .map(|e| e.source.as_str())
                    .or_else(|| msg.get("source").and_then(Value::as_str))
                    .unwrap_or("model");
                if source.eq_ignore_ascii_case("user") {
                    if let Some(stream) = entry
                        && !stream.text.trim().is_empty()
                    {
                        self.queued.push_back(LiveEvent::TranscriptIn {
                            text: stream.text,
                            is_final: true,
                            last: None,
                        });
                    }
                    self.queued.push_back(LiveEvent::Activity(false));
                } else {
                    self.queued.push_back(LiveEvent::TurnComplete);
                }
            }
            "function_call" => {
                let call_id = match msg.get("call_id").or_else(|| msg.get("id")) {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Null) | None => String::new(),
                    Some(other) => other.to_string(),
                };
                let name = msg
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let args = match msg.get("arguments").or_else(|| msg.get("args")) {
                    Some(Value::Object(m)) => Value::Object(m.clone()),
                    Some(Value::String(raw)) => serde_json::from_str::<Value>(raw)
                        .ok()
                        .filter(Value::is_object)
                        .unwrap_or_else(|| json!({})),
                    _ => json!({}),
                };
                self.queued.push_back(LiveEvent::ToolCall {
                    call_id,
                    name,
                    args,
                });
            }
            "interaction.status_update" => {
                if let Some(Value::Object(usage)) = msg.get("usage")
                    && let Some(delta) =
                        usage_delta(&mut self.last_cumulative_usage, usage_from(usage))
                {
                    self.queued.push_back(LiveEvent::Usage(delta));
                }
                match msg.get("status").and_then(Value::as_str) {
                    Some("idle") => self.queued.push_back(LiveEvent::TurnComplete),
                    Some("failed") => {
                        let why = msg
                            .get("error")
                            .map(format_server_error)
                            .unwrap_or_else(|| "interaction failed".to_string());
                        self.queued.push_back(LiveEvent::Error(scrub(&why)));
                    }
                    _ => {}
                }
            }
            "usage_update" => {
                if let Some(Value::Object(usage)) =
                    msg.get("usage").or_else(|| msg.get("usage_metadata"))
                {
                    let u = usage_from(usage);
                    if u.total() > 0 {
                        self.queued.push_back(LiveEvent::Usage(u));
                    }
                }
            }
            "interaction.requires_reconnection" => {
                self.needs_reconnect = true;
            }
            "interaction.completed" | "interaction.cancelled" => {
                if let Some(Value::Object(usage)) = msg.get("usage")
                    && let Some(delta) =
                        usage_delta(&mut self.last_cumulative_usage, usage_from(usage))
                {
                    self.queued.push_back(LiveEvent::Usage(delta));
                }
                self.ended = true;
                self.queued.push_back(LiveEvent::Closed);
            }
            "error" => {
                let why = msg
                    .get("error")
                    .map(format_server_error)
                    .unwrap_or_else(|| "error".to_string());
                self.queued.push_back(LiveEvent::Error(scrub(&why)));
            }
            // Informational `step.*`, `output.audio.start/stop`, and unknown events are ignored.
            _ => {}
        }
    }
}

fn decode(raw: Message) -> Result<Option<Map<String, Value>>, String> {
    let text = match raw {
        Message::Text(t) => t,
        Message::Binary(b) => {
            String::from_utf8(b).map_err(|_| "Gemini Live Duplex sent a non-UTF-8 message")?
        }
        _ => return Ok(None),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(m)) => Ok(Some(m)),
        _ => Err("Gemini Live Duplex sent a non-object WebSocket payload".into()),
    }
}

pub struct GeminiDuplexBackend {
    model: String,
    key: String,
    base_url: String,
    voice: String,
    language: String,
    thinking_level: &'static str,
    keepalive_interval: Duration,
    sink: Arc<tokio::sync::Mutex<Option<Sink>>>,
    stream: tokio::sync::Mutex<Option<Stream>>,
    state: Arc<Mutex<State>>,
    keepalive: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for GeminiDuplexBackend {
    fn drop(&mut self) {
        self.state.lock().unwrap().closed = true;
        if let Some(handle) = self.keepalive.lock().unwrap().take() {
            handle.abort();
        }
    }
}

impl GeminiDuplexBackend {
    pub fn new(
        model: &str,
        key: Option<String>,
        base_url: &str,
        voice: Option<&str>,
        thinking_level: Option<&str>,
    ) -> Result<GeminiDuplexBackend, String> {
        let key = key.ok_or("no Gemini API key (set GEMINI_API_KEY)")?;
        let clean_model = model.trim().strip_prefix("models/").unwrap_or(model.trim());
        let model = if clean_model.is_empty() {
            DEFAULT_MODEL.to_string()
        } else {
            clean_model.to_string()
        };
        let voice = voice
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(DEFAULT_VOICE)
            .to_string();
        Ok(GeminiDuplexBackend {
            model,
            key,
            base_url: base_url.trim_end_matches('/').to_string(),
            voice,
            language: DEFAULT_LANGUAGE.to_string(),
            thinking_level: normalize_thinking_level(thinking_level),
            keepalive_interval: DEFAULT_KEEPALIVE_INTERVAL,
            sink: Arc::new(tokio::sync::Mutex::new(None)),
            stream: tokio::sync::Mutex::new(None),
            state: Arc::new(Mutex::new(State::default())),
            keepalive: Mutex::new(None),
        })
    }

    #[cfg(test)]
    fn with_keepalive_interval(mut self, interval: Duration) -> Self {
        self.keepalive_interval = interval;
        self
    }

    fn scrub(&self, text: &str) -> String {
        crate::providers::redact::redact(text, std::slice::from_ref(&self.key))
    }

    fn closed_error(
        &self,
        frame: Option<tokio_tungstenite::tungstenite::protocol::CloseFrame>,
    ) -> String {
        match frame {
            Some(f) if !f.reason.trim().is_empty() => format!(
                "Gemini Live Duplex WebSocket closed (code={}, reason={})",
                u16::from(f.code),
                self.scrub(f.reason.trim())
            ),
            Some(f) => format!(
                "Gemini Live Duplex WebSocket closed (code={})",
                u16::from(f.code)
            ),
            None => "Gemini Live Duplex WebSocket closed (code=1006)".into(),
        }
    }

    /// Opens the WebSocket, sends either `interaction.create` (initial) or
    /// `interaction.connect` (reconnect to existing `interaction_id`), and waits
    /// for `interaction.created` or `interaction.connected`.
    async fn open(&self, existing_id: Option<&str>) -> Result<(), String> {
        let url = build_ws_url(&self.base_url);
        let (mut sink, mut stream) = ws::open(&url, &[("x-goog-api-key", &self.key)])
            .await
            .map_err(|e| self.scrub(&e))?;
        let first = match existing_id {
            Some(id) => connect_message(id),
            None => {
                let s = self.state.lock().unwrap();
                create_message(
                    &self.model,
                    &s.system,
                    &s.tools,
                    &self.voice,
                    &self.language,
                    self.thinking_level,
                )
            }
        };
        sink.send(Message::Text(first.to_string()))
            .await
            .map_err(|e| {
                format!(
                    "Gemini Live Duplex setup could not be sent: {}",
                    self.scrub(&e.to_string())
                )
            })?;
        let deadline = tokio::time::Instant::now() + HANDSHAKE_TIMEOUT;
        loop {
            let raw = match tokio::time::timeout_at(deadline, stream.next()).await {
                Err(_) => return Err("Gemini Live Duplex setup timed out".into()),
                Ok(None) => return Err(self.closed_error(None)),
                Ok(Some(Err(e))) => {
                    return Err(format!(
                        "Gemini Live Duplex setup failed: {}",
                        self.scrub(&e.to_string())
                    ));
                }
                Ok(Some(Ok(Message::Close(f)))) => return Err(self.closed_error(f)),
                Ok(Some(Ok(m))) => m,
            };
            let Some(msg) = decode(raw)? else { continue };
            match msg.get("event_type").and_then(Value::as_str) {
                Some("interaction.created") => {
                    if let Some(id) = extract_interaction_id(&msg) {
                        self.state.lock().unwrap().interaction_id = Some(id);
                    }
                    break;
                }
                Some("interaction.connected") => break,
                Some("error") => {
                    let why = msg
                        .get("error")
                        .map(format_server_error)
                        .unwrap_or_else(|| "unknown".into());
                    return Err(format!(
                        "Gemini Live Duplex setup error: {}",
                        self.scrub(&why)
                    ));
                }
                _ => {
                    // Queue any early events delivered alongside handshake.
                    self.state.lock().unwrap().ingest(&msg, |t| self.scrub(t));
                }
            }
        }
        *self.sink.lock().await = Some(sink);
        *self.stream.lock().await = Some(stream);
        let now = Instant::now();
        {
            let mut s = self.state.lock().unwrap();
            s.closed = false;
            s.reconnecting = false;
            s.needs_reconnect = false;
            s.last_send_at = Some(now);
            // Leave `last_audio_at` unset on initial open so keepalive immediately
            // primes the continuous audio timeline if no mic chunk arrives yet.
        }
        Ok(())
    }

    fn start_keepalive(&self) {
        let mut guard = self.keepalive.lock().unwrap();
        if let Some(old) = guard.take() {
            old.abort();
        }
        let sink = Arc::clone(&self.sink);
        let state = Arc::clone(&self.state);
        let interval = self.keepalive_interval;
        let silence_b64 =
            base64::engine::general_purpose::STANDARD.encode([0u8; SILENCE_PCM_BYTES]);
        let silence_msg = json!({
            "event_type": "input.audio.append",
            "data": silence_b64,
        })
        .to_string();
        let handle = tokio::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                let should_send = {
                    let s = state.lock().unwrap();
                    if s.closed || s.ended {
                        break;
                    }
                    !s.reconnecting && s.last_audio_at.is_none_or(|t| t.elapsed() >= interval)
                };
                if !should_send {
                    continue;
                }
                let mut sink_guard = sink.lock().await;
                let Some(ws_sink) = sink_guard.as_mut() else {
                    continue;
                };
                if ws_sink
                    .send(Message::Text(silence_msg.clone()))
                    .await
                    .is_ok()
                {
                    let now = Instant::now();
                    let mut s = state.lock().unwrap();
                    s.last_audio_at = Some(now);
                    s.last_send_at = Some(now);
                }
            }
        });
        *guard = Some(handle);
    }

    async fn rotate(&self, send_disconnect: bool) -> bool {
        let existing_id = {
            let mut s = self.state.lock().unwrap();
            let Some(id) = s.interaction_id.clone() else {
                return false;
            };
            s.reconnecting = true;
            s.needs_reconnect = false;
            s.reconnects += 1;
            id
        };
        let old = self.sink.lock().await.take();
        if let Some(mut old) = old {
            if send_disconnect {
                let _ = old
                    .send(Message::Text(
                        json!({"event_type": "interaction.disconnect"}).to_string(),
                    ))
                    .await;
            }
            let _ = old.close().await;
        }
        *self.stream.lock().await = None;
        let ok = self.open(Some(&existing_id)).await.is_ok();
        if !ok {
            self.state.lock().unwrap().reconnecting = false;
        }
        ok
    }

    async fn send_json(&self, payload: Value, is_audio: bool) -> Result<(), String> {
        for _ in 0..50 {
            let closed = self.state.lock().unwrap().closed;
            if closed || self.sink.lock().await.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let mut sink = self.sink.lock().await;
        let Some(sink) = sink.as_mut() else {
            return Err("Gemini Live Duplex WebSocket is not connected".into());
        };
        sink.send(Message::Text(payload.to_string()))
            .await
            .map_err(|e| {
                format!(
                    "Gemini Live Duplex send failed: {}",
                    self.scrub(&e.to_string())
                )
            })?;
        let now = Instant::now();
        let mut s = self.state.lock().unwrap();
        s.last_send_at = Some(now);
        if is_audio {
            s.last_audio_at = Some(now);
        }
        Ok(())
    }

    async fn recv_message(&self) -> Result<Map<String, Value>, String> {
        loop {
            let should_rotate = {
                let s = self.state.lock().unwrap();
                s.needs_reconnect && s.interaction_id.is_some()
            };
            if should_rotate && !self.rotate(true).await {
                return Err("Gemini Live Duplex WebSocket reconnection failed".into());
            }
            let next = {
                let mut stream = self.stream.lock().await;
                let Some(stream) = stream.as_mut() else {
                    return Err("Gemini Live Duplex WebSocket is not connected".into());
                };
                stream.next().await
            };
            let raw = match next {
                Some(Ok(Message::Close(f))) => Err(f),
                Some(Ok(m)) => Ok(m),
                Some(Err(_)) | None => Err(None),
            };
            match raw {
                Ok(m) => {
                    let Some(msg) = decode(m)? else { continue };
                    return Ok(msg);
                }
                Err(frame) => {
                    let (closed, ended, has_id) = {
                        let s = self.state.lock().unwrap();
                        (s.closed, s.ended, s.interaction_id.is_some())
                    };
                    if !closed && !ended && has_id && self.rotate(false).await {
                        continue;
                    }
                    return Err(self.closed_error(frame));
                }
            }
        }
    }

    pub fn reconnects(&self) -> u64 {
        self.state.lock().unwrap().reconnects
    }

    pub fn interaction_id(&self) -> Option<String> {
        self.state.lock().unwrap().interaction_id.clone()
    }
}

impl Backend for GeminiDuplexBackend {
    fn name(&self) -> String {
        format!("gemini-duplex:{}", self.model)
    }

    fn model(&self) -> String {
        self.model.clone()
    }

    fn max_fps(&self) -> f64 {
        MAX_VIDEO_FPS
    }

    fn burst_fps(&self) -> f64 {
        MAX_VIDEO_FPS
    }

    fn audio_rate(&self) -> u32 {
        AUDIO_RATE
    }

    fn prefers_crops(&self) -> bool {
        false
    }

    fn full_duplex(&self) -> bool {
        true
    }

    fn idle_s(&self) -> f64 {
        self.state
            .lock()
            .unwrap()
            .last_send_at
            .map_or(0.0, |t| t.elapsed().as_secs_f64())
    }

    fn connect<'a>(
        &'a self,
        system: &'a str,
        tools: &'a [ToolSpec],
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            {
                let mut s = self.state.lock().unwrap();
                s.system = system.into();
                s.tools = tools.to_vec();
            }
            let opened = self.open(None).await;
            if opened.is_ok() {
                self.start_keepalive();
            } else {
                self.close().await;
            }
            opened
        })
    }

    fn send_audio<'a>(&'a self, pcm: &'a [u8], rate: u32) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let chunk = resample_pcm16(pcm, rate, AUDIO_RATE);
            if chunk.is_empty() {
                return Ok(());
            }
            let data = base64::engine::general_purpose::STANDARD.encode(&chunk);
            self.send_json(
                json!({
                    "event_type": "input.audio.append",
                    "data": data,
                }),
                true,
            )
            .await
        })
    }

    fn send_frame<'a>(
        &'a self,
        frame: &'a LiveFrame,
        _note: &'a str,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            {
                let mut s = self.state.lock().unwrap();
                let min = Duration::from_secs_f64(1.0 / MAX_VIDEO_FPS);
                if s.last_frame_at.is_some_and(|t| t.elapsed() < min) {
                    return Ok(false);
                }
                s.last_frame_at = Some(Instant::now());
            }
            self.send_json(
                json!({
                    "event_type": "input.video.append",
                    "mime_type": "image/jpeg",
                    "data": frame.b64(),
                }),
                false,
            )
            .await?;
            Ok(true)
        })
    }

    fn send_text<'a>(&'a self, _text: &'a str) -> BoxFuture<'a, Result<(), String>> {
        // `gemini-live-duplex-1` rejects mid-session discrete text turns (`input`).
        Box::pin(async { Ok(()) })
    }

    fn send_tool_result<'a>(
        &'a self,
        call_id: &'a str,
        name: &'a str,
        result: &'a Value,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.send_json(tool_result_message(call_id, name, result), false)
                .await
        })
    }

    fn next_event(&self) -> BoxFuture<'_, LiveEvent> {
        Box::pin(async move {
            loop {
                {
                    let mut s = self.state.lock().unwrap();
                    if let Some(ev) = s.queued.pop_front() {
                        return ev;
                    }
                    if s.ended {
                        return LiveEvent::Closed;
                    }
                }
                match self.recv_message().await {
                    Ok(msg) => {
                        self.state.lock().unwrap().ingest(&msg, |t| self.scrub(t));
                    }
                    Err(e) => {
                        let mut s = self.state.lock().unwrap();
                        s.ended = true;
                        if !s.closed {
                            s.queued.push_back(LiveEvent::Error(e));
                        }
                        s.queued.push_back(LiveEvent::Closed);
                    }
                }
            }
        })
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.state.lock().unwrap().closed = true;
            if let Some(handle) = self.keepalive.lock().unwrap().take() {
                handle.abort();
            }
            let sink = self.sink.lock().await.take();
            if let Some(mut sink) = sink {
                let _ = sink
                    .send(Message::Text(
                        json!({"event_type": "interaction.complete"}).to_string(),
                    ))
                    .await;
                let _ = sink.close().await;
            }
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn ws_url_derives_from_rest_or_preserves_direct_live_url() {
        assert_eq!(
            build_ws_url(DEFAULT_BASE_URL),
            "wss://generativelanguage.googleapis.com/v1beta/interactions/live"
        );
        assert_eq!(
            build_ws_url("http://127.0.0.1:9000/v1alpha"),
            "ws://127.0.0.1:9000/v1alpha/interactions/live"
        );
        assert_eq!(
            build_ws_url("http://127.0.0.1:9000"),
            "ws://127.0.0.1:9000/v1beta/interactions/live"
        );
        let direct = "wss://proxy.example/v1beta/interactions/live";
        assert_eq!(build_ws_url(direct), direct);
    }

    #[test]
    fn create_message_uses_interactions_schema_and_forbids_minimal_thinking() {
        let tools = vec![ToolSpec {
            name: "act",
            description: "Run one screen action.".into(),
            parameters: json!({"type": "object", "properties": {"lines": {"type": "array"}}}),
        }];
        let msg = create_message(
            DEFAULT_MODEL,
            "Be concise.",
            &tools,
            "Fola",
            "en-US",
            "minimal",
        );
        assert_eq!(msg["event_type"], "interaction.create");
        assert_eq!(msg["model"], "gemini-live-duplex-1");
        assert_eq!(msg["store"], false);
        assert_eq!(msg["system_instruction"], "Be concise.");
        assert_eq!(msg["generation_config"]["thinking_level"], "medium");
        assert_eq!(
            msg["generation_config"]["audio_config"]["input_stream"],
            "audio/pcm;rate=16000"
        );
        assert_eq!(
            msg["generation_config"]["speech_config"],
            json!([{"voice": "Fola", "language": "en-US"}])
        );
        assert_eq!(msg["tools"][0]["type"], "function");
        assert_eq!(msg["tools"][0]["name"], "act");

        let low = create_message(DEFAULT_MODEL, "", &[], "", "", "low");
        assert_eq!(low["generation_config"]["thinking_level"], "low");
        assert!(low.get("system_instruction").is_none());
        assert!(low.get("tools").is_none());
    }

    #[test]
    fn overlapping_transcripts_ignore_interim_and_drive_barge_in_and_turn_complete() {
        let mut s = State::default();
        let events = [
            json!({"event_type": "output.transcript.start", "transcript_id": "m1", "source": "model"}),
            json!({"event_type": "output.transcript.delta", "transcript_id": "m1", "transcription_type": "interim", "text": "igno"}),
            json!({"event_type": "output.transcript.delta", "transcript_id": "m1", "transcription_type": "final", "text": "Opening Safari"}),
            json!({"event_type": "output.transcript.start", "transcript_id": "u1", "source": "user"}),
            json!({"event_type": "output.transcript.delta", "transcript_id": "u1", "transcription_type": "final", "text": "stop"}),
            json!({"event_type": "output.transcript.stop", "transcript_id": "u1"}),
            json!({"event_type": "output.transcript.stop", "transcript_id": "m1"}),
            json!({"event_type": "step.start", "step_id": "echo-video"}),
        ];
        for ev in events {
            s.ingest(&obj(ev), |t| t.to_string());
        }
        let got: Vec<LiveEvent> = s.queued.drain(..).collect();
        assert_eq!(
            got,
            vec![
                LiveEvent::TranscriptOut("Opening Safari".into()),
                LiveEvent::Activity(true),
                LiveEvent::TranscriptIn {
                    text: "stop".into(),
                    is_final: false,
                    last: None,
                },
                LiveEvent::TranscriptIn {
                    text: "stop".into(),
                    is_final: true,
                    last: None,
                },
                LiveEvent::Activity(false),
                LiveEvent::TurnComplete,
            ]
        );
    }

    #[test]
    fn cumulative_usage_status_updates_emit_deltas_only() {
        let mut s = State::default();
        s.ingest(
            &obj(json!({
                "event_type": "interaction.status_update",
                "status": "in_progress",
                "usage": {"total_input_tokens": 100, "total_output_tokens": 20}
            })),
            |t| t.to_string(),
        );
        s.ingest(
            &obj(json!({
                "event_type": "interaction.status_update",
                "status": "idle",
                "usage": {"total_input_tokens": 160, "total_output_tokens": 55}
            })),
            |t| t.to_string(),
        );
        let got: Vec<LiveEvent> = s.queued.drain(..).collect();
        assert_eq!(
            got,
            vec![
                LiveEvent::Usage(Usage {
                    in_text: 100,
                    out_text: 20,
                    ..Usage::default()
                }),
                LiveEvent::Usage(Usage {
                    in_text: 60,
                    out_text: 35,
                    ..Usage::default()
                }),
                LiveEvent::TurnComplete,
            ]
        );
    }

    #[tokio::test]
    async fn loopback_session_streams_keepalive_tools_and_reconnects() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            // Connection 1: initial `interaction.create`, keepalive check, tool call, reconnect notice.
            let (tcp1, _) = listener.accept().await.unwrap();
            let mut ws1 = accept_async(tcp1).await.unwrap();

            let setup_raw = ws1.next().await.unwrap().unwrap().into_text().unwrap();
            let setup: Value = serde_json::from_str(&setup_raw).unwrap();
            assert_eq!(setup["event_type"], "interaction.create");
            assert_eq!(setup["store"], false);
            assert_eq!(setup["model"], "gemini-live-duplex-1");

            ws1.send(Message::Text(
                json!({
                    "event_type": "interaction.created",
                    "interaction_id": "ix_duplex_42"
                })
                .to_string(),
            ))
            .await
            .unwrap();

            // Wait for at least one automatic zero-PCM keepalive frame.
            let mut saw_keepalive = false;
            for _ in 0..5 {
                let raw = tokio::time::timeout(Duration::from_secs(2), ws1.next())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap()
                    .into_text()
                    .unwrap();
                let msg: Value = serde_json::from_str(&raw).unwrap();
                if msg["event_type"] == "input.audio.append" {
                    let bytes = b64decode(msg["data"].as_str().unwrap());
                    if bytes.len() == SILENCE_PCM_BYTES && bytes.iter().all(|b| *b == 0) {
                        saw_keepalive = true;
                        break;
                    }
                }
            }
            assert!(saw_keepalive, "expected automatic zero-PCM keepalive");

            // Emit audio + function call, verify function_result arrives.
            ws1.send(Message::Text(
                json!({
                    "event_type": "output.audio.append",
                    "data": base64::engine::general_purpose::STANDARD.encode([1u8, 2, 3, 4])
                })
                .to_string(),
            ))
            .await
            .unwrap();
            ws1.send(Message::Text(
                json!({
                    "event_type": "function_call",
                    "call_id": "fc_1",
                    "name": "say",
                    "arguments": {"text": "hi"}
                })
                .to_string(),
            ))
            .await
            .unwrap();

            let mut saw_tool_result = false;
            while let Some(Ok(frame)) = ws1.next().await {
                if let Message::Text(t) = frame {
                    let msg: Value = serde_json::from_str(&t).unwrap();
                    if msg["event_type"] == "function_result" {
                        assert_eq!(msg["call_id"], "fc_1");
                        assert_eq!(msg["name"], "say");
                        assert_eq!(msg["is_error"], false);
                        assert_eq!(msg["result"], json!({"ok": true}));
                        saw_tool_result = true;
                        break;
                    }
                }
            }
            assert!(saw_tool_result);

            // Ask client to reconnect to the same interaction_id.
            ws1.send(Message::Text(
                json!({"event_type": "interaction.requires_reconnection"}).to_string(),
            ))
            .await
            .unwrap();
            let _ = ws1.close(None).await;

            // Connection 2: must send `interaction.connect` with `ix_duplex_42`.
            let (tcp2, _) = listener.accept().await.unwrap();
            let mut ws2 = accept_async(tcp2).await.unwrap();
            let reconn_raw = ws2.next().await.unwrap().unwrap().into_text().unwrap();
            let reconn: Value = serde_json::from_str(&reconn_raw).unwrap();
            assert_eq!(reconn["event_type"], "interaction.connect");
            assert_eq!(reconn["id"], "ix_duplex_42");
            ws2.send(Message::Text(
                json!({"event_type": "interaction.connected"}).to_string(),
            ))
            .await
            .unwrap();
            ws2.send(Message::Text(
                json!({
                    "event_type": "output.transcript.start",
                    "transcript_id": "m2",
                    "source": "model"
                })
                .to_string(),
            ))
            .await
            .unwrap();
            ws2.send(Message::Text(
                json!({
                    "event_type": "output.transcript.delta",
                    "transcript_id": "m2",
                    "transcription_type": "final",
                    "text": "Reconnected cleanly."
                })
                .to_string(),
            ))
            .await
            .unwrap();

            // Wait for `interaction.complete` on client close().
            let mut saw_complete = false;
            while let Some(Ok(frame)) = ws2.next().await {
                if let Message::Text(t) = frame {
                    let msg: Value = serde_json::from_str(&t).unwrap();
                    if msg["event_type"] == "interaction.complete" {
                        saw_complete = true;
                        break;
                    }
                }
            }
            assert!(saw_complete, "expected interaction.complete on close");
        });

        let backend = GeminiDuplexBackend::new(
            DEFAULT_MODEL,
            Some("secret-gemini-key".into()),
            &format!("http://{addr}/v1beta"),
            None,
            None,
        )
        .unwrap()
        .with_keepalive_interval(Duration::from_millis(20));
        assert!(backend.full_duplex());
        assert_eq!(backend.name(), "gemini-duplex:gemini-live-duplex-1");
        assert_eq!(backend.audio_rate(), 16_000);

        backend.connect("You are helpful.", &[]).await.unwrap();
        assert_eq!(backend.interaction_id().as_deref(), Some("ix_duplex_42"));
        // Discrete text turns are silently ignored on duplex.
        backend.send_text("ignored").await.unwrap();

        assert_eq!(
            backend.next_event().await,
            LiveEvent::AudioOut(vec![1, 2, 3, 4])
        );
        assert_eq!(
            backend.next_event().await,
            LiveEvent::ToolCall {
                call_id: "fc_1".into(),
                name: "say".into(),
                args: json!({"text": "hi"}),
            }
        );
        backend
            .send_tool_result("fc_1", "say", &json!({"ok": true}))
            .await
            .unwrap();

        // Next event arrives over connection 2 after transparent reconnection.
        assert_eq!(
            backend.next_event().await,
            LiveEvent::TranscriptOut("Reconnected cleanly.".into())
        );
        assert_eq!(backend.reconnects(), 1);

        backend.close().await;
        server.await.unwrap();
    }
}
