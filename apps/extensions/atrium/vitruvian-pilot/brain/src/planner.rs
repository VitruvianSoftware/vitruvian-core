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

//! The planner: the model that writes one command per line.
//!
//! The reply streams: each chunk reaches the session as the model writes it,
//! so a line runs as soon as it is complete, as in Python. Here are
//! Freefall's scripted models, `fake:demo` (the first run's dry run) and
//! `fake:script` (one scripted reply per turn); the real models are in
//! [`crate::providers`].

use std::sync::Mutex;

use crate::frame::Frame;
pub use crate::stream_guard::Chunk;
use crate::stream_guard::StreamGuard;

/// Freefall's fake provider hands its reply over in pieces this long.
pub const FAKE_CHUNK: usize = 7;

/// One chat message. Images travel beside the messages, as in Python.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: &'static str,
    pub content: String,
}

/// What the planner is sent for one turn.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelCall {
    pub messages: Vec<Message>,
    pub images: Vec<Frame>,
}

/// Writes the command lines for a turn.
pub trait Planner: Send + Sync {
    /// The provider string the session reports in `session.created`, and
    /// names in "Model call failed (...)".
    fn provider(&self) -> &str;
    /// How the model writes X Y (`commands.coordinate_space`): "pixels" in
    /// the screenshot, or "norm1000" on a 0-1000 grid over it.
    fn coordinate_space(&self) -> &str {
        "pixels"
    }
    /// The planner's reply for one turn as it arrives: each chunk goes to
    /// `sink`, which answers false when the brain wants no more (the model
    /// call may stop there). An error says why the model call failed, after
    /// any chunks already sent: one line, safe to show (no key in it), as
    /// Python's `error_text`.
    fn stream(&self, call: &ModelCall, sink: &mut dyn FnMut(Chunk) -> bool) -> Result<(), String>;

    /// Token usage accumulated since the last call to `take_usage`, when
    /// reported by the model API. Returns `None` for scripted or unmeasured planners.
    fn take_usage(&self) -> Option<crate::telemetry::TokenUsage> {
        None
    }

    /// Whether the last reply stopped at the token limit
    /// (`timing.truncated`): its last line may be cut short.
    fn take_truncated(&self) -> bool {
        false
    }

    /// The whole reply, each part of it once (through a [`StreamGuard`]).
    fn plan(&self, call: &ModelCall) -> Result<String, String> {
        let mut guard = StreamGuard::new();
        self.stream(call, &mut |c| {
            guard.feed(c);
            guard.diverged().is_none()
        })?;
        match guard.diverged() {
            Some(why) => Err(format!("the reply cannot be trusted: {why}")),
            None => Ok(guard.text()),
        }
    }
}

/// Freefall's scripted provider (`freefall/providers/fake.py`): turn N gets
/// reply N, and the last reply repeats. Every call is kept, so a test can
/// compare what the model was sent with what the Python brain sent.
pub struct Scripted {
    provider: String,
    replies: Vec<String>,
    calls: Mutex<Vec<ModelCall>>,
    /// Calls that reached the script: a call that fails before it sends
    /// anything never does, as Python's fails before the fake provider.
    served: Mutex<usize>,
    /// Model call number (from 1) -> the chunks it sends before it fails
    /// (all of them: None), and the error it fails with.
    failures: Vec<(usize, Option<usize>, String)>,
    /// Model call number (from 1) -> the exact chunks its reply arrives in
    /// (a recording of Python's unreliable transport), instead of pieces of
    /// [`FAKE_CHUNK`] characters.
    pieces: Vec<(usize, Vec<Chunk>)>,
    /// Model call numbers whose reply stops at the token limit.
    truncated: Vec<usize>,
    space: &'static str,
}

impl Scripted {
    /// `fake:script` with these replies, each as Python reads them from a
    /// script file: surrounding newlines trimmed, one newline added. The
    /// Nth call that reaches the script gets reply N; the last repeats.
    pub fn new(replies: &[&str]) -> Scripted {
        let replies = replies
            .iter()
            .map(|r| format!("{}\n", r.trim_matches('\n')))
            .collect();
        Scripted {
            provider: "fake:script".into(),
            replies,
            calls: Mutex::new(vec![]),
            served: Mutex::new(0),
            failures: vec![],
            pieces: vec![],
            truncated: vec![],
            space: "pixels",
        }
    }

    /// `fake:demo`: the first-run dry run.
    pub fn demo() -> Scripted {
        Scripted {
            provider: "fake:demo".into(),
            replies: vec![demo_script(None)],
            calls: Mutex::new(vec![]),
            served: Mutex::new(0),
            failures: vec![],
            pieces: vec![],
            truncated: vec![],
            space: "pixels",
        }
    }

    /// Call `n` (from 1) fails with `error`, as a provider raising
    /// `ProviderError` would; the call is still kept.
    pub fn failing_at(mut self, n: usize, error: &str) -> Scripted {
        self.failures.push((n, None, error.into()));
        self
    }

    /// Call `n` (from 1) sends its first `chunks` chunks, then fails with
    /// `error`: a stream that breaks off part way.
    pub fn failing_after(mut self, n: usize, chunks: usize, error: &str) -> Scripted {
        self.failures.push((n, Some(chunks), error.into()));
        self
    }

    /// Call `n` (from 1) arrives as exactly these chunks.
    pub fn with_pieces(mut self, n: usize, chunks: Vec<Chunk>) -> Scripted {
        self.pieces.push((n, chunks));
        self
    }

    /// Reports itself as `provider`: Drive refuses the scripted one.
    pub fn named(mut self, provider: &str) -> Scripted {
        self.provider = provider.into();
        self
    }

    /// Call `n` (from 1) stops at the token limit after its chunks.
    pub fn truncated_at(mut self, n: usize) -> Scripted {
        self.truncated.push(n);
        self
    }

    /// The model writes coordinates on the 0-1000 grid.
    pub fn norm1000(mut self) -> Scripted {
        self.space = "norm1000";
        self
    }

    pub fn calls(&self) -> Vec<ModelCall> {
        self.calls.lock().unwrap().clone()
    }
}

impl Planner for Scripted {
    fn provider(&self) -> &str {
        &self.provider
    }

    fn coordinate_space(&self) -> &str {
        self.space
    }

    fn take_truncated(&self) -> bool {
        self.truncated.contains(&self.calls.lock().unwrap().len())
    }

    fn stream(&self, call: &ModelCall, sink: &mut dyn FnMut(Chunk) -> bool) -> Result<(), String> {
        let n = {
            let mut calls = self.calls.lock().unwrap();
            calls.push(call.clone());
            calls.len()
        };
        let failure = self.failures.iter().find(|(at, _, _)| *at == n);
        if let Some((_, None, error)) = failure {
            return Err(error.clone());
        }
        let served = {
            let mut served = self.served.lock().unwrap();
            *served += 1;
            *served
        };
        let mut reply = self.replies[(served - 1).min(self.replies.len() - 1)].clone();
        // The demo aims at the last image sent when its own point does not fit.
        if self.provider == "fake:demo"
            && reply == demo_script(None)
            && let Some(f) = call.images.last()
        {
            reply = demo_script(Some(f));
        }
        let chunks = match self.pieces.iter().find(|(at, _)| *at == n) {
            Some((_, chunks)) => chunks.clone(),
            None => {
                let chars: Vec<char> = reply.chars().collect();
                chars
                    .chunks(FAKE_CHUNK)
                    .map(|c| Chunk::Plain(c.iter().collect()))
                    .collect()
            }
        };
        let keep = match failure {
            Some((_, Some(k), _)) => *k,
            _ => chunks.len(),
        };
        for c in chunks.into_iter().take(keep) {
            if !sink(c) {
                return Ok(());
            }
        }
        match failure {
            Some((_, _, error)) => Err(error.clone()),
            None => Ok(()),
        }
    }
}

/// `_demo_script`: keep the original target (640, 360) when it fits in the
/// frame, otherwise use the frame's centre.
pub fn demo_script(frame: Option<&Frame>) -> String {
    let (mut x, mut y) = (640, 360);
    if let Some(f) = frame
        && (x >= f.width || y >= f.height)
    {
        x = f.width / 2;
        y = f.height / 2;
    }
    format!(
        "say \"This is a dry run. I plan every click and key, and post nothing.\"\n\
         move {x} {y}\n\
         click {x} {y}\n\
         type \"hello from Freefall\"\n\
         done \"dry run finished, nothing was sent to your apps\"\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32) -> Frame {
        Frame {
            seq: 1,
            t: 0.0,
            width,
            height,
            display: 1,
            jpeg: vec![],
            label: String::new(),
        }
    }

    fn call(f: Frame) -> ModelCall {
        ModelCall {
            messages: vec![],
            images: vec![f],
        }
    }

    #[test]
    fn the_demo_keeps_its_point_when_it_fits() {
        assert!(
            Scripted::demo()
                .plan(&call(frame(1280, 800)))
                .unwrap()
                .contains("click 640 360\n")
        );
    }

    #[test]
    fn the_demo_uses_the_centre_of_a_small_frame() {
        // Either side too small moves both coordinates to the centre, as in Python.
        assert!(
            Scripted::demo()
                .plan(&call(frame(128, 96)))
                .unwrap()
                .contains("move 64 48\nclick 64 48\n")
        );
        assert!(
            Scripted::demo()
                .plan(&call(frame(2000, 300)))
                .unwrap()
                .contains("click 1000 150\n")
        );
    }

    #[test]
    fn a_script_plays_one_reply_per_turn_then_repeats_the_last() {
        let s = Scripted::new(&["move 1 1", "move 2 2\n"]);
        let replies: Vec<String> = (0..3)
            .map(|_| s.plan(&call(frame(10, 10))).unwrap())
            .collect();
        assert_eq!(replies, ["move 1 1\n", "move 2 2\n", "move 2 2\n"]);
        assert_eq!(s.calls().len(), 3);
    }

    fn chunks(s: &Scripted) -> (Vec<Chunk>, Result<(), String>) {
        let mut got = vec![];
        let r = s.stream(&call(frame(10, 10)), &mut |c| {
            got.push(c);
            true
        });
        (got, r)
    }

    #[test]
    fn a_reply_arrives_in_pieces_of_seven_characters() {
        let s = Scripted::new(&["click 10 20\ndone \"é\""]);
        let (got, r) = chunks(&s);
        let plain = |t: &str| Chunk::Plain(t.into());
        assert_eq!(
            got,
            [plain("click 1"), plain("0 20\ndo"), plain("ne \"é\"\n")]
        );
        assert_eq!(r, Ok(()));
    }

    #[test]
    fn a_stream_that_breaks_off_sends_its_first_chunks_then_the_error() {
        let s = Scripted::new(&["click 10 20\ndone"]).failing_after(1, 2, "gone");
        let (got, r) = chunks(&s);
        assert_eq!(got.len(), 2);
        assert_eq!(r, Err("gone".into()));
        assert_eq!(
            s.plan(&call(frame(10, 10))),
            Ok("click 10 20\ndone\n".into())
        );
    }

    /// A model whose reply starts over with other lines, then keeps
    /// writing: it notes whether its reader still wanted more.
    struct StartsOver(Mutex<Option<bool>>);

    impl Planner for StartsOver {
        fn provider(&self) -> &str {
            "fake:starts-over"
        }

        fn stream(
            &self,
            _call: &ModelCall,
            sink: &mut dyn FnMut(Chunk) -> bool,
        ) -> Result<(), String> {
            let d = |t: &str, offset, attempt| Chunk::Delta {
                text: t.into(),
                offset,
                attempt,
            };
            sink(d("click 1\n", 0, 0));
            sink(d("click 2\n", 0, 1));
            let more = sink(d("done\n", 8, 1));
            *self.0.lock().unwrap() = Some(more);
            Ok(())
        }
    }

    #[test]
    fn the_whole_reply_stops_reading_once_it_cannot_be_trusted() {
        let p = StartsOver(Mutex::new(None));
        assert!(p.plan(&call(frame(10, 10))).is_err());
        assert_eq!(
            *p.0.lock().unwrap(),
            Some(false),
            "the reader asked for more"
        );
    }

    #[test]
    fn the_whole_reply_reads_each_part_once() {
        let d = |t: &str, offset, attempt| Chunk::Delta {
            text: t.into(),
            offset,
            attempt,
        };
        let s = Scripted::new(&["x"])
            .with_pieces(1, vec![d("click", 0, 0), d("click", 0, 0), d(" 1\n", 5, 0)])
            .with_pieces(2, vec![d("click 1\n", 0, 0), d("click 2\n", 0, 1)]);
        assert_eq!(s.plan(&call(frame(10, 10))), Ok("click 1\n".into()));
        assert_eq!(
            s.plan(&call(frame(10, 10))),
            Err("the reply cannot be trusted: the model started its reply over with different lines".into())
        );
    }
}
