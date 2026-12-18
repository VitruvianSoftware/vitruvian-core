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

//! Vitruvian Courier's tools through the relay, read tools only.
//!
//! Courier (apps/desktop/vitruvian-courier) serves MCP on this Mac, on
//! 127.0.0.1, behind a token made in its Settings → Integrations. Its engine
//! has a stdio form, `vitruvian-courier-engine mcp-stdio`, that forwards to
//! it with the token from `VITRUVIAN_COURIER_TOKEN`. vrelay runs that as a
//! second server beside desktop-commander ([`CourierServer`]) and adds its
//! tools to the ones the relay sees, named with a `courier_` prefix
//! ([`WithCourier`]), as the relay design spec (§4) planned for a second
//! bridged server. The relay needs no change: it already passes on whatever
//! tools a Mac lists.
//!
//! What must never happen, and what stops it:
//! - **A Courier tool that sends, archives, sets a reminder or changes the
//!   screen runs from the relay.** Only the tools in [`READ_TOOLS`] are
//!   listed, and a call for any other `courier_` name is refused here,
//!   before it reaches Courier, whatever the rules file says (`prompts =
//!   "off"` included). The list is in the code, not in `rules.toml`:
//!   widening it is a change that is reviewed and released.
//! - **The token leaves this Mac.** It is read from the Keychain (or the
//!   0600 file with `VRELAY_SECRETS=file`) only to start `mcp-stdio`, and
//!   goes to that one child in its environment. It is never in a frame,
//!   `status.json`, `calls.log` or the agent log ([`Launch`]'s `Debug`
//!   prints variable names only).
//! - **A stuck Courier holds up the link.** Listing waits at most
//!   [`LIST_WAIT`] for Courier to start; past that the Mac connects with
//!   desktop-commander's tools alone.
//!
//! With no token saved, none of this runs and nothing changes: the relay
//! sees desktop-commander's tools only.

use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use vitruvian_relay_protocol::ToolDef;

use crate::bridge::{Bridge, BridgeOutput, Launch, Log};
use crate::keys::sha256_hex;
use crate::link::{StillWanted, Tools};
use crate::secrets::{SecretStore, COURIER_TOKEN};
use crate::Result;

/// What logs and error results call it.
pub const NAME: &str = "Vitruvian Courier";
/// The prefix on every Courier tool the relay sees.
pub const PREFIX: &str = "courier_";
/// The Courier tools the relay may see and call, by Courier's own names.
/// Everything else Courier offers (`send_message`, `send_file`,
/// `archive_chat`, `set_chat_reminder`, `clear_chat_reminder`, `focus_app`,
/// and any tool a later Courier adds) is neither listed nor callable.
pub const READ_TOOLS: &[&str] = &[
    "get_accounts",
    "search",
    "search_chats",
    "search_messages",
    "get_chat",
    "list_messages",
    "search_docs",
];
/// Where the installed app keeps its engine.
pub const DEFAULT_ENGINE: &str =
    "/Applications/Vitruvian Courier.app/Contents/Helpers/vitruvian-courier-engine";
/// Overrides [`DEFAULT_ENGINE`] (Courier installed elsewhere, or a dev build).
pub const ENGINE_ENV: &str = "VRELAY_COURIER_ENGINE";
/// The variable `mcp-stdio` reads its token from.
pub const TOKEN_ENV: &str = "VITRUVIAN_COURIER_TOKEN";
/// The longest token accepted. Courier's are far shorter; this only stops a
/// pasted page being saved as one.
pub const MAX_TOKEN_LEN: usize = 1024;
/// How long listing tools waits for Courier to start.
pub const LIST_WAIT: Duration = Duration::from_secs(10);

/// What a call gets when Courier cannot be reached.
pub const NOT_REACHABLE: &str = "Vitruvian Courier isn't answering on this Mac. Check that it is \
     running and that Settings → Integrations → Allow connections is on.";
/// What a call gets when no token is saved.
pub const NOT_CONNECTED: &str = "Vitruvian Courier isn't connected to vrelay on this Mac \
     (`vrelay courier connect`).";

/// Whether `name` (with its prefix) is a Courier tool the relay may call.
pub fn is_allowed(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .is_some_and(|rest| READ_TOOLS.contains(&rest))
}

/// The engine to run: `VRELAY_COURIER_ENGINE` if set, else [`DEFAULT_ENGINE`].
pub fn engine_path(env: Option<OsString>) -> PathBuf {
    match env {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => PathBuf::from(DEFAULT_ENGINE),
    }
}

/// How to start Courier's stdio bridge with `token`.
pub fn launch(engine: &Path, token: &str) -> Launch {
    Launch {
        name: NAME.to_string(),
        program: engine.to_path_buf(),
        args: vec!["mcp-stdio".into()],
        env: vec![(TOKEN_ENV.to_string(), token.to_string())],
        mcp_apps: false,
    }
}

/// A token as pasted: surrounding space removed. Refused if empty, too long,
/// or holding spaces or control characters (it goes into an environment
/// variable and an HTTP header).
pub fn clean_token(raw: &str) -> Result<String> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("no token given: paste the token from Vitruvian Courier's \
                    Settings → Integrations"
            .into());
    }
    if t.len() > MAX_TOKEN_LEN {
        return Err(format!(
            "that is {} characters, longer than any Courier token ({MAX_TOKEN_LEN} at most)",
            t.len()
        ));
    }
    if t.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("a Courier token has no spaces or line breaks in it".into());
    }
    Ok(t.to_string())
}

/// The saved token, if any.
pub fn load_token(store: &dyn SecretStore) -> Result<Option<String>> {
    match store.get(COURIER_TOKEN)? {
        None => Ok(None),
        Some(bytes) => {
            let s = String::from_utf8(bytes).map_err(|_| {
                "the saved Courier token is not text; run `vrelay courier connect` again"
            })?;
            let s = s.trim();
            Ok((!s.is_empty()).then(|| s.to_string()))
        }
    }
}

/// Saves `raw` (cleaned) as the token.
pub fn save_token(store: &dyn SecretStore, raw: &str) -> Result<()> {
    let t = clean_token(raw)?;
    Ok(store.set(COURIER_TOKEN, t.as_bytes())?)
}

/// Forgets the token. Not an error if none was saved.
pub fn forget_token(store: &dyn SecretStore) -> Result<()> {
    Ok(store.delete(COURIER_TOKEN)?)
}

/// desktop-commander's tools and Courier's read tools, as one list.
pub struct WithCourier<D, C> {
    dc: Arc<D>,
    courier: Arc<C>,
}

impl<D, C> WithCourier<D, C> {
    pub fn new(dc: Arc<D>, courier: Arc<C>) -> WithCourier<D, C> {
        WithCourier { dc, courier }
    }
}

/// Courier's tools as the relay sees them: the read tools only, renamed.
pub fn relay_tools(courier: Vec<ToolDef>) -> Vec<ToolDef> {
    courier
        .into_iter()
        .filter(|t| READ_TOOLS.contains(&t.name.as_str()))
        .map(|t| ToolDef {
            name: format!("{PREFIX}{}", t.name),
            description: format!("{NAME} (read only): {}", t.description),
            input_schema: t.input_schema,
            title: t.title,
            annotations: t.annotations,
            output_schema: t.output_schema,
            meta: t.meta,
        })
        .collect()
}

impl<D: Tools, C: Tools> Tools for WithCourier<D, C> {
    async fn list(&self) -> Vec<ToolDef> {
        // A desktop-commander tool that happens to start with the prefix
        // would be routed to Courier: it is left out instead.
        let mut all: Vec<ToolDef> = self
            .dc
            .list()
            .await
            .into_iter()
            .filter(|t| !t.name.starts_with(PREFIX))
            .collect();
        all.extend(relay_tools(self.courier.list().await));
        all
    }

    fn call(
        &self,
        tool: &str,
        args: Value,
        deadline: Instant,
        wanted: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        let tool = tool.to_string();
        async move {
            match tool.strip_prefix(PREFIX) {
                None => self.dc.call(&tool, args, deadline, wanted).await,
                Some(name) if READ_TOOLS.contains(&name) => {
                    self.courier.call(name, args, deadline, wanted).await
                }
                Some(_) => Some(BridgeOutput::error(format!(
                    "{tool} is not available through the relay: only {NAME}'s read tools are"
                ))),
            }
        }
    }

    fn read_resource(
        &self,
        uri: &str,
        deadline: Instant,
    ) -> impl Future<Output = std::result::Result<Value, String>> + Send {
        let uri = uri.to_string();
        async move {
            // A panel one of Courier's own tools names is Courier's to
            // serve; any other is desktop-commander's.
            let courier_owns = self
                .courier
                .list()
                .await
                .iter()
                .any(|t| t.panel_uri() == Some(uri.as_str()));
            if courier_owns {
                self.courier.read_resource(&uri, deadline).await
            } else {
                self.dc.read_resource(&uri, deadline).await
            }
        }
    }
}

/// Reads the token each time Courier is about to be used, so `vrelay courier
/// connect` (or `disconnect`) takes effect at the next `vrelay reload`.
pub type TokenSource = Arc<dyn Fn() -> Result<Option<String>> + Send + Sync>;
/// Makes the [`Launch`] for a token ([`launch`] in production).
pub type MakeLaunch = Arc<dyn Fn(&str) -> Launch + Send + Sync>;

/// Courier's `mcp-stdio`, started when first needed and again when the token
/// changes. Without a token it lists nothing and refuses every call.
pub struct CourierServer {
    token: TokenSource,
    make: MakeLaunch,
    log: Log,
    list_wait: Duration,
    /// The running bridge and the SHA-256 of the token it was started with.
    running: tokio::sync::Mutex<Option<(Arc<Bridge>, String)>>,
    /// Whether the log already says no token is saved, so it says so once
    /// (and again only after a token came and went), not at every listing.
    said_no_token: std::sync::atomic::AtomicBool,
    /// The last listing the log described (its tool names), so a listing
    /// is logged when it changes and not every time.
    last_listed: std::sync::Mutex<Option<Vec<String>>>,
}

/// Why there is no bridge to use.
enum Unavailable {
    NotConnected,
    NotReachable,
}

impl Unavailable {
    fn text(&self) -> &'static str {
        match self {
            Unavailable::NotConnected => NOT_CONNECTED,
            Unavailable::NotReachable => NOT_REACHABLE,
        }
    }
}

impl CourierServer {
    pub fn new(token: TokenSource, make: MakeLaunch, log: Log) -> CourierServer {
        CourierServer {
            token,
            make,
            log,
            list_wait: LIST_WAIT,
            running: tokio::sync::Mutex::new(None),
            said_no_token: std::sync::atomic::AtomicBool::new(false),
            last_listed: std::sync::Mutex::new(None),
        }
    }

    /// The production server: the token from `store`, the engine from
    /// [`engine_path`].
    pub fn system(store: Arc<dyn SecretStore>, log: Log) -> CourierServer {
        let engine = engine_path(std::env::var_os(ENGINE_ENV));
        CourierServer::new(
            Arc::new(move || load_token(&*store)),
            Arc::new(move |t: &str| launch(&engine, t)),
            log,
        )
    }

    #[cfg(test)]
    fn with_list_wait(mut self, d: Duration) -> CourierServer {
        self.list_wait = d;
        self
    }

    /// The running bridge for the current token, starting it if needed.
    /// A changed or removed token stops the old one.
    async fn ready(&self) -> std::result::Result<Arc<Bridge>, Unavailable> {
        let token = match (self.token)() {
            Ok(Some(t)) => {
                self.said_no_token.store(false, Ordering::SeqCst);
                t
            }
            Ok(None) => {
                if !self.said_no_token.swap(true, Ordering::SeqCst) {
                    (self.log)(&format!(
                        "no {NAME} token is saved, so its tools are off \
                         (`vrelay courier connect` saves one)"
                    ));
                }
                self.stop_running().await;
                return Err(Unavailable::NotConnected);
            }
            Err(e) => {
                (self.log)(&format!("cannot read the {NAME} token: {e}"));
                return Err(Unavailable::NotReachable);
            }
        };
        let hash = sha256_hex(&token);
        let mut running = self.running.lock().await;
        if let Some((b, h)) = running.as_ref() {
            if *h == hash {
                return Ok(b.clone());
            }
        }
        if let Some((old, _)) = running.take() {
            (self.log)(&format!("the {NAME} token changed; restarting its bridge"));
            stop_later(old);
        }
        let launch = (self.make)(&token);
        drop(token);
        let log = self.log.clone();
        let started = tokio::task::spawn_blocking(move || Bridge::start_server(launch, log))
            .await
            .map_err(|e| format!("{e}"))
            .and_then(|r| r);
        match started {
            Ok(b) => {
                (self.log)(&format!("started {NAME}'s bridge (read tools only)"));
                let b = Arc::new(b);
                *running = Some((b.clone(), hash));
                Ok(b)
            }
            Err(e) => {
                (self.log)(&format!("{NAME} is not available: {e}"));
                Err(Unavailable::NotReachable)
            }
        }
    }

    /// Starts Courier's bridge if a token is saved, with no time limit but
    /// the bridge's own. True if it is running. `vrelay run` calls this as it
    /// starts and then reloads, so Courier's tools reach the relay even when
    /// Courier was too slow for the first listing (which waits only
    /// [`LIST_WAIT`]).
    pub async fn warm(&self) -> bool {
        self.ready().await.is_ok()
    }

    /// Logs which of Courier's tools reach the relay, when that changes:
    /// how many it listed and which of them are read tools.
    fn note_listing(&self, tools: &[ToolDef]) {
        let names: Vec<String> = tools.iter().map(|t| t.name.clone()).collect();
        let mut last = self.last_listed.lock().unwrap();
        if last.as_ref() == Some(&names) {
            return;
        }
        *last = Some(names.clone());
        if names.is_empty() {
            return;
        }
        let passed: Vec<&str> = names
            .iter()
            .map(String::as_str)
            .filter(|n| READ_TOOLS.contains(n))
            .collect();
        (self.log)(&format!(
            "{NAME} lists {} tools; {} read tools reach the relay: {}",
            names.len(),
            passed.len(),
            passed.join(", ")
        ));
    }

    async fn stop_running(&self) {
        if let Some((old, _)) = self.running.lock().await.take() {
            (self.log)(&format!(
                "the {NAME} token was removed; stopping its bridge"
            ));
            stop_later(old);
        }
    }
}

/// Stops a bridge off the async threads (a stop can take seconds), or drops
/// it (which kills it at once) if a call still holds it.
fn stop_later(b: Arc<Bridge>) {
    match Arc::try_unwrap(b) {
        Ok(b) => {
            tokio::task::spawn_blocking(move || b.stop());
        }
        Err(b) => drop(b),
    }
}

impl Tools for CourierServer {
    async fn list(&self) -> Vec<ToolDef> {
        let wait = self.list_wait;
        let listed = tokio::time::timeout(wait, async {
            match self.ready().await {
                Ok(b) => b.tools().await,
                Err(_) => Vec::new(),
            }
        })
        .await;
        let tools = listed.unwrap_or_else(|_| {
            (self.log)(&format!(
                "{NAME} did not start within {}s; listing without its tools",
                wait.as_secs()
            ));
            Vec::new()
        });
        self.note_listing(&tools);
        tools
    }

    fn call(
        &self,
        tool: &str,
        args: Value,
        deadline: Instant,
        wanted: StillWanted,
    ) -> impl Future<Output = Option<BridgeOutput>> + Send {
        let tool = tool.to_string();
        async move {
            let at = tokio::time::Instant::from_std(deadline);
            let b = match tokio::time::timeout_at(at, self.ready()).await {
                Ok(Ok(b)) => b,
                Ok(Err(why)) => return Some(BridgeOutput::error(why.text())),
                Err(_) => return Some(BridgeOutput::error(NOT_REACHABLE)),
            };
            b.call_if(&tool, args, deadline, move || wanted()).await
        }
    }

    fn read_resource(
        &self,
        uri: &str,
        deadline: Instant,
    ) -> impl Future<Output = std::result::Result<Value, String>> + Send {
        let uri = uri.to_string();
        async move {
            let at = tokio::time::Instant::from_std(deadline);
            let b = match tokio::time::timeout_at(at, self.ready()).await {
                Ok(Ok(b)) => b,
                Ok(Err(why)) => return Err(why.text().to_string()),
                Err(_) => return Err(NOT_REACHABLE.to_string()),
            };
            b.read_resource(&uri, deadline).await
        }
    }
}

/// One line from stdin. On a terminal, typing is not shown (echo off) and
/// put back however the read ends.
pub fn read_secret_line(prompt: &str) -> Result<String> {
    use std::io::{BufRead, Write};
    let stdin = std::io::stdin();
    let tty = std::io::IsTerminal::is_terminal(&stdin);
    let mut line = String::new();
    if !tty {
        stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| format!("read the token: {e}"))?;
        return Ok(line);
    }
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    let fd = libc::STDIN_FILENO;
    // SAFETY: termios is plain data; tcgetattr fills it or fails.
    let mut saved: libc::termios = unsafe { std::mem::zeroed() };
    let quiet = unsafe { libc::tcgetattr(fd, &mut saved) } == 0;
    if quiet {
        let mut t = saved;
        t.c_lflag &= !libc::ECHO;
        t.c_lflag |= libc::ECHONL;
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &t) };
    }
    let read = stdin.lock().read_line(&mut line);
    if quiet {
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &saved) };
    }
    read.map_err(|e| format!("read the token: {e}"))?;
    Ok(line)
}

impl CourierServer {
    /// Stops Courier's bridge, if one is running, waiting for it. Blocks for
    /// up to a few seconds: call it after the runtime has stopped, or on a
    /// blocking thread.
    pub fn stop(&self) {
        let taken = match self.running.try_lock() {
            Ok(mut g) => g.take(),
            Err(_) => None,
        };
        if let Some((b, _)) = taken {
            match Arc::try_unwrap(b) {
                Ok(b) => b.stop(),
                // Dropping the last handle kills it at once.
                Err(b) => drop(b),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::FileSecrets;
    use crate::state::test_dir;
    use serde_json::json;
    use std::sync::Mutex as StdMutex;

    /// Everything Courier offers today (protocol/mcp-tools.json).
    const ALL_COURIER: &[&str] = &[
        "get_accounts",
        "search",
        "search_chats",
        "search_messages",
        "get_chat",
        "list_messages",
        "search_docs",
        "send_message",
        "send_file",
        "archive_chat",
        "set_chat_reminder",
        "clear_chat_reminder",
        "focus_app",
    ];
    /// The ones the relay must never reach.
    const EXCLUDED: &[&str] = &[
        "send_message",
        "send_file",
        "archive_chat",
        "set_chat_reminder",
        "clear_chat_reminder",
        "focus_app",
    ];

    fn def(name: &str) -> ToolDef {
        ToolDef {
            name: name.to_string(),
            description: format!("{name} does a thing"),
            input_schema: json!({"type": "object"}),
            ..Default::default()
        }
    }

    /// A tool server that lists `defs` and records every call it gets.
    #[derive(Default)]
    struct Fake {
        defs: Vec<ToolDef>,
        calls: StdMutex<Vec<(String, Value)>>,
        /// Every resource asked for.
        reads: StdMutex<Vec<String>>,
    }

    impl Fake {
        fn listing(names: &[&str]) -> Arc<Fake> {
            Arc::new(Fake {
                defs: names.iter().map(|n| def(n)).collect(),
                calls: StdMutex::new(Vec::new()),
                ..Default::default()
            })
        }
        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Tools for Fake {
        fn list(&self) -> impl Future<Output = Vec<ToolDef>> + Send {
            let defs = self.defs.clone();
            async move { defs }
        }
        fn call(
            &self,
            tool: &str,
            args: Value,
            _: Instant,
            _: StillWanted,
        ) -> impl Future<Output = Option<BridgeOutput>> + Send {
            self.calls.lock().unwrap().push((tool.to_string(), args));
            let out = BridgeOutput {
                content: json!([{"type": "text", "text": format!("ran {tool}")}]),
                is_error: false,
                truncated: false,
                structured_content: None,
                meta: None,
            };
            async move { Some(out) }
        }
        fn read_resource(
            &self,
            uri: &str,
            _: Instant,
        ) -> impl Future<Output = std::result::Result<Value, String>> + Send {
            self.reads.lock().unwrap().push(uri.to_string());
            let contents = json!([{"uri": uri, "text": "page"}]);
            async move { Ok(contents) }
        }
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }

    fn yes() -> StillWanted {
        Arc::new(|| true)
    }

    fn text(out: &BridgeOutput) -> String {
        out.content[0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn lists_only_the_read_tools_with_the_prefix() {
        let dc = Fake::listing(&["read_file", "start_process"]);
        let courier = Fake::listing(ALL_COURIER);
        let both = WithCourier::new(dc, courier);
        let names: Vec<String> = rt()
            .block_on(both.list())
            .into_iter()
            .map(|t| t.name)
            .collect();
        let mut want: Vec<String> = vec!["read_file".into(), "start_process".into()];
        want.extend(READ_TOOLS.iter().map(|t| format!("courier_{t}")));
        assert_eq!(names, want);
        for t in EXCLUDED {
            assert!(!names.iter().any(|n| n.ends_with(t)), "{t} was listed");
        }
    }

    #[test]
    fn keeps_what_else_courier_says_about_a_tool() {
        let mut one = def("search");
        one.title = Some("Search".into());
        one.annotations = Some(json!({"readOnlyHint": true}));
        one.output_schema = Some(json!({"type": "object"}));
        one.meta = Some(json!({"ui": {"resourceUri": "ui://courier/search"}}));
        let kept = relay_tools(vec![one.clone()]);
        assert_eq!(kept[0].title, one.title);
        assert_eq!(kept[0].annotations, one.annotations);
        assert_eq!(kept[0].output_schema, one.output_schema);
        assert_eq!(kept[0].panel_uri(), Some("ui://courier/search"));
    }

    #[test]
    fn a_panel_is_read_from_the_server_that_names_it() {
        let dc = Fake::listing(&["read_file"]);
        let mut search = def("search");
        search.meta = Some(json!({"ui": {"resourceUri": "ui://courier/search"}}));
        let courier = Arc::new(Fake {
            defs: vec![search],
            ..Default::default()
        });
        let both = WithCourier::new(dc.clone(), courier.clone());
        let rt = rt();
        rt.block_on(both.read_resource("ui://courier/search", soon()))
            .unwrap();
        rt.block_on(both.read_resource("ui://desktop-commander/file-preview", soon()))
            .unwrap();
        assert_eq!(*courier.reads.lock().unwrap(), ["ui://courier/search"]);
        assert_eq!(
            *dc.reads.lock().unwrap(),
            ["ui://desktop-commander/file-preview"]
        );
    }

    #[test]
    fn says_in_each_description_that_it_is_courier_and_read_only() {
        let both = WithCourier::new(Fake::listing(&[]), Fake::listing(&["search"]));
        let listed = rt().block_on(both.list());
        assert_eq!(
            listed[0].description,
            "Vitruvian Courier (read only): search does a thing"
        );
        assert_eq!(listed[0].input_schema, json!({"type": "object"}));
    }

    #[test]
    fn a_tool_courier_adds_later_is_not_listed() {
        let both = WithCourier::new(
            Fake::listing(&[]),
            Fake::listing(&["search", "delete_everything"]),
        );
        let names: Vec<String> = rt()
            .block_on(both.list())
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, vec!["courier_search".to_string()]);
    }

    #[test]
    fn refuses_every_excluded_tool_without_reaching_courier() {
        let dc = Fake::listing(&["read_file"]);
        let courier = Fake::listing(ALL_COURIER);
        let both = WithCourier::new(dc.clone(), courier.clone());
        let rt = rt();
        let mut refused = EXCLUDED
            .iter()
            .map(|t| format!("courier_{t}"))
            .collect::<Vec<_>>();
        // Names Courier does not have, and tricks on the prefix.
        refused.extend(
            [
                "courier_",
                "courier_delete_everything",
                "courier_courier_search",
                "courier_SEARCH",
                "courier_search ",
            ]
            .map(String::from),
        );
        for name in &refused {
            let out = rt
                .block_on(both.call(name, json!({"text": "hi"}), soon(), yes()))
                .expect("an answer");
            assert!(out.is_error, "{name} was not refused");
            assert!(
                text(&out).contains("not available through the relay"),
                "{name}: {}",
                text(&out)
            );
            assert!(!is_allowed(name), "{name}");
        }
        assert!(
            courier.calls().is_empty(),
            "Courier was called: {:?}",
            courier.calls()
        );
        assert!(
            dc.calls().is_empty(),
            "desktop-commander was called: {:?}",
            dc.calls()
        );
    }

    #[test]
    fn sends_a_read_tool_to_courier_under_its_own_name() {
        let dc = Fake::listing(&["read_file"]);
        let courier = Fake::listing(ALL_COURIER);
        let both = WithCourier::new(dc.clone(), courier.clone());
        let rt = rt();
        for t in READ_TOOLS {
            let args = json!({"query": t});
            let out = rt
                .block_on(both.call(&format!("courier_{t}"), args, soon(), yes()))
                .unwrap();
            assert!(!out.is_error);
            assert_eq!(text(&out), format!("ran {t}"));
        }
        let names: Vec<String> = courier.calls().into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names,
            READ_TOOLS.iter().map(|t| t.to_string()).collect::<Vec<_>>()
        );
        assert_eq!(courier.calls()[1].1, json!({"query": "search"}));
        assert!(dc.calls().is_empty());
    }

    #[test]
    fn sends_everything_else_to_desktop_commander() {
        let dc = Fake::listing(&["read_file"]);
        let courier = Fake::listing(ALL_COURIER);
        let both = WithCourier::new(dc.clone(), courier.clone());
        // Courier's own names, unprefixed, are desktop-commander's business.
        for name in ["read_file", "search", "send_message"] {
            rt().block_on(both.call(name, json!({}), soon(), yes()));
        }
        let names: Vec<String> = dc.calls().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, vec!["read_file", "search", "send_message"]);
        assert!(courier.calls().is_empty());
    }

    #[test]
    fn drops_a_desktop_commander_tool_that_looks_like_courier() {
        let dc = Fake::listing(&["read_file", "courier_send_message"]);
        let both = WithCourier::new(dc, Fake::listing(&[]));
        let names: Vec<String> = rt()
            .block_on(both.list())
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, vec!["read_file".to_string()]);
    }

    #[test]
    fn the_launch_runs_mcp_stdio_and_never_prints_the_token() {
        let l = launch(Path::new("/x/engine"), "s3cret-token");
        assert_eq!(l.program, PathBuf::from("/x/engine"));
        assert_eq!(l.args, vec![OsString::from("mcp-stdio")]);
        assert_eq!(
            l.env,
            vec![(TOKEN_ENV.to_string(), "s3cret-token".to_string())]
        );
        let shown = format!("{l:?}");
        assert!(!shown.contains("s3cret"), "{shown}");
        assert!(shown.contains(TOKEN_ENV), "{shown}");
    }

    #[test]
    fn finds_the_engine() {
        assert_eq!(engine_path(None), PathBuf::from(DEFAULT_ENGINE));
        assert_eq!(engine_path(Some("".into())), PathBuf::from(DEFAULT_ENGINE));
        assert_eq!(
            engine_path(Some("/opt/c/engine".into())),
            PathBuf::from("/opt/c/engine")
        );
    }

    #[test]
    fn cleans_and_checks_a_pasted_token() {
        assert_eq!(clean_token("  abc123\n").unwrap(), "abc123");
        assert!(clean_token("").is_err());
        assert!(clean_token(" \n").is_err());
        assert!(clean_token("abc 123").is_err());
        assert!(clean_token("abc\n123").is_err());
        assert!(clean_token("abc\u{7}").is_err());
        assert!(clean_token(&"a".repeat(MAX_TOKEN_LEN)).is_ok());
        assert!(clean_token(&"a".repeat(MAX_TOKEN_LEN + 1)).is_err());
    }

    #[test]
    fn saves_loads_and_forgets_the_token() {
        let dir = test_dir("courier-token");
        std::fs::create_dir_all(&dir).unwrap();
        let store = FileSecrets::new(&dir);
        assert_eq!(load_token(&store).unwrap(), None);
        save_token(&store, " tok-1\n").unwrap();
        assert_eq!(load_token(&store).unwrap().as_deref(), Some("tok-1"));
        let path = crate::state::courier_token_path(&dir);
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(save_token(&store, "two words").is_err());
        assert_eq!(load_token(&store).unwrap().as_deref(), Some("tok-1"));
        forget_token(&store).unwrap();
        assert_eq!(load_token(&store).unwrap(), None);
        forget_token(&store).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The fake Courier engine: from bazel's runfiles, else the source tree
    /// (`cargo test`).
    fn fake_engine() -> PathBuf {
        if let Ok(base) = std::env::var("TEST_SRCDIR") {
            for rel in ["fake_courier", "testdata/fake_courier.sh"] {
                let p = PathBuf::from(&base)
                    .join("_main/apps/suites/vitruvian-relay/connector")
                    .join(rel);
                if p.exists() {
                    return p;
                }
            }
        }
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/fake_courier.sh")
    }

    /// A CourierServer running the fake engine, its token from `token`.
    fn server(
        dir: &Path,
        token: Arc<StdMutex<Option<String>>>,
    ) -> (CourierServer, Arc<StdMutex<Vec<String>>>) {
        let engine = fake_engine();
        let dir = dir.to_path_buf();
        let logged = Arc::new(StdMutex::new(Vec::new()));
        let sink = logged.clone();
        let s = CourierServer::new(
            Arc::new(move || Ok(token.lock().unwrap().clone())),
            Arc::new(move |t: &str| {
                let mut l = launch(&engine, t);
                l.env
                    .push(("FAKE_COURIER_DIR".into(), dir.display().to_string()));
                l
            }),
            Arc::new(move |s: &str| sink.lock().unwrap().push(s.to_string())),
        );
        (s, logged)
    }

    fn lines(p: &Path) -> Vec<String> {
        std::fs::read_to_string(p)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    #[test]
    fn with_no_token_lists_nothing_starts_nothing_and_refuses_calls() {
        let dir = test_dir("courier-no-token");
        std::fs::create_dir_all(&dir).unwrap();
        let (s, logged) = server(&dir, Arc::new(StdMutex::new(None)));
        let both = WithCourier::new(Fake::listing(&["read_file"]), Arc::new(s));
        let rt = rt();
        let names: Vec<String> = rt
            .block_on(both.list())
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, vec!["read_file".to_string()]);
        let out = rt
            .block_on(both.call("courier_search", json!({}), soon(), yes()))
            .unwrap();
        assert!(out.is_error);
        assert_eq!(text(&out), NOT_CONNECTED);
        assert!(
            lines(&dir.join("spawns")).is_empty(),
            "the engine was started"
        );
        // The log says so once, not at every listing or call.
        let said = logged
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.contains("no Vitruvian Courier token is saved"))
            .count();
        assert_eq!(said, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn end_to_end_reads_reach_courier_and_writes_never_do() {
        let dir = test_dir("courier-e2e");
        std::fs::create_dir_all(&dir).unwrap();
        let token = Arc::new(StdMutex::new(Some("tok-e2e".to_string())));
        let (s, logged) = server(&dir, token);
        let courier = Arc::new(s);
        let both = WithCourier::new(Fake::listing(&["read_file"]), courier.clone());
        let rt = rt();

        let names: Vec<String> = rt
            .block_on(both.list())
            .into_iter()
            .map(|t| t.name)
            .collect();
        let mut want = vec!["read_file".to_string()];
        want.extend(READ_TOOLS.iter().map(|t| format!("courier_{t}")));
        assert_eq!(names, want);

        for t in EXCLUDED {
            let out = rt
                .block_on(both.call(&format!("courier_{t}"), json!({}), soon(), yes()))
                .unwrap();
            assert!(out.is_error, "{t}");
        }
        let out = rt
            .block_on(both.call(
                "courier_search_messages",
                json!({"query": "x"}),
                soon(),
                yes(),
            ))
            .unwrap();
        assert!(!out.is_error, "{}", text(&out));
        assert_eq!(text(&out), "courier search_messages token yes");

        // Only the read reached the engine, and it was started once.
        assert_eq!(
            lines(&dir.join("calls")),
            vec!["search_messages".to_string()]
        );
        assert_eq!(lines(&dir.join("spawns")).len(), 1);
        assert!(
            !logged.lock().unwrap().iter().any(|l| l.contains("tok-e2e")),
            "the token was logged"
        );
        drop(rt);
        courier.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn warm_starts_courier_once_for_the_listing_after_it() {
        let dir = test_dir("courier-warm");
        std::fs::create_dir_all(&dir).unwrap();
        let token = Arc::new(StdMutex::new(None));
        let (s, logged) = server(&dir, token.clone());
        let courier = Arc::new(s);
        let rt = rt();
        assert!(!rt.block_on(courier.warm()), "warm with no token");
        assert!(lines(&dir.join("spawns")).is_empty());

        *token.lock().unwrap() = Some("tok-w".to_string());
        assert!(rt.block_on(courier.warm()));
        assert_eq!(lines(&dir.join("spawns")).len(), 1);
        // The listing finds it running: no second start, no wait.
        assert_eq!(rt.block_on(courier.list()).len(), ALL_COURIER.len());
        assert_eq!(lines(&dir.join("spawns")).len(), 1);
        // The listing is logged once, with the read tools that pass.
        assert!(rt.block_on(courier.list()).len() == ALL_COURIER.len());
        let said: Vec<String> = logged
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.contains("read tools reach the relay"))
            .cloned()
            .collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains(&format!("lists {} tools; 7 read tools", ALL_COURIER.len())),
            "{}",
            said[0]
        );
        drop(rt);
        courier.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_token_restarts_courier_and_a_removed_one_stops_it() {
        let dir = test_dir("courier-token-change");
        std::fs::create_dir_all(&dir).unwrap();
        let token = Arc::new(StdMutex::new(Some("tok-a".to_string())));
        let (s, logged) = server(&dir, token.clone());
        let courier = Arc::new(s);
        let rt = rt();
        assert_eq!(rt.block_on(courier.list()).len(), ALL_COURIER.len());
        assert_eq!(rt.block_on(courier.list()).len(), ALL_COURIER.len());
        assert_eq!(
            lines(&dir.join("spawns")).len(),
            1,
            "started again with the same token"
        );

        *token.lock().unwrap() = Some("tok-b".to_string());
        assert_eq!(rt.block_on(courier.list()).len(), ALL_COURIER.len());
        assert_eq!(lines(&dir.join("spawns")).len(), 2);

        *token.lock().unwrap() = None;
        assert!(rt.block_on(courier.list()).is_empty());
        let out = rt
            .block_on(courier.call("search", json!({}), soon(), yes()))
            .unwrap();
        assert_eq!(text(&out), NOT_CONNECTED);
        let log = logged.lock().unwrap().join("\n");
        assert!(log.contains("token changed"), "{log}");
        assert!(log.contains("token was removed"), "{log}");
        assert!(!log.contains("tok-a") && !log.contains("tok-b"), "{log}");
        drop(rt);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_engine_that_will_not_start_leaves_the_list_and_answers_a_call() {
        let dir = test_dir("courier-missing");
        std::fs::create_dir_all(&dir).unwrap();
        let s = CourierServer::new(
            Arc::new(|| Ok(Some("tok".to_string()))),
            Arc::new(|t: &str| launch(Path::new("/nonexistent/vitruvian-courier-engine"), t)),
            Arc::new(|_: &str| {}),
        )
        .with_list_wait(Duration::from_secs(5));
        let both = WithCourier::new(Fake::listing(&["read_file"]), Arc::new(s));
        let rt = rt();
        let names: Vec<String> = rt
            .block_on(both.list())
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, vec!["read_file".to_string()]);
        let out = rt
            .block_on(both.call("courier_search", json!({}), soon(), yes()))
            .unwrap();
        assert!(out.is_error);
        assert_eq!(text(&out), NOT_REACHABLE);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Against a real Vitruvian Courier: its `mcp-stdio` helper and a local
    /// API with a token. Not run by default (CI has no Courier). Run with
    /// `VRELAY_COURIER_E2E_ENGINE` (the engine), `VRELAY_COURIER_E2E_TOKEN_FILE`
    /// (a file holding a token) and, optionally, `VRELAY_COURIER_E2E_SAW` (a
    /// file where something in front of Courier's local API writes one line
    /// per request, "method tool"), then `--ignored real_courier`. Use a
    /// token that may send: a refused `send_message` is then vrelay's doing.
    #[test]
    #[ignore]
    fn real_courier_reads_work_and_writes_never_reach_it() {
        let engine = PathBuf::from(std::env::var("VRELAY_COURIER_E2E_ENGINE").unwrap());
        let token_file = std::env::var("VRELAY_COURIER_E2E_TOKEN_FILE").unwrap();
        let token = std::fs::read_to_string(token_file)
            .unwrap()
            .trim()
            .to_string();
        let saw = std::env::var("VRELAY_COURIER_E2E_SAW")
            .ok()
            .map(PathBuf::from);
        let logged = Arc::new(StdMutex::new(Vec::<String>::new()));
        let sink = logged.clone();
        let courier = Arc::new(CourierServer::new(
            Arc::new(move || Ok(Some(token.clone()))),
            Arc::new(move |t: &str| launch(&engine, t)),
            Arc::new(move |s: &str| sink.lock().unwrap().push(s.to_string())),
        ));
        let both = WithCourier::new(Fake::listing(&["read_file"]), courier.clone());
        let rt = rt();

        let mut names: Vec<String> = rt
            .block_on(both.list())
            .into_iter()
            .map(|t| t.name)
            .collect();
        let mut want = vec!["read_file".to_string()];
        want.extend(READ_TOOLS.iter().map(|t| format!("courier_{t}")));
        // Courier lists its tools in its own order.
        names.sort();
        want.sort();
        assert_eq!(names, want, "{:?}", logged.lock().unwrap());

        for (tool, args) in [
            ("courier_get_accounts", json!({})),
            ("courier_search_chats", json!({"query": "hello"})),
            (
                "courier_search_docs",
                json!({"query": "x", "language": "go"}),
            ),
        ] {
            let out = rt.block_on(both.call(tool, args, soon(), yes())).unwrap();
            assert!(!out.is_error, "{tool}: {}", text(&out));
        }
        for t in EXCLUDED {
            let out = rt
                .block_on(both.call(
                    &format!("courier_{t}"),
                    json!({"chatID": "!r:courier.local", "text": "hi"}),
                    soon(),
                    yes(),
                ))
                .unwrap();
            assert!(out.is_error, "{t}");
            assert!(
                text(&out).contains("not available through the relay"),
                "{t}: {}",
                text(&out)
            );
        }
        if let Some(saw) = saw {
            let seen = std::fs::read_to_string(saw).unwrap();
            assert!(seen.contains("tools/call get_accounts"), "{seen}");
            assert!(seen.contains("tools/call search_docs"), "{seen}");
            for t in EXCLUDED {
                assert!(
                    !seen.contains(&format!("tools/call {t}")),
                    "{t} reached Courier:\n{seen}"
                );
            }
        }
        drop(rt);
        courier.stop();
    }
}
