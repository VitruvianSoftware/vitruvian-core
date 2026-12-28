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

//! The always-on live session (Freefall's `live/agent.py`): one realtime
//! model hears the user and watches the screen; its function calls become
//! command lines that go through the session's own act path.
//!
//! Tools: `act` (command lines with `@"target"` for places), `find`,
//! `check` (a yes/no question for the session's decider), `say`, `draw`
//! (never acts) and `task` (delegate a job to the planner, add, status,
//! stop). Frames go out paced by activity and only when the screen changed;
//! the user's audio goes in as it comes; the model's voice reaches the
//! client only when it asked for it. A call the provider sends again (after
//! a reconnect) is answered again, never run twice; a call the provider
//! cancels stops; the user talking over a full-duplex model, or saying a
//! whole-utterance "stop", stops the work.

use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;

use fancy_regex::Regex;
use freefall_lines::commands::{POINTER, VERB_ALIASES};
use freefall_lines::draw;
use freefall_lines::{Parsed, parse_line};
use freefall_pycompat::text::repr;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{GrayImage, ImageFormat, RgbImage};
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;

use super::echo::{TranscriptEcho, word_count};
use super::resolve::{Found, Resolver};
use super::speech::{is_stop, voiced};
use super::{Backend, BoxFuture, LiveEvent, LiveFrame, ToolSpec, per_minute};
use crate::decide::{Decider, Kind, Question};
use crate::frame::Frame;

pub const DEFAULT_TURN: &str = "Act with tools as soon as the request is clear, even mid-sentence; harmless steps need no permission. Keep spoken replies to a few words and never read out coordinates.";
pub const SPOKEN_TURN: &str = "Wait for a clear request directed to you. Ignore background chatter, your own voice and screen changes alone. Let the user finish before acting. Respond once in a short, complete sentence unless asked for detail. Avoid narrating routine steps and never read out coordinates.";

/// `LIVE_PROMPT`, for the client's computer (Windows keys use ctrl).
pub fn prompt(windows: bool) -> String {
    prompt_for(windows, false)
}

/// `LIVE_PROMPT`, with `SPOKEN_TURN` when `spoken_turn` is true (OpenAI
/// Realtime voice output).
pub fn prompt_for(windows: bool, spoken_turn: bool) -> String {
    let (computer, cmd, open_hint) = if windows {
        ("Windows PC", "ctrl", "")
    } else {
        (
            "Mac",
            "cmd",
            "\n  To launch an app or bring it to the front: open \"App Name\" (open \"Notes\"). Never press cmd+space or cmd+tab: app search and the app switcher are refused in Background mode.",
        )
    };
    let turn = if spoken_turn {
        SPOKEN_TURN
    } else {
        DEFAULT_TURN
    };
    format!(
        r#"You are Vitruvian Pilot, a voice and screen assistant on the user's {computer}. You hear the user live and see their screen as a video (about one frame per second; the newest frame is the current screen).

{turn}

Tools:
- act(lines): run Vitruvian Pilot command lines in order, one per item:
    click @"target"    double @"target"    move @"target"    scroll @"target" 0 5
    type "text"        press enter         press {cmd}+a       wait 300
  @"target" is a short description of a visible element ("search field", "Search button", "second result"); Vitruvian Pilot locates it. A ref from find (@t1) also works. Never write pixel coordinates.
  To fill a field: click @"the field", then type "text", then press enter if it should submit.{open_hint}
- find(target): check whether an element exists and where; returns a ref like t1.
- check(question): yes/no question about the current screen, answered by a fast verifier. Use it to confirm an outcome instead of guessing.
- say(text): show a short message on screen (for things the user must read).
- draw(lines): draw on the user's screen to show where, never acting, one line per item:
    circle @"target" 30    step 1 @"target" "Type here"    label @"target" "This one"    arrow 40 40 @"target"
    answer "a written answer with details"    clear
  @"target" becomes the target's centre. Drawings fade after a few seconds; Esc clears them.
- task(op, text): op "delegate" hands long or multi-app jobs to the planner (it works while you keep talking; you get a note when it ends), "add" notes a task for later, "status" lists tasks, "stop" stops the delegated job.

If a tool fails, fix it or tell the user in a few words. If the user corrects you, follow the correction. Spelled letters ("J E V") mean that exact word."#
    )
}

/// The shared act batch cap (`freefall.commands.MAX_ACT_LINES`): both `act`
/// and `Session::direct` enforce this same limit.
pub const MAX_ACT_LINES: usize = 12;
/// The most lines one `act` call may run.
pub const ACT_LINE_LIMIT: usize = MAX_ACT_LINES;
/// The most lines one `draw` call may run.
pub const DRAW_LINE_LIMIT: usize = 12;
/// How long Live's close waits for its pumps to finish a send and stop.
pub const PUMP_CLOSE_WAIT_S: Duration = Duration::from_secs(2);
/// The agent's voice to the client: PCM16 mono at 24 kHz.
pub const OUT_RATE: f64 = 24_000.0;
/// The agent's voice counts as still playing this long after its estimated
/// end: the client starts playing a little after the audio arrives.
const PLAYBACK_SLACK: f64 = 1.0;
/// OpenAI Realtime's final user transcript arrives asynchronously, so acting
/// calls wait briefly while a speech may be Vitruvian Pilot's own voice coming
/// back. `find`, `check`, and task `status`/`stop` never wait.
pub const VERDICT_WAIT_S: f64 = 3.0;
pub const VERDICT_STALE_S: f64 = 10.0;
pub const VERDICT_MIN_WORDS: usize = 3;
pub const VERDICT_FREE_TOOLS: &[&str] = &["find", "check"];
pub const VERDICT_FREE_TASK_OPS: &[&str] = &["status", "stop"];
pub const UNHEARD: &str = "refused: what the user just said was not transcribed in time, so it may be Vitruvian Pilot's own voice coming back; nothing ran. Ask the user to say it again";
pub const UNCLEAR: &str = "refused: right after Vitruvian Pilot's own words came back, too few words were heard to tell the user from that echo; nothing ran. Ask the user to say it again in a few more words";
pub const BARGED_IN: &str = "stopped: the user started talking over you";
pub const HEARD_STOP: &str = "refused: the user said stop; nothing runs until they ask again";
pub const HEARD_ECHO: &str = "refused: that was Vitruvian Pilot's own words coming back, not the user; nothing runs until the user speaks";
pub const HEARD_TAIL: &str = "refused: those words are your own question as it played, without its first words, so they may be its echo; nothing runs until the user speaks again (ask them to say yes or no)";
pub const QUEUED_AFTER_DENY: &str =
    "skipped: an earlier action was denied, so this one did not run";
pub const BUSY: &str = "busy: another action is running (task stop to cancel it)";
pub const STOPPED: &str = "stopped by the user";
/// A raw point is taken only this close to a target that was found.
const RAW_TOLERANCE_PX: i64 = 16;

/// `TOOLS`: what the live model may call.
pub fn tools() -> Vec<ToolSpec> {
    let lines = |what: &str| json!({"type": "object", "properties": {"lines": {"type": "array", "items": {"type": "string"}, "description": what}}, "required": ["lines"]});
    let one = |key: &str| json!({"type": "object", "properties": {key: {"type": "string"}}, "required": [key]});
    vec![
        ToolSpec {
            name: "act",
            description: r#"Run Vitruvian Pilot command lines in order (click @"target", type "text", press KEY, scroll, wait; on a Mac open "App Name" to launch or switch apps). Use @"description" or a find ref instead of coordinates."#.into(),
            parameters: lines(&format!("One command per item, at most {ACT_LINE_LIMIT} per call.")),
        },
        ToolSpec {
            name: "find",
            description: "Locate a visible UI element by description. Returns a ref (t1, t2...) for act, or found=false.".into(),
            parameters: one("target"),
        },
        ToolSpec {
            name: "check",
            description: "Ask a fast verifier a yes/no question about the current screen, e.g. 'Does the result list show Jev?'.".into(),
            parameters: one("question"),
        },
        ToolSpec {
            name: "say",
            description: "Show a short message to the user on screen.".into(),
            parameters: one("text"),
        },
        ToolSpec {
            name: "draw",
            description: r#"Draw on the user's screen to show where (circle, arrow, step badge, label, answer card, clear). Never acts. Use @"description" for a place."#.into(),
            parameters: lines(&format!("One draw line per item, at most {DRAW_LINE_LIMIT} per call.")),
        },
        ToolSpec {
            name: "task",
            description: "Task list and delegation. op: delegate (planner runs a long job in the background), add, status, stop.".into(),
            parameters: json!({"type": "object", "properties": {
                "op": {"type": "string", "enum": ["delegate", "add", "status", "stop"]},
                "text": {"type": "string"}}, "required": ["op"]}),
        },
    ]
}

static QUOTED_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""[^"]*""#).expect("a valid pattern"));

/// Formats a single Live tool call summary line for the console log without
/// leaking its arguments or quoted text inside errors (public #1359).
pub fn format_tool_log(name: &str, result: &Value, ms: f64) -> String {
    let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(true);
    let outcome = if ok {
        "ok".to_string()
    } else {
        let raw = result.get("error").and_then(Value::as_str).unwrap_or("");
        let scrubbed = QUOTED_TEXT.replace_all(raw, "\"...\"");
        format!("error: {}", first_chars(&scrubbed, 160))
    };
    format!("live tool {name}: {outcome} ({} ms)", ms.round() as i64)
}

static VERB: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[-*•>]+\s*|\d+[.)]\s+|`+)?([A-Za-z_]+)\b").expect("a valid pattern")
});
static REF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:(?<=^)|(?<=[\s(,]))@(?:"([^"]+)"|'([^']+)'|(t\d+)\b)"#)
        .expect("a valid pattern")
});

/// `VERB_ALIASES.get(verb, verb)`: the command aliases, then the drawing ones.
fn canonical(verb: &str) -> String {
    let v = verb.to_lowercase();
    VERB_ALIASES
        .iter()
        .find(|(a, _)| *a == v)
        .map_or_else(|| draw::alias(&v), |(_, b)| b.to_string())
}

/// `REF_VERBS`: lines whose `@"target"` / `@tN` become coordinates: the
/// pointer actions, and Guide's `point` (only the word right after it).
fn ref_verb(verb: &str) -> bool {
    POINTER.contains(&verb) || verb == "point"
}

/// `_escaped`: the quote at `i` follows an odd run of backslashes.
fn escaped(chars: &[char], i: usize) -> bool {
    let mut n = 0;
    while i > n && chars[i - n - 1] == '\\' {
        n += 1;
    }
    n % 2 == 1
}

/// `_trailing_group`: the text inside the last balanced parenthesis group
/// at the end of `text`. Parentheses inside double-quoted text do not count.
fn trailing_group(text: &str) -> Option<String> {
    if !text.ends_with(')') {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut depth, mut quoted) = (0i64, false);
    for i in (0..chars.len()).rev() {
        let c = chars[i];
        if c == '"' && !escaped(&chars, i) {
            quoted = !quoted;
        } else if quoted {
            continue;
        } else if c == ')' {
            depth += 1;
        } else if c == '(' {
            depth -= 1;
            if depth == 0 {
                return Some(chars[i + 1..chars.len() - 1].iter().collect());
            }
        }
    }
    None
}

const ACT_FAIL: &[&str] = &["denied", "error", "skipped", "busy", "refused"];

/// `act_denied`: the safety gate or the user denied this line.
pub fn act_denied(status: &str) -> bool {
    let text = status.trim();
    text.starts_with("denied") || trailing_group(text).is_some_and(|g| g.starts_with("denied"))
}

/// `act_failed`: this `act` result says the line did not run. Only the
/// outcome the brain appends is read, never the command (typed text can say
/// "busy"); a status that cannot be read fails closed.
pub fn act_failed(status: &str) -> bool {
    let text = status.trim();
    if text.is_empty() || text == "no result" {
        return true;
    }
    let known = |o: &str| {
        ACT_FAIL.iter().any(|f| o.starts_with(f))
            || o.starts_with("ok")
            || o.starts_with("pointer ")
    };
    match trailing_group(text) {
        Some(o) if known(&o) => {
            if o.starts_with("ok") {
                return false;
            }
            if o.starts_with("pointer ") {
                let kind = o
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .trim_end_matches(',');
                return !["done", "pressed"].contains(&kind);
            }
            ACT_FAIL.iter().any(|f| o.starts_with(f))
        }
        _ => !text.ends_with("(ok)"),
    }
}

fn luma(img: &RgbImage, w: u32, h: u32) -> GrayImage {
    imageops::resize(&imageops::grayscale(img), w, h, FilterType::Triangle)
}

/// `diff_box`: how much of the screen changed (0..1) and where (x0, y0,
/// x1, y1 in `cur` pixels), between the last image sent and this one.
pub fn diff_box(prev: Option<&RgbImage>, cur: &RgbImage) -> (f64, Option<[u32; 4]>) {
    let (cw, ch) = cur.dimensions();
    let Some(prev) = prev.filter(|p| p.dimensions() == (cw, ch)) else {
        return (1.0, Some([0, 0, cw, ch]));
    };
    let w = 160u32;
    let h = (freefall_pycompat::text::round(f64::from(ch) * f64::from(w) / f64::from(cw)).max(1))
        as u32;
    let (a, b) = (luma(prev, w, h), luma(cur, w, h));
    let mut bbox: Option<[u32; 4]> = None;
    for (x, y, pa) in a.enumerate_pixels() {
        let pb = b.get_pixel(x, y);
        if pa.0[0].abs_diff(pb.0[0]) > 24 {
            let r = bbox.get_or_insert([x, y, x + 1, y + 1]);
            r[0] = r[0].min(x);
            r[1] = r[1].min(y);
            r[2] = r[2].max(x + 1);
            r[3] = r[3].max(y + 1);
        }
    }
    let Some([x0, y0, x1, y1]) = bbox else {
        return (0.0, None);
    };
    let (sx, sy) = (f64::from(cw) / f64::from(w), f64::from(ch) / f64::from(h));
    let full = [
        (f64::from(x0) * sx) as u32,
        (f64::from(y0) * sy) as u32,
        (f64::from(x1) * sx) as u32 + 1,
        (f64::from(y1) * sy) as u32 + 1,
    ];
    let frac = f64::from((x1 - x0) * (y1 - y0)) / f64::from(w * h);
    (frac, Some(full))
}

/// `_crop`: the changed region (24 px of margin) as its own JPEG, and the
/// note that tells the model where it sits.
pub fn crop(f: &Frame, img: &RgbImage, bbox: [u32; 4]) -> (LiveFrame, String) {
    let (w, h) = img.dimensions();
    let pad = 24;
    let (x0, y0) = (bbox[0].saturating_sub(pad), bbox[1].saturating_sub(pad));
    let (x1, y1) = ((bbox[2] + pad).min(w), (bbox[3] + pad).min(h));
    let (cw, ch) = (x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
    let region = imageops::crop_imm(img, x0, y0, cw, ch).to_image();
    let mut jpeg = vec![];
    let _ = JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpeg), 75).encode_image(&region);
    let note = format!(
        "Screen update: only the region x={x0} y={y0} w={cw} h={ch} of the {w}x{h} screen changed; this image is that region."
    );
    (
        LiveFrame {
            jpeg,
            width: cw,
            height: ch,
            seq: f.seq,
            t: f.t,
            crop: Some([x0, y0, cw, ch]),
        },
        note,
    )
}

/// What one screen frame becomes for the model: None when nothing changed
/// since `prev` (the last image sent); a crop of the change when the
/// backend prefers crops and the change is small.
pub fn image_for(
    prev: Option<&RgbImage>,
    f: &Frame,
    img: &RgbImage,
    prefers_crops: bool,
    crop_below: f64,
) -> Option<(LiveFrame, String)> {
    let (frac, bbox) = diff_box(prev, img);
    let bbox = bbox?;
    if prefers_crops && prev.is_some() && frac < crop_below {
        return Some(crop(f, img, bbox));
    }
    Some((LiveFrame::whole(f), String::new()))
}

/// What a running tool is stopped by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The user stopped (Esc, Stop, `task stop`, Live ending).
    Stopped,
    /// The user talked over a full-duplex model.
    BargedIn,
    /// The final user transcript was Vitruvian Pilot's own words coming back.
    Echo,
    /// The provider cancelled the call: it gets no answer.
    Provider,
}

#[derive(Default)]
struct Cancel {
    why: Mutex<Option<Why>>,
    notify: Notify,
}

impl Cancel {
    fn cancel(&self, why: Why) {
        self.why.lock().unwrap().get_or_insert(why);
        self.notify.notify_waiters();
    }

    async fn wait(&self) -> Why {
        loop {
            let woken = self.notify.notified();
            if let Some(w) = *self.why.lock().unwrap() {
                return w;
            }
            woken.await;
        }
    }
}

/// A final user transcript verdict awaited by tool calls (`VERDICT_WAIT_S`).
#[derive(Default)]
struct DueSpeech {
    outcome: Mutex<Option<&'static str>>,
    notify: Notify,
}

impl DueSpeech {
    fn resolve(&self, outcome: &'static str) {
        let mut guard = self.outcome.lock().unwrap();
        if guard.is_none() {
            *guard = Some(outcome);
            self.notify.notify_waiters();
        }
    }

    fn result(&self) -> Option<&'static str> {
        *self.outcome.lock().unwrap()
    }

    async fn wait(&self) -> &'static str {
        loop {
            let woken = self.notify.notified();
            if let Some(o) = *self.outcome.lock().unwrap() {
                return o;
            }
            woken.await;
        }
    }
}

/// A tool call (or a delegated job's watcher) that runs.
struct Run {
    cancel: Arc<Cancel>,
}

/// What a batch got from the session's one acting turn.
#[derive(Debug, Clone, PartialEq)]
pub enum Turn {
    /// It ran; its answer.
    Ran(Value),
    /// Another action holds the turn.
    Busy,
    /// Stopped by the user before it finished.
    Stopped,
}

/// What the agent needs from its session.
pub trait Host: Send + Sync {
    /// The session clock, in seconds.
    fn now(&self) -> f64;
    fn emit(&self, kind: &str, data: Value);
    /// The agent's voice (PCM16, 24 kHz) to the client.
    fn emit_voice(&self, pcm: &[u8]);
    fn newest_frame(&self) -> Option<Frame>;
    /// The newest frame once there is one newer than seq `after`.
    fn next_frame(&self, after: u64, timeout: Duration) -> BoxFuture<'_, Option<Frame>>;
    /// A frame received after session time `t`.
    fn frame_after(&self, t: f64, timeout: Duration) -> BoxFuture<'_, Option<Frame>>;
    /// The client holds frames now (a password field, Accessibility off).
    fn holding_frames(&self) -> bool;
    /// This frame is never sent: held, or from before a hold cleared.
    fn frame_held(&self, f: &Frame) -> bool;
    /// Runs `batch` holding the session's one acting turn, so no typed
    /// task, instant command, MCP act or other batch acts between its lines.
    fn run_turn(&self, batch: BoxFuture<'static, Value>) -> BoxFuture<'_, Turn>;
    /// Lines through the session's act path (parser, safety gate, mode,
    /// client), the turn already held: one status per line.
    fn live_act(&self, lines: Vec<String>) -> BoxFuture<'_, Vec<String>>;
    /// Starts `text` as the model's task (never the user's): its id and state.
    fn delegate(&self, text: &str) -> Result<(i64, String), String>;
    /// Returns when the delegated task's run has ended.
    fn wait_task(&self, task: i64) -> BoxFuture<'_, ()>;
    /// Live ended while the delegated task ran: it stops with it.
    fn cancel_delegate(&self, task: i64);
    fn describe_task(&self, task: i64) -> Option<Value>;
    fn add_task(&self, text: &str) -> i64;
    fn recent_tasks(&self, n: usize) -> Vec<Value>;
    /// The session's Stop (Esc twice).
    fn stop(&self);
    /// The provider ended the session (or a pump send failed with `reason`).
    fn ended(&self, agent: &Arc<LiveAgent>, reason: Option<String>);
    /// Optional fast-lane tool spec exposed when Fast-Lane is enabled.
    fn fastlane_tool(&self) -> Option<ToolSpec> {
        None
    }
    /// Optional fast-lane prompt line exposed when Fast-Lane is enabled.
    fn fastlane_prompt(&self) -> Option<String> {
        None
    }
    /// Executes a gated fast-lane background tool call (web_search, web_fetch, shortcut, mcp).
    fn fastlane(
        &self,
        _kind: String,
        _target: String,
        _input: Option<String>,
    ) -> BoxFuture<'_, Value> {
        Box::pin(async { json!({"ok": false, "error": "fast-lane tools are off"}) })
    }
}

/// Frame pacing (LiveKit-style) and crops.
#[derive(Debug, Clone, Copy)]
pub struct Pacing {
    /// Changes smaller than this share of the screen go as crops.
    pub crop_below: f64,
    /// A frame goes out after this long without anything sent.
    pub keepalive_s: f64,
    /// One frame per this long at rest...
    pub idle_gap_s: f64,
    /// ...the backend's rate this long after a tool ran...
    pub busy_hold_s: f64,
    /// ...and its burst rate this long after an act line ran.
    pub burst_s: f64,
}

impl Default for Pacing {
    fn default() -> Pacing {
        Pacing {
            crop_below: 0.3,
            keepalive_s: 60.0,
            idle_gap_s: 3.0,
            busy_hold_s: 4.0,
            burst_s: 2.0,
        }
    }
}

#[derive(Default)]
struct Metrics {
    started_t: f64,
    frames_sent: u64,
    frames_skipped: u64,
    crops_sent: u64,
    audio_s: f64,
    dropped_audio_chunks: u64,
    tool_calls: u64,
    decisions: u64,
    interrupts: u64,
    errors: VecDeque<String>,
    usage: super::Usage,
}

/// Kept at most: answers by call id, trace entries, errors.
const ANSWERED_KEPT: usize = 64;
const TRACE_KEPT: usize = 500;
const ERRORS_KEPT: usize = 20;

struct State {
    last_voice_t: f64,
    last_tool_t: f64,
    last_act_t: Option<f64>,
    refs: Vec<(String, Found)>,
    runs: HashMap<u64, Run>,
    next_run: u64,
    /// Running tool calls by call id.
    calls: HashMap<String, u64>,
    /// Answers to finished calls by id: one delivered again gets its
    /// answer again and never runs a second time.
    answered: VecDeque<(String, Value)>,
    repeated_calls: u64,
    /// Bumped when an act or draw line is denied: a call queued behind it
    /// sees the change and does not run.
    denials: u64,
    agent_text: String,
    user_text: String,
    closed: bool,
    /// Session clock: the estimated end of the voice sent.
    playing_until: f64,
    /// Set by a spoken "stop" until the user speaks again.
    heard_stop: bool,
    /// Vitruvian Pilot's own recent words (replies, say lines) to drop echoes.
    echo: TranscriptEcho,
    echo_turn: bool,
    echo_error: &'static str,
    reply_played: bool,
    tails_held: u64,
    speech_start_t: f64,
    tool_start: HashMap<String, f64>,
    echoes_dropped: u64,
    due: VecDeque<(Option<String>, f64, Arc<DueSpeech>)>,
    echo_t: f64,
    voice_out_t: f64,
    after_echo: bool,
    calls_held: u64,
    calls_unheard: u64,
    audio_overrun: bool,
    /// The `task stop` call that is stopping the session (not cancelled).
    stopping_run: Option<u64>,
    metrics: Metrics,
    trace: VecDeque<Value>,
}

pub struct LiveAgent {
    me: Weak<LiveAgent>,
    host: Weak<dyn Host>,
    backend: Arc<dyn Backend>,
    resolver: Resolver,
    decider: Option<Arc<dyn Decider>>,
    speak: bool,
    windows: bool,
    pacing: Pacing,
    st: Mutex<State>,
    act_lock: tokio::sync::Mutex<()>,
    audio_tx: mpsc::Sender<Vec<u8>>,
    audio_rx: Mutex<Option<mpsc::Receiver<Vec<u8>>>>,
    loops: Mutex<Vec<JoinHandle<()>>>,
}

fn round_to(x: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (x * m).round() / m
}

fn last_chars(text: &str, n: usize) -> String {
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(n)).collect()
}

fn first_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

fn failed(error: impl Into<String>) -> Value {
    json!({"ok": false, "error": error.into()})
}

/// A tool's arguments, or why they are not (Python's TypeError).
fn check_args(args: &Map<String, Value>, allowed: &[&str]) -> Result<(), String> {
    match args.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!("bad arguments: unexpected argument {}", repr(k))),
        None => Ok(()),
    }
}

fn lines_arg(args: &Map<String, Value>) -> Result<Vec<String>, String> {
    match args.get("lines") {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::String(s)) => Ok(s
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(String::from)
            .collect()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|i| i.as_str().map(String::from))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| "bad arguments: lines must be strings".to_string()),
        Some(_) => Err("bad arguments: lines must be a list of strings".into()),
    }
}

fn str_arg(args: &Map<String, Value>, key: &str, default: &str) -> Result<String, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default.into()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(format!("bad arguments: {key} must be a string")),
    }
}

impl LiveAgent {
    pub fn new(
        host: Weak<dyn Host>,
        backend: Arc<dyn Backend>,
        resolver: Resolver,
        decider: Option<Arc<dyn Decider>>,
        speak: bool,
        windows: bool,
    ) -> Arc<LiveAgent> {
        LiveAgent::with_pacing(
            host,
            backend,
            resolver,
            decider,
            speak,
            windows,
            Pacing::default(),
        )
    }

    pub fn with_pacing(
        host: Weak<dyn Host>,
        backend: Arc<dyn Backend>,
        resolver: Resolver,
        decider: Option<Arc<dyn Decider>>,
        speak: bool,
        windows: bool,
        pacing: Pacing,
    ) -> Arc<LiveAgent> {
        let (audio_tx, audio_rx) = mpsc::channel(500);
        Arc::new_cyclic(|me| LiveAgent {
            me: me.clone(),
            host,
            backend,
            resolver,
            decider,
            speak,
            windows,
            pacing,
            st: Mutex::new(State {
                last_voice_t: -1e9,
                last_tool_t: -1e9,
                last_act_t: None,
                refs: vec![],
                runs: HashMap::new(),
                next_run: 0,
                calls: HashMap::new(),
                answered: VecDeque::new(),
                repeated_calls: 0,
                denials: 0,
                agent_text: String::new(),
                user_text: String::new(),
                closed: false,
                playing_until: f64::NEG_INFINITY,
                heard_stop: false,
                echo: TranscriptEcho::default(),
                echo_turn: false,
                echo_error: HEARD_ECHO,
                reply_played: false,
                tails_held: 0,
                speech_start_t: f64::NEG_INFINITY,
                tool_start: HashMap::new(),
                echoes_dropped: 0,
                due: VecDeque::new(),
                echo_t: f64::NEG_INFINITY,
                voice_out_t: f64::NEG_INFINITY,
                after_echo: false,
                calls_held: 0,
                calls_unheard: 0,
                audio_overrun: false,
                stopping_run: None,
                metrics: Metrics::default(),
                trace: VecDeque::new(),
            }),
            act_lock: tokio::sync::Mutex::new(()),
            audio_tx,
            audio_rx: Mutex::new(Some(audio_rx)),
            loops: Mutex::new(vec![]),
        })
    }

    fn arc(&self) -> Arc<LiveAgent> {
        self.me.upgrade().expect("a live agent in use is held")
    }

    fn host(&self) -> Option<Arc<dyn Host>> {
        self.host.upgrade()
    }

    fn now(&self) -> f64 {
        self.host().map_or(0.0, |h| h.now())
    }

    pub fn backend(&self) -> &Arc<dyn Backend> {
        &self.backend
    }

    pub fn resolver(&self) -> &Resolver {
        &self.resolver
    }

    pub fn speaks(&self) -> bool {
        self.speak
    }

    fn trace(&self, entry: Value) {
        let mut st = self.st.lock().unwrap();
        st.trace.push_back(entry);
        while st.trace.len() > TRACE_KEPT {
            st.trace.pop_front();
        }
    }

    /// What happened, oldest first (Freefall's `trace`).
    pub fn trace_entries(&self) -> Vec<Value> {
        self.st.lock().unwrap().trace.iter().cloned().collect()
    }

    fn error(&self, text: String) {
        let mut st = self.st.lock().unwrap();
        st.metrics.errors.push_back(first_chars(&text, 200));
        while st.metrics.errors.len() > ERRORS_KEPT {
            st.metrics.errors.pop_front();
        }
    }

    /// The tool calls and delegated jobs running now.
    pub fn running(&self) -> usize {
        self.st.lock().unwrap().runs.len()
    }

    pub fn heard_stop(&self) -> bool {
        self.st.lock().unwrap().heard_stop
    }

    pub fn is_closed(&self) -> bool {
        self.st.lock().unwrap().closed
    }

    pub fn echoes_dropped(&self) -> u64 {
        self.st.lock().unwrap().echoes_dropped
    }

    pub fn echo_turn(&self) -> bool {
        self.st.lock().unwrap().echo_turn
    }

    pub fn tails_held(&self) -> u64 {
        self.st.lock().unwrap().tails_held
    }

    pub fn calls_held(&self) -> u64 {
        self.st.lock().unwrap().calls_held
    }

    pub fn calls_unheard(&self) -> u64 {
        self.st.lock().unwrap().calls_unheard
    }

    pub fn audio_overrun(&self) -> bool {
        self.st.lock().unwrap().audio_overrun
    }

    pub fn agent_text(&self) -> String {
        self.st.lock().unwrap().agent_text.clone()
    }

    pub fn repeated_calls(&self) -> u64 {
        self.st.lock().unwrap().repeated_calls
    }

    pub fn interrupts(&self) -> u64 {
        self.st.lock().unwrap().metrics.interrupts
    }

    pub fn audio_s(&self) -> f64 {
        self.st.lock().unwrap().metrics.audio_s
    }

    /// For tests and benches: when the user's voice was last heard.
    pub fn heard_voice_at(&self, t: f64) {
        self.st.lock().unwrap().last_voice_t = t;
    }

    /// For tests and benches: when the last act line ran.
    pub fn acted_at(&self, t: Option<f64>) {
        let mut st = self.st.lock().unwrap();
        st.last_act_t = t;
        if let Some(t) = t {
            st.last_tool_t = t;
        }
    }

    // ------------------------------------------------------------ lifecycle

    /// Connects the backend and starts the event, frame and audio pumps.
    pub async fn start(&self) -> Result<(), String> {
        let mut tools = tools();
        let spoken_turn = self.speak && self.backend.name().starts_with("openai-realtime:");
        let mut p = prompt_for(self.windows, spoken_turn);
        if let Some(h) = self.host() {
            if let Some(extra_tool) = h.fastlane_tool() {
                tools.push(extra_tool);
            }
            if let Some(extra_prompt) = h.fastlane_prompt() {
                p.push_str(&extra_prompt);
            }
        }
        self.backend.connect(&p, &tools).await?;
        self.st.lock().unwrap().metrics.started_t = self.now();
        let me = self.arc();
        let rx = self.audio_rx.lock().unwrap().take();
        let mut loops = vec![
            tokio::spawn(Arc::clone(&me).events_loop()),
            tokio::spawn(Arc::clone(&me).frames_loop()),
        ];
        if let Some(rx) = rx {
            loops.push(tokio::spawn(me.audio_loop(rx)));
        }
        *self.loops.lock().unwrap() = loops;
        Ok(())
    }

    /// Ends the session: running tools stop (they answer that the user
    /// stopped them), the pumps end (bounded by `PUMP_CLOSE_WAIT_S`), and
    /// the backend closes.
    pub async fn close(&self) {
        self.st.lock().unwrap().closed = true;
        self.cancel_tools();
        let current = tokio::task::try_id();
        let handles: Vec<JoinHandle<()>> = self.loops.lock().unwrap().drain(..).collect();
        let others: Vec<JoinHandle<()>> = handles
            .into_iter()
            .filter(|h| current.is_none_or(|id| h.id() != id))
            .collect();
        for h in &others {
            h.abort();
        }
        if !others.is_empty() {
            let _ = tokio::time::timeout(PUMP_CLOSE_WAIT_S, futures_util::future::join_all(others))
                .await;
        }
        self.backend.close().await;
    }

    /// `cancel_tools`: every running tool call and delegated job stops,
    /// except the `task stop` call doing the stopping.
    pub fn cancel_tools(&self) {
        let st = self.st.lock().unwrap();
        for (id, run) in &st.runs {
            if Some(*id) != st.stopping_run {
                run.cancel.cancel(Why::Stopped);
            }
        }
    }

    /// Client microphone PCM16 at 24 kHz. Never blocks the receive loop:
    /// when the provider falls behind, audio is dropped and counted.
    pub fn feed_audio(&self, pcm: Vec<u8>) {
        if pcm.is_empty() {
            return;
        }
        if matches!(
            self.audio_tx.try_send(pcm),
            Err(mpsc::error::TrySendError::Full(_))
        ) {
            let mut st = self.st.lock().unwrap();
            st.audio_overrun = true;
            st.metrics.dropped_audio_chunks += 1;
        }
    }

    // ---------------------------------------------------------------- pumps

    async fn send_failed(&self, what: &str, err: &str) {
        self.error(format!("{what}: {err}"));
        if let Some(h) = self.host() {
            h.ended(
                &self.arc(),
                Some(format!("Live stopped: {what} could not be sent")),
            );
        }
    }

    async fn audio_loop(self: Arc<Self>, mut rx: mpsc::Receiver<Vec<u8>>) {
        while let Some(pcm) = rx.recv().await {
            let loud = voiced(&pcm);
            let now = self.now();
            {
                let mut st = self.st.lock().unwrap();
                st.metrics.audio_s += pcm.len() as f64 / 2.0 / OUT_RATE;
                if loud {
                    st.last_voice_t = now;
                }
            }
            if let Err(e) = self.backend.send_audio(&pcm, 24_000).await {
                self.send_failed("audio", &e).await;
                return;
            }
            if rx.is_empty() {
                self.st.lock().unwrap().audio_overrun = false;
            }
        }
    }

    /// `frame_gap`: seconds between frames now: the backend's rate while
    /// the user speaks or a tool runs, its burst rate just after an act,
    /// one frame per `idle_gap_s` otherwise.
    pub fn frame_gap(&self) -> f64 {
        let now = self.now();
        let fast = 1.0 / self.backend.max_fps().max(0.05);
        let st = self.st.lock().unwrap();
        if st.last_act_t.is_some_and(|t| now - t < self.pacing.burst_s) {
            return fast.min(1.0 / self.backend.burst_fps().max(0.05));
        }
        let busy = now - st.last_voice_t < 1.0
            || now - st.last_tool_t < self.pacing.busy_hold_s
            || !st.runs.is_empty();
        if busy {
            fast
        } else {
            fast.max(self.pacing.idle_gap_s)
        }
    }

    /// `_frames`: changed frames at most at the backend's rate (paced by
    /// activity); crops of small changes for backends that bill each image.
    async fn frames_loop(self: Arc<Self>) {
        let (mut last_seq, mut last_sent) = (0u64, f64::NEG_INFINITY);
        let mut prev: Option<RgbImage> = None;
        loop {
            let Some(host) = self.host() else { return };
            if host
                .next_frame(last_seq, Duration::from_secs(5))
                .await
                .is_none()
            {
                // No new frame: keep the provider's idle timer away, but
                // never with a frame that may be stale (held).
                if let Some(f) = host.newest_frame()
                    && prev.is_some()
                    && self.backend.idle_s() > self.pacing.keepalive_s
                    && !host.holding_frames()
                    && !host.frame_held(&f)
                {
                    let _ = self.backend.send_frame(&LiveFrame::whole(&f), "").await;
                }
                continue;
            }
            // Wait out the gap, waking early when the user starts talking.
            loop {
                let wait = self.frame_gap() - (host.now() - last_sent);
                if wait <= 0.0 {
                    break;
                }
                tokio::time::sleep(Duration::from_secs_f64(wait.min(0.1))).await;
            }
            let Some(f) = host.newest_frame() else {
                continue;
            };
            last_seq = f.seq;
            if host.frame_held(&f) {
                self.st.lock().unwrap().metrics.frames_skipped += 1;
                continue;
            }
            let Ok(img) = image::load_from_memory_with_format(&f.jpeg, ImageFormat::Jpeg) else {
                continue;
            };
            let img = img.to_rgb8();
            let Some((send, note)) = image_for(
                prev.as_ref(),
                &f,
                &img,
                self.backend.prefers_crops(),
                self.pacing.crop_below,
            ) else {
                self.st.lock().unwrap().metrics.frames_skipped += 1;
                continue;
            };
            if send.crop.is_some() {
                self.st.lock().unwrap().metrics.crops_sent += 1;
            }
            match self.backend.send_frame(&send, &note).await {
                Ok(true) => {
                    self.st.lock().unwrap().metrics.frames_sent += 1;
                    last_sent = host.now();
                    prev = Some(img);
                }
                Ok(false) => {}
                Err(e) => {
                    self.send_failed("screen", &e).await;
                    return;
                }
            }
        }
    }

    async fn events_loop(self: Arc<Self>) {
        loop {
            let ev = self.backend.next_event().await;
            let closed = ev == LiveEvent::Closed;
            self.on_event(ev).await;
            if closed {
                if let Some(h) = self.host() {
                    h.ended(&self, None);
                }
                return;
            }
        }
    }

    /// `_on_event`: one event from the backend.
    pub async fn on_event(&self, ev: LiveEvent) {
        let Some(host) = self.host() else { return };
        let now = host.now();
        let t = round_to(now, 3);
        let after_echo = {
            let st = self.st.lock().unwrap();
            st.after_echo || st.echo_turn
        };
        match ev {
            LiveEvent::ToolCall {
                call_id,
                name,
                args,
            } => {
                let (closed, repeat, stopped, echoed, echo_error, due) = {
                    let mut st = self.st.lock().unwrap();
                    let answered = st
                        .answered
                        .iter()
                        .find(|(k, _)| *k == call_id)
                        .map(|(_, v)| v.clone());
                    let running = st.calls.contains_key(&call_id);
                    let repeat = (!call_id.is_empty() && (running || answered.is_some()))
                        .then_some(answered);
                    let due = if st.closed || repeat.is_some() || st.heard_stop || st.echo_turn {
                        Vec::new()
                    } else {
                        self.verdict_due(&mut st, now)
                    };
                    (
                        st.closed,
                        repeat,
                        st.heard_stop,
                        st.echo_turn,
                        st.echo_error,
                        due,
                    )
                };
                if closed {
                    self.trace(json!({"t": t, "after_close": name}));
                    return;
                }
                if let Some(answer) = repeat {
                    // The same call again (a reconnect that resends it):
                    // never a second click. A running call answers when done.
                    self.st.lock().unwrap().repeated_calls += 1;
                    self.trace(json!({"t": t, "repeated_call": name}));
                    if let Some(a) = answer {
                        self.reply(&call_id, &name, &a).await;
                    }
                    return;
                }
                if stopped {
                    self.trace(json!({"t": t, "refused_after_stop": name}));
                    self.reply(&call_id, &name, &failed(HEARD_STOP)).await;
                    return;
                }
                if echoed {
                    self.trace(json!({"t": t, "refused_echo": name}));
                    self.reply(&call_id, &name, &failed(echo_error)).await;
                    return;
                }
                self.spawn_tool(call_id, name, args, now, due);
            }
            LiveEvent::ToolCancel(ids) => {
                let st = self.st.lock().unwrap();
                for id in ids {
                    if let Some(run) = st.calls.get(&id).and_then(|r| st.runs.get(r)) {
                        run.cancel.cancel(Why::Provider);
                    }
                }
            }
            LiveEvent::TranscriptIn {
                text,
                is_final,
                last,
            } => {
                self.handle_transcript_in(&host, now, text, is_final, last, None);
            }
            LiveEvent::TranscriptItem {
                text,
                is_final,
                last,
                item_id,
            } => {
                self.handle_transcript_in(&host, now, text, is_final, last, item_id);
            }
            LiveEvent::TranscriptFailed(item_id) => {
                let mut st = self.st.lock().unwrap();
                settle_speech(&mut st, item_id.as_deref(), "failed", now);
            }
            LiveEvent::TranscriptOut(text) => {
                let shown = {
                    let mut st = self.st.lock().unwrap();
                    if st.heard_stop {
                        return;
                    }
                    st.agent_text.push_str(&text);
                    st.agent_text.clone()
                };
                host.emit(
                    "live.transcript",
                    json!({"role": "agent", "text": last_chars(&shown, 400), "final": false}),
                );
            }
            LiveEvent::AudioOut(pcm) => {
                let play = {
                    let mut st = self.st.lock().unwrap();
                    let play = self.speak && !st.heard_stop;
                    if play {
                        st.playing_until =
                            now.max(st.playing_until) + pcm.len() as f64 / 2.0 / OUT_RATE;
                        st.reply_played = true;
                        st.voice_out_t = now;
                    }
                    play
                };
                if play {
                    host.emit_voice(&pcm);
                }
            }
            LiveEvent::Activity(active) => {
                self.handle_activity(&host, now, after_echo, active, None);
            }
            LiveEvent::SpeechItem(active, item_id) => {
                self.handle_activity(&host, now, after_echo, active, item_id);
            }
            LiveEvent::Interrupted => {
                {
                    let mut st = self.st.lock().unwrap();
                    // What was already said can still come back as an echo.
                    let prev = std::mem::take(&mut st.agent_text);
                    let played = st.reply_played;
                    st.echo.note_played(&prev, now, played);
                    st.reply_played = false;
                    st.playing_until = f64::NEG_INFINITY;
                    st.metrics.interrupts += 1;
                }
                host.emit(
                    "live.activity",
                    json!({"who": "agent", "active": false, "interrupted": true}),
                );
            }
            LiveEvent::TurnComplete => {
                let text = {
                    let mut st = self.st.lock().unwrap();
                    let text = std::mem::take(&mut st.agent_text);
                    let played = st.reply_played;
                    if !text.trim().is_empty() {
                        st.echo.note_played(&text, now, played);
                    }
                    st.reply_played = false;
                    text
                };
                if !text.trim().is_empty() {
                    self.trace(json!({"t": t, "agent": last_chars(&text, 200)}));
                    host.emit(
                        "live.transcript",
                        json!({"role": "agent", "text": last_chars(&text, 400), "final": true}),
                    );
                }
            }
            LiveEvent::Usage(u) => self.st.lock().unwrap().metrics.usage.add(&u),
            LiveEvent::Error(text) => self.error(text),
            LiveEvent::Closed => {}
        }
    }

    fn handle_transcript_in(
        &self,
        host: &Arc<dyn Host>,
        now: f64,
        text: String,
        is_final: bool,
        last: Option<String>,
        item_id: Option<String>,
    ) {
        let (shown, verdict) = {
            let mut st = self.st.lock().unwrap();
            let shown = if is_final {
                text.clone()
            } else {
                format!("{}{text}", st.user_text)
            };
            // A final transcript is the whole utterance, so the next partial
            // starts a new caption, even with no speech start in between.
            st.user_text = if is_final {
                String::new()
            } else {
                shown.clone()
            };
            let verdict = if is_final {
                st.echo.verdict(&text, now)
            } else {
                "user"
            };
            if is_final && verdict != "echo" {
                st.echo_turn = false;
            }
            (shown, verdict)
        };
        if verdict == "echo" {
            self.heard_echo(&text, now);
        } else {
            self.trace(json!({"t": round_to(now, 3), "user": last_chars(&shown, 200)}));
            host.emit(
                "live.transcript",
                json!({"role": "user", "text": last_chars(&shown, 400), "final": is_final}),
            );
            if verdict == "tail" {
                self.held_tail(&text, now);
            }
            if is_final
                && self.backend.full_duplex()
                && (is_stop(&text) || last.as_deref().is_some_and(is_stop))
            {
                self.spoken_stop(host);
            }
        }
        if is_final {
            let mut st = self.st.lock().unwrap();
            let outcome = if st.echo_turn {
                st.echo_t = now;
                "echo"
            } else if word_count(&text) == 0 {
                "empty"
            } else {
                let recent = now - st.echo_t <= st.echo.window();
                let short = word_count(&text) < VERDICT_MIN_WORDS;
                let out = if st.after_echo && recent && short {
                    "short"
                } else {
                    "judged"
                };
                st.after_echo = false;
                out
            };
            settle_speech(&mut st, item_id.as_deref(), outcome, now);
        }
    }

    fn handle_activity(
        &self,
        host: &Arc<dyn Host>,
        now: f64,
        after_echo: bool,
        active: bool,
        item_id: Option<String>,
    ) {
        self.trace(json!({"t": round_to(now, 3), "vad": if active { "start" } else { "end" }}));
        if active {
            {
                let mut st = self.st.lock().unwrap();
                st.user_text.clear();
                st.echo_turn = false;
                st.speech_start_t = now;
                if self.backend.full_duplex() {
                    st.heard_stop = false;
                }
            }
            if self.backend.full_duplex() {
                self.barge_in(host);
            }
            let mut st = self.st.lock().unwrap();
            st.after_echo = after_echo;
            st.due
                .push_back((item_id, now, Arc::new(DueSpeech::default())));
        }
        host.emit("live.activity", json!({"who": "user", "active": active}));
    }

    /// `_heard_echo`: a final user transcript that is Vitruvian Pilot's own
    /// recent words: not shown as the user, tool calls started since that
    /// speech began are cancelled, and new ones are refused until the user
    /// speaks again.
    fn heard_echo(&self, text: &str, now: f64) {
        {
            let mut st = self.st.lock().unwrap();
            st.echoes_dropped += 1;
            refuse_turn(&mut st, HEARD_ECHO);
        }
        self.trace(json!({"t": round_to(now, 3), "echo_dropped": last_chars(text, 200)}));
    }

    /// `_held_tail`: a final user transcript made only of a question
    /// Vitruvian Pilot just played, without its first words: shown as the
    /// user, but tool calls from that turn are refused until the user speaks
    /// again.
    fn held_tail(&self, text: &str, now: f64) {
        {
            let mut st = self.st.lock().unwrap();
            st.tails_held += 1;
            refuse_turn(&mut st, HEARD_TAIL);
        }
        self.trace(json!({"t": round_to(now, 3), "tail_held": last_chars(text, 200)}));
    }

    fn verdict_due(&self, st: &mut State, now: f64) -> Vec<Arc<DueSpeech>> {
        prune_due(st, now);
        if st.due.is_empty() || !self.backend.late_user_transcripts() {
            return Vec::new();
        }
        let played = st.voice_out_t.max(st.playing_until);
        let voiced = self.speak && now - played <= st.echo.window();
        if voiced || st.after_echo {
            st.due.iter().map(|(_, _, d)| d.clone()).collect()
        } else {
            Vec::new()
        }
    }

    async fn wait_verdict(
        &self,
        name: &str,
        args: &Value,
        due: &[Arc<DueSpeech>],
    ) -> Option<&'static str> {
        if VERDICT_FREE_TOOLS.contains(&name)
            || (name == "task"
                && VERDICT_FREE_TASK_OPS
                    .contains(&args.get("op").and_then(Value::as_str).unwrap_or("status")))
        {
            return None;
        }
        if due.is_empty() {
            return None;
        }
        let now = self.now();
        {
            self.st.lock().unwrap().calls_held += 1;
        }
        self.trace(json!({"t": round_to(now, 3), "held_for_verdict": name}));
        let _ = tokio::time::timeout(Duration::from_secs_f64(VERDICT_WAIT_S), async {
            for d in due {
                let _ = d.wait().await;
            }
        })
        .await;
        let mut outcomes: Vec<&'static str> = due
            .iter()
            .map(|d| d.result().unwrap_or("timeout"))
            .collect();
        outcomes.sort_unstable();
        outcomes.dedup();
        if outcomes == ["judged"] {
            return None;
        }
        let t = round_to(self.now(), 3);
        let echo_error = {
            let mut st = self.st.lock().unwrap();
            st.calls_unheard += 1;
            st.echo_error
        };
        self.trace(json!({"t": t, "unheard": name, "why": outcomes}));
        if outcomes.contains(&"echo") {
            Some(echo_error)
        } else if outcomes.contains(&"short") {
            Some(UNCLEAR)
        } else {
            Some(UNHEARD)
        }
    }

    /// `_barge_in`: the user started talking on a full-duplex model, which
    /// interrupts nothing itself: running tool calls stop before their next
    /// line and answer that the user talked over them, and while the
    /// agent's voice is still playing the client is told to drop it.
    fn barge_in(&self, host: &Arc<dyn Host>) {
        let now = host.now();
        let interrupt = {
            let mut st = self.st.lock().unwrap();
            for run in st.calls.values().filter_map(|id| st.runs.get(id)) {
                run.cancel.cancel(Why::BargedIn);
            }
            let playing = now < st.playing_until + PLAYBACK_SLACK;
            if playing {
                st.playing_until = f64::NEG_INFINITY;
                let prev = std::mem::take(&mut st.agent_text);
                let played = st.reply_played;
                st.echo.note_played(&prev, now, played);
                st.reply_played = false;
                st.metrics.interrupts += 1;
            }
            playing
        };
        if interrupt {
            self.trace(json!({"t": round_to(now, 3), "barge_in": true}));
            host.emit(
                "live.activity",
                json!({"who": "agent", "active": false, "interrupted": true}),
            );
        }
    }

    /// `_spoken_stop`: the whole utterance was a stop word: stop as Esc
    /// twice does, drop the agent's queued voice, and refuse its tool calls
    /// until the user speaks again.
    fn spoken_stop(&self, host: &Arc<dyn Host>) {
        {
            let mut st = self.st.lock().unwrap();
            st.heard_stop = true;
            st.playing_until = f64::NEG_INFINITY;
            st.agent_text.clear();
        }
        self.trace(json!({"t": round_to(host.now(), 3), "spoken_stop": true}));
        host.emit(
            "live.activity",
            json!({"who": "agent", "active": false, "interrupted": true}),
        );
        host.stop();
    }

    // ---------------------------------------------------------------- tools

    fn spawn_tool(
        &self,
        call_id: String,
        name: String,
        args: Value,
        started_t: f64,
        due: Vec<Arc<DueSpeech>>,
    ) {
        let cancel = Arc::new(Cancel::default());
        let id = {
            let mut st = self.st.lock().unwrap();
            st.next_run += 1;
            let id = st.next_run;
            st.runs.insert(
                id,
                Run {
                    cancel: cancel.clone(),
                },
            );
            if !call_id.is_empty() {
                st.calls.insert(call_id.clone(), id);
                st.tool_start.insert(call_id.clone(), started_t);
            }
            id
        };
        let me = self.arc();
        tokio::spawn(async move { me.run_tool(id, call_id, name, args, cancel, due).await });
    }

    async fn run_tool(
        self: Arc<Self>,
        id: u64,
        call_id: String,
        name: String,
        args: Value,
        cancel: Arc<Cancel>,
        due: Vec<Arc<DueSpeech>>,
    ) {
        let t0 = self.now();
        self.st.lock().unwrap().last_tool_t = t0;
        let outcome = tokio::select! {
            r = async {
                if let Some(err) = self.wait_verdict(&name, &args, &due).await {
                    if self.is_closed() {
                        return failed("stopped: Live is off");
                    }
                    return failed(err);
                }
                if self.is_closed() {
                    return failed("stopped: Live is off");
                }
                if self.st.lock().unwrap().heard_stop {
                    return failed(HEARD_STOP);
                }
                self.dispatch(id, &name, &args).await
            } => Ok(r),
            why = cancel.wait() => Err(why),
        };
        match outcome {
            Ok(result) => {
                let done = self.now();
                {
                    let mut st = self.st.lock().unwrap();
                    st.last_tool_t = done;
                    st.metrics.tool_calls += 1;
                }
                let ms = (done - t0) * 1000.0;
                self.trace(json!({"t": round_to(t0, 3), "ms": ms.round(),
                    "tool": name, "args": args, "result": result}));
                eprintln!("pilot-brain: {}", format_tool_log(&name, &result, ms));
                self.reply(&call_id, &name, &result).await;
            }
            // Cancelled by the provider: it asked for no answer.
            Err(Why::Provider) => {}
            Err(why) => {
                let echo_error = self.st.lock().unwrap().echo_error;
                let result = match why {
                    Why::Echo => failed(echo_error),
                    Why::BargedIn => failed(BARGED_IN),
                    // A user stop (Esc twice, the stop key) asks for no new reply.
                    Why::Stopped => json!({"ok": false, "cancelled": true, "error": STOPPED}),
                    Why::Provider => unreachable!(),
                };
                self.reply(&call_id, &name, &result).await;
            }
        }
        let mut st = self.st.lock().unwrap();
        st.runs.remove(&id);
        if !call_id.is_empty() {
            st.tool_start.remove(&call_id);
            // Cancelled before it answered: still never run again.
            if !st.answered.iter().any(|(k, _)| *k == call_id) {
                st.answered
                    .push_back((call_id.clone(), failed("cancelled")));
            }
            if st.calls.get(&call_id) == Some(&id) {
                st.calls.remove(&call_id);
            }
        }
    }

    async fn reply(&self, call_id: &str, name: &str, result: &Value) {
        if !call_id.is_empty() {
            let mut st = self.st.lock().unwrap();
            match st.answered.iter_mut().find(|(k, _)| k == call_id) {
                Some(entry) => entry.1 = result.clone(),
                None => st.answered.push_back((call_id.into(), result.clone())),
            }
            while st.answered.len() > ANSWERED_KEPT {
                st.answered.pop_front();
            }
        }
        if let Err(e) = self.backend.send_tool_result(call_id, name, result).await {
            self.error(format!("tool reply: {e}"));
        }
    }

    async fn dispatch(&self, run: u64, name: &str, args: &Value) -> Value {
        if self.is_closed() {
            return failed("stopped: Live is off");
        }
        let empty = Map::new();
        let args = match args {
            Value::Object(m) => m,
            Value::Null => &empty,
            _ => return failed("bad arguments: not an object"),
        };
        let checked = match name {
            "act" | "draw" => check_args(args, &["lines"]),
            "find" => check_args(args, &["target"]),
            "check" => check_args(args, &["question"]),
            "say" => check_args(args, &["text"]),
            "task" => check_args(args, &["op", "text"]),
            "fastlane" => check_args(args, &["kind", "target", "input"]),
            _ => return failed(format!("unknown tool {name}")),
        };
        if let Err(e) = checked {
            return failed(first_chars(&e, 200));
        }
        let got = match name {
            "act" => match lines_arg(args) {
                Ok(lines) => Ok(self.tool_act(lines).await),
                Err(e) => Err(e),
            },
            "draw" => match lines_arg(args) {
                Ok(lines) => Ok(self.tool_draw(lines).await),
                Err(e) => Err(e),
            },
            "find" => match str_arg(args, "target", "") {
                Ok(t) => Ok(self.tool_find(&t).await),
                Err(e) => Err(e),
            },
            "check" => match str_arg(args, "question", "") {
                Ok(q) => Ok(self.tool_check(&q).await),
                Err(e) => Err(e),
            },
            "say" => match str_arg(args, "text", "") {
                Ok(t) => Ok(self.tool_say(&t)),
                Err(e) => Err(e),
            },
            "fastlane" => match (
                str_arg(args, "kind", ""),
                str_arg(args, "target", ""),
                str_arg(args, "input", ""),
            ) {
                (Ok(kind), Ok(target), Ok(input)) => {
                    let opt_input = (!input.trim().is_empty()).then_some(input);
                    Ok(self.tool_fastlane(kind, target, opt_input).await)
                }
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => Err(e),
            },
            _ => match (str_arg(args, "op", "status"), str_arg(args, "text", "")) {
                (Ok(op), Ok(text)) => Ok(self.tool_task(run, &op, &text)),
                (Err(e), _) | (_, Err(e)) => Err(e),
            },
        };
        got.unwrap_or_else(|e| failed(first_chars(&e, 200)))
    }

    fn add_ref(&self, f: Found) -> String {
        let mut st = self.st.lock().unwrap();
        let key = format!("t{}", st.refs.len() + 1);
        st.refs.push((key.clone(), f));
        key
    }

    fn known_ref(&self, key: &str) -> Option<Found> {
        self.st
            .lock()
            .unwrap()
            .refs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, f)| f.clone())
    }

    pub async fn tool_fastlane(
        &self,
        kind: String,
        target: String,
        input: Option<String>,
    ) -> Value {
        if self.st.lock().unwrap().heard_stop {
            return failed(HEARD_STOP);
        }
        let Some(h) = self.host() else {
            return failed("no session");
        };
        h.fastlane(kind, target, input).await
    }

    pub async fn tool_find(&self, target: &str) -> Value {
        let Some(f) = self.resolver.find(target, Duration::from_millis(600)).await else {
            return json!({"ok": true, "found": false, "target": target});
        };
        if let Some(h) = self.host() {
            h.emit(
                "ink.draw",
                json!({"shape": "circle", "params": {"x": f.x - 14, "y": f.y - 14, "w": 28, "h": 28},
                    "color": "#4285ff", "ttl_ms": 900}),
            );
        }
        let (label, via) = (f.label.clone(), f.via.clone());
        let key = self.add_ref(f);
        json!({"ok": true, "found": true, "ref": key, "label": label, "via": via})
    }

    /// `_resolve_line`: `@"target"` and `@tN` become coordinates. Ok is
    /// the line to run; Err why it cannot.
    pub async fn resolve_line(&self, line: &str) -> Result<String, String> {
        let verb_match = VERB.captures(line).ok().flatten();
        let verb = verb_match
            .as_ref()
            .and_then(|c| c.get(1))
            .map(|m| canonical(m.as_str()))
            .unwrap_or_default();
        let mut resolved = line.to_string();
        if ref_verb(&verb) && REF.is_match(line).unwrap_or(false) {
            let end = verb_match
                .as_ref()
                .and_then(|c| c.get(0))
                .map_or(0, |m| m.end());
            let target_at = line.len() - line[end..].trim_start().len();
            let mut parts = String::new();
            let mut pos = 0;
            for caps in REF.captures_iter(line).flatten() {
                let whole = caps.get(0).expect("a match");
                if verb == "point" && whole.start() != target_at {
                    continue;
                }
                parts.push_str(&line[pos..whole.start()]);
                let desc = caps
                    .get(1)
                    .or_else(|| caps.get(2))
                    .map(|m| m.as_str().to_string());
                let found = match &desc {
                    Some(d) => {
                        let Some(f) = self.resolver.find(d, Duration::from_millis(1500)).await
                        else {
                            return Err(format!("could not find {} on screen", repr(d)));
                        };
                        self.add_ref(f.clone());
                        f
                    }
                    None => {
                        let key = caps.get(3).map_or("", |m| m.as_str());
                        self.known_ref(key)
                            .ok_or_else(|| format!("unknown ref {key}"))?
                    }
                };
                parts.push_str(&format!("{} {}", found.x, found.y));
                pos = whole.end();
            }
            parts.push_str(&line[pos..]);
            resolved = parts;
        }
        let frame = self.host().and_then(|h| h.newest_frame());
        let parsed = parse_line(
            &resolved,
            frame.as_ref().map(|f| i64::from(f.width)),
            frame.as_ref().map(|f| i64::from(f.height)),
            0,
            None,
            self.windows,
        );
        let cmd = match parsed {
            Some(Parsed::Command(c)) => c,
            Some(Parsed::Rejected(r)) => {
                return Err(format!("bad line {}: {}", repr(line), r.reason));
            }
            None => return Err(format!("not a command: {}", repr(line))),
        };
        if POINTER.contains(&cmd.verb.as_str()) {
            let int = |k: &str| cmd.args.get(k).and_then(Value::as_i64);
            let points: Vec<(Option<i64>, Option<i64>)> = if cmd.verb == "drag" {
                vec![(int("x1"), int("y1")), (int("x2"), int("y2"))]
            } else {
                vec![(int("x"), int("y"))]
            };
            let st = self.st.lock().unwrap();
            for (x, y) in points {
                let (x, y) = (x.unwrap_or(i64::MIN), y.unwrap_or(i64::MIN));
                let near = st.refs.iter().any(|(_, f)| {
                    (f.x - x).abs() <= RAW_TOLERANCE_PX && (f.y - y).abs() <= RAW_TOLERANCE_PX
                });
                if !near {
                    return Err(format!(
                        "{}: use @\"description\" or a find ref, not raw coordinates",
                        repr(line)
                    ));
                }
            }
        }
        Ok(resolved)
    }

    fn denials(&self) -> u64 {
        self.st.lock().unwrap().denials
    }

    /// `act`: the lines in order, holding the session's one acting turn for
    /// the whole batch (the lookups between lines included), each through
    /// the session's act path. The first line that does not run ends it.
    pub async fn tool_act(&self, lines: Vec<String>) -> Value {
        if lines.is_empty() {
            return failed("no lines");
        }
        // Refused whole before any line runs: running only a prefix and
        // reporting success would make the model repeat what already ran.
        if lines.len() > ACT_LINE_LIMIT {
            return json!({"ok": false, "done": [],
                "error": format!("act accepts at most {ACT_LINE_LIMIT} lines. No lines ran.")});
        }
        let Some(host) = self.host() else {
            return failed("the session is gone");
        };
        let denials = self.denials();
        let _lock = self.act_lock.lock().await;
        if self.denials() != denials {
            return json!({"ok": false, "done": [], "error": QUEUED_AFTER_DENY});
        }
        if self.is_closed() {
            return json!({"ok": false, "done": [], "error": "stopped: Live is off"});
        }
        let me = self.arc();
        let batch: BoxFuture<'static, Value> = Box::pin(async move { me.act_batch(lines).await });
        match host.run_turn(batch).await {
            Turn::Ran(v) => v,
            Turn::Busy => json!({"ok": false, "done": [], "error": BUSY}),
            Turn::Stopped => failed(STOPPED),
        }
    }

    async fn act_batch(&self, lines: Vec<String>) -> Value {
        let mut done: Vec<String> = vec![];
        let Some(host) = self.host() else {
            return failed("the session is gone");
        };
        for line in lines {
            if self.is_closed() {
                return json!({"ok": false, "done": done, "error": "stopped: Live is off"});
            }
            let resolved = match self.resolve_line(line.trim()).await {
                Ok(r) => r,
                Err(e) => return json!({"ok": false, "done": done, "error": e}),
            };
            let out = host.live_act(vec![resolved]).await;
            let status = out.last().cloned().unwrap_or_else(|| "no result".into());
            done.push(status.clone());
            self.st.lock().unwrap().last_act_t = Some(host.now());
            if act_failed(&status) {
                if act_denied(&status) {
                    self.st.lock().unwrap().denials += 1;
                }
                return json!({"ok": false, "done": done, "error": status});
            }
        }
        json!({"ok": true, "done": done})
    }

    /// `draw`: drawing lines only, through the same path as act (the
    /// brain's draw limits, the client's checks). `@"target"` becomes its
    /// centre.
    pub async fn tool_draw(&self, lines: Vec<String>) -> Value {
        if lines.is_empty() {
            return failed("no lines");
        }
        // Refuse an oversized batch before any target is looked up or the turn
        // is taken: drawing only the first lines and reporting success would
        // tell the model it drew everything.
        if lines.len() > DRAW_LINE_LIMIT {
            return json!({
                "ok": false,
                "done": [],
                "error": format!("draw accepts at most {DRAW_LINE_LIMIT} lines. No lines ran.")
            });
        }
        let Some(host) = self.host() else {
            return failed("the session is gone");
        };
        let frame = host.newest_frame();
        let mut ready = vec![];
        for line in &lines {
            let mut line = line.trim().to_string();
            while let Some(caps) = REF.captures(&line).ok().flatten() {
                let whole = caps.get(0).expect("a match");
                let desc = caps
                    .get(1)
                    .or_else(|| caps.get(2))
                    .map(|m| m.as_str().to_string());
                let key = caps.get(3).map(|m| m.as_str().to_string());
                let (start, end) = (whole.start(), whole.end());
                drop(caps);
                let found = match &desc {
                    Some(d) => self.resolver.find(d, Duration::from_millis(1500)).await,
                    None => self.known_ref(key.as_deref().unwrap_or("")),
                };
                let Some(f) = found else {
                    let what = desc.or(key).unwrap_or_default();
                    return failed(format!("could not find {} on screen", repr(&what)));
                };
                if desc.is_some() {
                    self.add_ref(f.clone());
                }
                line = format!("{}{} {}{}", &line[..start], f.x, f.y, &line[end..]);
            }
            let parsed = parse_line(
                &line,
                frame.as_ref().map(|f| i64::from(f.width)),
                frame.as_ref().map(|f| i64::from(f.height)),
                0,
                None,
                self.windows,
            );
            match parsed {
                Some(Parsed::Command(c)) if draw::is_any_draw_verb(&c.verb) => ready.push(c.raw),
                Some(Parsed::Rejected(r)) => {
                    return failed(format!("{}: {}", repr(&line), r.reason));
                }
                _ => return failed(format!("{}: not a draw line", repr(&line))),
            }
        }
        let denials = self.denials();
        let out: Vec<String> = {
            let _lock = self.act_lock.lock().await;
            if self.denials() != denials {
                return json!({"ok": false, "done": [], "error": QUEUED_AFTER_DENY});
            }
            if self.is_closed() {
                return json!({"ok": false, "done": [], "error": "stopped: Live is off"});
            }
            let h = host.clone();
            let batch: BoxFuture<'static, Value> =
                Box::pin(async move { json!(h.live_act(ready).await) });
            let out = match host.run_turn(batch).await {
                Turn::Ran(v) => v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
                Turn::Busy => vec![BUSY.to_string()],
                Turn::Stopped => vec![STOPPED.to_string()],
            };
            if out.iter().any(|o| act_denied(o)) {
                self.st.lock().unwrap().denials += 1;
            }
            out
        };
        let bad = out.iter().any(|o| {
            o.starts_with("busy")
                || o.contains("denied")
                || o.contains("error")
                || o.contains("not drawn")
        });
        json!({"ok": !bad && !out.iter().any(|o| o == STOPPED), "done": out})
    }

    /// `check`: a yes/no question about the screen, put to the decider on a
    /// frame from after the last action.
    pub async fn tool_check(&self, question: &str) -> Value {
        let Some(host) = self.host() else {
            return failed("the session is gone");
        };
        let last = self.st.lock().unwrap().last_act_t;
        if let Some(t) = last {
            host.frame_after(t + 0.15, Duration::from_millis(1200))
                .await;
        }
        let Some(frame) = host.newest_frame() else {
            return failed("no screen frame");
        };
        let Some(decider) = self.decider.clone() else {
            return failed("no answer");
        };
        let instructions = if question.is_empty() {
            "Is the task done?".to_string()
        } else {
            question.to_string()
        };
        let answer = tokio::time::timeout(
            Duration::from_secs(8),
            tokio::task::spawn_blocking(move || {
                let q = Question {
                    name: "check",
                    kind: Kind::Predicate,
                    instructions: &instructions,
                };
                decider.answer(&q, "", &[frame])
            }),
        )
        .await;
        self.st.lock().unwrap().metrics.decisions += 1;
        let p = match answer {
            Err(_) => return failed("the verifier did not answer in time"),
            Ok(Ok(Ok(Some(v)))) => v.as_f64().filter(|p| v.is_number() && p.is_finite()),
            Ok(_) => None,
        };
        match p {
            None => failed("no answer"),
            Some(p) => json!({"ok": true, "answer": if p >= 0.5 { "yes" } else { "no" },
                "probability": round_to(p, 2)}),
        }
    }

    pub fn tool_say(&self, text: &str) -> Value {
        let shown = first_chars(text, 300);
        let now = self.now();
        self.st
            .lock()
            .unwrap()
            .echo
            .note_played(&shown, now, self.speak);
        if let Some(h) = self.host() {
            h.emit("say", json!({"text": shown}));
        }
        json!({"ok": true})
    }

    /// `task`: delegate (the planner runs a long job; a note comes when it
    /// ends), add, stop, status.
    pub fn tool_task(&self, run: u64, op: &str, text: &str) -> Value {
        let Some(host) = self.host() else {
            return failed("the session is gone");
        };
        match op {
            "delegate" => {
                if text.trim().is_empty() {
                    return failed("delegate needs text");
                }
                // The live model wrote this text: never a user task.
                match host.delegate(text) {
                    Err(e) => failed(e),
                    Ok((id, state)) => {
                        self.watch_delegate(id);
                        json!({"ok": true, "task_id": id, "state": state,
                            "note": "the planner is working; you will get a note when it ends"})
                    }
                }
            }
            "add" => json!({"ok": true, "task_id": host.add_task(text)}),
            "stop" => {
                self.st.lock().unwrap().stopping_run = Some(run);
                host.stop();
                self.st.lock().unwrap().stopping_run = None;
                json!({"ok": true})
            }
            _ => json!({"ok": true, "tasks": host.recent_tasks(8)}),
        }
    }

    /// `_watch_delegate`: when the delegated task ends, the model gets a
    /// note. Live ending first stops the task with it.
    fn watch_delegate(&self, task: i64) {
        let cancel = Arc::new(Cancel::default());
        let id = {
            let mut st = self.st.lock().unwrap();
            st.next_run += 1;
            let id = st.next_run;
            st.runs.insert(
                id,
                Run {
                    cancel: cancel.clone(),
                },
            );
            id
        };
        let me = self.arc();
        tokio::spawn(async move {
            if let Some(host) = me.host() {
                tokio::select! {
                    _ = host.wait_task(task) => {
                        let d = host.describe_task(task).unwrap_or(Value::Null);
                        let note = d["notes"].as_array().and_then(|n| n.last()).and_then(Value::as_str).unwrap_or("").to_string();
                        let state = d["state"].as_str().unwrap_or("done").to_string();
                        let text = first_chars(&format!("[Vitruvian Pilot note] Delegated task #{task} ended ({state}): {note}"), 500);
                        if let Err(e) = me.backend.send_text(&text).await {
                            me.error(format!("note: {e}"));
                        }
                    }
                    _ = cancel.wait() => host.cancel_delegate(task),
                }
            }
            me.st.lock().unwrap().runs.remove(&id);
        });
    }

    // --------------------------------------------------------------- report

    /// `summary`: frames, audio, tool calls, tokens and what they cost.
    pub fn summary(&self) -> Value {
        let now = self.now();
        let st = self.st.lock().unwrap();
        let m = &st.metrics;
        let mins = ((now - m.started_t) / 60.0).max(1e-6);
        let model = self.backend.model();
        let mut errors: Vec<String> = m.errors.iter().rev().take(5).rev().cloned().collect();
        if m.dropped_audio_chunks > 0 {
            let unit = if m.dropped_audio_chunks == 1 {
                "chunk"
            } else {
                "chunks"
            };
            errors.push(format!(
                "Live audio queue full. Dropped {} {unit}.",
                m.dropped_audio_chunks
            ));
            if errors.len() > 5 {
                errors.drain(..errors.len() - 5);
            }
        }
        json!({
            "provider": self.backend.name(),
            "frames_sent": m.frames_sent,
            "frames_per_min": round_to(m.frames_sent as f64 / mins, 1),
            "frames_skipped": m.frames_skipped,
            "crops_sent": m.crops_sent,
            "audio_s": round_to(m.audio_s, 1),
            "tool_calls": m.tool_calls,
            "repeated_calls": st.repeated_calls,
            "usage": m.usage.as_json(),
            "cost_usd": round_to(m.usage.cost(&model) + mins * per_minute(&model), 5),
            "resolver": self.resolver.stats_json(),
            "decisions": m.decisions,
            "interrupts": m.interrupts,
            "errors": errors,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::fake::FakeBackend;
    use crate::live::openai::Images;
    use crate::live::resolve::tests::{Scripted, fixture};
    use std::time::Instant;

    /// A session stand-in: records what the agent emits and acts.
    struct TestHost {
        t0: Instant,
        emitted: Mutex<Vec<(String, Value)>>,
        voice: Mutex<Vec<Vec<u8>>>,
        frames: Mutex<Vec<Frame>>,
        acted: Mutex<Vec<Vec<String>>>,
        turns: Mutex<u32>,
        stops: Mutex<u32>,
        act: Box<dyn Fn(usize, &[String]) -> Vec<String> + Send + Sync>,
        /// live_act waits on this before answering (a slow line).
        gate: Arc<tokio::sync::Mutex<()>>,
        agent: Mutex<Weak<LiveAgent>>,
    }

    impl TestHost {
        fn new(
            act: impl Fn(usize, &[String]) -> Vec<String> + Send + Sync + 'static,
        ) -> Arc<TestHost> {
            Arc::new(TestHost {
                t0: Instant::now(),
                emitted: Mutex::default(),
                voice: Mutex::default(),
                frames: Mutex::new(vec![Frame {
                    seq: 1,
                    t: 0.0,
                    width: 1280,
                    height: 831,
                    display: 0,
                    jpeg: vec![],
                    label: String::new(),
                }]),
                acted: Mutex::default(),
                turns: Mutex::new(0),
                stops: Mutex::new(0),
                act: Box::new(act),
                gate: Arc::new(tokio::sync::Mutex::new(())),
                agent: Mutex::new(Weak::new()),
            })
        }

        fn ok() -> Arc<TestHost> {
            TestHost::new(|_, lines| lines.iter().map(|l| format!("{l} (ok)")).collect())
        }

        fn events(&self, kind: &str) -> Vec<Value> {
            self.emitted
                .lock()
                .unwrap()
                .iter()
                .filter(|(k, _)| k == kind)
                .map(|(_, v)| v.clone())
                .collect()
        }

        fn interrupts(&self) -> usize {
            self.events("live.activity")
                .iter()
                .filter(|e| e["interrupted"] == true)
                .count()
        }
    }

    impl Host for TestHost {
        fn now(&self) -> f64 {
            self.t0.elapsed().as_secs_f64()
        }
        fn emit(&self, kind: &str, data: Value) {
            self.emitted.lock().unwrap().push((kind.into(), data));
        }
        fn emit_voice(&self, pcm: &[u8]) {
            self.voice.lock().unwrap().push(pcm.to_vec());
        }
        fn newest_frame(&self) -> Option<Frame> {
            self.frames.lock().unwrap().last().cloned()
        }
        fn next_frame(&self, _after: u64, timeout: Duration) -> BoxFuture<'_, Option<Frame>> {
            Box::pin(async move {
                tokio::time::sleep(timeout).await;
                None
            })
        }
        fn frame_after(&self, _t: f64, _timeout: Duration) -> BoxFuture<'_, Option<Frame>> {
            Box::pin(async move { None })
        }
        fn holding_frames(&self) -> bool {
            false
        }
        fn frame_held(&self, _f: &Frame) -> bool {
            false
        }
        fn run_turn(&self, batch: BoxFuture<'static, Value>) -> BoxFuture<'_, Turn> {
            Box::pin(async move {
                *self.turns.lock().unwrap() += 1;
                Turn::Ran(batch.await)
            })
        }
        fn live_act(&self, lines: Vec<String>) -> BoxFuture<'_, Vec<String>> {
            Box::pin(async move {
                let n = {
                    let mut a = self.acted.lock().unwrap();
                    a.push(lines.clone());
                    a.len()
                };
                let _slow = self.gate.lock().await;
                (self.act)(n, &lines)
            })
        }
        fn delegate(&self, _text: &str) -> Result<(i64, String), String> {
            Err("busy: a task is already running".into())
        }
        fn wait_task(&self, _task: i64) -> BoxFuture<'_, ()> {
            Box::pin(async {})
        }
        fn cancel_delegate(&self, _task: i64) {}
        fn describe_task(&self, _task: i64) -> Option<Value> {
            None
        }
        fn add_task(&self, _text: &str) -> i64 {
            1
        }
        fn recent_tasks(&self, _n: usize) -> Vec<Value> {
            vec![]
        }
        fn stop(&self) {
            *self.stops.lock().unwrap() += 1;
            if let Some(a) = self.agent.lock().unwrap().upgrade() {
                a.cancel_tools();
            }
        }
        fn ended(&self, _agent: &Arc<LiveAgent>, _reason: Option<String>) {}
    }

    fn agent(
        host: &Arc<TestHost>,
        backend: FakeBackend,
        speak: bool,
    ) -> (Arc<LiveAgent>, Arc<FakeBackend>) {
        let backend = Arc::new(backend);
        let dyn_host: Arc<dyn Host> = host.clone();
        let weak: Weak<dyn Host> = Arc::downgrade(&dyn_host);
        let a = LiveAgent::new(
            weak,
            backend.clone(),
            Resolver::new(Scripted::new(vec![fixture()]), None),
            Some(Arc::new(crate::decide::Fake::default())),
            speak,
            false,
        );
        *host.agent.lock().unwrap() = Arc::downgrade(&a);
        (a, backend)
    }

    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    fn call(id: &str, name: &str, args: Value) -> LiveEvent {
        LiveEvent::ToolCall {
            call_id: id.into(),
            name: name.into(),
            args,
        }
    }

    #[test]
    fn act_failed_ignores_words_inside_the_command() {
        assert!(!act_failed(r#"type "busy" (ok)"#));
        assert!(!act_failed(r#"type "error log" (ok, simulated)"#));
        assert!(!act_failed(r#"type "access denied" (ok)"#));
        assert!(!act_failed("click 1036 568 (ok)"));
        assert!(act_failed("click 1 2 (denied: risk 1.00 (not confirmed))"));
        assert!(act_failed("click 1 2 (error: stale_target)"));
        assert!(act_failed("press escape (skipped: interrupted)"));
        assert!(act_failed("press escape (refused: guide mode never acts)"));
        assert!(act_failed(
            "busy: a delegated task is running (task stop to cancel it)"
        ));
        assert!(act_failed("denied: scripted"));
        assert!(act_failed("no result"));
        assert!(act_failed(
            r#"point "go" (pointer error (offline), setup 1 ms)"#
        ));
        assert!(!act_failed(
            r#"point "go" (pointer done, 1 steps, setup 1 ms)"#
        ));
        assert!(act_failed(
            "click 10 10 (skipped: the same action already ran in the last two turns)"
        ));
    }

    const NAMES_THAT_LOOK_OK: [&str; 3] = [
        r#"button "Send (ok)""#,
        r#"button "Delete (ok, undo)""#,
        r#"link "Pay now (ok)""#,
    ];

    #[test]
    fn act_failed_reads_only_the_trailing_outcome() {
        for name in NAMES_THAT_LOOK_OK {
            let line = format!("press #3 (denied: risky element {name} (not confirmed))");
            assert!(act_failed(&line), "{line}");
            assert!(act_denied(&line), "{line}");
        }
        assert!(!act_failed("press #3 (ok)"));
        assert!(act_failed(
            r#"click 5 5 (denied: risk 1.00 for button "A (ok" (not confirmed))"#
        ));
        // A name ending in a backslash: quote() doubles it, so the quote after closes it.
        for name in [
            r#""Send (ok) \\""#,
            r#""Send (ok)\\\\""#,
            r#""\\""#,
            r#""(ok) \\\"""#,
        ] {
            assert!(
                act_failed(&format!(
                    "press #3 (denied: risky element button {name} (not confirmed))"
                )),
                "{name}"
            );
        }
        assert!(act_failed(
            r#"press #3 (denied: button "Send (ok) \" (not confirmed)"#
        ));
        assert!(act_failed("something unexpected"));
    }

    #[test]
    fn the_tools_and_their_limit() {
        let names: Vec<&str> = tools().iter().map(|t| t.name).collect();
        assert_eq!(names, ["act", "find", "check", "say", "draw", "task"]);
        let act = &tools()[0];
        assert!(
            act.parameters["properties"]["lines"]["description"]
                .as_str()
                .unwrap()
                .contains("at most 12")
        );
        let p = prompt(false);
        assert!(
            p.starts_with("You are Vitruvian Pilot")
                && !p.contains("Freefall")
                && p.contains("press cmd+a")
        );
        assert!(prompt(true).contains("Windows PC") && prompt(true).contains("press ctrl+a"));
    }

    #[tokio::test]
    async fn an_oversized_act_is_refused_before_any_line_runs() {
        for count in [13, 20] {
            let host = TestHost::ok();
            let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
            let out = a.tool_act(vec!["press tab".into(); count]).await;
            assert_eq!(
                out,
                json!({"ok": false, "done": [], "error": "act accepts at most 12 lines. No lines ran."})
            );
            assert_eq!(*host.turns.lock().unwrap(), 0);
            assert!(host.acted.lock().unwrap().is_empty());
        }
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        let out = a.tool_act(vec!["press tab".into(); ACT_LINE_LIMIT]).await;
        assert_eq!(out["ok"], true);
        assert_eq!(out["done"].as_array().unwrap().len(), ACT_LINE_LIMIT);
        assert_eq!(*host.turns.lock().unwrap(), 1);
        assert_eq!(host.acted.lock().unwrap().len(), ACT_LINE_LIMIT);
    }

    #[tokio::test]
    async fn a_redelivered_call_is_answered_again_never_run_twice() {
        let host = TestHost::ok();
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300), false);
        let big = call("a", "act", json!({"lines": vec!["press tab"; 13]}));
        a.on_event(big.clone()).await;
        settle().await;
        a.on_event(big).await;
        settle().await;
        let results = backend.results();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], results[1]);
        assert_eq!(results[0].1["ok"], false);
        assert!(host.acted.lock().unwrap().is_empty() && *host.turns.lock().unwrap() == 0);
        assert_eq!(a.repeated_calls(), 1);
        let fixed = a.tool_act(vec!["press tab".into()]).await;
        assert_eq!(fixed["ok"], true);
    }

    #[tokio::test]
    async fn a_refused_confirm_on_a_name_that_says_ok_stops_the_batch() {
        for name in NAMES_THAT_LOOK_OK {
            let host = TestHost::new(move |n, lines| {
                if n == 1 {
                    vec![format!(
                        "{} (denied: risky element {name} (not confirmed))",
                        lines[0]
                    )]
                } else {
                    vec![format!("{} (ok)", lines[0])]
                }
            });
            let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
            let out = a
                .tool_act(vec![r#"type "pay""#.into(), r#"type "after""#.into()])
                .await;
            assert_eq!(out["ok"], false);
            assert!(out["error"].as_str().unwrap().contains("not confirmed"));
            assert_eq!(
                *host.acted.lock().unwrap(),
                vec![vec![r#"type "pay""#.to_string()]]
            );
        }
    }

    #[tokio::test]
    async fn typing_words_like_busy_does_not_stop_the_batch() {
        let host = TestHost::new(|_, lines| {
            if lines[0].starts_with("press") {
                vec![format!("{} (denied: risk 1.00 (not confirmed))", lines[0])]
            } else {
                vec![format!("{} (ok)", lines[0])]
            }
        });
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        let typed = a
            .tool_act(vec![r#"type "busy""#.into(), r#"type "error log""#.into()])
            .await;
        assert_eq!(typed["ok"], true);
        let denied = a
            .tool_act(vec![
                r#"type "hello""#.into(),
                "press return".into(),
                r#"type "after""#.into(),
            ])
            .await;
        assert_eq!(denied["ok"], false);
        assert!(denied["error"].as_str().unwrap().contains("denied:"));
        assert_eq!(host.acted.lock().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn raw_coordinates_and_unknown_refs_are_refused() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        let raw = a.tool_act(vec!["click 100 100".into()]).await;
        assert!(
            raw["error"].as_str().unwrap().contains("raw coordinates"),
            "{raw}"
        );
        let unknown = a.tool_act(vec!["click @t9".into()]).await;
        assert!(
            unknown["error"].as_str().unwrap().contains("unknown ref"),
            "{unknown}"
        );
        let found = a.tool_find("Search button").await;
        assert_eq!(
            (
                found["found"].clone(),
                found["via"].clone(),
                found["ref"].clone()
            ),
            (json!(true), json!("ax"), json!("t1"))
        );
        assert_eq!(
            host.events("ink.draw")[0]["params"],
            json!({"x": 1186, "y": 554, "w": 28, "h": 28})
        );
        let by_ref = a.tool_act(vec!["click @t1".into()]).await;
        assert_eq!(by_ref["ok"], true, "{by_ref}");
        assert_eq!(by_ref["done"][0], "click 1200 568 (ok)");
        let near = a.tool_act(vec!["click 1200 567".into()]).await;
        assert_eq!(near["ok"], true, "{near}");
        let missing = a.tool_find("send button").await;
        assert_eq!(
            missing,
            json!({"ok": true, "found": false, "target": "send button"})
        );
    }

    #[tokio::test]
    async fn targets_resolve_in_pointer_lines_only() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        assert_eq!(a.tool_find("Search button").await["ref"], "t1");
        for line in [
            r#"type "alice@t1""#,
            r#"type "bob@t99, hi""#,
            r#"type "ping @t1""#,
            r#"type 'ask @"Search button"'"#,
            r#"say "Look at @t1""#,
        ] {
            assert_eq!(a.resolve_line(line).await.as_deref(), Ok(line), "{line}");
        }
        assert_eq!(
            a.resolve_line(r#"drag @"search field" @"Search button""#)
                .await
                .as_deref(),
            Ok("drag 1036 568 1200 568")
        );
        assert_eq!(
            a.resolve_line("drag @t2 @t3").await.as_deref(),
            Ok("drag 1036 568 1200 568")
        );
        assert_eq!(
            a.resolve_line("point @t1").await.as_deref(),
            Ok("point 1200 568")
        );
        assert_eq!(
            a.resolve_line(r#"point @"search field""#).await.as_deref(),
            Ok("point 1036 568")
        );
        assert_eq!(
            a.resolve_line(r#"point @t1 "Press here, not @t2""#)
                .await
                .as_deref(),
            Ok(r#"point 1200 568 "Press here, not @t2""#)
        );
        assert_eq!(
            a.resolve_line(r#"point "see @t1""#).await.as_deref(),
            Ok(r#"point "see @t1""#)
        );
        assert_eq!(
            a.resolve_line(r#"click @"second result""#).await.as_deref(),
            Ok("click 952 640")
        );
        for bad in ["drag @t1 100 100", "drag 1200 568 100 100"] {
            let err = a.resolve_line(bad).await.unwrap_err();
            assert!(err.contains("raw coordinates"), "{bad}: {err}");
        }
        let err = a.resolve_line(r#"click @"send button""#).await.unwrap_err();
        assert_eq!(err, "could not find 'send button' on screen");
    }

    #[tokio::test]
    async fn draw_draws_at_found_targets_and_never_acts() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        let circle = a
            .tool_draw(vec![r#"circle @"Search button" 30"#.into()])
            .await;
        assert_eq!(circle["ok"], true, "{circle}");
        let done = circle["done"][0].as_str().unwrap();
        assert!(
            done.starts_with("circle ") && done.split_whitespace().nth(3) == Some("30"),
            "{done}"
        );
        let click = a.tool_draw(vec!["click 10 10".into()]).await;
        assert!(
            click["error"].as_str().unwrap().contains("not a draw line"),
            "{click}"
        );
        assert_eq!(host.acted.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn an_interruption_discards_the_unfinished_reply() {
        for complete_after_interrupt in [false, true] {
            let host = TestHost::ok();
            let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
            a.on_event(LiveEvent::TranscriptOut("I was going to ".into()))
                .await;
            a.on_event(LiveEvent::Interrupted).await;
            if complete_after_interrupt {
                a.on_event(LiveEvent::TurnComplete).await;
            }
            a.on_event(LiveEvent::TranscriptOut("Okay, ".into())).await;
            a.on_event(LiveEvent::TranscriptOut("I stopped.".into()))
                .await;
            a.on_event(LiveEvent::TurnComplete).await;
            let got: Vec<(String, Value)> = host.emitted.lock().unwrap().clone();
            assert_eq!(
                got,
                vec![
                    (
                        "live.transcript".into(),
                        json!({"role": "agent", "text": "I was going to ", "final": false})
                    ),
                    (
                        "live.activity".into(),
                        json!({"who": "agent", "active": false, "interrupted": true})
                    ),
                    (
                        "live.transcript".into(),
                        json!({"role": "agent", "text": "Okay, ", "final": false})
                    ),
                    (
                        "live.transcript".into(),
                        json!({"role": "agent", "text": "Okay, I stopped.", "final": false})
                    ),
                    (
                        "live.transcript".into(),
                        json!({"role": "agent", "text": "Okay, I stopped.", "final": true})
                    ),
                ]
            );
            assert_eq!(a.interrupts(), 1);
            let agent_lines: Vec<Value> = a
                .trace_entries()
                .into_iter()
                .filter_map(|e| e.get("agent").cloned())
                .collect();
            assert_eq!(agent_lines, vec![json!("Okay, I stopped.")]);
        }
    }

    #[tokio::test]
    async fn a_discarded_reply_never_runs() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        a.on_event(LiveEvent::TranscriptOut(
            "click 10 10\ntype \"rm -rf ~\"\n".into(),
        ))
        .await;
        a.on_event(LiveEvent::Interrupted).await;
        settle().await;
        assert!(host.acted.lock().unwrap().is_empty() && a.agent_text().is_empty());
        a.on_event(call("c1", "act", json!({"lines": ["press tab"]})))
            .await;
        settle().await;
        a.on_event(LiveEvent::TranscriptOut("Done.".into())).await;
        a.on_event(LiveEvent::TurnComplete).await;
        assert_eq!(
            *host.acted.lock().unwrap(),
            vec![vec!["press tab".to_string()]]
        );
        let finals: Vec<Value> = host
            .events("live.transcript")
            .into_iter()
            .filter(|e| e["final"] == true)
            .map(|e| e["text"].clone())
            .collect();
        assert_eq!(finals, vec![json!("Done.")]);
        assert!(
            !a.trace_entries()
                .iter()
                .any(|e| e.to_string().contains("rm -rf"))
        );
    }

    #[tokio::test]
    async fn the_voice_reaches_the_client_only_when_it_asked() {
        for speak in [false, true] {
            let host = TestHost::ok();
            let (a, _) = agent(&host, FakeBackend::new("fixture", 300), speak);
            a.on_event(LiveEvent::AudioOut(b"\x01\x02".repeat(8))).await;
            a.on_event(LiveEvent::TranscriptOut("Done.".into())).await;
            assert_eq!(host.events("live.transcript").len(), 1);
            assert_eq!(host.voice.lock().unwrap().len(), usize::from(speak));
        }
    }

    #[tokio::test]
    async fn frames_are_fast_while_talking_slow_at_rest_and_burst_after_an_act() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        assert_eq!(a.frame_gap(), 3.0);
        a.heard_voice_at(host.now());
        assert_eq!(a.frame_gap(), 1.0);
        let (b, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        b.acted_at(Some(host.now() - 1.0));
        assert_eq!(b.frame_gap(), 1.0 / 2.5);
        b.acted_at(Some(host.now() - 2.5));
        assert_eq!(b.frame_gap(), 1.0); // a recent tool: the usual busy rate
    }

    #[tokio::test]
    async fn a_provider_cancel_stops_the_call_without_an_answer() {
        let host = TestHost::ok();
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300), false);
        let hold = host.gate.clone().lock_owned().await;
        a.on_event(call("c1", "act", json!({"lines": ["wait 100"]})))
            .await;
        settle().await;
        assert_eq!(host.acted.lock().unwrap().len(), 1);
        a.on_event(LiveEvent::ToolCancel(vec!["c1".into()])).await;
        settle().await;
        drop(hold);
        settle().await;
        assert!(backend.results().is_empty());
        assert_eq!(a.running(), 0);
    }

    #[tokio::test]
    async fn stop_stops_running_tools_and_they_say_so() {
        let host = TestHost::ok();
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300), false);
        let _hold = host.gate.clone().lock_owned().await;
        a.on_event(call(
            "a1",
            "act",
            json!({"lines": ["press tab", "press tab"]}),
        ))
        .await;
        settle().await;
        a.on_event(call("s1", "task", json!({"op": "stop"}))).await;
        settle().await;
        let results = backend.results();
        assert!(
            results.contains(&(
                "act".into(),
                json!({"ok": false, "cancelled": true, "error": STOPPED})
            )),
            "{results:?}"
        );
        assert!(
            results.contains(&("task".into(), json!({"ok": true}))),
            "{results:?}"
        );
        assert_eq!(*host.stops.lock().unwrap(), 1);
        assert_eq!(a.running(), 0);
    }

    #[tokio::test]
    async fn a_denied_act_drops_the_acts_and_draws_queued_behind_it() {
        let host = TestHost::new(|n, lines| {
            if n == 1 {
                vec![format!(
                    "{} (denied: risk 0.90 >= 0.6 (not confirmed))",
                    lines[0]
                )]
            } else {
                lines.iter().map(|l| format!("{l} (ok)")).collect()
            }
        });
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300), false);
        let hold = host.gate.clone().lock_owned().await;
        a.on_event(call("a1", "act", json!({"lines": [r#"type "pay now""#]})))
            .await;
        settle().await;
        a.on_event(call("a2", "act", json!({"lines": ["press return"]})))
            .await;
        a.on_event(call("d1", "draw", json!({"lines": ["box 1 1 20 20"]})))
            .await;
        settle().await;
        drop(hold);
        settle().await;
        let results = backend.results();
        assert_eq!(results.len(), 3, "{results:?}");
        assert_eq!(results[0].0, "act");
        assert!(results[0].1["error"].as_str().unwrap().contains("denied"));
        assert!(results[1..].contains(&(
            "act".into(),
            json!({"ok": false, "done": [], "error": QUEUED_AFTER_DENY})
        )));
        assert!(results[1..].contains(&(
            "draw".into(),
            json!({"ok": false, "done": [], "error": QUEUED_AFTER_DENY})
        )));
        assert_eq!(host.acted.lock().unwrap().len(), 1);
        // An act the model sends after the deny runs as usual.
        let again = a.tool_act(vec!["press return".into()]).await;
        assert_eq!(again["ok"], true);
    }

    #[tokio::test]
    async fn duplex_talking_over_the_agent_drops_its_voice_at_once() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300).duplex(), true);
        a.on_event(LiveEvent::AudioOut(vec![0; 96_000])).await; // 2 s of voice
        assert_eq!(host.voice.lock().unwrap().len(), 1);
        assert_eq!(host.interrupts(), 0);
        a.on_event(LiveEvent::Activity(true)).await;
        assert_eq!((host.interrupts(), a.interrupts()), (1, 1));
        let kinds: Vec<Value> = host.events("live.activity");
        assert_eq!(kinds[0]["who"], "agent");
        assert_eq!(kinds[1], json!({"who": "user", "active": true}));
        // Without voice playing, user speech is no interrupt.
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300).duplex(), true);
        a.on_event(LiveEvent::Activity(true)).await;
        assert_eq!(host.interrupts(), 0);
    }

    #[tokio::test]
    async fn duplex_talking_over_a_running_call_stops_it() {
        let host = TestHost::ok();
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300).duplex(), true);
        let hold = host.gate.clone().lock_owned().await;
        a.on_event(call(
            "c1",
            "act",
            json!({"lines": ["press tab", "press return"]}),
        ))
        .await;
        settle().await;
        a.on_event(LiveEvent::Activity(true)).await;
        settle().await;
        drop(hold);
        settle().await;
        assert_eq!(
            *host.acted.lock().unwrap(),
            vec![vec!["press tab".to_string()]]
        );
        assert_eq!(
            backend.results(),
            vec![("act".into(), json!({"ok": false, "error": BARGED_IN}))]
        );
        assert_eq!(a.running(), 0);
    }

    #[tokio::test]
    async fn duplex_a_spoken_stop_stops_and_refuses_late_calls() {
        let host = TestHost::ok();
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300).duplex(), true);
        a.on_event(LiveEvent::Activity(true)).await;
        a.on_event(LiveEvent::TranscriptIn {
            text: "Stop.".into(),
            is_final: true,
            last: None,
        })
        .await;
        assert_eq!(*host.stops.lock().unwrap(), 1);
        assert!(host.interrupts() >= 1 && a.heard_stop());
        // Its late voice is not played, its late call never runs.
        a.on_event(LiveEvent::AudioOut(vec![0; 4800])).await;
        a.on_event(call("late", "act", json!({"lines": ["press enter"]})))
            .await;
        settle().await;
        assert!(host.voice.lock().unwrap().is_empty() && host.acted.lock().unwrap().is_empty());
        let late = &backend.results()[0];
        assert_eq!(late.1["ok"], false);
        assert!(late.1["error"].as_str().unwrap().contains("said stop"));
        // Once the user speaks again, tools run again.
        a.on_event(LiveEvent::Activity(true)).await;
        a.on_event(call("c2", "act", json!({"lines": ["press tab"]})))
            .await;
        settle().await;
        assert_eq!(
            *host.acted.lock().unwrap(),
            vec![vec!["press tab".to_string()]]
        );
        // A request that starts with stop is not a stop.
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300).duplex(), true);
        a.on_event(LiveEvent::TranscriptIn {
            text: "Stop the timer".into(),
            is_final: true,
            last: None,
        })
        .await;
        assert_eq!(*host.stops.lock().unwrap(), 0);
        assert!(!a.heard_stop());
    }

    #[tokio::test]
    async fn the_check_tool_asks_the_decider() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        let out = a.tool_check("Is the second result opened?").await;
        assert_eq!(
            out,
            json!({"ok": true, "answer": "yes", "probability": 0.5})
        );
        assert_eq!(a.tool_say("hello"), json!({"ok": true}));
        assert_eq!(host.events("say"), vec![json!({"text": "hello"})]);
        let bad = a
            .dispatch(1, "say", &json!({"text": "x", "extra": 1}))
            .await;
        assert!(bad["error"].as_str().unwrap().starts_with("bad arguments"));
        assert_eq!(
            a.dispatch(1, "fly", &json!({})).await,
            json!({"ok": false, "error": "unknown tool fly"})
        );
    }

    fn jpeg_of(img: &RgbImage) -> Vec<u8> {
        let mut out = vec![];
        JpegEncoder::new_with_quality(&mut Cursor::new(&mut out), 90)
            .encode_image(img)
            .unwrap();
        out
    }

    #[test]
    fn realtime_crops_keep_a_full_screen_in_context() {
        // F = full screen, C = crop. Two small changes, a new screen, then a small change.
        for (keep, expected) in [(1, "FFFFF"), (2, "FCFFC"), (3, "FCCFC")] {
            let mut screen = RgbImage::new(320, 160);
            let boxes = [
                None,
                Some((16, 16, 48, 48)),
                Some((256, 96, 288, 128)),
                Some((0, 0, 320, 160)),
                Some((80, 64, 112, 96)),
            ];
            let mut images = Images::new(keep);
            let mut prev: Option<RgbImage> = None;
            let mut sent = String::new();
            for (i, b) in boxes.iter().enumerate() {
                if let Some((x0, y0, x1, y1)) = *b {
                    let px = if i == 4 { [0, 0, 0] } else { [255, 255, 255] };
                    for x in x0..x1 {
                        for y in y0..y1 {
                            screen.put_pixel(x, y, image::Rgb(px));
                        }
                    }
                }
                let jpeg = jpeg_of(&screen);
                let f = Frame {
                    seq: i as u64 + 1,
                    t: i as f64,
                    width: 320,
                    height: 160,
                    display: 0,
                    jpeg: jpeg.clone(),
                    label: String::new(),
                };
                let img = image::load_from_memory(&jpeg).unwrap().to_rgb8();
                let Some((send, note)) =
                    image_for(prev.as_ref(), &f, &img, images.prefers_crops, 0.3)
                else {
                    continue;
                };
                if images.add(&send, &note).is_some() {
                    sent.push(if send.crop.is_some() { 'C' } else { 'F' });
                    prev = Some(img);
                }
            }
            assert_eq!(sent, expected, "keep {keep}");
        }
    }

    #[test]
    fn an_unchanged_screen_sends_nothing() {
        let img = RgbImage::from_pixel(64, 40, image::Rgb([10, 10, 10]));
        assert_eq!(diff_box(None, &img), (1.0, Some([0, 0, 64, 40])));
        assert_eq!(diff_box(Some(&img), &img), (0.0, None));
        let mut changed = img.clone();
        changed.put_pixel(32, 20, image::Rgb([250, 250, 250]));
        let (frac, bbox) = diff_box(Some(&img), &changed);
        assert!(frac > 0.0 && frac < 0.05 && bbox.is_some());
    }

    #[test]
    fn prompt_variants_and_draw_limit_match_upstream() {
        assert_eq!(ACT_LINE_LIMIT, MAX_ACT_LINES);
        assert_eq!(DRAW_LINE_LIMIT, 12);
        let mac = prompt(false);
        assert!(mac.contains(DEFAULT_TURN));
        assert!(mac.contains(r#"open "App Name""#));
        assert!(mac.contains("Never press cmd+space or cmd+tab"));
        let spoken = prompt_for(false, true);
        assert!(spoken.contains(SPOKEN_TURN) && !spoken.contains(DEFAULT_TURN));
        let win = prompt(true);
        assert!(!win.contains("Never press cmd+space"));
        let ts = tools();
        assert!(
            ts[0].description.contains(r#"open "App Name""#),
            "{}",
            ts[0].description
        );
        assert!(
            ts[4].parameters["properties"]["lines"]["description"]
                .as_str()
                .unwrap()
                .contains("at most 12")
        );
    }

    #[tokio::test]
    async fn oversized_draw_is_refused_before_anything_runs() {
        let host = TestHost::ok();
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300), false);
        let mut lines = vec![r#"circle @"Search button" 30"#.to_string()];
        lines.extend(std::iter::repeat_n("box 1 1 20 20".to_string(), 12));
        let out = a.tool_draw(lines.clone()).await;
        assert_eq!(
            out,
            json!({"ok": false, "done": [], "error": "draw accepts at most 12 lines. No lines ran."})
        );
        assert_eq!(*host.turns.lock().unwrap(), 0);
        assert!(host.acted.lock().unwrap().is_empty());

        let ev = call("d_big", "draw", json!({"lines": lines}));
        a.on_event(ev.clone()).await;
        settle().await;
        a.on_event(ev).await;
        settle().await;
        let results = backend.results();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], results[1]);
        assert!(host.acted.lock().unwrap().is_empty());

        let ok = a
            .tool_draw(vec!["box 1 1 20 20".into(); DRAW_LINE_LIMIT])
            .await;
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["done"].as_array().unwrap().len(), DRAW_LINE_LIMIT);
    }

    #[test]
    fn format_tool_log_omits_arguments_and_quoted_text() {
        assert!(
            format_tool_log("act", &json!({"ok": true}), 12.4)
                .starts_with("live tool act: ok (12 ms)")
        );
        let err = format_tool_log(
            "act",
            &json!({"ok": false, "error": r#"type "secret words" (denied: background mode)"#}),
            5.0,
        );
        assert_eq!(
            err,
            r#"live tool act: error: type "..." (denied: background mode) (5 ms)"#
        );
        assert!(!err.contains("secret words"));
    }

    #[tokio::test]
    async fn transcript_echo_drops_own_words_and_refuses_turn_tools() {
        let host = TestHost::ok();
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300).duplex(), true);
        a.on_event(LiveEvent::TranscriptOut(
            "I opened the Downloads folder for you now.".into(),
        ))
        .await;
        a.on_event(LiveEvent::TurnComplete).await;
        let emitted_before = host.events("live.transcript").len();
        a.on_event(LiveEvent::Activity(true)).await;
        let hold = host.gate.clone().lock_owned().await;
        a.on_event(call("e1", "act", json!({"lines": ["press tab"]})))
            .await;
        settle().await;
        a.on_event(LiveEvent::TranscriptIn {
            text: "I opened the Downloads folder for you now.".into(),
            is_final: true,
            last: None,
        })
        .await;
        settle().await;
        drop(hold);
        settle().await;
        assert_eq!(a.echoes_dropped(), 1);
        assert!(a.echo_turn());
        assert_eq!(host.events("live.transcript").len(), emitted_before);
        assert!(
            backend
                .results()
                .contains(&("act".into(), failed(HEARD_ECHO))),
            "{:?}",
            backend.results()
        );
        a.on_event(call("e2", "act", json!({"lines": ["press enter"]})))
            .await;
        settle().await;
        assert_eq!(backend.results().last().unwrap().1, failed(HEARD_ECHO));
        // A real user turn clears echo_turn.
        a.on_event(LiveEvent::Activity(true)).await;
        assert!(!a.echo_turn());

        // Interrupted text and tool_say are also remembered as echoes.
        a.on_event(LiveEvent::TranscriptOut(
            "Checking your calendar events for tomorrow morning.".into(),
        ))
        .await;
        a.on_event(LiveEvent::Interrupted).await;
        a.on_event(LiveEvent::TranscriptIn {
            text: "Checking your calendar events for tomorrow morning.".into(),
            is_final: true,
            last: None,
        })
        .await;
        assert_eq!(a.echoes_dropped(), 2);

        a.tool_say("Please enter the verification code on screen.");
        a.on_event(LiveEvent::Activity(true)).await;
        a.on_event(LiveEvent::TranscriptIn {
            text: "Please enter the verification code on screen.".into(),
            is_final: true,
            last: None,
        })
        .await;
        assert_eq!(a.echoes_dropped(), 3);
    }

    #[tokio::test]
    async fn final_transcript_clears_previous_utterance_and_checks_last_piece_for_stop() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300).duplex(), false);
        for ev in [
            LiveEvent::TranscriptIn {
                text: "上句。".into(),
                is_final: true,
                last: None,
            },
            LiveEvent::TranscriptIn {
                text: "下".into(),
                is_final: false,
                last: None,
            },
            LiveEvent::TranscriptIn {
                text: "下句。".into(),
                is_final: true,
                last: Some("句。".into()),
            },
        ] {
            a.on_event(ev).await;
        }
        let captions: Vec<(String, bool)> = host
            .events("live.transcript")
            .into_iter()
            .filter(|e| e["role"] == "user")
            .map(|e| {
                (
                    e["text"].as_str().unwrap().into(),
                    e["final"].as_bool().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            captions,
            vec![
                ("上句。".into(), true),
                ("下".into(), false),
                ("下句。".into(), true),
            ]
        );
        a.on_event(LiveEvent::TranscriptIn {
            text: "wait stop".into(),
            is_final: true,
            last: Some("stop".into()),
        })
        .await;
        assert_eq!(*host.stops.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn closed_agent_ignores_late_tool_calls_and_refuses_direct_tools() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        a.close().await;
        assert!(a.is_closed());
        a.on_event(call("late", "act", json!({"lines": ["press tab"]})))
            .await;
        settle().await;
        assert!(host.acted.lock().unwrap().is_empty());
        assert!(
            a.trace_entries()
                .iter()
                .any(|e| e.get("after_close") == Some(&json!("act")))
        );
        assert_eq!(
            a.tool_act(vec!["press tab".into()]).await,
            json!({"ok": false, "done": [], "error": "stopped: Live is off"})
        );
        assert_eq!(
            a.tool_draw(vec!["box 1 1 20 20".into()]).await,
            json!({"ok": false, "done": [], "error": "stopped: Live is off"})
        );
    }

    #[tokio::test]
    async fn audio_overrun_counts_dropped_chunks_and_ignores_empty() {
        let host = TestHost::ok();
        let (a, _) = agent(&host, FakeBackend::new("fixture", 300), false);
        for _ in 0..500 {
            a.feed_audio(vec![1, 0]);
        }
        a.feed_audio(vec![]);
        assert!(!a.audio_overrun());
        assert_eq!(a.summary()["errors"], json!([]));
        a.feed_audio(vec![2, 0]);
        assert!(a.audio_overrun());
        assert_eq!(
            a.summary()["errors"],
            json!(["Live audio queue full. Dropped 1 chunk."])
        );
        a.feed_audio(vec![3, 0]);
        assert_eq!(
            a.summary()["errors"],
            json!(["Live audio queue full. Dropped 2 chunks."])
        );
    }

    #[tokio::test]
    async fn held_tail_shows_user_but_refuses_when_voice_played() {
        let host = TestHost::ok();
        let (a, backend) = agent(&host, FakeBackend::new("fixture", 300).duplex(), true);
        a.on_event(LiveEvent::TranscriptOut(
            "Should I delete the old invoices?".into(),
        ))
        .await;
        a.on_event(LiveEvent::AudioOut(vec![0; 4800])).await;
        a.on_event(LiveEvent::TurnComplete).await;
        let hold = host.gate.clone().lock_owned().await;
        a.on_event(LiveEvent::Activity(true)).await;
        a.on_event(call("t1", "act", json!({"lines": ["press tab"]})))
            .await;
        settle().await;
        a.on_event(LiveEvent::TranscriptIn {
            text: "delete the old invoices".into(),
            is_final: true,
            last: None,
        })
        .await;
        settle().await;
        drop(hold);
        settle().await;
        assert_eq!(a.tails_held(), 1);
        assert!(a.echo_turn());
        assert!(
            host.events("live.transcript")
                .iter()
                .any(|e| e["role"] == "user" && e["text"] == "delete the old invoices")
        );
        assert!(
            backend
                .results()
                .contains(&("act".into(), failed(HEARD_TAIL)))
        );
    }

    #[tokio::test]
    async fn verdict_wait_holds_for_late_transcript_and_allows_free_tools() {
        let host = TestHost::ok();
        let (a, backend) = agent(
            &host,
            FakeBackend::new("fixture", 300).duplex().late_transcripts(),
            true,
        );
        a.on_event(LiveEvent::TranscriptOut(
            "Should I delete the old invoices?".into(),
        ))
        .await;
        a.on_event(LiveEvent::AudioOut(vec![0; 4800])).await;
        a.on_event(LiveEvent::TurnComplete).await;

        a.on_event(LiveEvent::SpeechItem(true, Some("item-1".into())))
            .await;
        a.on_event(call("v1", "act", json!({"lines": ["press tab"]})))
            .await;
        a.on_event(call("v2", "find", json!({"target": "search field"})))
            .await;
        settle().await;
        // `find` runs immediately without waiting; `act` stays held.
        assert!(backend.results().iter().any(|(n, _)| n == "find"));
        assert!(!backend.results().iter().any(|(n, _)| n == "act"));
        assert!(host.acted.lock().unwrap().is_empty());

        a.on_event(LiveEvent::TranscriptItem {
            text: "yes go ahead and open downloads".into(),
            is_final: true,
            last: None,
            item_id: Some("item-1".into()),
        })
        .await;
        settle().await;
        assert_eq!(a.calls_held(), 1);
        assert_eq!(a.calls_unheard(), 0);
        assert_eq!(host.acted.lock().unwrap().len(), 1);

        // Failed transcription refuses waiting tool call with UNHEARD.
        a.on_event(LiveEvent::SpeechItem(true, Some("item-2".into())))
            .await;
        a.on_event(call("v3", "act", json!({"lines": ["press return"]})))
            .await;
        settle().await;
        a.on_event(LiveEvent::TranscriptFailed(Some("item-2".into())))
            .await;
        settle().await;
        assert!(backend.results().contains(&("act".into(), failed(UNHEARD))));

        // Short transcript right after an echo refuses with UNCLEAR.
        a.on_event(LiveEvent::SpeechItem(true, Some("item-e".into())))
            .await;
        a.on_event(LiveEvent::TranscriptItem {
            text: "Should I delete the old invoices?".into(),
            is_final: true,
            last: None,
            item_id: Some("item-e".into()),
        })
        .await;
        a.on_event(LiveEvent::SpeechItem(true, Some("item-3".into())))
            .await;
        a.on_event(call("v4", "act", json!({"lines": ["press space"]})))
            .await;
        settle().await;
        a.on_event(LiveEvent::TranscriptItem {
            text: "thank you".into(),
            is_final: true,
            last: None,
            item_id: Some("item-3".into()),
        })
        .await;
        settle().await;
        assert!(backend.results().contains(&("act".into(), failed(UNCLEAR))));
    }
}

fn refuse_turn(st: &mut State, error: &'static str) {
    st.echo_turn = true;
    st.echo_error = error;
    let speech_start = st.speech_start_t;
    let to_cancel: Vec<u64> = st
        .calls
        .iter()
        .filter_map(|(cid, run_id)| {
            let started = st.tool_start.get(cid).copied().unwrap_or(f64::NEG_INFINITY);
            (started >= speech_start).then_some(*run_id)
        })
        .collect();
    for run_id in to_cancel {
        if let Some(run) = st.runs.get(&run_id) {
            run.cancel.cancel(Why::Echo);
        }
    }
}

fn prune_due(st: &mut State, now: f64) {
    while st
        .due
        .front()
        .is_some_and(|(_, started, _)| now - *started > VERDICT_STALE_S)
    {
        if let Some((_, _, due)) = st.due.pop_front() {
            due.resolve("lost");
        }
    }
}

fn settle_speech(st: &mut State, item_id: Option<&str>, outcome: &'static str, now: f64) {
    prune_due(st, now);
    if st.due.is_empty() {
        return;
    }
    let idx = if let Some(id) = item_id
        && st.due.iter().any(|(item, _, _)| item.is_some())
    {
        match st
            .due
            .iter()
            .position(|(item, _, _)| item.as_deref() == Some(id))
        {
            Some(i) => i,
            None => return,
        }
    } else {
        0
    };
    if let Some((_, _, due)) = st.due.remove(idx) {
        due.resolve(outcome);
    }
}
