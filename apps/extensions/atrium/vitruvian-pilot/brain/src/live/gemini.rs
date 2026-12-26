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

//! Gemini Live (`gemini-live:<model>`, default gemini-live-1): Freefall's
//! `live/gemini.py` over `providers/gemini_live.py`'s session.
//!
//! One `BidiGenerateContent` WebSocket. Audio and video go in through
//! `realtimeInput` (video at most one frame a second), function calls come
//! back as `toolCall` and are answered with `toolResponse`. The setup turns
//! on context window compression (past the two-minute audio and video cap)
//! and session resumption: the socket is opened again with the latest
//! handle when the server says `goAway` or drops it (the ten-minute socket
//! cap, the 120 s idle close).

use std::any::Any;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::speech::resample_pcm16;
use super::ws::{self, Sink, Stream};
use super::{Backend, BoxFuture, LiveEvent, LiveFrame, ToolSpec, Usage, b64decode};

pub const DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";
/// The native input rate; the API resamples others too.
pub const AUDIO_RATE: u32 = 16_000;
/// At most one frame a second: faster ones are dropped.
const MAX_VIDEO_FPS: f64 = 1.0;
/// A resumption handle is good for two hours.
const HANDLE_TTL: Duration = Duration::from_secs(2 * 60 * 60);
/// How long the setup may take, and a read may wait.
const RECV_TIMEOUT: Duration = Duration::from_secs(60);

/// `build_ws_url`: the BidiGenerateContent WebSocket URL for a Gemini REST
/// base URL.
pub fn build_ws_url(base_url: &str) -> String {
    let base = if base_url.is_empty() {
        DEFAULT_BASE_URL
    } else {
        base_url
    };
    let parts = crate::point::urlsplit(base).ok();
    let (scheme, netloc, path) = parts
        .map(|p| (p.scheme, p.netloc, p.path))
        .unwrap_or_default();
    if (scheme == "ws" || scheme == "wss") && path.contains("BidiGenerateContent") {
        return base.to_string();
    }
    let scheme = if scheme == "http" || scheme == "ws" {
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
    format!(
        "{scheme}://{host}/ws/google.ai.generativelanguage.{version}.GenerativeService.BidiGenerateContent"
    )
}

/// `LiveSessionConfig` as Freefall's Live backend sets it.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionConfig {
    pub response_modalities: Vec<&'static str>,
    pub output_audio_transcription: bool,
    pub input_audio_transcription: bool,
    pub enable_context_compression: bool,
    pub enable_session_resumption: bool,
    /// Barge-in: the user's speech cancels the reply.
    pub activity_handling: &'static str,
    pub silence_duration_ms: Option<u32>,
    pub media_resolution: Option<&'static str>,
    pub thinking_level: Option<&'static str>,
    pub proactive_video: bool,
}

impl SessionConfig {
    /// `GeminiLiveBackend`'s settings: input transcription on, low media
    /// resolution, the given end-of-speech silence.
    pub fn live(silence_ms: u32) -> SessionConfig {
        SessionConfig {
            response_modalities: vec!["AUDIO"],
            output_audio_transcription: true,
            input_audio_transcription: true,
            enable_context_compression: true,
            enable_session_resumption: true,
            activity_handling: "START_OF_ACTIVITY_INTERRUPTS",
            silence_duration_ms: Some(silence_ms),
            media_resolution: Some("MEDIA_RESOLUTION_LOW"),
            thinking_level: None,
            proactive_video: false,
        }
    }
}

/// `build_setup_message`: the first client message.
pub fn setup_message(
    model: &str,
    cfg: &SessionConfig,
    system: &str,
    tools: &[ToolSpec],
    handle: Option<&str>,
) -> Value {
    let resource = if model.starts_with("models/") {
        model.to_string()
    } else {
        format!("models/{model}")
    };
    let mut gen_cfg = json!({ "responseModalities": cfg.response_modalities });
    if let Some(r) = cfg.media_resolution {
        gen_cfg["mediaResolution"] = json!(r);
    }
    if let Some(t) = cfg.thinking_level {
        gen_cfg["thinkingConfig"] = json!({ "thinkingLevel": t });
    }
    let mut setup = json!({ "model": resource, "generationConfig": gen_cfg });
    if !system.is_empty() {
        setup["systemInstruction"] = json!({ "parts": [{ "text": system }] });
    }
    if !tools.is_empty() {
        // Deeper thinking (LOW/MEDIUM/HIGH) needs NON_BLOCKING declarations.
        let non_blocking = cfg
            .thinking_level
            .is_some_and(|t| ["LOW", "MEDIUM", "HIGH"].contains(&t.trim().to_uppercase().as_str()));
        let decls: Vec<Value> = tools
            .iter()
            .map(|t| {
                let mut d = json!({ "name": t.name, "description": t.description });
                if !t.parameters.is_null() {
                    d["parameters"] = t.parameters.clone();
                }
                if non_blocking {
                    d["behavior"] = json!("NON_BLOCKING");
                }
                d
            })
            .collect();
        setup["tools"] = json!([{ "functionDeclarations": decls }]);
    }
    if cfg.output_audio_transcription {
        setup["outputAudioTranscription"] = json!({});
    }
    if cfg.input_audio_transcription {
        setup["inputAudioTranscription"] = json!({});
    }
    let mut rt = json!({ "activityHandling": cfg.activity_handling });
    if let Some(ms) = cfg.silence_duration_ms {
        rt["automaticActivityDetection"] = json!({ "silenceDurationMs": ms });
    }
    setup["realtimeInputConfig"] = rt;
    if cfg.enable_context_compression {
        setup["contextWindowCompression"] = json!({ "slidingWindow": {} });
    }
    if cfg.enable_session_resumption {
        setup["sessionResumption"] = match handle {
            Some(h) => json!({ "handle": h }),
            None => json!({}),
        };
    }
    if cfg.proactive_video {
        setup["proactivity"] = json!({ "proactiveAudio": true, "proactiveVideo": true });
    }
    json!({ "setup": setup })
}

fn count(v: Option<&Value>) -> u64 {
    v.and_then(Value::as_u64).unwrap_or(0)
}

/// `usage_from`: `usageMetadata` by modality. Each turn bills the whole
/// context window.
pub fn usage_from(meta: &Map<String, Value>) -> Usage {
    let mut u = Usage::default();
    let details = |k: &str| {
        meta.get(k)
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
            .cloned()
    };
    match details("promptTokensDetails") {
        Some(rows) => {
            for d in rows {
                let n = count(d.get("tokenCount"));
                match d.get("modality").and_then(Value::as_str) {
                    Some("AUDIO") => u.in_audio += n,
                    Some("IMAGE" | "VIDEO") => u.in_image += n,
                    _ => u.in_text += n,
                }
            }
        }
        None => u.in_text += count(meta.get("promptTokenCount")),
    }
    match details("responseTokensDetails") {
        Some(rows) => {
            for d in rows {
                let n = count(d.get("tokenCount"));
                if d.get("modality").and_then(Value::as_str) == Some("AUDIO") {
                    u.out_audio += n;
                } else {
                    u.out_text += n;
                }
            }
        }
        None => u.out_text += count(meta.get("responseTokenCount")),
    }
    u.out_text += count(meta.get("thoughtsTokenCount"));
    u
}

fn either<'a>(msg: &'a Map<String, Value>, a: &str, b: &str) -> Option<&'a Value> {
    msg.get(a).or_else(|| msg.get(b))
}

fn text_of(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str).filter(|t| !t.is_empty())
}

/// Max length of an error message from a Gemini stream or Live session (`ERROR_TEXT_LIMIT`).
const ERROR_TEXT_LIMIT: usize = 400;

fn truthy_str(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => None,
        Some(other) => Some(other.to_string()),
    }
}

/// `stream_error_text`: `STATUS: message` for an error object Gemini sends
/// inside a stream (or a Live session), scrubbed of keys and cut to 400 chars.
pub fn stream_error_text(err: &Value, secrets: &[String]) -> String {
    let text = match err {
        Value::Object(m) => {
            let status = truthy_str(m.get("status"))
                .or_else(|| truthy_str(m.get("code")))
                .unwrap_or_else(|| "unknown".into());
            let message = match m.get("message") {
                Some(Value::String(s)) => s.trim().to_string(),
                None | Some(Value::Null) => String::new(),
                Some(other) => other.to_string().trim().to_string(),
            };
            if !message.is_empty() && !message.contains(&status) {
                format!("{status}: {message}")
            } else if !message.is_empty() {
                message
            } else {
                status
            }
        }
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    crate::providers::redact::redact_provider_text(&text, secrets)
        .chars()
        .take(ERROR_TEXT_LIMIT)
        .collect()
}

/// Accumulates Gemini `inputTranscription` pieces into the full final
/// utterance (#1807), remembering the last non-empty piece for spoken stop
/// detection. Only `finished` and `ACTIVITY_START` end an utterance, never
/// `turnComplete`.
#[derive(Debug, Default)]
pub struct InputCaption {
    heard: String,
    last: String,
}

/// `GeminiLiveBackend.events`, for one server message, accumulating input
/// transcription pieces in `caption` and scrubbing `secrets` from errors.
pub fn parse_events(
    msg: &Map<String, Value>,
    caption: &mut InputCaption,
    secrets: &[String],
) -> Vec<LiveEvent> {
    let mut out = vec![];
    if let Some(err) = msg.get("error") {
        out.push(LiveEvent::Error(stream_error_text(err, secrets)));
        return out;
    }
    if let Some(Value::Object(call)) = msg.get("toolCall") {
        for fc in call
            .get("functionCalls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            out.push(LiveEvent::ToolCall {
                call_id: match fc.get("id") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Null) | None => String::new(),
                    Some(other) => other.to_string(),
                },
                name: fc.get("name").and_then(Value::as_str).unwrap_or("").into(),
                args: fc
                    .get("args")
                    .filter(|a| a.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            });
        }
    }
    if let Some(Value::Object(cancel)) =
        either(msg, "toolCallCancellation", "tool_call_cancellation")
    {
        let ids: Vec<String> = cancel
            .get("ids")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|i| match i {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect();
        if !ids.is_empty() {
            out.push(LiveEvent::ToolCancel(ids));
        }
    }
    if let Some(Value::Object(va)) = msg.get("voiceActivity") {
        let active = va.get("type").and_then(Value::as_str) == Some("ACTIVITY_START");
        if active {
            caption.heard.clear();
            caption.last.clear();
        }
        out.push(LiveEvent::Activity(active));
    }
    if let Some(Value::Object(sc)) = msg.get("serverContent") {
        if let Some(Value::Object(tx)) = sc.get("inputTranscription") {
            let piece = tx.get("text").and_then(Value::as_str).unwrap_or("");
            caption.heard.push_str(piece);
            if !piece.trim().is_empty() {
                caption.last = piece.to_string();
            }
            if tx.get("finished").and_then(Value::as_bool).unwrap_or(false) {
                if !caption.heard.is_empty() {
                    out.push(LiveEvent::TranscriptIn {
                        text: std::mem::take(&mut caption.heard),
                        is_final: true,
                        last: Some(std::mem::take(&mut caption.last)),
                    });
                } else {
                    caption.heard.clear();
                    caption.last.clear();
                }
            } else if !piece.is_empty() {
                out.push(LiveEvent::TranscriptIn {
                    text: piece.to_string(),
                    is_final: false,
                    last: None,
                });
            }
        }
        // Text on the interrupted message is the tail of the reply just cut
        // off: shown, it would open the next reply. Its audio is kept.
        let interrupted = sc
            .get("interrupted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if interrupted {
            out.push(LiveEvent::Interrupted);
        }
        if let Some(Value::Object(turn)) = sc.get("modelTurn") {
            for part in turn
                .get("parts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(part) = part.as_object() else {
                    continue;
                };
                if part
                    .get("thought")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    continue;
                }
                if let Some(Value::Object(inline)) = part.get("inlineData")
                    && let Some(data) = text_of(inline.get("data"))
                {
                    out.push(LiveEvent::AudioOut(b64decode(data)));
                }
                if let Some(t) = text_of(part.get("text"))
                    && !interrupted
                {
                    out.push(LiveEvent::TranscriptOut(t.into()));
                }
            }
        }
        if let Some(Value::Object(o)) = sc.get("outputTranscription")
            && let Some(t) = text_of(o.get("text"))
            && !interrupted
        {
            out.push(LiveEvent::TranscriptOut(t.into()));
        }
        if sc
            .get("turnComplete")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && sc.get("interactionStatus").and_then(Value::as_str) != Some("IN_PROGRESS")
        {
            out.push(LiveEvent::TurnComplete);
        }
    }
    if let Some(Value::Object(meta)) = msg.get("usageMetadata") {
        out.push(LiveEvent::Usage(usage_from(meta)));
    }
    out
}

/// `GeminiLiveBackend.events`, for one stateless server message.
pub fn events_from(msg: &Map<String, Value>) -> Vec<LiveEvent> {
    parse_events(msg, &mut InputCaption::default(), &[])
}

/// `LiveSessionState`: resumption, goAway, counters.
#[derive(Debug, Default)]
struct State {
    handle: Option<(String, Instant)>,
    go_away: bool,
    reconnects: u64,
    last_frame_at: Option<Instant>,
    last_send_at: Option<Instant>,
    closed: bool,
    /// The setup it connected with, for a rotation.
    system: String,
    tools: Vec<ToolSpec>,
    /// Accumulated input transcription pieces for the current utterance.
    caption: InputCaption,
    /// Events read but not handed out yet.
    queued: std::collections::VecDeque<LiveEvent>,
    ended: bool,
}

impl State {
    fn valid_handle(&self) -> Option<String> {
        self.handle
            .as_ref()
            .filter(|(_, at)| at.elapsed() < HANDLE_TTL)
            .map(|(h, _)| h.clone())
    }

    /// `_handle_control_fields`: a new resumption handle, a goAway.
    fn control(&mut self, msg: &Map<String, Value>) {
        if let Some(Value::Object(u)) =
            either(msg, "sessionResumptionUpdate", "session_resumption_update")
            && let Some(h) = text_of(either(u, "newHandle", "new_handle"))
        {
            self.handle = Some((h.into(), Instant::now()));
        }
        if let Some(Value::Object(_)) = either(msg, "goAway", "go_away") {
            self.go_away = true;
        }
    }
}

pub struct GeminiBackend {
    model: String,
    key: String,
    base_url: String,
    config: SessionConfig,
    sink: tokio::sync::Mutex<Option<Sink>>,
    stream: tokio::sync::Mutex<Option<Stream>>,
    state: Mutex<State>,
}

/// A server message, as a JSON object.
fn decode(raw: Message) -> Result<Option<Map<String, Value>>, String> {
    let text = match raw {
        Message::Text(t) => t,
        Message::Binary(b) => {
            String::from_utf8(b).map_err(|_| "Gemini Live sent a non-UTF-8 message")?
        }
        _ => return Ok(None),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(m)) => Ok(Some(m)),
        _ => Err("Gemini Live sent a non-object WebSocket payload".into()),
    }
}

impl GeminiBackend {
    pub fn new(
        model: &str,
        key: Option<String>,
        base_url: &str,
        silence_ms: u32,
    ) -> Result<GeminiBackend, String> {
        let key = key.ok_or("no Gemini API key (set GEMINI_API_KEY)")?;
        Ok(GeminiBackend {
            model: model.strip_prefix("models/").unwrap_or(model).to_string(),
            key,
            base_url: base_url.trim_end_matches('/').to_string(),
            config: SessionConfig::live(silence_ms),
            sink: tokio::sync::Mutex::new(None),
            stream: tokio::sync::Mutex::new(None),
            state: Mutex::default(),
        })
    }

    /// The setup the next connect sends.
    pub fn setup(&self) -> Value {
        let s = self.state.lock().unwrap();
        setup_message(
            &self.model,
            &self.config,
            &s.system,
            &s.tools,
            s.valid_handle().as_deref(),
        )
    }

    /// A message the server sent, with the key scrubbed.
    fn scrub(&self, text: &str) -> String {
        crate::providers::redact::redact(text, std::slice::from_ref(&self.key))
    }

    fn closed_error(
        &self,
        frame: Option<tokio_tungstenite::tungstenite::protocol::CloseFrame>,
    ) -> String {
        match frame {
            Some(f) if !f.reason.trim().is_empty() => format!(
                "Gemini Live WebSocket closed (code={}, reason={})",
                u16::from(f.code),
                self.scrub(f.reason.trim())
            ),
            Some(f) => format!("Gemini Live WebSocket closed (code={})", u16::from(f.code)),
            None => "Gemini Live WebSocket closed (code=1006)".into(),
        }
    }

    /// `connect`: open the socket, send `setup`, wait for `setupComplete`.
    async fn open(&self) -> Result<(), String> {
        let url = build_ws_url(&self.base_url);
        let (mut sink, mut stream) = ws::open(&url, &[("x-goog-api-key", &self.key)])
            .await
            .map_err(|e| self.scrub(&e))?;
        let setup = self.setup();
        sink.send(Message::Text(setup.to_string()))
            .await
            .map_err(|e| {
                format!(
                    "Gemini Live setup could not be sent: {}",
                    self.scrub(&e.to_string())
                )
            })?;
        let deadline = tokio::time::Instant::now() + RECV_TIMEOUT;
        loop {
            let raw = match tokio::time::timeout_at(deadline, stream.next()).await {
                Err(_) => return Err("Gemini Live setup timed out".into()),
                Ok(None) => return Err(self.closed_error(None)),
                Ok(Some(Err(e))) => {
                    return Err(format!(
                        "Gemini Live setup failed: {}",
                        self.scrub(&e.to_string())
                    ));
                }
                Ok(Some(Ok(Message::Close(f)))) => return Err(self.closed_error(f)),
                Ok(Some(Ok(m))) => m,
            };
            let Some(msg) = decode(raw)? else { continue };
            self.state.lock().unwrap().control(&msg);
            if let Some(err) = msg.get("error") {
                let status = err
                    .get("status")
                    .or_else(|| err.get("code"))
                    .map(|v| v.as_str().map_or_else(|| v.to_string(), String::from))
                    .unwrap_or_else(|| "unknown".into());
                return Err(format!("Gemini Live setup error: {}", self.scrub(&status)));
            }
            if msg.contains_key("setupComplete") || msg.contains_key("setup_complete") {
                break;
            }
        }
        *self.sink.lock().await = Some(sink);
        *self.stream.lock().await = Some(stream);
        let mut s = self.state.lock().unwrap();
        s.closed = false;
        s.last_send_at = Some(Instant::now());
        Ok(())
    }

    /// `_rotate`: a new socket with the resumption handle.
    async fn rotate(&self) -> bool {
        let old = self.sink.lock().await.take();
        if let Some(mut old) = old {
            let _ = old.close().await;
        }
        *self.stream.lock().await = None;
        {
            let mut s = self.state.lock().unwrap();
            s.reconnects += 1;
            s.go_away = false;
        }
        self.open().await.is_ok()
    }

    async fn send_json(&self, payload: Value) -> Result<(), String> {
        // A rotation (goAway or a drop) is in progress: wait for it.
        for _ in 0..50 {
            let closed = self.state.lock().unwrap().closed;
            if closed || self.sink.lock().await.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let mut sink = self.sink.lock().await;
        let Some(sink) = sink.as_mut() else {
            return Err("Gemini Live WebSocket is not connected".into());
        };
        sink.send(Message::Text(payload.to_string()))
            .await
            .map_err(|e| format!("Gemini Live send failed: {}", self.scrub(&e.to_string())))?;
        self.state.lock().unwrap().last_send_at = Some(Instant::now());
        Ok(())
    }

    /// `recv_message`: the next server message, rotating the socket after
    /// a goAway or a drop while a resumption handle is good.
    async fn recv_message(&self) -> Result<Map<String, Value>, String> {
        loop {
            let rotate = {
                let s = self.state.lock().unwrap();
                s.go_away && s.valid_handle().is_some()
            };
            if rotate && !self.rotate().await {
                return Err("Gemini Live WebSocket rotation failed".into());
            }
            let next = {
                let mut stream = self.stream.lock().await;
                let Some(stream) = stream.as_mut() else {
                    return Err("Gemini Live WebSocket is not connected".into());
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
                    self.state.lock().unwrap().control(&msg);
                    return Ok(msg);
                }
                Err(frame) => {
                    let (closed, handle) = {
                        let s = self.state.lock().unwrap();
                        (s.closed, s.valid_handle().is_some())
                    };
                    if !closed && handle && self.rotate().await {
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
}

impl Backend for GeminiBackend {
    fn name(&self) -> String {
        format!("gemini-live:{}", self.model)
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    fn max_fps(&self) -> f64 {
        MAX_VIDEO_FPS
    }
    /// Faster frames would be dropped by the 1 fps cap: no faster burst.
    fn burst_fps(&self) -> f64 {
        MAX_VIDEO_FPS
    }
    fn audio_rate(&self) -> u32 {
        AUDIO_RATE
    }
    /// Frames are a video stream: kept whole.
    fn prefers_crops(&self) -> bool {
        false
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
            let opened = self.open().await;
            if opened.is_err() {
                // A socket that never finished setup is not kept.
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
            let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &chunk);
            self.send_json(json!({
                "realtimeInput": { "audio": { "mimeType": format!("audio/pcm;rate={AUDIO_RATE}"), "data": data } }
            }))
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
            self.send_json(json!({
                "realtimeInput": { "video": { "mimeType": "image/jpeg", "data": frame.b64() } }
            }))
            .await?;
            Ok(true)
        })
    }

    fn send_text<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            if text.is_empty() {
                return Ok(());
            }
            self.send_json(json!({ "realtimeInput": { "text": text } }))
                .await
        })
    }

    fn send_tool_result<'a>(
        &'a self,
        call_id: &'a str,
        name: &'a str,
        result: &'a Value,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move { self.send_json(tool_response(call_id, name, result)).await })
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
                        let mut s = self.state.lock().unwrap();
                        let evs = parse_events(
                            &msg,
                            &mut s.caption,
                            std::slice::from_ref(&self.key),
                        );
                        s.queued.extend(evs);
                    }
                    Err(e) => {
                        let mut s = self.state.lock().unwrap();
                        s.ended = true;
                        s.queued.push_back(LiveEvent::Error(e));
                        s.queued.push_back(LiveEvent::Closed);
                    }
                }
            }
        })
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.state.lock().unwrap().closed = true;
            let sink = self.sink.lock().await.take();
            if let Some(mut sink) = sink {
                let _ = sink.close().await;
            }
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// `send_tool_response` for one call.
pub fn tool_response(call_id: &str, name: &str, result: &Value) -> Value {
    json!({ "toolResponse": { "functionResponses": [{ "id": call_id, "name": name, "response": result }] } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn all(msgs: Vec<Value>) -> Vec<LiveEvent> {
        msgs.into_iter()
            .flat_map(|m| events_from(&obj(m)))
            .collect()
    }

    #[test]
    fn the_url_comes_from_the_rest_base() {
        assert_eq!(
            build_ws_url(DEFAULT_BASE_URL),
            "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
        );
        assert_eq!(
            build_ws_url("http://127.0.0.1:9/v1alpha"),
            "ws://127.0.0.1:9/ws/google.ai.generativelanguage.v1alpha.GenerativeService.BidiGenerateContent"
        );
        let direct = "wss://x.test/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
        assert_eq!(build_ws_url(direct), direct);
    }

    #[test]
    fn the_setup_is_freefalls() {
        let tools = vec![ToolSpec {
            name: "say",
            description: "Show a short message to the user on screen.".into(),
            parameters: json!({"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}),
        }];
        let got = setup_message(
            "gemini-live-1",
            &SessionConfig::live(300),
            "sys",
            &tools,
            None,
        );
        assert_eq!(
            got,
            json!({"setup": {
                "model": "models/gemini-live-1",
                "generationConfig": {"responseModalities": ["AUDIO"], "mediaResolution": "MEDIA_RESOLUTION_LOW"},
                "systemInstruction": {"parts": [{"text": "sys"}]},
                "tools": [{"functionDeclarations": [{
                    "name": "say",
                    "description": "Show a short message to the user on screen.",
                    "parameters": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}
                }]}],
                "outputAudioTranscription": {},
                "inputAudioTranscription": {},
                "realtimeInputConfig": {
                    "activityHandling": "START_OF_ACTIVITY_INTERRUPTS",
                    "automaticActivityDetection": {"silenceDurationMs": 300}
                },
                "contextWindowCompression": {"slidingWindow": {}},
                "sessionResumption": {}
            }})
        );
        let resumed = setup_message("models/m", &SessionConfig::live(300), "", &[], Some("h1"));
        assert_eq!(resumed["setup"]["model"], "models/m");
        assert_eq!(
            resumed["setup"]["sessionResumption"],
            json!({"handle": "h1"})
        );
        assert!(
            resumed["setup"].get("tools").is_none()
                && resumed["setup"].get("systemInstruction").is_none()
        );
    }

    #[test]
    fn server_messages_become_events() {
        let got = all(vec![
            json!({"voiceActivity": {"type": "ACTIVITY_START"}}),
            json!({"serverContent": {"inputTranscription": {"text": "search for Jev"}}}),
            json!({"toolCall": {"functionCalls": [{"id": "c1", "name": "act", "args": {"lines": ["press enter"]}}]}}),
            json!({"serverContent": {"interrupted": true}}),
            json!({"serverContent": {"outputTranscription": {"text": "Done."}, "turnComplete": true},
                   "usageMetadata": {"promptTokenCount": 10, "responseTokenCount": 2}}),
        ]);
        assert_eq!(
            got,
            vec![
                LiveEvent::Activity(true),
                LiveEvent::TranscriptIn {
                    text: "search for Jev".into(),
                    is_final: false,
                    last: None,
                },
                LiveEvent::ToolCall {
                    call_id: "c1".into(),
                    name: "act".into(),
                    args: json!({"lines": ["press enter"]})
                },
                LiveEvent::Interrupted,
                LiveEvent::TranscriptOut("Done.".into()),
                LiveEvent::TurnComplete,
                LiveEvent::Usage(Usage {
                    in_text: 10,
                    out_text: 2,
                    ..Usage::default()
                }),
            ]
        );
    }

    #[test]
    fn interaction_status_and_tool_cancel_are_respected() {
        let got = all(vec![
            json!({"serverContent": {"outputTranscription": {"text": "Thinking..."}, "turnComplete": true, "interactionStatus": "IN_PROGRESS"}}),
            json!({"toolCallCancellation": {"ids": ["c99"]}}),
            json!({"serverContent": {"outputTranscription": {"text": "Done."}, "turnComplete": true, "interactionStatus": "IDLE"}}),
        ]);
        assert_eq!(
            got,
            vec![
                LiveEvent::TranscriptOut("Thinking...".into()),
                LiveEvent::ToolCancel(vec!["c99".into()]),
                LiveEvent::TranscriptOut("Done.".into()),
                LiveEvent::TurnComplete,
            ]
        );
    }

    #[test]
    fn text_on_the_interrupted_message_is_dropped_its_audio_kept() {
        let got = all(vec![
            json!({"serverContent": {"outputTranscription": {"text": "I was going to "}}}),
            json!({"serverContent": {"interrupted": true,
                "modelTurn": {"parts": [{"text": "click the "}, {"inlineData": {"data": "YWI="}}]},
                "outputTranscription": {"text": "Send button"}}}),
            json!({"serverContent": {"outputTranscription": {"text": "Okay, I stopped."}}}),
            json!({"serverContent": {"turnComplete": true}}),
            json!({"serverContent": {"modelTurn": {"parts": [{"text": "hidden", "thought": true}, "junk"]}}}),
            json!({"error": {"code": 429, "status": "RESOURCE_EXHAUSTED"}, "toolCall": {"functionCalls": [{"id": "x", "name": "act"}]}}),
        ]);
        assert_eq!(
            got,
            vec![
                LiveEvent::TranscriptOut("I was going to ".into()),
                LiveEvent::Interrupted,
                LiveEvent::AudioOut(b"ab".to_vec()),
                LiveEvent::TranscriptOut("Okay, I stopped.".into()),
                LiveEvent::TurnComplete,
                LiveEvent::Error("RESOURCE_EXHAUSTED".into()),
            ]
        );
    }

    #[test]
    fn usage_reads_modalities_and_thoughts() {
        let u = usage_from(&obj(json!({
            "promptTokensDetails": [
                {"modality": "AUDIO", "tokenCount": 1000},
                {"modality": "IMAGE", "tokenCount": 2000},
                {"modality": "TEXT", "tokenCount": 500}
            ],
            "responseTokenCount": 30,
            "thoughtsTokenCount": 20
        })));
        assert_eq!(
            (u.in_audio, u.in_image, u.in_text, u.out_text),
            (1000, 2000, 500, 50)
        );
    }

    #[test]
    fn tool_results_are_function_responses() {
        assert_eq!(
            tool_response("c1", "say", &json!({"ok": true})),
            json!({"toolResponse": {"functionResponses": [{"id": "c1", "name": "say", "response": {"ok": true}}]}})
        );
    }

    #[test]
    fn control_fields_keep_the_newest_handle() {
        let mut s = State::default();
        s.control(&obj(
            json!({"sessionResumptionUpdate": {"resumable": true, "newHandle": "h2"}}),
        ));
        s.control(&obj(json!({"goAway": {"timeLeft": "10s"}})));
        assert_eq!(s.valid_handle().as_deref(), Some("h2"));
        assert!(s.go_away);
    }

    fn parse_seq(msgs: Vec<Value>, secrets: &[String]) -> Vec<LiveEvent> {
        let mut caption = InputCaption::default();
        msgs.into_iter()
            .flat_map(|m| parse_events(&obj(m), &mut caption, secrets))
            .collect()
    }

    fn heard(msgs: Vec<Value>) -> Vec<(String, bool, Option<String>)> {
        parse_seq(msgs, &[])
            .into_iter()
            .filter_map(|e| match e {
                LiveEvent::TranscriptIn {
                    text,
                    is_final,
                    last,
                } => Some((text, is_final, last)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn final_caption_accumulates_pieces_and_preserves_last_piece() {
        let said = vec![
            json!({"serverContent": {"inputTranscription": {"text": "hello", "finished": false}}}),
            json!({"serverContent": {"inputTranscription": {"text": " world", "finished": true}}}),
        ];
        assert_eq!(
            heard(said),
            vec![
                ("hello".into(), false, None),
                ("hello world".into(), true, Some(" world".into())),
            ]
        );

        let empty_end = vec![
            json!({"serverContent": {"inputTranscription": {"text": "open"}}}),
            json!({"serverContent": {"inputTranscription": {"text": " mail"}}}),
            json!({"serverContent": {"inputTranscription": {"finished": true}}}),
            json!({"serverContent": {"inputTranscription": {"finished": true}}}),
        ];
        assert_eq!(
            heard(empty_end),
            vec![
                ("open".into(), false, None),
                (" mail".into(), false, None),
                ("open mail".into(), true, Some(" mail".into())),
            ]
        );

        let reset = vec![
            json!({"serverContent": {"inputTranscription": {"text": "one", "finished": true}}}),
            json!({"serverContent": {"inputTranscription": {"text": "two"}}}),
            json!({"voiceActivity": {"type": "ACTIVITY_START"}}),
            json!({"serverContent": {"inputTranscription": {"text": "three", "finished": true}}}),
        ];
        let finals: Vec<String> = heard(reset)
            .into_iter()
            .filter_map(|(t, f, _)| f.then_some(t))
            .collect();
        assert_eq!(finals, vec!["one", "three"]);

        let across_turn = vec![
            json!({"serverContent": {"interrupted": true}}),
            json!({"serverContent": {"inputTranscription": {"text": "wait,"}}}),
            json!({"serverContent": {"turnComplete": true}}),
            json!({"serverContent": {"inputTranscription": {"text": " stop", "finished": true}}}),
        ];
        assert_eq!(
            heard(across_turn)
                .into_iter()
                .filter_map(|(t, f, last)| f.then_some((t, last)))
                .collect::<Vec<_>>(),
            vec![("wait, stop".into(), Some(" stop".into()))]
        );
    }

    #[test]
    fn stream_error_text_formats_and_redacts_secrets() {
        let key = "AIzaFAKEfakeFAKEfakeFAKEfakeFAKEfake1234";
        let got = stream_error_text(
            &json!({
                "code": 400,
                "status": "INVALID_ARGUMENT",
                "message": format!("bad frame from {key}")
            }),
            &[key.to_string()],
        );
        assert_eq!(got, "INVALID_ARGUMENT: bad frame from [redacted]");
        assert_eq!(stream_error_text(&json!({"code": 503}), &[]), "503");
        assert_eq!(
            stream_error_text(
                &json!({"status": "UNAVAILABLE", "message": "UNAVAILABLE: try later"}),
                &[]
            ),
            "UNAVAILABLE: try later"
        );
        assert_eq!(stream_error_text(&json!({}), &[]), "unknown");
        assert_eq!(stream_error_text(&json!("plain text"), &[]), "plain text");
        assert_eq!(
            stream_error_text(&json!({"status": "X", "message": "m".repeat(2000)}), &[])
                .chars()
                .count(),
            400
        );
    }
}
