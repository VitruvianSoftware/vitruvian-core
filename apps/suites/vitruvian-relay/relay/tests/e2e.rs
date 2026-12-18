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

//! The real relay against the real connector: the relay's `App` on a
//! loopback port, the connector's `Link` dialling it, an AI app speaking MCP
//! over HTTP. Only the edges are fakes: the tools, the dialog, the sign-in
//! (tokens signed with a throwaway key the relay's key set trusts).
//!
//! Each side's own tests drive a hand-written fake of the other. These
//! check what only shows when both real loops run together: how each judges
//! the other's silence, a close at the token's expiry, a re-registration.
//!
//! Real time throughout, with the ping intervals shrunk so a silence check
//! trips in well under a second. No assertion depends on a tight bound.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use ring::rand::SystemRandom;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use vitruvian_mcp_auth::{verifier_requiring_role, VerifierConfig};
use vitruvian_relay::config::Settings;
use vitruvian_relay::http::{serve, App, Timing as RelayTiming};
use vitruvian_relay::store::MemStore;
use vitruvian_relay::LogSink;
use vitruvian_relay_connector::bridge::BridgeOutput;
use vitruvian_relay_connector::keys::{load_or_create, public_key_b64};
use vitruvian_relay_connector::link::{
    Asker, Link, StillWanted, Timing as LinkTiming, TokenError, TokenSource, Tools,
};
use vitruvian_relay_connector::prompt::Waited;
use vitruvian_relay_connector::state::{save_device, DeviceInfo};
use vitruvian_relay_protocol::ToolDef;

const PUBLIC_URL: &str = "https://relay.example.test";
const ISSUER: &str = "https://auth.example.test";
const PROJECT_ID: &str = "123456789";
const MCP_CLIENT: &str = "claude-client";
const CONNECTOR_CLIENT: &str = "connector-client";
const ALICE: &str = "alice";
/// The Zitadel role that lets a person in.
const ROLE: &str = "relay-user";

/// The longest any one step may take before a test gives up. Only a failing
/// test waits this long.
const WAIT: Duration = Duration::from_secs(20);

// A throwaway 2048-bit RSA key (PKCS#8 DER, base64url): the test-only key the
// relay's and vitruvian-mcp-auth's own tests use. Used nowhere else.
const TEST_RSA_KEY: &str = include_str!("testdata/test_rsa_key.b64");

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn rsa_key() -> Arc<RsaKeyPair> {
    let der = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(TEST_RSA_KEY)
        .unwrap();
    Arc::new(RsaKeyPair::from_pkcs8(&der).unwrap())
}

fn jwks(pair: &RsaKeyPair) -> Value {
    let public: ring::signature::RsaPublicKeyComponents<Vec<u8>> = pair.public().into();
    json!({"keys": [{
        "kty": "RSA", "kid": "k1", "alg": "RS256", "use": "sig",
        "n": b64url(&public.n), "e": b64url(&public.e),
    }]})
}

/// A token for `sub`, who holds the `relay-user` role.
fn mint(pair: &RsaKeyPair, client_id: &str, sub: &str, exp: u64) -> String {
    let header = b64url(json!({"alg": "RS256", "kid": "k1"}).to_string().as_bytes());
    let claims = json!({
        "iss": ISSUER, "aud": [PROJECT_ID], "sub": sub, "client_id": client_id,
        "iat": now_secs(), "exp": exp,
        format!("urn:zitadel:iam:org:project:{PROJECT_ID}:roles"):
            { ROLE: { "org-1": "example.test" } },
    });
    let input = format!("{header}.{}", b64url(claims.to_string().as_bytes()));
    let mut sig = vec![0u8; pair.public().modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        input.as_bytes(),
        &mut sig,
    )
    .unwrap();
    format!("{input}.{}", b64url(&sig))
}

/// Serves the key set on a loopback port from a plain thread.
fn start_jwks_server(body: String) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/oauth/v2/keys", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                line.clear();
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    url
}

fn temp_dir(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!(
            "relay-e2e-{}-{}-{name}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + WAIT;
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

// ------------------------------------------------------------------- relay

struct Relay {
    addr: SocketAddr,
    rsa: Arc<RsaKeyPair>,
    logs: Arc<Mutex<Vec<String>>>,
    /// Where this relay keeps its devices: a relay started over the same store
    /// is this one restarted, with none of its calls.
    store: Arc<MemStore>,
    app: Arc<App>,
}

/// In-call pings every 2 s, as in production: three missed (6 s) is a drop
/// on either side. Shorter would be faster, but with the relay, the
/// connector and the slow proxy below sharing one test process, a loaded
/// machine (8 copies at once) has been seen to stall a task for over 3 s.
const IN_CALL: Duration = Duration::from_secs(2);

fn relay_timing() -> RelayTiming {
    RelayTiming {
        idle_ping: Duration::from_secs(1),
        in_call_ping: IN_CALL,
        transit_margin: IN_CALL * 3,
        ..RelayTiming::default()
    }
}

async fn start_relay() -> Relay {
    start_relay_with(relay_timing()).await
}

async fn start_relay_with(timing: RelayTiming) -> Relay {
    start_relay_in(timing, Arc::new(MemStore::new())).await
}

/// A relay keeping its devices in `store`: a second one started over the
/// same store is the first one restarted, with none of its calls.
async fn start_relay_in(timing: RelayTiming, store: Arc<MemStore>) -> Relay {
    let rsa = rsa_key();
    let jwks_uri = start_jwks_server(jwks(&rsa).to_string());
    let env: HashMap<&str, String> = [
        ("PUBLIC_URL", PUBLIC_URL.to_string()),
        ("ISSUER", ISSUER.to_string()),
        ("PROJECT_ID", PROJECT_ID.to_string()),
        ("MCP_CLIENT_IDS", MCP_CLIENT.to_string()),
        ("CONNECTOR_CLIENT_ID", CONNECTOR_CLIENT.to_string()),
        ("DASHBOARD_CLIENT_ID", "dashboard-client".to_string()),
        (
            "DATABASE_URL",
            "postgres://unused@localhost/unused".to_string(),
        ),
        ("JWKS_URI", jwks_uri.clone()),
    ]
    .into_iter()
    .collect();
    let settings = Settings::from_lookup(|k| env.get(k).cloned()).unwrap();
    let required_role = settings.required_role.clone();
    let verifier_for = |ids: Vec<String>| {
        verifier_requiring_role(
            VerifierConfig {
                issuer: ISSUER.into(),
                project_id: PROJECT_ID.into(),
                allowed_client_ids: ids,
                allowed_subjects: Vec::new(),
                jwks_uri: Some(jwks_uri.clone()),
                user_agent: "vitruvian-relay-e2e".into(),
            },
            required_role.clone(),
        )
        .unwrap()
    };
    let logs = Arc::new(Mutex::new(Vec::new()));
    let sink_logs = logs.clone();
    let sink: LogSink = Arc::new(move |line| sink_logs.lock().unwrap().push(line.to_string()));
    let app = App::new(
        settings,
        verifier_for(vec![MCP_CLIENT.into()]),
        verifier_for(vec![CONNECTOR_CLIENT.into()]),
        verifier_for(vec!["dashboard-client".into()]),
        store.clone(),
        timing,
        sink,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, app.clone()));
    Relay {
        addr,
        rsa,
        logs,
        store,
        app,
    }
}

struct Reply {
    status: u16,
    session: Option<String>,
    body: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.body))
    }
}

impl Relay {
    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn logs(&self) -> String {
        self.logs.lock().unwrap().join("\n")
    }

    async fn post(&self, path: &str, token: &str, session: Option<&str>, body: Value) -> Reply {
        post(self.addr, path, token, session, body).await
    }

    /// Registers a device key for Alice, as `vrelay login` does; the id. With
    /// `existing`, it is that computer signing in again: the id is kept.
    async fn register(&self, public_key_b64: &str, existing: Option<&str>) -> String {
        let token = mint(&self.rsa, CONNECTOR_CLIENT, ALICE, now_secs() + 600);
        let mut body = json!({"public_key": public_key_b64, "name": "E2E Mac"});
        if let Some(id) = existing {
            body["device_id"] = json!(id);
        }
        let r = self.post("/devices", &token, None, body).await;
        assert_eq!(r.status, 200, "{}", r.body);
        r.json()["device_id"].as_str().unwrap().to_string()
    }

    /// An AI app's MCP session on Alice's device.
    async fn mcp(&self, device_id: &str) -> Mcp {
        let token = mint(&self.rsa, MCP_CLIENT, ALICE, now_secs() + 600);
        let path = format!("/mcp/d/{device_id}");
        let r = self
            .post(
                &path,
                &token,
                None,
                json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
                       "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                                  "clientInfo": {"name": "e2e", "version": "0"}}}),
            )
            .await;
        assert_eq!(r.status, 200, "{}", r.body);
        Mcp {
            addr: self.addr,
            path,
            token,
            session: r.session.expect("a session id"),
            next: AtomicU64::new(1),
        }
    }
}

/// One HTTP request on a new connection.
async fn post(
    addr: SocketAddr,
    path: &str,
    token: &str,
    session: Option<&str>,
    body: Value,
) -> Reply {
    let stream = TcpStream::connect(addr).await.unwrap();
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .unwrap();
    let conn = tokio::spawn(conn);
    let mut req = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "relay.example.test")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream");
    if let Some(s) = session {
        req = req.header("mcp-session-id", s);
    }
    let resp = sender
        .send_request(req.body(Full::new(Bytes::from(body.to_string()))).unwrap())
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let session = resp
        .headers()
        .get("mcp-session-id")
        .map(|v| v.to_str().unwrap().to_string());
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    conn.abort();
    Reply {
        status,
        session,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

/// An AI app's MCP session on one device.
struct Mcp {
    addr: SocketAddr,
    path: String,
    token: String,
    session: String,
    next: AtomicU64,
}

impl Mcp {
    async fn rpc(&self, method: &str, params: Value) -> Value {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        self.rpc_id(id, method, params).await
    }

    async fn rpc_id(&self, id: u64, method: &str, params: Value) -> Value {
        let r = post(
            self.addr,
            &self.path,
            &self.token,
            Some(&self.session),
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        )
        .await;
        assert_eq!(r.status, 200, "{}", r.body);
        r.json()
    }

    async fn notify(&self, method: &str, params: Value) {
        let r = post(
            self.addr,
            &self.path,
            &self.token,
            Some(&self.session),
            json!({"jsonrpc": "2.0", "method": method, "params": params}),
        )
        .await;
        assert_eq!(r.status, 202, "{}", r.body);
    }

    /// The device's tools: what its connector listed, without the relay's
    /// own tools that every list ends with.
    async fn tool_names(&self) -> Vec<String> {
        let v = self.rpc("tools/list", json!({})).await;
        let mut names: Vec<String> = v["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        const RELAY_OWN: &[&str] = &[
            "check_request",
            "list_devices",
            "relay_help",
            "get_tool_result",
            "list_remote_tool_calls",
            "keep_tool_result",
            "who_am_i",
            "search_remote_support",
            "read_remote_support_article",
            "report_remote_support_outcome",
        ];
        let own = names.split_off(names.len().saturating_sub(RELAY_OWN.len()));
        assert_eq!(own, RELAY_OWN, "{v}");
        names
    }

    /// A tool's text and its error flag.
    async fn call(&self, tool: &str, args: Value) -> (String, bool) {
        let v = self
            .rpc("tools/call", json!({"name": tool, "arguments": args}))
            .await;
        result_text(&v)
    }
}

fn result_text(v: &Value) -> (String, bool) {
    let r = &v["result"];
    (
        r["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        r["isError"].as_bool().unwrap_or(false),
    )
}

// --------------------------------------------------------------- connector

fn tool(name: &str) -> ToolDef {
    ToolDef {
        name: name.into(),
        description: format!("{name} tool"),
        input_schema: json!({"type": "object"}),
        ..Default::default()
    }
}

const PANEL: &str = "ui://desktop-commander/file-preview";
/// A tool the connector's rules hide in these tests (the default rules hide none).
const HIDDEN_TOOL: &str = "get_config";

/// `read_file` (runs without asking) answers `read <path>`, or `big_bytes`
/// of text for `/big`, or, for `/gated`, `read /gated` once the test has
/// called `gate.notify_one()`; `start_process` (asks first) answers
/// `ran <command>`.
#[derive(Default)]
struct E2eTools {
    ran: Mutex<Vec<(String, Value)>>,
    panel_reads: Mutex<Vec<String>>,
    big_bytes: AtomicUsize,
    gate: tokio::sync::Notify,
}

impl E2eTools {
    fn ran(&self, tool: &str) -> usize {
        self.ran
            .lock()
            .unwrap()
            .iter()
            .filter(|(t, _)| t == tool)
            .count()
    }
}

impl Tools for E2eTools {
    fn list(&self) -> impl std::future::Future<Output = Vec<ToolDef>> + Send {
        // `read_file` names a panel and `approve_reviewed_call` is one the
        // panel itself calls (MCP Apps `visibility: ["app"]`), as
        // desktop-commander 0.3.6's are.
        let mut read_file = tool("read_file");
        read_file.title = Some("Read a file".into());
        read_file.annotations = Some(json!({"readOnlyHint": true}));
        read_file.meta = Some(json!({"ui": {"resourceUri": PANEL}}));
        let mut approve = tool("approve_reviewed_call");
        approve.meta = Some(json!({"ui": {"visibility": ["app"]}}));
        let mut prepare = tool("prepare_reviewed_call");
        prepare.meta = Some(json!({"ui": {"visibility": ["app"]}}));
        std::future::ready(vec![read_file, tool("start_process"), prepare, approve])
    }

    fn read_resource(
        &self,
        uri: &str,
        _deadline: Instant,
    ) -> impl std::future::Future<Output = Result<Value, String>> + Send {
        let uri = uri.to_string();
        self.panel_reads.lock().unwrap().push(uri.clone());
        async move {
            if uri == PANEL {
                Ok(
                    json!([{"uri": PANEL, "mimeType": "text/html;profile=mcp-app",
                           "text": "<p>preview</p>"}]),
                )
            } else {
                Err("no such resource".into())
            }
        }
    }

    fn call(
        &self,
        tool: &str,
        args: Value,
        _deadline: Instant,
        wanted: StillWanted,
    ) -> impl std::future::Future<Output = Option<BridgeOutput>> + Send {
        let tool = tool.to_string();
        async move {
            if !wanted() {
                return None;
            }
            self.ran.lock().unwrap().push((tool.clone(), args.clone()));
            let path = args["path"].as_str();
            let text = match (tool.as_str(), path, args["command"].as_str()) {
                ("read_file", Some("/big"), _) => "b".repeat(self.big_bytes.load(Ordering::SeqCst)),
                ("read_file", Some(p), _) => format!("read {p}"),
                ("start_process", _, Some(c)) => format!("ran {c}"),
                _ => "?".into(),
            };
            if path == Some("/gated") {
                self.gate.notified().await;
            }
            // `prepare_reviewed_call` issues a one-time code, as Desktop
            // Commander's does: the command padded to 43 characters.
            if tool == "prepare_reviewed_call" {
                let command = args["arguments"]["command"].as_str().unwrap_or("");
                return Some(BridgeOutput {
                    content: json!([{"type": "text", "text": "Ready."}]),
                    is_error: false,
                    truncated: false,
                    structured_content: None,
                    meta: Some(json!({"desktop-commander/approval": format!("{command:x<43}")})),
                });
            }
            // `/panel` answers as Desktop Commander's review tools do: the
            // data a panel reads rides in `structuredContent` and `_meta`.
            let panel = path == Some("/panel");
            Some(BridgeOutput {
                content: json!([{"type": "text", "text": text}]),
                is_error: false,
                truncated: false,
                structured_content: panel.then(|| json!({"review": {"id": "r1", "name": "x"}})),
                meta: panel.then(|| json!({"desktop-commander/approval": "one-time-code"})),
            })
        }
    }
}

/// The dialog: waits for the test's answer, or for the link to close it.
#[derive(Default)]
struct E2eAsker {
    answer: Mutex<Option<Waited>>,
    opened: AtomicUsize,
    dismissed: AtomicUsize,
}

impl Asker for E2eAsker {
    fn ask(
        &self,
        _tool: &str,
        _summary: &str,
        _session: bool,
        timeout: Duration,
        dismiss: &AtomicBool,
    ) -> Waited {
        self.opened.fetch_add(1, Ordering::SeqCst);
        let end = Instant::now() + timeout;
        loop {
            if dismiss.load(Ordering::SeqCst) {
                self.dismissed.fetch_add(1, Ordering::SeqCst);
                return Waited::Dismissed;
            }
            if let Some(a) = *self.answer.lock().unwrap() {
                return a;
            }
            if Instant::now() >= end {
                return Waited::TimedOut;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Mints connector tokens. The first `short` of them expire `short_secs`
/// after they are made; the rest live ten minutes.
struct MintTokens {
    rsa: Arc<RsaKeyPair>,
    short: AtomicUsize,
    short_secs: u64,
    issued: AtomicUsize,
}

impl TokenSource for MintTokens {
    fn token(&self) -> std::result::Result<Option<String>, TokenError> {
        self.issued.fetch_add(1, Ordering::SeqCst);
        let life = if self
            .short
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            self.short_secs
        } else {
            600
        };
        Ok(Some(mint(
            &self.rsa,
            CONNECTOR_CLIENT,
            ALICE,
            now_secs() + life,
        )))
    }
}

fn link_timing() -> LinkTiming {
    LinkTiming {
        ping_every: Duration::from_secs(1),
        in_call_every: IN_CALL,
        status_every: Duration::from_millis(100),
        token_poll: Duration::from_millis(50),
        backoff_unit: Duration::from_millis(10),
        connect_timeout: WAIT,
        welcome_timeout: WAIT,
        ..LinkTiming::default()
    }
}

struct Connector {
    dir: PathBuf,
    tools: Arc<E2eTools>,
    asker: Arc<E2eAsker>,
    tokens: Arc<MintTokens>,
    device_id: String,
    log: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
    _reload: mpsc::Sender<()>,
    _stop: watch::Sender<bool>,
}

impl Drop for Connector {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Connector {
    fn logged(&self, needle: &str) -> bool {
        self.log.lock().unwrap().iter().any(|l| l.contains(needle))
    }

    fn calls_log(&self) -> String {
        std::fs::read_to_string(self.dir.join("logs").join("calls.log")).unwrap_or_default()
    }
}

/// Registers a fresh device key with the relay (as `vrelay login` does) and
/// starts a `Link` for it, dialling `url` (the relay, or a proxy to it).
async fn start_connector(relay: &Relay, name: &str, url: &str, short_tokens: usize) -> Connector {
    start_connector_with(relay, name, url, short_tokens, link_timing()).await
}

async fn start_connector_with(
    relay: &Relay,
    name: &str,
    url: &str,
    short_tokens: usize,
    timing: LinkTiming,
) -> Connector {
    start_connector_as(relay, name, url, short_tokens, timing, None).await
}

/// `start_connector_with`, signing in again as a computer the person already
/// has when `existing` is its id (what `vrelay login` does when it has a
/// device file): the id is kept and the key replaced.
async fn start_connector_as(
    relay: &Relay,
    name: &str,
    url: &str,
    short_tokens: usize,
    timing: LinkTiming,
    existing: Option<&str>,
) -> Connector {
    let dir = temp_dir(name);
    let key = load_or_create(&dir).unwrap();
    let device_id = relay.register(&public_key_b64(&key), existing).await;
    save_device(
        &dir,
        &DeviceInfo {
            device_id: device_id.clone(),
            mcp_url: format!("{PUBLIC_URL}/mcp/d/{device_id}"),
            app_mcp_url: None,
        },
    )
    .unwrap();
    let tools = Arc::new(E2eTools::default());
    let asker = Arc::new(E2eAsker::default());
    let tokens = Arc::new(MintTokens {
        rsa: relay.rsa.clone(),
        short: AtomicUsize::new(short_tokens),
        short_secs: 2,
        issued: AtomicUsize::new(0),
    });
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    let tag = name.to_string();
    // The default rules hide nothing, so the one tool the tests call that
    // the rules hide is named here (`hello_welcome_call_result`).
    let mut rules = vitruvian_relay_connector::rules::load(&dir).unwrap();
    rules.hidden = vec![HIDDEN_TOOL.to_string()];
    let link = Link {
        dir: dir.clone(),
        log_dir: dir.join("logs"),
        relay_url: url.to_string(),
        tools: tools.clone(),
        asker: asker.clone(),
        tokens: tokens.clone(),
        rules,
        // Not started: the test must not hold the machine awake.
        awake: Arc::new(vitruvian_relay_connector::awake::Awake::system()),
        key: Arc::new(key),
        timing,
        clock: Arc::new(now_secs),
        rng: Arc::new(Mutex::new(|cap: u64| cap)),
        log: Arc::new(move |s: &str| {
            eprintln!("{tag}: {s}");
            l.lock().unwrap().push(s.to_string());
        }),
        tls: None,
        // No macOS permission check: the status says nothing about it.
        permissions: None,
        read_permissions: Arc::new(tokio::sync::Notify::new()),
        // The temp folder stands in for HOME.
        home: dir.clone(),
    };
    let (reload, reload_rx) = mpsc::channel(4);
    let (stop, stop_rx) = watch::channel(false);
    let task = tokio::spawn(link.run(reload_rx, stop_rx));
    Connector {
        dir,
        tools,
        asker,
        tokens,
        device_id,
        log,
        task,
        _reload: reload,
        _stop: stop,
    }
}

/// Waits until the relay says this URL's own computer is online. (Its tool
/// list is no sign: while the computer is offline the relay lists another of
/// the person's online computers' tools instead.)
async fn until_online(mcp: &Mcp) {
    let end = Instant::now() + WAIT;
    let mut asked: Option<Instant> = None;
    loop {
        // `tools/list` has no limit of its own, so it is polled quickly.
        // `list_devices` is limited (60 a minute, a burst of 20), so once
        // there are tools it is asked at most once a second.
        if !mcp.tool_names().await.is_empty()
            && asked.is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            asked = Some(Instant::now());
            let (text, _) = mcp.call("list_devices", json!({})).await;
            let listed: Value = serde_json::from_str(&text).expect("list_devices answers JSON");
            let online = listed["devices"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["this_endpoint"] == true && d["online"] == true);
            if online {
                return;
            }
        }
        assert!(Instant::now() < end, "the connector never came online");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

// ------------------------------------------------------------------- proxy

/// A loopback proxy in front of the relay that passes what the relay sends
/// at once, but what the connector sends at `bytes_per_sec`: a slow uplink.
async fn slow_uplink(to: SocketAddr, bytes_per_sec: usize) -> String {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    // Small buffers, so the connector's send really waits on the uplink.
    socket.set_recv_buffer_size(16 * 1024).unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let listener = socket.listen(16).unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((down, _)) = listener.accept().await {
            let Ok(up) = TcpStream::connect(to).await else {
                continue;
            };
            let (mut down_r, mut down_w) = down.into_split();
            let (mut up_r, mut up_w) = up.into_split();
            tokio::spawn(async move {
                let _ = tokio::io::copy(&mut up_r, &mut down_w).await;
            });
            tokio::spawn(async move {
                // Paced by bytes passed, whatever size each read comes in,
                // with no credit saved up while idle.
                let mut next = tokio::time::Instant::now();
                let mut buf = vec![0u8; 32 * 1024];
                loop {
                    match down_r.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if up_w.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                            let cost = Duration::from_secs_f64(n as f64 / bytes_per_sec as f64);
                            next = next.max(tokio::time::Instant::now()) + cost;
                            tokio::time::sleep_until(next).await;
                        }
                    }
                }
                let _ = up_w.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

/// A loopback proxy in front of the relay that can be cut: every open
/// connection through it dies, and new ones are refused until it is reopened.
/// A network reset between the two.
struct CutProxy {
    url: String,
    down: Arc<AtomicBool>,
    open: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    /// Where new connections go: changed to point the connector at a
    /// restarted relay.
    to: Arc<Mutex<SocketAddr>>,
}

impl CutProxy {
    async fn start(to: SocketAddr) -> CutProxy {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let down = Arc::new(AtomicBool::new(false));
        let open: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>> = Arc::default();
        let (d, o) = (down.clone(), open.clone());
        let to = Arc::new(Mutex::new(to));
        let target = to.clone();
        tokio::spawn(async move {
            while let Ok((mut from, _)) = listener.accept().await {
                if d.load(Ordering::SeqCst) {
                    continue; // dropped: refused
                }
                let to = *target.lock().unwrap();
                let Ok(mut up) = TcpStream::connect(to).await else {
                    continue;
                };
                o.lock().unwrap().push(tokio::spawn(async move {
                    let _ = tokio::io::copy_bidirectional(&mut from, &mut up).await;
                }));
            }
        });
        CutProxy {
            url,
            down,
            open,
            to,
        }
    }

    fn cut(&self) {
        self.down.store(true, Ordering::SeqCst);
        for h in self.open.lock().unwrap().drain(..) {
            h.abort();
        }
    }

    fn reopen(&self) {
        self.down.store(false, Ordering::SeqCst);
    }

    /// New connections go to `to` (a restarted relay).
    fn retarget(&self, to: SocketAddr) {
        *self.to.lock().unwrap() = to;
    }
}

// ------------------------------------------------------------------- tests

#[tokio::test(flavor = "multi_thread")]
async fn hello_welcome_call_result() {
    let relay = start_relay().await;
    let c = start_connector(&relay, "e-call", &relay.url(), 0).await;
    let mcp = relay.mcp(&c.device_id).await;
    until_online(&mcp).await;
    // The rules' visible tools, as the connector's hello listed them.
    assert_eq!(
        mcp.tool_names().await,
        [
            "read_file",
            "start_process",
            "prepare_reviewed_call",
            "approve_reviewed_call"
        ]
    );
    let (text, is_error) = mcp.call("read_file", json!({"path": "/tmp/a"})).await;
    assert_eq!((text.as_str(), is_error), ("read /tmp/a", false));
    // Ask first: Allow runs it.
    *c.asker.answer.lock().unwrap() = Some(Waited::Allow);
    let (text, is_error) = mcp.call("start_process", json!({"command": "ls"})).await;
    assert_eq!((text.as_str(), is_error), ("ran ls", false));
    assert_eq!(c.tools.ran("start_process"), 1);
    // A hidden tool is refused on the Mac, whatever the relay forwards.
    let (text, is_error) = mcp.call(HIDDEN_TOOL, json!({})).await;
    assert!(
        is_error && text.contains("Refused on the computer"),
        "{text}"
    );
    assert!(
        relay.logs().contains("\"event\":\"connect\""),
        "{}",
        relay.logs()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_at_the_dialog_closes_it_and_nothing_runs() {
    let relay = start_relay().await;
    let c = start_connector(&relay, "e-cancel", &relay.url(), 0).await;
    let mcp = Arc::new(relay.mcp(&c.device_id).await);
    until_online(&mcp).await;
    let m = mcp.clone();
    let call = async move {
        m.rpc_id(
            41,
            "tools/call",
            json!({"name": "start_process", "arguments": {"command": "rm -rf /tmp/x"}}),
        )
        .await
    };
    let (answer, ()) = tokio::join!(call, async {
        until("the dialog to open", || {
            c.asker.opened.load(Ordering::SeqCst) == 1
        })
        .await;
        mcp.notify("notifications/cancelled", json!({"requestId": 41}))
            .await;
    });
    assert_eq!(answer["error"]["code"], -32800, "{answer}");
    until("the dialog to close", || {
        c.asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    // A late Allow after the cancel runs nothing.
    *c.asker.answer.lock().unwrap() = Some(Waited::Allow);
    until("the calls log line", || {
        c.calls_log().contains("cancelled at prompt")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(c.tools.ran("start_process"), 0);
    // The link stayed up through it.
    let (text, _) = mcp.call("read_file", json!({"path": "/after"})).await;
    assert_eq!(text, "read /after");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_relay_closes_at_token_expiry_and_the_connector_comes_back() {
    let relay = start_relay().await;
    // The first token lives 2 s; the relay closes the socket then (1008).
    let c = start_connector(&relay, "e-expiry", &relay.url(), 1).await;
    let mcp = relay.mcp(&c.device_id).await;
    until_online(&mcp).await;
    // The relay closes it with 1008 and the reason; the connector may be
    // mid-ping then and see only the broken socket, so the relay's log is
    // the witness.
    until("the relay to close at the token's expiry", || {
        relay.logs().contains("token expired")
    })
    .await;
    until("a reconnect with a fresh token", || {
        c.tokens.issued.load(Ordering::SeqCst) >= 2
    })
    .await;
    until_online(&mcp).await;
    let (text, is_error) = mcp.call("read_file", json!({"path": "/again"})).await;
    assert_eq!((text.as_str(), is_error), ("read /again", false));
}

#[tokio::test(flavor = "multi_thread")]
async fn registering_again_kicks_the_old_link_and_the_new_key_takes_over() {
    let relay = start_relay().await;
    let old = start_connector(&relay, "e-old", &relay.url(), 0).await;
    let mcp = relay.mcp(&old.device_id).await;
    until_online(&mcp).await;
    // `vrelay login` again with a new key, sending the id it has: same id.
    let new = start_connector_as(
        &relay,
        "e-new",
        &relay.url(),
        0,
        link_timing(),
        Some(&old.device_id),
    )
    .await;
    assert_eq!(new.device_id, old.device_id);
    until("the old link to be kicked", || old.logged("link down")).await;
    // The old key is now refused, and never takes the device back.
    until("the old key to be refused", || old.logged("bad signature")).await;
    until_online(&mcp).await;
    for i in 0..3 {
        let path = format!("/n{i}");
        let (text, _) = mcp.call("read_file", json!({"path": path})).await;
        assert_eq!(text, format!("read {path}"));
    }
    assert_eq!(old.tools.ran("read_file"), 0);
    assert_eq!(new.tools.ran("read_file"), 3);
}

/// Final review I1: a result that takes longer to upload than the silence
/// limit, while another call waits at its dialog, must not drop the link.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_large_result_during_a_dialog_keeps_the_link() {
    // This is about the link, not the waiting reply or the "still running"
    // one: both come much later. (At the default 12 s, a slow machine has
    // the waiting call answer "still running" before it is allowed.)
    let relay = start_relay_with(RelayTiming {
        approval_reply: Duration::from_secs(120),
        background_reply: Duration::from_secs(120),
        ..relay_timing()
    })
    .await;
    // 320 KiB/s: a 3 MiB result takes about 10 s, the silence limit is 6 s.
    let url = slow_uplink(relay.addr, 320 * 1024).await;
    let c = start_connector(&relay, "e-big", &url, 0).await;
    c.tools.big_bytes.store(3 * 1024 * 1024, Ordering::SeqCst);
    let mcp = Arc::new(relay.mcp(&c.device_id).await);
    until_online(&mcp).await;
    let m = mcp.clone();
    let waiting =
        tokio::spawn(async move { m.call("start_process", json!({"command": "make"})).await });
    until("the dialog to open", || {
        c.asker.opened.load(Ordering::SeqCst) == 1
    })
    .await;
    // One upload: with these timings the old code dropped the link here
    // only about 1 run in 4 (much of the send fits in the kernel's buffers);
    // link_tests.rs has the deterministic check.
    let (text, is_error) = mcp.call("read_file", json!({"path": "/big"})).await;
    assert!(
        !is_error,
        "{} / relay: {}",
        &text[..text.len().min(200)],
        relay.logs()
    );
    assert_eq!(text.len(), 3 * 1024 * 1024);
    assert_eq!(
        c.asker.dismissed.load(Ordering::SeqCst),
        0,
        "the dialog was closed"
    );
    assert!(!c.logged("link down"), "the link dropped");
    *c.asker.answer.lock().unwrap() = Some(Waited::Allow);
    let (text, is_error) = waiting.await.unwrap();
    assert_eq!((text.as_str(), is_error), ("ran make", false));
}

/// The real connector tells the real relay when its dialog opens, so the AI
/// app is answered "waiting" before it would give up (the relay's reply time
/// is 400 ms here, 10 s in production). Its retry joins the open dialog, and
/// `check_request` brings back the result once the person allows it.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_approval_is_fetched_with_check_request() {
    let relay = start_relay_with(RelayTiming {
        approval_reply: Duration::from_millis(400),
        ..relay_timing()
    })
    .await;
    let c = start_connector(&relay, "e-approval", &relay.url(), 0).await;
    let mcp = Arc::new(relay.mcp(&c.device_id).await);
    until_online(&mcp).await;
    let args = json!({"command": "ls"});

    let started = Instant::now();
    let (text, is_error) = mcp.call("start_process", args.clone()).await;
    assert!(!is_error, "{text}");
    assert!(started.elapsed() >= Duration::from_millis(400));
    let id = text
        .split("request_id \"")
        .nth(1)
        .and_then(|t| t.split('"').next())
        .unwrap_or_else(|| panic!("no request id in {text}"))
        .to_string();
    assert!(
        text.starts_with("Waiting for you to allow this on"),
        "{text}"
    );
    assert_eq!(c.asker.opened.load(Ordering::SeqCst), 1);

    // The AI app's retry of the same call: the same id, and no second dialog.
    let (again, _) = mcp.call("start_process", args).await;
    assert!(again.contains(&id), "{again}");
    assert_eq!(c.asker.opened.load(Ordering::SeqCst), 1, "a second dialog");

    // Still unanswered: `check_request` says so, with the same id.
    let (still, is_error) = mcp.call("check_request", json!({"request_id": id})).await;
    assert!(!is_error && still.contains(&id), "{still}");

    // The person allows it; the command runs once and the result comes back.
    // Each `check_request` waits only `approval_reply` (400 ms here), and on a
    // busy machine the run can take longer than one wait, so do what an AI
    // app does: ask again while the answer is still "waiting". Every answer
    // must be either that, with the same id, or the result.
    *c.asker.answer.lock().unwrap() = Some(Waited::Allow);
    let deadline = Instant::now() + Duration::from_secs(20);
    let (text, is_error) = loop {
        let (text, is_error) = mcp.call("check_request", json!({"request_id": id})).await;
        let waiting = !is_error && text.contains(&id) && text != "ran ls";
        if !waiting || Instant::now() >= deadline {
            break (text, is_error);
        }
    };
    assert_eq!((text.as_str(), is_error), ("ran ls", false));
    assert_eq!(c.tools.ran("start_process"), 1);
    assert_eq!(c.asker.opened.load(Ordering::SeqCst), 1);
}

/// Most drops are network resets that recover in about a second. A command
/// that was running through one must still answer the AI, and not run twice.
#[tokio::test(flavor = "multi_thread")]
async fn result_after_a_one_second_drop_reaches_the_ai() {
    let relay = start_relay().await;
    let proxy = CutProxy::start(relay.addr).await;
    let c = start_connector(&relay, "e-drop", &proxy.url, 0).await;
    let mcp = Arc::new(relay.mcp(&c.device_id).await);
    until_online(&mcp).await;
    let m = mcp.clone();
    let call = tokio::spawn(async move { m.call("read_file", json!({"path": "/gated"})).await });
    until("the command to start", || c.tools.ran("read_file") == 1).await;
    // The link is reset mid-call and stays down for about a second.
    let dropped = Instant::now();
    proxy.cut();
    until("the connector to see the drop", || c.logged("link down")).await;
    // The command finishes while there is no link to send its result on.
    c.tools.gate.notify_one();
    tokio::time::sleep(Duration::from_millis(800)).await;
    proxy.reopen();
    let (text, is_error) = tokio::time::timeout(WAIT, call).await.unwrap().unwrap();
    assert_eq!((text.as_str(), is_error), ("read /gated", false));
    assert!(dropped.elapsed() < Duration::from_secs(10));
    // Never run twice.
    assert_eq!(c.tools.ran("read_file"), 1);
    // And the link works again.
    let (text, _) = mcp.call("read_file", json!({"path": "/after"})).await;
    assert_eq!(text, "read /after");
}

#[tokio::test(flavor = "multi_thread")]
async fn drop_longer_than_grace_fails_disconnected() {
    let grace = Duration::from_millis(600);
    let relay = start_relay_with(RelayTiming {
        reconnect_grace: grace,
        ..relay_timing()
    })
    .await;
    let proxy = CutProxy::start(relay.addr).await;
    let c = start_connector(&relay, "e-gone", &proxy.url, 0).await;
    let mcp = Arc::new(relay.mcp(&c.device_id).await);
    until_online(&mcp).await;
    let m = mcp.clone();
    let call = tokio::spawn(async move { m.call("read_file", json!({"path": "/gated"})).await });
    until("the command to start", || c.tools.ran("read_file") == 1).await;
    let dropped = Instant::now();
    proxy.cut();
    // The link does not come back.
    let (text, is_error) = tokio::time::timeout(WAIT, call).await.unwrap().unwrap();
    assert_eq!(
        (text.as_str(), is_error),
        ("Your computer disconnected. The command may already have run; check before trying again.", true)
    );
    assert!(
        dropped.elapsed() >= grace,
        "failed after {:?}, inside the {grace:?} grace",
        dropped.elapsed()
    );
}

/// The device comes back inside the grace period with its dialog still open.
/// Long after the grace the call is still the AI's to cancel, and when it
/// does the dialog closes on the new link: a late Allow runs nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_kept_across_a_reset_is_closed_when_the_ai_cancels() {
    let relay = start_relay_with(RelayTiming {
        reconnect_grace: Duration::from_millis(300),
        ..relay_timing()
    })
    .await;
    let proxy = CutProxy::start(relay.addr).await;
    let c = start_connector(&relay, "e-dialog-reset", &proxy.url, 0).await;
    let mcp = Arc::new(relay.mcp(&c.device_id).await);
    until_online(&mcp).await;
    let m = mcp.clone();
    let call = async move {
        m.rpc_id(
            52,
            "tools/call",
            json!({"name": "start_process", "arguments": {"command": "rm -rf /tmp/x"}}),
        )
        .await
    };
    let (answer, ()) = tokio::join!(call, async {
        until("the dialog to open", || {
            c.asker.opened.load(Ordering::SeqCst) == 1
        })
        .await;
        proxy.cut();
        until("the connector to see the drop", || c.logged("link down")).await;
        proxy.reopen();
        until("the link to be back", || {
            relay.logs().matches("\"event\":\"connect\"").count() >= 2
        })
        .await;
        // Past the relay's grace: a relay that failed the call here would
        // have told the AI already, and left the dialog open.
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert_eq!(c.asker.dismissed.load(Ordering::SeqCst), 0);
        mcp.notify("notifications/cancelled", json!({"requestId": 52}))
            .await;
    });
    assert_eq!(answer["error"]["code"], -32800, "{answer}");
    until("the dialog to close", || {
        c.asker.dismissed.load(Ordering::SeqCst) == 1
    })
    .await;
    *c.asker.answer.lock().unwrap() = Some(Waited::Allow);
    until("the calls log line", || {
        c.calls_log().contains("cancelled at prompt")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(c.tools.ran("start_process"), 0);
}

/// Final review, Important 2. The relay restarts while a dialog is open: its
/// calls, and the `Cancel`s it owed, were only in memory, so the new relay
/// knows nothing of the call and the AI was long since told it failed.
/// Whatever is clicked at the old dialog after the connector is back, nothing
/// may run: the new relay never says it holds the call.
#[tokio::test(flavor = "multi_thread")]
async fn a_relay_restart_never_lets_an_old_dialog_run() {
    let relay = start_relay().await;
    let proxy = CutProxy::start(relay.addr).await;
    let c = start_connector_with(
        &relay,
        "e-restart",
        &proxy.url,
        0,
        LinkTiming {
            // Not the production 10 s: the new relay's silence about the
            // call is what is being waited for.
            reconnect_grace: Duration::from_millis(600),
            ..link_timing()
        },
    )
    .await;
    let mcp = Arc::new(relay.mcp(&c.device_id).await);
    until_online(&mcp).await;
    let m = mcp.clone();
    let _call = tokio::spawn(async move {
        m.rpc_id(
            61,
            "tools/call",
            json!({"name": "start_process", "arguments": {"command": "rm -rf /tmp/x"}}),
        )
        .await
    });
    until("the dialog to open", || {
        c.asker.opened.load(Ordering::SeqCst) == 1
    })
    .await;
    // The relay goes away and a new one, with the same devices and no calls,
    // takes its place.
    proxy.cut();
    until("the connector to see the drop", || c.logged("link down")).await;
    let restarted = start_relay_in(relay_timing(), relay.store.clone()).await;
    proxy.retarget(restarted.addr);
    proxy.reopen();
    until("the connector to be back", || {
        c.log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.contains("connected to the relay"))
            .count()
            >= 2
    })
    .await;
    // The dialog is still open, and the person clicks Allow now.
    assert_eq!(c.asker.dismissed.load(Ordering::SeqCst), 0);
    *c.asker.answer.lock().unwrap() = Some(Waited::Allow);
    until("the calls log line", || {
        c.calls_log().contains("cancelled at prompt")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(c.tools.ran("start_process"), 0, "an old dialog ran");
}

/// A tool's panel reaches the AI app: its tool carries the panel's address
/// (and its title and notes) through the relay, the page is read from the
/// computer when the AI app asks, and the computer's system is in
/// `list_devices`.
#[tokio::test(flavor = "multi_thread")]
async fn a_tools_panel_reaches_the_ai_app() {
    let relay = start_relay().await;
    let c = start_connector(&relay, "e-panel", &relay.url(), 0).await;
    let mcp = relay.mcp(&c.device_id).await;
    until_online(&mcp).await;
    let listed = mcp.rpc("tools/list", json!({})).await;
    let tools = listed["result"]["tools"].as_array().unwrap();
    let read_file = tools.iter().find(|t| t["name"] == "read_file").unwrap();
    assert_eq!(read_file["_meta"]["ui"]["resourceUri"], PANEL);
    assert_eq!(read_file["title"], "Read a file");
    assert_eq!(read_file["annotations"]["readOnlyHint"], true);
    // A tool with no panel says nothing of the kind.
    let start = tools.iter().find(|t| t["name"] == "start_process").unwrap();
    for key in ["_meta", "title", "annotations", "outputSchema"] {
        assert!(start.get(key).is_none(), "{key}: {start}");
    }

    let found = mcp.rpc("resources/list", json!({})).await;
    let uris: Vec<&str> = found["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    assert_eq!(uris, ["ui://relay/approval", PANEL]);

    let page = mcp.rpc("resources/read", json!({"uri": PANEL})).await;
    assert_eq!(page["result"]["contents"][0]["text"], "<p>preview</p>");
    assert_eq!(
        page["result"]["contents"][0]["mimeType"],
        "text/html;profile=mcp-app"
    );
    assert_eq!(*c.tools.panel_reads.lock().unwrap(), [PANEL]);

    // An address no tool names is not read, and never reaches the Mac.
    for other in ["ui://desktop-commander/other", "file:///etc/passwd"] {
        let v = mcp.rpc("resources/read", json!({"uri": other})).await;
        assert!(v["error"].is_object(), "{other}: {v}");
    }
    assert_eq!(c.tools.panel_reads.lock().unwrap().len(), 1);

    let (devices, _) = mcp.call("list_devices", json!({})).await;
    let devices: Value = serde_json::from_str(&devices).unwrap();
    let platform = devices["devices"][0]["platform"]
        .as_str()
        .expect("a platform");
    assert!(platform.contains(", "), "{platform}");
}

/// What a panel does, it does through the AI app as ordinary calls, so the
/// computer's rules decide each one as they do any other: the review's
/// prepare runs nothing and asks nothing, the run asks first, and Deny means
/// it does not run.
#[tokio::test(flavor = "multi_thread")]
async fn a_panels_own_call_goes_through_the_relay_and_the_rules_unchanged() {
    let relay = start_relay().await;
    let c = start_connector(&relay, "e-panel-call", &relay.url(), 0).await;
    let mcp = relay.mcp(&c.device_id).await;
    until_online(&mcp).await;
    // The tool the AI app hides from the model is still listed, with the
    // notes that say so, for the panel to find.
    let listed = mcp.rpc("tools/list", json!({})).await;
    let approve = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "approve_reviewed_call")
        .cloned()
        .unwrap();
    assert_eq!(approve["_meta"]["ui"]["visibility"], json!(["app"]));
    // The panel's prepare: no dialog, and the code reaches the AI app (for
    // the panel) in `_meta`.
    let prepare = |command: &str| {
        json!({"name": "prepare_reviewed_call",
               "arguments": {"arguments": {"command": command, "shell": "/bin/zsh", "timeout_ms": 1000}}})
    };
    let code = |command: &str| format!("{command:x<43}");
    let v = mcp.rpc("tools/call", prepare("deny")).await;
    assert_eq!(
        v["result"]["_meta"]["desktop-commander/approval"],
        code("deny"),
        "{v}"
    );
    assert_eq!(c.asker.opened.load(Ordering::SeqCst), 0, "prepare asked");
    // Denied on the computer: not run.
    *c.asker.answer.lock().unwrap() = Some(Waited::Deny);
    let (text, is_error) = mcp
        .call("approve_reviewed_call", json!({"approval": code("deny")}))
        .await;
    assert!(is_error, "{text}");
    assert_eq!(c.tools.ran("approve_reviewed_call"), 0);
    // Allowed: runs, with the arguments the panel sent, no more.
    *c.asker.answer.lock().unwrap() = Some(Waited::Allow);
    mcp.rpc("tools/call", prepare("allow")).await;
    let (_, is_error) = mcp
        .call("approve_reviewed_call", json!({"approval": code("allow")}))
        .await;
    assert!(!is_error);
    assert_eq!(c.tools.ran("approve_reviewed_call"), 1);
    assert_eq!(
        c.tools.ran.lock().unwrap().last().unwrap().1,
        json!({"approval": code("allow")})
    );
    // A code never issued on that computer: refused, no dialog.
    let opened = c.asker.opened.load(Ordering::SeqCst);
    let (text, is_error) = mcp
        .call("approve_reviewed_call", json!({"approval": "N".repeat(43)}))
        .await;
    assert!(
        is_error && text.contains("not issued on this Mac"),
        "{text}"
    );
    assert_eq!(c.asker.opened.load(Ordering::SeqCst), opened);
}

/// What a panel reads from a tool's result (`structuredContent` and `_meta`)
/// crosses the connector and the relay and reaches the AI app, with the text.
#[tokio::test(flavor = "multi_thread")]
async fn a_results_panel_parts_reach_the_ai_app() {
    let relay = start_relay().await;
    let c = start_connector(&relay, "e-panel-parts", &relay.url(), 0).await;
    let mcp = relay.mcp(&c.device_id).await;
    until_online(&mcp).await;
    let v = mcp
        .rpc(
            "tools/call",
            json!({"name": "read_file", "arguments": {"path": "/panel"}}),
        )
        .await;
    let r = &v["result"];
    assert_eq!(r["content"][0]["text"], "read /panel", "{v}");
    assert_eq!(r["structuredContent"]["review"]["id"], "r1", "{v}");
    assert_eq!(
        r["_meta"]["desktop-commander/approval"], "one-time-code",
        "{v}"
    );
    // A result without them has neither key.
    let v = mcp
        .rpc(
            "tools/call",
            json!({"name": "read_file", "arguments": {"path": "/plain"}}),
        )
        .await;
    assert!(v["result"].get("structuredContent").is_none(), "{v}");
    assert!(v["result"].get("_meta").is_none(), "{v}");
}

/// One person, two computers, both linked to the real relay at once: each
/// AI-app URL reaches its own computer.
#[tokio::test(flavor = "multi_thread")]
async fn two_computers_of_one_person_answer_at_their_own_urls() {
    let relay = start_relay().await;
    let first = start_connector(&relay, "e-first", &relay.url(), 0).await;
    let second = start_connector(&relay, "e-second", &relay.url(), 0).await;
    assert_ne!(first.device_id, second.device_id);
    let (one, two) = (
        relay.mcp(&first.device_id).await,
        relay.mcp(&second.device_id).await,
    );
    until_online(&one).await;
    until_online(&two).await;
    let (text, _) = two.call("read_file", json!({"path": "/b"})).await;
    assert_eq!(text, "read /b");
    let (text, _) = one.call("read_file", json!({"path": "/a"})).await;
    assert_eq!(text, "read /a");
    assert_eq!(
        (first.tools.ran("read_file"), second.tools.ran("read_file")),
        (1, 1)
    );
}

/// Removing a computer ends its link, and when it tries again it is told it
/// is no longer registered; the person's other computer carries on.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_computer_loses_its_link_and_is_told_why() {
    let relay = start_relay().await;
    let gone = start_connector(&relay, "e-gone", &relay.url(), 0).await;
    let kept = start_connector(&relay, "e-kept", &relay.url(), 0).await;
    let (gone_mcp, kept_mcp) = (
        relay.mcp(&gone.device_id).await,
        relay.mcp(&kept.device_id).await,
    );
    until_online(&gone_mcp).await;
    until_online(&kept_mcp).await;

    assert!(relay.app.revoke(ALICE, &gone.device_id).await.unwrap());
    until("the removed computer's link to end", || {
        gone.logged("link down")
    })
    .await;
    until("the removed computer to be refused", || {
        gone.logged("was removed from your account")
    })
    .await;
    // Its URL is gone, and the other computer never noticed.
    let token = mint(&relay.rsa, MCP_CLIENT, ALICE, now_secs() + 600);
    let r = post(
        relay.addr,
        &format!("/mcp/d/{}", gone.device_id),
        &token,
        None,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    )
    .await;
    assert_eq!(r.status, 404);
    let (text, _) = kept_mcp.call("read_file", json!({"path": "/k"})).await;
    assert_eq!(text, "read /k");
    assert_eq!(gone.tools.ran("read_file"), 0);
}
