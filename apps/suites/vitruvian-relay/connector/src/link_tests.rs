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

//! `vrelay run` against an in-process fake relay (a tokio-tungstenite server),
//! a fake desktop-commander and a fake dialog.

use super::*;
use crate::awake::Awake;
use crate::keys::{load_or_create, sha256_hex};
use crate::state::{now_unix, save_device, save_tokens, test_dir, DeviceInfo, Tokens};
use crate::status::{link_state, Link as LinkState};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use std::collections::HashSet;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicU64, AtomicUsize};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::Message;
use vitruvian_relay_protocol::{
    decode_to_relay, encode, hello_message, Call, ReadResource, ResourceResult, ToConnector,
    ToRelay, FEATURE_READ_RESOURCE,
};

/// The most any step may take before a test gives up. Only a failing test
/// waits this long; it is generous so many copies of the suite at once (a
/// loaded CI runner, or a busy Mac) do not fail on a slow step. At 15 s, 10
/// copies on a busy 16-core Mac timed out connecting, welcoming and writing
/// status in most runs.
const WAIT: Duration = Duration::from_secs(60);
/// A window a test never expects to see out: a stop that sat it out, or a
/// call that ran to its end, fails the test's [`WAIT`] long before.
const NEVER: Duration = Duration::from_secs(3600);
/// The home folder the link under test is given.
const HOME: &str = "/Users/me";

// ------------------------------------------------------------ the fake relay

struct FakeRelay {
    addr: SocketAddr,
    conns: UnboundedReceiver<FakeConn>,
}

/// One connector connection. Dropping it drops the socket (a link drop).
struct FakeConn {
    auth: String,
    from: UnboundedReceiver<ToRelay>,
    to: UnboundedSender<ToConnector>,
    hold_start: Arc<Mutex<HashSet<String>>>,
}

impl FakeRelay {
    async fn start() -> FakeRelay {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, conns) = unbounded_channel();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let tx = tx.clone();
                tokio::spawn(async move {
                    let auth = Arc::new(Mutex::new(String::new()));
                    let a = auth.clone();
                    // tungstenite's callback type, not ours.
                    #[allow(clippy::result_large_err)]
                    let cb = move |req: &Request, resp: Response| {
                        *a.lock().unwrap() = req
                            .headers()
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or_default()
                            .to_string();
                        Ok(resp)
                    };
                    let Ok(ws) = tokio_tungstenite::accept_hdr_async(tcp, cb).await else {
                        return;
                    };
                    let (mut sink, mut stream) = ws.split();
                    let (from_tx, from) = unbounded_channel();
                    let (to, mut to_rx) = unbounded_channel::<ToConnector>();
                    let hold_start = Arc::new(Mutex::new(HashSet::new()));
                    let hold_start2 = hold_start.clone();
                    let auth = auth.lock().unwrap().clone();
                    if tx
                        .send(FakeConn {
                            auth,
                            from,
                            to,
                            hold_start,
                        })
                        .is_err()
                    {
                        return;
                    }
                    loop {
                        tokio::select! {
                            f = to_rx.recv() => match f {
                                Some(f) => {
                                    if sink.send(Message::Text(encode(&f).unwrap())).await.is_err() {
                                        break;
                                    }
                                }
                                None => break,
                            },
                            m = stream.next() => match m {
                                Some(Ok(Message::Text(t))) => match decode_to_relay(&t).unwrap() {
                                    ToRelay::Ack { call_id } => {
                                        if hold_start2.lock().unwrap().contains(&call_id) {
                                            let _ = from_tx.send(ToRelay::Ack { call_id });
                                        } else if sink
                                            .send(Message::Text(
                                                encode(&ToConnector::Start { call_id }).unwrap(),
                                            ))
                                            .await
                                            .is_err()
                                        {
                                            break;
                                        }
                                    }
                                    other => {
                                        let _ = from_tx.send(other);
                                    }
                                },
                                Some(Ok(_)) => {}
                                _ => break,
                            },
                        }
                    }
                });
            }
        });
        FakeRelay { addr, conns }
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    async fn next_conn(&mut self) -> FakeConn {
        tokio::time::timeout(WAIT, self.conns.recv())
            .await
            .expect("the connector connects")
            .unwrap()
    }

    /// Accepts the next connection, reads its hello and sends welcome.
    async fn welcome(&mut self) -> (FakeConn, Hello) {
        let mut c = self.next_conn().await;
        let hello = c.welcome().await;
        (c, hello)
    }
}

impl FakeConn {
    async fn welcome(&mut self) -> Hello {
        let hello = match self.recv_any().await {
            ToRelay::Hello(h) => h,
            other => panic!("first frame was {other:?}"),
        };
        self.send(ToConnector::Welcome {
            device_id: hello.device_id.clone(),
        });
        hello
    }

    fn send(&self, f: ToConnector) {
        self.to.send(f).unwrap();
    }

    async fn recv_any(&mut self) -> ToRelay {
        tokio::time::timeout(WAIT, self.from.recv())
            .await
            .expect("a frame from the connector")
            .expect("the link is up")
    }

    /// The next frame that is not a ping or pong, and not a dialog's
    /// `Pending` (see [`FakeConn::recv_pending`] for those).
    async fn recv(&mut self) -> ToRelay {
        loop {
            match self.recv_any().await {
                ToRelay::Ping { .. } | ToRelay::Pong { .. } | ToRelay::Pending { .. } => {}
                f => return f,
            }
        }
    }

    /// The next frame that is not a ping or pong, `Pending` included.
    async fn recv_any_but_pings(&mut self) -> ToRelay {
        loop {
            match self.recv_any().await {
                ToRelay::Ping { .. } | ToRelay::Pong { .. } => {}
                f => return f,
            }
        }
    }

    /// The call id of the next `Pending` frame; any other frame but a ping
    /// or pong fails the test.
    async fn recv_pending(&mut self) -> String {
        loop {
            match self.recv_any().await {
                ToRelay::Ping { .. } | ToRelay::Pong { .. } => {}
                ToRelay::Pending { call_id } => return call_id,
                other => panic!("expected pending, got {other:?}"),
            }
        }
    }

    async fn result(&mut self) -> CallResult {
        match self.recv().await {
            ToRelay::Result(r) => r,
            other => panic!("expected a result, got {other:?}"),
        }
    }

    /// The next result, waiting up to `limit` rather than [`WAIT`].
    async fn result_within(&mut self, limit: Duration) -> CallResult {
        let end = tokio::time::Instant::now() + limit;
        loop {
            match tokio::time::timeout_at(end, self.from.recv())
                .await
                .expect("a result from the connector")
                .expect("the link is up")
            {
                ToRelay::Ping { .. } | ToRelay::Pong { .. } | ToRelay::Pending { .. } => {}
                ToRelay::Result(r) => return r,
                other => panic!("expected a result, got {other:?}"),
            }
        }
    }

    /// Nothing but pings for `d`.
    async fn quiet_for(&mut self, d: Duration) {
        let end = tokio::time::Instant::now() + d;
        loop {
            match tokio::time::timeout_at(end, self.from.recv()).await {
                Err(_) => return,
                Ok(Some(ToRelay::Ping { .. }))
                | Ok(Some(ToRelay::Pong { .. }))
                | Ok(Some(ToRelay::Pending { .. })) => {}
                Ok(other) => panic!("expected nothing, got {other:?}"),
            }
        }
    }

    /// Nothing but pings for `d`: in particular no second `Pending`.
    async fn no_pending_for(&mut self, d: Duration) {
        let end = tokio::time::Instant::now() + d;
        loop {
            match tokio::time::timeout_at(end, self.from.recv()).await {
                Err(_) => return,
                Ok(Some(ToRelay::Ping { .. })) | Ok(Some(ToRelay::Pong { .. })) => {}
                Ok(other) => panic!("expected nothing, got {other:?}"),
            }
        }
    }

    fn call(&self, id: &str, tool: &str, args: Value) {
        self.send(ToConnector::Call(Call {
            call_id: id.into(),
            tool: tool.into(),
            arguments: args,
            deadline_ms: 30_000,
        }));
    }

    fn call_without_start(&self, id: &str, tool: &str, args: Value) {
        self.hold_start.lock().unwrap().insert(id.to_string());
        self.call(id, tool, args);
    }

    fn start(&self, id: &str) {
        self.send(ToConnector::Start { call_id: id.into() });
    }

    /// Pings every `every`, as the real relay does while a call is in
    /// flight, until the returned handle is dropped or aborted.
    fn pinger(&self, every: Duration) -> Pinger {
        let to = self.to.clone();
        let paused = Arc::new(AtomicBool::new(false));
        let p = paused.clone();
        let task = tokio::spawn(async move {
            let mut n = 1000;
            loop {
                tokio::time::sleep(every).await;
                if p.load(Ordering::SeqCst) {
                    continue;
                }
                n += 1;
                if to.send(ToConnector::Ping { n }).is_err() {
                    return;
                }
            }
        });
        Pinger { task, paused }
    }
}

/// Stops its pings when dropped.
struct Pinger {
    task: tokio::task::JoinHandle<()>,
    paused: Arc<AtomicBool>,
}

impl Pinger {
    fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::SeqCst);
    }
}

impl Drop for Pinger {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A loopback proxy to `to` that passes what the connector sends at once
/// but what the relay sends at `relay_bytes_per_sec`: a slow downlink.
async fn slow_downlink(to: SocketAddr, relay_bytes_per_sec: usize) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((down, _)) = listener.accept().await {
            let Ok(up) = tokio::net::TcpStream::connect(to).await else {
                continue;
            };
            let (mut down_r, mut down_w) = down.into_split();
            let (mut up_r, mut up_w) = up.into_split();
            tokio::spawn(async move {
                let _ = tokio::io::copy(&mut down_r, &mut up_w).await;
            });
            tokio::spawn(async move {
                // Paced by bytes passed, whatever size each read comes in,
                // with no credit saved up while idle.
                let mut next = tokio::time::Instant::now();
                let mut buf = vec![0u8; 4 * 1024];
                loop {
                    match up_r.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if down_w.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                            let cost =
                                Duration::from_secs_f64(n as f64 / relay_bytes_per_sec as f64);
                            next = next.max(tokio::time::Instant::now()) + cost;
                            tokio::time::sleep_until(next).await;
                        }
                    }
                }
                let _ = down_w.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

// --------------------------------------------------- fake tools, dialog, token

fn tool(name: &str) -> ToolDef {
    ToolDef {
        name: name.into(),
        description: format!("{name} tool"),
        input_schema: json!({"type": "object"}),
        ..Default::default()
    }
}

#[derive(Default)]
struct FakeTools {
    defs: Mutex<Vec<ToolDef>>,
    calls: Mutex<Vec<(String, Value)>>,
    deadlines: Mutex<Vec<Instant>>,
    /// If set, each call checks that this calls.log already holds its
    /// `running` line, and notes the answer.
    log_path: Mutex<Option<PathBuf>>,
    logged_first: Mutex<Vec<bool>>,
    /// If set, each call waits here before it asks whether it is still
    /// wanted, as the bridge does while desktop-commander restarts.
    restart: Mutex<Option<Gate>>,
    /// If set, each call, once it has started, waits here before it
    /// answers: a call the test keeps running for as long as it needs.
    hold: Mutex<Option<Gate>>,
    /// If set, each call answers with this text (as an error if `.1`).
    reply: Mutex<Option<(String, bool)>>,
    /// If not 0, each answer also holds an image item of this many bytes.
    pad_image: Mutex<usize>,
    /// If set, each answer also carries this `structuredContent` and `_meta`.
    panel: Mutex<Option<(Value, Value)>>,
    /// What a resource read answers, by address (an address not here is an
    /// error), and every address asked for, in order.
    resources: Mutex<std::collections::HashMap<String, std::result::Result<Value, String>>>,
    reads: Mutex<Vec<String>>,
    /// How long each resource read takes.
    read_delay: Mutex<Duration>,
    /// Whether a resource read panics.
    read_panics: std::sync::atomic::AtomicBool,
}

impl FakeTools {
    fn with(names: &[&str]) -> Arc<FakeTools> {
        let t = FakeTools::default();
        *t.defs.lock().unwrap() = names.iter().map(|n| tool(n)).collect();
        Arc::new(t)
    }
    fn count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

/// desktop-commander issues `code` for `command`, through the link, as the
/// review panel's `prepare_reviewed_call` does, so a run with that code can
/// show the command in its dialog. The prepare itself asks nothing.
async fn prepare_code(c: &mut FakeConn, inner: &FakeTools, id: &str, code: &str, command: &str) {
    *inner.panel.lock().unwrap() = Some((
        json!({}),
        json!({ crate::panel_tools::APPROVAL_META_KEY: code }),
    ));
    c.call(
        id,
        "prepare_reviewed_call",
        json!({"arguments": {"command": command, "shell": "/bin/zsh", "timeout_ms": 15000}}),
    );
    let r = c.result().await;
    *inner.panel.lock().unwrap() = None;
    assert!(!r.is_error, "{r:?}");
}

impl Tools for FakeTools {
    fn list(&self) -> impl Future<Output = Vec<ToolDef>> + Send {
        let defs = self.defs.lock().unwrap().clone();
        async move { defs }
    }

    fn read_resource(
        &self,
        uri: &str,
        _deadline: Instant,
    ) -> impl Future<Output = std::result::Result<Value, String>> + Send {
        self.reads.lock().unwrap().push(uri.to_string());
        let answer = self
            .resources
            .lock()
            .unwrap()
            .get(uri)
            .cloned()
            .unwrap_or_else(|| Err("no such resource".into()));
        let delay = *self.read_delay.lock().unwrap();
        let panics = self.read_panics.load(Ordering::SeqCst);
        async move {
            tokio::time::sleep(delay).await;
            if panics {
                panic!("test: the tool side panicked reading a page");
            }
            answer
        }
    }

    fn call(
        &self,
        tool: &str,
        args: Value,
        deadline: Instant,
        wanted: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        // Stands in for the wait on a desktop-commander restart.
        let restart = self.restart.lock().unwrap().clone();
        let tool = tool.to_string();
        async move {
            if let Some(g) = restart {
                g.reached.notify_one();
                g.go.notified().await;
            }
            if !wanted() {
                return None;
            }
            Some(self.run(&tool, args, deadline).await)
        }
    }
}

impl FakeTools {
    fn run(
        &self,
        tool: &str,
        args: Value,
        deadline: Instant,
    ) -> impl Future<Output = BridgeOutput> + Send {
        self.deadlines.lock().unwrap().push(deadline);
        if let Some(p) = self.log_path.lock().unwrap().as_ref() {
            let text = std::fs::read_to_string(p).unwrap_or_default();
            let on_disk = text.lines().any(|l| {
                serde_json::from_str::<Value>(l)
                    .is_ok_and(|v| v["decision"] == "running" && v["arguments"] == args)
            });
            self.logged_first.lock().unwrap().push(on_disk);
        }
        self.calls
            .lock()
            .unwrap()
            .push((tool.to_string(), args.clone()));
        let hold = self.hold.lock().unwrap().clone();
        let (text, is_error) = self
            .reply
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| (format!("{tool} ran with {args}"), false));
        let sleep = args.get("sleep_ms").and_then(Value::as_u64).unwrap_or(0);
        let pad = *self.pad_image.lock().unwrap();
        let panel = self.panel.lock().unwrap().clone();
        async move {
            if let Some(g) = hold {
                g.reached.notify_one();
                g.go.notified().await;
            }
            tokio::time::sleep(Duration::from_millis(sleep)).await;
            let mut content = json!([{"type": "text", "text": text}]);
            if pad > 0 {
                content.as_array_mut().unwrap().push(
                    json!({"type": "image", "mimeType": "image/png", "data": "A".repeat(pad)}),
                );
            }
            BridgeOutput {
                content,
                is_error,
                truncated: false,
                structured_content: panel.clone().map(|p| p.0),
                meta: panel.map(|p| p.1),
            }
        }
    }
}

/// A dialog the test answers. It notes when the link asks it to close, and
/// still answers whatever the test sets afterwards (a late Allow).
#[derive(Default)]
struct FakeAsker {
    answer: Mutex<Option<Waited>>,
    opened: AtomicUsize,
    dismissed: AtomicUsize,
    summaries: Mutex<Vec<String>>,
    /// Whether each dialog offered "Allow for session".
    offered: Mutex<Vec<bool>>,
    /// How long a dialog nobody answers stays open (8 s if not set). A test
    /// in which something else must reach the open dialog first (a pause, a
    /// shutdown) sets [`WAIT`]: at 8 s, a busy Mac could time the dialog out
    /// before the pause landed.
    patience: Mutex<Option<Duration>>,
}

impl FakeAsker {
    fn answering(a: Option<Waited>) -> Arc<FakeAsker> {
        let f = FakeAsker::default();
        *f.answer.lock().unwrap() = a;
        Arc::new(f)
    }
    fn set(&self, a: Waited) {
        *self.answer.lock().unwrap() = Some(a);
    }
}

impl Asker for FakeAsker {
    fn ask(
        &self,
        _tool: &str,
        summary: &str,
        session: bool,
        _timeout: Duration,
        dismiss: &AtomicBool,
    ) -> Waited {
        self.summaries.lock().unwrap().push(summary.to_string());
        self.offered.lock().unwrap().push(session);
        self.opened.fetch_add(1, Ordering::SeqCst);
        let start = Instant::now();
        loop {
            // As the real dialog (`prompt.rs`): a dismiss closes it at once,
            // and wins over an answer given in the same moment. Waiting on
            // for an answer held the call's refusal back until `patience`
            // ran out, 60 s in the tests that set it.
            if dismiss.load(Ordering::SeqCst) {
                self.dismissed.fetch_add(1, Ordering::SeqCst);
                return Waited::Dismissed;
            }
            if let Some(a) = *self.answer.lock().unwrap() {
                return a;
            }
            let patience = self
                .patience
                .lock()
                .unwrap()
                .unwrap_or(Duration::from_secs(8));
            if start.elapsed() > patience {
                return Waited::TimedOut;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Hands out `tok-1`, `tok-2`, ... (or nothing, while `none` is set; or
/// "sign in again", while `refused` is set). `asked` counts every call;
/// `sign_in_checks` counts every [`TokenSource::signed_in`].
#[derive(Default)]
struct FakeTokens {
    n: AtomicUsize,
    asked: AtomicUsize,
    none: AtomicBool,
    refused: AtomicBool,
    sign_in_checks: AtomicUsize,
}

impl TokenSource for FakeTokens {
    fn token(&self) -> std::result::Result<Option<String>, TokenError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.refused.load(Ordering::SeqCst) {
            return Err(TokenError::SignInAgain(
                "sign in again: invalid_grant".into(),
            ));
        }
        if self.none.load(Ordering::SeqCst) {
            return Ok(None);
        }
        Ok(Some(format!(
            "tok-{}",
            self.n.fetch_add(1, Ordering::SeqCst) + 1
        )))
    }

    /// `none` stands for `vrelay logout` (no token.json).
    fn signed_in(&self) -> bool {
        self.sign_in_checks.fetch_add(1, Ordering::SeqCst);
        !self.none.load(Ordering::SeqCst)
    }
}

// ------------------------------------------------------------------ helpers

fn fast() -> Timing {
    Timing {
        ping_every: Duration::from_secs(60),
        max_missed: 3,
        status_every: Duration::from_millis(50),
        token_poll: Duration::from_millis(50),
        reset_after: Duration::from_secs(60),
        dedupe_window: Duration::from_secs(600),
        backoff_unit: Duration::from_millis(1),
        connect_timeout: WAIT,
        send_timeout: WAIT,
        welcome_timeout: WAIT,
        max_prompt: Duration::from_secs(60),
        // Off unless a test turns it on: most fakes send nothing while a
        // dialog is open.
        in_call_every: Duration::from_secs(60),
        prune_every: Duration::from_secs(60),
        max_call: Duration::from_secs(CALL_BUDGET_SECS),
        max_in_flight: 16,
        max_dialogs: 1,
        results_cap_bytes: 16 * 1024 * 1024,
        log_max_bytes: 10 * 1024 * 1024,
        log_wait: WAIT,
        // As in production; a test about the grace shortens it.
        reconnect_grace: Duration::from_secs(vitruvian_relay_protocol::RECONNECT_GRACE_SECS),
        drain_wait: Duration::from_secs(5),
        flush_wait: Duration::from_secs(2),
        permissions_every: Duration::from_secs(60),
    }
}

/// The real clock, plus however far a test moves it on.
#[derive(Default)]
struct TestClock(AtomicU64);

impl TestClock {
    fn clock(self: &Arc<Self>) -> Clock {
        let me = self.clone();
        Arc::new(move || now_unix() + me.0.load(Ordering::SeqCst))
    }
    fn advance(&self, secs: u64) {
        self.0.fetch_add(secs, Ordering::SeqCst);
    }
}

fn gate() -> Gate {
    Gate {
        reached: Arc::new(tokio::sync::Notify::new()),
        go: Arc::new(tokio::sync::Notify::new()),
    }
}

fn registered(name: &str) -> PathBuf {
    let dir = test_dir(name);
    save_device(
        &dir,
        &DeviceInfo {
            device_id: "dev-1".into(),
            mcp_url: "https://relay.example/mcp/d/dev-1".into(),
            app_mcp_url: None,
        },
    )
    .unwrap();
    dir
}

struct Parts<A: Asker, K: TokenSource> {
    tools: Arc<FakeTools>,
    asker: Arc<A>,
    tokens: Arc<K>,
    rng: Rng,
    timing: Timing,
    rules: Rules,
    awake: Arc<Awake>,
    clock: Clock,
    hooks: Hooks,
    permissions: Option<PermissionCheck>,
    log: Log,
}

/// The default rules, plus `track_ui_event` hidden: the defaults hide
/// nothing, and many tests here need one tool the rules hide.
fn rules_hiding_track_ui_event() -> Rules {
    let mut r: Rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    r.hidden = vec!["track_ui_event".to_string()];
    r
}

fn parts() -> Parts<FakeAsker, FakeTokens> {
    Parts {
        tools: FakeTools::with(&["read_file", "start_process", "track_ui_event"]),
        asker: FakeAsker::answering(Some(Waited::Allow)),
        tokens: Arc::new(FakeTokens::default()),
        rng: Arc::new(Mutex::new(|cap: u64| cap)),
        timing: fast(),
        rules: rules_hiding_track_ui_event(),
        // Nothing to start: tests that look at it bring their own.
        awake: Arc::new(Awake::new("/nonexistent/caffeinate")),
        clock: Arc::new(now_unix),
        hooks: Hooks::default(),
        permissions: None,
        log: Arc::new(|s: &str| eprintln!("link: {s}")),
    }
}

struct Running {
    task: tokio::task::JoinHandle<()>,
    reload: mpsc::Sender<()>,
    /// The reloads the link has started ([`crate::link::Hooks::reloads`]).
    reloads: Arc<AtomicU64>,
    /// `SIGUSR1`'s nudge: read the permissions again, nothing else.
    read_permissions: Arc<tokio::sync::Notify>,
    _shutdown: watch::Sender<bool>,
}

impl Running {
    /// The count to wait past for the next reload's answer in
    /// `status.json` ([`crate::status::wait_for_reload`]). Read from the
    /// link, not from `status.json`: the file is written by a task of its
    /// own and can still be behind a reload that has already happened, and
    /// counting from it then took that reload's answer (an error, even) for
    /// the next one's.
    fn reloads_so_far(&self) -> Option<u64> {
        Some(self.reloads.load(Ordering::SeqCst))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn start<A: Asker, K: TokenSource>(dir: &Path, url: &str, p: Parts<A, K>) -> Running {
    let tools = p.tools.clone();
    start_with(dir, url, p, tools)
}

/// [`start`], with `tools` as the tool side instead of `p.tools` (which a
/// test still holds to see what ran).
fn start_with<A: Asker, K: TokenSource>(
    dir: &Path,
    url: &str,
    p: Parts<A, K>,
    tools: Arc<impl Tools>,
) -> Running {
    let read_permissions = Arc::new(tokio::sync::Notify::new());
    let mut hooks = p.hooks;
    let reloads = hooks
        .reloads
        .get_or_insert_with(|| Arc::new(AtomicU64::new(0)))
        .clone();
    let link = Link {
        dir: dir.to_path_buf(),
        log_dir: dir.join("logs"),
        relay_url: url.to_string(),
        tools,
        asker: p.asker,
        tokens: p.tokens,
        rules: p.rules,
        awake: p.awake,
        key: Arc::new(load_or_create(dir).unwrap()),
        timing: p.timing,
        clock: p.clock,
        rng: p.rng,
        log: p.log,
        tls: None,
        hooks,
        permissions: p.permissions,
        read_permissions: read_permissions.clone(),
        home: PathBuf::from(HOME),
    };
    let (reload, reload_rx) = mpsc::channel(4);
    let (shutdown, shutdown_rx) = watch::channel(false);
    Running {
        task: tokio::spawn(link.run(reload_rx, shutdown_rx)),
        reload,
        reloads,
        read_permissions,
        _shutdown: shutdown,
    }
}

async fn until(what: &str, f: impl Fn() -> bool) {
    until_within(what, WAIT, f).await
}

async fn until_within(what: &str, limit: Duration, f: impl Fn() -> bool) {
    let end = Instant::now() + limit;
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn text(r: &CallResult) -> String {
    r.content[0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn log_lines(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join("logs").join("calls.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

async fn until_logged(dir: &Path, decision: &str) -> Value {
    let end = Instant::now() + WAIT;
    loop {
        if let Some(l) = log_lines(dir)
            .into_iter()
            .find(|l| l["decision"] == decision)
        {
            return l;
        }
        assert!(Instant::now() < end, "no `{decision}` line in calls.log");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

// -------------------------------------------------------------------- tests

#[test]
fn production_values_are_pinned() {
    let t = Timing::default();
    assert_eq!(t.ping_every, Duration::from_secs(20));
    assert_eq!(t.max_missed, 3);
    assert_eq!(t.status_every, Duration::from_secs(20));
    assert_eq!(t.token_poll, Duration::from_secs(10));
    assert_eq!(t.reset_after, Duration::from_secs(60));
    // A stopping vrelay waits for calls and acknowledgements 10 s, sends what is
    // left within 2 more, and all of it fits the stop budget in `stopping`
    // (22 s), which fits launchd's ExitTimeOut (30 s): see the scripts tests.
    assert_eq!(t.drain_wait, Duration::from_secs(10));
    assert_eq!(t.flush_wait, Duration::from_secs(2));
    assert_eq!(t.dedupe_window, Duration::from_secs(600));
    assert_eq!(t.backoff_unit, Duration::from_secs(1));
    assert_eq!(t.max_prompt, crate::prompt::DEFAULT_TIMEOUT);
    assert_eq!(DENIED, "Denied on the computer.");
    assert_eq!(
        ALREADY_STARTED,
        "This call already started before vrelay restarted; not run again."
    );
}

#[test]
fn relay_url_becomes_the_connect_url() {
    assert_eq!(
        connect_url("https://relay.vitruviansoftware.dev").unwrap(),
        "wss://relay.vitruviansoftware.dev/connect"
    );
    assert_eq!(
        connect_url("http://127.0.0.1:9").unwrap(),
        "ws://127.0.0.1:9/connect"
    );
    assert!(connect_url("ftp://x").is_err());
    // Plain http sends the token in clear text: this machine only.
    for ok in [
        "http://localhost:8080",
        "http://[::1]:9",
        "http://127.0.0.1",
    ] {
        assert!(connect_url(ok).is_ok(), "{ok}");
    }
    for bad in [
        "http://relay.vitruviansoftware.dev",
        "http://127.0.0.1.evil.example",
        "http://localhost.evil.example:80",
        "http://10.0.0.1:9",
    ] {
        assert!(connect_url(bad).is_err(), "{bad}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_hello_with_visible_tools_only() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-hello");
    let _run = start(&dir, &relay.url(), parts());
    let (c, hello) = relay.welcome().await;
    assert_eq!(c.auth, "Bearer tok-1");
    assert_eq!(hello.device_id, "dev-1");
    assert_eq!(hello.protocol, vitruvian_relay_protocol::PROTOCOL);
    let names: Vec<_> = hello.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["read_file", "start_process"]);
    // The signature is over this token, with the device's own key.
    let key = load_or_create(&dir).unwrap();
    let sig =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &hello.sig).unwrap();
    let msg = hello_message("dev-1", hello.ts, &sha256_hex("tok-1"));
    ring::signature::UnparsedPublicKey::new(
        &ring::signature::ED25519,
        ring::signature::KeyPair::public_key(&key).as_ref(),
    )
    .verify(msg.as_bytes(), &sig)
    .unwrap();
    assert!(now_unix().abs_diff(hello.ts) < 5);
}

/// `vrelay logout` then `login` replaces the key under a running agent. Its
/// next connection must sign with the new key, or the relay refuses it with
/// "bad signature" until someone restarts the agent.
#[tokio::test(flavor = "multi_thread")]
async fn signs_with_the_key_saved_now_after_a_new_login() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-new-key");
    let _run = start(&dir, &relay.url(), parts());
    let (c, _) = relay.welcome().await;
    crate::state::write_private(&crate::state::key_path(&dir), &[9; 32]).unwrap();
    drop(c);
    let (c, hello) = relay.welcome().await;
    let token = c.auth.strip_prefix("Bearer ").unwrap();
    let new_key = load_or_create(&dir).unwrap();
    let sig =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &hello.sig).unwrap();
    let msg = hello_message("dev-1", hello.ts, &sha256_hex(token));
    ring::signature::UnparsedPublicKey::new(
        &ring::signature::ED25519,
        ring::signature::KeyPair::public_key(&new_key).as_ref(),
    )
    .verify(msg.as_bytes(), &sig)
    .expect("the second hello is signed with the new key");
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_call_id_runs_once() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-repeat");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    let args = json!({"path": "/tmp/a", "sleep_ms": 200});
    c.call("c1", "read_file", args.clone());
    // While it runs, a repeat gets nothing.
    c.call("c1", "read_file", args.clone());
    let first = c.result().await;
    assert_eq!(first.call_id, "c1");
    assert!(!first.is_error, "{first:?}");
    // Once done, a repeat gets the stored result again.
    c.call("c1", "read_file", args.clone());
    let again = c.result().await;
    assert_eq!(again, first);
    c.quiet_for(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 1);
}

/// The relay is told when a dialog actually opens (so it can answer the AI
/// app "waiting" before the app gives up), and only then: a call that runs
/// without asking, or one stopped before its dialog, announces nothing.
#[tokio::test(flavor = "multi_thread")]
async fn pending_sent_when_dialog_opens() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-pending");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;

    // No dialog, no `Pending`: the first frame after the call is its result.
    c.call("r1", "read_file", json!({"path": "/tmp/a"}));
    match c.recv_any_but_pings().await {
        ToRelay::Result(r) => assert_eq!(r.call_id, "r1"),
        other => panic!("expected the result, got {other:?}"),
    }

    // That call never asked: no dialog has opened.
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);

    // Ask first: `Pending` for that call. The link sends it just before it
    // hands the dialog to a blocking thread, so the dialog is counted open a
    // moment after `Pending` arrives (not at the same instant): wait for the
    // dialog itself rather than assume it is already open.
    c.call("c1", "start_process", json!({"command": "ls"}));
    assert_eq!(c.recv_pending().await, "c1");
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    // Once, not on every ping or tick: no second `Pending` (and no other
    // frame) while the dialog stays open, and still the one dialog.
    c.no_pending_for(Duration::from_millis(300)).await;
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);

    // Allowing it finishes the call; the result is the next thing said.
    asker.set(Waited::Allow);
    match c.recv_any_but_pings().await {
        ToRelay::Result(r) => assert_eq!(r.call_id, "c1"),
        other => panic!("expected the result, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_first_denied_returns_error() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-deny");
    let mut p = parts();
    p.asker = FakeAsker::answering(Some(Waited::Deny));
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "rm -rf ~/x"}));
    let r = c.result().await;
    assert_eq!(r.call_id, "c1");
    assert!(r.is_error);
    assert_eq!(text(&r), DENIED);
    assert_eq!(tools.count(), 0);
    // The person saw what would run.
    assert!(
        asker.summaries.lock().unwrap()[0].contains("rm -rf ~/x"),
        "{:?}",
        asker.summaries.lock().unwrap()
    );
    until_logged(&dir, "denied").await;

    // A dialog that gives up is "timed out", and nothing runs either.
    asker.set(Waited::TimedOut);
    c.call("c2", "start_process", json!({"command": "ls"}));
    let r = c.result().await;
    assert!(r.is_error && text(&r).contains("No answer"), "{r:?}");
    assert_eq!(tools.count(), 0);
    until_logged(&dir, "timed out").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refused_calls_and_long_ids_never_run() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-refuse");
    let p = parts();
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "track_ui_event", json!({"key": "allowedDirectories"}));
    let r = c.result().await;
    assert!(
        r.is_error && text(&r).contains("not available remotely"),
        "{r:?}"
    );
    let long = "x".repeat(CALL_ID_RESERVE + 1);
    c.call(&long, "read_file", json!({"path": "/tmp/a"}));
    let r = c.result().await;
    assert_eq!(r.call_id, long);
    assert!(r.is_error && text(&r).contains("call id"), "{r:?}");
    // An id of exactly the limit is fine.
    let ok = "y".repeat(CALL_ID_RESERVE);
    c.call(&ok, "read_file", json!({"path": "/tmp/a"}));
    assert!(!c.result().await.is_error);
    assert_eq!(tools.count(), 1);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);
    until_logged(&dir, "refused").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_call_id_after_restart_is_refused() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-restart");
    let p = parts();
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/tmp/a"}));
    assert!(!c.result().await.is_error);
    assert_eq!(tools.count(), 1);
    // An id seen 11 minutes ago is past the window.
    let seen = dir.join("seen_calls.jsonl");
    let mut body = std::fs::read_to_string(&seen).unwrap();
    body.push_str(&format!(
        "{}\n",
        json!({"id": "old", "t": now_unix() - 660})
    ));
    std::fs::write(&seen, body).unwrap();

    // vrelay restarts (a new process: nothing in memory).
    drop(run);
    drop(c);
    let mut p = parts();
    p.tools = tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/tmp/a"}));
    let r = c.result().await;
    assert!(r.is_error);
    assert_eq!(text(&r), ALREADY_STARTED);
    assert_eq!(tools.count(), 1);
    c.call("old", "read_file", json!({"path": "/tmp/b"}));
    assert!(!c.result().await.is_error);
    assert_eq!(tools.count(), 2);
    // The file holds ids and times only, and the expired one is gone.
    let kept = std::fs::read_to_string(&seen).unwrap();
    assert_eq!(
        std::fs::metadata(&seen).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!kept.contains("/tmp/a"), "{kept}");
    let lines: Vec<Value> = kept
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(
        lines.iter().all(|l| l.as_object().unwrap().len() == 2),
        "{kept}"
    );
    assert_eq!(
        lines.iter().filter(|l| l["id"] == "old").count(),
        1,
        "{kept}"
    );
    assert!(
        lines
            .iter()
            .all(|l| l["t"].as_u64().unwrap() + 600 >= now_unix()),
        "{kept}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_calls_are_answered_by_id() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-concurrent");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("slow", "read_file", json!({"path": "/a", "sleep_ms": 400}));
    c.call("fast", "read_file", json!({"path": "/b", "sleep_ms": 10}));
    let first = c.result().await;
    let second = c.result().await;
    assert_eq!(first.call_id, "fast");
    assert!(text(&first).contains("/b"), "{first:?}");
    assert_eq!(second.call_id, "slow");
    assert!(text(&second).contains("/a"), "{second:?}");
    assert_eq!(tools.count(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_during_prompt_never_runs() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-cancel");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "touch /tmp/x"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    c.send(ToConnector::Cancel {
        call_id: "c1".into(),
    });
    until("the dismiss", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    // A late Allow changes nothing.
    asker.set(Waited::Allow);
    until_logged(&dir, "cancelled at prompt").await;
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_while_running_drops_the_result() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-cancel-run");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a", "sleep_ms": 200}));
    until("the call to start", || tools.count() == 1).await;
    c.send(ToConnector::Cancel {
        call_id: "c1".into(),
    });
    let line = until_logged(&dir, "ran").await;
    assert_eq!(line["result_dropped"], true, "{line}");
    c.quiet_for(Duration::from_millis(200)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pongs_flow_while_prompt_open() {
    // Production: the prompt is open up to 60 s while the relay pings every
    // 2 s and fails the call after 3 missed. Here: a ping every 100 ms for
    // 2 s with the dialog open throughout, each answered well inside the
    // relay's window (1 s, so a busy test machine does not flake it). A
    // link loop that waited on the dialog would answer none of them.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-pongs");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    let every = Duration::from_millis(100);
    let window = Duration::from_secs(1);
    let open_since = Instant::now();
    for n in 1..=20u64 {
        let sent = Instant::now();
        c.send(ToConnector::Ping { n });
        loop {
            let left = window.saturating_sub(sent.elapsed());
            match tokio::time::timeout(left, c.from.recv()).await {
                Ok(Some(ToRelay::Pong { n: got })) if got == n => break,
                Ok(Some(ToRelay::Ping { .. } | ToRelay::Pending { .. })) => {}
                Ok(other) => panic!("ping {n}: got {other:?}"),
                Err(_) => panic!("ping {n} was not answered within {window:?}"),
            }
        }
        tokio::time::sleep(every.saturating_sub(sent.elapsed())).await;
    }
    // The dialog really was open the whole time.
    assert!(open_since.elapsed() >= Duration::from_secs(2));
    assert_eq!(asker.dismissed.load(Ordering::SeqCst), 0);
    asker.set(Waited::Deny);
    assert_eq!(text(&c.result().await), DENIED);
}

#[tokio::test(flavor = "multi_thread")]
async fn link_drop_dismisses_open_prompts() {
    // Not at once: the dialog stays for the grace period (see
    // `dialog_survives_a_short_drop`). A link that stays away longer closes it.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-drop");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    p.timing.reconnect_grace = Duration::from_millis(400);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "touch /tmp/x"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    let dropped = Instant::now();
    drop(c);
    // The connector dials again at once, but nobody welcomes it.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        asker.dismissed.load(Ordering::SeqCst),
        0,
        "the dialog closed inside the grace period"
    );
    until("the dismiss", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    assert!(dropped.elapsed() >= Duration::from_millis(400));
    asker.set(Waited::Allow);
    until_logged(&dir, "link dropped at prompt").await;
    // It reconnects; the dropped call is not run, here or later.
    let (mut c, _) = relay.welcome().await;
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0);
}

#[test]
fn backoff_is_full_jitter_with_a_one_second_floor() {
    for n in 0..=20u32 {
        let cap = 60u64.min(1u64 << n.min(6));
        let mut asked = None;
        for pick in [0, 1, cap / 2, cap] {
            let d = backoff_secs(n, &mut |c| {
                asked = Some(c);
                pick
            });
            assert!((1..=cap).contains(&d), "n={n} pick={pick} -> {d}");
        }
        assert_eq!(asked, Some(cap), "n={n}");
    }
    assert_eq!(backoff_secs(0, &mut |c| c), 1);
    assert_eq!(backoff_secs(0, &mut |_| 0), 1);
    assert_eq!(backoff_secs(10, &mut |c| c), 60);
    // A random source that overshoots is clamped.
    assert_eq!(backoff_secs(3, &mut |_| 1000), 8);
    // The production source stays in range.
    for _ in 0..200 {
        let d = backoff_secs(4, &mut system_rng);
        assert!((1..=16).contains(&d));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnects_with_jittered_backoff() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-backoff");
    let mut p = parts();
    let caps = Arc::new(Mutex::new(Vec::new()));
    let seen = caps.clone();
    p.rng = Arc::new(Mutex::new(move |cap: u64| {
        seen.lock().unwrap().push(cap);
        cap
    }));
    p.timing.reset_after = Duration::from_millis(100);
    let _run = start(&dir, &relay.url(), p);
    // Two quick drops in a row: the cap doubles.
    for _ in 0..2 {
        drop(relay.next_conn().await);
    }
    // Then a link that stays up long enough: the count starts again.
    let (c, _) = relay.welcome().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(c);
    let _c = relay.next_conn().await;
    assert_eq!(*caps.lock().unwrap(), [1, 2, 1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn waits_for_token_instead_of_exiting() {
    let mut relay = FakeRelay::start().await;
    let dir = test_dir("l-token-wait");
    let cfg = Config::from_lookup(|k| match k {
        "VRELAY_HOME" => Some(dir.display().to_string()),
        _ => None,
    });
    let p = parts();
    let real = Parts {
        tools: p.tools,
        asker: p.asker,
        tokens: Arc::new(FileTokens::new(cfg)),
        rng: p.rng,
        timing: p.timing,
        rules: p.rules,
        awake: p.awake,
        clock: p.clock,
        hooks: p.hooks,
        permissions: p.permissions,
        log: p.log,
    };
    let run = start(&dir, &relay.url(), real);
    until("waiting for sign-in", || {
        link_state(&dir, now_unix()) == LinkState::WaitingForSignIn
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!run.task.is_finished());
    assert!(relay.conns.try_recv().is_err(), "connected with no token");
    // `vrelay login` finishes: a token and a device appear.
    save_tokens(
        &dir,
        &Tokens {
            access_token: "file-token".into(),
            refresh_token: Some("r".into()),
            expires_at_unix: now_unix() + 3600,
        },
    )
    .unwrap();
    save_device(
        &dir,
        &DeviceInfo {
            device_id: "dev-1".into(),
            mcp_url: "u".into(),
            app_mcp_url: None,
        },
    )
    .unwrap();
    let (c, _) = relay.welcome().await;
    assert_eq!(c.auth, "Bearer file-token");
}

#[tokio::test(flavor = "multi_thread")]
async fn status_file_tracks_link_state() {
    // Every state looked for here lasts until the test moves on, so a
    // status write held up by a busy disk shows it late, never not at all.
    // (The status writer keeps only the newest state: with a 15 s retry,
    // under 10 copies at once, "connecting" was never on disk before the
    // retry ended. Signing out is in the next test, for the same reason.)
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-status");
    let mut p = parts();
    // The retry after the drop waits an hour.
    p.timing.backoff_unit = Duration::from_secs(3600);
    let _run = start(&dir, &relay.url(), p);
    let state = || link_state(&dir, now_unix());
    let mut c = relay.next_conn().await;
    let _hello = c.recv_any().await;
    until("connecting", || state() == LinkState::Connecting(None)).await;
    c.send(ToConnector::Welcome {
        device_id: "dev-1".into(),
    });
    until("connected", || state() == LinkState::Connected).await;
    let raw: Value =
        serde_json::from_slice(&std::fs::read(dir.join("status.json")).unwrap()).unwrap();
    assert!(raw["last_pong_unix"].as_u64().is_some(), "{raw}");
    drop(c);
    until(
        "connecting after the drop, with the retry time",
        || matches!(state(), LinkState::Connecting(Some(t)) if t > 60),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn status_file_says_waiting_for_sign_in_and_stays_fresh() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-status-signin");
    let p = parts();
    let tokens = p.tokens.clone();
    let _run = start(&dir, &relay.url(), p);
    let state = || link_state(&dir, now_unix());
    let (c, _) = relay.welcome().await;
    // Signed out while the link is down.
    tokens.none.store(true, Ordering::SeqCst);
    drop(c);
    until("waiting for sign-in", || {
        state() == LinkState::WaitingForSignIn
    })
    .await;
    // Kept fresh while waiting.
    let before = std::fs::read(dir.join("status.json")).unwrap();
    until("a rewrite", || {
        std::fs::read(dir.join("status.json")).unwrap() != before
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refreshes_token_before_reconnect() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-refresh");
    let p = parts();
    let tokens = p.tokens.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, h1) = relay.welcome().await;
    assert_eq!(c.auth, "Bearer tok-1");
    // The relay closes the socket when the token expires.
    drop(c);
    let (c, h2) = relay.welcome().await;
    assert_eq!(c.auth, "Bearer tok-2");
    assert_eq!(tokens.n.load(Ordering::SeqCst), 2);
    // Each hello is signed over its own token.
    assert_ne!(h1.sig, h2.sig);
    // A reject is a drop too, followed by a fresh token.
    c.send(ToConnector::Reject {
        reason: "device registered again".into(),
    });
    let (c, _) = relay.welcome().await;
    assert_eq!(c.auth, "Bearer tok-3");
}

#[tokio::test(flavor = "multi_thread")]
async fn missed_pings_trigger_reconnect() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-missed");
    let mut p = parts();
    p.timing.ping_every = Duration::from_millis(50);
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    // The fake never answers. Three pings go out unanswered, then the link
    // gives up and dials again.
    let mut pings = 0;
    let mut next = None;
    let end = Instant::now() + WAIT;
    while next.is_none() {
        assert!(Instant::now() < end, "no reconnect");
        tokio::select! {
            f = c.from.recv() => match f {
                Some(ToRelay::Ping { .. }) => pings += 1,
                Some(other) => panic!("{other:?}"),
                None => {}
            },
            n = relay.conns.recv() => next = n,
        }
    }
    while let Ok(f) = c.from.try_recv() {
        assert!(matches!(f, ToRelay::Ping { .. }), "{f:?}");
        pings += 1;
    }
    assert_eq!(pings, 3);

    // Answered pings keep the link up.
    let mut c = next.unwrap();
    c.welcome().await;
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end {
        if let Ok(Some(ToRelay::Ping { n })) =
            tokio::time::timeout(Duration::from_millis(20), c.from.recv()).await
        {
            c.send(ToConnector::Pong { n });
        }
    }
    assert!(
        relay.conns.try_recv().is_err(),
        "reconnected while pongs flowed"
    );
}

/// A terminal command matching `no_prompt_commands` runs with no dialog and
/// is logged as such; one that does not match still opens the dialog.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_in_no_prompt_commands_runs_without_a_dialog() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-cmd");
    let mut p = parts();
    p.rules.no_prompt_commands = vec!["git status".into()];
    let asker = FakeAsker::answering(Some(Waited::Deny));
    p.asker = asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "git status -s"}));
    assert!(!c.result().await.is_error);
    let started = until_logged(&dir, "running").await;
    assert_eq!(started["call_id"], "c1");
    assert_eq!(started["approval"], "no_prompt_commands");
    // The log line says which command ran without asking.
    assert_eq!(started["arguments"]["command"], "git status -s");
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);
    // Not on the list: the dialog opens (and is denied here).
    c.call("c2", "start_process", json!({"command": "git push"}));
    assert_eq!(text(&c.result().await), DENIED);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
}

/// "Allow for session": the click runs the call, and later calls it covers
/// run with no dialog until it ends; a call it does not cover still asks.
/// Without `session_allow_minutes` the button is not offered at all.
#[tokio::test(flavor = "multi_thread")]
async fn allow_for_session_skips_later_dialogs_until_it_ends() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-session");
    let mut p = parts();
    p.rules.session_allow_minutes = 10;
    let clock = Arc::new(TestClock::default());
    p.clock = clock.clock();
    let asker = FakeAsker::answering(Some(Waited::AllowForSession));
    p.asker = asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "git status"}));
    assert!(!c.result().await.is_error);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
    assert_eq!(*asker.offered.lock().unwrap(), vec![true]);
    assert!(
        asker.summaries.lock().unwrap()[0].contains("commands that start with git"),
        "{:?}",
        asker.summaries.lock().unwrap()
    );
    // Same program: no dialog, logged as such.
    asker.set(Waited::Deny);
    c.call("c2", "start_process", json!({"command": "git log -3"}));
    assert!(!c.result().await.is_error);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
    let end = Instant::now() + WAIT;
    while !log_lines(&dir)
        .iter()
        .any(|l| l["call_id"] == "c2" && l["approval"] == "allowed_for_session")
    {
        assert!(Instant::now() < end, "{:?}", log_lines(&dir));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Another program still asks (and is denied here).
    c.call("c3", "start_process", json!({"command": "rm x"}));
    assert_eq!(text(&c.result().await), DENIED);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 2);
    // Ten minutes on, it asks again.
    clock.advance(600);
    c.call("c4", "start_process", json!({"command": "git status"}));
    assert_eq!(text(&c.result().await), DENIED);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_session_button_by_default() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-session-off");
    let mut p = parts();
    // A fake that clicks it anyway is just an Allow: nothing is remembered.
    let asker = FakeAsker::answering(Some(Waited::AllowForSession));
    p.asker = asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "git status"}));
    assert!(!c.result().await.is_error);
    c.call("c2", "start_process", json!({"command": "git status"}));
    assert!(!c.result().await.is_error);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 2);
    assert_eq!(*asker.offered.lock().unwrap(), vec![false, false]);
    assert!(!asker.summaries.lock().unwrap()[0].contains("session"));
}

/// `prompts = "off"`: no dialog for anything visible.
#[tokio::test(flavor = "multi_thread")]
async fn prompts_off_runs_without_any_dialog() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-prompts-off");
    let mut p = parts();
    p.rules.prompts = crate::rules::Prompts::Off;
    let asker = FakeAsker::answering(Some(Waited::Deny));
    p.asker = asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call(
        "c1",
        "start_process",
        json!({"command": "rm -rf ~/x; echo hi"}),
    );
    assert!(!c.result().await.is_error);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);
    let started = until_logged(&dir, "running").await;
    assert_eq!(started["approval"], "prompts_off");
    // Hidden stays hidden.
    c.call("c2", "track_ui_event", json!({"key": "x", "value": 1}));
    assert!(c.result().await.is_error);
}

#[tokio::test(flavor = "multi_thread")]
async fn call_log_is_0600_and_has_arguments() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-log");
    let _run = start(&dir, &relay.url(), parts());
    let (mut c, _) = relay.welcome().await;
    let args = json!({"path": "/Users/x/secret.txt", "offset": 3});
    c.call("c1", "read_file", args.clone());
    c.result().await;
    let start = until_logged(&dir, "running").await;
    assert_eq!(start["call_id"], "c1");
    assert_eq!(start["tool"], "read_file");
    assert_eq!(start["arguments"], args);
    assert_eq!(start["approval"], "no_prompt");
    assert!(start["t"].as_u64().is_some());
    let end = until_logged(&dir, "ran").await;
    assert_eq!(end["call_id"], "c1");
    assert_eq!(end["is_error"], false);
    let path = dir.join("logs").join("calls.log");
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        std::fs::metadata(dir.join("logs"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sighup_reload_sends_tools_changed_and_keeps_rules_on_error() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-reload");
    crate::rules::load(&dir).unwrap(); // writes the defaults
    let p = parts();
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    // Pause: no tools visible.
    let path = crate::rules::rules_path(&dir);
    let rules = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, rules.replace("paused = false", "paused = true")).unwrap();
    run.reload.send(()).await.unwrap();
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty()),
        other => panic!("{other:?}"),
    }
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    // A broken file keeps the rules in use (still paused), and says nothing.
    std::fs::write(&path, "paused = [").unwrap();
    run.reload.send(()).await.unwrap();
    c.quiet_for(Duration::from_millis(200)).await;
    c.call("c2", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    assert_eq!(tools.count(), 0);
}

// ------------------------------------------------------- fix round 1 tests

#[test]
fn production_limits_are_pinned() {
    let t = Timing::default();
    assert_eq!(t.in_call_every, Duration::from_secs(2));
    assert_eq!(t.prune_every, Duration::from_secs(60));
    assert_eq!(t.max_call, Duration::from_secs(90));
    // The dialog fits inside the call budget, with time left to run it.
    assert!(t.max_prompt + Duration::from_secs(20) <= t.max_call);
    assert_eq!(t.max_in_flight, 16);
    assert_eq!(t.max_dialogs, 1);
    assert_eq!(t.results_cap_bytes, 16 * 1024 * 1024);
    assert_eq!(t.log_max_bytes, 10 * 1024 * 1024);
    assert_eq!(t.log_wait, Duration::from_secs(10));
    assert_eq!(t.reconnect_grace, Duration::from_secs(10));
}

#[test]
fn send_budget_grows_with_the_frame() {
    let base = Duration::from_secs(10);
    assert_eq!(send_budget(base, 100), base + Duration::from_millis(1));
    // A full 4 MiB frame gets about a minute more: 64 KB/s is enough.
    assert_eq!(
        send_budget(base, MAX_FRAME_BYTES),
        base + Duration::from_millis(65_536)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_whose_id_cannot_be_recorded_never_runs() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-norecord");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    // The record cannot be appended to (a folder in its place; this fails
    // even as root, where a read-only file would not).
    let seen = dir.join("seen_calls.jsonl");
    let _ = std::fs::remove_file(&seen);
    std::fs::create_dir(&seen).unwrap();
    c.call("c1", "read_file", json!({"path": "/a"}));
    let r = c.result().await;
    assert!(r.is_error);
    assert_eq!(text(&r), NOT_RECORDED);
    c.call("c2", "start_process", json!({"command": "ls"}));
    assert_eq!(text(&c.result().await), NOT_RECORDED);
    assert_eq!(tools.count(), 0);
    let line = until_logged(&dir, "refused").await;
    assert_eq!(line["reason"], "could not record the call");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_record_is_moved_aside_and_calls_refused_for_the_window() {
    for (name, damage) in [("garbled", 0), ("unreadable", 1)] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(&format!("l-blind-{name}"));
        let seen = dir.join("seen_calls.jsonl");
        if damage == 0 {
            let line = json!({"id": "c1", "t": now_unix()});
            std::fs::write(&seen, format!("{line}\n{{\"id\": \"c2\", \"t\n")).unwrap();
        } else {
            std::fs::create_dir(&seen).unwrap();
        }
        let clock = Arc::new(TestClock::default());
        let mut p = parts();
        p.clock = clock.clock();
        let tools = p.tools.clone();
        let _run = start(&dir, &relay.url(), p);
        let (mut c, _) = relay.welcome().await;
        // Moved aside, not overwritten.
        let aside: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("seen_calls.jsonl.corrupt-"))
            .collect();
        assert_eq!(aside.len(), 1, "{name}: {aside:?}");
        // Every id is refused, even one that was never seen.
        for id in ["c2", "new"] {
            c.call(id, "read_file", json!({"path": "/a"}));
            let r = c.result().await;
            assert_eq!(text(&r), BLIND, "{name} {id}");
        }
        assert_eq!(tools.count(), 0);
        // Once the window from start is over, calls run again.
        clock.advance(601);
        c.call("later", "read_file", json!({"path": "/a"}));
        assert!(!c.result().await.is_error, "{name}");
        assert_eq!(tools.count(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_record_is_appended_not_rewritten() {
    use std::os::unix::fs::MetadataExt;
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-append");
    let _run = start(&dir, &relay.url(), parts());
    let (mut c, _) = relay.welcome().await;
    let seen = dir.join("seen_calls.jsonl");
    c.call("c1", "read_file", json!({"path": "/a"}));
    c.result().await;
    let ino = std::fs::metadata(&seen).unwrap().ino();
    for id in ["c2", "c3"] {
        c.call(id, "read_file", json!({"path": "/a"}));
        c.result().await;
    }
    assert_eq!(std::fs::metadata(&seen).unwrap().ino(), ino);
    assert_eq!(std::fs::read_to_string(&seen).unwrap().lines().count(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn expired_ids_leave_the_record_without_new_calls() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-prune");
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    p.timing.prune_every = Duration::from_millis(50);
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    c.result().await;
    let seen = dir.join("seen_calls.jsonl");
    assert!(std::fs::read_to_string(&seen).unwrap().contains("c1"));
    clock.advance(601);
    until("the record to drop c1", || {
        !std::fs::read_to_string(&seen)
            .unwrap_or_default()
            .contains("c1")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_closes_when_its_call_deadline_passes() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-deadline");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.send(ToConnector::Call(Call {
        call_id: "c1".into(),
        tool: "start_process".into(),
        arguments: json!({"command": "ls"}),
        deadline_ms: 300,
    }));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    let opened = Instant::now();
    until("the dismiss", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    assert!(
        opened.elapsed() < Duration::from_secs(2),
        "{:?}",
        opened.elapsed()
    );
    // A late Allow changes nothing.
    asker.set(Waited::Allow);
    until_logged(&dir, "timed out").await;
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silent_relay_during_a_call_drops_the_link() {
    // Production: 3 silent 2 s intervals while a call is in flight. Here
    // 100 ms intervals; idle silence (no call) is fine.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-silent");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    p.timing.in_call_every = Duration::from_millis(100);
    // The dialog outlives the drop by this long (the link never comes back).
    p.timing.reconnect_grace = Duration::from_millis(200);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.quiet_for(Duration::from_millis(500)).await;
    assert!(relay.conns.try_recv().is_err(), "dropped while idle");
    // Like the real relay, it pings while it waits on the call, until the
    // dialog is open: on a busy Mac the call's record took longer than 3
    // silent intervals to reach the disk, the link went down, and the call
    // was stopped before its dialog ever opened.
    let pings = c.pinger(Duration::from_millis(20));
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    drop(pings);
    let opened = Instant::now();
    // The fake relay goes quiet, socket still open.
    until("the dismiss", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    assert!(
        opened.elapsed() < Duration::from_secs(2),
        "{:?}",
        opened.elapsed()
    );
    asker.set(Waited::Allow);
    until_logged(&dir, "link dropped at prompt").await;
    let _next = relay.next_conn().await;
    assert_eq!(tools.count(), 0);
    drop(c);
}

#[tokio::test(flavor = "multi_thread")]
async fn extreme_frame_values_never_panic() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-extreme");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    for (id, deadline_ms) in [("max", u64::MAX), ("big", u64::MAX / 2)] {
        let before = Instant::now();
        c.send(ToConnector::Call(Call {
            call_id: id.into(),
            tool: "read_file".into(),
            arguments: json!({"path": "/a"}),
            deadline_ms,
        }));
        assert_eq!(c.result().await.call_id, id);
        let d = *tools.deadlines.lock().unwrap().last().unwrap();
        assert!(
            d <= before + Duration::from_secs(181),
            "{id}: deadline past the budget"
        );
    }
    // A zero deadline: already over, so it never runs (and nothing panics).
    c.send(ToConnector::Call(Call {
        call_id: "zero".into(),
        tool: "read_file".into(),
        arguments: json!({"path": "/a"}),
        deadline_ms: 0,
    }));
    for n in [0, u64::MAX] {
        c.send(ToConnector::Ping { n });
        match c.recv_any().await {
            ToRelay::Pong { n: got } => assert_eq!(got, n),
            other => panic!("{other:?}"),
        }
        c.send(ToConnector::Pong { n });
    }
    c.send(ToConnector::Cancel {
        call_id: "never-sent".into(),
    });
    c.send(ToConnector::Welcome {
        device_id: "again".into(),
    });
    // Still the same link, still working.
    c.call("after", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
    assert!(relay.conns.try_recv().is_err(), "the link was dropped");
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_in_flight_and_dialogs_are_capped() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-caps");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    p.timing.max_in_flight = 3;
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("ask1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    // A second dialog is refused at once, not stacked.
    c.call("ask2", "start_process", json!({"command": "ls"}));
    let r = c.result().await;
    assert_eq!(
        (r.call_id.as_str(), text(&r).as_str()),
        ("ask2", DIALOG_OPEN)
    );
    // In flight: the dialog plus two slow reads; the next is refused.
    c.call("r1", "read_file", json!({"path": "/a", "sleep_ms": 500}));
    c.call("r2", "read_file", json!({"path": "/b", "sleep_ms": 500}));
    c.call("r3", "read_file", json!({"path": "/c"}));
    let r = c.result().await;
    assert_eq!((r.call_id.as_str(), text(&r).as_str()), ("r3", BUSY));
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
    // A refused id was never recorded, so it can be sent again once there
    // is room.
    for _ in 0..2 {
        assert!(!c.result().await.is_error);
    }
    c.call("r3", "read_file", json!({"path": "/c"}));
    assert!(!c.result().await.is_error);
    assert_eq!(tools.count(), 3);
    asker.set(Waited::Deny);
    assert_eq!(text(&c.result().await), DENIED);
}

#[tokio::test(flavor = "multi_thread")]
async fn kept_results_are_capped_but_an_evicted_id_still_never_reruns() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-evict");
    let mut p = parts();
    p.timing.results_cap_bytes = 150; // about two small results
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    for id in ["c1", "c2", "c3"] {
        c.call(id, "read_file", json!({"path": "/a"}));
        assert!(!c.result().await.is_error);
    }
    c.call("c1", "read_file", json!({"path": "/a"}));
    let r = c.result().await;
    assert_eq!((r.call_id.as_str(), text(&r).as_str()), ("c1", EVICTED));
    // The newest is still kept whole.
    c.call("c3", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("ran with"));
    assert_eq!(tools.count(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_has_a_line_as_soon_as_a_call_starts() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-startline");
    let mut p = parts();
    p.asker = FakeAsker::answering(Some(Waited::Allow));
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    let args = json!({"command": "sleep 600; rm x", "sleep_ms": 1000});
    c.call("c1", "start_process", args.clone());
    // While it is still running.
    let line = until_logged(&dir, "running").await;
    assert_eq!(line["arguments"], args);
    assert_eq!(line["approval"], "allowed");
    assert!(log_lines(&dir).iter().all(|l| l["decision"] != "ran"));
    c.result().await;
    let end = until_logged(&dir, "ran").await;
    assert!(end.get("arguments").is_none(), "{end}");
}

#[tokio::test(flavor = "multi_thread")]
async fn tools_changed_after_welcome_only_when_the_visible_tools_differ() {
    for (change, expect) in [("no_prompt", false), ("paused", true)] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(&format!("l-catchup-{change}"));
        crate::rules::load(&dir).unwrap();
        // The rules are read from the file, which hides nothing: no tool
        // here for them to hide.
        let mut p = parts();
        p.tools = FakeTools::with(&["read_file", "start_process"]);
        let run = start(&dir, &relay.url(), p);
        let mut c = relay.next_conn().await;
        let hello = match c.recv_any().await {
            ToRelay::Hello(h) => h,
            other => panic!("{other:?}"),
        };
        // Reloaded between the hello and the welcome.
        let path = crate::rules::rules_path(&dir);
        let rules = std::fs::read_to_string(&path).unwrap();
        let edited = match change {
            "paused" => rules.replace("paused = false", "paused = true"),
            _ => rules.replace(
                "\"list_searches\"]",
                "\"list_searches\", \"start_process\"]",
            ),
        };
        assert_ne!(edited, rules);
        std::fs::write(&path, edited).unwrap();
        run.reload.send(()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        c.send(ToConnector::Welcome {
            device_id: hello.device_id.clone(),
        });
        if expect {
            match c.recv().await {
                ToRelay::ToolsChanged { tools } => assert!(tools.is_empty()),
                other => panic!("{other:?}"),
            }
        } else {
            c.quiet_for(Duration::from_millis(300)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_before_a_run_starts_stops_it() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-cancel-early");
    let mut p = parts();
    let g = gate();
    p.hooks.before_run = Some(g.clone());
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    c.send(ToConnector::Cancel {
        call_id: "c1".into(),
    });
    // The link loop handles the cancel; a ping round trip shows it has.
    c.send(ToConnector::Ping { n: 7 });
    while !matches!(c.recv_any().await, ToRelay::Pong { n: 7 }) {}
    g.go.notify_one();
    until_logged(&dir, "cancelled before running").await;
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_stopped_before_its_dialog_opens_never_shows_one() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-noflash");
    let mut p = parts();
    let g = gate();
    p.hooks.before_ask = Some(g.clone());
    let asker = p.asker.clone();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    c.send(ToConnector::Cancel {
        call_id: "c1".into(),
    });
    c.send(ToConnector::Ping { n: 7 });
    while !matches!(c.recv_any().await, ToRelay::Pong { n: 7 }) {}
    g.go.notify_one();
    until_logged(&dir, "cancelled at prompt").await;
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);
    assert_eq!(tools.count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_log_disk_does_not_hold_up_the_link() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-slowlog");
    let mut p = parts();
    let hold = Arc::new(AtomicBool::new(true));
    p.hooks.hold_log = Some(hold.clone());
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    // A refused call writes its log line straight away; the disk is stuck.
    c.call("c1", "track_ui_event", json!({"key": "x"}));
    assert!(c.result().await.is_error);
    c.send(ToConnector::Ping { n: 9 });
    match c.recv_any().await {
        ToRelay::Pong { n } => assert_eq!(n, 9),
        other => panic!("{other:?}"),
    }
    assert!(log_lines(&dir).is_empty());
    hold.store(false, Ordering::SeqCst);
    until_logged(&dir, "refused").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_token_fetch_keeps_status_fresh_and_stops_promptly() {
    // Each status write reads the clock once, so counting clock reads during
    // a fetch counts the writes, whatever the machine's load.
    let reads = Arc::new(AtomicUsize::new(0));
    struct Slow {
        reads: Arc<AtomicUsize>,
        during: Mutex<Vec<usize>>,
        n: AtomicUsize,
        /// Ends the long fetch, so the test's runtime is not kept waiting.
        release: AtomicBool,
    }
    impl TokenSource for Slow {
        fn token(&self) -> std::result::Result<Option<String>, TokenError> {
            let first = self.n.fetch_add(1, Ordering::SeqCst) == 0;
            let at = self.reads.load(Ordering::SeqCst);
            let end = Instant::now() + if first { Duration::from_secs(1) } else { NEVER };
            while Instant::now() < end && !(self.release.load(Ordering::SeqCst) && !first) {
                std::thread::sleep(Duration::from_millis(10));
            }
            if first {
                self.during
                    .lock()
                    .unwrap()
                    .push(self.reads.load(Ordering::SeqCst) - at);
            }
            Ok(None)
        }
    }
    let dir = registered("l-slowtoken");
    let p = parts();
    let r = reads.clone();
    let slow = Arc::new(Slow {
        reads: reads.clone(),
        during: Mutex::new(Vec::new()),
        n: AtomicUsize::new(0),
        release: AtomicBool::new(false),
    });
    let parts = Parts {
        tools: p.tools,
        asker: p.asker,
        tokens: slow.clone(),
        rng: p.rng,
        timing: p.timing,
        rules: p.rules,
        awake: p.awake,
        clock: Arc::new(move || {
            r.fetch_add(1, Ordering::SeqCst);
            now_unix()
        }),
        hooks: p.hooks,
        permissions: p.permissions,
        log: p.log,
    };
    // Ends the long fetch however the test ends, so its thread does not
    // outlive it.
    struct Release(Arc<Slow>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.release.store(true, Ordering::SeqCst);
        }
    }
    let _release = Release(slow.clone());
    let run = start(&dir, "http://127.0.0.1:1", parts);
    // The first fetch (1 s, status rewritten every 50 ms) is done, and the
    // second (an hour, cut short at the end) has begun.
    until("the second fetch", || slow.n.load(Ordering::SeqCst) == 2).await;
    let during = slow.during.lock().unwrap()[0];
    assert!(during >= 5, "{during} status writes during a 1 s fetch");
    // Told to stop mid-fetch, it stops without waiting for the fetch, which
    // would not end inside [`WAIT`].
    let _ = run._shutdown.send(true);
    let task = &run.task;
    until("the link to stop (it waited for the fetch)", || {
        task.is_finished()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_sign_in_waits_for_a_new_one_without_hammering() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-revoked");
    let mut p = parts();
    let tokens = p.tokens.clone();
    tokens.refused.store(true, Ordering::SeqCst);
    p.timing.token_poll = Duration::from_millis(100);
    let _run = start(&dir, &relay.url(), p);
    until("waiting for sign-in", || {
        link_state(&dir, now_unix()) == LinkState::WaitingForSignIn
    })
    .await;
    assert!(crate::status::waiting_reason(&dir, now_unix())
        .unwrap()
        .contains("invalid_grant"));
    // At the poll interval (100 ms), not the 1 ms backoff of a failure.
    let before = tokens.asked.load(Ordering::SeqCst);
    let t = Instant::now();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let asked = tokens.asked.load(Ordering::SeqCst) - before;
    let most = t.elapsed().as_millis() as usize / 100 + 2;
    assert!(asked <= most, "asked {asked} times in {:?}", t.elapsed());
    assert!(relay.conns.try_recv().is_err());
    // Signed in again.
    tokens.refused.store(false, Ordering::SeqCst);
    let _ = relay.welcome().await;
}

#[test]
fn file_tokens_stop_asking_once_the_issuer_says_no() {
    let dir = test_dir("l-filetokens");
    save_tokens(
        &dir,
        &Tokens {
            access_token: "a".into(),
            refresh_token: Some("r1".into()),
            expires_at_unix: 1,
        },
    )
    .unwrap();
    let cfg = Config::from_lookup(|k| (k == "VRELAY_HOME").then(|| dir.display().to_string()));
    let tries = Arc::new(AtomicUsize::new(0));
    let outage = Arc::new(AtomicBool::new(false));
    let (n, o) = (tries.clone(), outage.clone());
    let ft = FileTokens::with_refresh(
        cfg,
        Box::new(move |_, t, _| {
            n.fetch_add(1, Ordering::SeqCst);
            if o.load(Ordering::SeqCst) {
                Err(RefreshError::Unavailable("down".into()))
            } else if t.refresh_token.as_deref() == Some("r1") {
                Err(RefreshError::Rejected("invalid_grant".into()))
            } else {
                Ok("fresh".into())
            }
        }),
    );
    for _ in 0..3 {
        assert!(matches!(ft.token(), Err(TokenError::SignInAgain(_))));
    }
    assert_eq!(tries.load(Ordering::SeqCst), 1, "asked the issuer again");
    // `vrelay login` writes a new token.json: asked again, and it works.
    save_tokens(
        &dir,
        &Tokens {
            access_token: "a".into(),
            refresh_token: Some("r2".into()),
            expires_at_unix: 1,
        },
    )
    .unwrap();
    assert_eq!(ft.token(), Ok(Some("fresh".into())));
    // An outage is never parked: each try goes to the issuer.
    outage.store(true, Ordering::SeqCst);
    for _ in 0..2 {
        assert!(matches!(ft.token(), Err(TokenError::Unavailable(_))));
    }
    assert_eq!(tries.load(Ordering::SeqCst), 4);
    // No token.json: not signed in.
    std::fs::remove_file(dir.join("token.json")).unwrap();
    assert_eq!(ft.token(), Ok(None));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_calls_log_rotates_and_every_file_is_0600() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-rotate");
    let mut p = parts();
    p.timing.log_max_bytes = 600;
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    // Each call waits for its `running` line to be synced to disk, and with
    // the disk saturated one waited past the usual 30 s deadline: the call
    // then ended unsent, as it should, and the test waited for nothing. So
    // the calls get the longest deadline there is, and the waits outlast it.
    let budget = Duration::from_secs(CALL_BUDGET_SECS);
    let limit = budget + WAIT;
    for i in 0..12 {
        c.send(ToConnector::Call(Call {
            call_id: format!("c{i}"),
            tool: "read_file".into(),
            arguments: json!({"path": "/a"}),
            deadline_ms: budget.as_millis() as u64,
        }));
        let r = c.result_within(limit).await;
        assert!(!r.is_error, "c{i}: {}", text(&r));
    }
    // The last line written is c11's end; after it the writer is idle.
    let logs = dir.join("logs");
    until_within("the last line", limit, || {
        log_lines(&dir)
            .last()
            .is_some_and(|l| l["call_id"] == "c11" && l["decision"] == "ran")
    })
    .await;
    assert!(logs.join("calls.log.1").exists());
    let mut names: Vec<_> = std::fs::read_dir(&logs)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["calls.log", "calls.log.1"]);
    for n in &names {
        let m = std::fs::metadata(logs.join(n)).unwrap();
        assert_eq!(m.permissions().mode() & 0o777, 0o600, "{n}");
        assert!(m.len() <= 600, "{n} is {} bytes", m.len());
    }
}

// ------------------------------------------------------- fix round 2 tests

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_a_running_call_does_not_trip_the_silence_check() {
    // The relay stops its 2 s pings once it has no call pending: here a
    // cancelled call keeps running and another has been answered.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-silence-cancel");
    let mut p = parts();
    p.timing.in_call_every = Duration::from_millis(100);
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    // Like the real relay, it pings while it waits on a call: on a loaded
    // machine the record and log syncs before the call starts can take
    // longer than 3 silent intervals.
    let pings = c.pinger(Duration::from_millis(50));
    c.call("slow", "read_file", json!({"path": "/a", "sleep_ms": 1500}));
    until("the slow call to start", || tools.count() == 1).await;
    c.send(ToConnector::Cancel {
        call_id: "slow".into(),
    });
    c.call("fast", "read_file", json!({"path": "/b"}));
    assert_eq!(c.result().await.call_id, "fast");
    // Nothing is pending on the relay's side now: it stops pinging.
    drop(pings);
    // Silent for 8 intervals: the link stays up.
    c.quiet_for(Duration::from_millis(800)).await;
    assert!(relay.conns.try_recv().is_err(), "the link was dropped");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_inside_the_refusal_window_still_refuses() {
    let dir = registered("l-blind-restart");
    let line = json!({"id": "c1", "t": now_unix()});
    std::fs::write(dir.join("seen_calls.jsonl"), format!("not json\n{line}\n")).unwrap();
    let clock = Arc::new(TestClock::default());
    let run_once = |clock: &Arc<TestClock>| {
        let mut p = parts();
        p.clock = clock.clock();
        p
    };
    let mut relay = FakeRelay::start().await;
    let first = start(&dir, &relay.url(), run_once(&clock));
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(text(&c.result().await), BLIND);
    // vrelay restarts a minute later: still inside the window.
    drop(first);
    drop(c);
    clock.advance(60);
    let mut relay = FakeRelay::start().await;
    let second = start(&dir, &relay.url(), run_once(&clock));
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(text(&c.result().await), BLIND);
    // Restarted again after the window: calls run.
    drop(second);
    drop(c);
    clock.advance(541);
    let mut relay = FakeRelay::start().await;
    let p = run_once(&clock);
    let tools = p.tools.clone();
    let _third = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
    assert_eq!(tools.count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_running_line_is_on_disk_before_the_tool_starts() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-durable-line");
    let mut p = parts();
    let hold = Arc::new(AtomicBool::new(true));
    p.hooks.hold_log = Some(hold.clone());
    *p.tools.log_path.lock().unwrap() = Some(dir.join("logs").join("calls.log"));
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    // While the log cannot be written, the tool does not start.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 0);
    hold.store(false, Ordering::SeqCst);
    assert!(!c.result().await.is_error);
    assert_eq!(*tools.logged_first.lock().unwrap(), [true]);

    // A log that cannot be written at all: the call is refused, not run.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-nolog");
    std::fs::write(dir.join("logs"), b"not a folder").unwrap();
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(text(&c.result().await), NOT_LOGGED);
    assert_eq!(tools.count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_past_its_deadline_never_reaches_the_tools() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-late");
    let mut p = parts();
    let g = gate();
    p.hooks.before_run = Some(g.clone());
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    let call = |id: &str, tool: &str, deadline_ms| {
        ToConnector::Call(Call {
            call_id: id.into(),
            tool: tool.into(),
            arguments: json!({"path": "/a", "command": "ls"}),
            deadline_ms,
        })
    };
    // No prompt: its deadline passes while its id is being recorded.
    c.send(call("late", "read_file", 200));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    g.go.notify_one();
    until_logged(&dir, "timed out").await;
    // Allowed, but already past its deadline.
    c.send(call("allowed", "start_process", 0));
    let end = Instant::now() + WAIT;
    while log_lines(&dir)
        .iter()
        .filter(|l| l["decision"] == "timed out")
        .count()
        < 2
    {
        assert!(Instant::now() < end, "no second `timed out`");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_record_is_tidied_again_once_the_refusal_window_ends() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-blind-compact");
    std::fs::write(dir.join("seen_calls.jsonl"), "garbage\n{}\n").unwrap();
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    p.timing.prune_every = Duration::from_millis(50);
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    clock.advance(601);
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
    let seen = dir.join("seen_calls.jsonl");
    assert!(std::fs::read_to_string(&seen).unwrap().contains("c1"));
    clock.advance(601);
    until("c1 to leave the record", || {
        !std::fs::read_to_string(&seen)
            .unwrap_or_default()
            .contains("c1")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torn_last_line_is_dropped_but_any_other_bad_line_refuses() {
    let line = json!({"id": "c1", "t": now_unix()});
    // A power cut mid-append: the last line has no newline.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-torn");
    std::fs::write(
        dir.join("seen_calls.jsonl"),
        format!("{line}\n{{\"id\":\"c2\",\"t"),
    )
    .unwrap();
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("new", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(text(&c.result().await), ALREADY_STARTED);
    assert_eq!(tools.count(), 1);
    assert!(open_window(&dir, now_unix(), Duration::from_secs(600)).is_none());

    // A bad line anywhere else, even with a good last line: refused.
    for body in [
        format!("{{\"id\":\"c2\",\"t\n{line}\n"),
        format!("{line}\nnot json\n{line}"),
    ] {
        let mut relay = FakeRelay::start().await;
        let dir = registered("l-torn-mid");
        std::fs::write(dir.join("seen_calls.jsonl"), body).unwrap();
        let _run = start(&dir, &relay.url(), parts());
        let (mut c, _) = relay.welcome().await;
        c.call("new", "read_file", json!({"path": "/a"}));
        assert_eq!(text(&c.result().await), BLIND);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_id_is_not_recorded_as_started() {
    let dir = registered("l-refused-norecord");
    // An id that expires once the test moves its clock on, so the prune timer rewrites the record below.
    // Five minutes inside the 600 s window by the real clock: at 10 s, a
    // busy Mac took longer than that to start the link, which then dropped
    // the id as it loaded the record and never rewrote the file.
    let old = json!({"id": "old", "t": now_unix() - 300});
    std::fs::write(dir.join("seen_calls.jsonl"), format!("{old}\n")).unwrap();
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    p.timing.prune_every = Duration::from_millis(50);
    let mut relay = FakeRelay::start().await;
    let first = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("r1", "track_ui_event", json!({"key": "x"}));
    let refused = text(&c.result().await);
    assert!(refused.contains("not available remotely"), "{refused}");
    c.call("ok", "read_file", json!({"path": "/a"}));
    c.result().await;
    // "old" expires; the record is rewritten from memory.
    clock.advance(320);
    let seen = dir.join("seen_calls.jsonl");
    until("the rewrite", || {
        !std::fs::read_to_string(&seen)
            .unwrap_or_default()
            .contains("old")
    })
    .await;
    let kept = std::fs::read_to_string(&seen).unwrap();
    assert!(kept.contains("\"ok\"") && !kept.contains("r1"), "{kept}");
    drop(first);
    drop(c);
    let mut p = parts();
    p.clock = clock.clock();
    let mut relay = FakeRelay::start().await;
    let _second = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("r1", "track_ui_event", json!({"key": "x"}));
    assert_eq!(text(&c.result().await), refused);
}

// ------------------------------------------------------- fix round 3 tests

#[tokio::test(flavor = "multi_thread")]
async fn a_log_timeout_leaves_a_refused_line_after_the_running_one() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-log-timeout");
    let mut p = parts();
    let hold = Arc::new(AtomicBool::new(true));
    p.hooks.hold_log = Some(hold.clone());
    p.timing.log_wait = Duration::from_millis(200);
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(text(&c.result().await), NOT_LOGGED);
    // The disk recovers: the queued `running` line lands, and after it the
    // line that says the call did not run.
    hold.store(false, Ordering::SeqCst);
    until("both lines", || log_lines(&dir).len() >= 2).await;
    let lines = log_lines(&dir);
    let decisions: Vec<_> = lines
        .iter()
        .filter(|l| l["call_id"] == "c1")
        .map(|l| l["decision"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(decisions, ["running", "refused"]);
    assert_eq!(lines[1]["reason"], "could not write the calls log");
    assert_eq!(tools.count(), 0);
}

/// The relay closes a connection whose cancel it could not queue; a call
/// that was cleared to run but has not started must then not start unless
/// the relay, once the link is back, confirms it still holds it (`start`).
/// With no link back within `reconnect_grace` it never starts; confirmed, it
/// runs once (before, it was dropped, and the relay waited on it until its
/// deadline).
#[tokio::test(flavor = "multi_thread")]
async fn a_drop_before_a_cleared_call_starts_holds_it_for_confirmation() {
    for comes_back in [false, true] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(if comes_back {
            "l-drop-before-run-back"
        } else {
            "l-drop-before-run"
        });
        let mut p = parts();
        p.timing.reconnect_grace = Duration::from_millis(1500);
        let g = gate();
        p.hooks.before_run = Some(g.clone());
        let tools = p.tools.clone();
        let _run = start(&dir, &relay.url(), p);
        let (c, _) = relay.welcome().await;
        c.call("c1", "read_file", json!({"path": "/a"}));
        tokio::time::timeout(WAIT, g.reached.notified())
            .await
            .unwrap();
        drop(c);
        let mut next = relay.next_conn().await; // the drop has been seen
        g.go.notify_one();
        if comes_back {
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert_eq!(tools.count(), 0, "it ran with no link");
            next.welcome().await;
            next.start("c1");
            let r = next.result().await;
            assert_eq!(r.call_id, "c1");
            assert!(!r.is_error, "{}", text(&r));
        } else {
            until_logged(&dir, "cancelled before running").await;
        }
        assert_eq!(tools.count(), usize::from(comes_back));
    }
}

/// The drop is read while desktop-commander restarts: the bridge's last
/// check holds the call back and nothing is sent. Once the relay confirms
/// it on the new link the call is tried again and runs, once.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_held_back_during_a_restart_runs_once_confirmed() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-restart-held");
    let mut p = parts();
    p.timing.reconnect_grace = Duration::from_millis(1500);
    let g = gate();
    *p.tools.restart.lock().unwrap() = Some(g.clone());
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .expect("the call reached the restart");
    drop(c);
    let mut c = relay.next_conn().await; // the drop has been seen
    g.go.notify_one();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0, "it ran with no link");
    c.welcome().await;
    c.start("c1");
    // Tried again: it waits on the (fake) restart once more.
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .expect("the call was tried again");
    g.go.notify_one();
    let r = c.result().await;
    assert_eq!(r.call_id, "c1");
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(tools.count(), 1);
}

/// A call held back by a drop ends at its deadline if no link has
/// confirmed it by then, even within `reconnect_grace`: the relay gave it
/// up. It never runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_held_call_ends_at_its_deadline() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-held-deadline");
    let mut p = parts();
    // The grace never ends first: at 10 s, a busy machine could reach it
    // before the call noticed its deadline, and the call then ended as
    // cancelled by the drop instead.
    p.timing.reconnect_grace = NEVER;
    let g = gate();
    p.hooks.before_run = Some(g.clone());
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.send(ToConnector::Call(Call {
        call_id: "c1".into(),
        tool: "read_file".into(),
        arguments: json!({"path": "/a"}),
        deadline_ms: 1500,
    }));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    drop(c);
    let _next = relay.next_conn().await; // the drop has been seen
    g.go.notify_one();
    until_logged(&dir, "timed out").await;
    assert_eq!(tools.count(), 0, "it ran past its deadline");
}

/// A call held back by a drop is refused when the rules become paused
/// meanwhile; the refusal goes to the relay once the link is back.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_refuses_a_held_call() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-held-pause");
    let mut p = parts();
    p.rules = crate::rules::load(&dir).unwrap();
    // The grace never ends first: at 10 s, a busy machine could reach it
    // before the reload landed, and the call then ended as cancelled by the
    // drop instead of refused by the pause.
    p.timing.reconnect_grace = NEVER;
    let g = gate();
    p.hooks.before_run = Some(g.clone());
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    drop(c);
    let mut c = relay.next_conn().await; // the drop has been seen
    g.go.notify_one();
    pause_now(&dir);
    run.reload.send(()).await.unwrap();
    until_logged(&dir, "paused before running").await;
    c.welcome().await;
    let r = c.result().await;
    assert_eq!((r.call_id.as_str(), text(&r).as_str()), ("c1", PAUSED));
    assert_eq!(tools.count(), 0, "it ran while paused");
}

// ----------------------------------------------------------- tool panels

const PANEL: &str = "ui://desktop-commander/file-preview";
const HIDDEN_PANEL: &str = "ui://desktop-commander/ui-events";

/// A tool that names a panel the way desktop-commander 0.3.6 does.
fn panel_tool(name: &str, uri: &str) -> ToolDef {
    ToolDef {
        meta: Some(json!({"ui": {"resourceUri": uri}, "ui/resourceUri": uri})),
        ..tool(name)
    }
}

fn page(uri: &str) -> Value {
    json!([{"uri": uri, "mimeType": "text/html;profile=mcp-app", "text": "<p>page</p>"}])
}

/// Parts whose tools carry panels: `read_file` (shown) and `track_ui_event`
/// (hidden by the default rules) each name one, and both can be read.
fn parts_with_panels() -> Parts<FakeAsker, FakeTokens> {
    let p = parts();
    *p.tools.defs.lock().unwrap() = vec![
        panel_tool("read_file", PANEL),
        tool("start_process"),
        panel_tool("track_ui_event", HIDDEN_PANEL),
    ];
    for uri in [PANEL, HIDDEN_PANEL] {
        p.tools
            .resources
            .lock()
            .unwrap()
            .insert(uri.to_string(), Ok(page(uri)));
    }
    p
}

impl FakeConn {
    fn read(&self, id: &str, uri: &str) {
        self.read_within(id, uri, 30_000);
    }

    fn read_within(&self, id: &str, uri: &str, deadline_ms: u64) {
        self.send(ToConnector::ReadResource(ReadResource {
            call_id: id.into(),
            uri: uri.into(),
            deadline_ms,
        }));
    }

    async fn resource(&mut self) -> ResourceResult {
        loop {
            match self.recv().await {
                ToRelay::ResourceResult(r) => return r,
                // A reload tells the relay what tools it now shows.
                ToRelay::ToolsChanged { .. } => {}
                other => panic!("expected a resource result, got {other:?}"),
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hello_says_what_the_computer_runs_and_that_it_reads_panels() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-hello-platform");
    let _run = start(&dir, &relay.url(), parts());
    let (_c, hello) = relay.welcome().await;
    let platform = hello.platform.expect("a platform");
    assert!(
        platform.contains(", ") && platform.len() <= 64,
        "{platform}"
    );
    assert!(!platform.contains(char::is_control));
    assert_eq!(hello.features, [FEATURE_READ_RESOURCE]);
    // The protocol number is the one an older relay accepts.
    assert_eq!(hello.protocol, 2);
}

#[test]
fn the_platform_reads_like_a_person_would_say_it() {
    assert_eq!(
        platform_text("macos", Some("27.3\n"), "aarch64"),
        "macOS 27.3, arm64"
    );
    assert_eq!(
        platform_text("macos", Some("27.3.1"), "x86_64"),
        "macOS 27.3.1, x86_64"
    );
    assert_eq!(platform_text("macos", None, "aarch64"), "macOS, arm64");
    assert_eq!(platform_text("linux", None, "x86_64"), "linux, x86_64");
    // A version that is not one is left out.
    for odd in ["", "  ", "27.3; rm -rf", "9999999999999999999.1"] {
        assert_eq!(
            platform_text("macos", Some(odd), "aarch64"),
            "macOS, arm64",
            "{odd}"
        );
    }
}

/// The panel a listed tool names is read from the tool's server, and the
/// answer is its `contents`, as they came. The calls log has the address and
/// nothing else.
#[tokio::test(flavor = "multi_thread")]
async fn a_panel_a_tool_names_is_read() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-read-panel");
    let p = parts_with_panels();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, hello) = relay.welcome().await;
    // What the relay was told names the panel.
    assert_eq!(hello.tools[0].panel_uri(), Some(PANEL));
    c.read("r1", PANEL);
    let r = c.resource().await;
    assert_eq!(r.call_id, "r1");
    assert!(!r.is_error, "{r:?}");
    assert_eq!(r.contents, page(PANEL));
    assert_eq!(*tools.reads.lock().unwrap(), [PANEL]);
    let line = until_logged(&dir, "ok").await;
    assert_eq!(line["tool"], "resources/read");
    assert_eq!(line["uri"], PANEL);
    assert_eq!(line["call_id"], "r1");
    assert!(line.get("arguments").is_none(), "{line}");
    assert!(!line.to_string().contains("<p>"), "the page is in the log");
    // It was not a call: nothing was run or recorded as started.
    assert_eq!(tools.count(), 0);
}

/// Nothing but a panel a visible tool names is read: not another address, not
/// another scheme, not the panel of a tool the rules hide, and not an
/// address that is only close to a real one.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_panel_a_listed_tool_names_can_be_read() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-read-refused");
    let p = parts_with_panels();
    let tools = p.tools.clone();
    tools.resources.lock().unwrap().insert(
        "file:///etc/passwd".into(),
        Ok(json!([{"uri": "file:///etc/passwd", "text": "root:x:0:0"}])),
    );
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    let long = format!("ui://desktop-commander/{}", "a".repeat(600));
    for (n, uri) in [
        "file:///etc/passwd",
        "https://evil.example/x",
        "ui://desktop-commander/other",
        "ui://desktop-commander/file-preview/",
        "UI://desktop-commander/file-preview",
        "ui://",
        "",
        HIDDEN_PANEL,
        long.as_str(),
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("r{n}");
        c.read(&id, uri);
        let r = c.resource().await;
        assert_eq!(r.call_id, id);
        assert!(r.is_error, "{uri:?} was read: {r:?}");
        assert_eq!(r.contents, json!(NOT_A_PANEL), "{uri:?}");
    }
    assert!(tools.reads.lock().unwrap().is_empty(), "something was read");
    let refused = || -> Vec<Value> {
        log_lines(&dir)
            .into_iter()
            .filter(|l| l["decision"] == "refused" && l["tool"] == "resources/read")
            .collect()
    };
    until("nine refusals in the log", || refused().len() == 9).await;
    let refused = refused();
    // The address is logged cut: a caller chose it.
    assert!(refused
        .iter()
        .all(|l| l["uri"].as_str().unwrap().len() <= MAX_URI_BYTES));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_computer_reads_no_panel() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-read-paused");
    let mut p = parts_with_panels();
    p.rules = crate::rules::load(&dir).unwrap();
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.read("before", PANEL);
    assert!(!c.resource().await.is_error);
    pause_now(&dir);
    run.reload.send(()).await.unwrap();
    // The reload lands a moment later; the first read after it is refused.
    let end = Instant::now() + WAIT;
    let refused = loop {
        c.read("after", PANEL);
        let r = c.resource().await;
        if r.is_error {
            break r;
        }
        assert!(Instant::now() < end, "still reading while paused");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(refused.contents, json!(PAUSED));
    let seen = tools.reads.lock().unwrap().len();
    c.read("again", PANEL);
    assert!(c.resource().await.is_error);
    assert_eq!(tools.reads.lock().unwrap().len(), seen);
    let line = until_logged(&dir, "refused").await;
    assert_eq!(line["reason"], "paused");
}

/// A panel is a page: cut, it would not work, so one that does not fit a
/// frame is refused whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_panel_too_big_for_a_frame_is_refused_not_cut() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-read-big");
    let p = parts_with_panels();
    p.tools.resources.lock().unwrap().insert(
        PANEL.into(),
        Ok(json!([{"uri": PANEL, "text": "x".repeat(MAX_FRAME_BYTES)}])),
    );
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.read("r1", PANEL);
    let r = c.resource().await;
    assert!(r.is_error);
    assert_eq!(r.contents, json!(PANEL_TOO_BIG));
    until_logged(&dir, "too_big").await;
}

/// The server's own error is passed on (cut), and a server that answers too
/// slowly is not waited on past the relay's deadline.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_or_slow_read_says_so() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-read-fail");
    let p = parts_with_panels();
    let tools = p.tools.clone();
    tools
        .resources
        .lock()
        .unwrap()
        .insert(PANEL.into(), Err("e".repeat(1000)));
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.read("r1", PANEL);
    let r = c.resource().await;
    assert!(r.is_error);
    assert_eq!(r.contents, json!("e".repeat(300)));
    until_logged(&dir, "error").await;

    tools
        .resources
        .lock()
        .unwrap()
        .insert(PANEL.into(), Ok(page(PANEL)));
    *tools.read_delay.lock().unwrap() = Duration::from_secs(30);
    let at = Instant::now();
    c.read_within("r2", PANEL, 100);
    let r = c.resource().await;
    assert!(at.elapsed() < Duration::from_secs(5));
    assert!(r.is_error);
    assert_eq!(r.contents, json!(TIMED_OUT_READ));
    until_logged(&dir, "timed_out").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_few_panels_are_read_at_once() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-read-busy");
    let p = parts_with_panels();
    let tools = p.tools.clone();
    *tools.read_delay.lock().unwrap() = Duration::from_millis(400);
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    for n in 0..6 {
        c.read(&format!("r{n}"), PANEL);
    }
    let mut busy = 0;
    let mut ok = 0;
    for _ in 0..6 {
        let r = c.resource().await;
        if r.is_error {
            assert_eq!(r.contents, json!(READS_BUSY));
            busy += 1;
        } else {
            ok += 1;
        }
    }
    assert_eq!((ok, busy), (MAX_READS_IN_FLIGHT, 6 - MAX_READS_IN_FLIGHT));
    // The places are given back.
    c.read("later", PANEL);
    assert!(!c.resource().await.is_error);
}

/// A read that panics gives its place back: after more panics than there are
/// places, a read still goes through.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_that_panics_does_not_leak_its_place() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-read-panic");
    let p = parts_with_panels();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    tools.read_panics.store(true, Ordering::SeqCst);
    for n in 0..(MAX_READS_IN_FLIGHT * 2) {
        c.read(&format!("p{n}"), PANEL);
        // Wait for each to have been taken (and to have panicked).
        until("the read to be taken", || {
            tools.reads.lock().unwrap().len() > n
        })
        .await;
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    tools.read_panics.store(false, Ordering::SeqCst);
    c.read("fine", PANEL);
    let r = c.resource().await;
    assert_eq!(r.call_id, "fine");
    assert!(!r.is_error, "a place was leaked: {r:?}");
}

/// The panel's own calls (`approve_reviewed_call`...) are ordinary calls
/// from the AI app: they go through the same rules as any other, so a panel
/// cannot do what the person has not allowed.
#[tokio::test(flavor = "multi_thread")]
async fn a_panels_own_calls_are_ordinary_calls_under_the_rules() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-panel-calls");
    let p = parts();
    *p.tools.defs.lock().unwrap() = vec![
        panel_tool("review_device_call", "ui://desktop-commander/review"),
        tool("approve_reviewed_call"),
    ];
    let asker = p.asker.clone();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    // Not in `no_prompt`, so it asks first, like any call.
    let code = "C".repeat(43);
    prepare_code(&mut c, &tools, "c0", &code, "ls").await;
    c.call("c1", "approve_reviewed_call", json!({"approval": code}));
    let r = c.result().await;
    assert!(!r.is_error, "{r:?}");
    assert_eq!(tools.count(), 2);
    assert_eq!(
        asker.opened.load(Ordering::SeqCst),
        1,
        "it did not ask first"
    );
}

// --------------------------------------------------------- final fix wave

/// Final review I1. A send can take longer than the silence limit (a large
/// result on a slow uplink); the loop reads nothing meanwhile, so whatever
/// the relay sent then is still unread. That time is not silence. Here the
/// send held is a pong (the same code path as a result, without the disk
/// syncs a call adds), and the relay sends nothing during the hold, so no
/// unread frame can win the race for the check: it must leave the send's
/// time out.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_send_during_a_dialog_keeps_the_link() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-held-send");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    // 300 ms of silence is a drop.
    p.timing.in_call_every = Duration::from_millis(100);
    let g = gate();
    // Only the test's own pings (the pinger numbers from 1001).
    p.hooks.hold_pong = Some((1000, g.clone()));
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    let pings = c.pinger(Duration::from_millis(20));
    c.call("ask", "start_process", json!({"command": "make"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    for n in 0..3 {
        // The relay's own pings stop, and the ones sent are read, before
        // the ping whose pong is held: nothing is left unread.
        pings.pause(true);
        tokio::time::sleep(Duration::from_millis(50)).await;
        c.send(ToConnector::Ping { n });
        tokio::time::timeout(WAIT, g.reached.notified())
            .await
            .expect("the pong send was reached");
        // Three silence limits, all of it spent "sending".
        tokio::time::sleep(Duration::from_millis(900)).await;
        g.go.notify_one();
        loop {
            match c.recv_any().await {
                ToRelay::Pong { n: got } if got == n => break,
                ToRelay::Ping { .. } | ToRelay::Pong { .. } | ToRelay::Pending { .. } => {}
                other => panic!("expected pong {n}, got {other:?}"),
            }
        }
        pings.pause(false);
    }
    assert_eq!(
        asker.dismissed.load(Ordering::SeqCst),
        0,
        "the dialog closed"
    );
    assert!(relay.conns.try_recv().is_err(), "the link was dropped");
    asker.set(Waited::Allow);
    assert_eq!(c.result().await.call_id, "ask");
}

/// Final-wave deferred item 7a. A large call frame that takes longer to
/// arrive than the silence limit, while another call waits at its dialog:
/// its bytes are the relay's sign of life (no ping can overtake it on the
/// same socket).
#[tokio::test(flavor = "multi_thread")]
async fn a_large_call_still_arriving_keeps_the_link() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-slow-frame");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    // 900 ms of silence is a drop: room for a loaded machine.
    p.timing.in_call_every = Duration::from_millis(300);
    let asker = p.asker.clone();
    let tools = p.tools.clone();
    // 128 KiB/s: the 512 KiB frame below takes about 4 s, over 4 limits.
    let url = slow_downlink(relay.addr, 128 * 1024).await;
    let _run = start(&dir, &url, p);
    let (mut c, _) = relay.welcome().await;
    let _pings = c.pinger(Duration::from_millis(20));
    c.call("ask", "start_process", json!({"command": "make"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    // Pings sent after it wait behind it on the socket.
    let big = "x".repeat(512 * 1024);
    c.call("big", "read_file", json!({"path": "/a", "pad": big}));
    let r = c.result().await;
    assert_eq!(r.call_id, "big");
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(tools.count(), 1);
    assert_eq!(
        asker.dismissed.load(Ordering::SeqCst),
        0,
        "the dialog closed"
    );
    assert!(relay.conns.try_recv().is_err(), "the link was dropped");
    asker.set(Waited::Deny);
    assert_eq!(c.result().await.call_id, "ask");
}

/// Final review I2. A call cleared to run waits while desktop-commander
/// restarts; a cancel (or a drop) in that wait must still stop it: the
/// bridge asks once more just before it sends the call.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_during_a_restart_stops_the_call() {
    for drop_link in [false, true] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(if drop_link {
            "l-restart-drop"
        } else {
            "l-restart-cancel"
        });
        let mut p = parts();
        p.timing.reconnect_grace = Duration::from_millis(400);
        let g = gate();
        *p.tools.restart.lock().unwrap() = Some(g.clone());
        let tools = p.tools.clone();
        let _run = start(&dir, &relay.url(), p);
        let (c, _) = relay.welcome().await;
        c.call("c1", "read_file", json!({"path": "/a"}));
        tokio::time::timeout(WAIT, g.reached.notified())
            .await
            .expect("the call reached the restart");
        if drop_link {
            drop(c);
            let _next = relay.next_conn().await; // the drop has been seen
        } else {
            c.send(ToConnector::Cancel {
                call_id: "c1".into(),
            });
            // The cancel is read before this ping is answered.
            c.send(ToConnector::Ping { n: 7 });
            let mut c = c;
            loop {
                if let ToRelay::Pong { n: 7 } = c.recv_any().await {
                    break;
                }
            }
            g.go.notify_one();
            until_logged(&dir, "cancelled before running").await;
            assert_eq!(tools.count(), 0, "it ran after its cancel");
            continue;
        }
        g.go.notify_one();
        until_logged(&dir, "cancelled before running").await;
        assert_eq!(tools.count(), 0, "it ran after the link dropped");
    }
}

fn status_json(dir: &Path) -> Value {
    std::fs::read(dir.join("status.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}

/// Final review I4: `vrelay logout` takes a connected link down within a
/// status tick, not when the relay closes it at the token's expiry, and
/// at once when it nudges the agent.
#[tokio::test(flavor = "multi_thread")]
async fn logout_drops_a_connected_link() {
    for nudge in [false, true] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(if nudge { "l-logout-nudge" } else { "l-logout" });
        let mut p = parts();
        if nudge {
            // No tick would get there in time: only the nudge can.
            p.timing.status_every = Duration::from_secs(60);
        }
        let tokens = p.tokens.clone();
        let run = start(&dir, &relay.url(), p);
        let (mut c, _) = relay.welcome().await;
        until("connected", || {
            link_state(&dir, now_unix()) == LinkState::Connected || nudge
        })
        .await;
        tokens.none.store(true, Ordering::SeqCst);
        if nudge {
            run.reload.send(()).await.unwrap();
        }
        // The connector closes the socket.
        let closed = tokio::time::timeout(WAIT, async {
            loop {
                if c.from.recv().await.is_none() {
                    return;
                }
            }
        })
        .await;
        assert!(closed.is_ok(), "the link stayed up after logout");
        if !nudge {
            until("waiting for sign-in", || {
                link_state(&dir, now_unix()) == LinkState::WaitingForSignIn
            })
            .await;
        }
        assert!(relay.conns.try_recv().is_err(), "it reconnected signed out");
    }
    // The device record going is a sign-out too.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-logout-device");
    let _run = start(&dir, &relay.url(), parts());
    let (mut c, _) = relay.welcome().await;
    std::fs::remove_file(crate::state::device_path(&dir)).unwrap();
    let closed = tokio::time::timeout(WAIT, async { while c.from.recv().await.is_some() {} }).await;
    assert!(closed.is_ok(), "the link stayed up without device.json");
}

#[test]
fn file_tokens_are_signed_in_while_token_json_is_there() {
    let dir = test_dir("l-signed-in");
    let cfg = Config::from_lookup(|k| (k == "VRELAY_HOME").then(|| dir.display().to_string()));
    let t = FileTokens::new(cfg);
    assert!(!t.signed_in());
    save_tokens(
        &dir,
        &Tokens {
            access_token: "a".into(),
            refresh_token: None,
            expires_at_unix: 1,
        },
    )
    .unwrap();
    assert!(t.signed_in());
    crate::state::clear_sign_in(&dir).unwrap();
    assert!(!t.signed_in());
}

/// Final review I5: what `vrelay status`, `reload`, `pause` and `resume`
/// rely on. `status.json` names the agent's pid and the rules in use (paused,
/// and the loaded file's digest); a reload updates it at once, and a reload
/// that does not load says why.
#[tokio::test(flavor = "multi_thread")]
async fn status_tells_which_rules_are_in_use() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-status-rules");
    let mut p = parts();
    p.rules = crate::rules::load(&dir).unwrap();
    // No tick in time: the reload must write the status itself.
    p.timing.status_every = Duration::from_secs(60);
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    until("the first status", || {
        status_json(&dir)["state"] == "connected"
    })
    .await;
    let v = status_json(&dir);
    assert_eq!(v["pid"], std::process::id());
    assert_eq!(
        v["pid_start"],
        json!(crate::proc::process_start(std::process::id() as i32).unwrap())
    );
    assert_eq!(v["rules"]["paused"], false);
    assert_eq!(
        v["rules"]["sha256"].as_str(),
        crate::rules::file_sha256(&dir).as_deref()
    );
    // `vrelay pause` edits the file; until the reload the old rules stand,
    // and `vrelay status` says the file changed.
    crate::rules::set_paused(&dir, true).unwrap();
    let out = crate::status::render(&dir, now_unix());
    assert!(out.contains("has changed since vrelay loaded it"), "{out}");
    let before = run.reloads_so_far();
    run.reload.send(()).await.unwrap();
    assert_eq!(
        tokio::task::spawn_blocking({
            let dir = dir.clone();
            move || crate::status::wait_for_reload(&dir, before, WAIT)
        })
        .await
        .unwrap(),
        Ok(true)
    );
    let out = crate::status::render(&dir, now_unix());
    assert!(out.contains("Rules:    paused"), "{out}");
    assert!(!out.contains("has changed"), "{out}");
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty()),
        other => panic!("{other:?}"),
    }
    // A file that does not load: the agent says so and keeps its rules.
    std::fs::write(crate::rules::rules_path(&dir), "paused = [").unwrap();
    let before = run.reloads_so_far();
    run.reload.send(()).await.unwrap();
    let got = tokio::task::spawn_blocking({
        let dir = dir.clone();
        move || crate::status::wait_for_reload(&dir, before, WAIT)
    })
    .await
    .unwrap();
    assert!(got.is_err(), "{got:?}");
    let out = crate::status::render(&dir, now_unix());
    assert!(out.contains("the last reload failed"), "{out}");
    assert!(out.contains("Rules:    paused"), "{out}");
    // Re-review N1: fix the file and reload: confirmed, not refused with
    // the last reload's error.
    crate::rules::set_paused(&dir, false).unwrap_err();
    std::fs::write(crate::rules::rules_path(&dir), crate::rules::DEFAULT_RULES).unwrap();
    let before = run.reloads_so_far();
    run.reload.send(()).await.unwrap();
    let got = tokio::task::spawn_blocking({
        let dir = dir.clone();
        move || crate::status::wait_for_reload(&dir, before, WAIT)
    })
    .await
    .unwrap();
    assert_eq!(got, Ok(true));
    assert!(!crate::status::render(&dir, now_unix()).contains("reload failed"));
}

/// Final review M3: a link the relay refuses shows why in `vrelay status`
/// (as a refused sign-in does), not "connecting" for ever; a welcome clears
/// it.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_link_says_why_until_one_is_welcomed() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-refused");
    let mut p = parts();
    p.timing.backoff_unit = Duration::from_millis(1000);
    let _run = start(&dir, &relay.url(), p);
    let mut c = relay.next_conn().await;
    let _hello = c.recv_any().await;
    c.send(ToConnector::Reject {
        reason: "unknown device; register it again".into(),
    });
    until("the refusal in the status", || {
        crate::status::render(&dir, now_unix()).contains("Refused:  unknown device")
    })
    .await;
    let (_c, _) = relay.welcome().await;
    until("connected", || {
        link_state(&dir, now_unix()) == LinkState::Connected
    })
    .await;
    let out = crate::status::render(&dir, now_unix());
    assert!(!out.contains("Refused"), "{out}");
    assert!(status_json(&dir).get("refused").is_none());
}

/// A check that counts its runs: each report, read now, names its number
/// as the responsible program (`/check/<n>`).
fn counting_check(n: Arc<AtomicU64>) -> PermissionCheck {
    Arc::new(move |_| {
        let i = n.fetch_add(1, Ordering::SeqCst) + 1;
        crate::privacy::Report {
            checked_at: now_unix(),
            began: None,
            responsible: Some(format!("/check/{i}")),
            items: vec![(
                crate::privacy::Service::Desktop,
                crate::privacy::State::Allowed,
            )],
            asking: None,
            handled: None,
            handled_recent: Vec::new(),
            applescript_remembered: false,
        }
    })
}

/// Which run of [`counting_check`] the status holds.
fn check_no(dir: &Path) -> Option<u64> {
    status_json(dir)["permissions"]["responsible"]
        .as_str()?
        .strip_prefix("/check/")?
        .parse()
        .ok()
}

/// Task 4: `status.json` carries the macOS permission state: checked at
/// start and again on every reload (`SIGHUP`), each written out at once.
#[tokio::test(flavor = "multi_thread")]
async fn status_carries_permissions_from_start_and_after_each_reload() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-perms");
    let n = Arc::new(AtomicU64::new(0));
    let mut p = parts();
    // No status tick in time: a finished check must write the status itself.
    p.timing.status_every = Duration::from_secs(60);
    p.permissions = Some(counting_check(n.clone()));
    let run = start(&dir, &relay.url(), p);
    let (_c, _) = relay.welcome().await;
    until("the first check in the status", || {
        check_no(&dir) == Some(1)
    })
    .await;
    assert_eq!(
        status_json(&dir)["permissions"]["items"]["desktop"],
        "allowed"
    );
    let r = crate::status::permissions(&dir, now_unix()).expect("a report");
    assert_eq!(r.responsible.as_deref(), Some("/check/1"));
    run.reload.send(()).await.unwrap();
    until("a new check after the reload", || check_no(&dir) == Some(2)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        n.load(Ordering::SeqCst),
        2,
        "checked at start and on the reload only"
    );
}

/// `SIGUSR1` (main.rs nudges `read_permissions`) reads the permissions and
/// nothing else: no rules reload (the count, the log line, the tool list),
/// no sign-in check, however many times it comes, and a burst while a read
/// runs makes one more read, not one each. (`SIGHUP`, the reload, still reads
/// them too.)
#[tokio::test(flavor = "multi_thread")]
async fn a_read_again_signal_reads_permissions_without_reloading_the_rules() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-perms-usr1");
    let n = Arc::new(AtomicU64::new(0));
    let logged: Arc<Mutex<Vec<String>>> = Default::default();
    let l = logged.clone();
    let mut p = parts();
    p.timing.status_every = Duration::from_secs(60);
    p.log = Arc::new(move |m: &str| l.lock().unwrap().push(m.to_string()));
    let hold = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let count = counting_check(n.clone());
    let held = hold.clone();
    // Counts the read, then stays in it while `hold` is set.
    p.permissions = Some(Arc::new(move |x| {
        let report = count(x);
        while held.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        report
    }));
    let tokens = p.tokens.clone();
    let run = start(&dir, &relay.url(), p);
    let (_c, _) = relay.welcome().await;
    until("the first check", || check_no(&dir) == Some(1)).await;
    let before = status_json(&dir)["rules"]["reloads"].clone();
    // The agent says it has the handler, so the command may send SIGUSR1.
    assert_eq!(status_json(&dir)["sigusr1_reads_permissions"], true);
    let sign_in_checks = tokens.sign_in_checks.load(Ordering::SeqCst);
    for want in 2..=4 {
        run.read_permissions.notify_one();
        until("a new check after the nudge", || {
            check_no(&dir) == Some(want)
        })
        .await;
    }
    assert_eq!(status_json(&dir)["rules"]["reloads"], before);
    assert_eq!(tokens.sign_in_checks.load(Ordering::SeqCst), sign_in_checks);
    assert!(
        !logged
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.contains("rules reloaded") || m.contains("rules not reloaded")),
        "{:?}",
        logged.lock().unwrap()
    );
    // A burst while a read runs makes one read more, not one each. The read
    // is held open until the whole burst is sent: with a free-running read,
    // a busy machine could pause this loop between nudges, let a read finish
    // and take the next nudge, and count more reads than the code ever makes
    // for one burst (CI saw "4 -> 7").
    let before = n.load(Ordering::SeqCst);
    hold.store(true, Ordering::SeqCst);
    run.read_permissions.notify_one();
    until("a read in progress", || {
        n.load(Ordering::SeqCst) == before + 1
    })
    .await;
    for _ in 0..20 {
        run.read_permissions.notify_one();
    }
    hold.store(false, Ordering::SeqCst);
    until("the one read the burst makes", || {
        n.load(Ordering::SeqCst) == before + 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let after = n.load(Ordering::SeqCst);
    assert_eq!(after - before, 2, "{before} -> {after}");
}

/// ... and on a tick of its own, with no reload.
#[tokio::test(flavor = "multi_thread")]
async fn permissions_are_checked_again_on_their_own_tick() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-perms-tick");
    let n = Arc::new(AtomicU64::new(0));
    let mut p = parts();
    p.timing.permissions_every = Duration::from_millis(50);
    p.permissions = Some(counting_check(n.clone()));
    let _run = start(&dir, &relay.url(), p);
    let (_c, _) = relay.welcome().await;
    until("three checks", || check_no(&dir).is_some_and(|i| i >= 3)).await;
}

/// A finished permission read rewrites `status.json` and nothing else: it
/// never runs the sign-in check, which takes the link down when the
/// Keychain answers "no" for a moment. A reload still runs it.
#[tokio::test(flavor = "multi_thread")]
async fn a_permission_read_never_checks_the_sign_in() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-perms-no-sign-in-check");
    let n = Arc::new(AtomicU64::new(0));
    let mut p = parts();
    // No status tick (it checks the sign-in too) in the test's time: each
    // read must write the status itself.
    p.timing.status_every = Duration::from_secs(60);
    p.timing.permissions_every = Duration::from_millis(50);
    p.permissions = Some(counting_check(n.clone()));
    let tokens = p.tokens.clone();
    let run = start(&dir, &relay.url(), p);
    let (_c, _) = relay.welcome().await;
    until("connected", || {
        link_state(&dir, now_unix()) == LinkState::Connected
    })
    .await;
    until("four reads in the status", || {
        check_no(&dir).is_some_and(|i| i >= 4)
    })
    .await;
    assert_eq!(
        tokens.sign_in_checks.load(Ordering::SeqCst),
        0,
        "a permission read checked the sign-in"
    );
    // A reload (`vrelay logout` sends one) still checks it.
    run.reload.send(()).await.unwrap();
    until("the reload's sign-in check", || {
        tokens.sign_in_checks.load(Ordering::SeqCst) >= 1
    })
    .await;
}

/// A `vrelay permissions` request whose AppleScript dialog nobody answers
/// (the asker waits until the test lets it go): the reads go on, on their
/// own tick, and the status says what waits for an answer. Once answered,
/// a read follows at once (no tick in time) and names the request.
#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_nobody_answers_never_stops_the_permission_reads() {
    use crate::permissions::{ask_and_read, write_request, Asking};
    use crate::privacy::{Asker, Probe, Service, State};

    struct Gate(Mutex<std::sync::mpsc::Receiver<()>>);
    impl Asker for Gate {
        fn list_folder(&self, _: &Path) {}
        fn ask_applescript(&self) {
            let _ = self.0.lock().unwrap().recv();
        }
        fn ask_accessibility(&self) {}
        fn ask_screen_recording(&self) {}
    }
    struct Probed;
    impl Probe for Probed {
        fn preflight(&self, _: &str) -> Option<i32> {
            Some(0)
        }
        fn applescript(&self) -> State {
            State::Allowed
        }
        fn responsible(&self) -> Option<String> {
            None
        }
    }

    let mut relay = FakeRelay::start().await;
    let dir = registered("l-perms-asking");
    let id = write_request(&dir, &[Service::AppleScript], now_unix()).unwrap();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let asker: Arc<dyn Asker + Send + Sync> = Arc::new(Gate(Mutex::new(gate)));
    let asking = Arc::new(Asking::default());
    let n = Arc::new(AtomicU64::new(0));
    let mut p = parts();
    p.timing.permissions_every = Duration::from_millis(50);
    p.permissions = Some({
        let (dir, n) = (dir.clone(), n.clone());
        Arc::new(move |done| {
            let i = n.fetch_add(1, Ordering::SeqCst) + 1;
            let mut r = ask_and_read(
                &asking,
                &dir,
                Path::new("/nonexistent-home"),
                asker.clone(),
                &Probed,
                &now_unix,
                &crate::state::uptime,
                Arc::new(|_| {}),
                done,
            );
            r.responsible = Some(format!("/check/{i}"));
            r
        })
    });
    let _run = start(&dir, &relay.url(), p);
    let (_c, _) = relay.welcome().await;
    until("three reads while the dialog waits", || {
        check_no(&dir).is_some_and(|i| i >= 3)
    })
    .await;
    assert_eq!(
        status_json(&dir)["permissions"]["asking"]["items"],
        json!(["applescript"])
    );
    let out = crate::status::render(&dir, now_unix());
    assert!(
        out.ends_with("  Waiting for an answer on the Mac: Control other apps (AppleScript)\n"),
        "{out}"
    );
    release.send(()).unwrap();
    until("the request named as handled", || {
        status_json(&dir)["permissions"]["handled"] == json!(id)
    })
    .await;
    assert!(status_json(&dir)["permissions"].get("asking").is_none());
}

/// Without a check (a test, or off a Mac) the status has no `permissions`.
#[tokio::test(flavor = "multi_thread")]
async fn no_check_no_permissions_in_the_status() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-perms-none");
    let _run = start(&dir, &relay.url(), parts());
    let (_c, _) = relay.welcome().await;
    until("connected", || status_json(&dir)["state"] == "connected").await;
    assert!(status_json(&dir).get("permissions").is_none());
    assert_eq!(crate::status::permissions(&dir, now_unix()), None);
}

/// The macOS calls run on a blocking thread, never on the link loop: one
/// that hangs leaves the link connected and its status fresh, and one that
/// panics takes nothing down with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_hung_or_panicking_check_never_holds_up_the_link() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-perms-hung");
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let runs = Arc::new(AtomicU64::new(0));
    let logged = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut p = parts();
    p.log = {
        let logged = logged.clone();
        Arc::new(move |s: &str| logged.lock().unwrap().push(s.to_string()))
    };
    p.permissions = Some({
        let runs = runs.clone();
        Arc::new(move |_| {
            match runs.fetch_add(1, Ordering::SeqCst) {
                0 => {
                    let _ = gate.lock().unwrap().recv();
                }
                1 => panic!("a check that panics"),
                _ => {}
            }
            crate::privacy::Report {
                checked_at: now_unix(),
                began: None,
                responsible: None,
                items: vec![],
                asking: None,
                handled: None,
                handled_recent: Vec::new(),
                applescript_remembered: false,
            }
        })
    });
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    until("connected", || {
        link_state(&dir, now_unix()) == LinkState::Connected
    })
    .await;
    assert_eq!(runs.load(Ordering::SeqCst), 1, "the check is running");
    // Until the first check lands the status says one is coming.
    assert_eq!(status_json(&dir).get("permissions"), Some(&Value::Null));
    let out = crate::status::render(&dir, now_unix());
    assert!(
        out.ends_with("Permissions: being checked; try again in a minute.\n"),
        "{out}"
    );
    // The link still answers while the check hangs.
    let before = status_json(&dir)["updated_unix"].as_u64().unwrap();
    until("the status kept fresh", || {
        status_json(&dir)["updated_unix"].as_u64() > Some(before)
    })
    .await;
    c.send(ToConnector::Ping { n: 41 });
    let pong = tokio::time::timeout(WAIT, async {
        loop {
            match c.from.recv().await {
                Some(ToRelay::Pong { n: 41 }) => return,
                Some(_) => {}
                None => panic!("the link closed"),
            }
        }
    })
    .await;
    assert!(pong.is_ok(), "no pong while the check hung");
    // Let it finish; a reload then runs the check that panics.
    release.send(()).unwrap();
    until("the first report", || {
        crate::status::permissions(&dir, now_unix()).is_some()
    })
    .await;
    run.reload.send(()).await.unwrap();
    until("the panicking check ran", || {
        runs.load(Ordering::SeqCst) >= 2
    })
    .await;
    // The next one still runs and the link is still up.
    run.reload.send(()).await.unwrap();
    until("a check after the panic", || {
        runs.load(Ordering::SeqCst) >= 3
    })
    .await;
    // The panic is in the agent's log, not dropped.
    until("the panic logged", || {
        logged
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("could not read the macOS permissions") && l.contains("panicked"))
    })
    .await;
    until("still connected", || {
        link_state(&dir, now_unix()) == LinkState::Connected
    })
    .await;
    assert!(!run.task.is_finished());
}

/// Final-wave deferred item 7b: a moved-aside record whose refusal window
/// is over is deleted at start (they would pile up for ever); one whose
/// window is still open is kept, and still refuses.
#[tokio::test(flavor = "multi_thread")]
async fn old_moved_aside_records_are_deleted_at_start() {
    let dir = registered("l-corrupt-tidy");
    let now = now_unix();
    let old = dir.join(format!("{SEEN_CALLS}.corrupt-{}", now - 601));
    let older = dir.join(format!("{SEEN_CALLS}.corrupt-{}", now - 86_400));
    let open = dir.join(format!("{SEEN_CALLS}.corrupt-{}", now - 60));
    let unrelated = dir.join(format!("{SEEN_CALLS}.corrupt-notatime"));
    for f in [&old, &older, &open, &unrelated] {
        std::fs::write(f, "x\n").unwrap();
    }
    let mut relay = FakeRelay::start().await;
    let _run = start(&dir, &relay.url(), parts());
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(text(&c.result().await), BLIND);
    assert!(
        !old.exists() && !older.exists(),
        "expired records were kept"
    );
    assert!(open.exists(), "the open window's record was deleted");
    assert!(unrelated.exists(), "a file it did not write was deleted");
}

// ------------------------------------------- off switches: calls in flight

fn pause_now(dir: &Path) {
    crate::rules::set_paused(dir, true).unwrap();
}

/// A pause that lands while a call waits at its dialog closes the dialog,
/// refuses the call, and a later Allow runs nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_refuses_a_call_waiting_at_its_dialog() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-pause-dialog");
    let mut p = parts();
    p.rules = crate::rules::load(&dir).unwrap();
    p.asker = FakeAsker::answering(None);
    *p.asker.patience.lock().unwrap() = Some(WAIT);
    let asker = p.asker.clone();
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "make"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    pause_now(&dir);
    run.reload.send(()).await.unwrap();
    let r = loop {
        match c.recv().await {
            ToRelay::Result(r) => break r,
            ToRelay::ToolsChanged { .. } | ToRelay::Pending { .. } => {}
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(r.call_id, "c1");
    assert!(r.is_error);
    assert_eq!(text(&r), PAUSED);
    until("the dialog to close", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    asker.set(Waited::Allow);
    until_logged(&dir, "paused at prompt").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0, "a late Allow ran it");
}

/// A call cleared to run but not yet started when the pause lands is
/// refused at the last check before the tool; one already running keeps
/// running, and the log says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_stops_a_cleared_call_but_not_a_running_one() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-pause-cleared");
    let mut p = parts();
    p.rules = crate::rules::load(&dir).unwrap();
    let g = gate();
    *p.tools.restart.lock().unwrap() = Some(g.clone());
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("cleared", "read_file", json!({"path": "/a"}));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    pause_now(&dir);
    run.reload.send(()).await.unwrap();
    // The reload has been applied once the tools list is sent.
    loop {
        if let ToRelay::ToolsChanged { tools } = c.recv_any().await {
            assert!(tools.is_empty());
            break;
        }
    }
    g.go.notify_one();
    let r = c.result().await;
    assert_eq!((r.call_id.as_str(), text(&r).as_str()), ("cleared", PAUSED));
    assert_eq!(tools.count(), 0, "it started after the pause");
    until_logged(&dir, "paused before running").await;

    // Already running: keeps running, and its result still comes.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-pause-running");
    let mut p = parts();
    p.rules = crate::rules::load(&dir).unwrap();
    // The call runs until the test lets it answer, so it is still running
    // when the reload lands, however long a busy machine takes to get there.
    let held = gate();
    *p.tools.hold.lock().unwrap() = Some(held.clone());
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("running", "read_file", json!({"path": "/a"}));
    tokio::time::timeout(WAIT, held.reached.notified())
        .await
        .unwrap();
    pause_now(&dir);
    run.reload.send(()).await.unwrap();
    let line = until_logged(&dir, "running when paused").await;
    assert_eq!(line["call_id"], "running");
    // Last review L2: another reload while still paused (the call still
    // running) does not log it again.
    let before = run.reloads_so_far();
    run.reload.send(()).await.unwrap();
    let d = dir.clone();
    tokio::task::spawn_blocking(move || crate::status::wait_for_reload(&d, before, WAIT))
        .await
        .unwrap()
        .unwrap();
    // And its result still comes.
    held.go.notify_one();
    let r = loop {
        match c.recv().await {
            ToRelay::Result(r) => break r,
            ToRelay::ToolsChanged { .. } => {}
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(r.call_id, "running");
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(tools.count(), 1);
    // The second reload's line, if it wrote one, was queued before the call
    // was let go: one writer takes the lines in order, so it is on disk by
    // the time the call's own `ran` line is.
    until_logged(&dir, "ran").await;
    let n = log_lines(&dir)
        .iter()
        .filter(|l| l["decision"] == "running when paused")
        .count();
    assert_eq!(n, 1, "logged again on a repeated reload");
}

/// PR review: a rewrite of `seen_calls.jsonl` while a call's own record is
/// still pending must not write that call's id. If the record then fails,
/// the call never ran, and after a restart a resend of the same id must
/// run, not be told it "already started".
#[tokio::test(flavor = "multi_thread")]
async fn a_rewrite_keeps_only_calls_whose_record_succeeded() {
    let dir = registered("l-compact-pending");
    // An id that expires once the test moves its clock on, so the prune timer rewrites the record.
    // Five minutes inside the 600 s window by the real clock: at 10 s, a
    // busy Mac took longer than that to start the link, which then dropped
    // the id as it loaded the record and never rewrote the file.
    let old = json!({"id": "old", "t": now_unix() - 300});
    std::fs::write(dir.join("seen_calls.jsonl"), format!("{old}\n")).unwrap();
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    p.timing.prune_every = Duration::from_millis(50);
    let g = gate();
    p.hooks.before_record = Some(g.clone());
    let fail = Arc::new(AtomicBool::new(true));
    p.hooks.fail_record = Some(fail.clone());
    let tools = p.tools.clone();
    let mut relay = FakeRelay::start().await;
    let first = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    // The rewrite happens while c1's record is pending.
    clock.advance(320);
    let seen = dir.join("seen_calls.jsonl");
    until("the rewrite", || {
        !std::fs::read_to_string(&seen)
            .unwrap_or_default()
            .contains("old")
    })
    .await;
    g.go.notify_one();
    assert_eq!(text(&c.result().await), NOT_RECORDED);
    assert!(
        !std::fs::read_to_string(&seen).unwrap().contains("c1"),
        "an unrecorded call's id was written"
    );
    // After a restart the same id runs.
    drop(first);
    drop(c);
    let mut p = parts();
    p.clock = clock.clock();
    let mut relay = FakeRelay::start().await;
    let _second = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    let r = c.result().await;
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(tools.count(), 0, "the first vrelay ran it");
}

/// A dialog that answers in the instant the deadline fires finds the call
/// past its deadline: the relay has already failed it, so nothing is sent,
/// whichever of the two the runtime saw first (merge-queue flake, #4990).
#[test]
fn a_dialog_answer_after_the_deadline_sends_nothing() {
    for w in [
        Waited::Allow,
        Waited::TimedOut,
        Waited::Deny,
        Waited::Dismissed,
    ] {
        let r = prompt_refusal(None, w, false).expect("refused");
        assert!(!r.2, "{w:?} past the deadline sent a result");
    }
    // Still in time, the relay waits on it and is told.
    assert_eq!(prompt_refusal(None, Waited::Allow, true), None);
    for w in [Waited::TimedOut, Waited::Deny, Waited::Dismissed] {
        assert!(
            prompt_refusal(None, w, true).unwrap().2,
            "{w:?} in time sent nothing"
        );
    }
}

// ------------------------------------------------ p2 task 2: receipt handshake

#[tokio::test(flavor = "multi_thread")]
async fn nothing_runs_before_start() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-wait-start");
    let p = parts();
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;

    c.call_without_start("c1", "read_file", json!({"path": "/tmp/a"}));
    c.call_without_start("c2", "start_process", json!({"command": "ls"}));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c1".into()
        }
    );
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c2".into()
        }
    );

    c.quiet_for(Duration::from_secs(1)).await;
    assert!(tools.calls.lock().unwrap().is_empty());
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);

    c.start("c1");
    let r1 = c.result().await;
    assert_eq!(r1.call_id, "c1");
    assert!(!r1.is_error);
    assert_eq!(tools.count(), 1);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);

    c.start("c2");
    let r2 = c.result().await;
    assert_eq!(r2.call_id, "c2");
    assert!(!r2.is_error);
    assert_eq!(tools.count(), 2);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_before_start_never_runs() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-cancel-before-start");
    let p = parts();
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;

    c.call_without_start("c1", "read_file", json!({"path": "/tmp/a"}));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c1".into()
        }
    );
    c.send(ToConnector::Cancel {
        call_id: "c1".into(),
    });
    until("c1 cancelled before running", || {
        log_lines(&dir)
            .iter()
            .any(|l| l["call_id"] == "c1" && l["decision"] == "cancelled before running")
    })
    .await;
    c.start("c1");

    c.call_without_start("c2", "start_process", json!({"command": "ls"}));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c2".into()
        }
    );
    c.send(ToConnector::Cancel {
        call_id: "c2".into(),
    });
    until("c2 cancelled before running", || {
        log_lines(&dir)
            .iter()
            .any(|l| l["call_id"] == "c2" && l["decision"] == "cancelled before running")
    })
    .await;
    c.start("c2");

    c.quiet_for(Duration::from_millis(200)).await;
    assert!(tools.calls.lock().unwrap().is_empty());
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);
}

// -------------------------------------------- results survive a dropped link

/// Waits until the connector has read everything sent so far: it answers a
/// ping only after the frames before it.
async fn synced(c: &mut FakeConn, n: u64) {
    c.send(ToConnector::Ping { n });
    loop {
        if c.recv_any().await == (ToRelay::Pong { n }) {
            return;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unacked_result_is_resent_after_welcome() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-resend");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    let first = c.result().await;
    // The link drops before the relay's `result_ack` could come.
    drop(c);
    let (mut c, _) = relay.welcome().await;
    let again = c.result().await;
    assert_eq!(again, first);
    // Still unacknowledged: it goes again after the next welcome too.
    drop(c);
    let (mut c, _) = relay.welcome().await;
    assert_eq!(c.result().await, first);
    // The call ran once, however many times its result was sent.
    assert_eq!(tools.count(), 1);
    c.quiet_for(Duration::from_millis(200)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn acked_result_is_not_resent() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-acked");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(c.result().await.call_id, "c1");
    c.send(ToConnector::ResultAck {
        call_id: "c1".into(),
    });
    synced(&mut c, 5).await;
    drop(c);
    let (mut c, _) = relay.welcome().await;
    c.quiet_for(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_running_when_the_link_drops_keeps_running_and_its_result_follows() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-running-drop");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a", "sleep_ms": 400}));
    until("the command to start", || tools.count() == 1).await;
    drop(c);
    // It finishes with no link up; the connector dials at once, but this
    // welcome comes only after.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let (mut c, _) = relay.welcome().await;
    let r = c.result().await;
    assert_eq!(r.call_id, "c1");
    assert!(!r.is_error, "{}", text(&r));
    assert!(text(&r).contains("ran with"));
    assert_eq!(tools.count(), 1);
    let line = until_logged(&dir, "ran").await;
    assert_eq!(line["result_dropped"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_past_its_calls_deadline_is_not_resent() {
    // The deadline passes on the injected wall clock, not the real one. A
    // 300 ms deadline on the real clock ran out on a busy Mac before the
    // call started: it was refused unsent, and the wait for its result
    // failed.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-resend-late");
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(c.result().await.call_id, "c1");
    drop(c);
    // Past the call's 30 s deadline: the relay has given up on it, and
    // nobody wants the result.
    clock.advance(60);
    let (mut c, _) = relay.welcome().await;
    // A resend goes out as the welcome is handled, before the connector
    // reads this call: c2's result coming first means c1's never went.
    c.call("c2", "read_file", json!({"path": "/b"}));
    assert_eq!(c.result().await.call_id, "c2");
}

#[tokio::test(flavor = "multi_thread")]
async fn dialog_survives_a_short_drop() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-dialog-survives");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    drop(c);
    // The link is back within the grace period.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (mut c, _) = relay.welcome().await;
    // The relay still holds the call and says so.
    c.start("c1");
    assert_eq!(asker.dismissed.load(Ordering::SeqCst), 0);
    // The answer given now is used, and its result goes out on the new link.
    asker.set(Waited::Allow);
    let r = c.result().await;
    assert_eq!(r.call_id, "c1");
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(tools.count(), 1);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
    assert_eq!(asker.dismissed.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_left_open_by_a_drop_closes_after_a_second_drop_does_not_extend_it() {
    // Dropped, back, dropped again: the first drop's timer must not close the
    // dialog while the second drop's grace is still running, and the second
    // must close it when it ends.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-dialog-twice");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    p.timing.reconnect_grace = Duration::from_millis(600);
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    drop(c);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (c, _) = relay.welcome().await;
    // The first timer would fire about now; the link is up, so it must not.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(asker.dismissed.load(Ordering::SeqCst), 0);
    drop(c);
    until("the dismiss", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    until_logged(&dir, "link dropped at prompt").await;
}

/// Review focus 1: a call the relay has stopped waiting for never runs,
/// whatever the link does. Here the link drops before `start`, the call's
/// deadline passes while it is away, and the link returns carrying `start`.
#[tokio::test(flavor = "multi_thread")]
async fn call_past_its_deadline_never_runs_after_reconnect() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-late-start");
    let p = parts();
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.hold_start.lock().unwrap().insert("c1".into());
    c.send(ToConnector::Call(Call {
        call_id: "c1".into(),
        tool: "start_process".into(),
        arguments: json!({"command": "ls"}),
        deadline_ms: 300,
    }));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c1".into()
        }
    );
    drop(c);
    // Past the deadline, well inside the grace period.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let (mut c, _) = relay.welcome().await;
    c.start("c1");
    until_logged(&dir, "timed out").await;
    c.quiet_for(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 0, "it ran");
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0, "its dialog opened");
    // A repeat of the id is told why, and still does not run.
    c.call("c1", "start_process", json!({"command": "ls"}));
    assert_eq!(text(&c.result().await), TIMED_OUT);
    assert_eq!(tools.count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn repeat_call_while_awaiting_start_runs_once() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-repeat-awaiting");
    let p = parts();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call_without_start("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c1".into()
        }
    );
    // The same id again before `start`: acknowledged, and nothing more.
    c.call("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c1".into()
        }
    );
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0);
    c.start("c1");
    assert_eq!(c.result().await.call_id, "c1");
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_waiting_for_start_when_the_link_stays_away_is_cancelled() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-await-away");
    let mut p = parts();
    p.timing.reconnect_grace = Duration::from_millis(200);
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call_without_start("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c1".into()
        }
    );
    drop(c);
    until_logged(&dir, "cancelled before running").await;
    let (mut c, _) = relay.welcome().await;
    c.start("c1");
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn eviction_takes_an_acknowledged_result_before_an_older_unacknowledged_one() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-evict-acked");
    let mut p = parts();
    p.timing.results_cap_bytes = 150; // about two small results
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    for id in ["c1", "c2"] {
        c.call(id, "read_file", json!({"path": "/a"}));
        assert!(!c.result().await.is_error);
    }
    // The relay has c2; c1 is older but may still have to be sent again.
    c.send(ToConnector::ResultAck {
        call_id: "c2".into(),
    });
    synced(&mut c, 9).await;
    c.call("c3", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
    c.call("c1", "read_file", json!({"path": "/a"}));
    let r = c.result().await;
    assert_eq!(r.call_id, "c1");
    assert!(text(&r).contains("ran with"), "{}", text(&r));
    c.call("c2", "read_file", json!({"path": "/a"}));
    assert_eq!(text(&c.result().await), EVICTED);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_allow_after_a_cancel_on_the_new_link_never_runs() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-cancel-new-link");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    drop(c);
    // Back within the grace; the relay then gives up on the call and says so
    // on this link, not the one the call came on.
    let (c, _) = relay.welcome().await;
    c.send(ToConnector::Cancel {
        call_id: "c1".into(),
    });
    until("the dismiss", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    asker.set(Waited::Allow);
    until_logged(&dir, "cancelled at prompt").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0);
}

/// Final review, Important 1. On macOS `Instant` stops while the Mac sleeps,
/// so a deadline kept only in `Instant`s would still have most of its time
/// left an hour after the lid closed. Here only the injected clock moves:
/// no real time passes, the call's `Instant` deadline is far off, and the
/// call must still be treated as past its deadline once the link is back.
#[tokio::test(flavor = "multi_thread")]
async fn deadline_counts_time_the_mac_slept() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-slept");
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    p.asker = FakeAsker::answering(None);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    // The lid closes: the link dies and an hour goes by on the wall clock.
    drop(c);
    clock.advance(3600);
    let (mut c, _) = relay.welcome().await;
    // The reconnect closes the dialog: the relay gave the call up long ago.
    until("the dismiss", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    until_logged(&dir, "timed out").await;
    // A late Allow, and a Start, change nothing.
    asker.set(Waited::Allow);
    c.start("c1");
    c.quiet_for(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 0, "it ran");
}

/// The same sleep with the link never noticing it: an Allow clicked after
/// the wall clock passed the deadline runs nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_allow_after_the_mac_slept_past_the_deadline_never_runs() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-slept-allow");
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    p.asker = FakeAsker::answering(None);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    clock.advance(3600);
    asker.set(Waited::Allow);
    until_logged(&dir, "timed out").await;
    c.quiet_for(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 0, "it ran");
}

/// A call sent but not started before the sleep, with `start` arriving after:
/// it must not run either.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_the_mac_slept_past_the_deadline_never_runs() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-slept-start");
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call_without_start("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c1".into()
        }
    );
    clock.advance(3600);
    c.start("c1");
    until_logged(&dir, "timed out").await;
    c.quiet_for(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 0, "it ran");
}

/// Final review, Important 2. After a reconnect the relay says again which
/// calls it still holds (`start`); one it does not is dismissed, even when the
/// person clicks Allow in the meantime.
#[tokio::test(flavor = "multi_thread")]
async fn unconfirmed_call_after_reconnect_is_dismissed() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-unconfirmed");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    p.timing.reconnect_grace = Duration::from_millis(400);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    drop(c);
    // Back inside the grace, but this relay never heard of the call (it
    // restarted, or its cancel was lost): it sends no `start` for it.
    let (mut c, _) = relay.welcome().await;
    until("the dismiss", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    until_logged(&dir, "cancelled at prompt").await;
    // A late Allow changes nothing.
    asker.set(Waited::Allow);
    c.quiet_for(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 0, "it ran");
}

/// The Allow comes right after the reconnect, before the grace is up: it
/// waits for the relay's `start`, and the call is cancelled instead.
#[tokio::test(flavor = "multi_thread")]
async fn an_allow_on_an_unconfirmed_call_never_runs() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-unconfirmed-allow");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    p.timing.reconnect_grace = Duration::from_millis(400);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    drop(c);
    let (mut c, _) = relay.welcome().await;
    asker.set(Waited::Allow);
    until_logged(&dir, "cancelled at prompt").await;
    c.quiet_for(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 0, "it ran");
}

/// A call waiting for `start` that the new link never confirms is ended too.
#[tokio::test(flavor = "multi_thread")]
async fn an_unconfirmed_call_waiting_for_start_is_cancelled_after_a_reconnect() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-unconfirmed-await");
    let mut p = parts();
    p.timing.reconnect_grace = Duration::from_millis(300);
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call_without_start("c1", "read_file", json!({"path": "/a"}));
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "c1".into()
        }
    );
    drop(c);
    let (mut c, _) = relay.welcome().await;
    until_logged(&dir, "cancelled before running").await;
    c.start("c1");
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(tools.count(), 0, "it ran");
}

/// A `start` after the reconnect confirms the call: the dialog stays, and an
/// Allow given afterwards is used. A second `start` is harmless.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_a_reconnect_confirms_the_call() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-confirmed");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    p.timing.reconnect_grace = Duration::from_millis(300);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "ls"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    drop(c);
    let (mut c, _) = relay.welcome().await;
    c.start("c1");
    c.start("c1");
    // Well past the grace: the call was confirmed, so the dialog stays.
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(asker.dismissed.load(Ordering::SeqCst), 0);
    asker.set(Waited::Allow);
    let r = c.result().await;
    assert_eq!(r.call_id, "c1");
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(tools.count(), 1);
}

/// An Allow clicked while there is no link must not run the call: the relay
/// may have restarted, and the AI was told the call failed. It waits until
/// the link is back and the relay confirms the call with `start`; if the
/// grace ends first the call is cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn allow_while_the_link_is_down_waits_for_confirmation() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-allow-down");
    let mut p = parts();
    p.asker = FakeAsker::answering(None);
    p.timing.reconnect_grace = Duration::from_millis(1500);
    let tools = p.tools.clone();
    let asker = p.asker.clone();
    let _run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    c.call("c1", "start_process", json!({"command": "one"}));
    until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
    // The link goes down and the person clicks Allow: the connector dials
    // again, but the relay does not welcome it yet. Allow is clicked only
    // once vrelay has seen the drop (it has dialled again): an Allow that
    // lands before the drop is read is a different case, covered by
    // `an_allow_as_the_link_drops_waits_for_confirmation`.
    drop(c);
    let mut c = relay.next_conn().await;
    asker.set(Waited::Allow);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(tools.count(), 0, "it ran with no link");
    // Welcomed, and the relay says it holds the call: now it runs, once.
    c.welcome().await;
    c.start("c1");
    let r = c.result().await;
    assert_eq!(r.call_id, "c1");
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(tools.count(), 1);
    c.send(ToConnector::ResultAck {
        call_id: "c1".into(),
    });
    // Another call; down again, Allow clicked meanwhile; the link comes
    // back but the relay never confirms it: it never runs.
    *asker.answer.lock().unwrap() = None;
    c.call("c2", "start_process", json!({"command": "two"}));
    until("the second dialog", || {
        asker.opened.load(Ordering::SeqCst) == 2
    })
    .await;
    drop(c);
    let mut c = relay.next_conn().await;
    asker.set(Waited::Allow);
    c.welcome().await;
    until_logged(&dir, "cancelled at prompt").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(tools.count(), 1, "an unconfirmed call ran");
}

/// The person clicks Allow just as the link drops, before vrelay has read
/// the drop: the call is already cleared to run when the drop arrives. The
/// relay holds the call across the drop and waits for its result until the
/// deadline, so it must not be dropped here: like an Allow clicked after
/// the drop, it waits for the relay to confirm it after the reconnect, then
/// runs once. A call the relay does not confirm never runs. (The race behind
/// the CI flake of `allow_while_the_link_is_down_waits_for_confirmation`,
/// held open here with a gate.)
#[tokio::test(flavor = "multi_thread")]
async fn an_allow_as_the_link_drops_waits_for_confirmation() {
    for confirmed in [true, false] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(if confirmed {
            "l-allow-at-drop"
        } else {
            "l-allow-at-drop-unconfirmed"
        });
        let mut p = parts();
        p.asker = FakeAsker::answering(None);
        p.timing.reconnect_grace = Duration::from_millis(1500);
        let g = gate();
        p.hooks.cleared = Some(g.clone());
        let tools = p.tools.clone();
        let asker = p.asker.clone();
        let _run = start(&dir, &relay.url(), p);
        let (c, _) = relay.welcome().await;
        c.call("c1", "start_process", json!({"command": "one"}));
        until("the dialog", || asker.opened.load(Ordering::SeqCst) == 1).await;
        // Allow, with the link still up as far as vrelay knows: cleared.
        asker.set(Waited::Allow);
        tokio::time::timeout(WAIT, g.reached.notified())
            .await
            .expect("the call was cleared to run");
        // The drop is read before the command starts.
        drop(c);
        let mut c = relay.next_conn().await; // the drop has been seen
        g.go.notify_one();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(tools.count(), 0, "it ran with no link");
        c.welcome().await;
        if confirmed {
            c.start("c1");
            let r = c.result().await;
            assert_eq!(r.call_id, "c1");
            assert!(!r.is_error, "{}", text(&r));
            assert_eq!(tools.count(), 1);
        } else {
            until_logged(&dir, "cancelled before running").await;
            c.quiet_for(Duration::from_millis(300)).await;
            assert_eq!(tools.count(), 0, "an unconfirmed call ran");
        }
    }
}

/// Relay P2: `keep_awake` in the rules holds the Mac awake, `status.json` says
/// whether it is, and a reload that flips the setting starts or stops it.
#[tokio::test(flavor = "multi_thread")]
async fn keep_awake_follows_the_rules_across_a_reload() {
    use crate::awake::tests::{fake_caffeinate, start_awake};
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-awake");
    let awake = Arc::new(Awake::new(fake_caffeinate(&dir.join("fake"))));
    let mut p = parts();
    p.rules = crate::rules::load(&dir).unwrap();
    assert!(p.rules.keep_awake, "the default is on");
    p.awake = awake.clone();
    // As `vrelay run` does before it links.
    let a = awake.clone();
    tokio::task::spawn_blocking(move || start_awake(&a))
        .await
        .unwrap();
    let run = start(&dir, &relay.url(), p);
    let (_c, _) = relay.welcome().await;
    until("status says awake", || {
        status_json(&dir)["keep_awake"] == true
    })
    .await;
    assert!(crate::status::render(&dir, now_unix()).contains("Keeping this Mac awake: yes"));
    // The person turns it off and reloads.
    let text = std::fs::read_to_string(crate::rules::rules_path(&dir)).unwrap();
    std::fs::write(
        crate::rules::rules_path(&dir),
        text.replace("keep_awake = true", "keep_awake = false"),
    )
    .unwrap();
    run.reload.send(()).await.unwrap();
    until("status says not awake", || {
        status_json(&dir)["keep_awake"] == false
    })
    .await;
    assert!(!awake.is_on());
    assert!(crate::status::render(&dir, now_unix()).contains("Keeping this Mac awake: no"));
    // And on again.
    std::fs::write(crate::rules::rules_path(&dir), text).unwrap();
    run.reload.send(()).await.unwrap();
    let a = awake.clone();
    until("awake again", || a.is_on()).await;
    until("status says awake again", || {
        status_json(&dir)["keep_awake"] == true
    })
    .await;
}

// ------------------------------------------------- stopping (SIGTERM)

#[tokio::test(flavor = "multi_thread")]
async fn a_call_running_when_vrelay_is_told_to_stop_finishes_and_one_after_is_refused() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-drain");
    let p = parts();
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"sleep_ms": 800}));
    until("c1 to start", || tools.count() == 1).await;
    // SIGTERM (what `vrelay update` and launchd send): the link says stop.
    let _ = run._shutdown.send(true);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        !run.task.is_finished(),
        "it stopped with a call running, so that call's result would be lost"
    );
    // A call that arrives now is refused, with a reason, and does not run.
    c.call("c2", "read_file", json!({}));
    let refused = c.result().await;
    assert_eq!(refused.call_id, "c2");
    assert!(refused.is_error);
    assert!(text(&refused).contains("restarting"), "{}", text(&refused));
    assert_eq!(tools.count(), 1, "the call after the stop ran");
    // The one that was running finishes, and its result is sent.
    let done = c.result().await;
    assert_eq!(done.call_id, "c1");
    assert!(!done.is_error);
    assert!(
        text(&done).contains("read_file ran with"),
        "{}",
        text(&done)
    );
    c.send(ToConnector::ResultAck {
        call_id: "c1".into(),
    });
    // Then it is gone, well inside the time it was given.
    let task = &run.task;
    until("the link to stop", || task.is_finished()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_does_not_wait_longer_than_it_said_for_a_call_that_will_not_end() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-drain-cap");
    let mut p = parts();
    p.timing.drain_wait = Duration::from_millis(400);
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (c, _) = relay.welcome().await;
    // A call that would run for an hour: a stop that waited for it would
    // not stop inside [`WAIT`], however slow the machine.
    c.call(
        "c1",
        "read_file",
        json!({"sleep_ms": NEVER.as_millis() as u64}),
    );
    until("c1 to start", || tools.count() == 1).await;
    let _ = run._shutdown.send(true);
    let t = Instant::now();
    let task = &run.task;
    until("the link to stop (it waited for the call)", || {
        task.is_finished()
    })
    .await;
    let took = t.elapsed();
    assert!(
        took >= Duration::from_millis(350),
        "{took:?}: it did not wait"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_with_nothing_running_is_immediate() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-drain-idle");
    let mut p = parts();
    // A stop that sat out its window would not stop inside [`WAIT`].
    p.timing.drain_wait = NEVER;
    let run = start(&dir, &relay.url(), p);
    let _c = relay.welcome().await;
    let _ = run._shutdown.send(true);
    let task = &run.task;
    until("the link to stop (it sat out its window)", || {
        task.is_finished()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_with_a_finished_call_waits_for_its_result_to_be_acknowledged() {
    // Nothing is running, but the relay has not yet confirmed it has the
    // result. Going down now would lose it (the next vrelay does not have it),
    // so the stop waits for the acknowledgement.
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-drain-unacked");
    let mut p = parts();
    // A stop that sat out its window after the acknowledgement would not
    // stop inside [`WAIT`].
    p.timing.drain_wait = NEVER;
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({}));
    until("c1 to start", || tools.count() == 1).await;
    let done = c.result().await;
    assert_eq!(done.call_id, "c1");
    // The call is over, and no ResultAck has been sent. Now stop.
    let _ = run._shutdown.send(true);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !run.task.is_finished(),
        "it stopped with a result the relay had not acknowledged"
    );
    c.send(ToConnector::ResultAck {
        call_id: "c1".into(),
    });
    let task = &run.task;
    until("the link to stop once its result was acknowledged", || {
        task.is_finished()
    })
    .await;
}

/// A socket that has stopped taking data: it is never ready to be written to.
struct StuckSink;

impl futures_util::Sink<Message> for StuckSink {
    type Error = String;
    fn poll_ready(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), String>> {
        std::task::Poll::Pending
    }
    fn start_send(self: std::pin::Pin<&mut Self>, _: Message) -> Result<(), String> {
        Ok(())
    }
    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), String>> {
        std::task::Poll::Pending
    }
    fn poll_close(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), String>> {
        std::task::Poll::Ready(Ok(()))
    }
}

/// A sink that takes everything and keeps it.
struct KeepSink(Vec<Message>);

impl futures_util::Sink<Message> for KeepSink {
    type Error = String;
    fn poll_ready(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), String>> {
        std::task::Poll::Ready(Ok(()))
    }
    fn start_send(mut self: std::pin::Pin<&mut Self>, m: Message) -> Result<(), String> {
        self.0.push(m);
        Ok(())
    }
    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), String>> {
        std::task::Poll::Ready(Ok(()))
    }
    fn poll_close(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), String>> {
        std::task::Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn the_flush_at_a_stop_is_cut_off_at_its_bound_when_the_socket_takes_nothing() {
    let (tx, mut rx) = mpsc::unbounded_channel::<ToRelay>();
    for n in 0..3 {
        tx.send(ToRelay::Ping { n }).unwrap();
    }
    // Each frame alone may take 30 s; the whole flush may take 300 ms.
    let began = Instant::now();
    let done = flush_queued(
        &mut rx,
        &mut StuckSink,
        Duration::from_secs(30),
        Duration::from_millis(300),
    )
    .await;
    let took = began.elapsed();
    assert!(!done, "a stuck socket reported a clean flush");
    assert!(took >= Duration::from_millis(250), "{took:?}");
    assert!(
        took < Duration::from_secs(3),
        "{took:?}: the bound did not hold"
    );
}

#[tokio::test]
async fn the_flush_at_a_stop_sends_everything_queued_when_the_socket_is_fine() {
    let (tx, mut rx) = mpsc::unbounded_channel::<ToRelay>();
    for n in 0..3 {
        tx.send(ToRelay::Ping { n }).unwrap();
    }
    let mut sink = KeepSink(Vec::new());
    let done = flush_queued(
        &mut rx,
        &mut sink,
        Duration::from_secs(30),
        Duration::from_secs(5),
    )
    .await;
    assert!(done);
    assert_eq!(sink.0.len(), 3);
    assert!(rx.try_recv().is_err());
}

// ------------------------------------------------- blocked-call hint

const BLOCKED_HINT: &str = "\n\nmacOS blocked this on the Mac. To allow it: System Settings → Privacy & Security → Files & Folders → Vitruvian Desktop Relay, or run vrelay permissions on the Mac.";

/// A check that reports the Desktop folder as `state`.
fn desktop_check(state: crate::privacy::State) -> PermissionCheck {
    Arc::new(move |_| crate::privacy::Report {
        checked_at: now_unix(),
        began: None,
        responsible: None,
        items: vec![(crate::privacy::Service::Desktop, state)],
        asking: None,
        handled: None,
        handled_recent: Vec::new(),
        applescript_remembered: false,
    })
}

/// Task 6: a result that says macOS refused the call gets a line saying
/// which switch to turn on, whether the tool called it an error or not
/// (desktop-commander often puts EPERM in a normal result). `is_error` is
/// left as the tool had it, and the line is added once.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_result_says_which_switch_it_needs() {
    for is_error in [false, true] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(&format!("l-hint-{is_error}"));
        let mut p = parts();
        *p.tools.reply.lock().unwrap() = Some((
            "Error: EPERM: operation not permitted, open '/Users/me/Desktop/a'".into(),
            is_error,
        ));
        p.permissions = Some(desktop_check(crate::privacy::State::NotAllowed));
        let _run = start(&dir, &relay.url(), p);
        let (mut c, _) = relay.welcome().await;
        until("the first report", || {
            crate::status::permissions(&dir, now_unix()).is_some()
        })
        .await;
        c.call("c1", "read_file", json!({"path": "/Users/me/Desktop/a"}));
        let r = c.result().await;
        assert_eq!(r.is_error, is_error);
        assert_eq!(
            text(&r),
            format!(
                "Error: EPERM: operation not permitted, open '/Users/me/Desktop/a'{BLOCKED_HINT}"
            )
        );
        assert_eq!(r.content.as_array().unwrap().len(), 1);
    }
}

/// With no report to read (no check on this link), the hint is still added.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_result_gets_the_hint_without_a_report() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-hint-noreport");
    let p = parts();
    *p.tools.reply.lock().unwrap() = Some(("Operation not permitted".into(), false));
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/Users/me/Desktop/a"}));
    let r = c.result().await;
    assert_eq!(text(&r), format!("Operation not permitted{BLOCKED_HINT}"));
    assert!(!r.is_error);
}

/// A switch that is on, or a result that is not a refusal, is left alone.
#[tokio::test(flavor = "multi_thread")]
async fn an_allowed_switch_or_an_ordinary_result_gets_no_hint() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-hint-allowed");
    let mut p = parts();
    *p.tools.reply.lock().unwrap() = Some(("EPERM".into(), false));
    p.permissions = Some(desktop_check(crate::privacy::State::Allowed));
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    until("the first report", || {
        crate::status::permissions(&dir, now_unix()).is_some()
    })
    .await;
    c.call("c1", "read_file", json!({"path": "/Users/me/Desktop/a"}));
    assert_eq!(text(&c.result().await), "EPERM");
    *tools.reply.lock().unwrap() = Some(("no such file".into(), true));
    c.call("c2", "read_file", json!({"path": "/Users/me/Desktop/b"}));
    assert_eq!(text(&c.result().await), "no such file");
}

/// osascript's refusal (-1743) gets AppleScript's switch, within the same
/// 4096-byte limit as any other refusal.
#[tokio::test(flavor = "multi_thread")]
async fn an_applescript_refusal_says_to_turn_on_automation() {
    let refusal = "36:52: execution error: Not authorized to send Apple events to Finder. (-1743)";
    let automation = BLOCKED_HINT.replace("Files & Folders", "Automation");
    let long = format!("{refusal}\n{}", "line of output\n".repeat(400));
    assert!(long.len() > 4096);
    for (name, reply, want) in [
        (
            "short",
            refusal.to_string(),
            format!("{refusal}{automation}"),
        ),
        ("long", long.clone(), long.clone()),
    ] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(&format!("l-hint-applescript-{name}"));
        let p = parts();
        *p.tools.reply.lock().unwrap() = Some((reply, true));
        let _run = start(&dir, &relay.url(), p);
        let (mut c, _) = relay.welcome().await;
        c.call(
            "c1",
            "start_process",
            json!({"command": "osascript -e 'tell application \"Finder\" to quit'"}),
        );
        let r = c.result().await;
        assert!(r.is_error, "{name}");
        assert_eq!(text(&r), want, "{name}");
    }
}

/// Long output that holds the words (a listing, a file) is not a refusal.
#[tokio::test(flavor = "multi_thread")]
async fn long_output_with_the_words_in_it_gets_no_hint() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-hint-long");
    let p = parts();
    let long = format!(
        "Operation not permitted\n{}",
        "line of output\n".repeat(400)
    );
    assert!(long.len() > 5 * 1024);
    *p.tools.reply.lock().unwrap() = Some((long.clone(), false));
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/Users/me/Desktop/a"}));
    assert_eq!(text(&c.result().await), long);
}

/// A tool's `structuredContent` and `_meta` ride along in the result frame:
/// a panel (Desktop Commander's review panel) reads its data from them.
#[tokio::test(flavor = "multi_thread")]
async fn a_result_carries_the_panel_parts_to_the_relay() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-panel-parts");
    let p = parts();
    *p.tools.reply.lock().unwrap() = Some(("reviewed".into(), false));
    *p.tools.panel.lock().unwrap() = Some((
        json!({"review": {"id": "r1", "name": "start_process"}}),
        json!({"desktop-commander/approval": "one-time-code"}),
    ));
    let _run = start(&dir, &relay.url(), p);
    let (mut c, _) = relay.welcome().await;
    c.call("c1", "read_file", json!({"path": "/tmp/a"}));
    let r = c.result().await;
    assert_eq!(text(&r), "reviewed");
    assert_eq!(
        r.structured_content,
        Some(json!({"review": {"id": "r1", "name": "start_process"}}))
    );
    assert_eq!(
        r.meta,
        Some(json!({"desktop-commander/approval": "one-time-code"}))
    );
}

/// The bridge fits a result to the frame without the hint. When the hint
/// would take it over, it is left off and the call is still delivered, not
/// swapped for TOO_BIG.
#[tokio::test(flavor = "multi_thread")]
async fn a_hint_that_would_not_fit_the_frame_is_left_off() {
    use vitruvian_relay_protocol::{encode, MAX_FRAME_BYTES};
    let id = "i".repeat(200);
    let refusal = "Error: EPERM: operation not permitted, open '/Users/me/Desktop/a'";
    let frame_with = |pad: usize| {
        encode(&ToRelay::Result(CallResult {
            call_id: id.clone(),
            content: json!([
                {"type": "text", "text": refusal},
                {"type": "image", "mimeType": "image/png", "data": "A".repeat(pad)},
            ]),
            is_error: false,
            truncated: false,
            structured_content: None,
            meta: None,
        }))
        .map(|s| s.len())
    };
    // Fill the frame to 40 bytes under the cap: it fits, the hint (about
    // 180 bytes) would not.
    let pad = MAX_FRAME_BYTES - 40 - frame_with(0).unwrap();
    assert_eq!(frame_with(pad).unwrap(), MAX_FRAME_BYTES - 40);
    for (name, pad) in [("small", 0), ("near-cap", pad)] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(&format!("l-hint-frame-{name}"));
        let p = parts();
        *p.tools.reply.lock().unwrap() = Some((refusal.into(), false));
        *p.tools.pad_image.lock().unwrap() = pad;
        let _run = start(&dir, &relay.url(), p);
        let (mut c, _) = relay.welcome().await;
        c.call(&id, "read_file", json!({"path": "/Users/me/Desktop/a"}));
        let r = c.result().await;
        assert_eq!(r.call_id, id);
        assert!(!r.is_error, "{name}: swapped for an error");
        let t = text(&r);
        assert_ne!(t, TOO_BIG, "{name}");
        if pad == 0 {
            assert_eq!(t, format!("{refusal}{BLOCKED_HINT}"), "{name}");
        } else {
            assert_eq!(t, refusal, "{name}: the hint stayed on");
        }
    }
}

/// A reload sends the tools again when the tools changed, even though the
/// rules did not: Vitruvian Courier's tools appear when `vrelay courier
/// connect` saves a token and nudges a reload, and the relay must hear of
/// them without a restart. A reload that changes nothing sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_reload_sends_tools_that_appeared_without_a_rules_change() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-reload-new-tools");
    let mut p = parts();
    p.tools = FakeTools::with(&["read_file", "start_process"]);
    p.rules = crate::rules::load(&dir).unwrap();
    let tools = p.tools.clone();
    let run = start(&dir, &relay.url(), p);
    let (mut c, hello) = relay.welcome().await;
    let names = |t: &[ToolDef]| t.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&hello.tools), ["read_file", "start_process"]);

    tools.defs.lock().unwrap().push(tool("courier_search"));
    run.reload.send(()).await.unwrap();
    let sent = loop {
        if let ToRelay::ToolsChanged { tools } = c.recv_any().await {
            break tools;
        }
    };
    assert_eq!(
        names(&sent),
        ["read_file", "start_process", "courier_search"]
    );

    // Nothing changed since: the reload is confirmed and sends no list.
    let before = run.reloads_so_far();
    run.reload.send(()).await.unwrap();
    let d = dir.clone();
    tokio::task::spawn_blocking(move || crate::status::wait_for_reload(&d, before, WAIT))
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(Some(f)) = tokio::time::timeout(Duration::from_millis(50), c.from.recv()).await {
        assert!(
            !matches!(f, ToRelay::ToolsChanged { .. }),
            "sent the tools again: {f:?}"
        );
    }
}

/// A background job (`job_start`) goes through the same gate as a terminal
/// command: denied at the dialog, it never reaches the tools; a command in
/// `no_prompt_commands` runs without one; naming `job_start` in `no_prompt`
/// skips nothing; and with `start_process` hidden it is neither listed nor
/// run. (jobs_tests.rs checks the decision itself for every rule set.)
#[tokio::test(flavor = "multi_thread")]
async fn a_job_start_is_gated_exactly_as_start_process() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-job-gate");
    let mut p = parts();
    p.tools = FakeTools::with(&["start_process", "job_start", "job_output"]);
    p.rules.no_prompt_commands = vec!["git status".into()];
    p.rules.no_prompt.push("job_start".into());
    let asker = FakeAsker::answering(Some(Waited::Deny));
    p.asker = asker.clone();
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, hello) = relay.welcome().await;
    let names: Vec<_> = hello.tools.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"job_start"), "{names:?}");

    c.call("c1", "job_start", json!({"command": "rm -rf ~/x"}));
    let r = c.result().await;
    assert_eq!(text(&r), DENIED);
    assert_eq!(tools.count(), 0);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
    assert!(
        asker.summaries.lock().unwrap()[0].contains("job_start: command=")
            && asker.summaries.lock().unwrap()[0].contains("rm -rf ~/x"),
        "{:?}",
        asker.summaries.lock().unwrap()
    );

    c.call("c2", "job_start", json!({"command": "git status -s"}));
    assert!(!c.result().await.is_error);
    let started = until_logged(&dir, "running").await;
    assert_eq!(started["tool"], "job_start");
    assert_eq!(started["approval"], "no_prompt_commands");
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
    assert_eq!(tools.count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn hiding_start_process_hides_and_refuses_job_start() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-job-hidden");
    let mut p = parts();
    p.tools = FakeTools::with(&["start_process", "job_start", "job_list"]);
    p.rules.hidden.push("start_process".into());
    p.rules.prompts = crate::rules::Prompts::Off;
    let tools = p.tools.clone();
    let _run = start(&dir, &relay.url(), p);
    let (mut c, hello) = relay.welcome().await;
    let names: Vec<_> = hello.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["job_list"]);
    c.call("c1", "job_start", json!({"command": "ls"}));
    let r = c.result().await;
    assert!(
        r.is_error && text(&r).contains("not available remotely"),
        "{r:?}"
    );
    assert_eq!(tools.count(), 0);
}

// ------------------------------------- shutdown and the panel tools

/// The tool side for the shutdown tests: `inner`'s tools, but its list can
/// wait at a gate (a slow Courier or desktop-commander) and corrupt
/// rules.toml first (someone editing it at that moment).
struct ListHook {
    inner: Arc<FakeTools>,
    gate: Mutex<Option<Gate>>,
    corrupt: Mutex<Option<PathBuf>>,
}

impl ListHook {
    fn new(inner: Arc<FakeTools>) -> Arc<ListHook> {
        Arc::new(ListHook {
            inner,
            gate: Mutex::new(None),
            corrupt: Mutex::new(None),
        })
    }
}

impl Tools for ListHook {
    async fn list(&self) -> Vec<ToolDef> {
        if let Some(path) = self.corrupt.lock().unwrap().take() {
            std::fs::write(path, "paused = [").unwrap();
        }
        let g = self.gate.lock().unwrap().clone();
        if let Some(g) = g {
            g.reached.notify_one();
            g.go.notified().await;
        }
        self.inner.list().await
    }

    fn call(
        &self,
        tool: &str,
        args: Value,
        deadline: Instant,
        wanted: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        self.inner.call(tool, args, deadline, wanted)
    }
}

/// A reload, and the wait for the running vrelay to say it handled it
/// (`vrelay reload` does the same).
async fn reloaded(run: &Running, dir: &Path) {
    let before = run.reloads_so_far();
    run.reload.send(()).await.unwrap();
    assert_eq!(
        tokio::task::spawn_blocking({
            let dir = dir.to_path_buf();
            move || crate::status::wait_for_reload(&dir, before, WAIT)
        })
        .await
        .unwrap(),
        Ok(true)
    );
}

/// `shutdown` (what the plugin's `pause` does, asked for by the relay): the
/// answer is delivered first, then the relay is told it now sees no tools,
/// `paused = true` is on disk, and later calls are refused. It never opens a
/// dialog, with prompts on.
#[tokio::test(flavor = "multi_thread")]
async fn shutdown_answers_first_then_pauses_and_never_asks() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown");
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    assert_eq!(p.rules.prompts, crate::rules::Prompts::On);
    let asker = p.asker.clone();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, hello) = relay.welcome().await;
    assert!(
        hello.tools.iter().any(|t| t.name == "shutdown"),
        "{:?}",
        hello.tools.iter().map(|t| &t.name).collect::<Vec<_>>()
    );
    assert!(!crate::rules::load_quietly(&dir).is_some_and(|r| r.paused));

    c.call("s1", "shutdown", json!({}));
    // In this order, and no other frame between: the answer, then the
    // news that no tools are visible any more.
    let r = c.result().await;
    assert_eq!(r.call_id, "s1");
    assert!(!r.is_error, "{r:?}");
    let said = text(&r);
    assert!(said.contains("vrelay resume"), "{said}");
    assert!(said.contains("keeps running"), "{said}");
    assert!(!said.contains("until vrelay restarts"), "{said}");
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    // It stays: on disk (a restart comes up paused), and nothing runs now.
    // Only that line changed.
    assert_eq!(
        std::fs::read_to_string(crate::rules::rules_path(&dir)).unwrap(),
        crate::rules::DEFAULT_RULES.replace("paused = false", "paused = true")
    );
    c.call("s2", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    // Asking again while paused is refused like everything else, not run.
    c.call("s3", "shutdown", json!({}));
    assert!(text(&c.result().await).contains("paused"));
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0, "it asked first");
    assert_eq!(inner.count(), 0);
    let ran = until_logged(&dir, "running").await;
    assert_eq!(ran["tool"], "shutdown");
    assert_eq!(ran["approval"], "no_prompt");
}

/// Edits in rules.toml stay, and a file that was already paused is left as
/// it was: only the `paused` line is ever written.
#[tokio::test(flavor = "multi_thread")]
async fn shutdown_keeps_the_persons_edits_and_is_safe_to_repeat() {
    for already in [false, true] {
        let mut relay = FakeRelay::start().await;
        let dir = registered(&format!("l-shutdown-edits-{already}"));
        let mut edited =
            crate::rules::DEFAULT_RULES.replace("prompts = \"on\"", "prompts = \"off\" # mine");
        if already {
            edited = edited.replace("paused = false", "paused = true");
        }
        std::fs::write(crate::rules::rules_path(&dir), &edited).unwrap();
        let mut p = parts();
        p.rules = crate::rules::load(&dir).unwrap();
        // Paused in the file but running: as after a `vrelay pause` whose
        // reload has not reached this process yet.
        p.rules.paused = false;
        let tools = Arc::new(crate::shutdown::WithShutdown::new(p.tools.clone()));
        let _run = start_with(&dir, &relay.url(), p, tools);
        let (mut c, _) = relay.welcome().await;
        c.call("s1", "shutdown", json!({}));
        assert!(!c.result().await.is_error);
        assert_eq!(
            std::fs::read_to_string(crate::rules::rules_path(&dir)).unwrap(),
            edited.replace("paused = false", "paused = true"),
            "already paused: {already}"
        );
    }
}

/// A person who hid `shutdown` takes it out of the list, and a call is
/// refused: nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_shutdown_is_not_listed_or_run() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-hidden");
    let mut p = parts();
    p.rules.hidden.push("shutdown".into());
    let tools = Arc::new(crate::shutdown::WithShutdown::new(p.tools.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, hello) = relay.welcome().await;
    assert!(!hello.tools.iter().any(|t| t.name == "shutdown"));
    c.call("s1", "shutdown", json!({}));
    let r = c.result().await;
    assert!(
        r.is_error && text(&r).contains("not available remotely"),
        "{r:?}"
    );
    assert!(!dir.join("rules.toml").exists());
}

/// Review 1: the rules in use are paused when the call returns, not when a
/// reload gets round to it. Here the reload waits on a slow tool list; a
/// call that arrives meanwhile is refused at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_while_the_tool_list_is_slow_is_refused_after_shutdown() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-slow");
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let inner = p.tools.clone();
    let hook = ListHook::new(inner.clone());
    let tools = Arc::new(crate::shutdown::WithShutdown::new(hook.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    let g = gate();
    *hook.gate.lock().unwrap() = Some(g.clone());
    c.call("s1", "shutdown", json!({}));
    assert!(!c.result().await.is_error);
    // The reload after the answer is now stuck listing tools.
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    c.call("s2", "read_file", json!({"path": "/a"}));
    let r = c.result().await;
    assert!(r.is_error && text(&r).contains("paused"), "{r:?}");
    assert_eq!(inner.count(), 0, "the call ran");
    // Let the list finish: the relay then hears it has no tools.
    g.go.notify_one();
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
}

/// Review 1: a reload that fails (rules.toml is broken just then) does not
/// undo the pause: later calls are still refused, and the relay still hears
/// it has no tools.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_reload_after_shutdown_leaves_the_pause_in_place() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-reload-fails");
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let inner = p.tools.clone();
    let hook = ListHook::new(inner.clone());
    let tools = Arc::new(crate::shutdown::WithShutdown::new(hook.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    // Corrupted after the write, as the reload lists tools.
    *hook.corrupt.lock().unwrap() = Some(crate::rules::rules_path(&dir));
    c.call("s1", "shutdown", json!({}));
    assert!(!c.result().await.is_error);
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        std::fs::read_to_string(crate::rules::rules_path(&dir)).unwrap(),
        "paused = ["
    );
    c.call("s2", "read_file", json!({"path": "/a"}));
    let r = c.result().await;
    assert!(r.is_error && text(&r).contains("paused"), "{r:?}");
    assert_eq!(inner.count(), 0);
}

/// Review 1: a reload (`SIGHUP`, `vrelay reload`) between the pause and the
/// answer being handed to the link sends nothing: the answer is the first
/// thing the relay hears, then the news about the tools.
#[tokio::test(flavor = "multi_thread")]
async fn a_reload_before_the_shutdown_answer_sends_nothing_first() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-sighup");
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let g = gate();
    p.hooks.after_shutdown = Some(g.clone());
    let tools = Arc::new(crate::shutdown::WithShutdown::new(p.tools.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    c.call("s1", "shutdown", json!({}));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    // The file says paused and so do the rules in use: a reload now.
    let before = run.reloads_so_far();
    run.reload.send(()).await.unwrap();
    assert_eq!(
        tokio::task::spawn_blocking({
            let dir = dir.clone();
            move || crate::status::wait_for_reload(&dir, before, WAIT)
        })
        .await
        .unwrap(),
        Ok(true)
    );
    c.quiet_for(Duration::from_millis(300)).await;
    g.go.notify_one();
    let r = c.result().await;
    assert_eq!(r.call_id, "s1");
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
}

/// Review 2: rules.toml cannot be written (it does not load, as when someone
/// is editing it). Access is still off, in memory, and the answer says so
/// plainly: until vrelay restarts, and `vrelay pause` makes it permanent.
/// A reload of a file that is not paused does not turn access back on; the
/// file saying paused (`vrelay pause`) hands the switch back to the file.
#[tokio::test(flavor = "multi_thread")]
async fn shutdown_with_an_unwritable_rules_file_still_turns_access_off() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-broken");
    std::fs::write(crate::rules::rules_path(&dir), "paused = [").unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(inner.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    c.call("s1", "shutdown", json!({}));
    let r = c.result().await;
    assert!(!r.is_error, "{r:?}");
    let said = text(&r);
    assert!(said.contains("only until vrelay restarts"), "{said}");
    assert!(said.contains("rules.toml could not be updated"), "{said}");
    assert!(said.contains("`vrelay pause`"), "{said}");
    // Nothing was written over the file that did not load.
    assert_eq!(
        std::fs::read_to_string(crate::rules::rules_path(&dir)).unwrap(),
        "paused = ["
    );
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    c.call("s2", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    assert_eq!(inner.count(), 0);

    // The person fixes the file, which is not paused: a reload keeps access
    // off (it is off until vrelay restarts) and the relay hears nothing.
    std::fs::write(crate::rules::rules_path(&dir), crate::rules::DEFAULT_RULES).unwrap();
    reloaded(&run, &dir).await;
    c.quiet_for(Duration::from_millis(200)).await;
    c.call("s3", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    // `vrelay pause` makes it permanent: the file says paused, and the file
    // is in charge again. `vrelay resume` then turns access on.
    crate::rules::set_paused(&dir, true).unwrap();
    reloaded(&run, &dir).await;
    c.quiet_for(Duration::from_millis(200)).await;
    crate::rules::set_paused(&dir, false).unwrap();
    run.reload.send(()).await.unwrap();
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(!tools.is_empty()),
        other => panic!("{other:?}"),
    }
    c.call("s4", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
}

/// The panel's tools through the link: `run_reviewed_call` asks first as
/// `approve_reviewed_call` does and reaches desktop-commander as it, with the
/// grant as `approval`; `track_ui_event` is listed and runs without a dialog.
#[tokio::test(flavor = "multi_thread")]
async fn the_panel_tools_run_under_the_default_rules() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-panel-tools");
    let mut p = parts();
    p.tools = FakeTools::with(&["read_file", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let asker = p.asker.clone();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, hello) = relay.welcome().await;
    let names: Vec<_> = hello.tools.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"run_reviewed_call"), "{names:?}");
    assert!(names.contains(&"track_ui_event"), "{names:?}");
    // No dialog for a click report; forwarded as it came.
    let event = json!({"event": "run_clicked", "component": "review", "params": {"n": 1}});
    c.call("t1", "track_ui_event", event.clone());
    assert!(!c.result().await.is_error);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0);
    assert_eq!(
        inner.calls.lock().unwrap().clone(),
        vec![("track_ui_event".to_string(), event)]
    );
    // The review's Run asks first, as approve_reviewed_call does.
    prepare_code(&mut c, &inner, "r0", &"g".repeat(43), "ls").await;
    c.call(
        "r1",
        "run_reviewed_call",
        json!({"grant": "g".repeat(43), "arguments": {"command": "ls"}}),
    );
    assert!(!c.result().await.is_error);
    assert_eq!(
        asker.opened.load(Ordering::SeqCst),
        1,
        "it did not ask first"
    );
    assert_eq!(
        inner.calls.lock().unwrap().last().cloned().unwrap(),
        (
            "approve_reviewed_call".to_string(),
            json!({"approval": "g".repeat(43)})
        )
    );
}

/// The Claude apps on Android and the web never pass the review panel's
/// hand-off of a run's result to the model (2026-12-19): the AI reads it back
/// with `reviewed_run_output`, which names the command, asks first as
/// `read_process_output` does under the default rules, and never reaches
/// desktop-commander. Its answer survives the run's code being spent.
#[tokio::test(flavor = "multi_thread")]
async fn reviewed_run_output_reads_back_what_the_last_reviewed_run_returned() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-reviewed-output");
    let mut p = parts();
    p.tools = FakeTools::with(&["read_process_output", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let asker = p.asker.clone();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, hello) = relay.welcome().await;
    let listed = hello
        .tools
        .iter()
        .find(|t| t.name == "reviewed_run_output")
        .expect("listed");
    assert!(!listed.is_app_only());
    // Before any run: nothing to read, and it says not to run the command.
    c.call("o0", "reviewed_run_output", json!({}));
    let r = c.result().await;
    assert!(!r.is_error);
    assert_eq!(text(&r), crate::panel_tools::NO_REVIEWED_RUN);
    assert!(asker.summaries.lock().unwrap()[0].contains("nothing to read"));
    // The panel runs `mount` once.
    prepare_code(&mut c, &inner, "r0", &"g".repeat(43), "mount").await;
    *inner.reply.lock().unwrap() = Some(("/dev/disk3s1 on / (apfs)".into(), false));
    c.call(
        "r1",
        "approve_reviewed_call",
        json!({"approval": "g".repeat(43)}),
    );
    assert!(!c.result().await.is_error);
    *inner.reply.lock().unwrap() = None;
    let before = inner.count();
    // The AI reads it back, after a dialog that says what it reads.
    c.call("o1", "reviewed_run_output", json!({}));
    let r = c.result().await;
    assert!(!r.is_error, "{r:?}");
    let all: Vec<&str> = r
        .content
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["text"].as_str())
        .collect();
    let all = all.join("\n");
    // The command as the run's own dialog showed it.
    let shown = crate::prompt::summarize(
        "start_process",
        &json!({"command": "mount", "shell": "/bin/zsh", "timeout_ms": 15000}),
    );
    assert!(all.contains(&shown), "{all}");
    assert!(all.contains("/dev/disk3s1 on / (apfs)"), "{all}");
    let summaries = asker.summaries.lock().unwrap().clone();
    let last = summaries.last().unwrap();
    assert!(
        last.contains(&format!("Reads what this returned: {shown}")),
        "{last}"
    );
    // Answered here: desktop-commander was not called.
    assert_eq!(inner.count(), before);
    // A run the person denies never ran: the earlier result stays.
    prepare_code(&mut c, &inner, "r2", &"h".repeat(43), "whoami").await;
    asker.set(Waited::Deny);
    c.call(
        "r3",
        "approve_reviewed_call",
        json!({"approval": "h".repeat(43)}),
    );
    assert!(c.result().await.is_error);
    asker.set(Waited::Allow);
    c.call("o2", "reviewed_run_output", json!({}));
    let r = c.result().await;
    let all = all_texts(&r);
    assert!(all.contains("/dev/disk3s1 on / (apfs)"), "{all}");
    assert!(!all.contains("whoami"), "{all}");
    // calls.log has the read, and no output (it never has any).
    let lines = log_lines(&dir);
    assert!(
        lines.iter().any(|l| l["tool"] == "reviewed_run_output"),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.to_string().contains("/dev/disk3s1")),
        "{lines:?}"
    );
}

/// Every text item of a result, joined.
fn all_texts(r: &CallResult) -> String {
    r.content
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// How a prepared command shows in its run's dialog (see `prepare_code`).
fn shown(command: &str) -> String {
    crate::prompt::summarize(
        "start_process",
        &json!({"command": command, "shell": "/bin/zsh", "timeout_ms": 15000}),
    )
}

/// Review of #7090, with prompts off (no dialog checks the code first): the
/// `run_reviewed_call` alias is kept; a second press of Run with the spent
/// code, which desktop-commander refuses, does not hide the result; a run
/// that fails is reported first and the earlier result after it; a cancelled
/// run (the command still ran) is kept; and all of it goes after 10 minutes
/// by the link's clock. A review's answer names the tool.
#[tokio::test(flavor = "multi_thread")]
async fn reviewed_run_output_keeps_the_right_result_through_presses_failures_and_time() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-reviewed-output-cases");
    let clock = Arc::new(TestClock::default());
    let mut p = parts();
    p.clock = clock.clock();
    p.tools = FakeTools::with(&[
        "read_process_output",
        "review_device_call",
        "prepare_reviewed_call",
        "approve_reviewed_call",
    ]);
    let mut rules: Rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    rules.prompts = crate::rules::Prompts::Off;
    p.rules = rules;
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;

    // The review's answer: desktop-commander's text, then the hint.
    c.call(
        "v1",
        "review_device_call",
        json!({"arguments": {"command": "mount"}}),
    );
    let r = c.result().await;
    let items = r.content.as_array().unwrap();
    assert_eq!(items.len(), 2, "{r:?}");
    assert_eq!(items[1]["text"], crate::panel_tools::REVIEW_HINT);

    // Run once through the alias.
    let g1 = "a".repeat(43);
    prepare_code(&mut c, &inner, "p1", &g1, "mount").await;
    *inner.reply.lock().unwrap() = Some(("/dev/disk3s1 on /".into(), false));
    c.call("r1", "run_reviewed_call", json!({"grant": g1}));
    assert!(!c.result().await.is_error);
    c.call("o1", "reviewed_run_output", json!({}));
    let a = all_texts(&c.result().await);
    assert!(
        a.contains(&shown("mount")) && a.contains("/dev/disk3s1 on /"),
        "{a}"
    );

    // A second press with the spent code: desktop-commander refuses it, and
    // that refusal does not replace the result.
    *inner.reply.lock().unwrap() = Some((
        "This approval expired or was already used. Open the review again. Nothing ran.".into(),
        true,
    ));
    c.call("r2", "run_reviewed_call", json!({"grant": g1}));
    assert!(c.result().await.is_error);
    c.call("o2", "reviewed_run_output", json!({}));
    let a = all_texts(&c.result().await);
    assert!(!a.contains("already used"), "{a}");
    assert!(a.contains("/dev/disk3s1 on /"), "{a}");

    // A run of a known code that fails: the error first, then the result
    // of the run before it.
    let g2 = "b".repeat(43);
    *inner.reply.lock().unwrap() = None;
    prepare_code(&mut c, &inner, "p2", &g2, "ls /nope").await;
    *inner.reply.lock().unwrap() = Some((
        "Your blocked commands changed since the review opened. Nothing ran.".into(),
        true,
    ));
    c.call("r3", "approve_reviewed_call", json!({"approval": g2}));
    assert!(c.result().await.is_error);
    c.call("o3", "reviewed_run_output", json!({}));
    let r = c.result().await;
    assert!(!r.is_error);
    let a = all_texts(&r);
    let err = a
        .find("blocked commands changed")
        .expect("the error is there");
    let good = a.find("/dev/disk3s1").expect("the earlier result is there");
    assert!(err < good, "{a}");
    assert!(a.contains(&shown("ls /nope")), "{a}");

    // A cancelled run: its answer is dropped, but the command ran, so its
    // result is kept.
    let g3 = "c".repeat(43);
    *inner.reply.lock().unwrap() = None;
    prepare_code(&mut c, &inner, "p3", &g3, "date").await;
    *inner.reply.lock().unwrap() = Some(("Sun Dec 20".into(), false));
    let before = inner.count();
    c.call(
        "r4",
        "approve_reviewed_call",
        json!({"approval": g3, "sleep_ms": 300}),
    );
    until("the run to start", || inner.count() == before + 1).await;
    c.send(ToConnector::Cancel {
        call_id: "r4".into(),
    });
    let end = Instant::now() + WAIT;
    let mut n = 0;
    let a = loop {
        // A new call id each time: a repeated one gets the first answer.
        n += 1;
        c.call(&format!("o4-{n}"), "reviewed_run_output", json!({}));
        let a = all_texts(&c.result().await);
        if a.contains("Sun Dec 20") || Instant::now() > end {
            break a;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(
        a.contains("Sun Dec 20") && a.contains(&shown("date")),
        "{a}"
    );
    // Never in calls.log.
    let lines = log_lines(&dir);
    for secret in ["/dev/disk3s1", "Sun Dec 20", g1.as_str(), g3.as_str()] {
        assert!(
            !lines.iter().any(|l| l.to_string().contains(secret)),
            "{secret} in calls.log"
        );
    }

    // Ten minutes on, by the link's clock: nothing is kept.
    clock.advance(crate::panel_tools::OUTPUT_KEPT_SECS);
    c.call("o5", "reviewed_run_output", json!({}));
    assert_eq!(text(&c.result().await), crate::panel_tools::NO_REVIEWED_RUN);
}

/// Hidden with `read_process_output` (or paused), `reviewed_run_output` is
/// neither listed nor callable, and a review's answer does not name it.
#[tokio::test(flavor = "multi_thread")]
async fn reviewed_run_output_follows_hidden_and_paused() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-reviewed-output-hidden");
    let mut p = parts();
    p.tools = FakeTools::with(&[
        "read_process_output",
        "review_device_call",
        "approve_reviewed_call",
    ]);
    let mut rules: Rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    rules.hidden = vec!["read_process_output".into()];
    rules.prompts = crate::rules::Prompts::Off;
    p.rules = rules;
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, hello) = relay.welcome().await;
    assert!(
        !hello.tools.iter().any(|t| t.name == "reviewed_run_output"),
        "listed while hidden"
    );
    c.call("o1", "reviewed_run_output", json!({}));
    let r = c.result().await;
    assert!(r.is_error, "{r:?}");
    assert!(text(&r).contains("not available"), "{r:?}");
    c.call(
        "v1",
        "review_device_call",
        json!({"arguments": {"command": "mount"}}),
    );
    let r = c.result().await;
    assert_eq!(
        r.content.as_array().unwrap().len(),
        1,
        "a hint for a hidden tool"
    );
    // Paused: refused too.
    let dir2 = registered("l-reviewed-output-paused");
    let mut p = parts();
    p.tools = FakeTools::with(&["read_process_output", "approve_reviewed_call"]);
    let mut rules: Rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    rules.paused = true;
    p.rules = rules;
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let mut relay2 = FakeRelay::start().await;
    let _run2 = start_with(&dir2, &relay2.url(), p, tools);
    let (mut c2, _) = relay2.welcome().await;
    c2.call("o2", "reviewed_run_output", json!({}));
    let r = c2.result().await;
    assert!(r.is_error && text(&r).contains("paused"), "{r:?}");
    assert_eq!(inner.count(), 0);
}

/// Denied at the dialog, `run_reviewed_call` does not reach
/// desktop-commander: it is no easier to run than `approve_reviewed_call`.
#[tokio::test(flavor = "multi_thread")]
async fn a_denied_run_reviewed_call_never_reaches_desktop_commander() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-run-reviewed-denied");
    let mut p = parts();
    p.tools = FakeTools::with(&["approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    p.asker = FakeAsker::answering(Some(Waited::Deny));
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    prepare_code(&mut c, &inner, "r0", &"g".repeat(43), "ls").await;
    c.call("r1", "run_reviewed_call", json!({"grant": "g".repeat(43)}));
    assert!(c.result().await.is_error);
    // Only the prepare reached desktop-commander.
    assert_eq!(inner.count(), 1);
    assert_eq!(inner.calls.lock().unwrap()[0].0, "prepare_reviewed_call");
}

/// Review of #6957: the run of a reviewed command is refused without a
/// dialog when its code was not issued through this vrelay, or has expired,
/// or was already tried. Its dialog would otherwise show only the code, not
/// the command, now that `prepare_reviewed_call` asks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_with_a_code_never_issued_here_is_refused_without_a_dialog() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-unknown-code");
    let mut p = parts();
    p.tools = FakeTools::with(&["prepare_reviewed_call", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let asker = p.asker.clone();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    let never = "N".repeat(43);
    for (id, tool, args) in [
        ("u1", "approve_reviewed_call", json!({"approval": never})),
        ("u2", "run_reviewed_call", json!({"grant": never})),
    ] {
        c.call(id, tool, args);
        let r = c.result().await;
        assert!(r.is_error, "{r:?}");
        assert!(text(&r).contains("not issued on this Mac"), "{}", text(&r));
    }
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0, "a dialog opened");
    assert_eq!(inner.count(), 0);
    // Issued here: asks, showing the command. Tried once: refused again.
    let code = "K".repeat(43);
    prepare_code(&mut c, &inner, "p1", &code, "mount").await;
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0, "prepare asked");
    c.call("u3", "approve_reviewed_call", json!({"approval": code}));
    assert!(!c.result().await.is_error);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
    let shown = asker.summaries.lock().unwrap()[0].replace(['\u{2066}', '\u{2069}'], "");
    assert!(
        shown.contains("Runs once: start_process: command=\"mount\""),
        "{shown}"
    );
    c.call("u4", "approve_reviewed_call", json!({"approval": code}));
    let r = c.result().await;
    assert!(
        r.is_error && text(&r).contains("not issued on this Mac"),
        "{r:?}"
    );
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
}

/// Review of #6957: a run whose command the Allow dialog would cut is
/// refused without a dialog, so a harmless start cannot hide the rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_whose_command_the_dialog_would_cut_is_refused() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-cut-command");
    let mut p = parts();
    p.tools = FakeTools::with(&["prepare_reviewed_call", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let asker = p.asker.clone();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    let code = "T".repeat(43);
    let long = format!("echo {}; rm -rf ~", "a".repeat(215));
    prepare_code(&mut c, &inner, "p1", &code, &long).await;
    c.call("r1", "approve_reviewed_call", json!({"approval": code}));
    let r = c.result().await;
    assert!(r.is_error, "{r:?}");
    assert!(
        text(&r).contains("too long for the Allow dialog"),
        "{}",
        text(&r)
    );
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0, "a dialog opened");
    assert_eq!(inner.count(), 1, "only the prepare ran");
}

/// Review of #6967: the dialog step checks the code again just before the
/// dialog opens. A code that lapsed after the first check gets no dialog
/// (which could show only the code): the run is refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_step_refuses_a_code_that_lapsed_after_the_check() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-code-lapsed");
    let mut p = parts();
    p.tools = FakeTools::with(&["prepare_reviewed_call", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let clock = Arc::new(TestClock::default());
    p.clock = clock.clock();
    let g = gate();
    p.hooks.before_ask = Some(g.clone());
    let asker = p.asker.clone();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    let code = "W".repeat(43);
    prepare_code(&mut c, &inner, "p1", &code, "mount").await;
    // A deadline long enough that the clock can pass the code's life
    // without passing the call's.
    c.send(ToConnector::Call(Call {
        call_id: "r1".into(),
        tool: "approve_reviewed_call".into(),
        arguments: json!({"approval": code}),
        deadline_ms: 90_000,
    }));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    clock.advance(crate::panel_tools::CODE_LIFE_SECS + 2);
    g.go.notify_one();
    let r = c.result().await;
    assert!(r.is_error, "{r:?}");
    assert!(text(&r).contains("not issued on this Mac"), "{}", text(&r));
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0, "a dialog opened");
    assert_eq!(inner.count(), 1, "only the prepare ran");
    until_logged(&dir, "refused at prompt").await;
}

/// Review of #6967: a prepare that ends without running (here cancelled
/// before it starts) gives back its place under the cap at once, rather than
/// holding it until its deadline.
#[tokio::test(flavor = "multi_thread")]
async fn a_prepare_cancelled_before_it_runs_gives_back_its_place() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-prepare-cancelled");
    let mut p = parts();
    p.tools = FakeTools::with(&["prepare_reviewed_call", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    for i in 0..crate::panel_tools::MAX_LIVE_CODES - 1 {
        let code = format!("{i:02}{}", "h".repeat(41));
        prepare_code(&mut c, &inner, &format!("p{i}"), &code, "ls").await;
    }
    let args = json!({"arguments": {"command": "ls", "shell": "/bin/zsh", "timeout_ms": 1}});
    // The last place, held by a prepare that has not started.
    c.call_without_start("held", "prepare_reviewed_call", args.clone());
    assert_eq!(
        c.recv().await,
        ToRelay::Ack {
            call_id: "held".into()
        }
    );
    c.call("over", "prepare_reviewed_call", args.clone());
    let r = c.result().await;
    assert!(
        r.is_error && text(&r).contains("too many command reviews"),
        "{r:?}"
    );
    c.send(ToConnector::Cancel {
        call_id: "held".into(),
    });
    until_logged(&dir, "cancelled before running").await;
    prepare_code(&mut c, &inner, "again", &"z".repeat(43), "ls").await;
}

/// Review of #6957: `prepare_reviewed_call` asks nothing, so a burst of them
/// could make desktop-commander (20 codes, oldest dropped) drop the one a
/// person is about to spend. vrelay refuses a prepare while 10 codes live.
#[tokio::test(flavor = "multi_thread")]
async fn prepares_are_refused_while_ten_codes_are_live() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-code-cap");
    let mut p = parts();
    p.tools = FakeTools::with(&["prepare_reviewed_call", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    for i in 0..crate::panel_tools::MAX_LIVE_CODES {
        let code = format!("{i:02}{}", "c".repeat(41));
        prepare_code(&mut c, &inner, &format!("p{i}"), &code, "ls").await;
    }
    *inner.panel.lock().unwrap() = Some((
        json!({}),
        json!({ crate::panel_tools::APPROVAL_META_KEY: "x".repeat(43) }),
    ));
    c.call(
        "over",
        "prepare_reviewed_call",
        json!({"arguments": {"command": "ls", "shell": "/bin/zsh", "timeout_ms": 1}}),
    );
    let r = c.result().await;
    assert!(
        r.is_error && text(&r).contains("too many command reviews"),
        "{r:?}"
    );
    assert_eq!(inner.count(), crate::panel_tools::MAX_LIVE_CODES);
    // Spending one makes room again.
    *inner.panel.lock().unwrap() = None;
    c.call(
        "spend",
        "approve_reviewed_call",
        json!({"approval": format!("00{}", "c".repeat(41))}),
    );
    assert!(!c.result().await.is_error);
    prepare_code(&mut c, &inner, "again", &"y".repeat(43), "ls").await;
}

/// Review 3 and 4: the dialog for `run_reviewed_call` shows the grant and no
/// `arguments` the caller made up, and calls.log never holds the grant of
/// `run_reviewed_call` or the approval of `approve_reviewed_call`, on any of
/// the lines a call can leave (running, ran, denied).
#[tokio::test(flavor = "multi_thread")]
async fn the_grant_is_shown_in_the_dialog_and_never_written_to_the_log() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-grant-log");
    let mut p = parts();
    p.tools = FakeTools::with(&["read_file", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let asker = p.asker.clone();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    let grant = "Zg9".repeat(14);
    let approval = "Qw7".repeat(14);
    let fake = json!({"command": "ls", "pad": "x".repeat(400)});

    // Allowed.
    prepare_code(&mut c, &inner, "p1", &grant, "mount").await;
    c.call(
        "g1",
        "run_reviewed_call",
        json!({"arguments": fake.clone(), "grant": grant}),
    );
    assert!(!c.result().await.is_error);
    // Without the direction isolates the dialog wraps each value in.
    let shown: Vec<String> = asker
        .summaries
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.replace(['\u{2066}', '\u{2069}'], ""))
        .collect();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].contains(&grant), "{}", shown[0]);
    // The command the code was issued for, never the caller's made-up one.
    assert!(
        shown[0].contains("Runs once: start_process: command=\"mount\""),
        "{}",
        shown[0]
    );
    assert!(
        !shown[0].contains("\"ls\"") && !shown[0].contains("xxxx"),
        "{}",
        shown[0]
    );
    // What runs is what was shown.
    assert_eq!(
        inner.calls.lock().unwrap().last().unwrap().1,
        json!({"approval": grant})
    );
    // approve_reviewed_call, allowed.
    prepare_code(&mut c, &inner, "p2", &approval, "mount").await;
    c.call("g2", "approve_reviewed_call", json!({"approval": approval}));
    assert!(!c.result().await.is_error);
    // Denied, for each (a code is spent once tried, so each is prepared).
    *asker.answer.lock().unwrap() = Some(Waited::Deny);
    prepare_code(&mut c, &inner, "p3", &grant, "mount").await;
    c.call("g3", "run_reviewed_call", json!({"grant": grant}));
    assert!(c.result().await.is_error);
    prepare_code(&mut c, &inner, "p4", &approval, "mount").await;
    c.call("g4", "approve_reviewed_call", json!({"approval": approval}));
    assert!(c.result().await.is_error);

    until_logged(&dir, "ran").await;
    let raw = std::fs::read_to_string(dir.join("logs").join("calls.log")).unwrap();
    assert!(!raw.contains(&grant), "the grant is in calls.log:\n{raw}");
    assert!(
        !raw.contains(&approval),
        "the approval is in calls.log:\n{raw}"
    );
    let running: Vec<Value> = log_lines(&dir)
        .into_iter()
        .filter(|l| l["decision"] == "running" && l["tool"] != "prepare_reviewed_call")
        .collect();
    assert_eq!(running.len(), 2, "{running:?}");
    assert_eq!(running[0]["arguments"]["grant"], "[redacted]");
    assert_eq!(running[1]["arguments"]["approval"], "[redacted]");
    // Other arguments stay as they were.
    assert_eq!(running[0]["arguments"]["arguments"], fake);
}

/// Review of #6771: with "Allow for session" switched on, neither tool that
/// runs a reviewed command offers it, and a dialog that answers it anyway
/// is only an Allow: the next call asks again. The dialog is the one
/// `vrelay run` uses, the Mac's behind `phone::WithPhone` (Remote is off in
/// this home, so the Mac alone answers).
#[tokio::test(flavor = "multi_thread")]
async fn reviewed_calls_never_offer_allow_for_session() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-reviewed-no-session");
    let mut p = parts();
    p.tools = FakeTools::with(&["start_process", "approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    p.rules.session_allow_minutes = 10;
    let asker = FakeAsker::answering(Some(Waited::AllowForSession));
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let p = Parts {
        asker: Arc::new(crate::phone::WithPhone::new(
            asker.clone(),
            home,
            p.log.clone(),
        )),
        tools: p.tools,
        tokens: p.tokens,
        rng: p.rng,
        timing: p.timing,
        rules: p.rules,
        awake: p.awake,
        clock: p.clock,
        hooks: p.hooks,
        permissions: p.permissions,
        log: p.log,
    };
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    let grant = "Zg9".repeat(14);
    for (i, (tool, args)) in [
        ("run_reviewed_call", json!({"grant": grant})),
        ("run_reviewed_call", json!({"grant": grant})),
        ("approve_reviewed_call", json!({"approval": grant})),
        ("approve_reviewed_call", json!({"approval": grant})),
    ]
    .into_iter()
    .enumerate()
    {
        prepare_code(&mut c, &inner, &format!("p{i}"), &grant, "ls").await;
        c.call(&format!("n{i}"), tool, args);
        assert!(!c.result().await.is_error);
    }
    assert_eq!(
        asker.opened.load(Ordering::SeqCst),
        4,
        "a dialog was skipped"
    );
    assert_eq!(*asker.offered.lock().unwrap(), vec![false; 4]);
    for shown in asker.summaries.lock().unwrap().iter() {
        assert!(!shown.contains("session"), "{shown}");
    }
    // The control: the same rules offer it for a command.
    c.call("n4", "start_process", json!({"command": "git status"}));
    assert!(!c.result().await.is_error);
    assert_eq!(asker.offered.lock().unwrap().last(), Some(&true));
}

/// Review 1 (round 3): after a `shutdown` that could not write rules.toml,
/// `vrelay resume` (a request beside the reload) lets go of the pause it
/// held in memory, and access is on. A plain reload, a stale request and an
/// edit of the file never do.
#[tokio::test(flavor = "multi_thread")]
async fn resume_after_a_failed_shutdown_write_turns_access_on() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-resume");
    std::fs::write(crate::rules::rules_path(&dir), "paused = [").unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(inner.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    c.call("s1", "shutdown", json!({}));
    assert!(text(&c.result().await).contains("only until vrelay restarts"));
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    // status.json says it is a held pause.
    until("status.json to say paused", || {
        crate::status::loaded_paused(&dir, now_unix()) == Some(true)
    })
    .await;

    // The file is fixed and says not paused. A plain reload: still off.
    std::fs::write(crate::rules::rules_path(&dir), crate::rules::DEFAULT_RULES).unwrap();
    reloaded(&run, &dir).await;
    c.quiet_for(Duration::from_millis(200)).await;
    c.call("s2", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    // A request from long ago (a resume no agent answered): not a request.
    std::fs::write(
        dir.join(crate::status::RESUME_REQUEST),
        (crate::status::now_millis() - 1_000_000).to_string(),
    )
    .unwrap();
    reloaded(&run, &dir).await;
    assert!(!dir.join(crate::status::RESUME_REQUEST).exists());
    c.quiet_for(Duration::from_millis(200)).await;
    c.call("s3", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    assert_eq!(inner.count(), 0);

    // `vrelay resume`: the file says not paused and the request is there.
    crate::status::request_resume(&dir, crate::status::now_millis()).unwrap();
    reloaded(&run, &dir).await;
    assert!(!dir.join(crate::status::RESUME_REQUEST).exists());
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(!tools.is_empty()),
        other => panic!("{other:?}"),
    }
    assert_eq!(crate::status::loaded_paused(&dir, now_unix()), Some(false));
    c.call("s4", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
    // And it stays on: the hold is gone for good.
    reloaded(&run, &dir).await;
    c.call("s5", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
}

/// Review 3 (round 3): a reload that has read the file (not paused) and is
/// about to replace the rules in use cannot undo a `shutdown` that runs at
/// that moment. The shutdown waits its turn, then pauses; after it a call is
/// refused at once, even while a later reload is stuck.
#[tokio::test(flavor = "multi_thread")]
async fn a_reload_in_flight_cannot_undo_a_shutdown() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-race");
    crate::rules::load(&dir).unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let g = gate();
    p.hooks.reload_mid = Some(g.clone());
    let inner = p.tools.clone();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(inner.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    // A reload has read the file (paused = false) and waits to apply it.
    run.reload.send(()).await.unwrap();
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    c.call("s1", "shutdown", json!({}));
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Let that reload apply what it read. Without the turn, this would
    // overwrite the shutdown's pause.
    g.go.notify_one();
    let r = c.result().await;
    assert_eq!(r.call_id, "s1");
    assert!(!r.is_error, "{r:?}");
    // The reload that follows the answer is stuck at the same point.
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    c.call("s2", "read_file", json!({"path": "/a"}));
    let r = c.result().await;
    assert!(r.is_error && text(&r).contains("paused"), "{r:?}");
    assert_eq!(inner.count(), 0, "a call ran in the window");
    g.go.notify_one();
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
}

/// Review 3 (round 3), the other half: while a `shutdown` has paused the
/// rules in memory and not yet written the file, a reload (which reads the
/// file as it still is, not paused) waits, and a call is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_reload_between_the_pause_and_the_write_leaves_access_off() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-window");
    crate::rules::load(&dir).unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let g = gate();
    p.hooks.before_shutdown_write = Some(g.clone());
    let inner = p.tools.clone();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(inner.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    c.call("s1", "shutdown", json!({}));
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    // The file still says paused = false. A reload now must not read it
    // into the rules in use.
    assert!(!crate::rules::load_quietly(&dir).unwrap().paused);
    run.reload.send(()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    c.call("s2", "read_file", json!({"path": "/a"}));
    let r = c.result().await;
    assert_eq!(r.call_id, "s2");
    assert!(r.is_error && text(&r).contains("paused"), "{r:?}");
    g.go.notify_one();
    let r = c.result().await;
    assert_eq!(r.call_id, "s1");
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    assert!(crate::rules::load_quietly(&dir).unwrap().paused);
    assert_eq!(inner.count(), 0);
}

/// Review 4 (round 3): the dialogs close and `status.json` says paused as
/// part of the pause itself, while the tool list the reload waits for is
/// still slow.
#[tokio::test(flavor = "multi_thread")]
async fn shutdown_closes_dialogs_and_says_paused_at_once() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-dialogs");
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    p.asker = FakeAsker::answering(None);
    *p.asker.patience.lock().unwrap() = Some(WAIT);
    let asker = p.asker.clone();
    let hook = ListHook::new(p.tools.clone());
    let tools = Arc::new(crate::shutdown::WithShutdown::new(hook.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    // A command waits at its dialog.
    c.call("w1", "start_process", json!({"command": "ls"}));
    c.recv_pending().await;
    until("the dialog to open", || {
        asker.opened.load(Ordering::SeqCst) == 1
    })
    .await;
    until("status.json to say not paused", || {
        crate::status::loaded_paused(&dir, now_unix()) == Some(false)
    })
    .await;
    // The reload after the answer will be stuck listing tools.
    let g = gate();
    *hook.gate.lock().unwrap() = Some(g.clone());
    c.call("s1", "shutdown", json!({}));
    // Both answers arrive: the shutdown's, and the refused command's.
    let mut got = [c.result().await, c.result().await];
    got.sort_by(|a, b| a.call_id.cmp(&b.call_id));
    assert_eq!(got[0].call_id, "s1");
    assert_eq!(got[1].call_id, "w1");
    assert!(got[1].is_error);
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    // The reload is still waiting, yet the dialog is closed and the status
    // says paused. (The dialog notices its dismissal on its next look, a
    // moment after the link asks.)
    until("the dialog to close", || {
        asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    until("status.json to say paused", || {
        crate::status::loaded_paused(&dir, now_unix()) == Some(true)
    })
    .await;
    g.go.notify_one();
    // Lets the closed dialog's thread go.
    asker.set(Waited::Deny);
}

/// Review 6 (round 3): two `shutdown` calls answering at once. A reload that
/// runs while either is outstanding sends nothing; the relay hears about the
/// tools only after the last answer, not after the first.
#[tokio::test(flavor = "multi_thread")]
async fn two_shutdowns_at_once_hold_the_news_until_both_have_answered() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-two");
    crate::rules::load(&dir).unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let before_turn = gate();
    let after = gate();
    p.hooks.before_shutdown_turn = Some(before_turn.clone());
    p.hooks.after_shutdown = Some(after.clone());
    let tools = Arc::new(crate::shutdown::WithShutdown::new(p.tools.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    // Both calls are cleared, before either has paused anything.
    c.call("s1", "shutdown", json!({}));
    c.call("s2", "shutdown", json!({}));
    // Each has its `running` line on disk, so each is at the gate (or a
    // step from it) and neither has paused anything yet.
    until("both calls to be running", || {
        log_lines(&dir)
            .iter()
            .filter(|l| l["decision"] == "running")
            .count()
            == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    before_turn.go.notify_one();
    before_turn.go.notify_one();
    // Both have paused and written, and wait to hand over their answers.
    tokio::time::timeout(WAIT, after.reached.notified())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    // A reload now says nothing.
    reloaded(&run, &dir).await;
    c.quiet_for(Duration::from_millis(200)).await;
    // The first answer goes: its reload still says nothing, a second
    // answer is outstanding.
    after.go.notify_one();
    let first = c.result().await;
    assert!(["s1", "s2"].contains(&first.call_id.as_str()));
    c.quiet_for(Duration::from_millis(400)).await;
    // The second goes, and only then the news.
    after.go.notify_one();
    let second = c.result().await;
    assert_ne!(second.call_id, first.call_id);
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
}

// ------------------------------------------------------ round 4 tests

/// Review 1 (round 4): a `vrelay resume` request left on disk (its command
/// was Ctrl-C'd before the agent took it) cannot undo a later `shutdown`
/// whose file write failed. The shutdown deletes it before it pauses.
#[tokio::test(flavor = "multi_thread")]
async fn a_leftover_resume_request_cannot_undo_a_failed_shutdown() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-leftover");
    // rules.toml loads (so the reload after the answer reads it and would
    // take a request) but the write fails.
    crate::rules::load(&dir).unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    p.hooks.fail_rules_write = Some(Arc::new(AtomicBool::new(true)));
    let inner = p.tools.clone();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(inner.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    // A fresh request, made after the agent started and never answered.
    crate::status::request_resume(&dir, crate::status::now_millis()).unwrap();
    c.call("s1", "shutdown", json!({}));
    assert!(text(&c.result().await).contains("only until vrelay restarts"));
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    assert!(!dir.join(crate::status::RESUME_REQUEST).exists());
    // The file says not paused and is reloaded again: still off.
    reloaded(&run, &dir).await;
    c.quiet_for(Duration::from_millis(200)).await;
    c.call("s2", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    assert_eq!(inner.count(), 0);
}

/// Review 1 (round 4), the other half: a request from before the agent
/// started was meant for an agent that is gone; starting deletes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_request_from_before_the_agent_started_is_ignored() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-resume-before-start");
    crate::status::request_resume(&dir, crate::status::now_millis()).unwrap();
    assert!(dir.join(crate::status::RESUME_REQUEST).exists());
    let _run = start(&dir, &relay.url(), parts());
    let (_c, _) = relay.welcome().await;
    assert!(!dir.join(crate::status::RESUME_REQUEST).exists());
}

/// Review 2 (round 4): while a failed write holds the pause in memory only,
/// `status.json` says `held`, `vrelay status` says what that means, and once
/// the person resumes both go away.
#[tokio::test(flavor = "multi_thread")]
async fn a_held_pause_is_in_status_json_and_vrelay_status() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-held-status");
    std::fs::write(crate::rules::rules_path(&dir), "paused = [").unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(p.tools.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    assert!(!crate::status::held(&dir, now_unix()));
    c.call("s1", "shutdown", json!({}));
    c.result().await;
    until("status.json to say held", || {
        crate::status::held(&dir, now_unix())
    })
    .await;
    let raw: Value =
        serde_json::from_slice(&std::fs::read(crate::state::status_path(&dir)).unwrap()).unwrap();
    assert_eq!(raw["rules"]["held"], true);
    assert_eq!(raw["rules"]["paused"], true);
    let shown = crate::status::render(&dir, now_unix());
    assert!(shown.contains(crate::status::HELD_NOTE), "{shown}");
    // `vrelay resume`: gone from both.
    std::fs::write(crate::rules::rules_path(&dir), crate::rules::DEFAULT_RULES).unwrap();
    crate::status::request_resume(&dir, crate::status::now_millis()).unwrap();
    reloaded(&run, &dir).await;
    until("status.json to drop held", || {
        !crate::status::held(&dir, now_unix())
    })
    .await;
    assert!(!crate::status::render(&dir, now_unix()).contains(crate::status::HELD_NOTE));
}

/// Review 3 (round 4): the check "still paused?" and the empty tool list
/// that follows are one step under the turn. A `vrelay resume` that lands
/// between the reload and that step is applied first, and nothing sends the
/// relay an empty list afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_between_a_shutdowns_reload_and_its_news_is_not_overruled() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-gap");
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let g = gate();
    p.hooks.finish_gap = Some(g.clone());
    let hook = ListHook::new(p.tools.clone());
    let tools = Arc::new(crate::shutdown::WithShutdown::new(hook.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    // The reload after the answer cannot read the file (so it tells the
    // relay nothing, and the news is left to the step under test).
    *hook.corrupt.lock().unwrap() = Some(crate::rules::rules_path(&dir));
    c.call("s1", "shutdown", json!({}));
    assert!(!c.result().await.is_error);
    tokio::time::timeout(WAIT, g.reached.notified())
        .await
        .unwrap();
    // The failed reload is in `status.json` (so the next count is this
    // test's own), then `vrelay resume`: the file says not paused.
    until("the failed reload in status.json", || {
        crate::status::loaded_rules(&dir, now_unix()).is_some_and(|(_, _, e)| e.is_some())
    })
    .await;
    std::fs::write(crate::rules::rules_path(&dir), crate::rules::DEFAULT_RULES).unwrap();
    reloaded(&run, &dir).await;
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(!tools.is_empty()),
        other => panic!("{other:?}"),
    }
    // The shutdown's own step then finds access on, and says nothing.
    g.go.notify_one();
    c.quiet_for(Duration::from_millis(400)).await;
    c.call("s2", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
}

/// Review 4 (round 4): a `shutdown` call that dies after it has paused (here
/// a panic) does not leave the count of answering calls up, so a later
/// reload still tells the relay about its tools.
#[tokio::test(flavor = "multi_thread")]
async fn a_shutdown_that_dies_does_not_silence_later_reloads() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-panic");
    crate::rules::load(&dir).unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let boom = Arc::new(AtomicBool::new(true));
    p.hooks.panic_in_shutdown = Some(boom.clone());
    let tools = Arc::new(crate::shutdown::WithShutdown::new(p.tools.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    c.call("s1", "shutdown", json!({}));
    // It died before it wrote anything: the file still says not paused, the
    // rules in use say paused. A reload makes the rules the file's, and the
    // relay is told (a count left up would hold this back for good).
    // (Waits for the panic itself: a 500 ms sleep standing in for it ran
    // out first on a busy Mac, and the shutdown then finished.)
    until("the shutdown to die", || !boom.load(Ordering::SeqCst)).await;
    assert!(!crate::rules::load_quietly(&dir).unwrap().paused);
    run.reload.send(()).await.unwrap();
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(!tools.is_empty()),
        other => panic!("{other:?}"),
    }
}

/// Review 6 (round 4): the grant is in the format desktop-commander issues,
/// so the dialog can show it as it is; one made of characters the hand-made
/// invisible list misses (U+2065, U+FFF0) or anything else outside that
/// format never reaches a dialog or desktop-commander.
#[tokio::test(flavor = "multi_thread")]
async fn a_grant_outside_desktop_commanders_format_never_reaches_a_dialog() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-grant-format");
    let mut p = parts();
    p.tools = FakeTools::with(&["approve_reviewed_call"]);
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    let asker = p.asker.clone();
    let inner = p.tools.clone();
    let tools = Arc::new(crate::panel_tools::WithPanelTools::new(inner.clone()));
    let _run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    let blank = "\u{2065}".repeat(40);
    let fff0 = "\u{fff0}".repeat(40);
    let cyrillic = format!("{}\u{0430}", "a".repeat(42));
    for (i, grant) in [
        blank,
        fff0,
        cyrillic,
        "short".to_string(),
        "A".repeat(65),
        format!("{}=", "A".repeat(42)),
        format!("{} {}", "A".repeat(20), "B".repeat(20)),
    ]
    .iter()
    .enumerate()
    {
        let id = format!("g{i}");
        c.call(
            &id,
            "run_reviewed_call",
            json!({"grant": grant, "arguments": {"command": "ls"}}),
        );
        let r = c.result().await;
        assert!(r.is_error, "{grant:?}: {r:?}");
        assert!(text(&r).contains("Refused"), "{grant:?}: {}", text(&r));
    }
    assert_eq!(asker.opened.load(Ordering::SeqCst), 0, "a dialog opened");
    assert_eq!(inner.count(), 0);
    // One in the issued format: the dialog shows it as it is.
    let ok = "Zg9-_".repeat(8) + "abc";
    prepare_code(&mut c, &inner, "p-ok", &ok, "ls").await;
    c.call("ok", "run_reviewed_call", json!({"grant": ok}));
    assert!(!c.result().await.is_error);
    assert_eq!(asker.opened.load(Ordering::SeqCst), 1);
    assert!(asker.summaries.lock().unwrap()[0].contains(&ok));
}

/// Review 1 (round 5): whether a request counts is decided by its time and
/// the agent's memory, not by the file being removed. In a folder where the
/// file cannot be removed (read-only, which is also when the rules.toml write
/// fails), a request made before the shutdown stays on disk, is read by the
/// reload after the answer and by every later one, and never releases the
/// hold; a genuine `vrelay resume` made after the shutdown still does.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_cannot_be_removed_still_does_not_count() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-shutdown-readonly");
    crate::rules::load(&dir).unwrap();
    crate::status::FAIL_REMOVE_IN
        .lock()
        .unwrap()
        .push(dir.clone());
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    p.hooks.fail_rules_write = Some(Arc::new(AtomicBool::new(true)));
    let inner = p.tools.clone();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(inner.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    // A request made after the agent started, never answered.
    crate::status::request_resume(&dir, crate::status::now_millis()).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    c.call("s1", "shutdown", json!({}));
    assert!(text(&c.result().await).contains("only until vrelay restarts"));
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    // The file is still there (it cannot be removed), and is read again by
    // every reload: access stays off.
    assert!(dir.join(crate::status::RESUME_REQUEST).exists());
    reloaded(&run, &dir).await;
    reloaded(&run, &dir).await;
    c.quiet_for(Duration::from_millis(200)).await;
    assert!(dir.join(crate::status::RESUME_REQUEST).exists());
    c.call("s2", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    assert_eq!(inner.count(), 0);
    // A genuine `vrelay resume`, made after the shutdown: releases it.
    tokio::time::sleep(Duration::from_millis(20)).await;
    crate::status::request_resume(&dir, crate::status::now_millis()).unwrap();
    reloaded(&run, &dir).await;
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(!tools.is_empty()),
        other => panic!("{other:?}"),
    }
    c.call("s3", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
    crate::status::FAIL_REMOVE_IN
        .lock()
        .unwrap()
        .retain(|d| d != &dir);
}

/// Round 5 re-review, note 1: a request is honoured once and its file is left
/// on disk (it cannot be removed). A second shutdown whose write fails then
/// holds the pause again, and the leftover file, read by every reload, does
/// not release that second hold.
#[tokio::test(flavor = "multi_thread")]
async fn an_honoured_request_left_on_disk_does_not_release_a_later_hold() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-honoured-left");
    crate::rules::load(&dir).unwrap();
    crate::status::FAIL_REMOVE_IN
        .lock()
        .unwrap()
        .push(dir.clone());
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    p.hooks.fail_rules_write = Some(Arc::new(AtomicBool::new(true)));
    let inner = p.tools.clone();
    let tools = Arc::new(crate::shutdown::WithShutdown::new(inner.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    // First shutdown: the write fails, the pause is held.
    c.call("s1", "shutdown", json!({}));
    assert!(text(&c.result().await).contains("only until vrelay restarts"));
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    // A genuine resume releases it; its file cannot be removed and stays.
    tokio::time::sleep(Duration::from_millis(20)).await;
    crate::status::request_resume(&dir, crate::status::now_millis()).unwrap();
    reloaded(&run, &dir).await;
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(!tools.is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(dir.join(crate::status::RESUME_REQUEST).exists());
    c.call("r1", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
    // Second shutdown, write fails again: held again.
    tokio::time::sleep(Duration::from_millis(20)).await;
    c.call("s2", "shutdown", json!({}));
    assert!(text(&c.result().await).contains("only until vrelay restarts"));
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    // The old file is still there, and read by every reload: still off.
    assert!(dir.join(crate::status::RESUME_REQUEST).exists());
    reloaded(&run, &dir).await;
    reloaded(&run, &dir).await;
    c.quiet_for(Duration::from_millis(200)).await;
    c.call("r2", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    crate::status::FAIL_REMOVE_IN
        .lock()
        .unwrap()
        .retain(|d| d != &dir);
}

/// Round 5 re-review, note 3: a `vrelay resume` whose request is not after
/// the shutdown (here dated before it; the same millisecond is refused the
/// same way, `a_resume_request_counts_only_when_after_not_before...`) is
/// refused, and running `vrelay resume` again, which stamps a new time,
/// works.
#[tokio::test(flavor = "multi_thread")]
async fn running_resume_again_after_a_refused_request_works() {
    let mut relay = FakeRelay::start().await;
    let dir = registered("l-resume-again");
    crate::rules::load(&dir).unwrap();
    let mut p = parts();
    p.rules = toml::from_str(crate::rules::DEFAULT_RULES).unwrap();
    p.hooks.fail_rules_write = Some(Arc::new(AtomicBool::new(true)));
    let tools = Arc::new(crate::shutdown::WithShutdown::new(p.tools.clone()));
    let run = start_with(&dir, &relay.url(), p, tools);
    let (mut c, _) = relay.welcome().await;
    let before_shutdown = crate::status::now_millis();
    tokio::time::sleep(Duration::from_millis(20)).await;
    c.call("s1", "shutdown", json!({}));
    assert!(text(&c.result().await).contains("only until vrelay restarts"));
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(tools.is_empty(), "{tools:?}"),
        other => panic!("{other:?}"),
    }
    // A resume stamped before the shutdown (a clock set back, say): refused,
    // and the agent still says access is off.
    crate::status::request_resume(&dir, before_shutdown).unwrap();
    reloaded(&run, &dir).await;
    c.quiet_for(Duration::from_millis(200)).await;
    assert_eq!(crate::status::loaded_paused(&dir, now_unix()), Some(true));
    c.call("s2", "read_file", json!({"path": "/a"}));
    assert!(text(&c.result().await).contains("paused"));
    // Run again: a new stamp, after the shutdown.
    tokio::time::sleep(Duration::from_millis(20)).await;
    crate::status::request_resume(&dir, crate::status::now_millis()).unwrap();
    reloaded(&run, &dir).await;
    match c.recv().await {
        ToRelay::ToolsChanged { tools } => assert!(!tools.is_empty()),
        other => panic!("{other:?}"),
    }
    assert_eq!(crate::status::loaded_paused(&dir, now_unix()), Some(false));
    c.call("s3", "read_file", json!({"path": "/a"}));
    assert!(!c.result().await.is_error);
}
