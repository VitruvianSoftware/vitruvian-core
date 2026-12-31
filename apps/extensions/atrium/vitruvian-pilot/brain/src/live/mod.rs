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

//! Live mode: one always-on realtime session (voice and screen) that acts
//! through Vitruvian Pilot's command lines (Freefall's `freefall/live/`).
//!
//! ```text
//!     mic PCM ──────────────┐
//!     screen frames (≤fps) ─┼─> Backend (Gemini Live / OpenAI Realtime / Qwen / fake)
//!                           │         │ tool calls          │ transcripts, voice
//!                           │         v                     v
//!                           │   act / find / check / say / draw / task -> the client
//!                           │     │      │      │            └─ delegate -> the planner
//!                           │     │      │      └─ the session's decider
//!                           │     │      └─ Resolver: the client's AX table -> a grounding model
//!                           │     └─ the session's act path -> safety gate -> computer.commands
//! ```
//!
//! A backend is one persistent realtime session with a multimodal model:
//! microphone audio and screen frames go in continuously, and events come
//! out (transcripts, voice, function calls, barge-in, usage). The
//! [`agent::LiveAgent`] turns the function calls into command lines that go
//! through the same parser, safety gate and mode as a typed task.
//!
//! Ported: the fake backend (offline, scripted), Gemini Live
//! (`gemini-live:<model>`, BidiGenerateContent over a WebSocket, with
//! context compression and session resumption), Gemini Live Duplex
//! (`gemini-duplex:<model>`, full-duplex Live Interactions API over a
//! WebSocket with continuous zero-PCM keepalive and reconnection), OpenAI
//! Realtime (`openai-realtime:<model>`) and Qwen Omni (`qwen:<model>`,
//! experimental as in Freefall).

pub mod agent;
pub mod duplex;
pub mod echo;
pub mod fake;
pub mod gemini;
pub mod openai;
pub mod resolve;
pub mod speech;
mod ws;

use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use base64::Engine as _;
use serde_json::Value;

use crate::frame::Frame;
use crate::providers::Env;

/// A boxed future, so backends can live behind `dyn Backend`.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What a live session asks for when the client names no model and the
/// brain names none either (`DEFAULT_LIVE`). Pilot never falls back to it on
/// its own: Live is off unless a provider is configured.
pub const DEFAULT_LIVE: &str = "gemini-live:gemini-live-1";

/// Vendors a live spec may name, and the backend each one is.
const LIVE_VENDORS: &[(&str, &str)] = &[
    ("gemini-live", "gemini"),
    ("gemini", "gemini"),
    ("gemini-duplex", "interactions"),
    ("openai-realtime", "openai"),
    ("realtime", "openai"),
    ("openai", "openai"),
    ("qwen", "qwen"),
    ("qwen-omni", "qwen"),
    ("dashscope", "qwen"),
    ("fake", "fake"),
];

/// When the chosen Live model cannot connect (quota, model not served), the
/// brain tries the next one from the same company and protocol family. Never
/// another company: the app named this one to the user before Live started.
/// The offline fake falls back as Gemini does, so the path runs offline.
const FALLBACKS: &[((&str, &str), &[&str])] = &[
    (("gemini", "gemini-live-1"), &["gemini-live:gemini-4-live"]),
    (
        ("interactions", "gemini-live-duplex-1"),
        &["gemini-live:gemini-live-1", "gemini-live:gemini-4-live"],
    ),
    (("fake", "fail"), &["fake:fixture"]),
];

/// `split_spec`: the vendor (lower case) and the model, both trimmed.
pub fn split_spec(spec: &str) -> (String, String) {
    match spec.split_once(':') {
        Some((v, m)) => (v.trim().to_lowercase(), m.trim().to_string()),
        None => (spec.trim().to_lowercase(), String::new()),
    }
}

fn backend_kind(vendor: &str) -> Option<&'static str> {
    LIVE_VENDORS
        .iter()
        .find(|(v, _)| *v == vendor)
        .map(|(_, k)| *k)
}

/// `fallbacks`: the specs to try, in order, after `spec` fails to connect.
pub fn fallbacks(spec: &str) -> Vec<String> {
    let (vendor, model) = split_spec(spec);
    let kind = backend_kind(&vendor).unwrap_or("");
    FALLBACKS
        .iter()
        .find(|((k, m), _)| *k == kind && *m == model)
        .map(|(_, alts)| alts.iter().map(|a| a.to_string()).collect())
        .unwrap_or_default()
}

/// How a backend is made (`make_backend`'s keyword arguments).
#[derive(Debug, Clone, Copy)]
pub struct BackendOptions {
    /// End-of-speech silence before the model answers (`live_silence_ms`).
    pub silence_ms: u32,
    /// The client asked to hear the model's voice.
    pub speak: bool,
}

impl Default for BackendOptions {
    fn default() -> BackendOptions {
        BackendOptions {
            silence_ms: 300,
            speak: false,
        }
    }
}

/// `make_backend`: the backend a spec names, its key read from `env` (never
/// logged). Err says why in words the user can act on.
pub fn make_backend(
    spec: &str,
    env: &Env,
    options: BackendOptions,
) -> Result<Arc<dyn Backend>, String> {
    let spec = if spec.trim().is_empty() {
        DEFAULT_LIVE
    } else {
        spec
    };
    let (vendor, model) = split_spec(spec);
    let Some(kind) = backend_kind(&vendor) else {
        let mut known: Vec<&str> = LIVE_VENDORS.iter().map(|(v, _)| *v).collect();
        known.sort_unstable();
        return Err(format!(
            "unknown live provider {}; known: {}",
            freefall_pycompat::text::repr(&vendor),
            known.join(", ")
        ));
    };
    match kind {
        "fake" => Ok(Arc::new(fake::FakeBackend::new(&model, options.silence_ms))),
        "gemini" => Ok(Arc::new(gemini::GeminiBackend::new(
            if model.is_empty() {
                "gemini-live-1"
            } else {
                &model
            },
            env.api_key("gemini"),
            &env.base_url("gemini")?,
            options.silence_ms,
        )?)),
        "openai" => Ok(Arc::new(openai::RealtimeBackend::openai(
            if model.is_empty() {
                "gpt-realtime-2.1"
            } else {
                &model
            },
            env.api_key("openai"),
            &env.base_url("openai")?,
            options,
        )?)),
        "qwen" => Ok(Arc::new(openai::RealtimeBackend::qwen(
            if model.is_empty() {
                "qwen3.8-omni-flash-realtime"
            } else {
                &model
            },
            env.api_key("dashscope"),
            &env.base_url("dashscope")?,
            options,
        )?)),
        "interactions" => Ok(Arc::new(duplex::GeminiDuplexBackend::new(
            if model.is_empty() {
                duplex::DEFAULT_MODEL
            } else {
                &model
            },
            env.api_key("gemini"),
            &env.base_url("gemini")?,
            env.get("FREEFALL_DUPLEX_VOICE"),
            env.get("FREEFALL_DUPLEX_THINKING_LEVEL"),
        )?)),
        _ => Err(format!(
            "unknown live provider {}",
            freefall_pycompat::text::repr(&vendor)
        )),
    }
}

/// What the brain lets Live use: its own provider (Live is off without one,
/// unless the app that started the brain names one), a grounding model for
/// targets the AX table does not name, and where keys come from.
#[derive(Clone)]
pub struct LiveSettings {
    /// The brain's own Live provider (`--live SPEC` / `FREEFALL_LIVE`): what
    /// a `live.start` without a provider uses, and the only one a client
    /// other than the app may pick. None: off.
    pub provider: Option<String>,
    /// A vision model that finds what the AX table does not name
    /// (`--grounder SPEC` / `FREEFALL_GROUNDER`). None: AX only.
    pub grounder: Option<String>,
    /// End-of-speech silence before the model answers
    /// (`FREEFALL_LIVE_SILENCE_MS`, 300 by default).
    pub silence_ms: u32,
    /// Where keys and base URLs are read (the brain's environment). Never
    /// logged.
    pub env: Env,
}

impl Default for LiveSettings {
    fn default() -> LiveSettings {
        LiveSettings {
            provider: None,
            grounder: None,
            silence_ms: 300,
            env: Env::default(),
        }
    }
}

/// A spec setting as given: None when unset, blank or off ("off", "none",
/// "0", "false").
pub fn setting(raw: Option<&str>) -> Option<String> {
    let v = raw?.trim();
    let off =
        v.is_empty() || ["off", "none", "0", "false", "no"].contains(&v.to_lowercase().as_str());
    (!off).then(|| v.to_string())
}

/// One function a live model may call: its name, what it does, and its
/// arguments as a JSON schema (`ToolSpec`).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: String,
    pub parameters: Value,
}

/// One thing that happened in the live session (`LiveEvent`).
#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    /// What the user said, as heard so far; `is_final` once the utterance ends.
    /// `last` carries the last non-empty piece for backends (Gemini) that
    /// accumulate pieces into the full utterance on `is_final`.
    TranscriptIn {
        text: String,
        is_final: bool,
        last: Option<String>,
    },
    /// User speech transcript tied to a conversation `item_id` (OpenAI Realtime).
    TranscriptItem {
        text: String,
        is_final: bool,
        last: Option<String>,
        item_id: Option<String>,
    },
    /// No final transcript is coming for a speech (transcription failed).
    TranscriptFailed(Option<String>),
    /// More of the agent's reply, as text.
    TranscriptOut(String),
    /// The agent's voice: PCM16 mono at 24 kHz.
    AudioOut(Vec<u8>),
    ToolCall {
        call_id: String,
        name: String,
        args: Value,
    },
    /// The provider cancelled these calls (the user talked over them).
    ToolCancel(Vec<String>),
    /// The agent's reply was cut off (barge-in).
    Interrupted,
    /// The user started (true) or stopped (false) talking.
    Activity(bool),
    /// User speech start/stop tied to a conversation `item_id`.
    SpeechItem(bool, Option<String>),
    TurnComplete,
    Usage(Usage),
    Error(String),
    /// The session is over; nothing follows.
    Closed,
}

/// Token counts by modality, summed over a session (`Usage`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub in_text: u64,
    pub in_audio: u64,
    pub in_image: u64,
    pub out_text: u64,
    pub out_audio: u64,
}

/// $ per 1M tokens (paid tier, 2026-12-14), as Freefall's `PRICES`:
/// in_text, in_audio, in_image, out_text, out_audio.
pub const PRICES: &[(&str, [f64; 5])] = &[
    ("gemini-live-1", [0.75, 3.00, 1.00, 4.50, 12.00]),
    ("gemini-4-live", [0.75, 3.00, 1.00, 4.50, 12.00]),
    ("gemini-live-duplex-1", [1.50, 0.0, 0.0, 7.50, 0.0]),
    ("gpt-realtime-2.1", [4.00, 32.00, 5.00, 24.00, 64.00]),
    ("gpt-realtime-2.1-mini", [0.60, 10.00, 0.80, 2.40, 20.00]),
    (
        "qwen3.8-omni-flash-realtime",
        [0.23, 0.93, 0.23, 0.70, 1.87],
    ),
    ("gemini-3.5-flash-lite", [0.30, 0.30, 0.30, 2.50, 2.50]),
    ("gemini-3.1-flash-lite", [0.25, 0.50, 0.25, 1.50, 1.50]),
    ("gpt-6-luna", [0.10, 0.10, 0.10, 0.50, 0.50]),
];

/// $ per session minute for models billed by time (`PER_MINUTE`).
pub const PER_MINUTE: &[(&str, f64)] = &[("gemini-live-duplex-1", 0.105)];

/// `PER_MINUTE.get(model, 0.0)`.
pub fn per_minute(model: &str) -> f64 {
    PER_MINUTE
        .iter()
        .find(|(m, _)| *m == model)
        .map_or(0.0, |(_, p)| *p)
}

impl Usage {
    pub fn add(&mut self, other: &Usage) {
        self.in_text += other.in_text;
        self.in_audio += other.in_audio;
        self.in_image += other.in_image;
        self.out_text += other.out_text;
        self.out_audio += other.out_audio;
    }

    fn counts(&self) -> [u64; 5] {
        [
            self.in_text,
            self.in_audio,
            self.in_image,
            self.out_text,
            self.out_audio,
        ]
    }

    /// What these tokens cost on `model`, in dollars (0 for an unknown model).
    pub fn cost(&self, model: &str) -> f64 {
        let Some((_, p)) = PRICES.iter().find(|(m, _)| *m == model) else {
            return 0.0;
        };
        self.counts()
            .iter()
            .zip(p)
            .map(|(n, price)| *n as f64 * price)
            .sum::<f64>()
            / 1e6
    }

    pub fn total(&self) -> u64 {
        self.counts().iter().sum()
    }

    pub fn as_json(&self) -> Value {
        serde_json::json!({
            "in_text": self.in_text, "in_audio": self.in_audio, "in_image": self.in_image,
            "out_text": self.out_text, "out_audio": self.out_audio,
        })
    }
}

/// A screen image for the live model: a whole frame, or (`crop`) only the
/// region of it that changed (x, y, w, h in the frame's pixels).
#[derive(Debug, Clone, PartialEq)]
pub struct LiveFrame {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub seq: u64,
    pub t: f64,
    pub crop: Option<[u32; 4]>,
}

impl LiveFrame {
    pub fn whole(f: &Frame) -> LiveFrame {
        LiveFrame {
            jpeg: f.jpeg.clone(),
            width: f.width,
            height: f.height,
            seq: f.seq,
            t: f.t,
            crop: None,
        }
    }

    pub fn b64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.jpeg)
    }

    pub fn data_url(&self) -> String {
        format!("data:image/jpeg;base64,{}", self.b64())
    }
}

/// One persistent realtime session with a multimodal model (`LiveBackend`).
///
/// Every method takes `&self`: the session's pumps (audio, frames, tool
/// replies) send while its event loop reads, as Freefall's tasks do.
pub trait Backend: Send + Sync + 'static {
    /// "gemini-live:gemini-live-1".
    fn name(&self) -> String;
    fn model(&self) -> String;
    /// Frames per second the provider accepts.
    fn max_fps(&self) -> f64;
    /// Changed frames per second for a moment after an act (never above
    /// what the provider accepts).
    fn burst_fps(&self) -> f64 {
        self.max_fps()
    }
    /// The PCM16 rate the provider wants (audio is resampled to it).
    fn audio_rate(&self) -> u32;
    /// Each image is a separate, costly item: send changed regions.
    fn prefers_crops(&self) -> bool;
    /// The model talks and listens at once and sends no `interrupted`: the
    /// agent handles barge-in and spoken stops itself.
    fn full_duplex(&self) -> bool {
        false
    }
    /// Final user transcripts come on their own schedule, often after a reply's
    /// tool calls, so LiveAgent holds acting calls briefly to judge echoes.
    fn late_user_transcripts(&self) -> bool {
        false
    }
    /// Seconds since the brain last sent anything (keepalive frames).
    fn idle_s(&self) -> f64 {
        0.0
    }
    fn connect<'a>(
        &'a self,
        system: &'a str,
        tools: &'a [ToolSpec],
    ) -> BoxFuture<'a, Result<(), String>>;
    fn send_audio<'a>(&'a self, pcm: &'a [u8], rate: u32) -> BoxFuture<'a, Result<(), String>>;
    /// Ok(false): the frame was not sent (rate cap, a crop without its screen).
    fn send_frame<'a>(
        &'a self,
        frame: &'a LiveFrame,
        note: &'a str,
    ) -> BoxFuture<'a, Result<bool, String>>;
    fn send_text<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), String>>;
    fn send_tool_result<'a>(
        &'a self,
        call_id: &'a str,
        name: &'a str,
        result: &'a Value,
    ) -> BoxFuture<'a, Result<(), String>>;
    /// The next event; `Closed` once the session is over, and again after.
    fn next_event(&self) -> BoxFuture<'_, LiveEvent>;
    fn close(&self) -> BoxFuture<'_, ()>;
    fn as_any(&self) -> &dyn Any;
}

/// Base64 that never fails the session: bad data is no audio.
pub(crate) fn b64decode(text: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_off_as_off() {
        assert_eq!(setting(None), None);
        for off in ["", " ", "off", "None", "0", "false"] {
            assert_eq!(setting(Some(off)), None, "{off:?}");
        }
        assert_eq!(
            setting(Some(" fake:fixture ")).as_deref(),
            Some("fake:fixture")
        );
    }

    #[test]
    fn specs_name_their_backends() {
        let env = Env::default();
        let fake = make_backend("fake:fixture", &env, BackendOptions::default()).unwrap();
        assert_eq!(fake.name(), "fake:fixture");
        let err = make_backend("nope:x", &env, BackendOptions::default())
            .err()
            .unwrap();
        assert!(err.contains("unknown live provider"), "{err}");
        let err = make_backend(
            "gemini-duplex:gemini-live-duplex-1",
            &env,
            BackendOptions::default(),
        )
        .err()
        .unwrap();
        assert!(err.contains("GEMINI_API_KEY"), "{err}");
    }

    #[test]
    fn a_missing_key_says_which_variable() {
        let env = Env::default();
        let err = make_backend("gemini-live:gemini-4-live", &env, BackendOptions::default())
            .err()
            .unwrap();
        assert!(err.contains("GEMINI_API_KEY"), "{err}");
        let err = make_backend(
            "openai-realtime:gpt-realtime-2.1",
            &env,
            BackendOptions::default(),
        )
        .err()
        .unwrap();
        assert!(err.contains("OPENAI_API_KEY"), "{err}");
        let err = make_backend("qwen:", &env, BackendOptions::default())
            .err()
            .unwrap();
        assert!(err.contains("DASHSCOPE_API_KEY"), "{err}");
    }

    #[test]
    fn a_key_makes_the_backend_without_connecting() {
        let env = Env([
            ("GEMINI_API_KEY".to_string(), "g-key".to_string()),
            ("OPENAI_API_KEY".to_string(), "o-key".to_string()),
        ]
        .into());
        let g = make_backend("gemini-live:", &env, BackendOptions::default()).unwrap();
        assert_eq!(g.name(), "gemini-live:gemini-live-1");
        assert_eq!((g.max_fps(), g.audio_rate()), (1.0, 16_000));
        assert!(!g.full_duplex());
        let d = make_backend("gemini-duplex:", &env, BackendOptions::default()).unwrap();
        assert_eq!(d.name(), "gemini-duplex:gemini-live-duplex-1");
        assert_eq!((d.max_fps(), d.audio_rate()), (1.0, 16_000));
        assert!(d.full_duplex());
        let o = make_backend("openai-realtime:", &env, BackendOptions::default()).unwrap();
        assert_eq!(o.name(), "openai-realtime:gpt-realtime-2.1");
        assert!(o.max_fps() <= 1.0 && o.audio_rate() == 24_000);
    }

    #[test]
    fn fallbacks_stay_with_the_same_company() {
        assert_eq!(
            fallbacks("gemini-live:gemini-live-1"),
            ["gemini-live:gemini-4-live"]
        );
        assert_eq!(
            fallbacks("gemini:gemini-live-1"),
            ["gemini-live:gemini-4-live"]
        );
        assert_eq!(
            fallbacks("gemini-duplex:gemini-live-duplex-1")[0],
            "gemini-live:gemini-live-1"
        );
        assert!(fallbacks("openai-realtime:gpt-realtime-2.1").is_empty());
        for (_, alts) in FALLBACKS {
            let (vendor, _) = split_spec(alts[0]);
            assert!(vendor.starts_with("gemini") || vendor == "fake");
        }
    }

    #[test]
    fn usage_costs_by_modality() {
        let u = Usage {
            in_audio: 1000,
            in_image: 2000,
            in_text: 500,
            out_text: 50,
            out_audio: 0,
        };
        let want = (1000.0 * 3.0 + 2000.0 * 1.0 + 500.0 * 0.75 + 50.0 * 4.5) / 1e6;
        assert!((u.cost("gemini-4-live") - want).abs() < 1e-12);
        assert_eq!(Usage::default().cost("unknown-model"), 0.0);
        assert_eq!(u.total(), 3550);
    }
}
