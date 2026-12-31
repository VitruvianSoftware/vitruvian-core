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

//! A scripted live backend for tests and offline benches: no network
//! (Freefall's `live/fake.py`).
//!
//! From the outside it behaves like a realtime model: it listens to the
//! audio it is sent (an energy check), and when an utterance ends
//! (`silence_ms` of quiet after speech) it waits `think` and calls the next
//! scripted tools. Everything around it is real: the audio path, frame
//! pacing, tools, the AX resolver, the safety gate, the client.
//!
//! `fake:fixture` (the default) is Freefall's FixtureApp request: search for
//! Jev, then open the second result. `fake:fail` never connects (it falls
//! back to `fake:fixture`, as a Gemini model out of quota falls back).

use std::any::Any;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::speech::voiced;
use super::{Backend, BoxFuture, LiveEvent, LiveFrame, ToolSpec, Usage};

/// One scripted reply: the tools called, in order.
pub type Reply = Vec<(String, Value)>;

/// `FIXTURE_SCRIPT`.
pub fn fixture_script() -> Vec<Reply> {
    vec![
        vec![(
            "act".into(),
            json!({"lines": ["click @\"search field\"", "type \"Jev\"", "press enter"]}),
        )],
        vec![
            ("act".into(), json!({"lines": ["click @\"second result\""]})),
            (
                "check".into(),
                json!({"question": "Is the second result opened?"}),
            ),
        ],
    ]
}

#[derive(Default)]
struct State {
    script: Vec<Reply>,
    frames_sent: u64,
    results: Vec<(String, Value)>,
    texts: Vec<String>,
    system: String,
    tools: Vec<String>,
    speaking: bool,
    quiet_s: f64,
    utterance: usize,
    calls: u64,
}

pub struct FakeBackend {
    model: String,
    silence_s: f64,
    think: Duration,
    full_duplex: bool,
    late_user_transcripts: bool,
    tx: mpsc::UnboundedSender<LiveEvent>,
    rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<LiveEvent>>,
    state: Mutex<State>,
}

impl FakeBackend {
    /// `fake:<model>` with the fixture script.
    pub fn new(model: &str, silence_ms: u32) -> FakeBackend {
        let (tx, rx) = mpsc::unbounded_channel();
        let model = if model.is_empty() { "fixture" } else { model };
        FakeBackend {
            model: model.into(),
            silence_s: f64::from(silence_ms) / 1000.0,
            think: Duration::ZERO,
            full_duplex: false,
            late_user_transcripts: false,
            tx,
            rx: tokio::sync::Mutex::new(rx),
            state: Mutex::new(State {
                script: fixture_script(),
                ..State::default()
            }),
        }
    }

    /// The replies it gives, one per utterance.
    pub fn with_script(self, script: Vec<Reply>) -> FakeBackend {
        self.state.lock().unwrap().script = script;
        self
    }

    /// A full-duplex model: no `interrupted`, no cancelled calls of its own.
    pub fn duplex(mut self) -> FakeBackend {
        self.full_duplex = true;
        self
    }

    /// Behave like OpenAI Realtime input transcription for verdict wait tests.
    pub fn late_transcripts(mut self) -> FakeBackend {
        self.late_user_transcripts = true;
        self
    }

    pub fn thinking(mut self, think: Duration) -> FakeBackend {
        self.think = think;
        self
    }

    /// What the model "says": an event as if the provider sent it.
    pub fn push(&self, ev: LiveEvent) {
        let _ = self.tx.send(ev);
    }

    /// The tool results it was sent, in order: (tool, result).
    pub fn results(&self) -> Vec<(String, Value)> {
        self.state.lock().unwrap().results.clone()
    }

    /// The text turns it was sent (delegated task notes).
    pub fn texts(&self) -> Vec<String> {
        self.state.lock().unwrap().texts.clone()
    }

    pub fn frames_sent(&self) -> u64 {
        self.state.lock().unwrap().frames_sent
    }

    /// The system prompt and tool names it was connected with.
    pub fn connected_with(&self) -> (String, Vec<String>) {
        let s = self.state.lock().unwrap();
        (s.system.clone(), s.tools.clone())
    }
}

impl Backend for FakeBackend {
    fn name(&self) -> String {
        format!("fake:{}", self.model)
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    fn max_fps(&self) -> f64 {
        1.0
    }
    fn burst_fps(&self) -> f64 {
        2.5
    }
    fn audio_rate(&self) -> u32 {
        24_000
    }
    fn prefers_crops(&self) -> bool {
        false
    }
    fn full_duplex(&self) -> bool {
        self.full_duplex
    }
    fn late_user_transcripts(&self) -> bool {
        self.late_user_transcripts
    }

    fn connect<'a>(
        &'a self,
        system: &'a str,
        tools: &'a [ToolSpec],
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            if self.model == "fail" {
                return Err("fake:fail does not connect (an offline test model)".into());
            }
            let mut s = self.state.lock().unwrap();
            s.system = system.into();
            s.tools = tools.iter().map(|t| t.name.to_string()).collect();
            Ok(())
        })
    }

    fn send_audio<'a>(&'a self, pcm: &'a [u8], rate: u32) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let dur = pcm.len() as f64 / 2.0 / f64::from(rate.max(1));
            let reply = {
                let mut s = self.state.lock().unwrap();
                if voiced(pcm) {
                    if !s.speaking {
                        s.speaking = true;
                        self.push(LiveEvent::Activity(true));
                    }
                    s.quiet_s = 0.0;
                    return Ok(());
                }
                if !s.speaking {
                    return Ok(());
                }
                s.quiet_s += dur;
                if s.quiet_s < self.silence_s {
                    return Ok(());
                }
                s.speaking = false;
                self.push(LiveEvent::Activity(false));
                self.push(LiveEvent::TranscriptIn {
                    text: format!("(utterance {})", s.utterance + 1),
                    is_final: true,
                    last: None,
                });
                let reply = s.script.get(s.utterance).cloned();
                s.utterance += 1;
                reply.map(|r| {
                    let first = s.calls;
                    s.calls += r.len() as u64;
                    (r, first)
                })
            };
            if let Some((calls, first)) = reply {
                let tx = self.tx.clone();
                let think = self.think;
                tokio::spawn(async move {
                    if !think.is_zero() {
                        tokio::time::sleep(think).await;
                    }
                    for (n, (name, args)) in calls.into_iter().enumerate() {
                        let _ = tx.send(LiveEvent::ToolCall {
                            call_id: format!("call_{}", first + n as u64 + 1),
                            name,
                            args,
                        });
                    }
                    let _ = tx.send(LiveEvent::TurnComplete);
                });
            }
            Ok(())
        })
    }

    fn send_frame<'a>(
        &'a self,
        _frame: &'a LiveFrame,
        _note: &'a str,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            self.state.lock().unwrap().frames_sent += 1;
            Ok(true)
        })
    }

    fn send_text<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.state.lock().unwrap().texts.push(text.into());
            self.push(LiveEvent::TranscriptOut("ok".into()));
            self.push(LiveEvent::TurnComplete);
            Ok(())
        })
    }

    fn send_tool_result<'a>(
        &'a self,
        _call_id: &'a str,
        name: &'a str,
        result: &'a Value,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.state
                .lock()
                .unwrap()
                .results
                .push((name.into(), result.clone()));
            self.push(LiveEvent::Usage(Usage::default()));
            Ok(())
        })
    }

    fn next_event(&self) -> BoxFuture<'_, LiveEvent> {
        Box::pin(async move {
            let mut rx = self.rx.lock().await;
            rx.recv().await.unwrap_or(LiveEvent::Closed)
        })
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.push(LiveEvent::Closed);
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
