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

//! OpenAI Realtime (`openai-realtime:<model>`, default gpt-realtime-2.1)
//! and Qwen Omni (`qwen:<model>`), Freefall's `live/openai.py` and
//! `live/qwen.py`.
//!
//! One persistent WebSocket with server VAD (barge-in cancels the reply),
//! audio in at 24 kHz, screen frames as still `input_image` conversation
//! items, and function calling. Realtime has no video input, so every frame
//! is a separate image item that stays in the context: small changes go as
//! crops of the changed region, and old image items are deleted so the
//! context does not fill up.
//!
//! Qwen Omni (Alibaba Model Studio) follows the same event shape with two
//! differences: images go in with `input_image_buffer.append`, and function
//! calls are read from `response.function_call_arguments.done`. As in
//! Freefall it is experimental and untested against the live API; the app
//! never offers it.
//!
//! One change from Freefall: the model answers in voice when the client
//! asked to hear it (`speak`), so Live's spoken replies work here too.
//! Freefall always asks it for text.

use std::any::Any;
use std::sync::Mutex;
use std::time::Instant;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::echo::PlaybackMatch;
use super::speech::resample_pcm16;
use super::ws::{self, Sink, Stream};
use super::{Backend, BackendOptions, BoxFuture, LiveEvent, LiveFrame, ToolSpec, Usage, b64decode};

pub const QWEN_BASE_URL: &str = "https://dashscope-intl.aliyuncs.com/api-ws/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flavor {
    OpenAi,
    Qwen,
}

/// `usage_from`: a `response.done` usage by modality.
pub fn usage_from(u: &Map<String, Value>) -> Usage {
    let n = |m: Option<&Value>, k: &str| {
        m.and_then(|m| m.get(k))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let i = u
        .get("input_token_details")
        .filter(|d| d.as_object().is_some_and(|m| !m.is_empty()));
    let o = u
        .get("output_token_details")
        .filter(|d| d.as_object().is_some_and(|m| !m.is_empty()));
    let mut out = Usage {
        in_text: n(i, "text_tokens"),
        in_audio: n(i, "audio_tokens"),
        in_image: n(i, "image_tokens"),
        out_text: n(o, "text_tokens"),
        out_audio: n(o, "audio_tokens"),
    };
    if i.is_none()
        && let Some(t) = u
            .get("input_tokens")
            .and_then(Value::as_u64)
            .filter(|t| *t > 0)
    {
        out.in_text = t;
    }
    if o.is_none()
        && let Some(t) = u
            .get("output_tokens")
            .and_then(Value::as_u64)
            .filter(|t| *t > 0)
    {
        out.out_text = t;
    }
    out
}

/// `quote` for a URL query value (letters, digits and `-._~` kept).
fn quote(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn function_tools(tools: &[ToolSpec]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| json!({"type": "function", "name": t.name, "description": t.description, "parameters": t.parameters}))
        .collect()
}

/// Which image items stay in the conversation (`_images`): every crop is
/// relative to the update before it, so the chain back to its full screen
/// stays until a new full screen replaces it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Images {
    pub keep: usize,
    items: Vec<String>,
    crops_since_full: usize,
    seq: u64,
    pub prefers_crops: bool,
}

impl Images {
    pub fn new(keep: usize) -> Images {
        Images {
            keep,
            ..Images::default()
        }
    }

    /// A new conversation: no full screen in it yet.
    fn reset(&mut self) {
        self.items.clear();
        self.crops_since_full = 0;
        self.prefers_crops = false;
    }

    /// The messages that put `frame` (with `note`) in the conversation and
    /// retire what it replaces; None when it cannot go (a crop without its
    /// full screen).
    pub fn add(&mut self, frame: &LiveFrame, note: &str) -> Option<Vec<Value>> {
        let crop = frame.crop.is_some();
        if crop && (self.items.is_empty() || !self.prefers_crops) {
            return None;
        }
        self.seq += 1;
        let id = format!("img_{:06}", self.seq);
        let mut content = vec![json!({"type": "input_image", "image_url": frame.data_url()})];
        if !note.is_empty() {
            content.insert(0, json!({"type": "input_text", "text": note}));
        }
        let mut out = vec![json!({
            "type": "conversation.item.create",
            "item": {"id": id, "type": "message", "role": "user", "content": content},
        })];
        // A new full screen retires the chain (dependent crops first).
        let rebase = self.crops_since_full > 0 && !crop;
        while !self.items.is_empty() && (rebase || self.items.len() >= self.keep) {
            let index = if rebase { self.items.len() - 1 } else { 0 };
            out.push(
                json!({"type": "conversation.item.delete", "item_id": self.items.remove(index)}),
            );
        }
        self.items.push(id);
        self.crops_since_full = if crop { self.crops_since_full + 1 } else { 0 };
        self.prefers_crops = self.crops_since_full + 1 < self.keep;
        Some(out)
    }
}

/// `events`: the live events one server message carries.
fn item_id(ev: &Map<String, Value>) -> Option<String> {
    ev.get("item_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn events_for(flavor: Flavor, ev: &Map<String, Value>) -> Vec<LiveEvent> {
    let s = |m: &Map<String, Value>, k: &str| {
        m.get(k).and_then(Value::as_str).unwrap_or("").to_string()
    };
    let kind = s(ev, "type");
    let function_event = match flavor {
        Flavor::OpenAi => "response.output_item.done",
        Flavor::Qwen => "response.function_call_arguments.done",
    };
    match kind.as_str() {
        "response.output_text.delta" | "response.output_audio_transcript.delta" => {
            vec![LiveEvent::TranscriptOut(s(ev, "delta"))]
        }
        "response.output_audio.delta" => vec![LiveEvent::AudioOut(b64decode(&s(ev, "delta")))],
        "conversation.item.input_audio_transcription.delta" => vec![LiveEvent::TranscriptIn {
            text: s(ev, "delta"),
            is_final: false,
            last: None,
        }],
        "conversation.item.input_audio_transcription.completed" => {
            if let Some(id) = item_id(ev) {
                vec![LiveEvent::TranscriptItem {
                    text: s(ev, "transcript"),
                    is_final: true,
                    last: None,
                    item_id: Some(id),
                }]
            } else {
                vec![LiveEvent::TranscriptIn {
                    text: s(ev, "transcript"),
                    is_final: true,
                    last: None,
                }]
            }
        }
        "conversation.item.input_audio_transcription.failed" => {
            vec![LiveEvent::TranscriptFailed(item_id(ev))]
        }
        "input_audio_buffer.speech_started" => {
            if let Some(id) = item_id(ev) {
                vec![LiveEvent::SpeechItem(true, Some(id))]
            } else {
                vec![LiveEvent::Activity(true)]
            }
        }
        "input_audio_buffer.speech_stopped" => vec![LiveEvent::Activity(false)],
        k if k == function_event => {
            let call = if k == "response.output_item.done" {
                // The argument stream can end even when the call is interrupted.
                match ev.get("item").and_then(Value::as_object) {
                    Some(item)
                        if item.get("type").and_then(Value::as_str) == Some("function_call")
                            && item.get("status").and_then(Value::as_str) == Some("completed") =>
                    {
                        item
                    }
                    _ => return vec![],
                }
            } else {
                ev
            };
            let raw = call
                .get("arguments")
                .and_then(Value::as_str)
                .filter(|a| !a.is_empty())
                .unwrap_or("{}");
            let args = serde_json::from_str::<Value>(raw)
                .ok()
                .filter(Value::is_object)
                .unwrap_or_else(
                    || json!({"_raw": call.get("arguments").cloned().unwrap_or(Value::Null)}),
                );
            vec![LiveEvent::ToolCall {
                call_id: s(call, "call_id"),
                name: s(call, "name"),
                args,
            }]
        }
        "response.done" => {
            let mut out = vec![];
            let resp = ev.get("response").and_then(Value::as_object);
            if resp.and_then(|r| r.get("status")).and_then(Value::as_str) == Some("cancelled") {
                out.push(LiveEvent::Interrupted);
            }
            if let Some(Value::Object(u)) = resp.and_then(|r| r.get("usage")) {
                out.push(LiveEvent::Usage(usage_from(u)));
            }
            out.push(LiveEvent::TurnComplete);
            out
        }
        "error" => {
            let err = ev.get("error").and_then(Value::as_object);
            let text = err
                .and_then(|e| {
                    e.get("code")
                        .filter(|c| !c.is_null())
                        .or_else(|| e.get("message"))
                })
                .map(|v| v.as_str().map_or_else(|| v.to_string(), String::from))
                .unwrap_or_else(|| "error".into());
            vec![LiveEvent::Error(text)]
        }
        _ => vec![],
    }
}

#[derive(Default)]
struct State {
    images: Images,
    playback: Option<PlaybackMatch>,
    queued: std::collections::VecDeque<LiveEvent>,
    ended: bool,
    frames_sent: u64,
}

pub struct RealtimeBackend {
    flavor: Flavor,
    model: String,
    key: String,
    base_url: String,
    options: BackendOptions,
    /// OpenAI transcribes the user with this model (`transcribe`).
    transcribe: Option<&'static str>,
    t0: Instant,
    sink: tokio::sync::Mutex<Option<Sink>>,
    stream: tokio::sync::Mutex<Option<Stream>>,
    state: Mutex<State>,
}

impl RealtimeBackend {
    pub fn openai(
        model: &str,
        key: Option<String>,
        base_url: &str,
        options: BackendOptions,
    ) -> Result<RealtimeBackend, String> {
        let key = key.ok_or("no OpenAI API key (set OPENAI_API_KEY)")?;
        let base = if base_url.is_empty() {
            "https://api.openai.com/v1"
        } else {
            base_url
        };
        Ok(RealtimeBackend::make(
            Flavor::OpenAi,
            model,
            key,
            base,
            options,
            Some("gpt-4o-mini-transcribe"),
        ))
    }

    pub fn qwen(
        model: &str,
        key: Option<String>,
        base_url: &str,
        options: BackendOptions,
    ) -> Result<RealtimeBackend, String> {
        let key = key.ok_or("no DashScope API key (set DASHSCOPE_API_KEY)")?;
        let base = if base_url.is_empty() {
            QWEN_BASE_URL
        } else {
            base_url
        };
        Ok(RealtimeBackend::make(
            Flavor::Qwen,
            model,
            key,
            base,
            options,
            None,
        ))
    }

    fn make(
        flavor: Flavor,
        model: &str,
        key: String,
        base_url: &str,
        options: BackendOptions,
        transcribe: Option<&'static str>,
    ) -> RealtimeBackend {
        let playback = (options.speak && flavor == Flavor::OpenAi).then(PlaybackMatch::new);
        RealtimeBackend {
            flavor,
            model: model.into(),
            key,
            base_url: base_url.trim_end_matches('/').to_string(),
            options,
            transcribe,
            t0: Instant::now(),
            sink: tokio::sync::Mutex::new(None),
            stream: tokio::sync::Mutex::new(None),
            state: Mutex::new(State {
                images: Images::new(2),
                playback,
                ..State::default()
            }),
        }
    }

    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    pub fn url(&self) -> String {
        let base = ws::ws_scheme(&self.base_url);
        match self.flavor {
            Flavor::OpenAi => format!("{base}/realtime?model={}", quote(&self.model)),
            Flavor::Qwen => format!("{base}/realtime?model={}", self.model),
        }
    }

    /// `session_update`: instructions, tools, voice activity detection.
    pub fn session_update(&self, system: &str, tools: &[ToolSpec]) -> Value {
        let silence = self.options.silence_ms;
        match self.flavor {
            Flavor::OpenAi => {
                let mut audio_in = json!({
                    "format": {"type": "audio/pcm", "rate": 24000},
                    "turn_detection": {
                        "type": "server_vad",
                        "silence_duration_ms": silence,
                        "create_response": true,
                        "interrupt_response": true,
                    },
                });
                if self.options.speak {
                    // The server's own speech threshold (0.5) is kept: a higher
                    // one also misses a soft "stop" said over the reply.
                    audio_in["noise_reduction"] = json!({"type": "far_field"});
                }
                if let Some(t) = self.transcribe {
                    audio_in["transcription"] = json!({"model": t});
                }
                json!({"type": "session.update", "session": {
                    "type": "realtime",
                    "instructions": system,
                    "output_modalities": [if self.options.speak { "audio" } else { "text" }],
                    "audio": {"input": audio_in},
                    "tools": function_tools(tools),
                    "tool_choice": "auto",
                }})
            }
            Flavor::Qwen => {
                let mut session = json!({
                    "modalities": if self.options.speak { json!(["text", "audio"]) } else { json!(["text"]) },
                    "instructions": system,
                    "input_audio_format": "pcm16",
                    "turn_detection": {"type": "server_vad", "silence_duration_ms": silence},
                    "input_audio_transcription": {"model": "gummy-realtime-v1"},
                });
                if !tools.is_empty() {
                    session["tools"] = json!(function_tools(tools));
                }
                json!({"type": "session.update", "session": session})
            }
        }
    }

    fn scrub(&self, text: &str) -> String {
        crate::providers::redact::redact(text, std::slice::from_ref(&self.key))
    }

    async fn send(&self, payload: &Value) -> Result<(), String> {
        let mut sink = self.sink.lock().await;
        let Some(sink) = sink.as_mut() else {
            return Err("Realtime WebSocket is not connected".into());
        };
        sink.send(Message::Text(payload.to_string()))
            .await
            .map_err(|e| format!("Realtime send failed: {}", self.scrub(&e.to_string())))
    }

    pub fn frames_sent(&self) -> u64 {
        self.state.lock().unwrap().frames_sent
    }
}

impl Backend for RealtimeBackend {
    fn name(&self) -> String {
        match self.flavor {
            Flavor::OpenAi => format!("openai-realtime:{}", self.model),
            Flavor::Qwen => format!("qwen-realtime:{}", self.model),
        }
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    /// OpenAI: every image is a separate item billed on each reply.
    fn max_fps(&self) -> f64 {
        match self.flavor {
            Flavor::OpenAi => 0.5,
            Flavor::Qwen => 1.0,
        }
    }
    /// For about 2 s after an act, changed frames (mostly small crops) go
    /// out faster so the model sees the result.
    fn burst_fps(&self) -> f64 {
        match self.flavor {
            Flavor::OpenAi => 2.5,
            Flavor::Qwen => 1.0,
        }
    }
    fn audio_rate(&self) -> u32 {
        match self.flavor {
            Flavor::OpenAi => 24_000,
            Flavor::Qwen => 16_000,
        }
    }
    fn prefers_crops(&self) -> bool {
        self.flavor == Flavor::OpenAi && self.state.lock().unwrap().images.prefers_crops
    }
    fn late_user_transcripts(&self) -> bool {
        self.transcribe.is_some()
    }

    fn connect<'a>(
        &'a self,
        system: &'a str,
        tools: &'a [ToolSpec],
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let auth = format!("Bearer {}", self.key);
            let (sink, stream) = ws::open(&self.url(), &[("authorization", &auth)])
                .await
                .map_err(|e| self.scrub(&e))?;
            *self.sink.lock().await = Some(sink);
            *self.stream.lock().await = Some(stream);
            self.send(&self.session_update(system, tools)).await?;
            self.state.lock().unwrap().images.reset();
            Ok(())
        })
    }

    fn send_audio<'a>(&'a self, pcm: &'a [u8], rate: u32) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let mut chunk = resample_pcm16(pcm, rate, self.audio_rate());
            let now = self.now();
            if let Some(pb) = self.state.lock().unwrap().playback.as_mut() {
                chunk = pb.filter(&chunk, now);
            }
            let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &chunk);
            self.send(&json!({"type": "input_audio_buffer.append", "audio": data}))
                .await
        })
    }

    fn send_frame<'a>(
        &'a self,
        frame: &'a LiveFrame,
        note: &'a str,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            if self.flavor == Flavor::Qwen {
                self.send(&json!({"type": "input_image_buffer.append", "image": frame.b64()}))
                    .await?;
                self.state.lock().unwrap().frames_sent += 1;
                return Ok(true);
            }
            let Some(messages) = self.state.lock().unwrap().images.add(frame, note) else {
                return Ok(false);
            };
            for m in &messages {
                self.send(m).await?;
            }
            self.state.lock().unwrap().frames_sent += 1;
            Ok(true)
        })
    }

    fn send_text<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.send(&json!({"type": "conversation.item.create", "item": {
                "type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]}}))
            .await?;
            self.send(&json!({"type": "response.create"})).await
        })
    }

    fn send_tool_result<'a>(
        &'a self,
        call_id: &'a str,
        _name: &'a str,
        result: &'a Value,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.send(&tool_output(call_id, result)).await?;
            // A stopped tool must not start another spoken turn during teardown.
            if result.get("cancelled").and_then(Value::as_bool) != Some(true) {
                self.send(&json!({"type": "response.create"})).await?;
            }
            Ok(())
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
                let next = {
                    let mut stream = self.stream.lock().await;
                    match stream.as_mut() {
                        Some(stream) => stream.next().await,
                        None => None,
                    }
                };
                let msg = match next {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Binary(b))) => String::from_utf8_lossy(&b).into_owned(),
                    Some(Ok(Message::Close(f))) => {
                        let code = f.map_or(1005, |f| u16::from(f.code));
                        let mut s = self.state.lock().unwrap();
                        s.ended = true;
                        s.queued.extend([
                            LiveEvent::Error(format!("closed ({code})")),
                            LiveEvent::Closed,
                        ]);
                        continue;
                    }
                    Some(Ok(_)) => continue,
                    Some(Err(_)) | None => {
                        let mut s = self.state.lock().unwrap();
                        s.ended = true;
                        s.queued
                            .extend([LiveEvent::Error("closed (1006)".into()), LiveEvent::Closed]);
                        continue;
                    }
                };
                if let Ok(Value::Object(ev)) = serde_json::from_str::<Value>(&msg) {
                    let evs = events_for(self.flavor, &ev);
                    let now = self.now();
                    let mut s = self.state.lock().unwrap();
                    if let Some(pb) = s.playback.as_mut() {
                        for e in &evs {
                            match e {
                                LiveEvent::AudioOut(audio) => pb.append(audio, now),
                                LiveEvent::Interrupted => pb.clear(),
                                _ => {}
                            }
                        }
                    }
                    s.queued.extend(evs);
                }
            }
        })
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if let Some(pb) = self.state.lock().unwrap().playback.as_mut() {
                pb.clear();
            }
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

/// A tool's result as a `function_call_output` item.
pub fn tool_output(call_id: &str, result: &Value) -> Value {
    json!({"type": "conversation.item.create", "item": {
        "type": "function_call_output", "call_id": call_id, "output": result.to_string()}})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn backend(flavor: Flavor) -> RealtimeBackend {
        let base = match flavor {
            Flavor::OpenAi => "https://api.openai.com/v1",
            Flavor::Qwen => QWEN_BASE_URL,
        };
        RealtimeBackend::make(
            flavor,
            "gpt-realtime-2.1",
            "k".into(),
            base,
            BackendOptions::default(),
            match flavor {
                Flavor::OpenAi => Some("gpt-4o-mini-transcribe"),
                Flavor::Qwen => None,
            },
        )
    }

    fn tools() -> Vec<ToolSpec> {
        super::super::agent::tools()
    }

    #[test]
    fn the_session_update_has_tools_and_vad() {
        let b = backend(Flavor::OpenAi);
        let s = &b.session_update("sys", &tools())["session"];
        let names: Vec<&str> = s["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["act", "find", "check", "say", "draw", "task"]);
        assert_eq!(
            s["audio"]["input"]["turn_detection"]["interrupt_response"],
            true
        );
        assert_eq!(
            s["audio"]["input"]["transcription"]["model"],
            "gpt-4o-mini-transcribe"
        );
        assert_eq!(s["output_modalities"], json!(["text"]));
        assert!(b.max_fps() <= 1.0);
        let speaking = RealtimeBackend::make(
            Flavor::OpenAi,
            "m",
            "k".into(),
            "https://x.test/v1",
            BackendOptions {
                silence_ms: 300,
                speak: true,
            },
            None,
        );
        assert_eq!(
            speaking.session_update("", &[])["session"]["output_modalities"],
            json!(["audio"])
        );
        assert_eq!(
            b.url(),
            "wss://api.openai.com/v1/realtime?model=gpt-realtime-2.1"
        );
    }

    #[test]
    fn only_completed_function_calls_run() {
        let call = |id: &str, status: &str| {
            vec![
                json!({"type": "response.function_call_arguments.done", "call_id": id, "name": "say", "arguments": "{\"text\":\"hello\"}"}),
                json!({"type": "response.output_item.done", "item": {"type": "function_call", "status": status, "call_id": id, "name": "say", "arguments": "{\"text\":\"hello\"}"}}),
            ]
        };
        let mut msgs = call("c1", "completed");
        msgs.extend(call("c2", "incomplete"));
        msgs.push(json!({"type": "response.done", "response": {"status": "cancelled"}}));
        msgs.extend(call("c3", "completed"));
        msgs.push(json!({"type": "response.done", "response": {"status": "completed"}}));
        let got: Vec<LiveEvent> = msgs
            .into_iter()
            .flat_map(|m| events_for(Flavor::OpenAi, &obj(m)))
            .collect();
        let say = |id: &str| LiveEvent::ToolCall {
            call_id: id.into(),
            name: "say".into(),
            args: json!({"text": "hello"}),
        };
        assert_eq!(
            got,
            vec![
                say("c1"),
                LiveEvent::Interrupted,
                LiveEvent::TurnComplete,
                say("c3"),
                LiveEvent::TurnComplete
            ]
        );
    }

    #[test]
    fn qwen_dispatches_on_arguments_done() {
        let ev = json!({"type": "response.function_call_arguments.done", "call_id": "c1", "name": "say", "arguments": "{\"text\":\"hi\"}"});
        assert_eq!(
            events_for(Flavor::Qwen, &obj(ev)),
            vec![LiveEvent::ToolCall {
                call_id: "c1".into(),
                name: "say".into(),
                args: json!({"text": "hi"})
            }]
        );
        let b = backend(Flavor::Qwen);
        let s = &b.session_update("sys", &tools())["session"];
        assert_eq!(s["input_audio_format"], "pcm16");
        assert_eq!((b.audio_rate(), b.prefers_crops()), (16_000, false));
        assert!(
            b.url()
                .starts_with("wss://dashscope-intl.aliyuncs.com/api-ws/v1/realtime?model=")
        );
    }

    #[test]
    fn transcripts_voice_and_errors() {
        let got: Vec<LiveEvent> = [
            json!({"type": "input_audio_buffer.speech_started"}),
            json!({"type": "conversation.item.input_audio_transcription.delta", "delta": "sea"}),
            json!({"type": "conversation.item.input_audio_transcription.completed", "transcript": "search"}),
            json!({"type": "input_audio_buffer.speech_stopped"}),
            json!({"type": "response.output_audio_transcript.delta", "delta": "On it"}),
            json!({"type": "response.output_audio.delta", "delta": "AQI="}),
            json!({"type": "response.function_call_arguments.done", "call_id": "x", "name": "say", "arguments": "{}"}),
            json!({"type": "response.output_item.done", "item": {"type": "function_call", "status": "completed", "call_id": "b", "name": "act", "arguments": "not json"}}),
            json!({"type": "response.done", "response": {"status": "completed", "usage": {"input_token_details": {"audio_tokens": 10, "image_tokens": 5}, "output_token_details": {"text_tokens": 3}}}}),
            json!({"type": "error", "error": {"code": "rate_limit_exceeded", "message": "slow down"}}),
        ]
        .into_iter()
        .flat_map(|m| events_for(Flavor::OpenAi, &obj(m)))
        .collect();
        assert_eq!(
            got,
            vec![
                LiveEvent::Activity(true),
                LiveEvent::TranscriptIn {
                    text: "sea".into(),
                    is_final: false,
                    last: None,
                },
                LiveEvent::TranscriptIn {
                    text: "search".into(),
                    is_final: true,
                    last: None,
                },
                LiveEvent::Activity(false),
                LiveEvent::TranscriptOut("On it".into()),
                LiveEvent::AudioOut(vec![1, 2]),
                LiveEvent::ToolCall {
                    call_id: "b".into(),
                    name: "act".into(),
                    args: json!({"_raw": "not json"})
                },
                LiveEvent::Usage(Usage {
                    in_audio: 10,
                    in_image: 5,
                    out_text: 3,
                    ..Usage::default()
                }),
                LiveEvent::TurnComplete,
                LiveEvent::Error("rate_limit_exceeded".into()),
            ]
        );
        let item_events: Vec<LiveEvent> = [
            json!({"type": "input_audio_buffer.speech_started", "item_id": "it-1"}),
            json!({"type": "conversation.item.input_audio_transcription.completed", "item_id": "it-1", "transcript": "open"}),
            json!({"type": "conversation.item.input_audio_transcription.failed", "item_id": "it-2"}),
        ]
        .into_iter()
        .flat_map(|m| events_for(Flavor::OpenAi, &obj(m)))
        .collect();
        assert_eq!(
            item_events,
            vec![
                LiveEvent::SpeechItem(true, Some("it-1".into())),
                LiveEvent::TranscriptItem {
                    text: "open".into(),
                    is_final: true,
                    last: None,
                    item_id: Some("it-1".into()),
                },
                LiveEvent::TranscriptFailed(Some("it-2".into())),
            ]
        );
        let u = usage_from(&obj(json!({"input_tokens": 7, "output_tokens": 2})));
        assert_eq!((u.in_text, u.out_text), (7, 2));
    }

    #[test]
    fn tool_results_are_function_call_outputs() {
        assert_eq!(
            tool_output("c1", &json!({"ok": true})),
            json!({"type": "conversation.item.create", "item": {"type": "function_call_output", "call_id": "c1", "output": "{\"ok\":true}"}})
        );
    }

    fn frame(seq: u64, crop: bool) -> LiveFrame {
        LiveFrame {
            jpeg: vec![seq as u8],
            width: 10,
            height: 10,
            seq,
            t: 0.0,
            crop: crop.then_some([0, 0, 2, 2]),
        }
    }

    #[test]
    fn crops_cannot_outlive_their_screen() {
        let mut images = Images::new(2);
        images.reset();
        assert!(images.add(&frame(1, false), "").is_some());
        assert!(images.add(&frame(2, true), "update").is_some());
        assert!(images.add(&frame(3, true), "update").is_none());
        images.reset(); // a new connection
        assert!(images.add(&frame(4, true), "update").is_none());
        let first = images.add(&frame(5, false), "").unwrap();
        // No delete names an image from the old conversation.
        assert_eq!(first.len(), 1);
    }

    #[test]
    fn spoken_openai_enables_far_field_and_playback_matching() {
        let silent = RealtimeBackend::make(
            Flavor::OpenAi,
            "gpt-realtime-2.1",
            "k".into(),
            "https://x.test/v1",
            BackendOptions {
                silence_ms: 300,
                speak: false,
            },
            None,
        );
        assert!(silent.state.lock().unwrap().playback.is_none());
        let silent_in = &silent.session_update("", &[])["session"]["audio"]["input"];
        assert!(silent_in.get("noise_reduction").is_none());

        let speaking = RealtimeBackend::make(
            Flavor::OpenAi,
            "gpt-realtime-2.1",
            "k".into(),
            "https://x.test/v1",
            BackendOptions {
                silence_ms: 300,
                speak: true,
            },
            None,
        );
        assert!(speaking.state.lock().unwrap().playback.is_some());
        let audio_in = &speaking.session_update("", &[])["session"]["audio"]["input"];
        assert_eq!(audio_in["noise_reduction"], json!({"type": "far_field"}));
        assert!(audio_in["turn_detection"].get("threshold").is_none());
        assert_eq!(audio_in["turn_detection"]["interrupt_response"], true);
        assert_eq!(audio_in["turn_detection"]["create_response"], true);

        let qwen_speaking = RealtimeBackend::make(
            Flavor::Qwen,
            "qwen3.8-omni-flash-realtime",
            "k".into(),
            QWEN_BASE_URL,
            BackendOptions {
                silence_ms: 300,
                speak: true,
            },
            None,
        );
        assert!(qwen_speaking.state.lock().unwrap().playback.is_none());
    }
}
