// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! `vrelay run`: the WebSocket link from this Mac to the relay.
//!
//! One loop owns the socket. It reads frames, answers pings, pings the relay
//! every 20 s and asks for `status.json` to be rewritten; it never waits on
//! a call or on the disk. Each call runs in its own task (the "ask first"
//! dialog on a blocking thread), `status.json` and `calls.log` have writers
//! of their own, so pongs keep flowing while a dialog is open.
//!
//! What must never happen, and what stops it:
//! - **A call runs twice.** Ids are remembered for 10 minutes in memory, and
//!   in `seen_calls.jsonl` across a restart of vrelay. The id must be on
//!   disk (appended and synced) before the call can run; if that fails, the
//!   call is refused. A record that cannot be read at start is moved aside
//!   and every call is refused until its 10 minutes are over.
//! - **A call runs after a cancel, a link that stayed away or its deadline.**
//!   A call waiting at its dialog has its state changed under the same lock
//!   that the dialog's answer is checked under, so a late "Allow" finds it
//!   stopped. While a call is in flight the relay pings every 2 s; three
//!   silent intervals count as a drop, as they do on the relay's side. Any
//!   bytes from the relay count as life, even part of a large frame still
//!   arriving, and time this loop spends sending is not silence: it cannot
//!   read meanwhile.
//! - **A result is lost to a dropped link.** Most drops are resets that
//!   recover in about a second. A dialog stays open, and a call waiting for
//!   `start` keeps waiting, for `reconnect_grace` after a drop (the relay
//!   holds the call that long too); a command already running keeps running,
//!   and one cleared to run (allowed, or `start`ed) that had not started
//!   when the drop was read waits, unstarted, like an Allow clicked after it.
//!   A finished result is kept until the relay acknowledges it
//!   (`result_ack`), and is sent again after every `welcome` until then, as
//!   long as the call's deadline has not passed.
//! - **A call the relay no longer holds runs after a reconnect.** After
//!   every `welcome` the relay says again (`start`) which of the calls this
//!   link carried over it still holds; any not confirmed within
//!   `reconnect_grace` is treated as cancelled, and an Allow clicked
//!   meanwhile waits for that answer instead of running the call.
//! - **A deadline stops while the Mac sleeps.** On macOS `Instant` does not
//!   count sleep, so every call also carries a deadline in unix seconds from
//!   the injected clock ([`Deadline`]); it is checked wherever a call could
//!   start, and a `welcome` closes the dialogs it has passed.
//! - **A tool outside `no_prompt` runs without Allow.** `Rules::decide`
//!   picks; only `Run` skips the dialog.
//! - **A flood of calls.** At most 16 calls in flight and one dialog on
//!   screen; past that a call is refused at once. Results kept for repeats
//!   are capped by size; an evicted one is still never run again.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use ring::signature::Ed25519KeyPair;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};
use vitruvian_relay_protocol::{
    decode_to_connector, encode, Call, CallResult, Hello, ReadResource, ResourceResult,
    ToConnector, ToRelay, ToolDef, CALL_BUDGET_SECS, FEATURE_READ_RESOURCE, IN_CALL_PING_SECS,
    MAX_FRAME_BYTES, MAX_MISSED_PINGS, PING_SECS, PROTOCOL, RECONNECT_GRACE_SECS,
};

use crate::auth::{fresh_token_checked_from, RefreshError};
use crate::awake::Awake;
use crate::bridge::{Bridge, BridgeOutput, Log, CALL_ID_RESERVE};
use crate::config::{client_config, Config};
use crate::keys::sign_hello;
use crate::prompt::{summarize, Waited};
use crate::rules::{self, Decision, Rules};
use crate::state::{
    device_path, ensure_dir, load_device, load_token_bytes, parse_tokens, status_path, sync_dir,
    write_private, Tokens,
};

pub const DENIED: &str = "Denied on the computer.";
/// A pause landed (`vrelay pause`) while the call waited or before it started.
pub const PAUSED: &str = "Paused on the computer.";
pub const ALREADY_STARTED: &str =
    "This call already started before vrelay restarted; not run again.";
pub const NOT_RECORDED: &str = "vrelay could not record this call; not run.";
pub const NOT_LOGGED: &str = "vrelay could not write this call to its log; not run.";
pub const BLIND: &str = "vrelay could not read its record of started calls, so it runs no \
                         calls for 10 minutes after starting; not run.";
/// What a call that arrives while vrelay is stopping is told.
pub const RESTARTING: &str = "vrelay is restarting (it is being updated or stopped); this call \
                              was not run. Try it again in a moment.";
/// How long a stopping vrelay waits for calls to finish and results to be
/// acknowledged. One step of the stop budget in [`crate::stopping`], which adds
/// the steps up against launchd's `ExitTimeOut`.
pub const DRAIN_SECS: u64 = crate::stopping::DRAIN_SECS;
/// How long it then spends sending what is still queued.
pub const FLUSH_SECS: u64 = crate::stopping::FLUSH_SECS;
/// How often the macOS permission state is read again, besides at start and
/// on every `SIGHUP`.
pub const PERMISSIONS_SECS: u64 = 60;
pub const BUSY: &str = "Too many calls are running on the computer; not run.";
pub const DIALOG_OPEN: &str = "Another call is waiting for an answer on the computer; not run.";
pub const EVICTED: &str =
    "This call already ran; its result is no longer kept, and it is not run again.";
const TIMED_OUT: &str = "No answer on the computer in time; not run.";
/// What a panel read is told when it is not for a panel the relay was sent.
/// The name a panel read goes under in `calls.log` (an MCP method, not a tool).
const READ_RESOURCE_TOOL: &str = "resources/read";
/// What a panel read is told when its server did not answer in time.
const TIMED_OUT_READ: &str = "The computer did not answer in time.";
pub const NOT_A_PANEL: &str = "Refused on the computer: only a tool's panel can be read.";
/// What a panel read is told when too many are already running.
pub const READS_BUSY: &str = "Too many panels are being read on the computer; try again.";
/// What a panel read is told when the panel does not fit in one frame.
pub const PANEL_TOO_BIG: &str = "That panel is too big to send.";
/// The most panel reads running at once.
const MAX_READS_IN_FLIGHT: usize = 4;
/// The longest address a panel read takes.
const MAX_URI_BYTES: usize = 512;
/// A tool's text longer than this is not a refusal message: no hint is added
/// to it (see `Shared::explain_blocked`).
const BLOCKED_TEXT_MAX_BYTES: usize = 4096;

const CANCELLED: &str = "Cancelled before it was allowed; not run.";
const CANCELLED_EARLY: &str = "Cancelled before it started; not run.";
const DROPPED: &str =
    "The link to the relay dropped while this call waited for an answer; not run.";
const STOPPING: &str = "vrelay stopped while this call waited for an answer; not run.";
const ID_TOO_LONG: &str = "Refused on the computer: the call id is longer than 256 bytes; not run.";
const TOO_BIG: &str = "The result could not be sent: it does not fit in one frame.";

/// The local record of every call (spec §7.3), in the log directory.
pub const CALLS_LOG: &str = "calls.log";
/// Ids of calls started in the last 10 minutes, in the state directory.
pub const SEEN_CALLS: &str = "seen_calls.jsonl";
/// The longest wait between reconnect attempts, in backoff units (seconds).
pub const MAX_BACKOFF: u64 = 60;
/// Rewrite `seen_calls.jsonl` without its expired ids after this many appends.
const COMPACT_EVERY: usize = 256;
/// Sending a frame may take `send_timeout` plus this long per byte (a floor
/// of 64 KB/s), so a 4 MiB result on a slow uplink is not cut off at 10 s.
const SEND_BYTES_PER_MS: usize = 64;

/// How often things happen, and the limits. Production uses
/// [`Timing::default`]; tests shrink it so the same code runs in
/// milliseconds.
#[derive(Debug, Clone)]
pub struct Timing {
    /// Ping the relay this often.
    pub ping_every: Duration,
    /// This many of our pings unanswered in a row ends the link; also this
    /// many silent `in_call_every` intervals while a call is in flight.
    pub max_missed: u32,
    /// The relay's ping interval while a call is in flight.
    pub in_call_every: Duration,
    /// Rewrite `status.json` at least this often.
    pub status_every: Duration,
    /// With no usable sign-in, look at `token.json` again this often.
    pub token_poll: Duration,
    /// Connected this long, the backoff starts again from 1 s.
    pub reset_after: Duration,
    /// Remember call ids this long.
    pub dedupe_window: Duration,
    /// Drop expired ids and results this often, calls or not.
    pub prune_every: Duration,
    /// One second of backoff.
    pub backoff_unit: Duration,
    pub connect_timeout: Duration,
    /// For a small frame; big ones get more (see `send_budget`).
    pub send_timeout: Duration,
    /// The relay's `welcome` must arrive within this of our `hello`.
    pub welcome_timeout: Duration,
    /// The longest an "ask first" dialog stays open.
    pub max_prompt: Duration,
    /// The longest a call may take, whatever its `deadline_ms` says.
    pub max_call: Duration,
    /// Calls waiting at a dialog or running, across connections.
    pub max_in_flight: usize,
    /// Dialogs on screen at once.
    pub max_dialogs: usize,
    /// Total size of the results kept for repeated ids.
    pub results_cap_bytes: usize,
    /// `calls.log` is rotated to `calls.log.1` past this size.
    pub log_max_bytes: u64,
    /// How long a call waits for its `running` line to be on disk.
    pub log_wait: Duration,
    /// A dropped link has this long to come back: a dialog stays open and a
    /// call waiting for `start` keeps waiting meanwhile. Results are kept
    /// for the next link either way.
    pub reconnect_grace: Duration,
    /// Told to stop (SIGTERM), the link stops taking calls and waits this long
    /// for the ones running to finish and for the relay to acknowledge every
    /// result, before it goes down. Part of the stop budget in
    /// [`crate::stopping`], which stays inside launchd's `ExitTimeOut`.
    pub drain_wait: Duration,
    /// Then, however the wait ended, this long to send what is still queued.
    pub flush_wait: Duration,
    /// Read the macOS permission state again this often (see
    /// [`Link::permissions`]).
    pub permissions_every: Duration,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing {
            ping_every: Duration::from_secs(PING_SECS),
            max_missed: MAX_MISSED_PINGS,
            in_call_every: Duration::from_secs(IN_CALL_PING_SECS),
            status_every: Duration::from_secs(20),
            token_poll: Duration::from_secs(10),
            reset_after: Duration::from_secs(60),
            dedupe_window: Duration::from_secs(600),
            prune_every: Duration::from_secs(60),
            backoff_unit: Duration::from_secs(1),
            connect_timeout: Duration::from_secs(30),
            send_timeout: Duration::from_secs(10),
            welcome_timeout: Duration::from_secs(20),
            max_prompt: crate::prompt::DEFAULT_TIMEOUT,
            max_call: Duration::from_secs(CALL_BUDGET_SECS),
            // desktop-commander serves calls over one stdio pipe, and an AI
            // app runs a handful at once; 16 is room to spare while keeping
            // well clear of tokio's 512 blocking threads.
            max_in_flight: 16,
            // One person answers one dialog at a time; stacked dialogs invite
            // an Allow meant for another.
            max_dialogs: 1,
            results_cap_bytes: 16 * 1024 * 1024,
            log_max_bytes: 10 * 1024 * 1024,
            log_wait: Duration::from_secs(10),
            reconnect_grace: Duration::from_secs(RECONNECT_GRACE_SECS),
            drain_wait: Duration::from_secs(DRAIN_SECS),
            flush_wait: Duration::from_secs(FLUSH_SECS),
            permissions_every: Duration::from_secs(PERMISSIONS_SECS),
        }
    }
}

/// Seconds since the epoch.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;
/// Given `cap`, a number in `0..=cap`.
pub type Rng = Arc<Mutex<dyn FnMut(u64) -> u64 + Send>>;
/// Asks the permission reader for one more read soon. Safe to call from
/// any thread, any number of times (reads do not pile up).
pub type ReadAgain = Arc<dyn Fn() + Send + Sync>;
/// Reads the macOS permission state (`privacy::report` with the system
/// probe). It blocks on macOS calls, so it only ever runs on a blocking
/// thread. It is handed a [`ReadAgain`] for work it starts on a thread of
/// its own (asking about a `vrelay permissions` request) to call when done,
/// so the answers are read at once rather than on the next tick.
pub type PermissionCheck = Arc<dyn Fn(&ReadAgain) -> crate::privacy::Report + Send + Sync>;

/// Reconnect delay for attempt `n` (from 0), in seconds: full jitter up to
/// `min(60, 2^n)`, never under 1. So the first retry is 1 s, none is 0 s,
/// and none is over 60 s.
pub fn backoff_secs(n: u32, rng: &mut dyn FnMut(u64) -> u64) -> u64 {
    let cap = if n >= 6 {
        MAX_BACKOFF
    } else {
        (1u64 << n).min(MAX_BACKOFF)
    };
    rng(cap).min(cap).max(1)
}

/// The production random source: `0..=cap` from the system's random source
/// (the longest wait if that fails).
pub fn system_rng(cap: u64) -> u64 {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 8];
    match ring::rand::SystemRandom::new().fill(&mut b) {
        Ok(()) => u64::from_le_bytes(b) % (cap + 1),
        Err(_) => cap,
    }
}

/// How long sending a frame of `bytes` may take.
pub fn send_budget(base: Duration, bytes: usize) -> Duration {
    base + Duration::from_millis((bytes / SEND_BYTES_PER_MS) as u64)
}

/// `https://relay` → `wss://relay/connect`. Plain `http` (→ `ws`, the token in
/// clear text) only for this machine itself, which is what the tests use.
pub fn connect_url(relay: &str) -> std::result::Result<String, String> {
    let relay = relay.trim_end_matches('/');
    if let Some(rest) = relay.strip_prefix("https://") {
        return Ok(format!("wss://{rest}/connect"));
    }
    if let Some(rest) = relay.strip_prefix("http://") {
        let authority = rest.split('/').next().unwrap_or("");
        let host = match authority.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or(""),
            None => authority.split(':').next().unwrap_or(""),
        };
        if matches!(host, "127.0.0.1" | "localhost" | "::1") {
            return Ok(format!("ws://{rest}/connect"));
        }
    }
    Err(format!(
        "the relay URL {relay} must start with https:// (http:// only for this machine)"
    ))
}

/// Asked at the last moment before a call is sent to the tool: is it still
/// wanted, now? (Not cancelled, not waiting for a dropped link to come back
/// and confirm it, the deadline not passed.)
pub type StillWanted = Arc<dyn Fn() -> bool + Send + Sync>;

/// The tool side: `desktop-commander` through the bridge (fakes in tests).
pub trait Tools: Send + Sync + 'static {
    /// Every tool, unfiltered.
    fn list(&self) -> impl Future<Output = Vec<ToolDef>> + Send;
    /// Runs `tool`, but only if `wanted` still says yes once the tool side
    /// is ready to take it (after a restart of desktop-commander, say):
    /// `None` means it was not sent.
    fn call(
        &self,
        tool: &str,
        args: Value,
        deadline: Instant,
        wanted: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send;
    /// Reads one resource (a tool's panel), its MCP `contents`, by
    /// `deadline`. The caller has checked the address may be read. A tool
    /// side with no resources says so.
    fn read_resource(
        &self,
        uri: &str,
        deadline: Instant,
    ) -> impl Future<Output = std::result::Result<Value, String>> + Send {
        let _ = (uri, deadline);
        async { Err("this tool side has no resources".to_string()) }
    }
}

impl Tools for Bridge {
    fn list(&self) -> impl Future<Output = Vec<ToolDef>> + Send {
        self.tools()
    }

    fn call(
        &self,
        tool: &str,
        args: Value,
        deadline: Instant,
        wanted: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        Bridge::call_if(self, tool, args, deadline, move || wanted())
    }

    fn read_resource(
        &self,
        uri: &str,
        deadline: Instant,
    ) -> impl Future<Output = std::result::Result<Value, String>> + Send {
        Bridge::read_resource(self, uri, deadline)
    }
}

/// The "ask first" dialog. Blocking: it runs on its own thread.
pub trait Asker: Send + Sync + 'static {
    /// Returns as soon as `dismiss` is set, closing the dialog. `session`:
    /// offer "Allow for session" too.
    fn ask(
        &self,
        tool: &str,
        summary: &str,
        session: bool,
        timeout: Duration,
        dismiss: &AtomicBool,
    ) -> Waited;

    /// Like [`ask`](Self::ask), with the call's arguments too, for an asker
    /// that shows the question somewhere else as well (`phone::WithPhone`).
    fn ask_call(
        &self,
        tool: &str,
        _args: &Value,
        summary: &str,
        session: bool,
        timeout: Duration,
        dismiss: &AtomicBool,
    ) -> Waited {
        self.ask(tool, summary, session, timeout, dismiss)
    }
}

/// The real dialog (`osascript`).
pub struct Dialog;

impl Asker for Dialog {
    fn ask(
        &self,
        tool: &str,
        summary: &str,
        session: bool,
        timeout: Duration,
        dismiss: &AtomicBool,
    ) -> Waited {
        crate::prompt::ask(tool, summary, session, timeout).wait_or_dismiss(dismiss)
    }
}

/// Why there is no token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenError {
    /// Only `vrelay login` helps (a revoked or missing refresh token, a
    /// broken `token.json`). The link waits for `token.json` to change.
    SignInAgain(String),
    /// The issuer is out of reach; try again with the backoff.
    Unavailable(String),
}

/// Where the access token comes from. Blocking (a refresh is an HTTPS call).
pub trait TokenSource: Send + Sync + 'static {
    /// `Ok(None)`: nobody has signed in yet.
    fn token(&self) -> std::result::Result<Option<String>, TokenError>;
    /// Whether a sign-in is still there. Checked while connected, so that
    /// `vrelay logout` takes the link down instead of leaving it up until
    /// the relay closes it at the token's expiry. Cheap; never a refresh.
    fn signed_in(&self) -> bool {
        true
    }
}

/// Refreshes the tokens read from the given `token.json` bytes.
type Refresh =
    dyn Fn(&Config, &mut Tokens, &[u8]) -> std::result::Result<String, RefreshError> + Send + Sync;

/// `token.json`, refreshed (and saved) when it is close to expiry. Once the
/// issuer has said no, the same `token.json` is never sent to it again: the
/// answer stays "sign in again" until the file changes.
pub struct FileTokens {
    cfg: Config,
    refresh: Box<Refresh>,
    /// The `token.json` bytes that were refused, and why.
    parked: Mutex<Option<(Vec<u8>, String)>>,
}

impl FileTokens {
    pub fn new(cfg: Config) -> FileTokens {
        FileTokens::with_refresh(
            cfg,
            Box::new(|cfg, t, before| fresh_token_checked_from(cfg, t, Some(before))),
        )
    }

    pub fn with_refresh(cfg: Config, refresh: Box<Refresh>) -> FileTokens {
        FileTokens {
            cfg,
            refresh,
            parked: Mutex::new(None),
        }
    }
}

impl TokenSource for FileTokens {
    fn token(&self) -> std::result::Result<Option<String>, TokenError> {
        let bytes = match load_token_bytes(&self.cfg.dir) {
            Ok(Some(b)) => b,
            Ok(None) => {
                *self.parked.lock().unwrap() = None;
                return Ok(None);
            }
            Err(e) => {
                return Err(TokenError::Unavailable(format!(
                    "read the saved sign-in: {e}"
                )))
            }
        };
        if let Some((b, why)) = self.parked.lock().unwrap().as_ref() {
            if *b == bytes {
                return Err(TokenError::SignInAgain(why.clone()));
            }
        }
        let park = |why: String| {
            *self.parked.lock().unwrap() = Some((bytes.clone(), why.clone()));
            Err(TokenError::SignInAgain(why))
        };
        // From the bytes just read, so the refresh can save over exactly
        // those and nothing newer.
        let mut t = match parse_tokens(&bytes) {
            Ok(t) => t,
            Err(e) => return park(format!("{} ({e})", crate::auth::SIGN_IN_AGAIN)),
        };
        match (self.refresh)(&self.cfg, &mut t, &bytes) {
            Ok(token) => {
                *self.parked.lock().unwrap() = None;
                Ok(Some(token))
            }
            Err(e @ RefreshError::Rejected(_)) => park(e.to_string()),
            Err(e @ RefreshError::Unavailable(_)) => Err(TokenError::Unavailable(e.to_string())),
        }
    }

    /// The saved sign-in is there (`vrelay logout` removes it). One that
    /// cannot be read right now (a locked Keychain) counts as there: the
    /// link is not dropped for a read that may work again in a moment.
    fn signed_in(&self) -> bool {
        !matches!(load_token_bytes(&self.cfg.dir), Ok(None))
    }
}

/// Test-only pauses at points a race could otherwise only hit by luck.
#[cfg(test)]
#[derive(Default, Clone)]
pub(crate) struct Hooks {
    /// After a call's id is on disk, before it runs (no dialog).
    pub before_run: Option<Gate>,
    /// After a call's id is on disk, before its dialog opens.
    pub before_ask: Option<Gate>,
    /// A call cleared to run (allowed, or needing no dialog), before its
    /// `running` line is written.
    pub cleared: Option<Gate>,
    /// While set, the calls-log writer waits before each line.
    pub hold_log: Option<Arc<AtomicBool>>,
    /// The link loop, about to send the pong for a ping numbered below the
    /// first: it waits here as it would in a slow send (it reads nothing
    /// meanwhile).
    pub hold_pong: Option<(u64, Gate)>,
    /// Before a call's id is appended to `seen_calls.jsonl`.
    pub before_record: Option<Gate>,
    /// While set, appending an id fails (a full or broken disk).
    pub fail_record: Option<Arc<AtomicBool>>,
    /// A `shutdown` call that has paused the rules, before its answer is
    /// handed to the link.
    pub after_shutdown: Option<Gate>,
    /// A `shutdown` that is still wanted, before it takes its turn on the
    /// rules.
    pub before_shutdown_turn: Option<Gate>,
    /// A `shutdown` that has paused the rules in memory, before it writes
    /// the file.
    pub before_shutdown_write: Option<Gate>,
    /// While set, a `shutdown` cannot write rules.toml (a full or read-only
    /// disk), though the file loads.
    pub fail_rules_write: Option<Arc<AtomicBool>>,
    /// While set, the next `shutdown` call panics once it has paused the
    /// rules, and clears it: cleared says the panic has happened.
    pub panic_in_shutdown: Option<Arc<AtomicBool>>,
    /// A `shutdown` whose answer is with the link and whose reload is done,
    /// before it makes sure the relay was told.
    pub finish_gap: Option<Gate>,
    /// A reload that has read the file, before it replaces the rules in use.
    pub reload_mid: Option<Gate>,
    /// The reloads started so far, kept as each one starts: the count
    /// `status.json` reaches once it has caught up, which its own writer
    /// task gets to a moment later. Tests count from this, not the file.
    pub reloads: Option<Arc<AtomicU64>>,
}

/// `reached` is notified when the task gets there; it then waits for `go`.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct Gate {
    pub reached: Arc<tokio::sync::Notify>,
    pub go: Arc<tokio::sync::Notify>,
}

/// Everything `vrelay run` needs.
pub struct Link<T, A, K> {
    /// The state directory (`device.json`, `status.json`, `seen_calls.jsonl`).
    pub dir: PathBuf,
    /// Where `calls.log` goes.
    pub log_dir: PathBuf,
    pub relay_url: String,
    pub tools: Arc<T>,
    pub asker: Arc<A>,
    pub tokens: Arc<K>,
    /// As loaded at start; `SIGHUP` reloads them.
    pub rules: Rules,
    /// Holds the Mac awake while `rules.keep_awake` is on; a reload that
    /// flips the setting starts or stops it. Started by the caller.
    pub awake: Arc<Awake>,
    /// The key at start. Each `hello` signs with the key saved at that moment
    /// ([`Link::current_key`]), so a new `vrelay login` needs no restart.
    pub key: Arc<Ed25519KeyPair>,
    pub timing: Timing,
    pub clock: Clock,
    pub rng: Rng,
    pub log: Log,
    /// For `wss://`. `None`: config.rs's shared client config.
    pub tls: Option<Arc<rustls::ClientConfig>>,
    /// Reads the macOS permission state for `status.json`: at start, on
    /// every `SIGHUP` and every `timing.permissions_every`, each time on a
    /// blocking thread. `None`: the status says nothing about permissions.
    pub permissions: Option<PermissionCheck>,
    /// Nudged by `SIGUSR1` (`vrelay run` in main.rs watches it): read the
    /// permissions again now and do nothing else, unlike `SIGHUP`, which
    /// reloads the rules. `vrelay permissions` sends it every two seconds
    /// while it waits for a switch to be turned on. Nudges that arrive while
    /// a read is running make one more read, not a pile of them.
    pub read_permissions: Arc<tokio::sync::Notify>,
    /// `HOME` (`Config::home`): where the folders a blocked call is blamed on
    /// are ([`crate::privacy::blocked_hint`]).
    pub home: PathBuf,
    #[cfg(test)]
    pub(crate) hooks: Hooks,
}

// --------------------------------------------------------------- calls log

enum LogMsg {
    Line(String),
    /// Written and synced to disk before the answer is sent.
    Synced(
        String,
        std::sync::mpsc::Sender<std::result::Result<(), String>>,
    ),
    Flush(std::sync::mpsc::Sender<()>),
}

/// `calls.log`, written in order by a thread of its own so a slow disk
/// never holds up the link loop.
#[derive(Clone)]
struct CallLog {
    tx: std::sync::mpsc::Sender<LogMsg>,
}

impl CallLog {
    fn start(
        dir: PathBuf,
        max_bytes: u64,
        log: Log,
        #[cfg(test)] hold: Option<Arc<AtomicBool>>,
    ) -> CallLog {
        let (tx, rx) = std::sync::mpsc::channel::<LogMsg>();
        std::thread::spawn(move || {
            for msg in rx {
                match msg {
                    LogMsg::Line(line) => {
                        #[cfg(test)]
                        while hold.as_ref().is_some_and(|h| h.load(Ordering::SeqCst)) {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        if let Err(e) = append_log_line(&dir, max_bytes, &line, false) {
                            log(&format!("could not write the calls log: {e}"));
                        }
                    }
                    LogMsg::Synced(line, done) => {
                        #[cfg(test)]
                        while hold.as_ref().is_some_and(|h| h.load(Ordering::SeqCst)) {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        let r = append_log_line(&dir, max_bytes, &line, true);
                        if let Err(e) = &r {
                            log(&format!("could not write the calls log: {e}"));
                        }
                        let _ = done.send(r);
                    }
                    LogMsg::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        CallLog { tx }
    }

    fn line(&self, v: Value) {
        let _ = self.tx.send(LogMsg::Line(v.to_string()));
    }

    /// Writes `v` (after every line sent before it) and syncs the file.
    /// Blocking; waits at most `limit`.
    fn line_synced(&self, v: Value, limit: Duration) -> std::result::Result<(), String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx
            .send(LogMsg::Synced(v.to_string(), tx))
            .map_err(|_| "the calls log writer has stopped".to_string())?;
        rx.recv_timeout(limit)
            .map_err(|_| format!("the calls log was not written within {limit:?}"))?
    }

    /// Waits (at most `limit`) until every line sent so far is written.
    fn flush(&self, limit: Duration) {
        let (tx, rx) = std::sync::mpsc::channel();
        if self.tx.send(LogMsg::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(limit);
        }
    }
}

/// Opens `path` for appending; a new file is created at mode 0600 (never
/// wider first, and its folder synced), an old one is tightened to 0600.
fn open_private_append(path: &Path) -> std::result::Result<std::fs::File, String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let existed = path.exists();
    let f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("open {}: {e}", path.display()))?;
    let mode = f
        .metadata()
        .map_err(|e| format!("{}: {e}", path.display()))?
        .permissions()
        .mode();
    if mode & 0o077 != 0 {
        f.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("make {} private: {e}", path.display()))?;
    }
    if !existed {
        sync_dir(path);
    }
    Ok(f)
}

/// One line to `calls.log`, rotating it to `calls.log.1` (replacing an older
/// one) first if the line would take it past `max_bytes`.
fn append_log_line(
    dir: &Path,
    max_bytes: u64,
    line: &str,
    sync: bool,
) -> std::result::Result<(), String> {
    ensure_dir(dir)?;
    let path = dir.join(CALLS_LOG);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size > 0 && size + line.len() as u64 + 1 > max_bytes {
        let old = dir.join(format!("{CALLS_LOG}.1"));
        std::fs::rename(&path, &old).map_err(|e| format!("rotate {}: {e}", path.display()))?;
    }
    let mut f = open_private_append(&path)?;
    f.write_all(format!("{line}\n").as_bytes())
        .and_then(|_| if sync { f.sync_data() } else { Ok(()) })
        .map_err(|e| format!("write {}: {e}", path.display()))
}

/// What happens to a call once its dialog has ended: `None` runs it, else
/// (log decision, result text, whether to send that result). `in_time`: the
/// call's deadline has not passed. Past it the relay has failed the call, or
/// will within the transit margin it subtracted from `deadline_ms` (about
/// 6 s), and answers with its own deadline error, so nothing is sent: a
/// dialog that answers in the same instant the deadline fires must not
/// depend on which of the two won.
fn prompt_refusal(
    stop: Option<Stop>,
    waited: Waited,
    in_time: bool,
) -> Option<(&'static str, &'static str, bool)> {
    match (stop, waited) {
        (Some(Stop::Cancelled), _) => Some(("cancelled at prompt", CANCELLED, false)),
        (Some(Stop::LinkDropped), _) => Some(("link dropped at prompt", DROPPED, false)),
        (Some(Stop::Shutdown), _) => Some(("link dropped at prompt", STOPPING, false)),
        (Some(Stop::Expired), _) => Some(("timed out", TIMED_OUT, false)),
        // The relay still waits on it: say why.
        (Some(Stop::Paused), _) => Some(("paused at prompt", PAUSED, true)),
        (None, Waited::Allow | Waited::AllowForSession) if in_time => None,
        // The dialog's own limit can end before the call's deadline: the
        // relay still waits then, so it is told.
        (None, Waited::Allow | Waited::AllowForSession) | (None, Waited::TimedOut) => {
            Some(("timed out", TIMED_OUT, in_time))
        }
        (None, Waited::Deny) | (None, Waited::Dismissed) => Some(("denied", DENIED, in_time)),
    }
}

// ------------------------------------------------------------------- calls

/// Why a call waiting at its dialog will not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Cancelled,
    LinkDropped,
    Shutdown,
    /// Its deadline passed: the relay has given up on it.
    Expired,
    /// `vrelay pause` (the rules now say paused).
    Paused,
}

enum Phase {
    /// Received `Call` and sent `Ack`; waiting for `Start` from the relay
    /// before recording, prompting, or running.
    AwaitingStart {
        ask_first: bool,
        tx: Option<tokio::sync::oneshot::Sender<()>>,
        stop: Option<Stop>,
    },
    /// The dialog is (about to be) open.
    Prompting {
        dismiss: Arc<AtomicBool>,
        stop: Option<Stop>,
    },
    /// In `desktop-commander` (or about to be). A cancel or a pause before
    /// it starts stops it; after, a cancel only drops the result and a pause
    /// lets it finish (P1 does not stop the command). `started` turns true
    /// at the last check before the tool is sent the call. Until then a
    /// dropped link holds it back: see [`MayStart::Wait`].
    Running { cancelled: bool, started: bool },
    /// The result, kept to answer a repeat of the id, and, until the relay
    /// says it has it (`acked`), to send again after a reconnect.
    Done { result: CallResult, acked: bool },
    /// Done, but its result was dropped to save memory. A repeat gets
    /// [`EVICTED`].
    Evicted,
}

/// What [`Shared::may_start`] says about a call cleared to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MayStart {
    /// Start it.
    Go,
    /// Not yet: there is no link, or the link welcomed since the call's own
    /// dropped has not confirmed it (`start`). The relay holds the call
    /// across the drop and waits for its result, so it is not dropped here
    /// either: it starts once confirmed, and ends if it is not (no link
    /// within `reconnect_grace`, or no `start` within it after a `welcome`;
    /// see [`Shared::link_lost`] and [`Shared::await_confirmation`]) or at
    /// its deadline.
    Wait,
    /// Never: it has been finished here (cancelled, paused, past its
    /// deadline), or is no longer waiting to start.
    No,
}

impl Phase {
    /// Ends the wait of a call that has not run yet: one waiting for `start`
    /// wakes to see `why`; one at its dialog has the dialog closed. Anything
    /// else (running, done, already stopped) is left alone.
    fn stop(&mut self, why: Stop) {
        match self {
            Phase::AwaitingStart { tx, stop, .. } if stop.is_none() => {
                *stop = Some(why);
                if let Some(tx) = tx.take() {
                    let _ = tx.send(());
                }
            }
            Phase::Prompting { dismiss, stop } if stop.is_none() => {
                *stop = Some(why);
                dismiss.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
    }
}

/// When a call's wait ends. Two clocks, because on macOS `Instant` does not
/// count the time the Mac sleeps: a dialog left open under a closed lid would
/// still have most of its time "left" an hour later, long after the relay
/// gave the call up. `at` times the waits that run while the Mac is awake
/// (a timer, a dialog's limit); `unix` is read from the injected wall clock
/// and is what says "too late" after a sleep. A call is past its deadline
/// when either has passed.
#[derive(Clone, Copy, Debug)]
struct Deadline {
    at: Instant,
    /// Unix seconds. Rounded up, plus a second, so the wall clock (whole
    /// seconds) never ends a call before `at` has.
    unix: u64,
}

impl Deadline {
    fn new(received: Instant, now_unix: u64, budget: Duration) -> Deadline {
        Deadline {
            at: received.checked_add(budget).unwrap_or(received),
            unix: now_unix
                .saturating_add(budget.as_secs())
                .saturating_add(u64::from(budget.subsec_nanos() > 0))
                .saturating_add(1),
        }
    }

    /// Past the deadline by either clock.
    fn passed(&self, now_unix: u64) -> bool {
        Instant::now() >= self.at || now_unix >= self.unix
    }

    /// Past the deadline by the wall clock alone: what a sleeping Mac sees.
    fn slept_through(&self, now_unix: u64) -> bool {
        now_unix >= self.unix
    }
}

struct Entry {
    at: Instant,
    /// The call's deadline (clamped to the call budget).
    deadline: Deadline,
    /// The connection it came on.
    conn: u64,
    /// Set when a link is welcomed again while the call is open: the call
    /// must be confirmed by a `Start` from the relay before the next link
    /// event (value: the `link_epoch` of that welcome), or it is treated as
    /// cancelled. See [`Shared::await_confirmation`].
    unconfirmed: Option<u64>,
    phase: Phase,
}

#[derive(Default)]
struct Calls {
    live: HashMap<String, Entry>,
    /// From `seen_calls.jsonl` at start: started by an earlier vrelay.
    before_restart: HashMap<String, u64>,
    /// What `seen_calls.jsonl` should hold: (id, unix time started).
    seen: Vec<(String, u64)>,
    /// Appends since `seen_calls.jsonl` was last rewritten.
    appended: usize,
    /// The record could not be read at start: refuse every call until then.
    blind_until: Option<u64>,
    /// Ids of `Done` entries, oldest first, and the bytes their results hold.
    done_order: VecDeque<String>,
    stored_bytes: usize,
}

fn result_bytes(r: &CallResult) -> usize {
    let len = |v: &Value| serde_json::to_string(v).map(|s| s.len()).unwrap_or(0);
    len(&r.content)
        + r.structured_content.as_ref().map_or(0, len)
        + r.meta.as_ref().map_or(0, len)
        + r.call_id.len()
}

impl Calls {
    /// Forgets results and ids older than the window. True if `seen` shrank.
    fn prune(&mut self, now: Instant, now_unix: u64, window: Duration) -> bool {
        let mut freed = 0;
        self.live.retain(|_, e| {
            let keep = !matches!(e.phase, Phase::Done { .. } | Phase::Evicted)
                || now.saturating_duration_since(e.at) <= window;
            if !keep {
                if let Phase::Done { result, .. } = &e.phase {
                    freed += result_bytes(result);
                }
            }
            keep
        });
        self.stored_bytes = self.stored_bytes.saturating_sub(freed);
        let live = &self.live;
        self.done_order.retain(|id| live.contains_key(id));
        let w = window.as_secs();
        let before = self.seen.len();
        self.seen.retain(|(_, t)| now_unix.saturating_sub(*t) <= w);
        self.before_restart
            .retain(|_, t| now_unix.saturating_sub(*t) <= w);
        self.seen.len() != before
    }

    /// Stores `r` as the call's result, then drops the oldest results'
    /// payloads while the total is over `cap` (their ids stay). A result the
    /// relay has acknowledged goes first: one it has not may yet have to be
    /// sent again. `owed`: the relay is waiting for this result (so it is
    /// sent, and sent again after a reconnect until acknowledged); `false`
    /// for one only kept to answer a repeat of the id.
    fn finish(&mut self, id: &str, r: CallResult, cap: usize, owed: bool) {
        let Some(e) = self.live.get_mut(id) else {
            return;
        };
        self.stored_bytes += result_bytes(&r);
        e.phase = Phase::Done {
            result: r,
            acked: !owed,
        };
        self.done_order.push_back(id.to_string());
        while self.stored_bytes > cap {
            let live = &self.live;
            let acked = self.done_order.iter().position(|id| {
                matches!(
                    live.get(id).map(|e| &e.phase),
                    Some(Phase::Done { acked: true, .. })
                )
            });
            let Some(old) = self.done_order.remove(acked.unwrap_or(0)) else {
                break;
            };
            if let Some(e) = self.live.get_mut(&old) {
                if let Phase::Done { result, .. } = &e.phase {
                    self.stored_bytes = self.stored_bytes.saturating_sub(result_bytes(result));
                    e.phase = Phase::Evicted;
                }
            }
        }
    }

    /// The relay has the result: it need not be sent again.
    fn acked(&mut self, id: &str) {
        if let Some(Phase::Done { acked, .. }) = self.live.get_mut(id).map(|e| &mut e.phase) {
            *acked = true;
        }
    }

    /// The results the relay has not acknowledged, for calls it may still
    /// be waiting on (their deadline has not passed).
    fn unacked(&self, now_unix: u64) -> Vec<CallResult> {
        self.live
            .values()
            .filter(|e| !e.deadline.passed(now_unix))
            .filter_map(|e| match &e.phase {
                Phase::Done {
                    result,
                    acked: false,
                } => Some(result.clone()),
                _ => None,
            })
            .collect()
    }

    fn in_flight(&self) -> usize {
        self.live
            .values()
            .filter(|e| {
                matches!(
                    e.phase,
                    Phase::AwaitingStart { .. } | Phase::Prompting { .. } | Phase::Running { .. }
                )
            })
            .count()
    }

    /// Whether the relay is still waiting on a call from this connection,
    /// and so pinging every 2 s: not once it was cancelled (it keeps running
    /// here, but the relay forgot it), stopped at its dialog, answered, or
    /// past its deadline.
    fn relay_waiting_on(&self, conn: u64, now_unix: u64) -> bool {
        self.live.values().any(|e| {
            e.conn == conn
                && !e.deadline.passed(now_unix)
                && matches!(
                    e.phase,
                    Phase::AwaitingStart { stop: None, .. }
                        | Phase::Prompting { stop: None, .. }
                        | Phase::Running {
                            cancelled: false,
                            ..
                        }
                )
        })
    }

    fn dialogs(&self) -> usize {
        self.live
            .values()
            .filter(|e| {
                matches!(
                    e.phase,
                    Phase::AwaitingStart {
                        ask_first: true,
                        stop: None,
                        ..
                    } | Phase::Prompting { stop: None, .. }
                )
            })
            .count()
    }

    fn seen_body(&self) -> String {
        self.seen
            .iter()
            .map(|(id, t)| format!("{}\n", json!({"id": id, "t": t})))
            .collect()
    }
}

/// What `seen_calls.jsonl` says at start.
enum SeenFile {
    Read(Vec<(String, u64)>),
    /// Missing, or empty.
    None,
    /// It could not be read, or a line is not an id record. Any id could
    /// be in what was lost.
    Unreadable(String),
}

fn read_seen(path: &Path) -> SeenFile {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SeenFile::None,
        Err(e) => return SeenFile::Unreadable(e.to_string()),
    };
    let mut out = Vec::new();
    let lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    for (i, l) in lines.iter().enumerate() {
        if l.trim().is_empty() {
            continue;
        }
        let rec = serde_json::from_str::<Value>(l)
            .ok()
            .and_then(|v| Some((v.get("id")?.as_str()?.to_string(), v.get("t")?.as_u64()?)));
        match rec {
            Some(r) => out.push(r),
            // Each id is one `write` of the record plus its newline, synced
            // before the call runs. A last line with no newline is an append
            // that never finished: that call never ran, so the line can go.
            None if i == last => {}
            None => return SeenFile::Unreadable(format!("line {} is not an id record", i + 1)),
        }
    }
    SeenFile::Read(out)
}

/// The name of a moved-aside record: `seen_calls.jsonl.corrupt-<unix time>`.
const CORRUPT: &str = ".corrupt-";

/// The end of a refusal window opened by an unreadable record, if one is
/// still open: the newest `seen_calls.jsonl.corrupt-<ts>` with `ts` less
/// than a window ago (a `ts` in the future counts as now).
fn open_window(dir: &Path, now_unix: u64, window: Duration) -> Option<u64> {
    let prefix = format!("{SEEN_CALLS}{CORRUPT}");
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_prefix(&prefix)?
                .parse::<u64>()
                .ok()
        })
        .map(|ts| ts.min(now_unix) + window.as_secs())
        .filter(|until| now_unix < *until)
        .max()
}

/// Deletes the moved-aside records whose refusal window is over: every id
/// in them is older than the window, so they mark nothing any more.
/// Returns how many went.
fn remove_expired_records(dir: &Path, now_unix: u64, window: Duration) -> usize {
    let prefix = format!("{SEEN_CALLS}{CORRUPT}");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut gone = 0;
    for e in entries.filter_map(|e| e.ok()) {
        let name = e.file_name();
        let Some(ts) = name
            .to_str()
            .and_then(|n| n.strip_prefix(&prefix))
            .and_then(|t| t.parse::<u64>().ok())
        else {
            continue;
        };
        if ts.min(now_unix) + window.as_secs() <= now_unix && std::fs::remove_file(e.path()).is_ok()
        {
            gone += 1;
        }
    }
    gone
}

/// One of the [`MAX_READS_IN_FLIGHT`] places for a panel read; given back
/// when it is dropped.
struct ReadSlot(Arc<AtomicUsize>);

impl ReadSlot {
    fn take(counter: &Arc<AtomicUsize>) -> Option<ReadSlot> {
        if counter.fetch_add(1, Ordering::SeqCst) >= MAX_READS_IN_FLIGHT {
            counter.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(ReadSlot(counter.clone()))
    }
}

impl Drop for ReadSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The answer to a panel read: the page's `contents`, or why not.
fn resource_answer(call_id: &str, contents: std::result::Result<Value, &str>) -> ToRelay {
    let (contents, is_error) = match contents {
        Ok(c) => (c, false),
        Err(why) => (json!(why), true),
    };
    ToRelay::ResourceResult(ResourceResult {
        call_id: call_id.to_string(),
        contents,
        is_error,
    })
}

fn error_result(call_id: &str, text: &str) -> CallResult {
    CallResult {
        call_id: call_id.to_string(),
        content: json!([{"type": "text", "text": text}]),
        is_error: true,
        truncated: false,
        structured_content: None,
        meta: None,
    }
}

type Out = mpsc::UnboundedSender<ToRelay>;

/// What the link loop and the call tasks share.
struct Shared<T, A> {
    tools: Arc<T>,
    asker: Arc<A>,
    rules: Mutex<Rules>,
    /// The commands desktop-commander issued one-time codes for, so the
    /// run's dialog shows what it runs ([`crate::panel_tools::Prepared`]).
    prepared: crate::panel_tools::Prepared,
    /// What the last reviewed run returned, for `reviewed_run_output`
    /// ([`crate::panel_tools::LastRun`]).
    last_run: crate::panel_tools::LastRun,
    awake: Arc<Awake>,
    calls: Mutex<Calls>,
    dir: PathBuf,
    timing: Timing,
    clock: Clock,
    log: Log,
    calls_log: CallLog,
    /// Serialises writes to `seen_calls.jsonl`.
    seen_lock: Mutex<()>,
    /// The connection that is up, for `tools_changed` after a reload.
    current: Mutex<Option<(u64, Out)>>,
    /// The tools the relay was last sent on the connection that is up (in
    /// its `hello` or a `tools_changed`). A reload compares against this,
    /// not only against the old rules: the tools themselves can change
    /// without the rules changing (Vitruvian Courier's appear once
    /// `vrelay courier connect` saves a token).
    sent_tools: Mutex<Vec<ToolDef>>,
    /// Bumped when a link is welcomed and when one that was ends, so the
    /// timer started by a drop can tell whether anything came since.
    link_epoch: AtomicU64,
    /// Stopping: no new call is taken (see [`Timing::drain_wait`]).
    draining: AtomicBool,
    /// Bumped by every reload that loaded, so a connection whose `hello`
    /// was built before one (and welcomed after) can catch up.
    rules_gen: AtomicU64,
    /// What `status.json` says about the rules in use: paused, the loaded
    /// file's SHA-256, and why the last reload failed (if it did).
    rules_state: Arc<Mutex<Value>>,
    /// Reloads handled so far.
    reloads: AtomicU64,
    /// How many `shutdown` calls are between pausing the rules in memory and
    /// having handed their answers to the link (a count: two can overlap): a
    /// reload then sends nothing (no `tools_changed`), so an answer is the
    /// first thing the relay hears.
    answering: Arc<AtomicUsize>,
    /// Held while the rules in use are being changed from outside the call
    /// path: a reload reads the file and replaces them, a `shutdown` pauses
    /// them and writes the file. One at a time, so a reload that read the
    /// file before a `shutdown` can never put the old rules back after it.
    /// (A reload's slow part, the tool list, is done before it takes this.)
    rules_turn: tokio::sync::Mutex<()>,
    /// A `shutdown` could not write `paused = true` to rules.toml, so the
    /// pause is held in memory: a reload that reads a file that is not paused
    /// keeps it, until the file says paused (`vrelay pause`), the person runs
    /// `vrelay resume` (a request the reload takes, `status::request_resume`),
    /// or vrelay restarts. A plain reload, an edit and a call never release it.
    hold_pause: AtomicBool,
    /// Milliseconds ([`crate::status::now_millis`]): a `vrelay resume` request
    /// counts only if it was made strictly after this. Set when the agent
    /// starts and at every `shutdown` (under the rules turn), and moved up to
    /// a request when one is honoured. In memory, so a request file that
    /// could not be removed (a read-only state folder is exactly when the
    /// write fails) cannot count twice or count when it is old.
    resume_not_before: AtomicU64,
    /// Nudged by a reload (`SIGHUP`, as `vrelay reload`, `pause`, `resume`
    /// and `logout` send): rewrite the status at once and check that the
    /// sign-in is still there.
    check_now: Arc<tokio::sync::Notify>,
    /// Nudged by a finished permission read: rewrite the status at once,
    /// and nothing else. Never [`Shared::check_now`], whose sign-in check
    /// takes the link down when the Keychain answers "no" for a moment.
    rewrite_status: Arc<tokio::sync::Notify>,
    /// The last macOS permission report, as the reader keeps it for
    /// `status.json`: what a blocked call is explained from, with no disk
    /// read. Empty until the first read lands, or if this link reads none.
    permissions: Arc<Mutex<Option<Value>>>,
    /// `HOME`, for [`crate::privacy::blocked_hint`].
    home: PathBuf,
    /// Panel reads running now ([`MAX_READS_IN_FLIGHT`]).
    reads: Arc<AtomicUsize>,
    #[cfg(test)]
    hooks: Hooks,
}

/// The arguments of a call as `calls.log` may hold them. The one-time code
/// that runs a reviewed command (`grant` of `run_reviewed_call`, `approval`
/// of `approve_reviewed_call`) is a credential until it is used or expires,
/// and `calls.log` is a plain file that backups and the person's own tools
/// read, so it is never written there.
fn loggable(tool: &str, args: &Value) -> Value {
    let keys: &[&str] = match tool {
        crate::panel_tools::RUN_REVIEWED => &["grant"],
        crate::panel_tools::APPROVE => &["approval"],
        _ => return args.clone(),
    };
    let mut out = args.clone();
    if let Some(o) = out.as_object_mut() {
        for k in keys {
            if o.contains_key(*k) {
                o.insert((*k).to_string(), json!("[redacted]"));
            }
        }
    }
    out
}

/// One `shutdown` call that is answering ([`Shared::answering`]). The count
/// goes down when this is dropped, however the call ends (a panic in a log
/// callback included), so a call that dies cannot leave every later reload
/// unable to tell the relay about its tools.
struct Answering(Arc<AtomicUsize>);

impl Answering {
    fn begin(count: &Arc<AtomicUsize>) -> Answering {
        count.fetch_add(1, Ordering::SeqCst);
        Answering(count.clone())
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// `reloads` counts the reloads handled, so `vrelay reload` can tell the
/// answer to its own signal from an earlier one's.
/// `held`: the pause is only in memory (a `shutdown` that could not write
/// rules.toml).
fn rules_state(r: &Rules, reloads: u64, error: Option<&str>, held: bool) -> Value {
    let mut v = json!({"paused": r.paused, "sha256": r.source_sha256, "reloads": reloads});
    if let (Some(e), Some(o)) = (error, v.as_object_mut()) {
        o.insert("reload_error".into(), json!(e));
    }
    if let (true, Some(o)) = (held, v.as_object_mut()) {
        o.insert("held".into(), json!(true));
    }
    v
}

impl<T: Tools, A: Asker> Shared<T, A> {
    /// Adds [`crate::privacy::blocked_hint`] to the last text item of a
    /// tool's result when macOS refused the call. Only text changes: never
    /// `is_error`, and never more than one hint. A report too old to trust
    /// (`status::PERMISSIONS_STALE_SECS`) counts as none. Long text
    /// ([`BLOCKED_TEXT_MAX_BYTES`]) is not a refusal message and is left
    /// alone, and so is a result the hint would push over the frame limit
    /// (the bridge fitted it without the hint).
    fn explain_blocked(&self, tool: &str, args: &Value, r: &mut CallResult) {
        let Some(items) = r.content.as_array_mut() else {
            return;
        };
        let text: String = items
            .iter()
            .filter_map(|i| i.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        if text.len() > BLOCKED_TEXT_MAX_BYTES {
            return;
        }
        let now = (self.clock)();
        let report = self
            .permissions
            .lock()
            .unwrap()
            .as_ref()
            .and_then(crate::privacy::Report::from_json)
            .filter(|r| now.saturating_sub(r.checked_at) <= crate::status::PERMISSIONS_STALE_SECS);
        let Some(hint) =
            crate::privacy::blocked_hint(tool, args, &text, report.as_ref(), &self.home)
        else {
            return;
        };
        let Some(at) = items
            .iter()
            .rposition(|i| i.get("text").is_some_and(Value::is_string))
        else {
            return;
        };
        let Some(Value::String(t)) = items[at].get_mut("text") else {
            return;
        };
        let before = t.len();
        t.push_str(&hint);
        if encode(&ToRelay::Result(r.clone())).is_err() {
            if let Some(Value::String(t)) = r.content[at].get_mut("text") {
                t.truncate(before);
            }
        }
    }

    fn log_line(
        &self,
        call_id: &str,
        tool: &str,
        args: Option<&Value>,
        decision: &str,
        extra: Value,
    ) {
        let mut line = json!({
            "t": (self.clock)(),
            "call_id": call_id,
            "tool": tool,
            "decision": decision,
        });
        if let Some(l) = line.as_object_mut() {
            if let Some(a) = args {
                l.insert("arguments".into(), loggable(tool, a));
            }
            if let Value::Object(e) = extra {
                l.extend(e);
            }
        }
        self.calls_log.line(line);
    }

    /// A call's one line: what it was and what happened.
    fn log_call(&self, call_id: &str, tool: &str, args: &Value, decision: &str, extra: Value) {
        self.log_line(call_id, tool, Some(args), decision, extra);
    }

    /// Rewrites `seen_calls.jsonl` with what is in memory. Blocking.
    fn compact_seen(&self) -> std::result::Result<(), String> {
        let _turn = self.seen_lock.lock().unwrap();
        let body = {
            let mut calls = self.calls.lock().unwrap();
            match calls.blind_until {
                // Inside the window the unreadable file may not have been
                // moved aside, and may hold ids: never overwrite it. Every id
                // it held is older than the window, so after it the file
                // can be rewritten as usual.
                Some(until) if (self.clock)() < until => return Ok(()),
                Some(_) => calls.blind_until = None,
                None => {}
            }
            calls.appended = 0;
            calls.seen_body()
        };
        write_private(&self.dir.join(SEEN_CALLS), body.as_bytes())
    }

    /// Appends one id to `seen_calls.jsonl` and syncs it (and, every so
    /// often, rewrites the file without expired ids). Off the link loop.
    /// An error (or a panic) means the id is not safely on disk.
    async fn record(self: &Arc<Self>, id: String, t: u64) -> std::result::Result<(), String> {
        #[cfg(test)]
        if let Some(g) = self.hooks.before_record.clone() {
            g.reached.notify_one();
            g.go.notified().await;
        }
        let me = self.clone();
        tokio::task::spawn_blocking(move || {
            let compact = {
                let _turn = me.seen_lock.lock().unwrap();
                #[cfg(test)]
                if me
                    .hooks
                    .fail_record
                    .as_ref()
                    .is_some_and(|f| f.load(Ordering::SeqCst))
                {
                    return Err("test hook: the disk is full".to_string());
                }
                let path = me.dir.join(SEEN_CALLS);
                let mut f = open_private_append(&path)?;
                f.write_all(format!("{}\n", json!({"id": id, "t": t})).as_bytes())
                    .and_then(|_| f.sync_data())
                    .map_err(|e| format!("write {}: {e}", path.display()))?;
                // Kept for rewrites only now that it is on disk, and still
                // under the turn a rewrite takes: no rewrite can come
                // between the append and this.
                let mut calls = me.calls.lock().unwrap();
                calls.seen.push((id, t));
                calls.appended += 1;
                calls.appended >= COMPACT_EVERY
            };
            if compact {
                if let Err(e) = me.compact_seen() {
                    (me.log)(&format!("could not tidy the record of started calls: {e}"));
                }
            }
            Ok(())
        })
        .await
        .map_err(|e| format!("the record task failed: {e}"))?
    }

    /// The id could not be recorded: the call is refused, never run.
    fn refuse_unrecorded(&self, call_id: &str, tool: &str, args: &Value, why: &str) {
        (self.log)(&format!("call {call_id}: not recorded, so not run: {why}"));
        let r = error_result(call_id, NOT_RECORDED);
        {
            let mut calls = self.calls.lock().unwrap();
            calls.seen.retain(|(id, _)| id != call_id);
            calls.finish(call_id, r.clone(), self.timing.results_cap_bytes, true);
        }
        self.log_call(
            call_id,
            tool,
            args,
            "refused",
            json!({"reason": "could not record the call"}),
        );
        self.deliver(r);
    }

    /// Sends a result the relay is waiting for, on the link that is up now.
    /// With none up it is not lost: it stays in `calls` unacknowledged and
    /// goes out after the next `welcome` ([`Shared::resend_unacked`]).
    /// `false` if it could not be sent now.
    fn deliver(&self, r: CallResult) -> bool {
        match self.current.lock().unwrap().as_ref() {
            Some((_, out)) => out.send(ToRelay::Result(r)).is_ok(),
            None => false,
        }
    }

    /// Tells the relay a call's approval dialog is open. Sent once, on the
    /// link that is up now; with none up the relay hears nothing, and the
    /// AI app's retry finds the call anyway.
    fn send_pending(&self, call_id: &str) {
        if let Some((_, out)) = self.current.lock().unwrap().as_ref() {
            let _ = out.send(ToRelay::Pending {
                call_id: call_id.to_string(),
            });
        }
    }

    /// A new link was welcomed: the results the relay never acknowledged
    /// (the link dropped before it could, or before they were sent) go
    /// again. The relay takes a result only for a call it still holds, so a
    /// repeat is harmless.
    fn resend_unacked(&self, out: &Out) {
        let results = self.calls.lock().unwrap().unacked((self.clock)());
        for r in results {
            let _ = out.send(ToRelay::Result(r));
        }
    }

    /// The relay has a result: stop keeping it for a resend.
    fn on_result_ack(&self, call_id: &str) {
        self.calls.lock().unwrap().acked(call_id);
    }

    /// Drops expired ids and results, and keeps `seen_calls.jsonl` tidy.
    async fn prune_now(self: &Arc<Self>) {
        self.expire_overdue();
        let shrank = {
            let mut calls = self.calls.lock().unwrap();
            calls.prune(Instant::now(), (self.clock)(), self.timing.dedupe_window)
        };
        if shrank {
            let me = self.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Err(e) = me.compact_seen() {
                    (me.log)(&format!("could not tidy the record of started calls: {e}"));
                }
            })
            .await;
        }
    }

    /// A `call` frame. Decides at once; the dialog and the tool run in tasks.
    /// A panel read: the relay wants one resource a tool's panel is made of.
    /// Answered at once with an error unless the address is a `ui://` one
    /// that a tool the relay was sent names (so it can never ask this Mac
    /// for anything else), and never while paused. It runs nothing and
    /// needs no approval: it only reads the page the tool's own server serves.
    /// Logged in `calls.log` as a call to `resources/read`, with the address
    /// and nothing else.
    fn on_read_resource(self: &Arc<Self>, read: ReadResource, out: &Out) {
        let ReadResource {
            call_id,
            uri,
            deadline_ms,
        } = read;
        let shown: String = uri.chars().take(MAX_URI_BYTES).collect();
        let refuse = |why: &str, reason: &str| {
            self.log_line(
                &call_id,
                READ_RESOURCE_TOOL,
                None,
                "refused",
                json!({"uri": shown, "reason": reason}),
            );
            let _ = out.send(resource_answer(&call_id, Err(why)));
        };
        if call_id.len() > CALL_ID_RESERVE {
            return refuse(ID_TOO_LONG, "call id over 256 bytes");
        }
        if self.draining.load(Ordering::SeqCst) {
            return refuse(RESTARTING, "vrelay is restarting");
        }
        if self.rules.lock().unwrap().paused {
            return refuse(PAUSED, "paused");
        }
        // The panels of the tools the relay was last sent: what it can have
        // seen, and nothing a rule hides.
        let named = uri.len() <= MAX_URI_BYTES
            && self
                .sent_tools
                .lock()
                .unwrap()
                .iter()
                .any(|t| t.panel_uri() == Some(uri.as_str()));
        if !named {
            return refuse(NOT_A_PANEL, "not a panel the relay was sent");
        }
        // Given back however the read ends, a panic included.
        let Some(slot) = ReadSlot::take(&self.reads) else {
            return refuse(READS_BUSY, "too many reads in flight");
        };
        let budget = Duration::from_millis(deadline_ms).min(self.timing.max_call);
        let deadline = Instant::now() + budget;
        let me = self.clone();
        let out = out.clone();
        let shown = shown.clone();
        tokio::spawn(async move {
            let _slot = slot;
            let read = tokio::time::timeout_at(
                tokio::time::Instant::from_std(deadline),
                me.tools.read_resource(&uri, deadline),
            )
            .await;
            let (frame, how) = match read {
                Err(_) => (resource_answer(&call_id, Err(TIMED_OUT_READ)), "timed_out"),
                Ok(Err(why)) => {
                    // The server's own words, cut: they are shown to the person.
                    let why: String = why.chars().take(300).collect();
                    (resource_answer(&call_id, Err(&why)), "error")
                }
                Ok(Ok(contents)) => {
                    let frame = resource_answer(&call_id, Ok(contents));
                    // A panel is a page: cutting it would break it, so one
                    // that does not fit is refused whole.
                    if encode(&frame).is_ok() {
                        (frame, "ok")
                    } else {
                        (resource_answer(&call_id, Err(PANEL_TOO_BIG)), "too_big")
                    }
                }
            };
            me.log_line(
                &call_id,
                READ_RESOURCE_TOOL,
                None,
                how,
                json!({"uri": shown}),
            );
            let _ = out.send(frame);
        });
    }

    fn on_call(self: &Arc<Self>, call: Call, conn: u64, out: &Out) {
        let Call {
            call_id,
            tool,
            arguments,
            deadline_ms,
        } = call;
        let received = Instant::now();
        // Never more than the call budget, and never an overflow.
        let budget = Duration::from_millis(deadline_ms).min(self.timing.max_call);
        let deadline = Deadline::new(received, (self.clock)(), budget);
        let refuse = |id: &str, text: &str, reason: &str| {
            self.log_call(id, &tool, &arguments, "refused", json!({"reason": reason}));
            let _ = out.send(ToRelay::Result(error_result(id, text)));
        };
        if call_id.len() > CALL_ID_RESERVE {
            let shown: String = call_id.chars().take(64).collect();
            self.log_call(
                &shown,
                &tool,
                &arguments,
                "refused",
                json!({"reason": "call id over 256 bytes", "call_id_bytes": call_id.len()}),
            );
            let _ = out.send(ToRelay::Result(error_result(&call_id, ID_TOO_LONG)));
            return;
        }
        let _ = out.send(ToRelay::Ack {
            call_id: call_id.clone(),
        });
        let now_unix = (self.clock)();
        let cap = self.timing.results_cap_bytes;
        let mut calls = self.calls.lock().unwrap();
        calls.prune(received, now_unix, self.timing.dedupe_window);
        if let Some(e) = calls.live.get(&call_id) {
            // A repeat: the stored result again, or nothing while it runs.
            match &e.phase {
                Phase::Done { result, .. } => {
                    let _ = out.send(ToRelay::Result(result.clone()));
                }
                Phase::Evicted => {
                    let _ = out.send(ToRelay::Result(error_result(&call_id, EVICTED)));
                }
                _ => {}
            }
            return;
        }
        if calls.blind_until.is_some_and(|u| now_unix < u) {
            drop(calls);
            return refuse(
                &call_id,
                BLIND,
                "the record of started calls was unreadable",
            );
        }
        if calls.before_restart.contains_key(&call_id) {
            calls.live.insert(
                call_id.clone(),
                Entry {
                    at: received,
                    deadline,
                    conn,
                    unconfirmed: None,
                    phase: Phase::Running {
                        cancelled: false,
                        started: false,
                    },
                },
            );
            calls.finish(&call_id, error_result(&call_id, ALREADY_STARTED), cap, true);
            drop(calls);
            return refuse(
                &call_id,
                ALREADY_STARTED,
                "already started before vrelay restarted",
            );
        }
        // Stopping: what is running finishes, nothing new starts.
        if self.draining.load(Ordering::SeqCst) {
            drop(calls);
            return refuse(&call_id, RESTARTING, "vrelay is restarting");
        }
        let decision = self
            .rules
            .lock()
            .unwrap()
            .decide_at(&tool, &arguments, (self.clock)());
        let decision =
            self.check_review_codes(&call_id, &tool, &arguments, decision, deadline.unix);
        if !matches!(decision, Decision::Refuse(_)) {
            if calls.in_flight() >= self.timing.max_in_flight {
                drop(calls);
                // A prepare refused here issues no code: its place is free.
                self.prepared.release(&call_id);
                return refuse(&call_id, BUSY, "too many calls in flight");
            }
            if decision == Decision::AskFirst && calls.dialogs() >= self.timing.max_dialogs {
                drop(calls);
                return refuse(&call_id, DIALOG_OPEN, "another dialog is open");
            }
        }
        // Only a call that will run goes into the record (a refused one
        // never ran, so a later repeat must not be told it "already
        // started"), and only once its own append has succeeded (`record`):
        // a rewrite of the file meanwhile writes only recorded ids.
        let (start_tx, start_rx) = tokio::sync::oneshot::channel();
        let phase = if matches!(decision, Decision::Refuse(_)) {
            Phase::Running {
                cancelled: false,
                started: false,
            }
        } else {
            Phase::AwaitingStart {
                ask_first: decision == Decision::AskFirst,
                tx: Some(start_tx),
                stop: None,
            }
        };
        calls.live.insert(
            call_id.clone(),
            Entry {
                at: received,
                deadline,
                conn,
                unconfirmed: None,
                phase,
            },
        );
        if let Decision::Refuse(why) = decision {
            let r = error_result(&call_id, &format!("Refused on the computer: {why}."));
            calls.finish(&call_id, r.clone(), cap, true);
            drop(calls);
            self.log_call(
                &call_id,
                &tool,
                &arguments,
                "refused",
                json!({"reason": why}),
            );
            let _ = out.send(ToRelay::Result(r));
            return;
        }
        drop(calls);
        let me = self.clone();
        tokio::spawn(async move {
            let expired = tokio::select! {
                _ = start_rx => false,
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline.at)) => true,
            };
            let dismiss = Arc::new(AtomicBool::new(false));
            let outcome = {
                let mut calls = me.calls.lock().unwrap();
                let paused = me.rules.lock().unwrap().paused;
                let Some(entry) = calls.live.get_mut(&call_id) else {
                    return;
                };
                let stop = match &entry.phase {
                    Phase::AwaitingStart { stop, .. } => *stop,
                    _ => return,
                };
                let stop = stop
                    .or_else(|| (expired || deadline.passed((me.clock)())).then_some(Stop::Expired))
                    .or_else(|| paused.then_some(Stop::Paused));
                match stop {
                    None => {
                        entry.phase = match &decision {
                            Decision::AskFirst => Phase::Prompting {
                                dismiss: dismiss.clone(),
                                stop: None,
                            },
                            _ => Phase::Running {
                                cancelled: false,
                                started: false,
                            },
                        };
                        Ok(())
                    }
                    Some(Stop::Paused) => {
                        let r = error_result(&call_id, PAUSED);
                        calls.finish(&call_id, r.clone(), cap, true);
                        Err(("paused before running", Some(r)))
                    }
                    Some(Stop::Expired) => {
                        let r = error_result(&call_id, TIMED_OUT);
                        calls.finish(&call_id, r, cap, false);
                        Err(("timed out", None))
                    }
                    Some(Stop::Cancelled | Stop::LinkDropped | Stop::Shutdown) => {
                        let r = error_result(&call_id, CANCELLED_EARLY);
                        calls.finish(&call_id, r, cap, false);
                        Err(("cancelled before running", None))
                    }
                }
            };
            if let Err((log_decision, maybe_result)) = outcome {
                me.release_unrun_prepare(&call_id, &tool);
                me.log_call(&call_id, &tool, &arguments, log_decision, json!({}));
                if let Some(r) = maybe_result {
                    me.deliver(r);
                }
                return;
            }
            // On disk before anything can run.
            if let Err(e) = me.record(call_id.clone(), now_unix).await {
                me.release_unrun_prepare(&call_id, &tool);
                me.refuse_unrecorded(&call_id, &tool, &arguments, &e);
                return;
            }
            // Which rule let it run, for the call log.
            let approval = decision.approval();
            match decision {
                Decision::AskFirst => {
                    #[cfg(test)]
                    if let Some(g) = me.hooks.before_ask.clone() {
                        g.reached.notify_one();
                        g.go.notified().await;
                    }
                    me.ask_then_run(call_id, tool, arguments, deadline, dismiss)
                        .await
                }
                _ => {
                    #[cfg(test)]
                    if let Some(g) = me.hooks.before_run.clone() {
                        g.reached.notify_one();
                        g.go.notified().await;
                    }
                    me.run_tool(call_id, tool, arguments, deadline, approval)
                        .await
                }
            }
        });
    }

    /// Marks a call waiting at its dialog as stopped (if it still is) and
    /// closes the dialog.
    fn stop_one(&self, call_id: &str, why: Stop) {
        let mut calls = self.calls.lock().unwrap();
        if let Some(Entry {
            phase: Phase::Prompting { dismiss, stop },
            ..
        }) = calls.live.get_mut(call_id)
        {
            if stop.is_none() {
                *stop = Some(why);
                dismiss.store(true, Ordering::SeqCst);
            }
        }
    }

    /// The rules' decision, tightened for a reviewed command's codes. A
    /// `prepare_reviewed_call` must reserve a place among
    /// [`MAX_LIVE_CODES`], so desktop-commander never drops a code a person
    /// is about to spend. A run that would show the Allow dialog is refused
    /// when its code was not issued here (or has expired, or was tried), or
    /// when the dialog would cut its command: the dialog must show the
    /// command it runs, whole, not only the code. (`ask_then_run` checks
    /// again just before the dialog opens.)
    ///
    /// [`MAX_LIVE_CODES`]: crate::panel_tools::MAX_LIVE_CODES
    fn check_review_codes(
        &self,
        call_id: &str,
        tool: &str,
        args: &Value,
        decision: Decision,
        deadline_unix: u64,
    ) -> Decision {
        if matches!(decision, Decision::Refuse(_)) {
            return decision;
        }
        let now = (self.clock)();
        if tool == crate::panel_tools::PREPARE
            && !self.prepared.reserve(call_id, now, deadline_unix)
        {
            return Decision::Refuse(crate::panel_tools::TOO_MANY_REVIEWS);
        }
        if decision == Decision::AskFirst {
            if let Some(code) = crate::panel_tools::run_code(tool, args) {
                if let Some(why) = self.prepared.refusal(code, now) {
                    return Decision::Refuse(why);
                }
            }
        }
        decision
    }

    /// A `prepare_reviewed_call` that ends without running (cancelled,
    /// paused, timed out, not logged) issued no code: its place under the cap
    /// is free at once.
    fn release_unrun_prepare(&self, call_id: &str, tool: &str) {
        if tool == crate::panel_tools::PREPARE {
            self.prepared.release(call_id);
        }
    }

    async fn ask_then_run(
        self: Arc<Self>,
        call_id: String,
        tool: String,
        args: Value,
        deadline: Deadline,
        dismiss: Arc<AtomicBool>,
    ) {
        // Stopped before its dialog opened (a cancel, a drop): never show it.
        let stopped_early = {
            let calls = self.calls.lock().unwrap();
            match calls.live.get(&call_id).map(|e| &e.phase) {
                Some(Phase::Prompting { stop, .. }) => stop.is_some(),
                _ => return,
            }
        };
        // What an "Allow for session" here would cover, if offered.
        let (session_key, minutes) = {
            let rules = self.rules.lock().unwrap();
            (rules.session_key(&tool, &args), rules.session_allow_minutes)
        };
        // The run of a reviewed command shows what it runs, whole, or no
        // dialog opens: the code may have been spent or have lapsed since
        // `check_review_codes` looked.
        let mut runs_once = None;
        let mut no_dialog = None;
        if let Some(code) = crate::panel_tools::run_code(&tool, &args) {
            match self.prepared.describe(code, (self.clock)()) {
                Some(shown) if shown.whole => runs_once = Some(shown.text),
                Some(_) => no_dialog = Some(crate::panel_tools::COMMAND_CUT_REFUSAL),
                None => no_dialog = Some(crate::panel_tools::UNKNOWN_CODE_REFUSAL),
            }
        }
        let waited = if stopped_early || no_dialog.is_some() {
            Waited::Dismissed
        } else {
            let mut summary = summarize(&tool, &args);
            if let Some(shown) = &runs_once {
                summary.push_str(&format!("\n\nRuns once: {shown}"));
            }
            // What a read of the last reviewed run gives the AI: that run's
            // result. Shown as the run's own dialog showed the command.
            if tool == crate::panel_tools::REVIEWED_OUTPUT {
                match self.last_run.command((self.clock)()) {
                    Some(c) => summary.push_str(&format!("\n\nReads what this returned: {c}")),
                    None => summary.push_str("\n\nNo reviewed run is kept: nothing to read."),
                }
            }
            if let Some(key) = &session_key {
                summary.push_str(&format!(
                    "\n\n{}: {} run without asking for {minutes} min.",
                    crate::prompt::SESSION_BUTTON,
                    crate::rules::session_label(key)
                ));
            }
            let offer = session_key.is_some();
            // The dialog is about to open: the relay can now tell the AI
            // app the call is waiting for approval, instead of letting the
            // app's own timeout cancel it.
            self.send_pending(&call_id);
            let timeout = self
                .timing
                .max_prompt
                .min(deadline.at.saturating_duration_since(Instant::now()));
            let asker = self.asker.clone();
            let t = tool.clone();
            let a = args.clone();
            let mut dialog = tokio::task::spawn_blocking(move || {
                asker.ask_call(&t, &a, &summary, offer, timeout, &dismiss)
            });
            // The dialog never outlives the call's deadline: by then the
            // relay has given up on it.
            tokio::select! {
                w = &mut dialog => w.unwrap_or(Waited::Deny),
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline.at)) => {
                    self.stop_one(&call_id, Stop::Expired);
                    dialog.await.unwrap_or(Waited::Deny)
                }
            }
        };
        // "Allow for session" is an Allow for this call; what it remembers
        // is recorded once the call is cleared to run.
        let remember = waited == Waited::AllowForSession && session_key.is_some();
        let waited = match waited {
            Waited::AllowForSession => Waited::Allow,
            w => w,
        };
        // The answer is checked, and the call moved on, under the lock that a
        // cancel, a drop or the deadline takes: a late Allow finds it stopped.
        let refusal = loop {
            // `None`: an Allow that must wait to be confirmed (below).
            let decided = {
                let mut calls = self.calls.lock().unwrap();
                let Some(entry) = calls.live.get_mut(&call_id) else {
                    return;
                };
                let stop = match &entry.phase {
                    Phase::Prompting { stop, .. } => *stop,
                    _ => return,
                };
                // An Allow with no link, or on a call the new link has not
                // confirmed yet, waits for the relay's `Start` (a moment,
                // normally) or for the grace to end, which stops the call:
                // after a relay restart the AI was already told the call
                // failed, and nothing may run for it. Never with no link:
                // there is nobody to report to, and no way to know.
                let no_link = self.current.lock().unwrap().is_none();
                if stop.is_none()
                    && waited == Waited::Allow
                    && (no_link || entry.unconfirmed.is_some())
                {
                    None
                } else {
                    let in_time = !deadline.passed((self.clock)());
                    let refusal = match no_dialog {
                        Some(text) if stop.is_none() => Some(("refused at prompt", text, in_time)),
                        _ => prompt_refusal(stop, waited, in_time),
                    };
                    match refusal {
                        None => {
                            entry.phase = Phase::Running {
                                cancelled: false,
                                started: false,
                            }
                        }
                        Some((_, text, send)) => calls.finish(
                            &call_id,
                            error_result(&call_id, text),
                            self.timing.results_cap_bytes,
                            send,
                        ),
                    }
                    Some(refusal)
                }
            };
            match decided {
                Some(refusal) => break refusal,
                None => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        };
        match refusal {
            None => {
                let approval = if remember {
                    self.rules
                        .lock()
                        .unwrap()
                        .allow_for_session(&tool, &args, (self.clock)());
                    "allowed_and_remembered"
                } else {
                    "allowed"
                };
                self.run_tool(call_id, tool, args, deadline, approval).await
            }
            Some((decision, text, send)) => {
                // A reviewed run refused before its dialog says why, as every
                // other refusal does.
                let detail = if no_dialog.is_some() {
                    json!({ "reason": text })
                } else {
                    json!({})
                };
                self.log_call(&call_id, &tool, &args, decision, detail);
                // After a cancel, a drop or the deadline the relay has
                // already failed the call: nothing to send.
                if send {
                    self.deliver(error_result(&call_id, text));
                }
            }
        }
    }

    /// Whether the call may still start: not cancelled, not past its
    /// deadline (the relay has given up on it), and the rules not paused
    /// since it was cleared. If not, it is finished here and logged; only a
    /// pause sends its answer (the relay still waits on that call). Checked
    /// under the lock a cancel takes, and the rules are read under it too,
    /// so a pause applied after this says yes finds the call `started`.
    /// `last`: the check just before the tool is sent the call.
    ///
    /// A call whose link dropped before it started waits
    /// ([`MayStart::Wait`]) until a new link confirms it. The link is read
    /// under the calls lock, as an Allow reads it: a welcome marks the
    /// carried-over calls before the link counts as up.
    fn may_start(
        &self,
        call_id: &str,
        tool: &str,
        args: &Value,
        deadline: Deadline,
        last: bool,
    ) -> MayStart {
        let mut calls = self.calls.lock().unwrap();
        let paused = self.rules.lock().unwrap().paused;
        let Some(e) = calls.live.get_mut(call_id) else {
            return MayStart::No;
        };
        let held = e.unconfirmed.is_some() || self.current.lock().unwrap().is_none();
        let stop = match &mut e.phase {
            Phase::Running {
                cancelled: true, ..
            } => ("cancelled before running", CANCELLED_EARLY, false),
            Phase::Running { .. } if paused => ("paused before running", PAUSED, true),
            Phase::Running { .. } if deadline.passed((self.clock)()) => {
                ("timed out", TIMED_OUT, false)
            }
            Phase::Running { started: false, .. } if held => return MayStart::Wait,
            Phase::Running { started, .. } => {
                *started |= last;
                return MayStart::Go;
            }
            _ => return MayStart::No,
        };
        let r = error_result(call_id, stop.1);
        calls.finish(call_id, r.clone(), self.timing.results_cap_bytes, stop.2);
        drop(calls);
        self.log_call(call_id, tool, args, stop.0, json!({}));
        if stop.2 {
            self.deliver(r);
        }
        MayStart::No
    }

    /// [`Shared::may_start`], waiting while it says [`MayStart::Wait`].
    /// `true` once the call may start.
    async fn until_may_start(
        &self,
        call_id: &str,
        tool: &str,
        args: &Value,
        deadline: Deadline,
    ) -> bool {
        loop {
            match self.may_start(call_id, tool, args, deadline, false) {
                MayStart::Go => return true,
                MayStart::No => return false,
                MayStart::Wait => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    }

    /// The rules just became paused: close every open dialog (those calls
    /// are refused) and log the calls already running, which keep running
    /// (P1 does not stop a command). A call cleared but not started is
    /// refused at its last check (`may_start`).
    fn on_paused(&self) {
        self.on_paused_except(None);
    }

    /// [`Shared::on_paused`], leaving the call `except` alone: the
    /// `shutdown` that is doing the pausing is not "already running when
    /// vrelay was paused".
    fn on_paused_except(&self, except: Option<&str>) {
        let mut running = Vec::new();
        {
            let mut calls = self.calls.lock().unwrap();
            for (id, e) in calls.live.iter_mut() {
                if Some(id.as_str()) == except {
                    continue;
                }
                match &mut e.phase {
                    Phase::Running {
                        cancelled: false,
                        started: true,
                    } => running.push(id.clone()),
                    phase => phase.stop(Stop::Paused),
                }
            }
        }
        for id in running {
            (self.log)(&format!(
                "call {id} was already running when vrelay was paused: it keeps running \
                 (the command is not stopped)"
            ));
            self.calls_log.line(json!({
                "t": (self.clock)(),
                "call_id": id,
                "decision": "running when paused",
                "note": "it keeps running; the command is not stopped",
            }));
        }
    }

    async fn run_tool(
        self: Arc<Self>,
        call_id: String,
        tool: String,
        args: Value,
        deadline: Deadline,
        approval: &'static str,
    ) {
        let cap = self.timing.results_cap_bytes;
        if !self.until_may_start(&call_id, &tool, &args, deadline).await {
            self.release_unrun_prepare(&call_id, &tool);
            return;
        }
        #[cfg(test)]
        if let Some(g) = self.hooks.cleared.clone() {
            g.reached.notify_one();
            g.go.notified().await;
        }
        // The command a reviewed run runs, as its dialog showed it, kept now:
        // its code's record goes a minute after it was issued, and the run
        // can take longer than what is left of that. A code not issued here
        // (or spent: a second press of Run) is not kept: it runs nothing
        // vrelay can name, and must not hide the result of the run that did.
        // The ticket is the run's place in start order.
        let reviewed = crate::panel_tools::run_code(&tool, &args)
            .and_then(|code| self.prepared.describe(code, (self.clock)()))
            .map(|shown| (self.last_run.begin(), shown.text));
        // On disk before it starts, so a command cut off by a crash, a
        // SIGKILL or a power cut still has a line.
        let line = json!({
            "t": (self.clock)(),
            "call_id": call_id,
            "tool": tool,
            "decision": "running",
            "arguments": loggable(&tool, &args),
            "approval": approval,
        });
        let log = self.calls_log.clone();
        let wait = self.timing.log_wait;
        let written = tokio::task::spawn_blocking(move || log.line_synced(line, wait))
            .await
            .unwrap_or_else(|e| Err(format!("the log task failed: {e}")));
        if let Err(e) = written {
            self.release_unrun_prepare(&call_id, &tool);
            (self.log)(&format!("call {call_id}: not logged, so not run: {e}"));
            let r = error_result(&call_id, NOT_LOGGED);
            self.calls
                .lock()
                .unwrap()
                .finish(&call_id, r.clone(), cap, true);
            // The `running` line may still be written once the disk recovers
            // (it waits in the writer's queue): this line, behind it, says the
            // call did not run after all.
            self.log_call(
                &call_id,
                &tool,
                &args,
                "refused",
                json!({"reason": "could not write the calls log"}),
            );
            self.deliver(r);
            return;
        }
        // A cancel, a drop or the deadline may have come while the line was
        // synced, or may yet come while desktop-commander restarts: the
        // bridge asks again just before it sends the call. Not sent because
        // the link dropped, it waits to be confirmed and is tried again.
        let started = Instant::now();
        // Held by a `shutdown` call from its pause until its answer is with
        // the link; dropped whichever way this task ends.
        let mut answering: Option<Answering> = None;
        let output = loop {
            let me = self.clone();
            let (id, t, a) = (call_id.clone(), tool.clone(), args.clone());
            let wanted: StillWanted =
                Arc::new(move || me.may_start(&id, &t, &a, deadline, true) == MayStart::Go);
            // `shutdown` is vrelay's own switch: the link does it, so the
            // rules in use change in the same step.
            let called = if tool == crate::shutdown::TOOL {
                self.shutdown(&call_id, wanted, &mut answering).await
            } else if tool == crate::panel_tools::REVIEWED_OUTPUT {
                // The link sees every reviewed run's result, so it answers.
                wanted().then(|| self.last_run.answer((self.clock)()))
            } else {
                self.tools
                    .call(&tool, args.clone(), deadline.at, wanted)
                    .await
            };
            if let Some(output) = called {
                break output;
            }
            if !self.until_may_start(&call_id, &tool, &args, deadline).await {
                self.release_unrun_prepare(&call_id, &tool);
                return;
            }
        };
        // A reviewed run's result, kept for `reviewed_run_output`: some AI
        // apps never pass the panel's hand-off of it to the model.
        if let Some((ticket, command)) = &reviewed {
            self.last_run
                .record(*ticket, command, &output, (self.clock)());
        }
        let mut r = CallResult {
            call_id: call_id.clone(),
            content: output.content,
            is_error: output.is_error,
            truncated: output.truncated,
            structured_content: output.structured_content,
            meta: output.meta,
        };
        self.explain_blocked(&tool, &args, &mut r);
        // A review that opened tells the AI where its result will be, when
        // the relay was offered `reviewed_run_output` (not hidden).
        if tool == crate::panel_tools::REVIEW
            && !r.is_error
            && self
                .sent_tools
                .lock()
                .unwrap()
                .iter()
                .any(|t| t.name == crate::panel_tools::REVIEWED_OUTPUT)
        {
            crate::panel_tools::add_review_hint(&mut r.content);
        }
        // A reviewed command's code: remembered when issued, so the run's
        // dialog can show the command; gone once tried, as in
        // desktop-commander.
        if tool == crate::panel_tools::PREPARE {
            if r.is_error {
                self.prepared.release(&call_id);
            } else {
                self.prepared
                    .record(&call_id, &args, r.meta.as_ref(), (self.clock)());
            }
        }
        if let Some(code) = crate::panel_tools::run_code(&tool, &args) {
            self.prepared.forget(code);
        }
        let was_shutdown = tool == crate::shutdown::TOOL;
        let cancelled = {
            let mut calls = self.calls.lock().unwrap();
            let c = matches!(
                calls.live.get(&call_id).map(|e| &e.phase),
                Some(Phase::Running {
                    cancelled: true,
                    ..
                })
            );
            // A cancelled call's result is not wanted: only kept for repeats.
            calls.finish(&call_id, r.clone(), cap, !c);
            c
        };
        self.log_line(
            &call_id,
            &tool,
            None,
            "ran",
            json!({
                "is_error": r.is_error,
                "truncated": r.truncated,
                "ms": started.elapsed().as_millis() as u64,
                "result_dropped": cancelled,
            }),
        );
        if !cancelled && !self.deliver(r) {
            (self.log)(&format!(
                "call {call_id}: no link to send its result on; it is kept for the next one"
            ));
        }
        // Even if the answer was not wanted any more: access is off.
        if was_shutdown {
            (self.log)(&format!(
                "call {call_id}: shutdown, so remote access is off"
            ));
            self.finish_shutdown(answering).await;
        }
    }

    /// `shutdown`: remote access off, in one step. The rules in use are
    /// paused first, in memory, so every call after this one is refused at
    /// once (nothing waits on a tool list or on the disk), the open dialogs
    /// are closed and `status.json` says paused, all as part of the pause;
    /// then the file is written, so the pause survives a restart. All of it
    /// is done holding [`Shared::rules_turn`], so a reload that read the file
    /// before it cannot put the old rules back. A file that cannot be written
    /// does not undo the pause: the answer says so, and a reload keeps it
    /// ([`Shared::hold_pause`]). The relay hears of it after the answer
    /// ([`Shared::finish_shutdown`]). `None`: no longer wanted.
    async fn shutdown(
        self: &Arc<Self>,
        call_id: &str,
        wanted: StillWanted,
        answering: &mut Option<Answering>,
    ) -> Option<BridgeOutput> {
        if !wanted() {
            return None;
        }
        #[cfg(test)]
        if let Some(g) = self.hooks.before_shutdown_turn.clone() {
            g.reached.notify_one();
            g.go.notified().await;
        }
        let turn = self.rules_turn.lock().await;
        // A `vrelay resume` request from before this shutdown (one that was
        // never answered) must not undo it: only one made after counts. That
        // is decided by this stamp, not by the file being gone (deleting is
        // tidying, and fails on a read-only folder).
        self.resume_not_before
            .fetch_max(crate::status::now_millis(), Ordering::SeqCst);
        if let Err(e) = crate::status::clear_resume_request(&self.dir) {
            (self.log)(&format!("shutdown: {e}"));
        }
        *answering = Some(Answering::begin(&self.answering));
        self.rules.lock().unwrap().paused = true;
        #[cfg(test)]
        if self
            .hooks
            .panic_in_shutdown
            .as_ref()
            .is_some_and(|p| p.swap(false, Ordering::SeqCst))
        {
            panic!("test: a shutdown call dies after it has paused");
        }
        self.on_paused_except(Some(call_id));
        self.publish_rules_state();
        #[cfg(test)]
        if let Some(g) = self.hooks.before_shutdown_write.clone() {
            g.reached.notify_one();
            g.go.notified().await;
        }
        let dir = self.dir.clone();
        #[cfg(test)]
        let fail = self
            .hooks
            .fail_rules_write
            .as_ref()
            .is_some_and(|f| f.load(Ordering::SeqCst));
        #[cfg(not(test))]
        let fail = false;
        let saved = tokio::task::spawn_blocking(move || {
            if fail {
                return Err("test: the disk is full".to_string());
            }
            crate::rules::set_paused(&dir, true)
        })
        .await
        .unwrap_or_else(|e| Err(format!("the task failed: {e}")));
        if let Err(e) = &saved {
            (self.log)(&format!(
                "shutdown: rules.toml not updated, so remote access stays off only until vrelay restarts: {e}"
            ));
            self.hold_pause.store(true, Ordering::SeqCst);
            self.publish_rules_state();
        }
        drop(turn);
        #[cfg(test)]
        if let Some(g) = self.hooks.after_shutdown.clone() {
            g.reached.notify_one();
            g.go.notified().await;
        }
        Some(crate::shutdown::answer(saved))
    }

    /// `status.json`'s rules, from the rules in use now, written at once.
    fn publish_rules_state(&self) {
        {
            let rules = self.rules.lock().unwrap();
            let n = self.reloads.load(Ordering::SeqCst);
            *self.rules_state.lock().unwrap() =
                rules_state(&rules, n, None, self.hold_pause.load(Ordering::SeqCst));
        }
        self.rewrite_status.notify_one();
    }

    /// After a `shutdown`'s answer is with the link: tell the relay it has
    /// no tools (the reload does, once no answer is outstanding). If that
    /// reload cannot run (rules.toml does not load just now), the same is
    /// done from the rules already in use.
    async fn finish_shutdown(&self, answering: Option<Answering>) {
        drop(answering);
        self.reload().await;
        #[cfg(test)]
        if let Some(g) = self.hooks.finish_gap.clone() {
            g.reached.notify_one();
            g.go.notified().await;
        }
        // Checked and sent holding the turn: a `vrelay resume` that lands
        // now either has been applied (not paused: nothing to say) or comes
        // after this and announces its own tools.
        let _turn = self.rules_turn.lock().await;
        if self.answering.load(Ordering::SeqCst) == 0 && self.rules.lock().unwrap().paused {
            self.rules_gen.fetch_add(1, Ordering::SeqCst);
            if let Some((_, out)) = self.current.lock().unwrap().as_ref() {
                let mut sent = self.sent_tools.lock().unwrap();
                if !sent.is_empty() {
                    sent.clear();
                    let _ = out.send(ToRelay::ToolsChanged { tools: Vec::new() });
                }
            }
        }
    }

    /// `start`: the relay is still waiting for the call. From any link, not
    /// only the one the call came on: it may have been held across a drop.
    ///
    /// The relay sends it again after every reconnect for each call it still
    /// holds, so one for a call already started, at its dialog or running is
    /// not an error: it confirms the call (see
    /// [`Shared::await_confirmation`]) and changes nothing else. A call past
    /// its deadline by the wall clock is not started whatever arrives.
    fn on_start(&self, call_id: &str) {
        let now_unix = (self.clock)();
        let mut calls = self.calls.lock().unwrap();
        let Some(e) = calls.live.get_mut(call_id) else {
            return;
        };
        e.unconfirmed = None;
        if e.deadline.slept_through(now_unix) {
            e.phase.stop(Stop::Expired);
        } else if let Phase::AwaitingStart { tx, stop: None, .. } = &mut e.phase {
            if let Some(tx) = tx.take() {
                let _ = tx.send(());
            }
        }
    }

    fn on_cancel(&self, call_id: &str) {
        let mut calls = self.calls.lock().unwrap();
        let Some(e) = calls.live.get_mut(call_id) else {
            return;
        };
        match &mut e.phase {
            Phase::Running { cancelled, .. } => {
                *cancelled = true;
                (self.log)(&format!(
                    "call {call_id} was cancelled: it will not start, or if it already has, \
                     its result is dropped (the command itself is not stopped)"
                ));
            }
            phase => phase.stop(Stop::Cancelled),
        }
    }

    /// Closes every open dialog and marks those calls, and the ones still
    /// waiting for `start`, stopped, so a later Allow cannot run them.
    /// `Shutdown` also drops the result of a running call (it has nowhere to
    /// go); after a dropped link a running call keeps its result, and one
    /// cleared but held back by the drop ([`MayStart::Wait`]) never starts.
    fn stop_prompts(&self, why: Stop) {
        let mut calls = self.calls.lock().unwrap();
        for e in calls.live.values_mut() {
            match &mut e.phase {
                Phase::Running { cancelled, .. } if why == Stop::Shutdown => *cancelled = true,
                Phase::Running {
                    cancelled,
                    started: false,
                } if why == Stop::LinkDropped => *cancelled = true,
                phase => phase.stop(why),
            }
        }
    }

    /// The link dropped: dialogs, calls waiting for `start`, and calls
    /// cleared to run that had not started (they wait, [`MayStart::Wait`])
    /// stay for `reconnect_grace`. If no link has been welcomed by then they
    /// end (the relay has given up on them too). A new link must confirm
    /// each of them: see [`Shared::await_confirmation`].
    ///
    /// A cleared call is held, not dropped: the relay holds it across the
    /// drop and waits for its result until the deadline, so dropping it left
    /// the AI app waiting for nothing, and the person's Allow lost, when the
    /// drop was read a moment after the Allow.
    fn link_lost(self: &Arc<Self>) {
        let epoch = self.link_epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(me.timing.reconnect_grace).await;
            // A newer welcome or drop since: this one's wait is over, and a
            // later drop has a timer of its own.
            if me.link_epoch.load(Ordering::SeqCst) == epoch {
                me.stop_prompts(Stop::LinkDropped);
            }
        });
    }

    /// A link was welcomed again. The calls it carries over from an earlier
    /// link are not known to the relay to be wanted any more: its `Cancel`
    /// may have been lost (it restarted, or its grace ended first). The relay
    /// sends `Start` again for every call it still holds, so each one gets
    /// `reconnect_grace` to be confirmed by it; any that is not is treated
    /// as cancelled, as if its `Cancel` had come (the dialog closes; a
    /// command already running keeps running, but its result is dropped).
    fn await_confirmation(self: &Arc<Self>, conn: u64, epoch: u64) {
        let marked = {
            let mut calls = self.calls.lock().unwrap();
            let mut n = 0;
            for e in calls.live.values_mut().filter(|e| e.conn != conn) {
                let open = matches!(
                    e.phase,
                    Phase::AwaitingStart { stop: None, .. }
                        | Phase::Prompting { stop: None, .. }
                        | Phase::Running {
                            cancelled: false,
                            ..
                        }
                );
                if open {
                    e.unconfirmed = Some(epoch);
                    n += 1;
                }
            }
            n
        };
        if marked == 0 {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(me.timing.reconnect_grace).await;
            // A newer welcome or drop since: its own timer decides.
            if me.link_epoch.load(Ordering::SeqCst) != epoch {
                return;
            }
            let ids: Vec<String> = me
                .calls
                .lock()
                .unwrap()
                .live
                .iter()
                .filter(|(_, e)| e.unconfirmed == Some(epoch))
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                me.on_cancel(&id);
                if let Some(e) = me.calls.lock().unwrap().live.get_mut(&id) {
                    e.unconfirmed = None;
                }
            }
        });
    }

    /// Closes every dialog, and ends every wait for `start`, whose call is
    /// past its deadline by the wall clock. Timers do not run while a Mac
    /// sleeps, so after a sleep this is what notices that the relay gave
    /// those calls up long ago.
    fn expire_overdue(&self) {
        let now_unix = (self.clock)();
        let mut calls = self.calls.lock().unwrap();
        for e in calls.live.values_mut() {
            if e.deadline.slept_through(now_unix) {
                e.phase.stop(Stop::Expired);
            }
        }
    }

    /// `SIGHUP`: re-read the rules. A file that does not load keeps the
    /// rules in use.
    async fn reload(&self) {
        // The slow part (it can wait on Courier or desktop-commander) comes
        // first and holds nothing: a `shutdown` meanwhile pauses at once.
        let tools = self.tools.list().await;
        // From here, reading the file and replacing the rules in use is one
        // step that no `shutdown` can come between.
        let _turn = self.rules_turn.lock().await;
        // `vrelay resume` asks for its own reload; no other reload does.
        let (resumed_at, tidy) = crate::status::take_resume_request(
            &self.dir,
            crate::status::now_millis(),
            self.resume_not_before.load(Ordering::SeqCst),
        );
        if let Some(e) = tidy {
            (self.log)(&format!("reload: {e}"));
        }
        if let Some(t) = resumed_at {
            self.resume_not_before.fetch_max(t, Ordering::SeqCst);
        }
        let resume = resumed_at.is_some();
        let current = self.rules.lock().unwrap().clone();
        let n = self.reloads.fetch_add(1, Ordering::SeqCst) + 1;
        #[cfg(test)]
        if let Some(r) = &self.hooks.reloads {
            r.store(n, Ordering::SeqCst);
        }
        let loaded = rules::reload(&self.dir, &current, &tools);
        #[cfg(test)]
        if let Some(g) = self.hooks.reload_mid.clone() {
            g.reached.notify_one();
            g.go.notified().await;
        }
        match loaded {
            Err(e) => {
                (self.log)(&format!("rules not reloaded, keeping the ones in use: {e}"));
                *self.rules_state.lock().unwrap() = rules_state(
                    &current,
                    n,
                    Some(&e),
                    self.hold_pause.load(Ordering::SeqCst),
                );
            }
            Ok(mut r) => {
                // A `shutdown` that could not write the file keeps access
                // off until the file itself says paused or the person
                // resumes.
                if self.hold_pause.load(Ordering::SeqCst) {
                    if r.rules.paused || resume {
                        self.hold_pause.store(false, Ordering::SeqCst);
                    } else {
                        r.rules.paused = true;
                        r.visible_changed = r.rules.visible(&tools) != current.visible(&tools);
                    }
                }
                let visible = r.rules.visible(&tools);
                // A `shutdown` is still answering: say nothing yet.
                let answering = self.answering.load(Ordering::SeqCst) > 0;
                // Only when it becomes paused: a reload while already
                // paused (a `shutdown` did it, and closed the dialogs) has
                // nothing new to close or log.
                let paused = r.rules.paused && !current.paused;
                *self.rules_state.lock().unwrap() =
                    rules_state(&r.rules, n, None, self.hold_pause.load(Ordering::SeqCst));
                if let Err(e) = self.awake.set(r.rules.keep_awake) {
                    (self.log)(&e);
                }
                *self.rules.lock().unwrap() = r.rules;
                if paused {
                    self.on_paused();
                }
                self.rules_gen.fetch_add(1, Ordering::SeqCst);
                (self.log)("rules reloaded");
                if let Some(pins) = self.rules.lock().unwrap().command_pins() {
                    (self.log)(&pins);
                }
                if let Some((_, out)) = self.current.lock().unwrap().as_ref().filter(|_| !answering)
                {
                    let mut sent = self.sent_tools.lock().unwrap();
                    if r.visible_changed || *sent != visible {
                        *sent = visible.clone();
                        let _ = out.send(ToRelay::ToolsChanged { tools: visible });
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ status

/// `status.json`, in the format `vrelay status` reads (status.rs). Written
/// by a task of its own ([`status_writer`]), so a slow disk never holds up
/// the link loop; the newest state always wins.
struct Status {
    tx: watch::Sender<Option<String>>,
    clock: Clock,
    state: &'static str,
    last_pong: Option<u64>,
    next_retry: Option<u64>,
    reason: Option<String>,
    /// Why the relay last refused the link (`reject`), until a link is
    /// welcomed again: `vrelay status` shows it, as it does a refused
    /// sign-in, instead of "connecting" for ever.
    refused: Option<String>,
    /// The rules in use (shared with the reloader).
    rules: Arc<Mutex<Value>>,
    /// Whether the Mac is being held awake right now.
    awake: Arc<Awake>,
    /// The reloader's nudge (`Shared::check_now`).
    check_now: Arc<tokio::sync::Notify>,
    /// The permission reader's nudge (`Shared::rewrite_status`).
    rewrite_status: Arc<tokio::sync::Notify>,
    /// How many calls are running right now: `vrelay update` waits for none.
    in_flight: Arc<dyn Fn() -> usize + Send + Sync>,
    /// The last macOS permission report (`privacy::Report::to_json`), once
    /// one has been read. `None` when this link reads none (no
    /// [`Link::permissions`]): the status then has no `permissions` key.
    permissions: Option<Arc<Mutex<Option<Value>>>>,
}

impl Status {
    fn set(&mut self, state: &'static str, next_retry: Option<u64>) {
        self.state = state;
        self.next_retry = next_retry;
        self.reason = None;
        self.write();
    }

    fn waiting(&mut self, reason: Option<String>) {
        self.state = "waiting_for_sign_in";
        self.next_retry = None;
        self.reason = reason;
        self.write();
    }

    fn write(&self) {
        let mut body = json!({
            "state": self.state,
            "updated_unix": (self.clock)(),
            "last_pong_unix": self.last_pong,
            "next_retry_unix": self.next_retry,
            // So `vrelay reload` (and pause, resume, logout) can signal it,
            // and check first that the pid is still this process.
            "pid": std::process::id(),
            "pid_start": own_start(),
            "rules": self.rules.lock().unwrap().clone(),
            "keep_awake": self.awake.is_on(),
            "in_flight": (self.in_flight)(),
            // This agent has the `SIGUSR1` handler (`Link::read_permissions`),
            // so `vrelay permissions` may send it; an older one would be
            // ended by it, and gets `SIGHUP` instead.
            "sigusr1_reads_permissions": true,
        });
        if let Some(o) = body.as_object_mut() {
            if let Some(r) = &self.reason {
                o.insert("reason".into(), json!(r));
            }
            if let Some(r) = &self.refused {
                o.insert("refused".into(), json!(r));
            }
            // `null` until the first read lands, so `vrelay status` can tell
            // "being checked" from an older vrelay that never writes it.
            if let Some(cell) = &self.permissions {
                let p = cell.lock().unwrap().clone().unwrap_or(Value::Null);
                o.insert("permissions".into(), p);
            }
        }
        let _ = self.tx.send(Some(body.to_string()));
    }
}

/// This process's start time (`proc::process_start`), looked up once.
fn own_start() -> Option<u64> {
    static START: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *START.get_or_init(|| crate::proc::process_start(std::process::id() as i32))
}

/// Reads the macOS permission state now, then whenever `again` is nudged (a
/// reload) or `every` has passed, and puts each report in `cell` for
/// `status.json`, which `rewrite` then writes out at once. Each read runs on
/// a blocking thread: the macOS calls never hold up the link loop. One that
/// panics is logged and leaves the last report in place (`vrelay status`
/// stops showing it once it is too old: `status::PERMISSIONS_STALE_SECS`).
async fn read_permissions_loop(
    check: PermissionCheck,
    every: Duration,
    again: Arc<tokio::sync::Notify>,
    cell: Arc<Mutex<Option<Value>>>,
    rewrite: Arc<tokio::sync::Notify>,
    log: Log,
) {
    let mut tick = tokio::time::interval(every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let read_again: ReadAgain = {
        let again = again.clone();
        Arc::new(move || again.notify_one())
    };
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = again.notified() => {}
        }
        let (check, read_again) = (check.clone(), read_again.clone());
        match tokio::task::spawn_blocking(move || check(&read_again)).await {
            Ok(report) => {
                *cell.lock().unwrap() = Some(report.to_json());
                rewrite.notify_one();
            }
            Err(e) => log(&format!("could not read the macOS permissions: {e}")),
        }
    }
}

async fn status_writer(dir: PathBuf, log: Log, mut rx: watch::Receiver<Option<String>>) {
    while rx.changed().await.is_ok() {
        let Some(body) = rx.borrow_and_update().clone() else {
            continue;
        };
        let (dir, log) = (dir.clone(), log.clone());
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(e) = write_private(&status_path(&dir), body.as_bytes()) {
                log(&format!("could not write the status file: {e}"));
            }
        })
        .await;
    }
}

// -------------------------------------------------------------------- link

type Ws = WebSocketStream<MaybeTlsStream<Counted<TcpStream>>>;
/// What the socket under the WebSocket has read: how many bytes, and when
/// the last ones came. So the link knows the relay is there while a large
/// frame is still on its way (the relay does the same: `SeenIo` in
/// relay/src/http.rs).
pub(crate) struct ReadMeter {
    bytes: AtomicU64,
    /// Milliseconds after `since` of the last read that returned bytes.
    last_ms: AtomicU64,
    since: Instant,
}

impl ReadMeter {
    fn new() -> ReadMeter {
        ReadMeter {
            bytes: AtomicU64::new(0),
            last_ms: AtomicU64::new(0),
            since: Instant::now(),
        }
    }

    fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// When bytes last arrived (`since` if none have).
    fn last(&self) -> Instant {
        self.since + Duration::from_millis(self.last_ms.load(Ordering::Relaxed))
    }
}

pub(crate) struct Counted<S> {
    inner: S,
    meter: Arc<ReadMeter>,
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for Counted<S> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
        let n = buf.filled().len() - before;
        if n > 0 {
            let m = &self.meter;
            m.bytes.fetch_add(n as u64, Ordering::Relaxed);
            m.last_ms
                .fetch_max(m.since.elapsed().as_millis() as u64, Ordering::Relaxed);
        }
        r
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for Counted<S> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}

/// When the relay was last heard from, for the in-call silence check. Time
/// the link loop spends sending is not counted: it cannot read meanwhile,
/// so whatever the relay sent then is still waiting to be read.
struct Silence {
    last: Instant,
}

impl Silence {
    fn heard(&mut self) {
        self.last = Instant::now();
    }

    /// Bytes read from the socket count from when they came, even part of a
    /// frame not yet whole.
    fn saw(&mut self, read: &ReadMeter) {
        self.last = self.last.max(read.last());
    }

    /// The loop just spent `spent` sending.
    fn sent(&mut self, spent: Duration) {
        self.last = (self.last + spent).min(Instant::now());
    }

    fn silent_for(&self) -> Duration {
        self.last.elapsed()
    }
}

/// Resolves once `stop` says so; never if its sender is gone.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    loop {
        if *stop.borrow_and_update() {
            return;
        }
        if stop.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

async fn send<S>(
    sink: &mut S,
    frame: &ToRelay,
    timeout: Duration,
) -> std::result::Result<(), String>
where
    S: futures_util::Sink<Message> + Unpin,
    S::Error: std::fmt::Display,
{
    let text = match (encode(frame), frame) {
        (Ok(t), _) => t,
        (Err(_), ToRelay::Result(r)) => encode(&ToRelay::Result(error_result(&r.call_id, TOO_BIG)))
            .map_err(|e| e.to_string())?,
        (Err(e), _) => return Err(e.to_string()),
    };
    let budget = send_budget(timeout, text.len());
    match tokio::time::timeout(budget, sink.send(Message::Text(text))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(format!("send failed: {e}")),
        Err(_) => Err("send timed out".into()),
    }
}

/// Sends what is queued for the relay, all of it or until `bound` is up,
/// whichever is first: a socket that has stopped taking data must not use up
/// the stop budget (each frame alone may take `send_timeout`, far longer).
/// Whether the queue was emptied.
pub(crate) async fn flush_queued<S>(
    out_rx: &mut mpsc::UnboundedReceiver<ToRelay>,
    sink: &mut S,
    send_timeout: Duration,
    bound: Duration,
) -> bool
where
    S: futures_util::Sink<Message> + Unpin,
    S::Error: std::fmt::Display,
{
    let all = async {
        while let Ok(f) = out_rx.try_recv() {
            if send(sink, &f, send_timeout).await.is_err() {
                break;
            }
        }
    };
    tokio::time::timeout(bound, all).await.is_ok()
}

/// Our pings: three unanswered in a row and the link is dead. Any frame from
/// the relay counts as an answer.
#[derive(Default)]
struct Beat {
    n: u64,
    awaiting: bool,
    missed: u32,
}

impl Beat {
    fn heard(&mut self) {
        self.awaiting = false;
        self.missed = 0;
    }
}

impl<T: Tools, A: Asker, K: TokenSource> Link<T, A, K> {
    /// Runs until `shutdown` turns true. Never gives up on the relay.
    pub async fn run(self, mut reload: mpsc::Receiver<()>, mut shutdown: watch::Receiver<bool>) {
        let now_unix = (self.clock)();
        // A `vrelay resume` request left from before this start was meant for
        // an agent that is gone: it must not release a later pause. (The
        // stamp `resume_not_before` was set when this was built; deleting is
        // tidying.)
        if let Err(e) = crate::status::clear_resume_request(&self.dir) {
            (self.log)(&e);
        }
        let window = self.timing.dedupe_window;
        let path = self.dir.join(SEEN_CALLS);
        let mut calls = Calls::default();
        match read_seen(&path) {
            SeenFile::None => {}
            SeenFile::Read(seen) => {
                let seen: Vec<_> = seen
                    .into_iter()
                    .filter(|(_, t)| now_unix.saturating_sub(*t) <= window.as_secs())
                    .collect();
                calls.before_restart = seen.iter().cloned().collect();
                calls.seen = seen;
            }
            SeenFile::Unreadable(why) => {
                // Keeping the lines that parse could let an id in a damaged
                // line run twice; refusing every call for one window cannot.
                let aside = self.dir.join(format!("{SEEN_CALLS}{CORRUPT}{now_unix}"));
                let moved = std::fs::rename(&path, &aside);
                // The moved file is the durable mark of the window (below):
                // make the rename survive a power cut.
                sync_dir(&aside);
                (self.log)(&format!(
                    "{SEEN_CALLS} is unreadable ({why}); moved to {} ({}); refusing calls for {} s",
                    aside.display(),
                    match &moved {
                        Ok(()) => "done".to_string(),
                        Err(e) => format!("failed: {e}"),
                    },
                    window.as_secs()
                ));
                calls.blind_until = Some(now_unix + window.as_secs());
            }
        }
        // Records whose window is over mark nothing; they would pile up.
        let gone = remove_expired_records(&self.dir, now_unix, window);
        if gone > 0 {
            (self.log)(&format!(
                "deleted {gone} old unreadable record(s) of started calls"
            ));
        }
        // A window opened by an earlier vrelay still holds: the moved-aside
        // file's name says when it began.
        if let Some(until) = open_window(&self.dir, now_unix, window) {
            if calls.blind_until.is_none_or(|u| u < until) {
                (self.log)(&format!(
                    "a record of started calls was unreadable at an earlier start; \
                     refusing calls for {} s more",
                    until - now_unix
                ));
                calls.blind_until = Some(until);
            }
        }
        let calls_log = CallLog::start(
            self.log_dir.clone(),
            self.timing.log_max_bytes,
            self.log.clone(),
            #[cfg(test)]
            self.hooks.hold_log.clone(),
        );
        // The macOS permission state, read again on every reload too.
        let permissions = Arc::new(Mutex::new(None));
        let shared = Arc::new(Shared {
            prepared: Default::default(),
            last_run: Default::default(),
            tools: self.tools.clone(),
            asker: self.asker.clone(),
            rules: Mutex::new(self.rules.clone()),
            awake: self.awake.clone(),
            calls: Mutex::new(calls),
            dir: self.dir.clone(),
            timing: self.timing.clone(),
            clock: self.clock.clone(),
            log: self.log.clone(),
            calls_log: calls_log.clone(),
            seen_lock: Mutex::new(()),
            current: Mutex::new(None),
            sent_tools: Mutex::new(Vec::new()),
            link_epoch: AtomicU64::new(0),
            draining: AtomicBool::new(false),
            rules_gen: AtomicU64::new(0),
            rules_state: Arc::new(Mutex::new(rules_state(&self.rules, 0, None, false))),
            reloads: AtomicU64::new(0),
            answering: Arc::new(AtomicUsize::new(0)),
            rules_turn: tokio::sync::Mutex::new(()),
            hold_pause: AtomicBool::new(false),
            resume_not_before: AtomicU64::new(crate::status::now_millis()),
            check_now: Arc::new(tokio::sync::Notify::new()),
            rewrite_status: Arc::new(tokio::sync::Notify::new()),
            permissions: permissions.clone(),
            home: self.home.clone(),
            reads: Arc::new(AtomicUsize::new(0)),
            #[cfg(test)]
            hooks: self.hooks.clone(),
        });
        // Expired ids leave the file now (not if it was unreadable).
        if let Err(e) = shared.compact_seen() {
            (self.log)(&format!("could not tidy the record of started calls: {e}"));
        }
        let read_permissions = self.read_permissions.clone();
        let r = shared.clone();
        let again = read_permissions.clone();
        let reloader = tokio::spawn(async move {
            while reload.recv().await.is_some() {
                r.reload().await;
                r.check_now.notify_one();
                again.notify_one();
            }
        });
        let permission_reader = self.permissions.clone().map(|check| {
            tokio::spawn(read_permissions_loop(
                check,
                self.timing.permissions_every,
                read_permissions.clone(),
                permissions.clone(),
                shared.rewrite_status.clone(),
                self.log.clone(),
            ))
        });
        let p = shared.clone();
        let every = self.timing.prune_every;
        let pruner = tokio::spawn(async move {
            let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
            loop {
                tick.tick().await;
                p.prune_now().await;
            }
        });
        let (status_tx, status_rx) = watch::channel(None);
        let writer = tokio::spawn(status_writer(self.dir.clone(), self.log.clone(), status_rx));
        let mut status = Status {
            tx: status_tx,
            clock: self.clock.clone(),
            state: "connecting",
            last_pong: None,
            next_retry: None,
            reason: None,
            refused: None,
            rules: shared.rules_state.clone(),
            awake: shared.awake.clone(),
            check_now: shared.check_now.clone(),
            rewrite_status: shared.rewrite_status.clone(),
            in_flight: {
                let s = shared.clone();
                Arc::new(move || s.calls.lock().unwrap().in_flight())
            },
            permissions: self.permissions.is_some().then_some(permissions),
        };
        let mut attempt: u32 = 0;
        let mut conn: u64 = 0;
        let mut last_refusal: Option<String> = None;
        loop {
            if *shutdown.borrow() {
                break;
            }
            let tokens = self.tokens.clone();
            let fetch = tokio::task::spawn_blocking(move || tokens.token());
            let Some(token) = self.guarded(fetch, &status, &mut shutdown).await else {
                break;
            };
            let token = token.unwrap_or_else(|e| Err(TokenError::Unavailable(e.to_string())));
            let (token, device) = match (token, load_device(&self.dir)) {
                (Ok(Some(t)), Some(d)) => (t, d),
                (Ok(_), _) => {
                    status.waiting(None);
                    if self
                        .pause(self.timing.token_poll, &status, &mut shutdown)
                        .await
                    {
                        break;
                    }
                    continue;
                }
                // The sign-in is over: wait for `vrelay login` like with no
                // token at all, instead of asking the issuer again and again.
                (Err(TokenError::SignInAgain(why)), _) => {
                    if last_refusal.as_deref() != Some(why.as_str()) {
                        (self.log)(&format!("waiting for a new sign-in: {why}"));
                        last_refusal = Some(why.clone());
                    }
                    status.waiting(Some(why));
                    if self
                        .pause(self.timing.token_poll, &status, &mut shutdown)
                        .await
                    {
                        break;
                    }
                    continue;
                }
                (Err(TokenError::Unavailable(e)), _) => {
                    (self.log)(&format!("no usable token: {e}"));
                    if self.backoff(&mut attempt, &mut status, &mut shutdown).await {
                        break;
                    }
                    continue;
                }
            };
            status.last_pong = None;
            status.set("connecting", None);
            conn += 1;
            let Some(dialed) = self
                .guarded(self.connect(&token), &status, &mut shutdown)
                .await
            else {
                break;
            };
            let up = match dialed {
                Err(e) => {
                    (self.log)(&format!("could not reach the relay: {e}"));
                    None
                }
                Ok((ws, read)) => {
                    let gen = shared.rules_gen.load(Ordering::SeqCst);
                    let Some(hello) = self
                        .guarded(
                            self.hello(&shared, &device.device_id, &token),
                            &status,
                            &mut shutdown,
                        )
                        .await
                    else {
                        break;
                    };
                    let tokens = self.tokens.clone();
                    let dir = self.dir.clone();
                    let signed_in = move || tokens.signed_in() && device_path(&dir).exists();
                    let dialed = Dialed {
                        ws,
                        read,
                        conn,
                        hello,
                        rules_gen: gen,
                    };
                    let (up, shut) =
                        session(&shared, dialed, &signed_in, &mut status, &mut shutdown).await;
                    if shut {
                        break;
                    }
                    up
                }
            };
            if up.is_some_and(|d| d >= self.timing.reset_after) {
                attempt = 0;
            }
            if self.backoff(&mut attempt, &mut status, &mut shutdown).await {
                break;
            }
        }
        shared.stop_prompts(Stop::Shutdown);
        reloader.abort();
        pruner.abort();
        if let Some(t) = permission_reader {
            t.abort();
        }
        // So `vrelay status` says stopped at once, not after a minute: after
        // the last pending write.
        drop(status);
        let _ = writer.await;
        let _ = std::fs::remove_file(status_path(&self.dir));
        let l = calls_log.clone();
        let _ = tokio::task::spawn_blocking(move || l.flush(Duration::from_secs(2))).await;
    }

    /// Runs `fut`, keeping the status file fresh meanwhile. `None` if told
    /// to stop first (`fut` is dropped; a blocking task finishes on its own).
    async fn guarded<F: Future>(
        &self,
        fut: F,
        status: &Status,
        shutdown: &mut watch::Receiver<bool>,
    ) -> Option<F::Output> {
        tokio::pin!(fut);
        let every = self.timing.status_every;
        let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
        loop {
            tokio::select! {
                v = &mut fut => return Some(v),
                _ = tick.tick() => status.write(),
                // A reload: say so now, not at the next tick.
                _ = status.check_now.notified() => status.write(),
                // A permission read landed.
                _ = status.rewrite_status.notified() => status.write(),
                _ = stopped(shutdown) => return None,
            }
        }
    }

    /// Waits `d`, keeping the status file fresh. True if told to stop.
    async fn pause(
        &self,
        d: Duration,
        status: &Status,
        shutdown: &mut watch::Receiver<bool>,
    ) -> bool {
        self.guarded(tokio::time::sleep(d), status, shutdown)
            .await
            .is_none()
    }

    async fn backoff(
        &self,
        attempt: &mut u32,
        status: &mut Status,
        shutdown: &mut watch::Receiver<bool>,
    ) -> bool {
        let secs = {
            let mut rng = self.rng.lock().unwrap();
            backoff_secs(*attempt, &mut *rng)
        };
        *attempt = attempt.saturating_add(1);
        let wait = self.timing.backoff_unit * secs as u32;
        let ceil = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
        status.last_pong = None;
        status.set("connecting", Some((self.clock)() + ceil));
        (self.log)(&format!("reconnecting in {wait:?}"));
        self.pause(wait, status, shutdown).await
    }

    /// The WebSocket, and what has been read from under it.
    async fn connect(&self, token: &str) -> std::result::Result<(Ws, Arc<ReadMeter>), String> {
        let url = connect_url(&self.relay_url)?;
        let mut req = url
            .as_str()
            .into_client_request()
            .map_err(|e| format!("{url}: {e}"))?;
        let host = req
            .uri()
            .host()
            .ok_or_else(|| format!("{url}: no host"))?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let port = req
            .uri()
            .port_u16()
            .unwrap_or(if url.starts_with("wss://") { 443 } else { 80 });
        let bearer = HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| "the token is not a valid header value".to_string())?;
        req.headers_mut().insert("authorization", bearer);
        let connector = if url.starts_with("wss://") {
            Connector::Rustls(self.tls.clone().unwrap_or_else(client_config))
        } else {
            Connector::Plain
        };
        let config = WebSocketConfig {
            max_message_size: Some(MAX_FRAME_BYTES),
            max_frame_size: Some(MAX_FRAME_BYTES),
            ..Default::default()
        };
        let read = Arc::new(ReadMeter::new());
        let meter = read.clone();
        let dial = async move {
            let tcp = TcpStream::connect((host.as_str(), port))
                .await
                .map_err(|e| format!("connect to {host}:{port}: {e}"))?;
            let _ = tcp.set_nodelay(true);
            let tcp = Counted { inner: tcp, meter };
            tokio_tungstenite::client_async_tls_with_config(req, tcp, Some(config), Some(connector))
                .await
                .map_err(|e| match e {
                    tokio_tungstenite::tungstenite::Error::Http(resp) => {
                        format!("the relay refused the link (HTTP {})", resp.status())
                    }
                    e => e.to_string(),
                })
        };
        match tokio::time::timeout(self.timing.connect_timeout, dial).await {
            Err(_) => Err("timed out".into()),
            Ok(Err(e)) => Err(e),
            Ok(Ok((ws, _))) => Ok((ws, read)),
        }
    }

    /// The saved key, read off the async threads (it may be the Keychain).
    /// If there is none or it cannot be read, the key from start: the relay
    /// then refuses a stale signature and the link retries.
    async fn current_key(&self) -> Arc<Ed25519KeyPair> {
        let dir = self.dir.clone();
        match tokio::task::spawn_blocking(move || crate::keys::load_saved(&dir)).await {
            Ok(Ok(Some(key))) => Arc::new(key),
            Ok(Ok(None)) => self.key.clone(),
            Ok(Err(e)) => {
                (self.log)(&format!("could not read the device key: {e}"));
                self.key.clone()
            }
            Err(e) => {
                (self.log)(&format!("could not read the device key: {e}"));
                self.key.clone()
            }
        }
    }

    async fn hello(&self, shared: &Shared<T, A>, device_id: &str, token: &str) -> Hello {
        let all = self.tools.list().await;
        let tools = shared.rules.lock().unwrap().visible(&all);
        let platform = platform().await;
        let key = self.current_key().await;
        let ts = (self.clock)();
        Hello {
            device_id: device_id.to_string(),
            connector_version: env!("CARGO_PKG_VERSION").to_string(),
            protocol: PROTOCOL,
            ts,
            sig: sign_hello(&key, device_id, ts, token),
            tools,
            platform: Some(platform),
            features: vec![FEATURE_READ_RESOURCE.to_string()],
        }
    }
}

/// One connection, from `hello` to the drop. Returns how long it was up
/// after `welcome` (if it got that far) and whether vrelay is stopping.
/// What the `hello` says this computer runs ("macOS 27.3, arm64"): shown by
/// `list_devices`, never acted on. Read once; nothing is sent that names the
/// person or the machine.
async fn platform() -> String {
    static PLATFORM: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if let Some(p) = PLATFORM.get() {
        return p.clone();
    }
    // `sw_vers` is a process to wait for: off the async threads.
    let read = tokio::task::spawn_blocking(|| {
        PLATFORM
            .get_or_init(|| {
                let version = if cfg!(target_os = "macos") {
                    std::process::Command::new("/usr/bin/sw_vers")
                        .arg("-productVersion")
                        .stdin(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                        .and_then(|o| String::from_utf8(o.stdout).ok())
                } else {
                    None
                };
                platform_text(
                    std::env::consts::OS,
                    version.as_deref(),
                    std::env::consts::ARCH,
                )
            })
            .clone()
    })
    .await;
    read.unwrap_or_else(|_| platform_text(std::env::consts::OS, None, std::env::consts::ARCH))
}

/// [`platform`] from its parts: the system's name (`macos` becomes "macOS"),
/// its version if known, and the CPU (`aarch64` is said "arm64").
fn platform_text(os: &str, version: Option<&str>, arch: &str) -> String {
    let os = match os {
        "macos" => "macOS".to_string(),
        other => other.to_string(),
    };
    let arch = match arch {
        "aarch64" => "arm64",
        other => other,
    };
    let version = version.map(str::trim).filter(|v| {
        !v.is_empty() && v.len() <= 16 && v.chars().all(|c| c.is_ascii_digit() || c == '.')
    });
    match version {
        Some(v) => format!("{os} {v}, {arch}"),
        None => format!("{os}, {arch}"),
    }
}

/// A connection made, its `hello` ready to send.
struct Dialed {
    ws: Ws,
    read: Arc<ReadMeter>,
    /// Its number, for the calls that come on it.
    conn: u64,
    hello: Hello,
    /// The reload count when the hello's tool list was built.
    rules_gen: u64,
}

async fn session<T: Tools, A: Asker>(
    shared: &Arc<Shared<T, A>>,
    dialed: Dialed,
    signed_in: &(dyn Fn() -> bool + Send + Sync),
    status: &mut Status,
    shutdown: &mut watch::Receiver<bool>,
) -> (Option<Duration>, bool) {
    let Dialed {
        ws,
        read,
        conn,
        hello,
        rules_gen,
    } = dialed;
    let t = shared.timing.clone();
    let log = shared.log.clone();
    let clock = shared.clock.clone();
    let hello_tools = hello.tools.clone();
    let (mut sink, mut stream) = ws.split();
    if let Err(e) = send(&mut sink, &ToRelay::Hello(hello), t.send_timeout).await {
        log(&format!("link down: {e}"));
        return (None, false);
    }
    let (out, mut out_rx) = mpsc::unbounded_channel::<ToRelay>();
    let mut welcomed: Option<Instant> = None;
    let welcome_by = tokio::time::sleep(t.welcome_timeout);
    tokio::pin!(welcome_by);
    let start = tokio::time::Instant::now();
    let mut pings = tokio::time::interval_at(start + t.ping_every, t.ping_every);
    pings.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut refresh = tokio::time::interval_at(start + t.status_every, t.status_every);
    refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut in_call = tokio::time::interval_at(start + t.in_call_every, t.in_call_every);
    in_call.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let silent_limit = t.in_call_every * t.max_missed.max(1);
    let mut silence = Silence {
        last: Instant::now(),
    };
    // Bytes read when our last ping went out: any since answer it.
    let mut read_at_ping = read.bytes();
    let mut beat = Beat::default();
    let mut shut = false;
    // Set when told to stop with calls still running: how long they have.
    let mut drain_until: Option<tokio::time::Instant> = None;
    let mut drain_check = tokio::time::interval(Duration::from_millis(50));
    drain_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let why: String = loop {
        tokio::select! {
            _ = &mut welcome_by, if welcomed.is_none() => break "no welcome from the relay".into(),
            // Told to stop. New calls are refused from here on. Calls running
            // finish and their results go out over this link; and results
            // already made, or queued to go, are sent and acknowledged, even
            // with nothing running (the drain check below ends the wait the
            // moment there is nothing left, so an idle stop is immediate).
            _ = stopped(shutdown), if drain_until.is_none() => {
                shared.draining.store(true, Ordering::SeqCst);
                let (running, unacked) = {
                    let calls = shared.calls.lock().unwrap();
                    (calls.in_flight(), calls.unacked(clock()).len())
                };
                if running > 0 || unacked > 0 {
                    log(&format!(
                        "stopping: letting {running} call(s) finish and {unacked} result(s) \
                         be acknowledged first (up to {:?})",
                        t.drain_wait
                    ));
                }
                drain_until = Some(tokio::time::Instant::now() + t.drain_wait);
            }
            _ = drain_check.tick(), if drain_until.is_some() => {
                // Done when nothing runs and the relay has acknowledged every
                // result (a call that has just finished has its result
                // recorded a moment before it is sent).
                let (running, unacked) = {
                    let calls = shared.calls.lock().unwrap();
                    (calls.in_flight(), calls.unacked(clock()).len())
                };
                let over = tokio::time::Instant::now() >= drain_until.unwrap();
                if (running == 0 && unacked == 0) || over {
                    // Whatever is queued goes out before the link does, within
                    // its own bound: a stuck socket must not eat the budget.
                    if !flush_queued(&mut out_rx, &mut sink, t.send_timeout, t.flush_wait).await {
                        log(&format!("stopping: results still queued after {:?}; dropped", t.flush_wait));
                    }
                    shut = true;
                    break if running == 0 && unacked == 0 {
                        "vrelay is stopping".into()
                    } else {
                        format!(
                            "vrelay is stopping ({running} call(s) still running, {unacked} \
                             result(s) unacknowledged after {:?})",
                            t.drain_wait
                        )
                    };
                }
            }
            _ = pings.tick() => {
                let now_read = read.bytes();
                if now_read != read_at_ping {
                    beat.heard();
                }
                read_at_ping = now_read;
                if beat.awaiting {
                    beat.missed += 1;
                    if beat.missed >= t.max_missed {
                        break format!("{} pings unanswered", beat.missed);
                    }
                }
                beat.n = beat.n.wrapping_add(1);
                beat.awaiting = true;
                let at = Instant::now();
                if let Err(e) = send(&mut sink, &ToRelay::Ping { n: beat.n }, t.send_timeout).await {
                    break e;
                }
                silence.sent(at.elapsed());
            }
            // While a call is in flight the relay pings every 2 s and drops
            // the call after 3 missed: go down as quickly, so no dialog
            // outlives a link the relay has already given up on.
            _ = in_call.tick() => {
                silence.saw(&read);
                if silence.silent_for() >= silent_limit
                    && shared.calls.lock().unwrap().relay_waiting_on(conn, clock())
                {
                    break format!("nothing from the relay for {silent_limit:?} during a call");
                }
            }
            // `vrelay logout` removed the sign-in: the link goes down now,
            // not when the relay closes it at the token's expiry.
            _ = refresh.tick() => {
                if !signed_in() {
                    break "signed out on this Mac (vrelay logout)".into();
                }
                status.write();
            }
            _ = shared.check_now.notified() => {
                if !signed_in() {
                    break "signed out on this Mac (vrelay logout)".into();
                }
                status.write();
            }
            // A permission read landed: write it out, with no sign-in check.
            _ = shared.rewrite_status.notified() => status.write(),
            Some(f) = out_rx.recv() => {
                let at = Instant::now();
                if let Err(e) = send(&mut sink, &f, t.send_timeout).await {
                    break e;
                }
                // Whatever the relay sent meanwhile is still unread.
                silence.sent(at.elapsed());
            }
            msg = stream.next() => {
                let text = match msg {
                    None => break "the relay closed the link".into(),
                    Some(Err(e)) => break format!("read failed: {e}"),
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(c))) => {
                        break match c {
                            Some(c) => format!("the relay closed the link ({}: {})", u16::from(c.code), c.reason),
                            None => "the relay closed the link".into(),
                        };
                    }
                    Some(Ok(_)) => {
                        beat.heard();
                        silence.heard();
                        continue;
                    }
                };
                beat.heard();
                silence.heard();
                match decode_to_connector(&text) {
                    // Size only: a bad frame may hold arguments.
                    Err(_) => log(&format!("ignored a bad frame ({} bytes)", text.len())),
                    Ok(ToConnector::Welcome { .. }) => {
                        if welcomed.is_none() {
                            welcomed = Some(Instant::now());
                            status.last_pong = Some(clock());
                            status.refused = None;
                            status.set("connected", None);
                            let epoch = shared.link_epoch.fetch_add(1, Ordering::SeqCst) + 1;
                            shared.expire_overdue();
                            // Carried-over calls are marked before the link
                            // counts as up: an Allow waits for no link, or
                            // for the mark to clear, and must never see a
                            // link that is up with the calls unmarked.
                            shared.await_confirmation(conn, epoch);
                            *shared.sent_tools.lock().unwrap() = hello_tools.clone();
                            *shared.current.lock().unwrap() = Some((conn, out.clone()));
                            shared.resend_unacked(&out);
                            log("connected to the relay");
                            // Rules reloaded after the hello was built: send
                            // the tools they show now, if those differ.
                            if shared.rules_gen.load(Ordering::SeqCst) != rules_gen {
                                let s = shared.clone();
                                let out = out.clone();
                                let sent = hello_tools.clone();
                                tokio::spawn(async move {
                                    let all = s.tools.list().await;
                                    let tools = s.rules.lock().unwrap().visible(&all);
                                    if tools != sent {
                                        *s.sent_tools.lock().unwrap() = tools.clone();
                                        let _ = out.send(ToRelay::ToolsChanged { tools });
                                    }
                                });
                            }
                        }
                    }
                    Ok(ToConnector::Reject { reason }) => {
                        // Cut: it is shown to the person, and came from afar.
                        status.refused = Some(reason.chars().take(300).collect());
                        break format!("the relay refused the link: {reason}");
                    }
                    Ok(ToConnector::Ping { n }) => {
                        let at = Instant::now();
                        #[cfg(test)]
                        if let Some((below, g)) = shared.hooks.hold_pong.clone() {
                            if n < below {
                                g.reached.notify_one();
                                g.go.notified().await;
                            }
                        }
                        if let Err(e) = send(&mut sink, &ToRelay::Pong { n }, t.send_timeout).await {
                            break e;
                        }
                        silence.sent(at.elapsed());
                    }
                    Ok(ToConnector::Pong { .. }) => {
                        status.last_pong = Some(clock());
                        status.write();
                    }
                    Ok(ToConnector::Call(c)) => {
                        if welcomed.is_some() {
                            shared.on_call(c, conn, &out);
                        } else {
                            log("ignored a call that came before welcome");
                        }
                    }
                    Ok(ToConnector::ReadResource(r)) => {
                        if welcomed.is_some() {
                            shared.on_read_resource(r, &out);
                        } else {
                            log("ignored a panel read that came before welcome");
                        }
                    }
                    Ok(ToConnector::Cancel { call_id }) => shared.on_cancel(&call_id),
                    Ok(ToConnector::Start { call_id }) => shared.on_start(&call_id),
                    Ok(ToConnector::ResultAck { call_id }) => shared.on_result_ack(&call_id),
                }
            }
        }
    };
    let was_current = {
        let mut cur = shared.current.lock().unwrap();
        let was = cur.as_ref().is_some_and(|(c, _)| *c == conn);
        if was {
            *cur = None;
        }
        was
    };
    // Nothing to hold for a link that was never welcomed, or one that a
    // newer link had replaced; and nothing once vrelay is stopping (the run
    // loop closes everything then).
    if was_current && !shut {
        shared.link_lost();
    }
    log(&format!("link down: {why}"));
    let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
    (welcomed.map(|w| w.elapsed()), shut)
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
