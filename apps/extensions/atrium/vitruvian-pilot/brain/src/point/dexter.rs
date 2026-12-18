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

//! The dexter-server client (Freefall's `point/dexter.py`).
//!
//! The planner hands over one short instruction (`Click the "Apply" button`).
//! This client streams the target app's frames and a virtual cursor to a
//! dexter-server at the server's control rate, asks for a step every few
//! frames, and turns each step into command lines that the session runs
//! through the safety gate and the client, one at a time.
//!
//! Privacy: frames come only from the session's frames, which the client
//! fills with the target app's windows masked out of the screen; the session
//! builds no pointer outside Private capture. An optional guard box refuses
//! any frame lit outside it before it leaves the brain.
//!
//! The cursor Dexter sees is virtual: the last point this lane commanded,
//! drawn as a small arrow on each frame sent, like the cursor Dexter was
//! trained on. The arrow is Pillow's drawing of Freefall's polygon, pixel for
//! pixel; the JPEG around it is this crate's encoder, not libjpeg's.
//!
//! Not the same as Python: an in-flight line the lane stops waiting for
//! (`STEP_TIMEOUT`) is not cancelled; the session finishes it.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use image::RgbImage;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message as WsMessage};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

use freefall_pycompat::text;

use super::gestures::{Lane, Row, classify, presses_twice, to_px};
use super::wire::{self, Actions, Message, Rect, ServerConfig};
use super::{PointerError, check_url, urlsplit};
use crate::privacy;

/// What Dexter's own client sends.
pub const JPEG_QUALITY: u8 = 50;
/// The first MLX forward pass compiles kernels.
pub const WARMUP_TIMEOUT: Duration = Duration::from_secs(240);
pub const STEP_TIMEOUT: Duration = Duration::from_secs(10);
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// Freefall's cursor polygon.
pub const CURSOR: [(i64, i64); 7] = [
    (0, 0),
    (0, 17),
    (4, 13),
    (7, 20),
    (10, 19),
    (7, 12),
    (12, 12),
];
/// Lines that press: they count toward the press and scroll limits.
pub const PRESSES: [&str; 4] = ["click", "double", "drag", "scroll"];
/// What this client tells the server it is (Freefall sends `freefall-0.2.0`).
pub const PACKAGE_VERSION: &str = "vitruvian-pilot";
/// Largest server message read (`max_size=1 << 20`).
const MAX_MESSAGE: usize = 1 << 20;

/// Pillow's drawing of `CURSOR` (filled white, outlined black) with its tip
/// at (0, 0), by row: the row's first x, then one character a pixel, `#`
/// black, `o` white, `.` untouched. The same at every position: Pillow
/// rasterizes the polygon's integer corners shifted, and clips to the image
/// (tests/pointer_lane_parity.rs checks both against Pillow).
const CURSOR_PIXELS: [(i64, &str); 21] = [
    (0, "#"),
    (0, "##"),
    (0, "#o#"),
    (0, "#oo#"),
    (0, "#ooo#"),
    (0, "#oooo#"),
    (0, "#ooooo#"),
    (0, "#oooooo#"),
    (0, "#ooooooo#"),
    (0, "#oooooooo#"),
    (0, "#ooooooooo#"),
    (0, "#oooooooooo#"),
    (0, "#oooooo######"),
    (0, "#ooo#oo#"),
    (0, "#oo##ooo#"),
    (0, "#o#..#oo#"),
    (0, "##...#ooo#"),
    (0, "#.....#oo#"),
    (6, "#ooo#"),
    (7, "#o##"),
    (7, "##"),
];

/// One frame the session holds.
#[derive(Debug, Clone)]
pub struct PointFrame {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub jpeg: Arc<[u8]>,
}

/// The newest frame, when there is one.
pub type Frames = Arc<dyn Fn() -> Option<PointFrame> + Send + Sync>;
/// The frame check, before any frame leaves the brain.
pub type Guard = Arc<dyn Fn(&[u8]) -> Result<(), String> + Send + Sync>;
/// One line for the session to run; the answer is whether it ran.
pub type Dispatch = mpsc::Sender<(String, oneshot::Sender<bool>)>;
/// Whether the user stopped the run.
pub type ShouldStop = Arc<dyn Fn() -> bool + Send + Sync>;

/// `guard_for`: the privacy check against the guard box.
pub fn guard_for(b: (i64, i64, i64, i64)) -> Guard {
    Arc::new(move |jpeg: &[u8]| privacy::check(jpeg, b, privacy::MAX_LIT_OUTSIDE))
}

/// `PointResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct PointResult {
    /// done | pressed (dry-run) | impossible | timeout | stopped | error
    pub status: String,
    pub detail: String,
    pub steps: usize,
    /// Request sent to step received.
    pub step_ms: Vec<f64>,
    /// As the server reports it.
    pub inference_ms: Vec<f64>,
    pub lines: Vec<String>,
    /// Connect, view, warmup and session.
    pub setup_ms: f64,
    /// Instruction to the first press.
    pub first_press_ms: Option<f64>,
    pub capture: Option<Rect>,
}

impl PointResult {
    pub fn new(status: &str, detail: impl Into<String>) -> PointResult {
        PointResult {
            status: status.into(),
            detail: detail.into(),
            steps: 0,
            step_ms: vec![],
            inference_ms: vec![],
            lines: vec![],
            setup_ms: 0.0,
            first_press_ms: None,
            capture: None,
        }
    }

    pub fn summary(&self) -> String {
        let median = |v: &[f64]| {
            let mut o = v.to_vec();
            o.sort_by(f64::total_cmp);
            (o[o.len() / 2], o[o.len() - 1])
        };
        let mut s = format!("pointer {}", self.status);
        if !self.detail.is_empty() {
            s += &format!(" ({})", self.detail);
        }
        if !self.step_ms.is_empty() {
            let (med, max) = median(&self.step_ms);
            s += &format!(
                ", {} steps, step median {med:.0} ms, max {max:.0} ms",
                self.steps
            );
        }
        if !self.inference_ms.is_empty() {
            let (med, _) = median(&self.inference_ms);
            s += &format!(", inference median {med:.0} ms");
        }
        s += &format!(", setup {:.0} ms", self.setup_ms);
        if let Some(f) = self.first_press_ms {
            s += &format!(", first press {f:.0} ms");
        }
        s
    }
}

// ------------------------------------------------------------------ frames

/// `lit_bbox`: the lit area (x0, y0, x1, y1, exclusive), Pillow's `getbbox`.
pub fn lit_bbox(img: &RgbImage) -> Option<(i64, i64, i64, i64)> {
    let mut b: Option<(i64, i64, i64, i64)> = None;
    for (x, y, p) in img.enumerate_pixels() {
        if privacy::lit(p) {
            let (x, y) = (x as i64, y as i64);
            b = Some(match b {
                None => (x, y, x + 1, y + 1),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
            });
        }
    }
    b
}

/// The capture cut out of `img` (black past its edges, as Pillow's `crop`),
/// with the cursor drawn at `cursor` (frame px): the pixels `encode` sends.
pub fn frame_pixels(
    img: &RgbImage,
    capture: Rect,
    cursor: Option<(i64, i64)>,
    draw: bool,
) -> RgbImage {
    let (w, h) = (capture.w.max(0) as u32, capture.h.max(0) as u32);
    let mut out = RgbImage::new(w, h);
    for (x, y, p) in out.enumerate_pixels_mut() {
        let (sx, sy) = (capture.x + x as i64, capture.y + y as i64);
        if sx >= 0 && sy >= 0 && (sx as u32) < img.width() && (sy as u32) < img.height() {
            *p = *img.get_pixel(sx as u32, sy as u32);
        }
    }
    if draw && let Some((cx, cy)) = cursor {
        let (cx, cy) = (cx - capture.x, cy - capture.y);
        for (dy, (x0, row)) in CURSOR_PIXELS.iter().enumerate() {
            for (i, c) in row.chars().enumerate() {
                let (x, y) = (cx + x0 + i as i64, cy + dy as i64);
                if c == '.' || x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                    continue;
                }
                let v = if c == 'o' { 255 } else { 0 };
                out.put_pixel(x as u32, y as u32, image::Rgb([v, v, v]));
            }
        }
    }
    out
}

/// `_encode`: the frame Dexter gets, as JPEG.
pub fn encode(
    img: &RgbImage,
    capture: Rect,
    cursor: Option<(i64, i64)>,
    draw: bool,
) -> Result<Vec<u8>, String> {
    let px = frame_pixels(img, capture, cursor, draw);
    let mut buf = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, JPEG_QUALITY)
        .encode(
            px.as_raw(),
            px.width(),
            px.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("cannot write JPEG ({e})"))?;
    Ok(buf)
}

/// `_source`: one frame, after the guard passed it, as RGB.
fn source(jpeg: &[u8], guard: Option<&Guard>) -> Result<RgbImage, String> {
    if let Some(g) = guard {
        g(jpeg)?;
    }
    image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .map(|i| i.to_rgb8())
        .map_err(|e| format!("cannot identify image file ({e})"))
}

// ------------------------------------------------------------------ pacing

/// `_Steps`: request pacing, ported from Dexter's step player.
#[derive(Debug, Clone, PartialEq)]
pub struct Steps {
    pub stride: i64,
    pub last_request: Option<i64>,
    pub awaiting: bool,
    pub request_after: i64,
    pub steps_end: i64,
    /// (frame id, row) to report as state.
    pub rows: VecDeque<(i64, Row)>,
}

impl Steps {
    pub fn new(stride: i64) -> Steps {
        Steps {
            stride,
            last_request: None,
            awaiting: false,
            request_after: 0,
            steps_end: 0,
            rows: VecDeque::new(),
        }
    }

    pub fn due(&self, frame: i64) -> bool {
        match self.last_request {
            None => true,
            Some(last) => {
                !self.awaiting && frame >= self.request_after && frame - last >= self.stride
            }
        }
    }

    pub fn requested(&mut self, frame: i64) {
        self.last_request = Some(frame);
        self.awaiting = true;
    }

    pub fn take(&mut self, actions: &Actions, frame: i64) {
        let n = actions.rows.len() as i64;
        let start = frame.max(self.steps_end);
        let end = start + n;
        self.steps_end = end;
        self.awaiting = false;
        let offset = actions.first_frame_id - actions.read_frame_id;
        self.request_after = if presses_twice(&actions.rows, 0.5) {
            end
        } else {
            start + 1.max(n - offset)
        };
        self.rows.extend(
            actions
                .rows
                .iter()
                .enumerate()
                .map(|(i, r)| (start + i as i64, *r)),
        );
    }
}

// ------------------------------------------------------------------ errors

/// What ended a run early, as Python names the exception it caught.
#[derive(Debug)]
enum Fail {
    /// `PointerError` and `WireError`: the message.
    Pointer(String),
    /// `OSError` and `TimeoutError`: the exception's type.
    Os(&'static str),
    /// Anything else (a closed connection): type and message.
    Other(String, String),
}

impl Fail {
    fn detail(&self) -> String {
        match self {
            Fail::Pointer(m) => text::prefix(m, 300).to_string(),
            Fail::Os(t) => format!("dexter-server connection: {t}"),
            Fail::Other(t, m) => format!("dexter-server: {t}: {}", text::prefix(m, 200)),
        }
    }
}

fn io_type(e: &std::io::Error) -> &'static str {
    use std::io::ErrorKind::*;
    match e.kind() {
        ConnectionRefused => "ConnectionRefusedError",
        ConnectionReset => "ConnectionResetError",
        ConnectionAborted => "ConnectionAbortedError",
        BrokenPipe => "BrokenPipeError",
        TimedOut => "TimeoutError",
        _ => "OSError",
    }
}

fn ws_fail(e: tungstenite::Error) -> Fail {
    match e {
        tungstenite::Error::Io(io) => Fail::Os(io_type(&io)),
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => Fail::Other(
            "ConnectionClosedOK".into(),
            "the dexter-server closed the connection".into(),
        ),
        tungstenite::Error::Protocol(p) => {
            Fail::Other("ConnectionClosedError".into(), p.to_string())
        }
        other => Fail::Other("WebSocketException".into(), other.to_string()),
    }
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;
/// A frame sent: its sequence number and where the cursor was drawn.
type FrameKey = (u64, (i64, i64));

// ------------------------------------------------------------------ client

/// `DexterPointer`.
#[derive(Clone)]
pub struct DexterPointer {
    pub url: String,
    pub key: Option<String>,
    pub max_seconds: f64,
    /// Clicks, double clicks, right clicks and drags per instruction.
    pub max_presses: usize,
    pub max_scrolls: usize,
    pub guard: Option<Guard>,
    pub draw_cursor: bool,
    pub package_version: String,
    /// How long the lane waits for the lines it decided to finish.
    pub step_timeout: Duration,
}

/// A run's inputs that stay the same while it plays.
struct Run<'a> {
    sid: &'a str,
    cfg: &'a ServerConfig,
    frames: &'a Frames,
    dispatch: &'a Dispatch,
    should_stop: &'a ShouldStop,
    stop_after_press: bool,
}

impl DexterPointer {
    pub const NAME: &'static str = "dexter";

    pub fn new(url: &str) -> Result<DexterPointer, PointerError> {
        Ok(DexterPointer {
            url: check_url(url)?.to_string(),
            key: None,
            max_seconds: 20.0,
            max_presses: 2,
            max_scrolls: 10,
            guard: None,
            draw_cursor: true,
            package_version: "freefall".into(),
            step_timeout: STEP_TIMEOUT,
        })
    }

    async fn open(&self) -> Result<Ws, Fail> {
        let parts = urlsplit(&self.url).map_err(|_| Fail::Os("OSError"))?;
        let host = parts.hostname().unwrap_or_default();
        let tls = parts.scheme == "wss";
        let port = parts
            .netloc
            .rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok())
            .filter(|_| !parts.netloc.ends_with(']'))
            .unwrap_or(if tls { 443 } else { 80 });
        let mut req = self
            .url
            .as_str()
            .into_client_request()
            .map_err(|e| Fail::Other("InvalidURI".into(), e.to_string()))?;
        if let Some(k) = &self.key {
            let v = HeaderValue::from_str(&format!("Bearer {k}")).map_err(|_| {
                Fail::Pointer("FREEFALL_DEXTER_KEY is not a valid header value".into())
            })?;
            req.headers_mut().insert("authorization", v);
        }
        let config = WebSocketConfig {
            max_message_size: Some(MAX_MESSAGE),
            max_frame_size: Some(MAX_MESSAGE),
            ..Default::default()
        };
        let connector = if tls {
            Connector::Rustls(Arc::new(tls_config()))
        } else {
            Connector::Plain
        };
        let open = async {
            let tcp = TcpStream::connect((host.as_str(), port))
                .await
                .map_err(|e| Fail::Os(io_type(&e)))?;
            let _ = tcp.set_nodelay(true);
            let (ws, _) = tokio_tungstenite::client_async_tls_with_config(
                req,
                tcp,
                Some(config),
                Some(connector),
            )
            .await
            .map_err(|e| match e {
                tungstenite::Error::Http(_) => Fail::Other("InvalidStatus".into(), String::new()),
                other => ws_fail(other),
            })?;
            Ok(ws)
        };
        tokio::time::timeout(OPEN_TIMEOUT, open)
            .await
            .unwrap_or(Err(Fail::Os("TimeoutError")))
    }

    /// `_expect`: the next message of one of `kinds`, past acks, keepalives
    /// and actions.
    async fn expect(ws: &mut Ws, kinds: &[&str], timeout: Duration) -> Result<Message, Fail> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let mut k = kinds.to_vec();
                k.sort();
                return Err(Fail::Pointer(format!(
                    "no {} from dexter-server in {:.0} s",
                    k.join("/"),
                    timeout.as_secs_f64()
                )));
            }
            let msg = match tokio::time::timeout(left, ws.next()).await {
                Err(_) => return Err(Fail::Os("TimeoutError")),
                Ok(m) => read(m)?,
            };
            let Some(msg) = msg else { continue };
            let kind = msg.kind();
            if kinds.contains(&kind) {
                return Ok(msg);
            }
            if !["obs_ack", "keepalive", "actions"].contains(&kind) {
                return Err(Fail::Pointer(format!(
                    "unexpected {kind} from dexter-server"
                )));
            }
        }
    }

    /// `point`: run one instruction to done, impossible, timeout or a stop.
    ///
    /// `stop_after_press`: end with status "pressed" once the first click,
    /// double click, right click, drag or scroll line ran. Dry-run uses it:
    /// nothing changes on screen there, so Dexter would never see "done".
    pub async fn point(
        &self,
        instruction: &str,
        frames: Frames,
        dispatch: Dispatch,
        should_stop: ShouldStop,
        stop_after_press: bool,
    ) -> PointResult {
        if text::strip(instruction).is_empty() {
            return PointResult::new("error", "empty instruction");
        }
        let t_start = Instant::now();
        let Some(frame) = frames() else {
            return PointResult::new("error", "no frame");
        };
        let img = match source(&frame.jpeg, self.guard.as_ref()) {
            Ok(i) => i,
            Err(e) => return PointResult::new("error", format!("frame guard: {e}")),
        };
        let mut ws = match self.open().await {
            Ok(ws) => ws,
            Err(f) => {
                let t = match &f {
                    Fail::Os(t) => t.to_string(),
                    Fail::Other(t, _) => t.clone(),
                    Fail::Pointer(_) => "PointerError".to_string(),
                };
                return PointResult::new(
                    "error",
                    format!("cannot reach dexter-server at {}: {t}", self.url),
                );
            }
        };
        let run = self
            .session(
                &mut ws,
                instruction,
                &frames,
                &frame,
                img,
                &dispatch,
                &should_stop,
                stop_after_press,
                t_start,
            )
            .await;
        let _ = ws.close(None).await;
        match run {
            Ok(r) => r,
            Err(f) => PointResult::new("error", f.detail()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn session(
        &self,
        ws: &mut Ws,
        instruction: &str,
        frames: &Frames,
        frame: &PointFrame,
        img: RgbImage,
        dispatch: &Dispatch,
        should_stop: &ShouldStop,
        stop_after_press: bool,
        t_start: Instant,
    ) -> Result<PointResult, Fail> {
        send(ws, wire::config(&self.package_version)).await?;
        let Message::ServerConfig(cfg) = Self::expect(ws, &["server_config"], OPEN_TIMEOUT).await?
        else {
            unreachable!("expect returns a server_config")
        };
        if !cfg.image_on_every_capture || cfg.combine != "play_steps" {
            return Err(Fail::Pointer(
                "this dexter-server does not serve a step model".into(),
            ));
        }
        let (fw, fh) = (frame.width as i64, frame.height as i64);
        let display = Rect {
            x: 0,
            y: 0,
            w: fw,
            h: fh,
        };
        let wanted = lit_bbox(&img)
            .map(|(x0, y0, x1, y1)| Rect {
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
            })
            .unwrap_or(display);
        send(ws, wire::view(display, wanted)).await?;
        let mut answer = Self::expect(ws, &["view_set", "view_refused"], OPEN_TIMEOUT).await?;
        if matches!(answer, Message::ViewRefused(_)) && wanted != display {
            send(ws, wire::view(display, display)).await?;
            answer = Self::expect(ws, &["view_set", "view_refused"], OPEN_TIMEOUT).await?;
        }
        let capture = match answer {
            Message::ViewRefused(why) => {
                return Err(Fail::Pointer(format!(
                    "dexter-server refused the {fw}x{fh} frame: {why}"
                )));
            }
            Message::ViewSet(c) => c,
            _ => unreachable!("expect returns a view answer"),
        };
        if capture.x < 0
            || capture.y < 0
            || capture.x + capture.w > fw
            || capture.y + capture.h > fh
        {
            return Err(Fail::Pointer(format!(
                "dexter-server set a view Rect(x={}, y={}, w={}, h={}) outside the {fw}x{fh} frame",
                capture.x, capture.y, capture.w, capture.h
            )));
        }
        let mut lane = Lane::new(capture);
        lane.cursor = Some((
            capture.x + capture.w.div_euclid(2),
            capture.y + capture.h.div_euclid(2),
        ));
        let warm = encode(&img, capture, lane.cursor, self.draw_cursor)
            .map_err(|e| Fail::Other("OSError".into(), e))?;
        send(ws, wire::warmup(&warm)).await?;
        Self::expect(ws, &["warmup_done"], WARMUP_TIMEOUT).await?;
        let sid = format!("ff_{}", &crate::session::random_hex()[..20]);
        send(
            ws,
            wire::session("session_begin", &sid).expect("a valid session id"),
        )
        .await?;
        Self::expect(ws, &["session_ready"], OPEN_TIMEOUT).await?;
        let mut result = PointResult::new("timeout", "");
        result.capture = Some(capture);
        result.setup_ms = t_start.elapsed().as_secs_f64() * 1000.0;
        let run = Run {
            sid: &sid,
            cfg: &cfg,
            frames,
            dispatch,
            should_stop,
            stop_after_press,
        };
        let played = self
            .play(ws, &run, instruction, frame, img, &mut lane, &mut result)
            .await;
        result.lines = lane.sent.clone();
        if let Ok(end) = wire::session("session_end", &sid)
            && send(ws, end).await.is_ok()
        {
            let _ = Self::expect(ws, &["session_ended"], Duration::from_secs(2)).await;
        }
        played.map(|()| result)
    }

    /// `_play`: frames out at the server's rate, steps in, lines to the
    /// session one at a time.
    #[allow(clippy::too_many_arguments)]
    async fn play(
        &self,
        ws: &mut Ws,
        run: &Run<'_>,
        instruction: &str,
        frame: &PointFrame,
        mut img: RgbImage,
        lane: &mut Lane,
        result: &mut PointResult,
    ) -> Result<(), Fail> {
        let cfg = run.cfg;
        let hz = cfg.control_hz as f64;
        let mut p = Play {
            steps: Steps::new(cfg.request_stride),
            queue: VecDeque::new(),
            pending: None,
            failed: vec![],
            sender_done: false,
            dropped: false,
            ending: vec![],
            recv_done: false,
            recv_error: None,
            requested_at: HashMap::new(),
            used_presses: 0,
            used_scrolls: 0,
            t0: Instant::now(),
            hz,
        };
        let mut state = [0.5, 0.5, 0.0, 0.0, 0.0];
        let (cx, cy) = lane
            .cursor
            .expect("the lane starts at the capture's middle");
        state[0] = (cx - lane.capture.x) as f64 / lane.capture.w as f64;
        state[1] = (cy - lane.capture.y) as f64 / lane.capture.h as f64;
        send(
            ws,
            wire::instruction(run.sid, instruction, 0).map_err(|e| Fail::Pointer(e.into()))?,
        )
        .await?;
        let mut seq = frame.seq;
        let mut cached: Option<(FrameKey, Vec<u8>)> = None;
        let mut last_frame_id: i64 = -1;
        let mut rx: Option<oneshot::Receiver<bool>> = None;
        let outcome: Result<(), Fail> = 'main: loop {
            if rx.is_none() {
                rx = p.feed(run);
            }
            if let Some(e) = p.ending.first() {
                result.status = (*e).into();
                break Ok(());
            }
            if p.recv_done {
                if let Some(f) = p.recv_error.take() {
                    break Err(f);
                }
                result.status = p.ending.first().copied().unwrap_or("error").into();
                break Ok(());
            }
            if !p.failed.is_empty() || p.sender_done {
                result.status = "stopped".into();
                result.detail = format!(
                    "command not run: {}",
                    p.failed.first().map(String::as_str).unwrap_or("?")
                );
                break Ok(());
            }
            if (run.should_stop)() {
                result.status = "stopped".into();
                result.detail = "interrupted".into();
                break Ok(());
            }
            if p.t0.elapsed().as_secs_f64() > self.max_seconds {
                result.status = "timeout".into();
                result.detail = format!("no done after {:.0} s", self.max_seconds);
                break Ok(());
            }
            let fid = p.frame_now();
            if fid > last_frame_id {
                last_frame_id = fid;
                if let Some(newest) = (run.frames)()
                    && newest.seq != seq
                {
                    if (newest.width, newest.height) != (frame.width, frame.height) {
                        // The app crop changed (window resized or moved to
                        // another display): pending points are in the old frame.
                        p.drop("frame size changed".into(), result);
                        break Ok(());
                    }
                    match source(&newest.jpeg, self.guard.as_ref()) {
                        Ok(i) => img = i,
                        Err(e) => {
                            p.drop(
                                format!(
                                    "frame guard refused a frame mid-run: {}",
                                    text::prefix(&e, 200)
                                ),
                                result,
                            );
                            break Ok(());
                        }
                    }
                    seq = newest.seq;
                }
                while let Some(&(f, row)) = p.steps.rows.front() {
                    if f > fid {
                        break;
                    }
                    p.steps.rows.pop_front();
                    state = [
                        row[0],
                        row[1],
                        f64::from(u8::from(row[2] > cfg.button_threshold)),
                        f64::from(u8::from(row[3] > cfg.button_threshold)),
                        if row[4].abs() >= cfg.scroll_threshold {
                            row[4]
                        } else {
                            0.0
                        },
                    ];
                }
                let request = p.steps.due(fid);
                if request {
                    p.steps.requested(fid);
                    p.requested_at.insert(fid, Instant::now());
                }
                let key = (seq, to_px(state[0], state[1], lane.capture));
                if cached.as_ref().is_none_or(|(k, _)| *k != key) {
                    let jpeg = encode(&img, lane.capture, Some(key.1), self.draw_cursor)
                        .map_err(|e| Fail::Other("OSError".into(), e))?;
                    cached = Some((key, jpeg));
                }
                let jpeg = &cached.as_ref().expect("encoded above").1;
                let obs = wire::obs(run.sid, jpeg, &state, fid, fid as f64 / hz, request)
                    .map_err(|e| Fail::Pointer(e.into()))?;
                if let Err(f) = send(ws, obs).await {
                    break 'main Err(f);
                }
                state[4] = 0.0; // a scroll is reported once
                continue;
            }
            // Until the next frame: the server's answers and the session's.
            let next = p.t0 + Duration::from_secs_f64((last_frame_id + 1) as f64 / hz);
            tokio::select! {
                m = ws.next(), if !p.recv_done => p.receive(m, run, lane, result, self),
                r = async { rx.as_mut().expect("guarded").await }, if rx.is_some() => {
                    rx = None;
                    p.answered(r, run, result);
                }
                _ = tokio::time::sleep_until(next.into()) => {}
            }
        };
        // Let lines already decided finish: they are short and gated.
        let finish = async {
            loop {
                if rx.is_none() {
                    rx = p.feed(run);
                }
                let Some(r) = rx.as_mut() else { break };
                let answer = r.await;
                rx = None;
                p.answered(answer, run, result);
            }
        };
        let in_time = tokio::time::timeout(self.step_timeout, finish)
            .await
            .is_ok();
        if !in_time {
            p.pending = None;
            if result.status == "done" {
                result.status = "timeout".into();
                result.detail = "waiting for command acknowledgement".into();
            }
        }
        if !p.failed.is_empty() && !["stopped", "error"].contains(&result.status.as_str()) {
            result.status = "stopped".into();
            result.detail = format!("command not run: {}", p.failed[0]);
        }
        outcome
    }
}

/// The state one run plays with: Python's sender and receiver tasks, here
/// steps of one loop.
struct Play {
    steps: Steps,
    /// Lines decided, not yet sent to the session.
    queue: VecDeque<String>,
    /// The line the session is running (its answer comes on `play`'s `rx`).
    pending: Option<String>,
    failed: Vec<String>,
    sender_done: bool,
    dropped: bool,
    ending: Vec<&'static str>,
    recv_done: bool,
    recv_error: Option<Fail>,
    requested_at: HashMap<i64, Instant>,
    used_presses: usize,
    used_scrolls: usize,
    t0: Instant,
    hz: f64,
}

impl Play {
    fn frame_now(&self) -> i64 {
        (self.t0.elapsed().as_secs_f64() * self.hz) as i64
    }

    /// `drop`: end with an error and send none of the lines still queued.
    fn drop(&mut self, reason: String, result: &mut PointResult) {
        self.dropped = true;
        result.status = "error".into();
        result.detail = reason;
        self.queue.clear();
    }

    /// The sender: hand the next queued line to the session; the receiver
    /// of its answer.
    fn feed(&mut self, run: &Run<'_>) -> Option<oneshot::Receiver<bool>> {
        if self.pending.is_some() || self.sender_done || self.dropped {
            return None;
        }
        let line = self.queue.pop_front()?;
        let (tx, rx) = oneshot::channel();
        if run.dispatch.try_send((line.clone(), tx)).is_err() {
            // The session is gone: as a dispatch that raised.
            self.failed.push(format!("{line}: RuntimeError"));
            self.failed.push(line);
            self.sender_done = true;
            return None;
        }
        self.pending = Some(line);
        Some(rx)
    }

    /// The session's answer to the pending line.
    fn answered(
        &mut self,
        r: Result<bool, oneshot::error::RecvError>,
        run: &Run<'_>,
        result: &mut PointResult,
    ) {
        let Some(line) = self.pending.take() else {
            return;
        };
        let ok = match r {
            Ok(ok) => ok,
            Err(_) => {
                self.failed.push(format!("{line}: RuntimeError"));
                false
            }
        };
        if !ok {
            self.failed.push(line);
            self.sender_done = true;
            return;
        }
        let verb = line.split_whitespace().next().unwrap_or("");
        if result.first_press_ms.is_none() && PRESSES.contains(&verb) {
            result.first_press_ms = Some(self.t0.elapsed().as_secs_f64() * 1000.0);
            if run.stop_after_press {
                self.ending.push("pressed");
                self.sender_done = true;
            }
        }
    }

    /// The receiver: one server message.
    fn receive(
        &mut self,
        m: Option<Result<WsMessage, tungstenite::Error>>,
        run: &Run<'_>,
        lane: &mut Lane,
        result: &mut PointResult,
        p: &DexterPointer,
    ) {
        let msg = match read(m) {
            Ok(Some(msg)) => msg,
            Ok(None) => return,
            Err(f) => {
                self.recv_error = Some(f);
                self.recv_done = true;
                return;
            }
        };
        let Message::Actions(value) = msg else {
            let kind = msg.kind();
            if kind != "obs_ack" && kind != "keepalive" {
                self.recv_error =
                    Some(Fail::Pointer(format!("unexpected {kind} during a session")));
                self.recv_done = true;
            }
            return;
        };
        if value.session_id != run.sid {
            self.recv_error = Some(Fail::Pointer("actions for another session".into()));
            self.recv_done = true;
            return;
        }
        if let Some(sent) = self.requested_at.remove(&value.read_frame_id) {
            result.step_ms.push(sent.elapsed().as_secs_f64() * 1000.0);
        }
        result.inference_ms.push(value.inference_ms);
        result.steps += 1;
        let now = self.frame_now();
        self.steps.take(&value, now);
        if let Some(s) = value.step_status.as_deref()
            && (s == "complete" || s == "impossible")
        {
            self.ending.push(if s == "complete" {
                "done"
            } else {
                "impossible"
            });
            self.recv_done = true;
            return;
        }
        let cfg = run.cfg;
        let g = classify(
            &value.rows,
            lane.held(),
            cfg.button_threshold,
            cfg.scroll_threshold,
            cfg.scroll_gain,
        );
        for line in lane.lines(&g) {
            let verb = line.split_whitespace().next().unwrap_or("");
            if PRESSES.contains(&verb) {
                if verb == "scroll" {
                    self.used_scrolls += 1;
                } else {
                    self.used_presses += 1;
                }
            }
            if self.used_presses > p.max_presses || self.used_scrolls > p.max_scrolls {
                // The screen did not show the effect Dexter wanted, so it
                // presses again. Never repeat a click without limit.
                result.detail = format!(
                    "press limit ({} clicks, {} scrolls) reached",
                    p.max_presses, p.max_scrolls
                );
                self.ending.push("stopped");
                self.recv_done = true;
                return;
            }
            if !self.dropped {
                self.queue.push_back(line);
            }
        }
    }
}

/// One WebSocket read as a server message: `None` for a ping or pong.
fn read(m: Option<Result<WsMessage, tungstenite::Error>>) -> Result<Option<Message>, Fail> {
    let m = match m {
        None => {
            return Err(Fail::Other(
                "ConnectionClosedOK".into(),
                "the dexter-server closed the connection".into(),
            ));
        }
        Some(Err(e)) => return Err(ws_fail(e)),
        Some(Ok(m)) => m,
    };
    let decoded = match m {
        WsMessage::Binary(b) => wire::decode(&b, true),
        WsMessage::Text(t) => wire::decode(t.as_bytes(), false),
        WsMessage::Close(_) => {
            return Err(Fail::Other(
                "ConnectionClosedOK".into(),
                "the dexter-server closed the connection".into(),
            ));
        }
        _ => return Ok(None),
    };
    decoded.map(Some).map_err(|e| Fail::Pointer(e.0))
}

async fn send(ws: &mut Ws, data: Vec<u8>) -> Result<(), Fail> {
    ws.send(WsMessage::Binary(data)).await.map_err(ws_fail)
}

/// TLS for `wss://`: the public web's roots, as Python's default context.
fn tls_config() -> rustls::ClientConfig {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_table_follows_the_polygon_corners() {
        // Every corner of CURSOR is drawn (black, on the outline).
        let img = RgbImage::from_pixel(40, 40, image::Rgb([1, 2, 3]));
        let px = frame_pixels(
            &img,
            Rect {
                x: 0,
                y: 0,
                w: 40,
                h: 40,
            },
            Some((5, 5)),
            true,
        );
        for (dx, dy) in CURSOR {
            assert_eq!(
                px.get_pixel((5 + dx) as u32, (5 + dy) as u32).0,
                [0, 0, 0],
                "{dx},{dy}"
            );
        }
    }

    #[test]
    fn steps_wait_for_the_whole_step_after_a_double_click() {
        let mut s = Steps::new(4);
        assert!(s.due(0));
        s.requested(0);
        assert!(!s.due(10));
        let r = |l: f64| [0.5, 0.5, l, 0.0, 0.0];
        let a = Actions {
            session_id: "s".into(),
            rows: vec![r(1.0), r(0.0), r(1.0), r(0.0)],
            first_frame_id: 2,
            read_frame_id: 0,
            inference_ms: 1.0,
            step_status: None,
        };
        s.take(&a, 3);
        assert_eq!((s.steps_end, s.request_after), (7, 7));
    }
}
